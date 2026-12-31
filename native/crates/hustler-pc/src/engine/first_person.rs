// VODKA Continued, 2026-12-29. Keep the original camera when the selector is unavailable (skuza-oss, ad61e457).
// VODKA Continued, 2026-12-28. Match ClemEsBot1's vehicles-only first-person view (abb7701c).
// VODKA Continued, 2026-12-27. Match the vehicles-only camera in Normal firstperson.rs (b2676aa6).
//! The engine's own view through the player's eyes, which none of its controls reaches: the setting `first_person`, or F7.
//!
//! Its camera is chosen anew every frame, and one of the choices is made when the mode of the view is 2. While the setting is on the mode is held at
//! 2 from right before that choice; when it goes off, the engine has the mode back that was there.
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering::*};

use larp_game::hooks::Hooks;

const THROUGH_THE_EYES: u32 = 2;

static VIEW: AtomicU8 = AtomicU8::new(0);
static ON: AtomicBool = AtomicBool::new(false);
/// The mode is held, and what the engine's was.
static HELD: AtomicBool = AtomicBool::new(false);
static ENGINES: AtomicU32 = AtomicU32::new(0);

/// The engine's choice of the camera; its function that says where the state of the view is; where in that the mode is.
static CHOICE: AtomicUsize = AtomicUsize::new(0);
static STATE: AtomicUsize = AtomicUsize::new(0);
static MODE_AT: AtomicUsize = AtomicUsize::new(0);

pub fn set(view: u8) {
    VIEW.store(view, Release);
    if view != 2 {
        ON.store(view == 1, Release);
    }
}

pub fn on() -> bool {
    super::gameplay().camera && ON.load(Acquire)
}

/// # Safety
/// `mode` is the engine's mode of the view, on the thread that chooses the camera.
unsafe fn hold(mode: *mut u32, in_vehicle: impl FnOnce() -> bool) {
    let enabled = match VIEW.load(Acquire) {
        1 => true,
        2 => in_vehicle(),
        _ => false,
    };
    ON.store(enabled, Release);
    // SAFETY: by contract.
    let now = unsafe { mode.read_unaligned() };
    let then = if enabled {
        if now == THROUGH_THE_EYES {
            return;
        }
        if !HELD.swap(true, Relaxed) {
            ENGINES.store(now, Relaxed);
        }
        THROUGH_THE_EYES
    } else if HELD.swap(false, Relaxed) {
        ENGINES.load(Relaxed)
    } else {
        return;
    };
    // SAFETY: by contract.
    unsafe { mode.write_unaligned(then) };
}

extern "C" fn choosing() {
    // SAFETY: the engine's own function, without arguments, on the thread it is for; what it gives is alive or nothing.
    unsafe {
        let state = std::mem::transmute::<usize, extern "C" fn() -> usize>(STATE.load(Acquire))();
        if state != 0 {
            hold((state + MODE_AT.load(Acquire)) as *mut u32, hustler_input::vehicle_view);
        }
    }
}

/// In place of the engine's choice, of whose arguments nothing is known: everything a caller may pass something in is kept.
#[unsafe(naked)]
extern "C" fn choice() {
    core::arch::naked_asm!(
        "pushfq",
        "push rax",
        "push rcx",
        "push rdx",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "sub rsp, 0x88",
        "movups [rsp + 0x20], xmm0",
        "movups [rsp + 0x30], xmm1",
        "movups [rsp + 0x40], xmm2",
        "movups [rsp + 0x50], xmm3",
        "movups [rsp + 0x60], xmm4",
        "movups [rsp + 0x70], xmm5",
        "call {choosing}",
        "movups xmm0, [rsp + 0x20]",
        "movups xmm1, [rsp + 0x30]",
        "movups xmm2, [rsp + 0x40]",
        "movups xmm3, [rsp + 0x50]",
        "movups xmm4, [rsp + 0x60]",
        "movups xmm5, [rsp + 0x70]",
        "add rsp, 0x88",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdx",
        "pop rcx",
        "pop rax",
        "popfq",
        "jmp qword ptr [rip + {engines}]",
        choosing = sym choosing,
        engines = sym CHOICE,
    )
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize, hooks: &'static Hooks) -> Result<bool, String> {
    const WHAT: &str = "the choice of the camera";
    let Some(p) = hooks.first_person.as_ref() else { return Ok(false) };
    STATE.store(base + p.view_state, Release);
    MODE_AT.store(p.view_mode_at, Release);
    // SAFETY: by contract; the hook keeps the function's registers and stack.
    unsafe { super::optional_before(base, &p.select, choice as *const () as usize, &CHOICE, WHAT) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_is_held_and_given_back() {
        let mut mode = 1u32;
        // SAFETY: a number of the test's.
        let mut choose = |seat| unsafe {
            hold(&mut mode, || seat);
            mode
        };
        assert_eq!(choose(false), 1);
        set(1);
        // (A second look does not take the 2 for the engine's.)
        assert_eq!([choose(false), choose(false)], [2, 2]);
        set(0);
        assert_eq!([choose(false), choose(false)], [1, 1]);
        set(2);
        assert_eq!([choose(false), choose(true), choose(true), choose(false)], [1, 2, 2, 1]);
        assert!(!on());
        assert_eq!(choose(true), 2);
        assert!(on());
        set(0);
        assert_eq!(choose(true), 1);
        assert!(!on());
    }
}
