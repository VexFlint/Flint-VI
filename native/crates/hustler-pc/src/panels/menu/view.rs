// VODKA Continued, 2026-12-29. Show camera and density fallbacks (skuza-oss, ad61e457, 225e47f8).
// VODKA Continued, 2026-12-28. Report tomk134's raw reflection quality requirement (3417f477).
// VODKA Continued, 2026-12-28. Report TAAU overrides for Normal's Render scale (ce75e9b6).
// VODKA Continued, 2026-12-28. Cover the game's sync interval from Normal (ce75e9b6).
// VODKA Continued, 2026-12-28. Match skuza-oss's XeSS startup overrides (8c65543e) in Native.
// VODKA Continued, 2026-12-28. Apply the desktop's NVIDIA package policy to Play native (ciborg900 #448).
// VODKA Continued, 2026-12-28. Pass the desktop profile's frame generation choices to Native.
// VODKA Continued, 2026-12-28. Match Normal's Reflex and Anti-Lag 2 controls and live feedback in Native F10.
// VODKA Continued, 2026-12-28. Adapt skuzadev's Series S DLAA guard (bc10254c) to Native's checked render pools.
// VODKA Continued, 2026-12-28. Keep Native image quality preferences editable and report the last recorded upscaling pass.
// VODKA Continued, 2026-12-28. Verify Sinkleberg's Native sharpening (#454) with FSR and XeSS.
// VODKA Continued, 2026-12-28. Port Neural Rendering controls by amazedturnip via skuzadev to Sinkleberg's #445.
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's smooth lamp shadows (83340ca1, e4df26cc) to Native.
// VODKA Continued, 2026-12-28. Make Sinkleberg's Reflex Frame Warp (#452) switchable in Native F10.
// VODKA Continued, 2026-12-28. Share HDR calibration from skuzadev, somacoder and hodenbaer (1c0235c5).
// VODKA Continued, 2026-12-27. Share Normal's F10 catalog, controls and layout with Native.
// SPDX-License-Identifier: GPL-3.0-or-later
//! Use Normal's measured rows for drawing, scrolling and pointer hit testing.
use super::*;
use super::super::{Pane, catalog, fit, pane};
use crate::{render::framegen, settings};
use larp_overlay::generation::{self, Backend, Choice, GENERATOR, MULTIPLIER, Report};
use hustler_input::{mnk, remap};
use larp_overlay::{Limiter, SettingsView, Theme, Vram};
use larp_overlay::settings::{Control, Info, PadLook, Row, Setting, Status, Tag, Target};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Visual {
    shown: Option<(SettingsView, fit::Fit, [u32; 2])>,
    mapping: Vec<Option<usize>>,
    scroll: [f32; 7],
    pub(super) hover: Option<Target>,
    pub(super) reveal: bool,
    drag: Option<Drag>,
    sampled: Option<Instant>,
    neural: Option<String>,
    feedback: Option<(&'static str, String)>,
    playstation: bool,
    stats: (Option<f32>, Option<Vram>),
    fps_sample: Option<(Instant, u64)>,
}

fn settings_fps(last: &mut Option<(Instant, u64)>, now: Instant, frames: u64) -> Option<f32> {
    let (at, count) = last.replace((now, frames))?;
    let seconds = now.saturating_duration_since(at).as_secs_f32();
    (seconds > 0.0 && seconds <= 2.0).then(|| frames.saturating_sub(count) as f32 / seconds)
}

fn driver_feedback(key: &str) -> String {
    if let Some(why) = settings::held_for_raw(key) {
        return why.into();
    }
    match key {
        "raw_reflections" => settings::raw_notice().unwrap_or_default().into(),
        "full_reflections" if settings::raw_armed() => "Raw reflections keep full detail until the next start.".into(),
        "reflection_quality" if settings::raw_armed() => "Raw reflections keep Reflections at Ultra for this run. Your choice is saved.".into(),
        "full_reflections" | "reflection_quality" => String::new(),
        "scaling_mode" => crate::render::dlss::taau_status().into(),
        "reflex" => crate::render::reflex::status(),
        "anti_lag" => crate::render::antilag::status(),
        "ray_regeneration" => crate::render::rr::amd::status(),
        _ => crate::render::dlss::feedback::status(key),
    }
}

impl Visual {
    fn neural_changed(&self, read: impl FnOnce() -> String) -> bool {
        self.neural.as_ref().is_some_and(|drawn| *drawn != read())
    }

    fn feedback_changed(&self, read: impl FnOnce(&str) -> String) -> bool {
        self.feedback.as_ref().is_some_and(|(key, drawn)| *drawn != read(key))
    }

    // Hit targets refer to the last painted rows. A save or hotplug
    // can rebuild that list before another pointer event is drained.
    pub(super) fn invalidate(&mut self) {
        self.shown = None;
        self.hover = None;
        self.drag = None;
        self.mapping.clear();
    }
}

fn generation_report(state: &MenuState, choice: Choice, key: &str) -> Report {
    let Some(rate) = state.forced_xess.filter(|_| matches!(key, MULTIPLIER | GENERATOR)) else {
        return generation::report(&state.live, choice, key);
    };
    // F10 still edits the profile. Diagnose the session's actual request,
    // including a lower device limit, even while previewing another provider.
    let forced = Choice { rate, saved: Some(Backend::Xess), run: Some(Backend::Xess) };
    let mut report = generation::report(&state.live, forced, key);
    let why = format!("LARP_XESS_FG requests XeSS {rate}x.");
    report.notice = Some(match report.notice {
        Some(advice) => format!("{why} {advice}"),
        None => format!("{why} Remove it and restart to use saved settings."),
    });
    report.tag.get_or_insert_with(|| "Environment".into());
    report.applies = Some("Without override");
    report
}

impl Item {
    // Zero in a row means Reset to the launch profile. The provider
    // stepper is ordered Auto, DLSS, FSR, XeSS. The rate starts at Off (1).
    fn generation_value(&self, at: usize) -> u32 {
        if self.key == GENERATOR && !self.style.order.is_empty() {
            self.style.index(at) as u32
        } else if at == 0 {
            self.style.default.unwrap_or(0) as u32
        } else {
            at as u32
        }
    }

    fn control(&self, listening: bool, armed: bool, layout: &remap::Layout, look: PadLook, generation: &MenuState) -> Control {
        let choice = |value, index: usize, count: usize| match self.style.kind {
            Some(Kind::Switch) => Control::Switch(index != 0),
            Some(Kind::Fixed) => Control::Fixed(value),
            Some(Kind::Slider) => Control::Slider {
                value, fraction: index as f32 / count.saturating_sub(1).max(1) as f32,
            },
            _ => Control::Stepper { value, index, count },
        };
        match &self.is {
            Is::Control { id, at } => controls::control(*id, (*at != controls::index(*id)).then_some(*at), false),
            Is::One { of, at } => {
                let actual = if *at == 0 { self.style.default.unwrap_or(0) } else { *at };
                if let Some(on) = self.style.on {
                    return Control::Switch(actual == on);
                }
                let mut value = of.get(actual).cloned().unwrap_or_default();
                if self.key == GENERATOR && self.generation_value(*at) == 0 {
                    value = generation::auto_label(&generation.live);
                }
                if self.style.order.is_empty() {
                    choice(value, *at, of.len())
                } else {
                    choice(value, self.style.index(*at), self.style.order.len())
                }
            }
            Is::Custom { value, next, .. } if self.key == "frame_warp_reach" => {
                choice(format!("{value}°"), next.saturating_sub(1), self.style.order.len() + 1)
            }
            Is::Fixed { value, .. } if self.key == "frame_warp_reach" => Control::Fixed(format!("{value}°")),
            Is::Custom { value, next, .. } => choice(value.clone(), self.style.index(*next), self.style.order.len()),
            Is::Fixed { value, .. } if matches!(self.key, "first_person" | "first_person_fov") => {
                // Keep the stored spelling for conditional visibility and
                // use the same choice labels as editable camera controls.
                let text = super::super::catalog_source::definitions()
                    .find(|d| d.key == self.key)
                    .and_then(|d| d.choice_index(value).map(|i| catalog::choice(self.key, d.choices[i].text)))
                    .map_or_else(|| value.clone(), |text| text.into_owned());
                Control::Fixed(text)
            }
            Is::Fixed { value, .. } => Control::Fixed(value.clone()),
            Is::Unavailable(reason) => Control::Fixed((*reason).into()),
            Is::Key(text) => Control::Key { text: if listening { "Press a key".into() } else { text.clone() }, listening },
            Is::Does => Control::Button(if armed { "Press again to reset" } else if self.key == "follow_pad" { "Use desktop" } else { "Reset" }.into()),
            Is::Pad { seat, button, .. } => {
                let buttons = remap::presses(layout, seat.unwrap_or(0)).into_iter().enumerate()
                    .filter_map(|(i, action)| (action == *button).then_some(i as u8)).collect();
                Control::Pad { buttons, look, listening }
            }
        }
    }

    fn waiting_for_restart(&self) -> Option<&str> {
        if self.when != Some("Next start") {
            return None;
        }
        let Is::One { at, of } = &self.is else { return None };
        let default = self.style.default.unwrap_or(0);
        let selected = if *at == 0 { default } else { *at };
        let started = self.style.started.unwrap_or(default);
        if selected == started {
            return None;
        }
        of.get(started).map(String::as_str)
    }

    fn changed(&self, layout: &remap::Layout) -> bool {
        match &self.is {
            Is::Control { id, at } => *at != controls::index(*id) || !controls::is_default(*id),
            Is::Key(_) => self.style.control.is_some_and(|id| !controls::is_default(id)),
            Is::One { at, .. } if self.key == "WalkScale" => *at != 20,
            Is::One { at, .. } => *at != 0 && Some(*at) != self.style.default,
            Is::Custom { .. } => true,
            Is::Pad { seat, button, .. } => (0..layout.len()).filter(|&s| seat.is_none_or(|at| s == at))
                .any(|s| remap::presses(layout, s).iter().enumerate().any(|(i, b)| (*b == *button) != (i == *button))),
            Is::Does if self.key == "reset_pad" => (0..layout.len()).any(|s| remap::presses(layout, s).iter().enumerate().any(|(i, &b)| i != b)),
            _ => false,
        }
    }

    fn info(&self, state: &MenuState, changed: bool, report: Report) -> Info {
        let mut info = Info { title: self.label.into(), about: self.about.clone(), ..Info::default() };
        let mut facts = generation::facts(&state.live, self.key);
        if !facts.is_empty() {
            let g = state.frames;
            if g != Default::default() {
                let rate = |n: u32| if n == 0 { "--".to_owned() } else { format!("{n}×") };
                facts.extend([
                    (if state.presenting.is_empty() { "Driver max".into() } else { format!("{} max", state.presenting) }, rate(g.limit)),
                    ("Accepted".into(), if g.accepted == 0 { "Off".into() } else { rate(g.accepted) }),
                    ("Last shown".into(), rate(g.shown)),
                ]);
            }
        }
        if report.notice.is_some() {
            info.notice = report.notice;
        }
        let default = match &self.is {
            Is::Does => return info,
            Is::Fixed { by, .. } => {
                info.facts = facts;
                if !by.is_empty() {
                    info.about.push_str(&format!(" The environment variable {by} fixes this value."));
                }
                return info;
            }
            Is::Unavailable(reason) => {
                info.notice = Some((*reason).into());
                return info;
            }
            Is::Pad { seat, button, value, .. } => {
                if seat.is_none() && value == "Varies by seat" {
                    info.facts.push(("Binding".into(), value.clone()));
                }
                remap::name(*button, hustler_input::touchpad::split_requested()).into()
            }
            Is::Key(_) | Is::Control { .. } => self.style.control.map(controls::default_text).unwrap_or_default(),
            Is::One { .. } if self.key == "WalkScale" => "30%".into(),
            Is::One { .. } if matches!(self.key, "panel_opacity" | "menu_opacity") => "Overlay opacity".into(),
            Is::One { .. } if self.key == GENERATOR && self.generation_value(0) == 0 => generation::auto_label(&state.live),
            Is::One { of, .. } | Is::Custom { of, .. } => of.get(self.style.default.unwrap_or(0)).cloned().unwrap_or_else(|| "Game".into()),
        };
        info.reset = changed || matches!(self.is, Is::One { at: 1.., .. } if self.key != "WalkScale");
        info.facts.push(("Applies".into(), report.applies.or(self.when).unwrap_or("Now").into()));
        info.facts.extend(facts);
        info.facts.push(("Default".into(), default));
        info
    }
}

impl Menu {
    pub(in crate::panels) fn sample(&mut self, now: Instant) -> bool {
        let v = &mut self.visual;
        if v.sampled.is_some_and(|then| now.duration_since(then) < Duration::from_millis(500)) {
            return false;
        }
        v.sampled = Some(now);
        let fps = settings_fps(&mut v.fps_sample, now, crate::render::frames::now());
        let memory = crate::panels::load::vram();
        let stats = (fps, memory);
        let look = hustler_input::pad_look_playstation();
        let changed = std::mem::replace(&mut v.playstation, look) != look;
        std::mem::replace(&mut v.stats, stats.clone()) != stats || changed
            || v.neural_changed(crate::render::nr::status)
            || v.feedback_changed(driver_feedback)
    }

    pub(super) fn build(&mut self, limiter: Option<Limiter>) -> SettingsView {
        self.build_with_notices(limiter, crate::render::pipelines::shadow_warning(), crate::render::streamline::package_notice())
    }

    fn build_with_notices(&mut self, limiter: Option<Limiter>, lamp: Option<&str>, package: Option<&str>) -> SettingsView {
        self.build_with_gameplay(limiter, lamp, package, crate::engine::gameplay())
    }

    fn build_with_gameplay(
        &mut self, limiter: Option<Limiter>, lamp: Option<&str>, package: Option<&str>, gameplay: crate::engine::Gameplay,
    ) -> SettingsView {
        let page = &self.leaves[self.leaf];
        let snapshot = self.generation.clone().or_else(|| {
            page.items.iter().any(|item| matches!(item.key, GENERATOR | MULTIPLIER))
                .then(framegen::generation).flatten()
        }).unwrap_or_default();
        let preview = |key| page.items.iter().find(|item| item.key == key).and_then(|item| match item.is {
            Is::One { at, .. } => Some(item.generation_value(at)),
            _ => None,
        });
        let choice = Choice {
            rate: preview(MULTIPLIER).unwrap_or(snapshot.rate).max(1),
            saved: preview(GENERATOR).map_or(snapshot.provider, |at| Backend::from_setting(at as f64)),
            run: snapshot.provider,
        };
        let layout = settings::controller::layout();
        let playstation = hustler_input::pad_look_playstation();
        self.visual.playstation = playstation;
        let look = if playstation { PadLook::PlayStation } else { PadLook::Xbox };
        let mut info = Info::default();
        let mut rows = Vec::new();
        let mut selected = 0;
        self.visual.mapping.clear();
        self.visual.neural = None;
        self.visual.feedback = None;
        let confirm = self.unconfirmed.is_some();
        let capturing = self.capturing();
        let mut status = self.said.as_ref().map(|(text, what)| Status { text: text.clone(), problem: !matches!(what, Notice::Good) });
        for (index, item) in page.items.iter().enumerate() {
            for &(title, note, major) in &item.style.headings {
                self.visual.mapping.push(None);
                rows.push(Row::Heading { title: title.into(), note: note.map(str::to_owned), major });
            }
            let here = self.places[self.leaf] == index;
            let changed = item.changed(&layout);
            let control = item.control(here && (self.listening || capturing), here && self.armed, &layout, look, &snapshot);
            let report = generation_report(&snapshot, choice, item.key);
            let tag = if here && confirm {
                Some(Tag { text: "Not applied".into(), warn: true })
            } else if let Some(text) = &report.tag {
                Some(Tag { text: text.clone(), warn: true })
            } else if matches!(item.is, Is::Fixed { by, .. } if !by.is_empty()) {
                Some("Environment".into())
            } else if matches!(item.is, Is::Fixed { .. }) && settings::held_for_raw(item.key).is_some() {
                Some("Raw reflections".into())
            } else if matches!(item.is, Is::One { at: 0, .. })
                && item.key.starts_with("controller_trigger_")
                && super::super::catalog_source::definitions().find(|def| def.key == item.key).is_some_and(catalog::follows_trigger_strength) {
                Some("Match trigger strength".into())
            } else if matches!(item.is, Is::Control { at, .. } if item.style.started.is_some_and(|started| started != at))
                || item.waiting_for_restart().is_some() {
                Some("Next start".into())
            } else {
                None
            };
            if here {
                selected = rows.len();
                if status.is_none() && item.inactive() {
                    status = Some(Status { text: controls::OFF.into(), problem: false });
                }
                if status.is_none() && (matches!(item.is, Is::Pad { .. }) || item.key == "reset_pad")
                    && !hustler_input::pad_screens_supported() {
                    status = Some(Status {
                        text: "Button remapping is not active on this game version. Your choices are saved.".into(),
                        problem: false,
                    });
                }
                if matches!(item.key, "frame_warp" | "frame_warp_reach")
                    && status.as_ref().is_none_or(|s| !s.problem)
                    && let Some(text) = self.warp {
                    status = Some(Status { text: text.into(), problem: false });
                }
                let stopped = report.blocked && snapshot.live.running.is_none();
                info = item.info(&snapshot, changed, report);
                if matches!(item.key, MULTIPLIER | GENERATOR) && let Some(why) = package {
                    // Keep the current generator's limit or restart instructions on the card.
                    // A startup failure can outlive several provider changes.
                    if info.notice.is_none() {
                        info.notice = Some(why.into());
                    } else if status.is_none() {
                        status = Some(Status { text: why.into(), problem: true });
                    }
                }
                if status.is_none() && stopped {
                    status = Some(Status { text: "Frame generation is not running.".into(), problem: true });
                }
                if matches!(item.key, "reflex" | "anti_lag" | "upscaler" | "upscaler_mode" | "scaling_mode" | "upscaler_sharpening"
                    | "upscaler_sharpener" | "ray_reconstruction" | "ray_regeneration" | "raw_reflections" | "full_reflections" | "reflection_quality")
                    && !matches!(item.is, Is::Unavailable(_)) && !confirm
                    && !matches!(self.said, Some((_, Notice::Failed(_)))) {
                    let message = driver_feedback(item.key);
                    if !message.is_empty() { info.notice = Some(message.clone()); }
                    self.visual.feedback = Some((item.key, message));
                }
                if item.key.starts_with("neural_rendering") {
                    // Compare against the last painted value, including
                    // transient states drawn between regular samples.
                    let message = crate::render::nr::status();
                    if !message.is_empty() { info.notice = Some(message.clone()); }
                    self.visual.neural = Some(message);
                }
                if !confirm && !matches!(self.said, Some((_, Notice::Failed(_))))
                    && let Some(why) = gameplay.notice(item.key) {
                    info.notice = Some(why.into());
                } else if item.key == "shadow_smoothing" && let Some(why) = lamp {
                    // The startup choice was a request. The original program is in use.
                    info.notice = Some(why.to_owned());
                } else if status.is_none() && let Some(value) = item.waiting_for_restart() {
                    status = Some(Status { text: format!("This run: {value}"), problem: false });
                }
                if !matches!(self.said, Some((_, Notice::Failed(_))))
                    && let Some(line) = crate::render::hdr::calibration_status(item.key, self.hdr_peak) {
                    info.notice = Some(line);
                }
                if capturing && let Is::Pad { hint, .. } = item.is { info.about = hint.into(); }
                let prompt = if confirm {
                    let button = if playstation { "Cross" } else { "A" };
                    let to = match &control {
                        Control::Stepper { value, .. } => value.as_str(),
                        _ => "the selected upscaler",
                    };
                    Some(format!("Press Enter or {button}, or click this row, to switch to {to}."))
                } else if self.listening {
                    Some("Press a key or Mouse1 to Mouse5.".into())
                } else if capturing {
                    Some("Press a controller button within 5 seconds. Esc cancels.".into())
                } else { None };
                if let Some(text) = prompt { status = Some(Status { text, problem: false }); }
            }
            rows.push(Row::Setting(Setting { label: item.label.into(), control, tag, changed }));
            self.visual.mapping.push(Some(index));
        }
        let mut view = SettingsView {
            version: env!("VODKA_MENU_VERSION").into(),
            tabs: self.leaves.iter().map(|p| p.name.into()).collect(),
            tab: self.leaf, limiter, fps: self.visual.stats.0, vram: self.visual.stats.1.clone(), rows, selected,
            scroll: self.visual.scroll[self.leaf], info, status, hover: self.visual.hover,
            hints: catalog::hints(&mnk::vk_name(mnk::menu_key()), self.listening, capturing, confirm),
        };
        view.scroll = view.scroll.min(view.scroll_most());
        if std::mem::take(&mut self.visual.reveal) && !page.items.is_empty() {
            view.scroll = view.scroll_to(selected);
        }
        self.visual.scroll[self.leaf] = view.scroll;
        view
    }

    pub(in crate::panels) fn draw(&mut self, picture: [u32; 2], style: settings::Appearance, theme: &Theme,
        limiter: Option<Limiter>) -> Option<Arc<Pane>> {
        let Some(fit) = fit::settings(picture.into(), (style.menu * 100.0).round() as u32) else {
            self.visual.invalidate();
            return None;
        };
        let view = self.build(limiter);
        let raster = view.draw_native(theme, fit.scale, (style.menu_opacity.unwrap_or(style.opacity) * 100.0).round() as u32);
        self.visual.shown = Some((view, fit, picture));
        Some(Arc::new(pane(raster, [fit.x, fit.y])))
    }
}

// A drag stays with the original setting and transform, including when resizing F10 itself.
#[derive(Clone, Copy)]
enum Drag {
    Slider(&'static str, fit::Fit, [u32; 2]),
    Scrollbar,
}

impl Menu {
    fn fraction(&mut self, fraction: f32, now: Instant) {
        let Some(item) = self.item() else { return };
        if item.inactive() { return; }
        let index = |n: usize| (fraction.clamp(0.0, 1.0) * n.saturating_sub(1) as f32).round() as usize;
        match &mut item.is {
            Is::Control { id, at } => *at = index(controls::count(*id)),
            Is::One { at, of } => {
                *at = if item.style.order.is_empty() {
                    index(of.len())
                } else {
                    item.style.order[index(item.style.order.len())]
                };
            }
            Is::Custom { of, .. } if !item.style.order.is_empty() => {
                let at = item.style.order[index(item.style.order.len())];
                item.is = Is::One { of: std::mem::take(of), at };
            }
            _ => return,
        }
        self.changed = Some(now);
        self.said = None;
    }

    fn release(&mut self, acts: &mut Vec<Act>) {
        self.visual.drag = None;
        self.visual.hover = None;
        acts.extend(self.settle());
    }

    fn leave(&mut self) -> bool {
        if let Some(act) = self.settle() {
            super::super::done(self, act);
            if matches!(self.said, Some((_, Notice::Failed(_)))) { return false; }
        }
        self.armed = false;
        self.said = None;
        true
    }

    pub(in crate::panels) fn pointer(&mut self, input: Option<super::super::pointer::Pointer>, now: Instant, acts: &mut Vec<Act>) -> bool {
        let Some(p) = input else {
            let dirty = self.visual.hover.take().is_some() || self.visual.drag.is_some();
            if self.visual.drag.is_some() { self.release(acts); }
            return dirty;
        };
        if !p.pressed && !p.moved && !p.released && p.wheel == 0 && (p.down || self.visual.drag.is_none()) { return false; }
        let Some((view, fit, size)) = &self.visual.shown else { return false };
        let at = fit.point((*size).into(), p.at);
        if let Some(drag) = self.visual.drag {
            match drag {
                Drag::Slider(key, original, size) => {
                    if self.leaves[self.leaf].items.get(self.places[self.leaf]).is_none_or(|i| i.key != key) {
                        self.release(acts);
                        return true;
                    }
                    let fraction = view.slider_fraction(view.selected, original.point(size.into(), p.at));
                    self.fraction(fraction, now);
                }
                Drag::Scrollbar => self.visual.scroll[self.leaf] = view.scroll_at(at),
            }
            if p.released || !p.down { self.release(acts); }
            return true;
        }
        if p.wheel != 0 {
            self.visual.scroll[self.leaf] = (view.scroll + p.wheel as f32 * 100.0).clamp(0.0, view.scroll_most());
            self.visual.hover = None;
            return true;
        }
        if !p.pressed && (!p.moved || p.down) { return false; }
        let (fit, size) = (*fit, *size);
        let target = view.target(at);
        let hover = match target {
            Some(Target::Slider(i, _)) => Some(Target::Slider(i, 0.0)),
            Some(Target::Scrollbar(_)) => Some(Target::Scrollbar(0.0)),
            other => other,
        };
        let mut dirty = std::mem::replace(&mut self.visual.hover, hover) != hover;
        let Some(target) = target else { return dirty };
        if let Target::Row(i) | Target::Previous(i) | Target::Next(i) | Target::Switch(i)
            | Target::Press(i) | Target::Slider(i, _) = target
            && let Some(index) = self.visual.mapping.get(i).copied().flatten()
            && self.places[self.leaf] != index
        {
            let key = self.leaves[self.leaf].items[index].key;
            if !self.leave() { return true; }
            let Some(current) = self.leaves[self.leaf].items.iter().position(|row| row.key == key) else { return true };
            self.places[self.leaf] = current;
            dirty = true;
        }
        if !p.pressed { return dirty; }
        match target {
            Target::Tab(page) => {
                if page != self.leaf && self.leave() {
                    self.leaf = page;
                    self.visual.reveal = true;
                }
            }
            Target::Close => acts.extend(self.act(Do::Back, now)),
            Target::Previous(_) => acts.extend(self.act(Do::Left, now)),
            Target::Next(_) => acts.extend(self.act(Do::Right, now)),
            Target::Press(_) | Target::Switch(_) => acts.extend(self.act(Do::Enter, now)),
            Target::Row(_) if self.unconfirmed.is_some() => acts.extend(self.act(Do::Enter, now)),
            Target::Row(_) => return dirty,
            Target::Reset => acts.extend(self.resetting()),
            Target::Slider(_, f) => {
                if let Some(key) = self.item().map(|item| item.key) {
                    self.visual.drag = Some(Drag::Slider(key, fit, size));
                    self.fraction(f, now);
                }
            }
            Target::Scrollbar(scroll) => {
                self.visual.drag = Some(Drag::Scrollbar);
                self.visual.scroll[self.leaf] = scroll;
            }
        }
        if self.visual.drag.is_some() && (p.released || !p.down) { self.release(acts); }
        true
    }

    pub(super) fn dragging(&self) -> bool {
        self.visual.drag.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::super::{arrange, arrange_with, controller, item, pointer::Pointer};

    fn option(key: &str, pick: Option<usize>) -> Item {
        let def = larp_game::settings::SETTINGS.iter().find(|d| d.key == key).unwrap();
        let usual = match def.target.layer_default() {
            Some("match trigger strength") => hustler_input::dualsense::default_trigger_strength().to_string(),
            Some("launcher") if key == "rain_fix" => if crate::engine::rain::default_enabled() { "on" } else { "off" }.into(),
            _ if key == "frame_rate" => larp_game::normal::DEFAULT_FRAME_RATE.to_string(),
            other => other.unwrap_or_default().into(),
        };
        item(&settings::Shown { def, usual,
            pick, started: pick, custom: None, fixed: None })
    }

    #[test]
    fn raw_reflections_follow_dlss_and_reconstruction_and_apply_at_startup() {
        let key = "raw_reflections";
        let upscaler = larp_game::settings::SETTINGS.iter().find(|d| d.key == "upscaler").unwrap();
        for (backend, rr, visible) in [("off", 1, false), ("dlss", 0, false), ("dlss", 1, true)] {
            let options = vec![
                option("upscaler", Some(upscaler.choice_index(backend).unwrap())),
                option("ray_reconstruction", Some(rr)),
                option(key, Some(1)),
            ];
            let mut menu = Menu::new(arrange(options, controller::leaf(false).items, None, false));
            let index = menu.leaves[0].items.iter().position(|i| i.key == key);
            assert_eq!(index.is_some(), visible);
            if let Some(index) = index {
                menu.places[0] = index;
                let panel = menu.build(None);
                let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
                assert!(matches!(row.control, Control::Switch(true)));
                assert_eq!(panel.info.about, catalog::words(key).about);
                assert!(menu.visual.feedback_changed(|_| "Recovery started".into()));
                assert_eq!(menu.resetting(), Some(Act::Set { key, to: 0 }));
                let mut row = menu.item().unwrap().clone();
                assert_eq!(row.waiting_for_restart(), None);
                let Is::One { at, .. } = &mut row.is else { panic!() };
                *at = 0;
                assert!(row.waiting_for_restart().is_some());
            }
        }
    }

    #[test]
    fn saved_startup_choice_only_needs_a_restart_after_a_change() {
        let mut original = option("aim_vignette", Some(1));
        assert_eq!(original.style.default, Some(2));
        assert_eq!(original.waiting_for_restart(), None);
        let Is::One { at, .. } = &mut original.is else { panic!() };
        *at = 1;
        assert!(original.waiting_for_restart().is_some());
        let mut row = option("aim_vignette", Some(0));
        assert_eq!(row.waiting_for_restart(), None);
        let Is::One { at, .. } = &mut row.is else { panic!() };
        *at = 0;
        assert!(row.waiting_for_restart().is_some());
        row.style.started = None;
        assert_eq!(row.waiting_for_restart(), None);
        let Is::One { at, .. } = &mut row.is else { panic!() };
        *at = row.style.default.unwrap();
        assert_eq!(row.waiting_for_restart(), None);
    }

    fn example() -> Menu {
        let options = vec![option("upscaler", Some(0)), option("frame_generator", None),
            option("frame_generation", Some(1)), option("hdr", Some(1)), option("panel_scale", None)];
        Menu::new(arrange(options, controller::leaf(false).items, None, false))
    }

    #[test]
    fn every_tab_uses_normal_headings_and_selectable_rows_across_aspect_ratios() {
        let mut m = example();
        let theme = Theme::parse("");
        assert_eq!(m.leaves.len(), 7);
        for (i, tab) in catalog::Tab::shown().iter().enumerate() {
            m.leaf = i;
            let v = m.build(None);
            assert_eq!(v.tabs[i], tab.name());
            assert!(v.rows.iter().any(|r| matches!(r, Row::Heading { .. })));
            assert!(matches!(v.rows[v.selected], Row::Setting(_)));
            assert_eq!(m.visual.mapping[v.selected], Some(0));
            assert_eq!(v.rows.len(), m.visual.mapping.len());
            for size in [[1280, 720], [1920, 1080], [3840, 1080], [5120, 1440], [1280, 960], [1920, 1200]] {
                let panel = m.draw(size, settings::Appearance::default(), &theme, None).unwrap();
                assert_eq!(panel.texels.len(), (panel.size[0] * panel.size[1]) as usize);
                assert!((0..2).all(|n| panel.at[n] + panel.size[n] <= size[n]));
                assert!(panel.texels.iter().any(|&p| p >> 24 != 0));
            }
        }
    }

    #[test]
    fn fixed_camera_labels_use_the_catalog_and_still_control_fov_visibility() {
        for (raw, label) in [("off", "Off"), ("on", "Everywhere"), ("vehicles", "In vehicles")] {
            let mut camera = option("first_person", None);
            camera.is = Is::Fixed { value: raw.into(), by: "LARP_FIRST_PERSON" };
            let mut menu = Menu::new(arrange(vec![camera, option("first_person_fov", None)], controller::leaf(false).items, None, false));
            menu.leaf = menu.leaves.iter().position(|page| page.name == "Display").unwrap();
            let rows = &menu.leaves[menu.leaf].items;
            assert_eq!(rows.iter().any(|item| item.key == "first_person_fov"), raw != "off");
            menu.places[menu.leaf] = rows.iter().position(|item| item.key == "first_person").unwrap();
            let panel = menu.build(None);
            let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
            assert!(matches!(&row.control, Control::Fixed(text) if text == label));
        }
    }

    #[test]
    fn custom_reach_has_only_real_neighbours_and_enter_keeps_the_file_value() {
        let key = "frame_warp_reach";
        for (value, index, left, right) in [
            ("0.5", 0, None, Some(1)),
            ("3.75", 5, Some(5), Some(6)),
            ("5", 6, Some(6), None),
        ] {
            for (action, to) in [(Do::Left, left), (Do::Right, right), (Do::Enter, None)] {
                let mut reach = option(key, None);
                let Is::One { of, .. } = reach.is else { panic!() };
                reach.is = Is::Custom { of, value: value.into(), next: index + 1 };
                let mut menu = Menu::new(vec![super::super::Leaf { name: "Advanced", items: vec![reach] }]);
                let panel = menu.build(None);
                let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
                let Control::Stepper { value: ref text, index: shown, count } = row.control else { panic!() };
                assert_eq!((shown, count), (index, 7));
                assert_eq!(*text, format!("{value}°"));
                menu.act(action, Instant::now());
                assert_eq!(menu.settle(), to.map(|to| Act::Set { key, to }));
                if to.is_none() {
                    assert!(matches!(menu.item().unwrap().is, Is::Custom { .. }));
                }
            }
        }
    }

    #[test]
    fn redraw_when_neural_status_changes_even_with_constant_fps_and_memory() {
        let mut visual = Visual::default();
        assert!(!visual.neural_changed(|| panic!("unrelated row")));
        visual.neural = Some("Updating".into());
        assert!(!visual.neural_changed(|| "Updating".into()));
        assert!(visual.neural_changed(|| "Active".into()));
        assert!(visual.neural_changed(String::new));
    }

    #[test]
    fn series_s_fallback_preserves_the_saved_native_choice_and_step_indices() {
        let saved = option("upscaler_mode", Some(0));
        let mut row = saved.clone();
        row.style.default = Some(1);
        super::super::super::mode_choices(&mut row, false);
        assert_eq!(row.style.default, Some(3));
        assert!(matches!(row.is, Is::One { at: 3, .. }));
        assert!(!row.style.order.contains(&1));
        assert_eq!(row.style.order.len(), saved.style.order.len() - 1);
        let mut m = Menu::new(vec![super::super::Leaf { name: "Graphics", items: vec![row] }]);
        let view = m.build(None);
        let Row::Setting(setting) = &view.rows[view.selected] else { panic!() };
        assert!(matches!(&setting.control, Control::Stepper { value, .. } if value == "Quality"));
        let now = Instant::now();
        for _ in 0..8 {
            m.act(Do::Right, now);
            assert!(!matches!(m.item().unwrap().is, Is::One { at: 1, .. }));
        }
        for _ in 0..8 {
            m.act(Do::Left, now);
            assert!(!matches!(m.item().unwrap().is, Is::One { at: 1, .. }));
        }
        let mut locked = saved.clone();
        locked.is = Is::Fixed { value: "native".into(), by: "LARP_UPSCALER_SCALE" };
        super::super::super::mode_choices(&mut locked, false);
        assert!(matches!(&locked.is, Is::Fixed { value, by: "LARP_UPSCALER_SCALE" } if value == "Quality"));
        let mut restored = saved;
        super::super::super::mode_choices(&mut restored, true);
        assert!(matches!(restored.is, Is::One { at: 1, .. }));
        assert!(restored.style.order.contains(&1));
    }

    #[test]
    fn locked_sharpness_only_hides_the_filter_at_zero() {
        for (value, visible) in [("0.25", true), ("0.00001", true), ("0.0", false), ("off", false)] {
            let mut strength = option("upscaler_sharpening", Some(0));
            strength.is = Is::Fixed { value: value.into(), by: "LARP_SHARPENING" };
            let options = vec![option("upscaler", Some(1)), strength, option("upscaler_sharpener", Some(1))];
            let menu = Menu::new(arrange(options, controller::leaf(false).items, None, false));
            let row = menu.leaves[0].items.iter().find(|i| i.key == "upscaler_sharpener");
            assert_eq!(row.is_some(), visible, "{value}");
            if let Some(row) = row { assert!(matches!(row.is, Is::One { at: 2, .. })); }
        }
    }

    #[test]
    fn latency_controls_keep_normal_help_and_follow_driver_changes() {
        for key in ["reflex", "anti_lag"] {
            let def = larp_game::settings::SETTINGS.iter().find(|d| d.key == key).unwrap();
            let default = def.choice_index(def.target.layer_default().unwrap()).unwrap();
            for pick in std::iter::once(None).chain((0..def.choices.len()).map(Some)) {
                let mut menu = Menu::new(arrange(vec![option(key, pick)], controller::leaf(false).items, None, false));
                menu.places[0] = menu.leaves[0].items.iter().position(|i| i.key == key).unwrap();
                let panel = menu.build(None);
                let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
                assert_eq!(row.label, catalog::words(key).label);
                assert_eq!(panel.info.about, catalog::words(key).about);
                let index = pick.unwrap_or(default);
                match (&row.control, key) {
                    (Control::Switch(on), "anti_lag") => assert_eq!(*on, index == 1),
                    (Control::Stepper { index: at, value, count }, "reflex") => {
                        assert_eq!((*at, *count), (index, 3));
                        assert_eq!(*value, catalog::choice(key, def.choices[index].text));
                    }
                    _ => panic!("wrong control for {key}"),
                }
                let message = panel.info.notice.unwrap_or_default();
                assert!(!menu.visual.feedback_changed(|k| { assert_eq!(k, key); message.clone() }));
                assert!(menu.visual.feedback_changed(|_| "Driver changed".into()));
                assert_eq!(menu.resetting(), Some(Act::Set { key, to: 0 }));
            }

            let mut row = option(key, None);
            row.is = Is::Fixed { value: "on".into(), by: def.env.unwrap() };
            let mut menu = Menu::new(arrange(vec![row], controller::leaf(false).items, None, false));
            menu.places[0] = menu.leaves[0].items.iter().position(|i| i.key == key).unwrap();
            assert!(menu.build(None).info.about.contains(def.env.unwrap()));
            assert!(menu.act(Do::Right, Instant::now()).is_empty());
            assert!(menu.unconfirmed.is_none());
            assert!(menu.resetting().is_none());
        }
    }

    #[test]
    fn released_reflection_hold_rebuilds_open_rows_without_interrupting_an_edit() {
        let rows = || arrange(vec![option("upscaler", Some(1)), option("ray_reconstruction", Some(1))],
            controller::leaf(false).items, None, false);
        let mut menu = Menu::new(rows());
        menu.places[0] = menu.leaves[0].items.iter().position(|i| i.key == "ray_reconstruction").unwrap();
        menu.item().unwrap().is = Is::Fixed { value: "on".into(), by: "" };
        menu.armed = true;
        assert!(!menu.backend_changed(|_| 1));
        menu.armed = false;
        assert!(menu.backend_changed(|_| 1));
        menu.renew(rows());
        assert_eq!(menu.item().unwrap().key, "ray_reconstruction");
        assert!(matches!(menu.item().unwrap().is, Is::One { .. }));
        assert!(!menu.backend_changed(|_| 1));
    }

    #[test]
    fn quality_notices_refresh_while_environment_locks_and_pending_edits_survive() {
        let mut row = option("upscaler", Some(4));
        row.is = Is::Fixed { value: "auto".into(), by: "LARP_UPSCALER" };
        let mut m = Menu::new(arrange(vec![row], controller::leaf(false).items, None, false));
        m.places[0] = m.leaves[0].items.iter().position(|i| i.key == "upscaler").unwrap();
        let (_, shown) = m.item().unwrap().style.provider.unwrap();
        assert!(!m.backend_changed(|_| shown));
        assert!(m.backend_changed(|_| shown ^ 1));
        let view = m.build(None);
        assert!(view.info.about.contains("LARP_UPSCALER"));
        let message = view.info.notice.unwrap();
        assert!(!message.is_empty());
        assert!(!m.visual.feedback_changed(|key| { assert_eq!(key, "upscaler"); message.clone() }));
        assert!(m.visual.feedback_changed(|_| String::new()));
        assert!(m.act(Do::Right, Instant::now()).is_empty());
        assert!(m.unconfirmed.is_none());

        let mut m = Menu::new(arrange(vec![option("upscaler", Some(4))], controller::leaf(false).items, None, false));
        m.places[0] = m.leaves[0].items.iter().position(|i| i.key == "upscaler").unwrap();
        m.act(Do::Left, Instant::now());
        assert!(m.unconfirmed.is_some());
        assert!(!m.backend_changed(|_| panic!("no rebuild during preview")));
        assert!(m.build(None).info.notice.is_none());
        assert!(m.visual.feedback.is_none());
        m.act(Do::Down, Instant::now());
        assert!(m.unconfirmed.is_none());
        assert!(m.backend_changed(|_| shown ^ 1));
    }

    #[test]
    fn image_quality_uses_normal_controls_and_explains_native_filter_support() {
        let normal = |key: &str| larp_game::normal::SETTINGS.iter().find(|d| d.key == key).unwrap();
        for provider in 0..4 {
            for strength in 0..=10 {
                for filter in 0..3 {
                    let options = vec![
                        option("upscaler", Some(provider)),
                        option("upscaler_mode", Some(2)),
                        option("upscaler_sharpening", Some(strength)),
                        option("upscaler_sharpener", Some(filter)),
                        option("ray_reconstruction", Some(0)),
                    ];
                    let mut menu = Menu::new(arrange(options, controller::leaf(false).items, None, false));
                    let items = &menu.leaves[0].items;
                    let locate = |key| items.iter().position(|item| item.key == key);
                    assert_eq!(locate("upscaler_mode").is_some(), provider > 0);
                    assert_eq!(locate("upscaler_sharpening").is_some(), provider > 0);
                    assert!(locate("ray_reconstruction").is_some());
                    let key = "upscaler_sharpener";
                    let selected = locate(key);
                    assert_eq!(selected.is_some(), provider > 0 && strength > 0);
                    let Some(index) = selected else { continue };
                    let def = normal(key);
                    let order = catalog::order(def);
                    let at = order.iter().position(|&i| i == filter).unwrap();
                    menu.places[0] = index;
                    let panel = menu.build(None);
                    let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
                    let Control::Stepper { value, index, count } = &row.control else { panic!() };
                    assert_eq!((*index, *count), (at, order.len()));
                    assert_eq!(row.label, catalog::words(key).label);
                    assert_eq!(*value, catalog::choice(key, def.choices[filter].text));
                    assert!(panel.info.about.contains("RCAS, CAS and NIS work with DLSS, FSR and XeSS"));
                }
            }
        }
    }

    #[test]
    fn graphics_neural_rendering_matches_normal_on_and_off_and_preserves_hidden_choices() {
        let defs = larp_game::normal::SETTINGS.iter()
            .filter(|s| s.key.starts_with("neural_rendering")).collect::<Vec<_>>();
        assert_eq!(defs.len(), 10);
        for on in [false, true] {
            let items = defs.iter().map(|def| {
                let pick = if def.key == "neural_rendering" { usize::from(on) } else { def.choices.len() - 1 };
                option(def.key, Some(pick))
            }).collect();
            let mut menu = Menu::new(arrange(items, controller::leaf(false).items, None, false));
            let mut shown = Vec::new();
            for index in 0..menu.leaves[0].items.len() {
                let item = &menu.leaves[0].items[index];
                let key = item.key;
                if !key.starts_with("neural_rendering") {
                    continue;
                }
                shown.push(key);
                let def = defs.iter().find(|d| d.key == key).unwrap();
                let expected = catalog::order(def).into_iter().map(|i| i + 1).collect::<Vec<_>>();
                assert_eq!(item.style.order, expected, "{key}");
                assert_eq!(item.style.default, def.choice_index(def.target.layer_default().unwrap()).map(|i| i + 1));
                menu.places[0] = index;
                let panel = menu.build(None);
                let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
                let words = catalog::words(key);
                assert_eq!(row.label, words.label);
                assert_eq!(panel.info.about, words.about);
                if key == "neural_rendering" {
                    assert!(matches!(row.control, Control::Switch(v) if v == on));
                } else {
                    assert!(on);
                    assert_eq!(menu.resetting(), Some(Act::Set { key, to: 0 }));
                }
            }
            let want = defs.iter().map(|d| d.key).filter(|&k| on || k == "neural_rendering").collect::<Vec<_>>();
            assert_eq!(shown, want);
        }
    }

    #[test]
    fn graphics_lamp_switch_tracks_the_program_chosen_at_startup() {
        let key = "shadow_smoothing";
        let options = vec![option(key, None)];
        let mut menu = Menu::new(arrange(options, controller::leaf(false).items, None, false));
        menu.places[0] = menu.leaves[0].items.iter().position(|r| r.key == key).unwrap();
        let panel = menu.build(None);
        let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
        assert_eq!(row.label, "Smooth lamp shadows");
        assert!(panel.info.about.contains("Medium"));
        assert!(matches!(row.control, Control::Switch(true)));
        assert!(row.tag.is_none());
        menu.act(Do::Left, Instant::now());
        let panel = menu.build(None);
        let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
        assert!(matches!(row.control, Control::Switch(false)));
        assert_eq!(row.tag, Some("Next start".into()));
        assert_eq!(panel.status.unwrap().text, "This run: On");
        let fallback = menu.build_with_notices(None, Some("Filter refused"), None);
        assert_eq!(fallback.info.notice.as_deref(), Some("Filter refused"));
        assert!(fallback.status.is_none());
        assert_eq!(menu.settle(), Some(Act::Set { key, to: 1 }));
        assert_eq!(menu.resetting(), Some(Act::Set { key, to: 0 }));
    }

    #[test]
    fn taa_help_explains_why_the_saved_zero_can_still_use_jitter() {
        let mut menu = Menu::new(arrange(vec![option("taa", Some(0))], controller::leaf(false).items, None, false));
        let tab = menu.leaves.len() - 1;
        menu.leaf = tab;
        menu.places[tab] = menu.leaves[tab].items.iter().position(|r| r.key == "taa").unwrap();
        let panel = menu.build(None);
        let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
        assert_eq!(row.label, "Temporal anti-aliasing");
        assert!(panel.info.about.contains("DLSS, FSR and XeSS"));
        assert!(panel.info.about.contains("jitter without changing your saved 0"));
        assert!(matches!(&row.control, Control::Stepper { value, .. } if value == "0"));
        for size in [[1280, 720], [1920, 1080], [5120, 1440]] {
            let panel = menu.draw(size, settings::Appearance::default(), &Theme::parse(""), None).unwrap();
            assert!(panel.texels.iter().any(|&p| p >> 24 != 0));
        }
    }

    #[test]
    fn graphics_warp_switch_controls_the_six_advanced_reach_choices() {
        for pick in [None, Some(0), Some(1)] {
            let options = vec![option("frame_warp", pick), option("frame_warp_reach", None)];
            let mut menu = Menu::new(arrange(options, controller::leaf(false).items, None, false));
            let rows = &menu.leaves[0].items;
            menu.places[0] = rows.iter().position(|r| r.key == "frame_warp").unwrap();
            let panel = menu.build(None);
            let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
            assert_eq!(row.label, "Reflex Frame Warp");
            assert!(panel.info.about.contains("upscaling off"));
            assert!(matches!(row.control, Control::Switch(on) if on == (pick == Some(1))));
            let advanced = menu.leaves.last().unwrap();
            let reach = advanced.items.iter().find(|r| r.key == "frame_warp_reach");
            assert_eq!(reach.is_some(), pick == Some(1));
            if let Some(reach) = reach {
                assert_eq!(reach.style.order, [1, 2, 3, 4, 5, 6]);
                assert_eq!(reach.style.default, Some(3));
                let Is::One { of, .. } = &reach.is else { panic!() };
                assert_eq!(&of[1..], ["1.0°", "1.5°", "1.9°", "2.5°", "3.0°", "4.0°"]);
            }
        }
    }

    #[test]
    fn display_can_select_sync_and_advanced_can_change_its_interval() {
        let rate = larp_game::settings::SETTINGS.iter().find(|d| d.key == "frame_rate").unwrap();
        let sync = rate.choice_index("sync").unwrap();
        let options = vec![option("frame_rate", rate.choice_index("auto")), option("sync_interval", Some(0))];
        let mut menu = Menu::new(arrange(options, Vec::new(), None, false));
        for (tab, key, next) in [("Display", "frame_rate", sync + 1), ("Advanced", "sync_interval", 2)] {
            menu.leaf = menu.leaves.iter().position(|page| page.name == tab).unwrap();
            let items = &menu.leaves[menu.leaf].items;
            menu.places[menu.leaf] = items.iter().position(|row| row.key == key).unwrap();
            assert!(menu.item().unwrap().about.contains("Sync"));
            menu.act(Do::Right, Instant::now());
            assert_eq!(menu.settle(), Some(Act::Set { key, to: next }));
        }
    }

    #[test]
    fn gameplay_notice_preserves_the_requested_choice_and_only_reports_missing_controls() {
        use crate::engine::Gameplay;
        let options = vec![
            option("first_person", Some(2)), option("first_person_fov", None),
            option("crowd_density", None), option("traffic_density", None),
        ];
        let mut menu = Menu::new(arrange(options, controller::leaf(false).items, None, false));
        let available = Gameplay { camera: true, lens: true, crowd: true, traffic: true };
        let fallback = Gameplay { camera: true, lens: false, crowd: false, traffic: true };
        for key in ["first_person", "first_person_fov", "crowd_density", "traffic_density"] {
            let page = menu.leaves.iter().position(|p| p.items.iter().any(|item| item.key == key)).unwrap();
            menu.leaf = page;
            menu.places[page] = menu.leaves[page].items.iter().position(|item| item.key == key).unwrap();
            for controls in [available, fallback, Gameplay { camera: false, lens: false, crowd: true, traffic: false }] {
                let panel = menu.build_with_gameplay(None, None, None, controls);
                assert_eq!(panel.info.notice.as_deref(), controls.notice(key), "{key}");
                if key == "first_person" {
                    let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
                    assert!(matches!(&row.control, Control::Stepper { value, .. } if value == "In vehicles"));
                }
            }
        }
    }

    #[test]
    fn display_shows_all_three_camera_modes_and_only_relevant_field_of_view() {
        for (pick, expected, visible) in [
            (None, "Off", false), (Some(0), "Off", false),
            (Some(1), "Everywhere", true), (Some(2), "In vehicles", true),
        ] {
            let options = vec![option("first_person", pick), option("first_person_fov", None)];
            let mut menu = Menu::new(arrange(options, controller::leaf(false).items, None, false));
            menu.leaf = menu.leaves.iter().position(|page| page.name == "Display").unwrap();
            let rows = &menu.leaves[menu.leaf].items;
            assert_eq!(rows.iter().any(|item| item.key == "first_person_fov"), visible);
            let index = rows.iter().position(|item| item.key == "first_person").unwrap();
            menu.places[menu.leaf] = index;
            let panel = menu.build(None);
            let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
            assert!(matches!(&row.control, Control::Stepper { value, count: 3, .. } if value == expected));
        }
    }

    #[test]
    fn picture_has_the_normal_filter_switch_and_advanced_keeps_each_level() {
        let key = "anisotropic_filtering";
        let def = larp_game::settings::SETTINGS.iter().find(|d| d.key == key).unwrap();
        for (index, choice) in def.choices.iter().enumerate() {
            let options = vec![option(key, Some(index))];
            let mut menu = Menu::new(arrange(options, controller::leaf(false).items, None, false));
            let rows = &menu.leaves[0].items;
            menu.places[0] = rows.iter().position(|i| i.key == key).unwrap();
            let view = menu.build(None);
            let Row::Setting(selected) = &view.rows[view.selected] else { panic!() };
            assert_eq!(selected.label, "16x anisotropic filtering");
            assert!(matches!(selected.control, Control::Switch(on) if on == (choice.value == 16.0)));
            let fine = menu.leaves.last().unwrap().items.iter().find(|i| i.key == key).unwrap();
            assert_eq!(fine.style.kind, Some(Kind::Stepper));
            assert_eq!(fine.style.order.len(), def.choices.len());
            assert!(matches!(fine.is, Is::One { at, .. } if at == index + 1));
            let now = Instant::now();
            menu.act(Do::Enter, now);
            let target = if choice.value == 16.0 { "off" } else { "16x" };
            assert_eq!(menu.settle(), Some(Act::Set { key, to: def.choice_index(target).unwrap() + 1 }));
        }
    }

    #[test]
    fn upscaler_waits_for_confirmation_and_cancel_leaves_the_running_value_alone() {
        let now = Instant::now();
        let mut m = example();
        assert_eq!(m.item().unwrap().key, "upscaler");
        m.act(Do::Right, now);
        assert!(m.unconfirmed.is_some());
        assert!(m.due(now + Duration::from_secs(10)).is_none());
        assert!(m.act(Do::Down, now).is_empty());
        m.act(Do::Up, now);
        assert!(matches!(m.item().unwrap().is, Is::One { at: 1, .. }));
        m.act(Do::Right, now);
        assert_eq!(m.act(Do::Enter, now), [Act::Set { key: "upscaler", to: 2 }]);
    }

    #[test]
    fn advanced_follows_a_fallback_without_changing_the_requested_provider() {
        for (name, asked) in [("auto", 4), ("dlss", 1), ("fsr", 2), ("xess", 3)] {
            let ready = if asked == 4 { 1 } else { asked };
            let rows = |active| {
                let mut provider = option("upscaler", None);
                provider.is = Is::Fixed { value: name.into(), by: "LARP_UPSCALER" };
                arrange_with(vec![provider, option("scaling_mode", None), option("upscaler_mode", None)],
                    Vec::new(), None, false, |id| { assert_eq!(id, asked); active })
            };
            let mut m = Menu::new(rows(ready));
            m.leaf = m.leaves.iter().position(|p| p.name == "Advanced").unwrap();
            let scale = |m: &Menu| m.leaves[m.leaf].items.iter().any(|row| row.key == "scaling_mode");
            assert!(!scale(&m));
            assert!(!m.backend_changed(|_| ready));
            m.armed = true;
            assert!(!m.backend_changed(|_| panic!("pending capture")));
            m.armed = false;
            assert!(m.backend_changed(|id| { assert_eq!(id, asked); 0 }));
            m.renew(rows(0));
            assert!(scale(&m));
            assert!(!m.backend_changed(|_| 0));
            let mut all = m.leaves.iter().flat_map(|leaf| &leaf.items);
            let provider = all.clone().find(|row| row.key == "upscaler").unwrap();
            assert!(matches!(&provider.is, Is::Fixed { value, by: "LARP_UPSCALER" } if value == name));
            assert_eq!(all.any(|row| row.key == "upscaler_mode"), asked != 4);
            assert!(m.backend_changed(|_| ready));
            m.renew(rows(ready));
            assert!(!scale(&m));
        }
    }

    #[test]
    fn render_scale_uses_the_normal_steps_only_for_taau() {
        let key = "scaling_mode";
        let normal = larp_game::normal::SETTINGS.iter().find(|o| o.key == key).unwrap();
        let order = catalog::order(normal);
        let provider = larp_game::settings::SETTINGS.iter().find(|o| o.key == "upscaler").unwrap();
        for name in ["off", "dlss", "fsr", "xess"] {
            for (step, &pick) in order.iter().enumerate() {
                let options = vec![option("upscaler", Some(provider.choice_index(name).unwrap())), option(key, Some(pick))];
                let mut menu = Menu::new(arrange_with(options, Vec::new(), None, false, |id| id));
                menu.leaf = menu.leaves.iter().position(|p| p.name == "Advanced").unwrap();
                let place = menu.leaves[menu.leaf].items.iter().position(|item| item.key == key);
                assert_eq!(place.is_some(), name == "off");
                let Some(place) = place else { continue };
                menu.places[menu.leaf] = place;
                let panel = menu.build(None);
                let Row::Setting(row) = &panel.rows[panel.selected] else { panic!() };
                assert_eq!(row.label, "Render scale");
                let Control::Slider { value, fraction } = &row.control else { panic!() };
                assert_eq!(value, normal.choices[pick].text);
                assert_eq!(*fraction, step as f32 / 10.0);
                assert_eq!(menu.resetting(), Some(Act::Set { key, to: 0 }));
            }
        }
    }

    #[test]
    fn a_game_owned_slider_visits_the_first_step_from_either_side() {
        for direction in [Do::Left, Do::Right] {
            let row = option("scaling_mode", None);
            assert!(row.style.default.is_none());
            let first = row.style.order[0];
            let mut m = Menu::new(vec![Leaf { name: "Advanced", items: vec![row] }]);
            m.act(direction, Instant::now());
            assert_eq!(m.settle(), Some(Act::Set { key: "scaling_mode", to: first }));
        }
    }

    #[test]
    fn shortcut_steps_skip_the_other_panel_key() {
        let key = |name: &str| larp_game::settings::SETTINGS.iter().find(|d| d.key == name).unwrap();
        let pick = |name, text| key(name).choice_index(text).unwrap();
        let rows = vec![option("menu_key", Some(pick("menu_key", "f2"))), option("panel_key", Some(pick("panel_key", "f3")))];
        let pages = arrange(rows, Vec::new(), None, false);
        let visible = |name, text| pages.iter().flat_map(|p| &p.items).find(|i| i.key == name).unwrap()
            .style.order.contains(&(pick(name, text) + 1));
        assert!(visible("panel_key", "f3") && visible("menu_key", "f2"));
        assert!(!visible("panel_key", "f2") && !visible("menu_key", "f3"));
    }

    #[test]
    fn controller_reset_needs_a_second_press_and_leaving_disarms_it() {
        let now = Instant::now();
        let mut m = example();
        m.leaf = 4;
        m.places[4] = m.leaves[4].items.iter().position(|i| i.key == "reset_pad").unwrap();
        assert_eq!(m.act(Do::Enter, now), []);
        m.act(Do::Up, now);
        m.act(Do::Down, now);
        assert_eq!(m.act(Do::Enter, now), []);
        assert_eq!(m.act(Do::Enter, now), [Act::Told("reset_pad")]);
    }

    #[test]
    fn xess_override_keeps_the_actual_limit_and_missing_runtime_visible_on_both_rows() {
        use generation::{Blocked, Cap};
        let mut state = MenuState { forced_xess: Some(4), ..Default::default() };
        state.live.upscaling = true;
        state.live.switch_xess = true;
        let choice = Choice { rate: 1, saved: Some(Backend::Fsr), run: None };
        for key in [MULTIPLIER, GENERATOR] {
            state.live.generators[2] = Ok(Cap { most: 2, known: true });
            let report = generation_report(&state, choice, key);
            assert_eq!(report.applies, Some("Without override"));
            assert_eq!(report.tag.as_deref(), Some("2x maximum"));
            assert!(report.notice.unwrap().contains("LARP_XESS_FG requests XeSS 4x. Limited to 2x."));
            state.live.generators[2] = Err(Blocked::NotInstalled);
            let report = generation_report(&state, choice, key);
            assert!(report.blocked && report.notice.unwrap().contains("XeSS frame generation is not installed"));
        }
        assert_eq!(generation_report(&state, choice, "upscaler"), Report::default());
    }

    #[test]
    fn package_errors_preserve_current_generation_advice() {
        use generation::{Blocked, Cap};
        let inherited = |key: &str, usual: &str| {
            let def = larp_game::settings::SETTINGS.iter().find(|d| d.key == key).unwrap();
            item(&settings::Shown { def, usual: usual.into(), pick: None, started: None, custom: None, fixed: None })
        };
        let items = vec![inherited(MULTIPLIER, "4x"), inherited(GENERATOR, "fsr")];
        let mut menu = Menu::new(vec![Leaf { name: "Graphics", items }]);
        let mut state = MenuState::default();
        state.live.upscaling = true;
        state.live.generators = [Err(Blocked::NeedsUnlock), Ok(Cap { most: 2, known: true }), Err(Blocked::Startup)];
        let why = "DLSS INT8 could not load.";
        for index in [0, 1] {
            menu.places[0] = index;
            for (running, prefix) in [(None, "Limited to"), (Some((Backend::Fsr, 2)), "Active at")] {
                state.live.running = running;
                menu.generation = Some(state.clone());
                let panel = menu.build_with_notices(None, None, Some(why));
                assert_eq!(panel.info.notice.unwrap(), format!("{prefix} 2x. FSR supports up to 2x."));
                let status = panel.status.unwrap();
                assert!(status.problem && status.text == why);
            }
        }
        state.live.running = None;
        state.live.generators[1] = Err(Blocked::NotInstalled);
        menu.generation = Some(state);
        let missing = menu.build_with_notices(None, None, Some(why));
        assert!(missing.info.notice.unwrap().contains("Install it under System"));
        assert_eq!(missing.status.unwrap().text, why);
        menu.leaves[0].items[1] = inherited(GENERATOR, "xess");
        let switched = menu.build_with_notices(None, None, Some(why));
        assert!(switched.info.notice.unwrap().contains("Restart the game to use it"));
        assert_eq!(switched.status.unwrap().text, why);
        assert_eq!(menu.build_with_notices(None, None, None).status.unwrap().text, "Frame generation is not running.");
    }

    #[test]
    fn generation_previews_show_inherited_rates_and_keep_auto_separate_from_reset() {
        let inherited = |key: &str, usual: &str| {
            let def = larp_game::settings::SETTINGS.iter().find(|d| d.key == key).unwrap();
            item(&settings::Shown { def, usual: usual.into(), pick: None, started: None, custom: None, fixed: None })
        };
        for (rate, count) in [("off", 1), ("2x", 2), ("4x", 4), ("5x", 5), ("6x", 6)] {
            let row = inherited(MULTIPLIER, rate);
            assert_eq!(row.generation_value(0), count);
            assert_eq!(row.generation_value(1), 1);
            let pages = arrange(vec![row, inherited(GENERATOR, "fsr")], vec![], None, false);
            assert_eq!(pages.iter().flat_map(|p| &p.items).any(|i| i.key == GENERATOR), count > 1);
        }
        let now = Instant::now();
        for (provider, code) in [("auto", 0), ("dlss", 1), ("fsr", 2), ("xess", 3)] {
            let row = inherited(GENERATOR, provider);
            assert_eq!(row.generation_value(0), code);
            assert_eq!(row.style.order.len(), 4);
            for (i, &at) in row.style.order.iter().enumerate() {
                assert_eq!(row.generation_value(at), i as u32);
                let def = larp_game::settings::SETTINGS.iter().find(|d| d.key == GENERATOR).unwrap();
                assert_eq!(def.choices[at - 1].value, i as f64);
            }
            let mut m = Menu::new(vec![Leaf { name: "Graphics", items: vec![row] }]);
            let label = Backend::from_setting(f64::from(code)).map_or_else(
                || generation::auto_label(&Default::default()), |v| v.name().to_string(),
            );
            m.generation = Some(MenuState::default());
            assert!(m.build(None).info.facts.contains(&("Default".into(), label)));
            if code != 0 {
                for _ in 0..code { m.act(Do::Left, now); }
                assert_eq!(m.settle(), Some(Act::Set { key: GENERATOR, to: 4 }));
                assert_eq!(m.resetting(), Some(Act::Set { key: GENERATOR, to: 0 }));
            }
        }
    }

    #[test]
    fn frame_generator_auto_and_each_explicit_choice_are_reachable_without_wrapping() {
        let now = Instant::now();
        let mut m = example();
        m.places[0] = m.leaves[0].items.iter().position(|i| i.key == "frame_generator").unwrap();
        for to in 1..=3 {
            m.act(Do::Right, now);
            assert_eq!(m.settle(), Some(Act::Set { key: "frame_generator", to }));
        }
        m.act(Do::Right, now);
        assert_eq!(m.settle(), None);
        assert_eq!(m.resetting(), Some(Act::Set { key: "frame_generator", to: 0 }));
    }

    #[test]
    fn pointer_uses_the_same_geometry_as_the_rendered_tabs() {
        let mut m = example();
        let size = [1280, 720];
        let view = m.build(None);
        let f = fit::settings(size.into(), 100).unwrap();
        let mut point = None;
        for y in (0..180).step_by(4) {
            for x in (0..1060).step_by(4) {
                let p = larp_overlay::Point::new(x as f32, y as f32);
                if view.target(p) == Some(Target::Tab(2)) {
                    point = Some([(f.x as f32 + x as f32 * f.scale) / 1280.0, (f.y as f32 + y as f32 * f.scale) / 720.0]);
                    break;
                }
            }
            if point.is_some() { break; }
        }
        m.visual.shown = Some((view, f, size));
        let click = Pointer { at: point.unwrap(), pressed: true, released: true, ..Pointer::default() };
        assert!(m.pointer(Some(click), Instant::now(), &mut Vec::new()));
        assert_eq!(m.leaf, 2);
        m.renew(example().leaves);
        assert!(!m.pointer(Some(click), Instant::now(), &mut Vec::new()));
        assert!(m.visual.shown.is_none());
    }

}
