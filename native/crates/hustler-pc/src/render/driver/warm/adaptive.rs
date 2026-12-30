// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-28. Driver cache requests and timer adapted from Normal's drivercache.rs.
// skuzadev (0585b408, 60e4ffd2, 3b8f25be, 8293e0ca), xicvz (1a669c79), skuza-oss (b7669275).
//! One worker after the startup probe. Neither queue waits nor draw waits
//! take the worker's locks or assume a check has returned any physical RAM.

use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::*};
use std::thread;
use std::time::{Duration, Instant};

use super::scheduled::{LOOKS, Pass, check};
use crate::render::pipelines::headroom;

const NEW: u8 = 1;
const RECHECK: u8 = 2;
const CRITICAL: u8 = 4;
const RUNNING: u8 = 8;
const STOPPED: u8 = 16;
const LOW: u64 = 2 << 30;
const MINUTE: Duration = Duration::from_secs(60);
const DEBOUNCE: Duration = Duration::from_millis(150);
const COOLDOWN: Duration = Duration::from_secs(5);

static WORKER: OnceLock<thread::Thread> = OnceLock::new();
static STATE: AtomicU8 = AtomicU8::new(0);
static BATCH: AtomicBool = AtomicBool::new(false);
static MAPPED: AtomicBool = AtomicBool::new(false);
static LAST_LOW: AtomicU64 = AtomicU64::new(0);

fn request(reason: u8) {
    if let Some(worker) = WORKER.get() {
        let old = STATE.fetch_or(reason, Release);
        if old & (NEW | RECHECK | CRITICAL | STOPPED) == 0 {
            worker.unpark();
        }
    }
}

pub(in crate::render) fn created() {
    if !BATCH.load(Relaxed) {
        request(NEW);
    }
}

pub(in crate::render) fn long_wait() {
    if !BATCH.load(Relaxed) {
        request(RECHECK);
    }
}

pub(in crate::render) fn critical() {
    request(CRITICAL);
}

// The renderer already takes a turn each second. Keep this signal independent
// of the five startup looks so steady play can also trigger a recheck.
pub(in crate::render) fn second(batch: impl FnOnce() -> bool) {
    if WORKER.get().is_none() || STATE.load(Acquire) & STOPPED != 0 {
        return;
    }
    let busy = batch();
    if BATCH.swap(busy, Relaxed) && !busy {
        request(NEW);
    }
    if !busy && MAPPED.load(Acquire) {
        static ORIGIN: OnceLock<Instant> = OnceLock::new();
        let now = ORIGIN.get_or_init(Instant::now).elapsed().as_millis() as u64;
        if low_again(&LAST_LOW, now, headroom()) {
            request(RECHECK);
        }
    }
}

fn low_again(last: &AtomicU64, now: u64, reading: Option<(u64, u64)>) -> bool {
    if !reading.is_some_and(|(_, ram)| ram < LOW) {
        return false;
    }
    let prev = last.load(Relaxed);
    if prev != 0 && now.saturating_sub(prev) < MINUTE.as_millis() as u64 {
        return false;
    }
    last.compare_exchange(prev, now.max(1), Relaxed, Relaxed).is_ok()
}

pub(in crate::render) fn reclaiming() -> bool {
    let flags = STATE.load(Acquire);
    flags != 0 && flags & STOPPED == 0
}

struct Active;
impl Drop for Active {
    fn drop(&mut self) {
        STATE.store(STOPPED, Release);
    }
}

// Only the worker owns the deadlines. Completions during a pass queue a
// second pass. Later events cannot postpone the first indefinitely.
#[derive(Default)]
struct Bursts {
    due: Option<Duration>,
    allowed: Duration,
}

impl Bursts {
    fn deadline(&mut self, now: Duration, flags: u8) -> Option<Duration> {
        if flags & (NEW | RECHECK | CRITICAL) == 0 {
            return None;
        }
        Some(*self.due.get_or_insert((now + DEBOUNCE).max(self.allowed)))
    }

    fn completed(&mut self, now: Duration) {
        self.allowed = now + COOLDOWN;
        self.due = self.due.map(|due| due.max(self.allowed));
    }
}

fn physical(reading: Option<(u64, u64)>, trial: bool) -> bool {
    reading.is_some_and(|(commit, ram)| ram < LOW && commit >= if trial { LOW } else { ram })
}

fn pass_for(flags: u8, reading: impl FnOnce() -> Option<(u64, u64)>) -> Pass {
    if flags & RECHECK != 0 || flags & CRITICAL != 0 && physical(reading(), false) {
        Pass::Recheck
    } else {
        Pass::Fresh
    }
}

struct Schedule {
    trial: bool,
    sampling: bool,
    low: bool,
    look: u32,
    due: Duration,
    next: Duration,
}

impl Schedule {
    fn new(trial: bool) -> Self {
        Self {
            trial, sampling: true, low: false, look: 0, due: MINUTE,
            next: Self::step(trial),
        }
    }

    fn step(trial: bool) -> Duration {
        Duration::from_millis(if trial { 500 } else { 1000 })
    }

    fn deadline(&self) -> Option<Duration> {
        (self.look < LOOKS).then_some(if self.sampling { self.next.min(self.due) } else { self.due })
    }

    // A single transient sample or commit pressure alone cannot move a
    // look forward.
    fn sample(&mut self, now: Duration, batch: bool, reading: Option<(u64, u64)>) -> bool {
        self.next = now + Self::step(self.trial);
        let low = batch && physical(reading, self.trial);
        let early = self.low && low;
        self.low = low;
        early
    }

    fn looked(&mut self, now: Duration, early: bool) {
        self.look += 1;
        self.sampling &= self.trial && !early && self.look < LOOKS;
        self.low = false;
        self.due = now + MINUTE;
        self.next = now + Self::step(self.trial);
    }
}

pub(in crate::render) fn start(
    pipelines: &Path,
    batch: impl Fn() -> Option<bool> + Send + 'static,
) -> bool {
    let mode = std::env::var("LARP_DRIVER_CACHE_TRIM").ok();
    if !super::adaptive(mode.as_deref()) || !super::native_windows() {
        return false;
    }
    let trial = mode.as_deref().is_some_and(|m| m.trim() == "pressure");
    let path = pipelines.to_owned();
    let work = move || {
        if WORKER.set(thread::current()).is_err() {
            return;
        }
        let _active = Active;
        run(&path, trial, batch);
    };
    match thread::Builder::new().name("pc-cache-pressure".into()).spawn(work) {
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(%error, "PC renderer: adaptive driver cache checks unavailable");
            false
        }
    }
}

fn run(pipelines: &Path, trial: bool, batch: impl Fn() -> Option<bool>) {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_IDLE};
    // SAFETY: only this worker changes its own priority.
    unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE); }
    let mut done = Vec::new();
    let mut inspect = |pass, look| {
        let stats = check(pipelines, pass, &mut done, look);
        STATE.fetch_and(!RUNNING, Release);
        stats.is_some_and(|stats| {
            MAPPED.store(stats.mapped != 0, Release);
            stats.attempted()
        })
    };
    STATE.fetch_or(RUNNING, Release);
    let initial = inspect(Pass::Fresh, None);
    let origin = Instant::now();
    let mut schedule = Schedule::new(trial);
    let mut bursts = Bursts::default();
    if initial {
        bursts.completed(Duration::ZERO);
    }
    loop {
        let now = origin.elapsed();
        let scheduled = schedule.deadline();
        let burst = bursts.deadline(now, STATE.load(Acquire));
        let Some(deadline) = scheduled.into_iter().chain(burst).min() else {
            thread::park();
            continue;
        };
        if now < deadline {
            thread::park_timeout(deadline - now);
            continue;
        }
        let Some(batch) = batch() else { return };
        if scheduled.is_some_and(|at| now >= at) {
            let early = now < schedule.due && schedule.sample(now, batch, headroom());
            if early || now >= schedule.due {
                STATE.fetch_or(RUNNING, Release);
                if inspect(Pass::Fresh, Some(schedule.look + 1)) {
                    bursts.completed(origin.elapsed());
                }
                if early {
                    request(CRITICAL);
                }
                schedule.looked(origin.elapsed(), early);
            }
        } else {
            // Claim only events that preceded this pass. Keep anything a
            // concurrent compile posts during the scan for the next one.
            let flags = STATE.swap(RUNNING, AcqRel);
            bursts.due = None;
            inspect(pass_for(flags, headroom), None);
            bursts.completed(origin.elapsed());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completions_cannot_postpone_a_check_or_bypass_the_cooldown() {
        let mut timer = Bursts::default();
        assert_eq!(timer.deadline(Duration::ZERO, 0), None);
        assert_eq!(timer.deadline(Duration::ZERO, NEW), Some(DEBOUNCE));
        assert_eq!(timer.deadline(Duration::from_millis(140), NEW | CRITICAL), Some(DEBOUNCE));
        timer.completed(Duration::from_secs(1));
        assert_eq!(timer.deadline(Duration::from_secs(2), RECHECK), Some(Duration::from_secs(6)));
        assert_eq!(timer.deadline(Duration::from_secs(7), RUNNING), None);
    }

    #[test]
    fn recheck_critical_pressure_when_the_worker_can_act() {
        assert_eq!(pass_for(NEW, || panic!()), Pass::Fresh);
        assert_eq!(pass_for(NEW | RECHECK, || panic!()), Pass::Recheck);
        assert_eq!(pass_for(CRITICAL, || None), Pass::Fresh);
        assert_eq!(pass_for(CRITICAL, || Some((0, LOW))), Pass::Fresh);
        assert_eq!(pass_for(CRITICAL, || Some((LOW, LOW - 1))), Pass::Recheck);
    }

    #[test]
    fn only_sustained_physical_pressure_advances_a_look() {
        for trial in [false, true] {
            let mut schedule = Schedule::new(trial);
            let step = Schedule::step(trial);
            for (i, reading) in [Some((LOW, 1)), None, Some((0, LOW)), Some((LOW, 1)), Some((LOW, 1))].into_iter().enumerate() {
                let at = step * (i as u32 + 1);
                assert_eq!(schedule.deadline(), Some(at));
                assert_eq!(schedule.sample(at, true, reading), i == 4);
            }
            let now = step * 5;
            schedule.looked(now, true);
            assert_eq!(schedule.deadline(), Some(now + MINUTE));
        }
    }

    #[test]
    fn five_looks_and_low_memory_requests_have_independent_deadlines() {
        let mut plan = Schedule::new(true);
        let last = AtomicU64::new(0);
        assert!(!low_again(&last, 1, None));
        assert!(!low_again(&last, 1, Some((0, LOW))));
        assert!(low_again(&last, 1, Some((LOW, 1))));
        assert!(!low_again(&last, 60_000, Some((LOW, 1))));
        assert!(low_again(&last, 60_001, Some((LOW, 1))));
        for look in 1..=LOOKS {
            plan.looked(MINUTE * look, false);
            assert_eq!(plan.sampling, look < LOOKS);
        }
        assert_eq!(plan.deadline(), None);
        assert!(!physical(Some((LOW - 1, LOW - 2)), true));
        assert!(physical(Some((LOW - 1, LOW - 2)), false));
    }
}
