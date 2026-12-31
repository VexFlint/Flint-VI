// Flint, 2026-12-31. Use Normal's pause menu rows (Settings PC and Exit Game) in Native.
//! Our rows in the game's own pause menu: the settings panel, and the end of the game.
//!
//! The rows and the hook they are heard through are Normal's files. Every place they change is compared first; one that does not fit leaves the
//! menu as the game has it, and the game starts all the same.
use larp_loader::LoadedImage;

#[path = "../../../../../crates/larp-hle/src/settings/pause.rs"]
mod rows;
#[path = "../../../../../crates/larp-hle/src/scriptevents.rs"]
mod scriptevents;

/// What the rows ask of us.
mod pause_host {
    pub(super) use super::scriptevents::register;
    pub(super) use crate::panels::show as open_settings;
    pub(super) use crate::system::{end as exit_game, language as locale_name};
}

/// # Safety
/// `image` is the program of this build ([`crate::title::BUILD`]), of which nothing runs yet.
pub(crate) unsafe fn install(image: &LoadedImage) {
    // SAFETY: by contract. The rows are heard through the event hook, so without it there are none.
    let placed = unsafe { scriptevents::install(image).and_then(|()| rows::install(image)) };
    match placed {
        Ok(()) => tracing::info!("pause menu: our rows are in place"),
        Err(why) => tracing::warn!("pause menu: without our rows: {why}"),
    }
}
