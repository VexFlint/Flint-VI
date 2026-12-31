// VODKA Continued, 2026-12-27. Port dsh38 and skuzadev's optional pilot controls (9aee8837, ec6b44f7).
// SPDX-License-Identifier: GPL-3.0-or-later
//! Physical flight input. Keep the raw pad for panels and feedback.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::pad::{A, DOWN, LEFT_SHOULDER, PADS, PadState, RIGHT_SHOULDER, X};

const BUMPERS: u32 = LEFT_SHOULDER | RIGHT_SHOULDER;
const FLIGHT: u32 = BUMPERS | X | A;

static ACTIONS: AtomicU32 = AtomicU32::new(0);

pub(super) fn publish(actions: u32) {
    ACTIONS.store(actions, Ordering::Release);
}

pub(super) fn actions() -> [bool; 3] {
    let buttons = ACTIONS.load(Ordering::Acquire);
    [LEFT_SHOULDER, RIGHT_SHOULDER, A].map(|button| buttons & button != 0)
}

#[derive(Clone, Copy, Default)]
struct Wheel {
    x_held: bool,
    wheel_held_by_x: bool,
    wheel_open: bool,
    rb_held: bool,
    rb_wait_release: bool,
}

impl Wheel {
    /// GameInput uses the same positions for Xbox X/Y/RB and PlayStation
    /// Square/Triangle/R1. Keep the wheel opener held and require R1/RB to
    /// release before changing between yaw and the items tab.
    fn route(&mut self, buttons: &mut u32, fire_ready: bool, wheel_open: bool) -> u32 {
        let x_held = *buttons & X != 0;
        self.wheel_held_by_x = x_held && (self.wheel_held_by_x || (!wheel_open && !self.x_held));
        self.x_held = x_held;

        if self.wheel_open != wheel_open {
            self.rb_wait_release |= self.rb_held;
        }
        self.rb_held = *buttons & RIGHT_SHOULDER != 0;
        self.rb_wait_release &= self.rb_held;
        self.wheel_open = wheel_open;
        if self.rb_wait_release {
            *buttons &= !RIGHT_SHOULDER;
        }

        let actions = if wheel_open {
            *buttons &= !LEFT_SHOULDER;
            0
        } else {
            let actions = *buttons & (BUMPERS | if fire_ready { A } else { 0 });
            *buttons &= !(BUMPERS | X);
            actions
        };
        if self.wheel_held_by_x {
            *buttons = (*buttons & !X) | LEFT_SHOULDER;
        }
        actions
    }
}

#[derive(Default)]
pub(super) struct Routing {
    host: [Wheel; PADS],
    // Native input can select several PlayStation pads. Track the device
    // number, not report order, which can change between polls.
    hid: Vec<(u64, Wheel)>,
}

impl Routing {
    pub(super) fn forget_host(&mut self, slot: usize) {
        self.host[slot] = Wheel::default();
    }

    pub(super) fn reset(&mut self) {
        self.host = [Wheel::default(); PADS];
        self.hid.clear();
    }

    /// All buttons combine by OR. Only route the flight buttons the game
    /// actually received, keeping masked panel presses and other axes out.
    pub(super) fn route(
        &mut self,
        pad: &mut PadState,
        host: &[u32; PADS],
        reports: &[(u64, PadState)],
        wheel: Option<bool>,
        fire_ready: bool,
    ) -> u32 {
        let passed = pad.buttons;
        let Some(open) = wheel.filter(|_| passed & DOWN == 0 && passed & FLIGHT != 0) else {
            self.reset();
            return 0;
        };
        let mut actions = 0;
        let mut routed = passed & !FLIGHT;
        let mut apply = |state: &mut Wheel, raw: u32| {
            let mut buttons = raw & passed & FLIGHT;
            actions |= state.route(&mut buttons, fire_ready, open);
            routed |= buttons;
        };
        for (state, &buttons) in self.host.iter_mut().zip(host) {
            apply(state, buttons);
        }
        self.hid.retain(|(id, _)| reports.iter().any(|(live, _)| id == live));
        for &(id, reading) in reports {
            let i = self.hid.iter().position(|&(known, _)| known == id).unwrap_or_else(|| {
                self.hid.push((id, Wheel::default()));
                self.hid.len() - 1
            });
            apply(&mut self.hid[i].1, reading.buttons);
        }
        pad.buttons = routed;
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::{B, Y};
    use crate::playstation::{self, Sony};

    fn host_poll() -> impl FnMut(u32, bool) -> (u32, u32) {
        let mut routing = Routing::default();
        move |buttons, open| {
            let mut pad = PadState { buttons, right_x: 0.6, ..PadState::default() };
            let actions = routing.route(&mut pad, &[buttons, 0, 0, 0], &[], Some(open), true);
            assert_eq!(pad.right_x, 0.6);
            (pad.buttons, actions)
        }
    }

    #[test]
    fn wheel_owner_and_right_bumper_release_survive_transitions() {
        let mut poll = host_poll();
        assert_eq!(poll(X, false), (LEFT_SHOULDER, 0));
        assert_eq!(poll(X | BUMPERS | A | Y, true), (LEFT_SHOULDER | RIGHT_SHOULDER | A | Y, 0));
        assert_eq!(poll(LEFT_SHOULDER, true), (0, 0));
        assert_eq!(poll(BUMPERS, false), (0, BUMPERS));
        assert_eq!(poll(X | Y | RIGHT_SHOULDER, true), (X | Y, 0));
        assert_eq!(poll(X | Y, true), (X | Y, 0));
        assert_eq!(poll(X | RIGHT_SHOULDER, true), (X | RIGHT_SHOULDER, 0));
        assert_eq!(poll(X | RIGHT_SHOULDER, false), (0, 0));
        assert_eq!(poll(0, false), (0, 0));
        assert_eq!(poll(X | RIGHT_SHOULDER, false), (LEFT_SHOULDER, RIGHT_SHOULDER));
    }

    #[test]
    fn fire_keeps_confirm_and_cancel_and_respects_the_panel_mask() {
        let mut routing = Routing::default();
        let host = [A | B | LEFT_SHOULDER, RIGHT_SHOULDER, X, 0];
        for (wheel, fire, down, expected, actions) in [
            (None, true, FLIGHT | B, FLIGHT | B, 0),
            (Some(false), true, FLIGHT | B | DOWN, FLIGHT | B | DOWN, 0),
            (Some(false), false, FLIGHT | B, A | B | LEFT_SHOULDER, BUMPERS),
            (Some(false), true, FLIGHT | B, A | B | LEFT_SHOULDER, A | BUMPERS),
            (Some(false), true, BUMPERS | B, B, BUMPERS),
            (Some(false), true, 0, 0, 0),
        ] {
            let mut pad = PadState { buttons: down, left_trigger: 0.75, ..PadState::default() };
            assert_eq!(routing.route(&mut pad, &host, &[], wheel, fire), actions);
            assert_eq!((pad.buttons, pad.left_trigger), (expected, 0.75));
        }
    }

    #[test]
    fn dualsense_holds_follow_device_ids_across_reordering_and_disconnects() {
        for (bluetooth, offset) in [(false, 8), (true, 9)] {
            let read = |face: u8, shoulders: u8| {
                let mut bytes = [128; 16];
                bytes[0] = if bluetooth { 0x31 } else { 0x01 };
                bytes[offset] = face | 8;
                bytes[offset + 1] = shoulders;
                bytes[offset + 2] = 0;
                playstation::parse(Sony::DualSense, &bytes, bluetooth).unwrap()
            };
            let mut routing = Routing::default();
            let mut poll = |pads: &[(u64, PadState)], open| {
                let buttons = pads.iter().fold(0, |v, (_, p)| v | p.buttons);
                let mut pad = PadState { buttons, ..PadState::default() };
                let actions = routing.route(&mut pad, &[0; PADS], pads, Some(open), true);
                (pad.buttons, actions)
            };
            let square = read(0x10, 0);
            let cross_r1 = read(0x20, 2);
            assert_eq!(poll(&[(1, square), (2, cross_r1)], false), (LEFT_SHOULDER | A, RIGHT_SHOULDER | A));
            assert_eq!(poll(&[(2, cross_r1), (1, square)], true), (LEFT_SHOULDER | A, 0));
            assert_eq!(poll(&[(2, square)], true), (X, 0));
            assert_eq!(poll(&[(1, square)], true), (X, 0));
            assert_eq!(poll(&[], false), (0, 0));
        }
    }
}
