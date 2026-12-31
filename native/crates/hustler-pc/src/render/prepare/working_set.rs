// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-28. Adapted from apps/larp/src/translate/prepare/working_set.rs.
// skuzadev (820c5027, e3ff0e09).
//! A single recovery attempt for the offline pipeline process, shared by
//! discovery and compilation. Only the progress reader calls this, after
//! dropping the admission lock and checking for cancellation.

use super::{Duration, Far, Instant, headroom, pressure};
use windows_sys::Win32::System::ProcessStatus::{K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const INTERVAL: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
struct Counters {
    resident: usize,
    private: usize,
}

impl Counters {
    fn eligible(self) -> bool {
        // Private commit is an upper bound on resident private pages.
        self.private != 0 && self.private <= self.resident / 4 && self.resident.saturating_sub(self.private) >= 2 << 30
    }
}

fn counters() -> Option<Counters> {
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let mut info = PROCESS_MEMORY_COUNTERS_EX { cb: size, ..Default::default() };
    // SAFETY: the extended structure starts with the base structure. Pass
    // its full size to obtain PrivateUsage for the current process.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), std::ptr::from_mut(&mut info).cast(), size) };
    (ok != 0).then_some(Counters { resident: info.WorkingSetSize, private: info.PrivateUsage })
}

pub(super) struct Recovery {
    next: Instant,
    compiling: bool,
    attempted: bool,
}

impl Recovery {
    pub(super) fn new(now: Instant) -> Self {
        Self { next: now + INTERVAL, compiling: false, attempted: false }
    }

    pub(super) fn check(&mut self, far: Far) {
        self.poll(Instant::now(), far, headroom, counters, || {
            // SAFETY: only the disposable compiler's own working set.
            // The OS retains ownership of all mappings.
            unsafe { K32EmptyWorkingSet(GetCurrentProcess()) != 0 }
        });
    }

    fn poll(
        &mut self,
        now: Instant,
        far: Far,
        read: impl FnOnce() -> Option<(u64, u64)>,
        mut sample: impl FnMut() -> Option<Counters>,
        trim: impl FnOnce() -> bool,
    ) {
        // Native finishes discovery before starting the compile queue.
        // Check the first RAM-limited backlog there as well as the timer.
        if !self.compiling && far.missing != 0 {
            self.compiling = true;
            self.next = now;
        }
        let Some(limit) = far.pressure else { return };
        if self.attempted || now < self.next || limit.commit {
            return;
        }
        self.next = now + INTERVAL;
        // The last admission reading may predate a long driver call.
        if !pressure(limit.workers as usize, read()).is_some_and(|fresh| !fresh.commit) {
            return;
        }
        let Some(before) = sample().filter(|c| c.eligible()) else { return };
        self.attempted = true;
        let success = trim();
        let after = sample();
        tracing::info!(
            success, resident_mib = before.resident >> 20, private_mib = before.private >> 20,
            after_resident_mib = ?after.map(|c| c.resident >> 20), after_private_mib = ?after.map(|c| c.private >> 20),
            "PC renderer: offline pipeline working set trim"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::pipelines::Pressure;

    fn limited() -> Far {
        Far { pressure: Some(Pressure { workers: 4, slots: 1, commit: false }), ..Far::default() }
    }

    #[test]
    fn failed_writes_stop_before_recovery_and_are_rechecked_afterwards() {
        use super::super::LOST;
        let far = Far { missing: 100, ..limited() };
        let mut reports = Vec::new();
        assert!(!far.report_compile(|| LOST, &mut |progress| {
            reports.push(progress);
            true
        }));
        assert_eq!(reports, [Far { pressure: None, ..far }]);
        assert!(far.report_compile(|| LOST - 1, &mut |progress| progress == far));
        let lost = std::cell::Cell::new(LOST - 1);
        assert!(!far.report_compile(|| lost.get(), &mut |_| {
            lost.set(LOST);
            true
        }));
    }

    #[test]
    fn private_commit_and_non_private_residency_must_both_fit() {
        let gib = 1 << 30;
        let fits = |resident, private| Counters { resident, private }.eligible();
        assert!(!fits(4 * gib, 0));
        assert!(!fits(gib, 2 * gib));
        assert!(!fits(5 * gib / 2 - 1, gib / 2));
        assert!(fits(5 * gib / 2, gib / 2));
        assert!(!fits(4 * gib, gib + 1));
        assert!(fits(4 * gib, gib));
    }

    #[test]
    fn stale_or_missing_pressure_cannot_trigger_recovery() {
        let now = Instant::now();
        let mut recovery = Recovery::new(now);
        let mut commit = limited();
        commit.pressure.as_mut().unwrap().commit = true;
        for far in [Far::default(), commit] {
            recovery.poll(now + INTERVAL, far, || panic!(), || panic!(), || panic!());
        }
        recovery.poll(now, limited(), || panic!(), || panic!(), || panic!());
        for reading in [None, Some((0, 1)), Some((4 << 30, 2 << 30))] {
            let at = recovery.next;
            recovery.poll(at, limited(), || reading, || panic!(), || panic!());
            recovery.poll(at, limited(), || panic!(), || panic!(), || panic!());
        }
        assert!(!recovery.attempted);
    }

    #[test]
    fn discovery_and_compilation_share_one_attempt_even_on_failure() {
        for success in [false, true] {
            for discovery in [false, true] {
                let mut recovery = Recovery::new(Instant::now());
                let at = recovery.next;
                let ram = || Some((4 << 30, 1));
                let enough = Some(Counters { resident: 4 << 30, private: 1 << 30 });
                let compile = Far { missing: 10, ..limited() };
                if !discovery {
                    recovery.poll(at, limited(), ram, || None, || panic!());
                }
                let mut samples = [enough, None].into_iter();
                let far = if discovery { limited() } else { compile };
                recovery.poll(at, far, ram, || samples.next().unwrap(), || success);
                assert_eq!(samples.len(), 0);
                assert!(recovery.attempted);
                recovery.poll(at + INTERVAL, compile, || panic!(), || panic!(), || panic!());
            }
        }
    }
}
