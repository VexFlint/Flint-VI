// VODKA Continued, 2026-12-29. Adapt Normal's waits.rs (Antigravity base ce75e9b6).
//! Optional Sleep diagnostics for the game's own threads. Never skip a wait.
use std::sync::OnceLock;
use windows_sys::Win32::System::Threading::Sleep;

#[path = "../../../../../crates/larp-gpu/src/framewaits/sleeps.rs"]
mod sleeps;

static IMAGE: OnceLock<(usize, usize)> = OnceLock::new();

fn frame_timing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_CARD_TIMES").is_ok_and(|v| !v.is_empty() && v != "0"))
}

fn enabled() -> bool {
    frame_timing() || hustler_sound::timing_enabled()
}

pub(super) fn install(base: usize, size: usize) {
    if enabled() {
        let _ = IMAGE.set((base, size));
    }
}

pub(super) fn entry() -> Option<(&'static str, usize)> {
    enabled().then_some(("api-ms-win-core-synch-", timed as *const () as usize))
}

pub(crate) fn report(frames: u64) {
    if frames != 0 && frame_timing() {
        sleeps::report(frames as f64);
    }
}

fn offset(image: Option<&(usize, usize)>, caller: usize) -> usize {
    let Some(&(base, size)) = image else { return 0 };
    if base == 0 {
        return 0;
    }
    caller
        .checked_sub(base)
        .filter(|&at| at < size)
        .unwrap_or(0)
}

// Capture the return address before the first stack frame. The Windows x64 first
// argument stays in ECX, the second goes in RDX. The tail call reuses the caller's shadow space.
#[unsafe(naked)]
extern "system" fn timed(_ms: u32) {
    core::arch::naked_asm!("mov rdx, [rsp]", "jmp {from}", from = sym from);
}

extern "system" fn from(ms: u32, caller: usize) {
    let at = offset(IMAGE.get(), caller);
    // SAFETY: pass the original duration to the Windows import once, including Sleep(0).
    observe(at, ms, frame_timing(), hustler_sound::timing_enabled(), || unsafe { Sleep(ms) });
}

fn observe(at: usize, ms: u32, frames: bool, audio: bool, sleep: impl FnOnce()) {
    let wait = || {
        if audio {
            hustler_sound::timed_sleep(at, ms, sleep);
        } else {
            sleep();
        }
    };
    if frames {
        sleeps::record(at, ms, wait);
    } else {
        wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_and_audio_timing_together_still_forward_every_wait_once() {
        for frames in [false, true] {
            for audio in [false, true] {
                for ms in [0, 1, 5, 6, u32::MAX] {
                    let mut calls = 0;
                    observe(42, ms, frames, audio, || calls += 1);
                    assert_eq!(calls, 1);
                }
            }
        }
    }

    #[test]
    fn callers_outside_the_game_never_publish_a_host_address() {
        let image = Some(&(0x10000, 0x400));
        assert_eq!(offset(image, 0x10001), 1);
        assert_eq!(offset(image, 0x103ff), 0x3ff);
        for caller in [0, 0xffff, 0x10400, usize::MAX] {
            assert_eq!(offset(image, caller), 0);
        }
        assert_eq!(offset(None, usize::MAX), 0);
        assert_eq!(offset(Some(&(0, 400)), 37), 0);
    }
}
