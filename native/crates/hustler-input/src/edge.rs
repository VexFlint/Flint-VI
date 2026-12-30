// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
// SPDX-License-Identifier: GPL-3.0-or-later
// https://git.vodka.build/skuza/vodka/pulls/19
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/8cb94504c5146be37b8916d68f2817874227627f
//! A DualSense Edge rear button adds its assigned button to the real pad.
//! Keep raw bits on each connection. Apply the current assignment to a copy
//! before device selection and gameplay remapping, including after live edits.
use std::sync::atomic::{AtomicU8, Ordering};

use larp_game::settings::EdgeButton;
use crate::{pad::PadState, playstation, remap::BUTTONS};

static CHOICES: [AtomicU8; 4] = [const { AtomicU8::new(0) }; 4];

pub fn set(button: EdgeButton, choice: u8) {
    CHOICES[button as usize].store(choice, Ordering::Release);
}

/// The product ID has already passed Sony::of. In short Bluetooth reports
/// these bits are a packet counter, even on an Edge.
pub(crate) fn buttons(product: u16, report: &[u8], bluetooth: bool) -> Option<u8> {
    let at = match (product, report.first()?, bluetooth) {
        (0x0df2, 0x01, false) => 10,
        (0x0df2, 0x31, true) => 11,
        _ => return None,
    };
    Some(report.get(at)? & 0xf0)
}

pub fn unavailable() -> Option<&'static str> {
    if playstation::mode() == playstation::Mode::Off {
        Some("HID input off")
    } else if !playstation::edge_ready() {
        Some("No Edge report")
    } else {
        None
    }
}

pub(crate) fn add(state: &mut PadState, held: u8) {
    if held == 0 {
        return;
    }
    use EdgeButton::*;
    for (mask, key) in [(0x10, LeftFn), (0x20, RightFn), (0x40, LeftPaddle), (0x80, RightPaddle)] {
        if held & mask == 0 {
            continue;
        }
        let choice = CHOICES[key as usize].load(Ordering::Acquire);
        if let Some(&(buttons, left, right)) = BUTTONS.get(usize::from(choice.wrapping_sub(1))) {
            state.buttons |= buttons;
            if left {
                state.left_trigger = 1.0;
            }
            if right {
                state.right_trigger = 1.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_edges_full_reports_supply_extra_buttons() {
        let mut report = [0xff; 78];
        for (id, bluetooth, at) in [(1, false, 10), (0x31, true, 11)] {
            report[0] = id;
            for len in 0..=at {
                assert_eq!(buttons(0x0df2, &report[..len], bluetooth), None);
            }
            assert_eq!(buttons(0x0df2, &report, !bluetooth), None);
            for product in [0x0ce6, 0x09cc, 0x0ba0] {
                assert_eq!(buttons(product, &report, bluetooth), None);
            }
            for bits in 0..=255 {
                report[at] = bits;
                assert_eq!(buttons(0x0df2, &report, bluetooth), Some(bits & 0xf0));
            }
        }
    }

    #[test]
    fn simultaneous_buttons_add_to_real_input_and_release_independently() {
        use EdgeButton::*;
        let raw = PadState { buttons: crate::pad::X, left_trigger: 0.25, ..PadState::default() };
        let read = |bits| {
            let mut pad = raw;
            add(&mut pad, bits);
            (pad.buttons, pad.left_trigger, pad.right_trigger)
        };
        let x = crate::pad::X;
        let a = crate::pad::A;
        let b = crate::pad::B;
        set(LeftFn, 1);
        set(RightFn, 2);
        set(LeftPaddle, 7);
        set(RightPaddle, 8);
        assert_eq!(read(0xf0), (x | a | b, 1.0, 1.0));
        assert_eq!(read(0x90), (x | a, 0.25, 1.0));
        assert_eq!(read(0x60), (x | b, 1.0, 0.0));
        assert_eq!(read(0), (x, 0.25, 0.0));
        set(LeftFn, 16);
        for (split, want) in [
            (None, crate::pad::VIEW),
            (Some(false), crate::pad::MENU),
            (Some(true), crate::pad::VIEW | crate::pad::MENU),
        ] {
            let mut pad = PadState { buttons: crate::pad::VIEW, ..raw };
            playstation::apply_report_buttons(&mut pad, Some(0x30), split);
            assert_eq!(pad.buttons, want | b);
        }
        set(LeftFn, 3);
        assert_eq!(read(0x10), (x, 0.25, 0.0));
        for value in [17, 255, 0] {
            for key in [LeftFn, RightFn, LeftPaddle, RightPaddle] {
                set(key, value);
            }
            assert_eq!(read(0xf0), (x, 0.25, 0.0));
        }
    }
}
