// VODKA Continued, 2026-12-28. Reuse the in-game definitions including menu scale.
// SPDX-License-Identifier: GPL-3.0-or-later
//! Normal's catalog runs on Native's key list. The controller set numbers
//! correspond to hustler_input::remap, including the two aircraft sets.
pub(super) use hustler_input::mnk;
pub(super) const EXTRA_BINDINGS: &[super::catalog::Item] = &[super::catalog::bind("Walk")];
pub(super) use larp_game::normal::{Choice, Page, SETTINGS, Setting};
use larp_game::normal::MENU_SETTINGS;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Set { Foot, Drive, Boat, Fly, Drone }

#[cfg(test)]
impl Set {
    pub(super) const ALL: [Self; 5] = [Self::Foot, Self::Drive, Self::Boat, Self::Fly, Self::Drone];
}

pub(super) fn adaptive_triggers_available() -> bool {
    hustler_input::dualsense::adaptive_triggers_available()
}

/// Native has no path tracing yet, so its F10 never shows that tab.
pub(super) fn path_tracing() -> bool {
    false
}

#[cfg(test)]
pub(super) fn tracing_words(_: super::catalog::Line) -> (&'static str, &'static str) {
    unreachable!("native never shows the path tracing tab")
}

pub(super) fn definitions() -> impl Iterator<Item = &'static Setting> {
    larp_game::normal::SETTINGS.iter().chain(MENU_SETTINGS)
}

/// The makes of card the shared catalog tells apart, as `larp_gpu::HostMake` in the normal renderer.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HostMake {
    Nvidia,
    Amd,
    Other,
}
