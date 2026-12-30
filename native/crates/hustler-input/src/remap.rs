// VODKA Continued, 2026-12-27. Match Normal's shared View binding and split click (8cb94504, 9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// SPDX-License-Identifier: GPL-3.0-or-later
// https://git.vodka.build/skuza/vodka/pulls/19
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/8cb94504c5146be37b8916d68f2817874227627f
//! Physical button assignments. Keep each press on its original action
//! until release. Menu input, keyboard buttons and scripts stay independent.
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use crate::pad::*;

/// The pad's buttons in the menu's order: their bits, then L2 and R2.
pub(super) const BUTTONS: [(u32, bool, bool); 16] = [
    (A, false, false),
    (B, false, false),
    (X, false, false),
    (Y, false, false),
    (LEFT_SHOULDER, false, false),
    (RIGHT_SHOULDER, false, false),
    (0, true, false),
    (0, false, true),
    (LEFT_STICK, false, false),
    (RIGHT_STICK, false, false),
    (UP, false, false),
    (DOWN, false, false),
    (LEFT, false, false),
    (RIGHT, false, false),
    (MENU, false, false),
    (VIEW, false, false),
];

const COUNT: usize = BUTTONS.len();
const NAMES: [&str; COUNT] = [
    "Cross / A", "Circle / B", "Square / X", "Triangle / Y", "L1 / LB", "R1 / RB", "L2 / LT", "R2 / RT", "L3 / LS",
    "R3 / RS", "D-Pad Up", "D-Pad Down", "D-Pad Left", "D-Pad Right", "Options / Menu", "Create / Share / Touchpad / View",
];
const L2: usize = 6;
const R2: usize = 7;

/// What button `at` (in the order of [`BUTTONS`]) is called.
pub fn name(at: usize, split: bool) -> &'static str {
    match (at, split) {
        (14, true) => "Options / Right click / Menu",
        (15, true) => "Create / Share / Left click / View",
        _ => NAMES.get(at).copied().unwrap_or_default(),
    }
}

/// Which physical clicks the controller capture will accept right now.
pub fn capture_help(split: bool) -> &'static str {
    if split {
        "Create, Share or a left touchpad click binds View. A right touchpad click binds Menu."
    } else {
        "Create on DualSense, Share on DualShock 4 and a touchpad click all bind View."
    }
}

/// A trigger below this is let go.
const REST: f32 = 0.05;
/// A trigger that presses a button does so from the first on, until it is back
/// under the second.
const PRESS: f32 = 0.5;
const LIFT: f32 = 0.3;

/// Which of [`BUTTONS`] `pad` holds, a bit each in their order: what F10
/// binds a button's row to.
pub fn held(pad: &PadState) -> u16 {
    (0..COUNT)
        .filter(|&at| match BUTTONS[at] {
            (_, true, _) => pad.left_trigger >= PRESS,
            (_, _, true) => pad.right_trigger >= PRESS,
            (buttons, ..) => pad.buttons & buttons != 0,
        })
        .fold(0, |all, at| all | 1 << at)
}


/// Foot, drive, boat, fly, drone. Zero means the button is unassigned.
/// Until a seat has an explicit choice, it inherits the entire foot row.
pub type Layout = [[u8; COUNT]; 5];

pub fn presses(layout: &Layout, set: usize) -> [usize; COUNT] {
    let row = if layout[set] == [0; COUNT] { &layout[0] } else { &layout[set] };
    std::array::from_fn(|i| match row[i] {
        1..=16 => usize::from(row[i] - 1),
        _ => i,
    })
}

// A changed seat fits in one atomic load. The default path avoids a seat
// lookup, a HUD read and the per-device scans. A held press keeps its target.
static ROWS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static MODE: AtomicU8 = AtomicU8::new(0);

pub fn publish(layout: &Layout) {
    let pack = |row: [usize; COUNT]| row.iter().rev().fold(0u64, |bits, &to| bits << 4 | to as u64);
    let foot = pack(presses(layout, 0));
    let mut mode = u8::from(foot != pack(std::array::from_fn(|i| i)));
    for (set, row) in ROWS.iter().enumerate() {
        let buttons = pack(presses(layout, set));
        if buttons != foot {
            mode = 2;
        }
        row.store(buttons, Ordering::Release);
    }
    MODE.store(mode, Ordering::Release);
}

fn wanted(mode: u8) -> [usize; COUNT] {
    use crate::vehicle::Seat;
    let set = if mode == 2 {
        match crate::vehicle::controller_seat() {
            Seat::Driver => 1,
            Seat::BoatDriver => 2,
            Seat::AircraftPilot => 3,
            Seat::DronePilot => 4,
            Seat::None | Seat::Passenger => 0,
        }
    } else {
        0
    };
    let bits = ROWS[set].load(Ordering::Acquire);
    std::array::from_fn(|i| ((bits >> (4 * i)) & 15) as usize)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Held {
    #[default]
    No,
    /// Down, pressing this one of [`BUTTONS`] until it is let go.
    As(usize),
    /// Down since F10 was open: a button given another press does nothing until
    /// it is let go.
    Passed,
}

#[derive(Default)]
pub(super) struct Remap {
    held: [Held; COUNT],
    /// Whether L2 and R2 are pulled far enough to press a button.
    pulled: [bool; 2],
}

/// Each HID report has a device ID. Two pads may press the same button
/// in different seats or in opposite orders across polls.
#[derive(Default)]
pub(super) struct Routing {
    host: [Remap; PADS],
    hid: Vec<(u64, Remap)>,
    draining: bool,
}

impl Routing {
    pub(super) fn forget_host(&mut self, slot: usize) {
        self.host[slot] = Remap::default();
    }

    pub(super) fn active(&self) -> bool {
        self.draining || MODE.load(Ordering::Acquire) != 0
    }

    pub(super) fn route(
        &mut self,
        pads: &mut [Option<PadState>; PADS],
        reports: &mut [(u64, PadState)],
        masked: u32,
        out: bool,
    ) {
        let mode = MODE.load(Ordering::Acquire);
        let wanted = if mode == 0 { std::array::from_fn(|i| i) } else { wanted(mode) };
        let world = std::cell::OnceCell::new();
        let gameplay = || *world.get_or_init(crate::mouselook::pad_gameplay);
        let mut held = false;
        let mut one = |state: &mut Remap, pad: &mut PadState| {
            held |= pad.buttons != 0 || pad.left_trigger > REST || pad.right_trigger > REST;
            let given = PadState { buttons: pad.buttons & !masked, ..*pad };
            if let Some(value) = state.apply(pad, Some(given), out, gameplay, &wanted) {
                *pad = value;
            }
        };
        for (slot, state) in pads.iter_mut().zip(&mut self.host) {
            if let Some(pad) = slot {
                one(state, pad);
            } else {
                *state = Remap::default();
            }
        }
        self.hid.retain(|(id, _)| reports.iter().any(|(live, _)| live == id));
        for (id, pad) in reports {
            let i = self.hid.iter().position(|(known, _)| known == id).unwrap_or_else(|| {
                self.hid.push((*id, Remap::default()));
                self.hid.len() - 1
            });
            one(&mut self.hid[i].1, pad);
        }
        self.draining = held;
    }
}

impl Remap {
    /// `pad` as the title gets it. `real` is what the pad holds, `pad` what F10
    /// left of it, none while the title gets no input: `menu` if F10 is open.
    /// `wanted` is what each button presses for this seat.
    pub(super) fn apply(
        &mut self,
        real: &PadState,
        pad: Option<PadState>,
        menu: bool,
        gameplay: impl Fn() -> bool,
        wanted: &[usize; COUNT],
    ) -> Option<PadState> {
        let level = |pad: &PadState, at: usize| if at == L2 { pad.left_trigger } else { pad.right_trigger };
        let down = |pad: &PadState, at: usize| {
            let (buttons, l2, r2) = BUTTONS[at];
            if l2 || r2 { level(pad, at) > REST } else { pad.buttons & buttons != 0 }
        };
        for at in 0..COUNT {
            if !down(real, at) {
                self.held[at] = Held::No;
            } else if menu {
                self.held[at] = Held::Passed;
            } else if let Some(pad) = &pad {
                if !down(pad, at) {
                    // F10 closed with it.
                    self.held[at] = Held::Passed;
                } else if self.held[at] == Held::No {
                    let to = wanted[at];
                    self.held[at] = Held::As(if to == at || !gameplay() { at } else { to });
                }
            }
        }
        for (at, pulled) in [L2, R2].into_iter().zip(&mut self.pulled) {
            *pulled = level(real, at) >= if *pulled { LIFT } else { PRESS };
        }
        let presses = |at: usize| match self.held[at] {
            Held::As(to) => Some(to),
            Held::No | Held::Passed => (wanted[at] == at).then_some(at),
        };
        let own = (0..COUNT).all(|at| presses(at) == Some(at));
        let raw = pad?;
        if own {
            return pad;
        }
        let mut out = raw;
        for at in (0..COUNT).filter(|&at| presses(at) != Some(at)) {
            match at {
                L2 => out.left_trigger = 0.0,
                R2 => out.right_trigger = 0.0,
                _ => out.buttons &= !BUTTONS[at].0,
            }
        }
        for at in 0..COUNT {
            let Some(to) = presses(at).filter(|&to| to != at && down(&raw, at)) else { continue };
            let trigger = at == L2 || at == R2;
            let (buttons, l2, r2) = BUTTONS[to];
            if !trigger || l2 || r2 || self.pulled[at - L2] {
                out.buttons |= buttons;
            }
            // A trigger for the other keeps how far it is pulled.
            let pull = if trigger { level(&raw, at) } else { 1.0 };
            if l2 {
                out.left_trigger = out.left_trigger.max(pull);
            }
            if r2 {
                out.right_trigger = out.right_trigger.max(pull);
            }
        }
        Some(out)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_binding_names_follow_both_halves_of_the_pad() {
        assert_eq!(name(15, false), "Create / Share / Touchpad / View");
        assert_eq!(name(14, false), "Options / Menu");
        assert_eq!(name(15, true), "Create / Share / Left click / View");
        assert_eq!(name(14, true), "Options / Right click / Menu");
        for at in 0..14 {
            assert_eq!(name(at, true), name(at, false));
        }
        assert_eq!(name(16, true), "");
    }

    #[test]
    fn hold_keeps_its_action_and_a_panel_press_waits_for_release() {
        let mut remap = Remap::default();
        let mut route = |buttons, to, menu, world| {
            let real = PadState { buttons, ..PadState::REST };
            let mut row = std::array::from_fn(|i| i);
            row[0] = to;
            remap.apply(&real, Some(real), menu, || world, &row).unwrap().buttons
        };
        assert_eq!(route(A, 1, false, true), B);
        assert_eq!(route(A, 2, false, false), B);
        assert_eq!(route(A, 2, true, false), 0);
        assert_eq!(route(A, 2, false, true), 0);
        assert_eq!(route(0, 2, false, true), 0);
        assert_eq!(route(A, 2, false, true), X);
        assert_eq!(route(0, 2, false, false), 0);
        assert_eq!(route(A, 2, false, false), A);
    }

    #[test]
    fn trigger_thresholds_and_analog_travel_survive_the_swap() {
        let mut remap = Remap::default();
        let mut row = std::array::from_fn(|i| i);
        row.swap(L2, 0);
        let mut pull = |left_trigger| {
            let real = PadState { left_trigger, ..PadState::REST };
            remap.apply(&real, Some(real), false, || true, &row).unwrap().buttons
        };
        for (level, want) in [(0.4, 0), (0.5, A), (0.31, A), (0.29, 0), (0.0, 0)] {
            assert_eq!(pull(level), want);
        }
        row.swap(L2, 0);
        row.swap(L2, R2);
        let real = PadState { left_trigger: 0.6, ..PadState::REST };
        assert_eq!(held(&real), 1 << L2);
        let out = remap.apply(&real, Some(real), false, || true, &row).unwrap();
        assert_eq!((out.left_trigger, out.right_trigger), (0.0, 0.6));
    }
}
