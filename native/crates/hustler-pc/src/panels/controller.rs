// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-27. Match Normal's shared View binding and split click (8cb94504, 9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// SPDX-License-Identifier: GPL-3.0-or-later
// https://git.vodka.build/skuza/vodka/pulls/19
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/8cb94504c5146be37b8916d68f2817874227627f
//! Normal's controller action rows. The menu keeps its original inputs.
use super::menu::{Is, Item, Leaf};
use crate::settings::controller;
use hustler_input::{mnk, remap};

use super::catalog::{PadAction, PAD_ACTIONS};
use super::catalog_source::Set;

// Stable identities for focus and save feedback. Several seats share
// the same visible label. Labels, hints and binding targets come from Normal.
const KEYS: [&str; PAD_ACTIONS.len()] = [
    "Foot / Sprint / Confirm",
    "Foot / Jump / Climb",
    "Foot / Crouch",
    "Foot / Look behind",
    "Foot / Enter vehicle",
    "Foot / Interact",
    "Foot / D-pad left",
    "Foot / Fire",
    "Foot / Aim",
    "Foot / Reload / Cancel",
    "Foot / Weapon wheel",
    "Foot / Take cover",
    "Drive / Accelerate",
    "Drive / Brake",
    "Drive / Handbrake",
    "Drive / Horn",
    "Drive / Fire from vehicle",
    "Drive / Weapon wheel",
    "Drive / Look behind",
    "Drive / Radio",
    "Drive / Headlights",
    "Drive / Exit vehicle",
    "Fly / Throttle / Accelerate",
    "Fly / Yaw left",
    "Fly / Yaw right",
    "Fly / Fire",
    "Fly / Landing gear",
    "Fly / Exit aircraft",
    "Drone / Drone up",
    "Drone / Drone down",
    "Boat / Accelerate",
    "Boat / Brake",
    "Boat / Boat jump",
    "Boat / Horn",
    "Boat / Fire from boat",
    "Boat / Look behind",
    "Boat / Exit boat",
    "Foot / Swim faster",
    "All / Phone",
    "All / Quick navigation",
    "All / Map",
    "All / Pause menu",
];

fn target(action: PadAction, (yaw, fire): (bool, bool)) -> usize {
    // Some title builds support bumper yaw without the matching fire hook.
    if action.set == Some(Set::Fly) && if action.button == 5 { fire } else { yaw } {
        action.with_bumper_yaw().button
    } else {
        action.button
    }
}

fn display(layout: &remap::Layout, seat: Option<usize>, button: usize, split: bool) -> String {
    let sources = |set| remap::presses(layout, set).map(|to| to == button);
    let selected = sources(seat.unwrap_or_default());
    if seat.is_none() && (1..layout.len()).any(|s| sources(s) != selected) {
        return "Varies by seat".into();
    }
    let mut names = selected.iter().enumerate().filter(|&(_, &on)| on).map(|(i, _)| remap::name(i, split));
    let Some(first) = names.next() else { return "Unbound".into() };
    match names.count() {
        0 => first.into(),
        n => format!("{first} +{n}"),
    }
}

pub(super) fn leaf(split: bool) -> Leaf {
    let hint = remap::capture_help(split);
    let layout = controller::layout();
    let flight = mnk::aircraft_pad_layout();
    let mut items: Vec<_> = PAD_ACTIONS.iter().copied().zip(KEYS).map(|(a, key)| {
        let button = target(a, flight);
        let seat = a.set.map(|set| set as usize);
        let value = display(&layout, seat, button, split);
        let unavailable = a.set == Some(Set::Fly) && a.button == 5 && flight == (true, false);
        Item {
            style: Default::default(),
            key,
            label: a.words.label,
            about: if unavailable { "Aircraft fire is unavailable with bumper yaw on this build. Turn bumper yaw off for the original controls.".into() } else { a.words.about.into() },
            when: None,
            is: if unavailable { Is::Unavailable("Unavailable") } else { Is::Pad { seat, button, value, hint } },
        }
    }).collect();
    for (key, label, about) in [
        ("reset_pad", "Reset all buttons", "Restore action buttons in every seat. Keep separate Edge choices."),
        ("follow_pad", "Use desktop buttons", "Use desktop action buttons in every seat. Keep separate Edge choices."),
    ] {
        if key == "follow_pad" && !controller::has_desktop() {
            continue;
        }
        items.push(Item::new(key, label, about, None, Is::Does));
    }
    Leaf { name: "Controller", items }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_refreshes_both_the_button_and_its_capture_hint() {
        let layout = [[0; 16]; 5];
        for split in [false, true, false] {
            assert_eq!(display(&layout, None, 14, split).contains("Right click"), split);
            assert_eq!(display(&layout, None, 15, split).contains("Left click"), split);
            assert_eq!(remap::capture_help(split).contains("Menu"), split);
        }
    }

    #[test]
    fn all_actions_have_distinct_keys_and_flight_follows_the_available_routes() {
        assert_eq!(Set::ALL.map(|s| s as usize), [0, 1, 2, 3, 4]);
        for (i, (action, key)) in PAD_ACTIONS.iter().zip(KEYS).enumerate() {
            assert!(!KEYS[..i].contains(&key));
            let seat = action.set.map_or("All".into(), |set| format!("{set:?}"));
            assert_eq!(key, format!("{seat} / {}", action.words.label));
            assert!(action.button < 16);
        }
        let flight = |modes| PAD_ACTIONS.iter().copied().filter(|a| a.set == Some(Set::Fly)).map(|a| target(a, modes)).collect::<Vec<_>>();
        assert_eq!(flight((false, false)), [7, 2, 1, 5, 8, 3]);
        assert_eq!(flight((true, false)), [7, 4, 5, 5, 8, 3]);
        assert_eq!(flight((true, true)), [7, 4, 5, 0, 8, 3]);
        let mut layout = [[0; 16]; 5];
        layout[3][14] = 16;
        assert_eq!(display(&layout, None, 14, false), "Varies by seat");
        assert_eq!(display(&layout, Some(3), 14, false), "Unbound");
    }
}
