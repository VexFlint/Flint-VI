// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// VODKA Continued, 2026-12-27. The shader that stays is adapted from Darner aa6a3bd0 by TrustNo1 (GPL-3.0-or-later).
//! The small changes: one function, one jump, one number each.
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

use larp_game::hooks::Hooks;
use larp_game::settings::ScreenEffect;

use crate::render::dlss;

/// The engine's function that chooses who makes the picture as large as the screen.
static UPSCALER: AtomicUsize = AtomicUsize::new(0);

/// On the smaller console it chooses a program (7) of which there is only the console's. The engine's own (6) does it then.
extern "system" fn upscaler() -> u32 {
    // SAFETY: the function whose place this took.
    let engine: extern "system" fn() -> u32 = unsafe { std::mem::transmute(UPSCALER.load(Acquire)) };
    match engine() {
        7 => 6,
        other => other,
    }
}

/// So many levels coarser than the engine asks for are the textures of the files.
static COARSER: AtomicU32 = AtomicU32::new(0);

/// The finest `levels` levels of every texture stay in the files, near and far.
pub fn leave_out_levels(levels: u32) {
    COARSER.store(levels.min(3), Relaxed);
}

/// In place of the engine's choice of how fine a texture is wanted: 3 (the finest) to 0, one less with every threshold that its distance (squared)
/// reaches. Each is one level.
extern "system" fn level(distance: f32, thresholds: *const f32, count: u32, scale: f32) -> u32 {
    let distance = distance * scale;
    let thresholds = if count == 0 {
        &[]
    } else {
        // SAFETY: the engine's own `count` numbers.
        unsafe { std::slice::from_raw_parts(thresholds, count as usize) }
    };
    // (What cannot be compared counts as reached, as in the engine's.)
    let passed = thresholds.iter().position(|&t| t > distance).unwrap_or(thresholds.len());
    3u32.saturating_sub(passed as u32).saturating_sub(COARSER.load(Relaxed))
}

/// The probes that light is gathered with have two grids: rays go out from one, and the filters behind them work on another that may be finer. How
/// far apart the second one's are is the quality's own number, but no more than a limit; and the engine writes the outcome over the limit (+0x6b4dc88).
/// The limit is 32, which is what every quality has but the finest, with 8. So once the finest had been chosen the second grid stayed at 8 for good,
/// sixteen times as many probes as rays go out for: shade was dark and dotted, and frames took half as long again. The limit is a number in the code now.
/// (No console lets anybody choose while the game runs.)
mod probes {
    pub(super) const LIMIT_READ: usize = 0x01EE_803F;
    // mov r15d, [rip + ..]
    pub(super) const HAS: [u8; 7] = [0x44, 0x8B, 0x3D, 0x42, 0x5C, 0xC6, 0x04];
    // mov r15d, 32; nop
    pub(super) const GETS: [u8; 7] = [0x41, 0xBF, 32, 0, 0, 0, 0x90];
}

/// When a setting changes that its pictures depend on, the engine makes what it draws with anew. One of its shaders (the pointer at +0x84dca20) it frees
/// at once and makes another. But every frame takes that pointer along when it is put together (+0x7b50da), and other threads record it later: a frame on
/// its way at that moment draws with memory that belongs to somebody else by then, a crash at +0x5387667. So the old one stays: some kilobytes for every
/// such change, and nothing in play.
mod shared_shader {
    /// The call that empties it, and the one that gives its 64 bytes back.
    pub(super) const FREED: usize = 0x0328_F9A1;
    pub(super) const HAS: [u8; 21] = [
        0x48, 0x89, 0xF1, // mov rcx, rsi
        0xE8, 0x87, 0x06, 0xD2, 0x01, // call +0x4fb0030
        0xBA, 0x40, 0, 0, 0, // mov edx, 40h
        0x48, 0x89, 0xF1, // mov rcx, rsi
        0xE8, 0x7A, 0xC7, 0xB0, 0x01, // call +0x4d9c130
    ];
    /// Past both calls, to where the pointer is set to nothing.
    pub(super) const GETS: [u8; 21] = {
        let mut to = HAS;
        (to[0], to[1], to[2]) = (0xEB, HAS.len() as u8 - 2, 0x90);
        to
    };
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize, hooks: &'static Hooks) -> Result<(), String> {
    let mode = super::known(hooks.upscaler_mode, "the choice of the upscaler")?;
    let band = super::known(hooks.stream_band, "the textures' levels")?;
    let turn = super::known(hooks.turn_limit, "the camera's turn")?;
    // SAFETY: by contract.
    unsafe {
        // Reflections need the same reset boundary even without DLSS.
        super::before(base, &mode.reset_sizes, dlss::resets as *const () as usize, &dlss::RESETS, "the sizes of the pictures")?;
        dlss::request_at(base + mode.reset_request);
        if dlss::prepare() {
            dlss::caps_at(base + mode.caps);
            super::before(base, &mode.render_size, dlss::size as *const () as usize, &dlss::SIZE, "the size for AMD's upscaler")?;
            super::before(base, &mode.pick, dlss::mode as *const () as usize, &dlss::MODE, "the choice of the upscaler")?;
        } else {
            super::before(base, &mode.pick, upscaler as *const () as usize, &UPSCALER, "the choice of the upscaler")?;
        }
        larp_loader::replace(base + band.rva, band.entry, level as *const () as usize)
            .map_err(|e| format!("the engine: the textures' levels at +{:#x}: {e}", band.rva))?;
        // It holds the camera's turn between two frames down to a few degrees, so what it says of where things moved is far too little in a fast
        // turn. (Found by SASKOMANDO: SAS CNF LARP LAUNCHER 1.4.2, GPL-3.0.)
        super::change(base, turn.rva, turn.old, turn.new, "the camera's turn")?;
        super::change(base, probes::LIMIT_READ, &probes::HAS, &probes::GETS, "how far apart the light's probes are")?;
        super::change(base, shared_shader::FREED, &shared_shader::HAS, &shared_shader::GETS, "a shader that is drawn with")?;
    }
    if !crate::settings::screen_effect_kept(ScreenEffect::AimVignette) {
        // The dark edges when the player aims or moves fast: both jumps around them are always taken. (Found by TrustNo1 and ZiZc3: Darner, GPL-3.0.)
        let edges = super::known(hooks.aim_vignette.as_ref(), "the dark edges")?;
        for (jump, (rva, code)) in edges.jumps().into_iter().zip(edges.guards) {
            // SAFETY: the engine's code, which nobody runs yet.
            if unsafe { std::slice::from_raw_parts((base + rva) as *const u8, code.len()) } != code {
                return Err(format!("the engine: the dark edges at +{rva:#x} are others"));
            }
            let old = &code[code.len() - 2..];
            // SAFETY: by contract: `jne` becomes `jmp` to the same place.
            unsafe { super::change(base, jump, old, &[0xEB, old[1]], "the dark edges") }?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textures_are_as_fine_as_the_engine_asks_less_what_the_player_leaves_out() {
        let t = [100.0, 400.0, 1600.0];
        let levels = |scale| [0.0, 99.0, 100.0, 400.0, 1e9, f32::NAN].map(|d| level(d, t.as_ptr(), 3, scale));
        assert_eq!(levels(1.0), [3, 3, 2, 1, 0, 0]);
        assert_eq!(levels(4.0), [3, 2, 1, 0, 0, 0]);
        assert_eq!(level(5.0, std::ptr::null(), 0, 1.0), 3);
        leave_out_levels(1);
        assert_eq!(levels(1.0), [2, 2, 1, 0, 0, 0]);
        leave_out_levels(0);
    }

    #[test]
    fn a_shader_frames_still_draw_with_is_not_freed() {
        use shared_shader::{GETS, HAS};
        assert_eq!((GETS[0], 2 + usize::from(GETS[1])), (0xEB, HAS.len()), "the jump ends behind both calls");
        assert_eq!(GETS[3..], HAS[3..]);
    }

    #[test]
    fn a_program_of_the_consoles_is_never_chosen() {
        extern "system" fn chosen<const N: u32>() -> u32 {
            N
        }
        let ours = |engine: extern "system" fn() -> u32| {
            UPSCALER.store(engine as *const () as usize, Release);
            upscaler()
        };
        assert_eq!([ours(chosen::<7>), ours(chosen::<6>), ours(chosen::<2>)], [6, 6, 2]);
    }
}
