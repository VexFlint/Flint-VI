// VODKA Continued, 2026-12-29. Adapt skuza-oss's optional camera and population controls (ad61e457, 225e47f8).
// VODKA Continued, 2026-12-28. Use the same rain fallback for the game and the menu.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! What is changed in the engine itself, apart from the functions that reached for the console (those are [`crate::render`]'s, [`crate::system`]'s
//! and the sound's): mistakes of its own that a PC brings out, sizes it has for one screen only, and what the player's settings ask of it.
//!
//! All of it is of one build of the game. Every change compares the bytes it replaces first; one that does not fit stops the start, for then the
//! program is not the one these tables are of.
use std::sync::atomic::AtomicUsize;
use std::sync::OnceLock;

use larp_game::hooks::{Function, Hooks};
use larp_loader::DetourError;

mod batches;
pub mod budget;
pub mod crowds;
pub mod effects;
pub mod first_person;
mod beside;
pub(crate) mod halves;
pub(crate) mod jobs;
mod latency;
pub(crate) mod order;
pub mod rain;
mod rain_range;
mod ranges;
pub(crate) mod reflections;
mod requests;
mod small;
mod tables;
mod textures;
pub mod threads;
mod uploads;
pub mod view_angle;
mod weather;

pub use small::leave_out_levels;

/// Where the engine has its functions and data.
pub fn places() -> Result<&'static Hooks, String> {
    larp_game::hooks::hooks(crate::title::BUILD).ok_or_else(|| "the engine: no table for this build of the game".into())
}

/// What a table must have for this build.
fn known<T>(entry: Option<T>, what: &str) -> Result<T, String> {
    entry.ok_or_else(|| format!("the engine: {what} is not in the table for this build"))
}

/// Puts `ours` before a function of the engine's, which can be called through `original` from then on.
///
/// # Safety
/// `f` is of the program mapped at `base`, of which nothing runs yet, and `ours` has the function's signature.
unsafe fn before(base: usize, f: &Function, ours: usize, original: &AtomicUsize, what: &str) -> Result<(), String> {
    // SAFETY: by contract; the bytes are compared.
    unsafe { larp_loader::detour(base + f.rva, f.entry, f.rip_relative, ours, original) }.map_err(|e| format!("the engine: {what} at +{:#x}: {e}", f.rva))
}

// Only a resource failure that leaves the original function intact can
// disable an optional control. A changed image or failed rollback stops startup.
fn optional_result(result: Result<(), DetourError>, what: &str) -> Result<bool, String> {
    match result {
        Ok(()) => Ok(true),
        Err(e @ (DetourError::NoRoom(_) | DetourError::Reach(_) | DetourError::Protect(_) | DetourError::Finish(_))) => {
            tracing::warn!("the engine: {what} unavailable: {e}");
            Ok(false)
        }
        Err(e) => Err(format!("the engine: {what}: {e}")),
    }
}

/// # Safety
/// As for [`before`]. Only for a control with a stock fallback.
unsafe fn optional_before(
    base: usize, f: &Function, ours: usize, original: &AtomicUsize, what: &str,
) -> Result<bool, String> {
    // SAFETY: the same checked installation as a required function.
    optional_result(unsafe { larp_loader::detour(base + f.rva, f.entry, f.rip_relative, ours, original) }, what)
}

/// Settings are read before installation. Keep those requests, then publish
/// what can take effect this run before the first input or settings frame.
#[derive(Clone, Copy)]
pub(crate) struct Gameplay {
    pub camera: bool,
    pub lens: bool,
    pub crowd: bool,
    pub traffic: bool,
}

static GAMEPLAY: OnceLock<Gameplay> = OnceLock::new();

pub(crate) fn gameplay() -> Gameplay {
    GAMEPLAY.get().copied().unwrap_or(Gameplay { camera: true, lens: true, crowd: true, traffic: true })
}

impl Gameplay {
    fn install(
        camera: bool,
        lens: impl FnOnce() -> Result<bool, String>,
        density: impl FnOnce() -> Result<(bool, bool), String>,
    ) -> Result<Self, String> {
        let lens = camera && lens()?;
        let (crowd, traffic) = density()?;
        Ok(Self { camera, lens, crowd, traffic })
    }

    pub(crate) fn notice(self, key: &str) -> Option<&'static str> {
        match key {
            "first_person" | "first_person_fov" if !self.camera => Some("First-person view is unavailable this run."),
            "first_person_fov" if !self.lens => Some("The game controls the field of view this run."),
            "crowd_density" if !self.crowd => Some("The game controls crowd density this run."),
            "traffic_density" if !self.traffic => Some("The game controls traffic density this run."),
            _ => None,
        }
    }
}

/// Changes some bytes of the engine's code.
///
/// # Safety
/// `rva` is in the program mapped at `base`, and nobody runs that code now.
unsafe fn change(base: usize, rva: usize, old: &[u8], new: &[u8], what: &str) -> Result<(), String> {
    // SAFETY: by contract; the bytes are compared.
    unsafe { larp_loader::patch(base + rva, old, new) }.map_err(|e| format!("the engine: {what} at +{rva:#x}: {e}"))
}

/// The calling thread's block of the program's thread-local data (nought: it has none).
pub(crate) fn thread_block() -> usize {
    let array: usize;
    // SAFETY: the thread's own pointer to its array of blocks.
    unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly, preserves_flags)) };
    match larp_loader::title_tls_index() {
        // SAFETY: the array has a place for every module with such data.
        Some(slot) if array != 0 => unsafe { ((array + slot as usize * 8) as *const usize).read() },
        _ => 0,
    }
}

/// Puts all of them in place.
///
/// # Safety
/// The program of this build ([`crate::title::BUILD`]) is mapped at `base` and nothing of it runs yet; the settings are loaded.
pub unsafe fn install(base: usize) -> Result<(), String> {
    let hooks = places()?;
    // SAFETY: by contract.
    unsafe {
        ranges::install(base, hooks)?;
        requests::install(base)?;
        tables::install(base, hooks)?;
        textures::install(base)?;
        reflections::install(base)?;
        small::install(base, hooks)?;
        jobs::install(base)?;
        uploads::install(base)?;
        batches::install(base)?;
        order::install(base, hooks)?;
        halves::install(base)?;
        effects::install(base)?;
        let controls = Gameplay::install(
            first_person::install(base, hooks)?,
            || view_angle::install(base),
            || crowds::install(base, hooks),
        )?;
        GAMEPLAY.set(controls).map_err(|_| "the engine: gameplay controls already installed")?;
        // A partly installed group must also discard its startup multiplier.
        if !controls.crowd {
            crowds::set_people(None);
        }
        if !controls.traffic {
            crowds::set_cars(None);
        }
        for key in ["first_person", "first_person_fov", "crowd_density", "traffic_density"] {
            if let Some(message) = controls.notice(key) {
                tracing::warn!(key, "{message}");
            }
        }
        rain_range::install(base, hooks)?;
        latency::install(base, hooks)?;
    }
    // Weather is opt-in. Rain follows the launcher unless the player overrides it in F10.
    weather::install(base);
    rain::install(base, weather::installed());
    tracing::info!("the engine: required changes are in place");
    Ok(())
}

#[cfg(test)]
mod gameplay_tests {
    use super::*;

    #[test]
    fn only_safe_resource_failures_leave_a_control_unavailable() {
        use DetourError::*;
        assert_eq!(optional_result(Ok(()), "camera"), Ok(true));
        for error in [NoRoom(0), Reach(0), Protect(0), Finish(0)] {
            assert_eq!(optional_result(Err(error), "camera"), Ok(false));
        }
        for error in [Stuck(0), OtherCode(0), Length(0), Displacement(0)] {
            assert!(optional_result(Err(error), "camera").is_err());
        }
    }

    #[test]
    fn only_the_camera_selector_can_enable_the_lens() {
        let off = Gameplay::install(false, || panic!("no camera"), || Ok((true, false))).unwrap();
        assert!(!off.camera && !off.lens && off.crowd && !off.traffic);
        assert_eq!(off.notice("first_person"), off.notice("first_person_fov"));
        let camera = Gameplay::install(true, || Ok(false), || Ok((false, true))).unwrap();
        assert!(camera.camera && !camera.lens && !camera.crowd && camera.traffic);
        assert!(camera.notice("first_person").is_none());
        assert!(camera.notice("first_person_fov").is_some());
        assert!(Gameplay::install(true, || Err("changed image".into()), || panic!("stopped")).is_err());
        assert!(Gameplay::install(true, || Ok(true), || Err("failed rollback".into())).is_err());
    }
}
