// VODKA Continued, 2026-12-28. Share skuzadev's frame generation reports (06767b18, e64bf0c1).
// SPDX-License-Identifier: GPL-3.0-or-later
//! What F10 says about frame generation: whether the saved choice can run in
//! this session, the rate it is held to, and what the player can do instead.

use super::*;
use larp_gpu::HostMake;
use larp_overlay::generation::{self, Backend, Choice, MULTIPLIER, Report};
pub(super) use larp_overlay::generation::{GENERATOR, auto_label};

const UPSCALER: &str = "upscaler";
/// The value of the Upscaler row's DLSS choice.
const DLSS: f64 = 1.0;

/// DLSS is NVIDIA's: on any other GPU the choice is kept, but the game's own
/// upscaler runs. The tag says so while DLSS is the choice shown or saved. An
/// unknown make (the host not yet chosen) says nothing.
fn dlss_note(make: Option<HostMake>, dlss_chosen: bool) -> Report {
    if !dlss_chosen || matches!(make, None | Some(HostMake::Nvidia)) {
        return Report::default();
    }
    Report {
        tag: Some("NVIDIA only".into()),
        notice: Some("DLSS needs an NVIDIA RTX GPU. On this GPU the game's own upscaler is used instead.".into()),
        ..Report::default()
    }
}

pub(super) fn report(s: &State, key: &str) -> Report {
    if key == UPSCALER {
        let dlss = option(s, key).and_then(|opt| saved(s, opt)).is_some_and(|v| (v - DLSS).abs() < 1e-4);
        return dlss_note(larp_gpu::host_make(), dlss);
    }
    choice(s).map(|choice| generation::report(&s.menu.frame_gen, choice, key)).unwrap_or_default()
}

pub(super) fn facts(s: &State, key: &str) -> Vec<(String, String)> {
    generation::facts(&s.menu.frame_gen, key)
}

/// The generator's row stands on Auto.
pub(super) fn is_auto(s: &State, opt: &Opt) -> bool {
    opt.def.key == GENERATOR && saved(s, opt).is_none()
}

fn saved(s: &State, opt: &Opt) -> Option<f64> {
    let pick = s.menu.shown_index(Item::Option(opt.def.key)).or(opt.wanted);
    opt.env.as_ref().map(|e| e.1).or_else(|| pick.map(|i| opt.def.choices[i].value))
}

fn choice(s: &State) -> Option<Choice> {
    let generator = option(s, GENERATOR)?;
    let generated = saved(s, option(s, MULTIPLIER)?).unwrap_or(0.0);
    Some(Choice {
        rate: generated as u32 + 1,
        saved: saved(s, generator).and_then(Backend::from_setting),
        run: generator.written().and_then(Backend::from_setting),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a non-NVIDIA GPU with DLSS chosen is told so; NVIDIA, an unknown
    /// host and every other upscaler say nothing.
    #[test]
    fn dlss_choice_is_tagged_nvidia_only_off_nvidia() {
        for make in [HostMake::Amd, HostMake::Other] {
            let r = dlss_note(Some(make), true);
            assert_eq!(r.tag.as_deref(), Some("NVIDIA only"), "{make:?}");
            assert!(r.notice.as_deref().is_some_and(|n| n.contains("NVIDIA RTX")), "{make:?}");
            assert!(!r.blocked, "the choice stays selectable, it only falls back");
            assert_eq!(dlss_note(Some(make), false), Report::default(), "{make:?}, another choice");
        }
        for make in [Some(HostMake::Nvidia), None] {
            assert_eq!(dlss_note(make, true), Report::default(), "{make:?}");
        }
    }

    /// `DLSS` must be the value of the row's `dlss` choice, not just of a
    /// choice at that place: the tag follows the value.
    #[test]
    fn dlss_value_is_the_dlss_choice_of_the_upscaler_row() {
        let def = crate::settings::SETTINGS.iter().find(|d| d.key == UPSCALER).expect("upscaler row");
        let dlss = def.choices.iter().find(|c| c.text == "dlss").expect("dlss choice");
        assert!((dlss.value - DLSS).abs() < 1e-4);
        assert_eq!(def.choices.iter().filter(|c| (c.value - DLSS).abs() < 1e-4).count(), 1);
    }
}
