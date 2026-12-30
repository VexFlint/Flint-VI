// VODKA Continued, 2026-12-27. Port twinsticks' DualSense controls via skuzadev (9cc2bd79).
// SPDX-License-Identifier: GPL-3.0-or-later
// https://git.vodka.build/skuza/vodka/pulls/19
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/9cc2bd7907dc447c11ef1d5971b7ea66d53504de
//! Live controller options shared by the game input, HID and audio threads.
//! Use Normal's values and leave an unset option distinct from an explicit Off.

use std::sync::atomic::{AtomicU32, Ordering};

use larp_game::normal::ControllerOption;

/// No choice made: the default.
const NONE: u32 = u32::MAX;
/// The choices, as `f32` bits (none of which is [`NONE`]).
const COUNT: usize = ControllerOption::COUNT;
static CHOSEN: [AtomicU32; COUNT] = [const { AtomicU32::new(NONE) }; COUNT];

/// What was chosen; `None` leaves the default.
pub(crate) fn chosen(option: ControllerOption) -> Option<f32> {
    let bits = CHOSEN[option as usize].load(Ordering::Relaxed);
    (bits != NONE).then(|| f32::from_bits(bits))
}

/// Whether one of the switches is on.
pub(super) fn on(option: ControllerOption) -> bool {
    chosen(option) != Some(0.0)
}

/// Sets `option`, at once.
pub fn set(option: ControllerOption, value: Option<f32>) {
    CHOSEN[option as usize].store(value.filter(|v| v.is_finite()).map_or(NONE, f32::to_bits), Ordering::Relaxed);
    if option == ControllerOption::MuteButton && value != Some(1.0) {
        crate::speaker::unmute();
    }
}

/// Normal's vibration strength without an F10 override, from zero to one.
pub fn default_vibration_strength() -> f32 {
    crate::haptics::bluetooth::strength()
}

/// The connection requested before a saved menu selection, in menu order.
pub fn default_connection() -> u8 {
    use crate::playstation::Transport;
    match crate::playstation::default_link() {
        Transport::Auto => 0,
        Transport::Bluetooth => 1,
        Transport::Usb => 2,
    }
}

/// The launcher's strength without an F10 override.
pub fn default_trigger_strength() -> u8 {
    crate::ps5_trigger::default_strength()
}

/// The colour the controller would show comes from the launcher.
pub fn light_bar_fixed() -> bool {
    crate::playstation::configured_lightbar().is_some()
}

/// True when the title's trigger effects may be customized.
pub fn adaptive_triggers_available() -> bool {
    crate::playstation::hooks_enabled()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_launch_setting_and_reset_drops_the_override() {
        let test = concat!(module_path!(), "::defaults_follow_the_launch_setting_and_reset_drops_the_override");
        if !crate::alone(test, &[("LARP_DS_BT_HAPTICS", &"100%")]) {
            return;
        }
        use crate::haptics::usb::{motors, strength};
        use ControllerOption::*;
        assert_eq!(default_vibration_strength(), 0.5);
        set(HapticsBoost, Some(5.5));
        assert_eq!(strength(), 2.75);
        set(VibrationStrength, Some(0.0));
        assert_eq!(motors((65000, 1234), strength()), (0, 0));
        set(VibrationStrength, None);
        set(HapticsBoost, None);
        assert_eq!(strength(), 0.5);
    }

    #[test]
    fn an_explicit_off_survives_an_unrelated_setting_and_reset_restores_the_default() {
        if !crate::alone(concat!(module_path!(), "::an_explicit_off_survives_an_unrelated_setting_and_reset_restores_the_default"), &[]) {
            return;
        }
        use ControllerOption::*;
        assert!(on(LightBar));
        set(LightBar, Some(0.0));
        set(WantedStars, Some(1.0));
        assert!(!on(LightBar));
        set(LightBar, None);
        assert!(on(LightBar));
        set(WantedStars, Some(f32::NAN));
        assert_eq!(chosen(WantedStars), None);
    }
}
