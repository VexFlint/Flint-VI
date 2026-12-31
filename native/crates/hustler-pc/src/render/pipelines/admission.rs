// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-28. Adapt skuzadev's bulk worker limit and recovery to Native's background queue.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/3b8f25bed455da8ba06ddd59f100f7336376a56d
// Offline thresholds and checking interval from the same project's pipeline/make.rs and pipeline/headroom.rs.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/0585b4086b34ce767e0e2e16274ddab240ceba9a
//! Startup and background preparation share the memory readings and warning
//! format. Only the background queue holds its limits across readings.

use std::time::{Duration, Instant};

pub(super) const POLL: Duration = Duration::from_millis(100);
const CRITICAL: u64 = 1 << 30;
const LOW: u64 = 2 << 30;
const RESUME: u64 = 3 << 30;
const PER_WORKER: u64 = 3 << 29;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pressure {
    pub(crate) commit: bool,
    pub(crate) slots: u32,
    pub(crate) workers: u32,
}

impl Pressure {
    pub(crate) fn warning(self) -> String {
        let resource = if self.commit { "virtual memory" } else { "free RAM" };
        format!("Low on {resource}, {} of {} workers", self.slots, self.workers)
    }

    // Both the startup sheet and the in-game notice publish one word.
    // Zero is unrestricted. The low bits identify the resource and one or two slots.
    pub(crate) fn encode(self) -> u32 {
        (self.workers << 2) | (u32::from(self.commit) << 1) | (self.slots - 1)
    }

    pub(crate) fn decode(word: u32) -> Option<Self> {
        (word != 0).then_some(Self { workers: word >> 2, commit: word & 2 != 0, slots: 1 + (word & 1) })
    }
}

pub(crate) fn headroom() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    // SAFETY: a writable status structure with its size filled in.
    unsafe {
        let mut all: MEMORYSTATUSEX = std::mem::zeroed();
        all.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut all) != 0).then_some((all.ullAvailPageFile, all.ullAvailPhys))
    }
}

fn limit(workers: usize, reading: Option<(u64, u64)>, previous: Option<Pressure>) -> Option<Pressure> {
    let (commit, ram) = reading?;
    let free = commit.min(ram);
    let slots = if free < CRITICAL || (previous.is_some_and(|p| p.slots == 1) && free < LOW) {
        1
    } else if free < LOW || (previous.is_some() && free < RESUME) {
        2
    } else {
        return None;
    };
    (slots < workers).then_some(Pressure { commit: commit < ram, slots: slots as u32, workers: workers as u32 })
}

pub(crate) fn pressure(workers: usize, reading: Option<(u64, u64)>) -> Option<Pressure> {
    limit(workers, reading, None)
}

#[derive(Default)]
pub(super) struct Admission {
    sampled: Option<Instant>,
    baseline: Option<usize>,
    fitted: usize,
    healthy: Option<Instant>,
    pressure: Option<Pressure>,
}

impl Admission {
    /// Only the workers available for background jobs count here. The
    /// remaining threads can still take an urgent draw at any time.
    pub(super) fn budget(&mut self, workers: usize, now: Instant, read: impl FnOnce() -> Option<(u64, u64)>) -> (usize, Option<Pressure>) {
        if self.sampled.is_none_or(|at| now.duration_since(at) >= POLL) {
            let reading = read();
            self.pressure = limit(workers, reading, self.pressure);
            if let Some((commit, ram)) = reading {
                self.fit(workers, now, commit.min(ram));
            } else {
                self.healthy = None;
            }
            self.sampled = reading.map(|_| now);
        }
        let slots = self.pressure.map_or_else(|| self.baseline.map_or(workers, |_| self.fitted), |p| p.slots as usize);
        (slots, self.pressure)
    }

    fn fit(&mut self, workers: usize, now: Instant, free: u64) {
        let Some(baseline) = self.baseline else {
            self.fitted = workers.min((free / PER_WORKER).max(2) as usize);
            self.baseline = Some(self.fitted);
            return;
        };
        if free < RESUME {
            self.fitted = baseline;
            self.healthy = None;
            return;
        }
        if self.fitted == workers || free < (self.fitted + 1) as u64 * PER_WORKER {
            self.healthy = None;
            return;
        }
        if self.sampled.is_none_or(|at| now.duration_since(at) > Duration::from_millis(500)) {
            self.healthy = None;
        }
        if now.duration_since(*self.healthy.get_or_insert(now)) >= Duration::from_secs(2) {
            self.fitted += 1;
            self.healthy = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_observes_both_thresholds_and_the_tighter_resource() {
        let mut pool = Admission::default();
        let mut time = Instant::now();
        let mut step = |commit, ram| {
            time += POLL;
            pool.budget(6, time, || Some((commit, ram)))
        };
        let limited = |slots, commit| (slots, Some(Pressure { slots: slots as u32, workers: 6, commit }));
        let free = 12 * CRITICAL;
        assert_eq!(step(free, free), (6, None));
        assert_eq!(step(CRITICAL - 1, free), limited(1, true));
        assert_eq!(step(free, LOW - 1), limited(1, false));
        assert_eq!(step(LOW, free), limited(2, true));
        assert_eq!(step(free, RESUME - 1), limited(2, false));
        assert_eq!(step(RESUME, free), (6, None));
        assert_eq!(step(LOW, LOW), (6, None));
    }

    #[test]
    fn a_fitted_pool_only_grows_on_sustained_readings() {
        let mut pool = Admission::default();
        let start = Instant::now();
        let mut step = |n: u32, free| pool.budget(6, start + POLL * n, || Some((free, free))).0;
        let plenty = PER_WORKER * 6;
        assert_eq!(step(0, RESUME), 2);
        for n in 1..20 {
            assert_eq!(step(n, plenty), 2);
        }
        for n in 26..46 {
            assert_eq!(step(n, plenty), 2);
        }
        assert_eq!(step(46, plenty), 3);
        assert_eq!(step(47, RESUME - 1), 2);
        assert!(pool.pressure.is_none());
    }

    #[test]
    fn a_missing_reading_is_retried_and_a_success_is_shared() {
        let mut pool = Admission::default();
        let now = Instant::now();
        assert_eq!(pool.budget(6, now, || None), (6, None));
        let limited = pool.budget(6, now, || Some((0, LOW)));
        assert_eq!(limited.0, 1);
        assert_eq!(pool.budget(6, now + POLL / 2, || unreachable!()), limited);
        assert_eq!(pool.budget(6, now + POLL, || None), (2, None));
        assert_eq!(pool.budget(6, now + POLL, || Some((LOW, 0))).0, 1);
    }
}
