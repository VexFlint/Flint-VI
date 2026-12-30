// VODKA Continued, 2026-12-27. Port twinsticks' DualSense controls via skuzadev (9cc2bd79).
// SPDX-License-Identifier: GPL-3.0-or-later
// https://git.vodka.build/skuza/vodka/pulls/19
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/9cc2bd7907dc447c11ef1d5971b7ea66d53504de
//! Native adapter for the trigger reports, originally ported from
//! lobomfz/VIctory-xmem#273. Share Normal's PS5 encoding and force curves
//! from Chris346logo/dualsense-ps5-parity 1.3 (GPL-3.0-or-later).

#[path = "../../../../crates/larp-hle/src/modules/gameinput/ps5_trigger.rs"]
mod effects;

use effects::Intensity;
use larp_game::normal::ControllerOption;
use crate::{dualsense::chosen, playstation::{Trigger, Triggers}, vehicle::TriggerPlace};

/// The title can send an unsupported parameter. In that case keep the
/// previous effect, as the PS5 controller library does.
pub(super) fn title_effect(kind: i32, values: &[u8; 16]) -> Option<Trigger> {
    effects::encode(effects::decode(kind, values)?)
}

pub(super) fn default_strength() -> u8 {
    static DEFAULT: std::sync::LazyLock<Intensity> = std::sync::LazyLock::new(|| {
        Intensity::parse(larp_core::switch::word("LARP_DS_TRIGGER_STRENGTH", &["strong", "medium", "weak", "off"]))
    });
    DEFAULT.level()
}

fn strength(option: ControllerOption) -> Option<Intensity> {
    chosen(option).map(|level| Intensity::from_level(level.round() as u8))
}

/// A passenger or wheelchair still uses the on-foot pair. An unreadable
/// seat falls back to the global strength for both triggers.
fn sides(place: TriggerPlace) -> (Intensity, Intensity) {
    use ControllerOption::*;
    let main = strength(TriggerStrength).unwrap_or_else(|| Intensity::from_level(default_strength()));
    let (left, right) = match place {
        TriggerPlace::OnFoot => (AimTrigger, ShootTrigger),
        TriggerPlace::Driving => (BrakeTrigger, GasTrigger),
        TriggerPlace::Unsure => return (main, main),
    };
    (strength(left).unwrap_or(main), strength(right).unwrap_or(main))
}

fn apply(raw: Triggers, place: TriggerPlace, gameplay: bool) -> Triggers {
    let (left, right) = sides(place);
    let level = chosen(ControllerOption::AlwaysOnStiffness).unwrap_or(0.0).round().clamp(0.0, 10.0) as u8;
    let stiffness = (level != 0 && gameplay).then(|| effects::stiffness(level));
    let one = |raw: Trigger, strength| {
        let scaled = effects::scale_encoded(raw, strength);
        match stiffness {
            Some(stiff) if matches!(raw[0], 0 | 0x05) => stiff,
            Some(stiff) => effects::stiffer(scaled, stiff),
            None => scaled,
        }
    };
    Triggers { left: one(raw.left, left), right: one(raw.right, right) }
}

pub(super) fn scaled(raw: Triggers) -> Triggers {
    let seat = crate::seat::now();
    apply(raw, seat.place, seat.gameplay && !crate::held_out())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dualsense::set;

    #[test]
    fn changing_seats_scales_the_original_effect_without_losing_the_global_default() {
        let test = concat!(module_path!(), "::changing_seats_scales_the_original_effect_without_losing_the_global_default");
        if !crate::alone(test, &[("LARP_DS_TRIGGER_STRENGTH", &"medium")]) {
            return;
        }
        use ControllerOption::*;
        use TriggerPlace::*;
        let effect = effects::encode(effects::Trigger::Feedback { position: 0, strength: 6 }).unwrap();
        let raw = Triggers { left: effect, right: effect };
        assert_eq!(sides(Unsure), (Intensity::MEDIUM, Intensity::MEDIUM));
        set(TriggerStrength, Some(10.0));
        set(AimTrigger, Some(0.0));
        set(ShootTrigger, Some(20.0));
        set(GasTrigger, Some(0.0));
        assert_eq!(apply(raw, Unsure, true), raw);
        let foot = apply(raw, OnFoot, true);
        assert_eq!(foot.left, [0; 11]);
        assert_eq!(effects::zone_levels(&foot.right), [8; 10]);
        let drive = apply(raw, Driving, true);
        assert_eq!(drive.left, effect);
        assert_eq!(drive.right, [0; 11]);
        set(TriggerStrength, None);
        assert_eq!(sides(Driving), (Intensity::MEDIUM, Intensity::OFF));
        set(AlwaysOnStiffness, Some(5.0));
        let free = Triggers::default();
        let stiff = apply(free, OnFoot, true);
        assert_ne!(stiff.left, [0; 11]);
        assert_eq!(stiff.left, stiff.right);
        assert_eq!(apply(free, OnFoot, false), free);
    }
}
