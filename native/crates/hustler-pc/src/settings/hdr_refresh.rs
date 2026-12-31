// VODKA Continued, 2026-12-28. Adapt the Normal HDR startup refresh from skuzadev, somacoder and hodenbaer (1c0235c5).
// SPDX-License-Identifier: GPL-3.0-or-later
//! The title can miss its initial HDR calibration. Ask its settings manager for
//! a one-frame change and restore the observed value without saving the step.
//! Like Normal, avoid stepping while the title has a pending change.
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::{Acquire, Relaxed, Release}};

const DONE: u8 = 0;
const WAITING: u8 = 1;
const GIVEN: u8 = 2;
const BACK: u8 = 3;

pub(super) const KEY: &str = "hdr_black_level";

pub(super) struct Refresh {
    phase: AtomicU8,
    from: AtomicU32,
}

pub(super) static STARTUP: Refresh = Refresh::new();

fn stepped(level: u32) -> u32 {
    if level < 100 { level + 1 } else { level - 1 }
}

impl Refresh {
    pub(super) const fn new() -> Self {
        Self { phase: AtomicU8::new(DONE), from: AtomicU32::new(0) }
    }

    pub(super) fn start(&self, requested: bool, flag: Option<&str>) {
        let disabled = flag.is_some_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"));
        self.phase.store(if requested && !disabled { WAITING } else { DONE }, Release);
    }

    pub(super) fn due(&self, ready: impl FnOnce() -> bool) -> bool {
        match self.phase.load(Acquire) {
            WAITING => ready(),
            GIVEN | BACK => true, // Restore even if the display has since switched to SDR.
            _ => false,
        }
    }

    pub(super) fn finish(&self) {
        self.phase.store(DONE, Release);
    }

    /// Called with the settings lock held. User changes have priority. Other
    /// pending edits can share the restore, but should settle before starting.
    pub(super) fn next(&self, level: u32, edits: &[&str]) -> Option<u32> {
        if edits.contains(&KEY) {
            self.finish();
            return None;
        }
        match self.phase.load(Acquire) {
            WAITING if !edits.is_empty() => None,
            WAITING if level <= 100 => {
                self.from.store(level, Relaxed);
                self.phase.store(GIVEN, Release);
                Some(stepped(level))
            }
            GIVEN if level == stepped(self.from.load(Relaxed)) => {
                // Some title paths apply directly without calling our hook.
                self.phase.store(BACK, Release);
                None
            }
            BACK => {
                let from = self.from.load(Relaxed);
                self.finish();
                (level == stepped(from)).then_some(from)
            }
            _ => {
                // The title declined the change or supplied its own value.
                self.finish();
                None
            }
        }
    }

    /// Preserve the title's original default and prevent an existing profile
    /// from immediately undoing the single temporary frame.
    pub(super) fn applying(&self, was: f64, user_edit: bool) -> (f64, Option<f64>) {
        let phase = self.phase.load(Acquire);
        if !matches!(phase, GIVEN | BACK) { return (was, None); }
        let from = self.from.load(Relaxed);
        let to = f64::from(stepped(from));
        let original = if was == to { f64::from(from) } else { was };
        if user_edit {
            self.finish();
            return (original, None);
        }
        if phase == GIVEN {
            if original == f64::from(from) {
                self.phase.store(BACK, Release);
                return (original, Some(to));
            }
            self.finish();
        }
        (original, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_opt_in_active_output_and_continuous_world_frames() {
        let step = Refresh::new();
        for value in ["0", " OFF ", "false", "No"] {
            step.start(true, Some(value));
            assert!(!step.due(|| panic!("disabled")));
        }
        step.start(false, None);
        assert!(!step.due(|| panic!("SDR")));
        step.start(true, None);
        assert!(!step.due(|| false));
        assert!(step.due(|| true));
        assert_eq!(step.next(50, &["gamma"]), None);
        assert!(step.due(|| true));
        assert_eq!(step.next(101, &[]), None);
        assert!(!step.due(|| true));
    }

    #[test]
    fn all_levels_return_after_one_applied_step_even_if_hdr_stops() {
        for from in 0..=100 {
            let step = Refresh::new();
            step.start(true, Some("on"));
            let to = step.next(from, &[]).unwrap();
            assert!(to <= 100 && from.abs_diff(to) == 1);
            assert_eq!(step.applying(to.into(), false), (from.into(), Some(to.into())));
            assert!(step.due(|| false));
            assert_eq!(step.next(to, &["gamma"]), Some(from));
            assert!(!step.due(|| true));
        }
    }

    #[test]
    fn missed_callbacks_refusals_and_other_writers_do_not_lose_edits() {
        let step = Refresh::new();
        let begin = || {
            step.start(true, None);
            assert_eq!(step.next(50, &[]), Some(51));
        };
        begin();
        assert_eq!(step.next(51, &[]), None);
        assert_eq!(step.next(51, &[]), Some(50));
        begin();
        assert_eq!(step.next(50, &[]), None);
        assert!(!step.due(|| true));
        begin();
        assert_eq!(step.applying(50.0, false), (50.0, Some(51.0)));
        assert_eq!(step.next(65, &[]), None);
        begin();
        assert_eq!(step.applying(65.0, false), (65.0, None));
        assert!(!step.due(|| true));
        begin();
        assert_eq!(step.applying(51.0, true), (50.0, None));
        assert!(!step.due(|| true));
        begin();
        assert_eq!(step.next(51, &[KEY]), None);
        assert!(!step.due(|| true));
    }
}
