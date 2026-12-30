// VODKA Continued, 2026-12-29. Adapt skuzadev's game-thread scheduling in Normal (db5079b1).
//! Windows Pro Audio tasks can only be started and reverted by the thread doing the work.
use std::cell::Cell;

use hustler_sound::ProAudio;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, GetThreadId, GetThreadPriority, SetThreadPriority,
    THREAD_PRIORITY_TIME_CRITICAL,
};

struct Registration<T> {
    attempted: Cell<bool>,
    guard: Cell<Option<T>>,
}

impl<T> Registration<T> {
    const fn new() -> Self {
        Self {
            attempted: Cell::new(false),
            guard: Cell::new(None),
        }
    }

    fn begin(&self, priority: i32, register: impl FnOnce() -> Option<T>) {
        // An error reading the priority returns i32::MAX. A refusal is final until demotion.
        if priority == THREAD_PRIORITY_TIME_CRITICAL && !self.attempted.replace(true) {
            self.guard.set(register());
        }
    }

    fn finish(&self) -> bool {
        self.attempted.set(false);
        self.guard.take().is_some()
    }

    fn change(
        &self,
        priority: i32,
        mut set: impl FnMut(i32) -> i32,
        current: impl FnOnce() -> bool,
        register: impl FnOnce() -> Option<T>,
    ) -> i32 {
        let result = set(priority);
        if result != 0 && current() {
            if priority < THREAD_PRIORITY_TIME_CRITICAL {
                if self.finish() {
                    // Reverting MMCSS may have restored the previous time-critical priority.
                    set(priority);
                }
            } else {
                self.begin(priority, register);
            }
        }
        result
    }
}

thread_local! {
    static AUDIO: Registration<ProAudio> = const { Registration::new() };
}

pub(super) fn begin() {
    if ProAudio::requested() {
        // SAFETY: a creator may have raised this thread's priority while it was suspended.
        let priority = unsafe { GetThreadPriority(GetCurrentThread()) };
        AUDIO.with(|audio| audio.begin(priority, ProAudio::for_game_thread));
    }
}

pub(super) fn finish() {
    if ProAudio::requested() {
        AUDIO.with(Registration::finish);
    }
}

pub(super) fn set_priority(thread: HANDLE, priority: i32) -> i32 {
    let set = |value| {
        // SAFETY: Windows validates the game's handle on each call.
        let result = unsafe { SetThreadPriority(thread, value) };
        if result != 0 && value == THREAD_PRIORITY_TIME_CRITICAL {
            super::affinity::game_audio(thread);
        }
        result
    };
    if !ProAudio::requested() {
        return set(priority);
    }
    // SAFETY: only compare IDs after a successful set. A failed query returns zero.
    let current = || unsafe { GetThreadId(thread) == GetCurrentThreadId() };
    AUDIO.with(|audio| audio.change(priority, set, current, ProAudio::for_game_thread))
}

#[cfg(test)]
mod tests {
    use super::*;
    const HIGH: i32 = THREAD_PRIORITY_TIME_CRITICAL;

    struct Task<'a>(&'a Cell<usize>);

    impl Drop for Task<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn a_suspended_raise_registers_at_start_and_only_self_demotion_reverts() {
        let drops = Cell::new(0);
        let audio = Registration::new();
        let register = || Some(Task(&drops));
        audio.begin(i32::MAX, || panic!());
        audio.begin(0, || panic!());
        audio.begin(HIGH, register);
        assert_eq!(audio.change(HIGH, |_| 1, || true, || panic!()), 1);
        assert_eq!(audio.change(1, |_| 0, || panic!(), || panic!()), 0);
        assert_eq!(audio.change(1, |_| 1, || false, || panic!()), 1);
        assert_eq!(drops.get(), 0);
        let mut writes = Vec::new();
        let set = |value| {
            writes.push((value, drops.get()));
            1
        };
        assert_eq!(audio.change(-1, set, || true, || panic!()), 1);
        assert_eq!(writes, [(-1, 0), (-1, 1)]);
        assert!(!audio.finish());
        audio.change(HIGH, |_| 1, || true, register);
        assert!(audio.finish());
        assert_eq!(drops.get(), 2);
    }

    #[test]
    fn failed_or_remote_raises_cannot_register_and_refusals_wait_for_demotion() {
        let audio = Registration::new();
        assert_eq!(audio.change(HIGH, |_| 0, || panic!(), || panic!()), 0);
        assert_eq!(audio.change(HIGH, |_| 1, || false, || panic!()), 1);
        assert!(!audio.attempted.get());
        audio.change(HIGH, |_| 1, || true, || None);
        audio.change(HIGH, |_| 1, || true, || panic!());
        let mut writes = 0;
        audio.change(
            0,
            |_| {
                writes += 1;
                1
            },
            || true,
            || panic!(),
        );
        assert_eq!(writes, 1);
        audio.change(HIGH, |_| 1, || true, || Some(()));
        assert!(audio.finish());
    }
}
