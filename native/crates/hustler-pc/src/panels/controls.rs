// VODKA Continued, 2026-12-27. Share Normal's F10 catalog, controls and layout with Native.
// VODKA Continued, 2026-12-27. Port Catts1's optional keyboard walk via CAT (e5f57700).
// VODKA Continued, 2026-12-27. Port dsh38 and skuzadev's optional pilot controls (9aee8837, ec6b44f7).
// VODKA Continued, 2026-12-27. Adapt ash's keyboard gas ramp via skuzadev (bcf39640).
// VODKA Continued, 2026-12-27. Route overlay and first-person keys from native settings.
//! Keys and mouse on the menu: what `bindings.ini` says, each as an [`Item`], and what a change does to it (the input's own functions write the file
//! and go by it from the next frame on).
use std::path::PathBuf;
use hustler_input::{AutoCenterMode, mnk};
use larp_overlay::settings::Control;

use super::catalog::{self, Id};
use super::menu::{Is, Item};
include!("../../../../../crates/larp-hle/src/settings/menu/fields.rs");

const RESET: &str = "ResetDefaults";

pub(super) fn key(id: Id) -> &'static str {
    match id {
        Id::Bind(i) => mnk::CONTROLS[i].key,
        Id::ResetDefaults => RESET,
        Id::AimSensitivity => "AimSensitivity",
        Id::StickSensitivity => "StickSensitivity",
        Id::InvertY => "InvertY",
        Id::SprintMode => "SprintMode",
        Id::KeyboardDriving => "KeyboardDriving",
        Id::VehicleAutoCenter => "VehicleAutoCenter",
        Id::GasRamp => "GasRiseMs",
        Id::NativeActions => "NativeActions",
        Id::AircraftBumperYaw => "AircraftBumperYaw",
        Id::AircraftTenkeyless => "AircraftTenkeyless",
        Id::WheelWeaponSwitch => "WheelWeaponSwitch",
        Id::AutoPadLayout => "AutoPadLayout",
        Id::PromptStyle => "Prompts",
    }
}

// Keep fractions from a hand-edited file visible until the player
// chooses another step. Index zero always represents 10 percent.
fn walk_choices(scale: f32) -> (Vec<String>, usize) {
    let percent = (scale * 100.0).round() as usize;
    let mut labels: Vec<_> = (10..=100).map(|v| format!("{v}%")).collect();
    if scale != percent as f32 / 100.0 {
        let at = labels.len();
        labels.push(format!("{scale} (custom)"));
        return (labels, at);
    }
    (labels, percent - 10)
}


fn ids() -> impl Iterator<Item = Id> {
    catalog::groups(catalog::Tab::Controls).iter().flat_map(|group| group.items).filter_map(|row| {
        if let catalog::Item::Control(id) = *row { Some(id) } else { None }
    })
}

pub(super) const OFF: &str = "Keyboard and mouse controls are off.";

fn fixed(id: Id) -> Option<&'static str> {
    if id != Id::PromptStyle { return None; }
    let Field::Stepper { names, .. } = entry(id).2 else { return None };
    names.get(mnk::PromptMode::from_env()? as usize).copied()
}

pub(super) fn item(id: Id) -> Item {
    let (label, about) = words(id);
    let is = if let Some(value) = fixed(id) {
        Is::Fixed { value: value.into(), by: "LARP_PROMPTS" }
    } else {
        match id {
            Id::ResetDefaults => Is::Does,
            Id::Bind(_) => Is::Key(mnk::format_binding(key(id))),
            _ => Is::Control { id, at: index(id) },
        }
    };
    let next = id == Id::PromptStyle || (id == Id::VehicleAutoCenter && !hustler_input::auto_center_hook_active());
    let mut item = Item::new(key(id), label, about, next.then_some("Next start"), is);
    if next && let Some((prompts, center)) = mnk::started_with() {
        item.style.started = Some(if id == Id::PromptStyle { prompts as usize } else { center as usize });
    }
    item.style.control = Some(id);
    item
}

pub(super) fn walk() -> Item {
    let (of, at) = walk_choices(mnk::walk_scale());
    let mut item = Item::new("WalkScale", "Walk speed", "How far the movement keys push the stick while holding Walk on foot.",
        None, Is::One { of, at });
    item.style.kind = Some(catalog::Kind::Slider);
    item
}

pub(super) fn has(name: &str) -> bool {
    name == "WalkScale" || ids().any(|id| key(id) == name)
}

fn save(id: Id, edit: impl FnOnce() -> Save) -> Result<(), String> {
    if fixed(id).is_some() {
        return Err("The environment fixes this value.".into());
    }
    if !mnk::enabled() {
        return Err(OFF.into());
    }
    edit().map(|_| ())
}

pub(super) fn set(name: &str, to: usize) -> Result<(), String> {
    if name == "WalkScale" {
        return match to {
            0..=90 => mnk::set_walk_scale(10 + to as u8).map(|_| ()),
            91 => Ok(()), // leave a custom fraction intact
            _ => Err("Invalid walk speed.".into()),
        };
    }
    let id = ids().find(|&id| key(id) == name).ok_or_else(|| format!("Unknown control {name}"))?;
    apply(id, to)
}

pub(super) fn bind(key: &str, to: Option<u8>) -> Result<(), String> {
    mnk::set_binding(key, to).map(|_| ())
}

pub(super) fn told(key: &str) -> Result<(), String> {
    if key == RESET { reset(Id::ResetDefaults) } else { Err(format!("Unknown control {key}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_of_the_steps_is_what_is_set() {
        assert_eq!([0.0, 0.0022, 0.0023, 1.0].map(|v| nearest(AIM_SENS_STEPS, v)), [0, 7, 7, 12]);
        assert!(AIM_SENS_STEPS.is_sorted() && STICK_SENS_STEPS.is_sorted());
    }

    #[test]
    fn walk_speed_keeps_custom_fractions_and_the_whole_percent_range() {
        assert!(has("WalkScale") && !has("Walk"));
        assert!(mnk::CONTROLS.iter().any(|m| m.key == "Walk" && m.default_text == "none"));
        for percent in 10..=100 {
            let (labels, at) = walk_choices(percent as f32 / 100.0);
            assert_eq!(labels.len(), 91);
            assert_eq!(at + 10, percent);
            assert_eq!(labels[at], format!("{percent}%"));
        }
        let (labels, at) = walk_choices(0.375);
        assert_eq!(labels[at], "0.375 (custom)");
        assert_eq!((labels[27].as_str(), labels[28].as_str()), ("37%", "38%"));
    }

    #[test]
    fn keyboard_gas_choices_match_the_launcher() {
        assert_eq!(GAS_RAMP_STEPS.map(gas_ramp_for), [0, 1, 2, 3, 4, 5]);
        assert_eq!([1, 400, 401, 699, 5000].map(gas_ramp_for), [1, 1, 2, 3, 5]);
        assert!(has("GasRiseMs") && !has("GasFallMs"));
    }

    #[test]
    fn pilot_switches_and_keys_use_distinct_controls() {
        assert!(has("AircraftBumperYaw") && has("AircraftTenkeyless"));
        for key in ["AircraftRollLeft", "AircraftRollRight", "AircraftFire"] {
            assert!(!has(key) && mnk::CONTROLS.iter().any(|entry| entry.key == key));
        }
    }

    #[test]
    fn each_has_a_name_of_its_own() {
        let names: std::collections::HashSet<_> = ids().map(key).chain(["WalkScale"]).chain(mnk::CONTROLS.iter().map(|m| m.key)).chain([RESET]).collect();
        assert_eq!(names.len(), ids().count() + 1 + mnk::CONTROLS.len() + 1);
        assert!(has("InvertY") && !has("LT"));
        assert!(set("LT", 0).is_err() && set("InvertY", 2).is_err() && told("InvertY").is_err());
    }
}
