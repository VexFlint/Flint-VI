// VODKA Continued, 2026-12-28. Share the prompt override with the settings panel.
//! Which symbols the game's button prompts show: the caps of the keys, a PlayStation pad's, or the game's own.
//!
//! `LARP_PROMPTS` says it (`auto`, `keys`, `playstation`, `xbox`), else `Prompts` in `bindings.ini`. With `auto` they follow the device the
//! player used last, from one load of the pictures to the next.

use larp_game::prompts::Style;
use larp_game::prompts::hook::{self, Pick};
use larp_loader::LoadedImage;

use crate::mnk::{self, PromptMode};
use crate::pad::{LastInput, last_input};
use crate::{BUILD, mapped};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// By the device used last.
    Auto,
    Always(Style),
    /// The game's own pictures.
    Own,
}

/// What the switch `asked` for, or the setting without one it knows.
fn choice(asked: Option<&str>, setting: impl FnOnce() -> PromptMode) -> Choice {
    match asked.and_then(PromptMode::parse_env).unwrap_or_else(setting) {
        PromptMode::Auto => Choice::Auto,
        PromptMode::Keys => Choice::Always(Style::KeyCaps),
        PromptMode::PlayStation => Choice::Always(Style::PlayStation),
        PromptMode::Xbox => Choice::Own,
    }
}

/// F10 uses Normal's pad symbols even when gameplay shows keyboard icons.
pub fn pad_look_playstation() -> bool {
    let mode = PromptMode::from_env().unwrap_or_else(mnk::prompt_mode);
    let (sony, other) = mapped::connected();
    pad_look(mode, last_input(), sony, other)
}

fn pad_look(mode: PromptMode, last: Option<LastInput>, sony: bool, other: bool) -> bool {
    match mode {
        PromptMode::PlayStation => true,
        PromptMode::Xbox => false,
        _ if matches!(last, Some(LastInput::Pad)) && other => false,
        _ => sony || !other,
    }
}

/// The style of this moment. The game asks for it with every icon it draws, so nothing here may take long.
fn style_now() -> Option<Style> {
    let (sony, other) = mapped::connected();
    style(last_input(), sony, other, mnk::enabled())
}

/// The style for the device used last; before any was, for what is there.
fn style(last: Option<LastInput>, playstation_pad: bool, other_pad: bool, bindings: bool) -> Option<Style> {
    match last {
        Some(LastInput::KeyboardMouse) => Some(Style::KeyCaps),
        Some(LastInput::PlayStationPad) => Some(Style::PlayStation),
        Some(LastInput::Pad) => None,
        None if playstation_pad => Some(Style::PlayStation),
        None if other_pad || !bindings => None,
        None => Some(Style::KeyCaps),
    }
}

/// Has the game's pictures of the buttons drawn anew where the player's choice wants others.
///
/// # Safety
/// `image` is the game's program, mapped and bound, and nothing of it runs yet.
pub(crate) unsafe fn install(image: &LoadedImage) {
    if mnk::enabled() {
        larp_game::prompts::use_bound_keys(mnk::bound_keys());
    }
    let asked = std::env::var("LARP_PROMPTS").ok();
    let (styles, pick): (_, Pick) = match choice(asked.as_deref(), mnk::prompt_mode) {
        Choice::Own => return,
        Choice::Always(style) => (vec![style], Box::new(move || Some(style))),
        Choice::Auto => (
            vec![Style::KeyCaps, Style::PlayStation],
            Box::new(style_now),
        ),
    };
    let Some(build) = larp_game::identify(BUILD) else {
        tracing::warn!("prompts: this build's pictures are not known; the game shows its own");
        return;
    };
    // SAFETY: the caller's promise.
    match unsafe { hook::install(image, build.key_prompts, styles.clone(), pick) } {
        Ok(()) => tracing::info!(?styles, "prompts: ours beside the game's own"),
        Err(why) => tracing::warn!(%why, "prompts: the game shows its own"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_icons_follow_connected_pads_and_explicit_overrides() {
        use LastInput::*;
        for mode in [PromptMode::Auto, PromptMode::Keys] {
            assert!(pad_look(mode, None, false, false));
            assert!(pad_look(mode, Some(PlayStationPad), true, true));
            assert!(!pad_look(mode, Some(Pad), true, true));
            assert!(pad_look(mode, Some(Pad), true, false));
            assert!(!pad_look(mode, Some(PlayStationPad), false, true));
            assert!(pad_look(mode, Some(KeyboardMouse), true, true));
        }
        assert!(pad_look(PromptMode::PlayStation, Some(Pad), false, true));
        assert!(!pad_look(PromptMode::Xbox, Some(PlayStationPad), true, false));
    }

    #[test]
    fn the_switch_comes_before_the_setting() {
        let choice = |asked, setting| choice(asked, || setting);
        for (asked, wanted) in [
            (" Auto ", Choice::Auto),
            ("keys", Choice::Always(Style::KeyCaps)),
            ("PS", Choice::Always(Style::PlayStation)),
            ("xbox", Choice::Own),
            ("0", Choice::Own),
        ] {
            assert_eq!(choice(Some(asked), PromptMode::PlayStation), wanted);
        }
        for asked in [None, Some(""), Some("unknown")] {
            assert_eq!(choice(asked, PromptMode::Auto), Choice::Auto);
            assert_eq!(choice(asked, PromptMode::Keys), Choice::Always(Style::KeyCaps));
            assert_eq!(choice(asked, PromptMode::PlayStation), Choice::Always(Style::PlayStation));
            assert_eq!(choice(asked, PromptMode::Xbox), Choice::Own);
        }
    }

    /// The game asks with every icon in every frame, and listing the machine's devices takes far too long for that.
    #[test]
    fn windows_is_not_asked_for_its_devices() {
        if !crate::alone(concat!(module_path!(), "::windows_is_not_asked_for_its_devices"), &[("LARP_DUALSENSE", &"native")]) {
            return;
        }
        assert_eq!(last_input(), None);
        // One that Windows would not list is there, and goes again.
        crate::playstation::is_connected(true);
        assert_eq!(style_now(), Some(Style::PlayStation));
        crate::playstation::is_connected(false);
        assert_ne!(style_now(), Some(Style::PlayStation));
    }

    #[test]
    fn prompts_follow_the_device_used_last() {
        let every = [(false, false), (false, true), (true, false), (true, true)];
        for (playstation, other) in every {
            for bindings in [false, true] {
                let style = |last| style(last, playstation, other, bindings);
                assert_eq!(style(Some(LastInput::KeyboardMouse)), Some(Style::KeyCaps));
                assert_eq!(style(Some(LastInput::PlayStationPad)), Some(Style::PlayStation));
                assert_eq!(style(Some(LastInput::Pad)), None);
            }
        }
        // Nothing was used yet: what is there decides, a PlayStation pad first.
        let before = |playstation, other, bindings| style(None, playstation, other, bindings);
        assert_eq!(before(true, true, true), Some(Style::PlayStation));
        assert_eq!(before(false, true, true), None);
        assert_eq!(before(false, false, true), Some(Style::KeyCaps));
        assert_eq!(before(false, false, false), None);
    }
}
