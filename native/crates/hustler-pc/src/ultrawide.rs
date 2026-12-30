// VODKA Continued, 2026-12-28. Adapt Sinkleberg's Native resolution support from #446.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/2b9d225b324ad83f509d78e513712018cde08bbd
//! VI-Ultrawide by outcome. Keep the mode list, frame settings and UI
//! budget tied to the same validated launch target.

use std::path::{Path, PathBuf};

/// Only publish a target after the image and every required patch agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UltrawideTarget {
    pub output: (u32, u32),
    pub ui: (u32, u32),
}

static TARGET: std::sync::OnceLock<UltrawideTarget> = std::sync::OnceLock::new();

pub(crate) fn ultrawide_target() -> Option<UltrawideTarget> {
    TARGET.get().copied()
}

/// The optional map hooks can use a separate UI plane on Series X once
/// the host has successfully sized both back-buffer sets.
static UI_PLANE: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();

pub(crate) fn approve_ui_plane(ui: (u32, u32)) {
    let small = std::env::var("LARP_CONSOLE").is_ok_and(|v| v.trim().eq_ignore_ascii_case("series-s"));
    if !small && larp_ultrawide::enable_ui_plane() {
        let _ = UI_PLANE.set(ui);
    }
}

pub(crate) fn approved_ui_plane() -> Option<(u32, u32)> {
    UI_PLANE.get().copied()
}

#[derive(Debug, PartialEq, Eq)]
enum ResolutionPath {
    Title,
    Preset((u32, u32)),
    Ini,
}

fn resolution_path(requested: Option<(u32, u32)>, toggled: bool) -> ResolutionPath {
    match requested {
        Some((w, h)) if larp_game::settings::title_lists(w, h) => ResolutionPath::Title,
        Some(size) => ResolutionPath::Preset(size),
        None if toggled => ResolutionPath::Ini,
        None => ResolutionPath::Title,
    }
}

/// # Safety
/// The native program has passed the build check and no title code is running.
pub(crate) unsafe fn start_ultrawide(game_dir: &Path, info: &larp_pe::ImageInfo) -> Option<larp_ultrawide::Started> {
    let requested = std::env::var("LARP_RESOLUTION").ok().and_then(|v| larp_game::settings::output_choice(&v));
    let custom = match resolution_path(requested, std::env::var("LARP_ULTRAWIDE").is_ok_and(|s| s.trim() == "1")) {
        ResolutionPath::Title => return None,
        ResolutionPath::Preset(size) => Some(size),
        ResolutionPath::Ini => None,
    };
    let dir = std::env::var_os("VODKA_NATIVE_ULTRAWIDE_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("ultrawide")))?;
    // SAFETY: the hash was checked in start, and info describes the original sections.
    let started = unsafe {
        larp_ultrawide::start_native_at(dir, game_dir.to_owned(), custom, crate::system::window::first_screen, (info.timestamp, info.size_of_image))
    };
    tracing::info!(resolution = ?started.res, patching = started.patching, "VI-Ultrawide by outcome");
    Some(started)
}

static STRETCH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

pub(crate) fn stretch() -> bool {
    STRETCH.get().copied().unwrap_or(false)
}

pub(crate) fn settle_ultrawide(started: larp_ultrawide::Started) {
    let _ = STRETCH.set(started.stretch);
    if larp_ultrawide::settle() && started.patching && let Some(output) = started.res {
        let _ = TARGET.set(UltrawideTarget { output, ui: started.ui.unwrap_or(output) });
    } else if started.res.is_some() {
        eprintln!("VI-Ultrawide could not apply the requested resolution. Using a listed size.");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn presets_take_precedence_over_the_ini_and_fit_the_native_pools() {
        use super::{ResolutionPath::*, resolution_path};
        use larp_game::settings::{SETTINGS, size_of, title_lists};
        let resolution = SETTINGS.iter().find(|s| s.key == "resolution").unwrap();
        for toggled in [false, true] {
            for choice in resolution.choices {
                let (w, h) = size_of(choice.value);
                let expected = if title_lists(w, h) { Title } else { Preset((w, h)) };
                assert_eq!(resolution_path(Some((w, h)), toggled), expected);
                assert!(larp_ultrawide::host_covers_size((w, h)));
                let (uw, uh) = larp_ultrawide::ui_size((w, h));
                assert!(uw <= 16384 && uh <= 16384);
                // The interface follows the picture to within one rounded pixel.
                assert!((uw * h).abs_diff(uh * w) <= w.max(h), "{w}x{h}: {uw}x{uh}");
                if w * 9 == h * 32 {
                    assert_eq!((uw, uh), (7680, 2160));
                }
            }
        }
        assert_eq!(resolution_path(None, false), Title);
        assert_eq!(resolution_path(None, true), Ini);
    }
}
