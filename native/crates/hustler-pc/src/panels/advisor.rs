// VODKA Continued, 2026-12-28. Use the shared notice panels from ClemEsBot1 (6ada08ad).
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's shared F9 panel and advice (a0c9b4d9, 0f4c4eb4).
// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Adapted for the native panel worker from
// skuzadev's advisor on main (f71bf6b6, 0f331e08, e68a3ced, 274bf1a8).
// Original limiter concept from TrustNo1/Darner 04007a3, GPL-3.0-or-later.
//! Sample the game's own presents. No timers, queries or new writes on the renderer.

use std::time::{Duration, Instant};

use larp_overlay::{KeyHint, Limiter, Notice, count};

pub(super) const TICK: Duration = Duration::from_millis(500);
const RECOVER: Duration = Duration::from_secs(3);
const COOLDOWN: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    Off,
    #[default]
    Auto,
    Always,
}

impl Mode {
    pub(super) fn from_setting(value: u8) -> Self {
        match value {
            0 => Self::Off,
            2 => Self::Always,
            _ => Self::Auto,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Sample {
    pub fps: f32,
    pub cap: Option<u32>,
    pub busy: Option<f32>,
    /// Used and budget in bytes, matching the two DXGI pools.
    pub local: Option<[u64; 2]>,
    pub shared: Option<[u64; 2]>,
    pub short: bool,
    pub commit: Option<u64>,
    pub waiting: u64,
    pub world: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limit {
    Video,
    Memory,
    Shared,
    Shaders,
    Cap(u32),
    Gpu,
    Cpu,
    Unknown,
}

// VODKA Continued, 2026-12-27. Match the limiter and warning text in
// skuzadev's Normal advisor. Keep Native's higher selectable frame rates.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Features {
    upscaling: bool,
    neural: bool,
    reconstruction: bool,
    generation: bool,
}

impl Features {
    fn current() -> Self {
        let [upscaling, neural, reconstruction] = crate::render::dlss::feedback::advisor_features();
        let generation = crate::render::framegen::last_output().is_some_and(|g| g.frames.shown > 1);
        Self { upscaling, neural, reconstruction, generation }
    }
}

impl Limit {
    fn memory(self) -> bool {
        matches!(self, Self::Video | Self::Memory | Self::Shared)
    }

    fn label(self) -> String {
        match self {
            Self::Video => "VRAM is full",
            Self::Memory => "Windows memory limit nearly reached",
            Self::Shared => "Shared GPU memory is low",
            Self::Shaders => "Preparing shaders",
            Self::Cap(fps) => return format!("Capped at {fps} FPS"),
            Self::Gpu => "GPU is the limit",
            Self::Cpu => "CPU is the limit",
            Self::Unknown => "Measuring",
        }.into()
    }

    fn help(self, features: Features) -> &'static str {
        match self {
            Self::Video if !features.upscaling => "Turn on upscaling or lower the texture quality",
            Self::Video if features.neural => "Turn off Neural Rendering or lower the texture quality",
            Self::Video if features.reconstruction => "Turn off Ray Reconstruction or lower the texture quality",
            Self::Video => "Lower the texture quality or upscaling mode",
            Self::Memory => "Close apps, or see PC recommendations in the launcher",
            Self::Shared => "Close background apps",
            Self::Shaders => "Stutters should ease when this finishes",
            Self::Gpu if !features.upscaling => "Turn on upscaling",
            Self::Gpu if features.neural => "Turn off Neural Rendering or lower the upscaling mode",
            Self::Gpu if !features.generation => "Turn on frame generation or lower the upscaling mode",
            Self::Gpu => "Lower the upscaling mode",
            Self::Cpu if features.generation => "Lower draw distance and traffic. Close background apps",
            Self::Cpu if !features.upscaling => "Turn on upscaling, then frame generation",
            Self::Cpu => "Turn on frame generation or lower draw distance and traffic",
            Self::Cap(cap) => {
                let higher = larp_game::settings::SETTINGS.iter().find(|s| s.key == "frame_rate")
                    .is_some_and(|s| s.choices.iter().any(|c| c.value > f64::from(cap)));
                if higher {
                    "Settings offers higher fixed rates. Films may run slower"
                } else {
                    "No higher fixed rate in Settings. Sync follows the display"
                }
            }
            Self::Unknown => "Waiting for a frame limit or a supported GPU load reading.",
        }
    }
}

const PROBLEMS: [Limit; 4] = [Limit::Video, Limit::Memory, Limit::Shared, Limit::Shaders];

impl Sample {
    fn impaired(self) -> bool {
        self.fps < self.cap.map_or(45.0, |cap| cap as f32 * 0.90)
    }

    fn problems(self) -> [bool; 4] {
        let local = self.local.is_some_and(|[used, budget]| {
            let near = if self.short { 0.95 } else { 0.98 };
            budget > 0
                && (used > budget || (self.impaired() && used as f64 >= budget as f64 * near))
        });
        let ram = self.commit.is_some_and(|free| free < 2 << 30);
        let shared = self
            .shared
            .is_some_and(|[used, budget]| budget > 0 && used as f64 >= budget as f64 * 0.90);
        let shaders = self.world && (self.waiting >= 20 || (self.waiting >= 10 && self.impaired()));
        [local, ram, shared, shaders]
    }

    fn limit(self, previous: &mut Option<u32>, problems: [bool; 4]) -> Limit {
        let last = previous.take();
        for (kind, problem) in PROBLEMS.into_iter().zip(problems) {
            if problem {
                return kind;
            }
        }
        if self.waiting >= 10 || (self.waiting >= 4 && self.impaired()) {
            return Limit::Shaders;
        }
        if let Some(cap) = self.cap {
            if self.fps >= cap as f32 * 0.95 {
                *previous = Some(cap);
                return Limit::Cap(cap);
            }
            // Allow one sample just below the cap for whole-frame rounding.
            if last == Some(cap) && !self.impaired() {
                return Limit::Cap(cap);
            }
        }
        match self.busy.filter(|v| (0.0..=100.0).contains(v)) {
            Some(busy) if busy >= 85.0 => Limit::Gpu,
            Some(_) => Limit::Cpu,
            None => Limit::Unknown,
        }
    }
}

// Round to the displayed precision before deciding to repaint. Retain
// the last affected reading throughout the recovery window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    Budget(u64, u64, u64),
    Busy(u32),
    Commit(u64),
    Queued(u64),
}

impl Reading {
    fn of(sample: Sample, kind: Limit) -> Option<Self> {
        let tenths = |n: u64| (n as f64 * 10.0 / (1u64 << 30) as f64).round() as u64;
        match kind {
            Limit::Video | Limit::Shared => {
                let [used, budget] = if kind == Limit::Video {
                    sample.local?
                } else {
                    sample.shared?
                };
                Some(Self::Budget(tenths(used), tenths(budget), tenths(budget.saturating_sub(used))))
            }
            Limit::Memory => Some(Self::Commit(tenths(sample.commit?))),
            Limit::Gpu | Limit::Cpu => Some(Self::Busy(sample.busy?.round() as u32)),
            Limit::Shaders => Some(Self::Queued(sample.waiting)),
            _ => None,
        }
    }

    fn text(self, kind: Limit, warning: bool) -> String {
        match self {
            Self::Budget(_, _, left) if kind == Limit::Shared && !warning => format!("{:.1} GB left", left as f64 / 10.0),
            Self::Budget(used, budget, _) => format!("{:.1} of {:.1} GB", used as f64 / 10.0, budget as f64 / 10.0),
            Self::Commit(left) => format!("{:.1} GB left", left as f64 / 10.0),
            Self::Queued(n) => format!("{} left", count(n)),
            Self::Busy(n) if kind == Limit::Cpu => format!("GPU {n}% busy"),
            Self::Busy(n) => format!("{n}% busy"),
        }
    }
}

#[derive(Default)]
struct Track {
    reading: Option<Reading>,
    since: Option<Instant>,
    recovery: Option<Instant>,
    cooldown: Option<Instant>,
    active: bool,
}

impl Track {
    fn step(&mut self, now: Instant, on: bool, kind: Limit) {
        if self.cooldown.is_some_and(|until| now < until) {
            return;
        }
        if on {
            self.recovery = None;
            let sustain = if kind == Limit::Shaders { 3 } else { 5 };
            self.active |=
                now.duration_since(*self.since.get_or_insert(now)) >= Duration::from_secs(sustain);
        } else {
            self.since = None;
            if self.active && now.duration_since(*self.recovery.get_or_insert(now)) >= RECOVER {
                self.active = false;
                self.recovery = None;
                self.cooldown = Some(now + COOLDOWN);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Advisor {
    tracks: [Track; 4],
    last: Option<(Instant, u64)>,
    cap: Option<u32>,
    limit: Option<Limit>,
    live: Option<Reading>,
    features: Features,
    dismissed: Option<Limit>,
    hidden: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct View {
    limit: Option<Limit>,
    live: Option<Reading>,
    features: Features,
    warning: Option<Limit>,
    reading: Option<Reading>,
    mode: Mode,
    dismissed: Option<Limit>,
    hidden: bool,
    menu_key: u8,
    overridden: bool,
}

impl Advisor {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.last.map(|(now, _)| now + TICK)
    }

    pub(super) fn update(
        &mut self,
        now: Instant,
        mode: Mode,
        watched: bool,
        frames: u64,
        read: impl FnOnce(f32, bool) -> Sample,
    ) {
        if mode == Mode::Off && !watched {
            if self.last.take().is_some() {
                for track in &mut self.tracks {
                    // Turning alerts off should not bypass an existing cooldown.
                    *track = Track {
                        cooldown: track.cooldown,
                        ..Track::default()
                    };
                }
                self.limit = None;
                self.live = None;
                self.features = Features::default();
                self.cap = None;
            }
            return;
        }
        let Some((before, count)) = self.last else {
            self.last = Some((now, frames));
            return;
        };
        let elapsed = now.duration_since(before);
        if elapsed < TICK {
            return;
        }
        self.last = Some((now, frames));
        let presented = frames.saturating_sub(count);
        if presented == 0 || elapsed > TICK * 3 {
            // A stopped window or a paused worker cannot sustain an alert.
            self.cap = None;
            for track in &mut self.tracks {
                track.since = None;
                track.recovery = None;
            }
            return;
        }
        let sample = read(
            presented as f32 / elapsed.as_secs_f32(),
            watched || mode == Mode::Always,
        );
        let problems = sample.problems();
        let limit = sample.limit(&mut self.cap, problems);
        self.limit = Some(limit);
        self.live = Reading::of(sample, limit);
        self.features = Features::current();
        for ((track, kind), on) in self.tracks.iter_mut().zip(PROBLEMS).zip(problems) {
            track.step(now, on, kind);
            if on && track.active {
                track.reading = Reading::of(sample, kind);
            }
        }
    }

    pub(super) fn press(&mut self, view: View) {
        match view.mode {
            Mode::Always => self.hidden = !self.hidden,
            Mode::Auto if view.warning.is_some() => self.dismissed = view.warning,
            _ => {}
        }
    }

    pub(super) fn view(&self, mode: Mode, menu_key: u8, overridden: bool) -> View {
        let warning = PROBLEMS
            .into_iter()
            .zip(&self.tracks)
            .find(|(_, t)| t.active)
            .map(|(kind, track)| (kind, track.reading));
        View {
            mode,
            limit: self.limit,
            live: self.live,
            features: self.features,
            warning: warning.map(|w| w.0),
            reading: warning.and_then(|w| w.1),
            dismissed: self.dismissed,
            hidden: self.hidden,
            menu_key,
            overridden,
        }
    }
}

impl View {
    /// A provider can still be present at 1x after a reset. Use the same
    /// measured interval and threshold as the visible F9 generation row.
    pub(super) fn panel_limiter(self, panel: &larp_overlay::PerfView) -> Option<Limiter> {
        self.with_generation(panel.frame_generation.is_some()).limiter(panel.full.is_some())
    }

    pub(super) fn with_generation(mut self, generating: bool) -> Self {
        self.features.generation = generating;
        self
    }

    pub(super) fn takes_key(self) -> bool {
        !self.overridden
            && (self.mode == Mode::Always
                || (self.mode == Mode::Auto && self.dismissed.is_none() && self.warning.is_some()))
    }

    fn banner(self) -> Option<Limit> {
        match self.mode {
            Mode::Always if !self.hidden => self.warning.or(self.limit),
            Mode::Auto if self.dismissed.is_none() => self.warning,
            _ => None,
        }
    }

    pub(super) fn banner_changed(self, other: Self) -> bool {
        // A hidden Always bar still owns F11. Off must release the key
        // even though neither mode paints anything in that transition.
        self.takes_key() != other.takes_key()
            || self.banner() != other.banner()
            || (self.banner().is_some()
                && (
                    self.mode,
                    self.warning,
                    self.reading,
                    self.live,
                    self.features,
                    self.menu_key,
                    self.overridden,
                ) != (
                    other.mode,
                    other.warning,
                    other.reading,
                    other.live,
                    other.features,
                    other.menu_key,
                    other.overridden,
                ))
    }

    pub(super) fn always(self) -> bool {
        self.mode == Mode::Always
    }

    pub(super) fn notice(self, progress: bool) -> Option<Notice> {
        let kind = self.banner()?;
        if self.warning.is_none() {
            // A limiter bar would only repeat the progress card above it.
            if progress && kind == Limit::Shaders {
                return None;
            }
            return self.limiter(true).map(Notice::Limiter);
        }
        let (title, detail) = match kind {
            Limit::Video => ("VRAM nearly full", format!("FPS drops, stutters and blurry textures are likely. {}.", kind.help(self.features))),
            Limit::Memory => ("Windows memory limit nearly reached",
                "The game may crash even if memory looks free. Close apps, or see PC recommendations in the launcher.".into()),
            Limit::Shared => ("Shared GPU memory nearly full", "The game may stutter or crash. Close background apps.".into()),
            Limit::Shaders => ("Preparing shaders", "The game may stutter or show objects late until the shaders are ready.".into()),
            _ => return None,
        };
        let headline = self.reading.map_or_else(|| title.to_owned(), |r| format!("{title}, {}", r.text(kind, true)));
        let mut keys = vec![KeyHint {
            keys: vec![format!("F{}", self.menu_key.saturating_sub(0x6f))],
            action: "Settings".into(),
        }];
        if !self.overridden {
            keys.push(KeyHint { keys: vec!["F11".into()], action: "Dismiss".into() });
        }
        Some(Notice::Warning { headline, detail, keys })
    }

    pub(super) fn limiter(self, full: bool) -> Option<Limiter> {
        let kind = self.limit?;
        if kind == Limit::Unknown || (!full && (!kind.memory() || (self.mode == Mode::Auto && self.dismissed == Some(kind)))) {
            return None;
        }
        Some(Limiter {
            headline: kind.label(),
            figure: self.live.map(|v| v.text(kind, false)),
            tip: Some(kind.help(self.features).into()),
            urgent: kind.memory(),
        })
    }

    pub(super) fn menu_limiter(self) -> Option<Limiter> {
        let status = match self.mode {
            Mode::Auto if self.dismissed.is_some() => "Alerts dismissed until restart.",
            Mode::Always if self.hidden && self.overridden => "Move the overlay key from F11 to restore the bar.",
            Mode::Always if self.hidden => "F11 restores the bar.",
            _ => return self.limiter(true),
        };
        let mut limiter = self.limiter(true).unwrap_or_else(|| Limiter {
            headline: Limit::Unknown.label(), figure: None, tip: None, urgent: false,
        });
        limiter.tip = Some(status.into());
        Some(limiter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Sample {
        Sample {
            fps: 60.0,
            cap: Some(60),
            world: true,
            ..Sample::default()
        }
    }

    #[test]
    fn only_real_pressure_and_sustained_ingame_backlogs_raise_alerts() {
        let mut s = Sample {
            local: Some([98, 100]),
            shared: Some([99, 0]),
            waiting: 10,
            ..sample()
        };
        assert_eq!(s.problems(), [false; 4]);
        s.fps = 53.0;
        assert_eq!(s.problems(), [true, false, false, true]);
        s.local = Some([95, 100]);
        s.world = false;
        s.waiting = 20;
        assert_eq!(s.problems(), [false; 4]);
        s.short = true;
        assert_eq!(s.problems(), [true, false, false, false]);
        s.fps = 60.0;
        s.world = true;
        s.commit = Some(2 << 30);
        assert_eq!(s.problems(), [false, false, false, true]);
        s.local = Some([101, 100]);
        s.shared = Some([90, 100]);
        s.commit = Some((2 << 30) - 1);
        assert_eq!(s.problems(), [true; 4]);
        assert_eq!(s.limit(&mut None, s.problems()), Limit::Video);
        let unknown = Sample {
            busy: Some(f32::NAN),
            local: Some([1, 0]),
            ..Default::default()
        };
        assert_eq!(unknown.limit(&mut None, unknown.problems()), Limit::Unknown);
    }

    #[test]
    fn the_cap_has_one_tick_of_grace_and_bad_readings_never_blame_a_processor() {
        let mut cap = None;
        let mut s = Sample {
            busy: Some(85.0),
            ..sample()
        };
        let mut limit = |s: Sample| s.limit(&mut cap, s.problems());
        assert_eq!(limit(s), Limit::Cap(60));
        s.fps = 55.0;
        assert_eq!(limit(s), Limit::Cap(60));
        assert_eq!(limit(s), Limit::Gpu);
        s.busy = Some(84.0);
        assert_eq!(limit(s), Limit::Cpu);
        s.busy = None;
        assert_eq!(limit(s), Limit::Unknown);
        s.waiting = 4;
        s.cap = None;
        s.fps = 44.9;
        assert_eq!(limit(s), Limit::Shaders);
        assert_eq!(s.problems(), [false; 4]);
    }

    #[test]
    fn a_spike_cannot_replace_a_recovering_warning_or_borrow_its_time() {
        let t = Instant::now();
        let mut a = Advisor::default();
        let mut step = |n, memory, shared| {
            a.update(
                t + TICK * n,
                Mode::Auto,
                false,
                n as u64 * 30,
                |_, need_busy| {
                    assert!(!need_busy);
                    Sample {
                        commit: memory,
                        shared,
                        ..sample()
                    }
                },
            );
            a.view(Mode::Auto, 0x79, false).banner()
        };
        for n in 0..11 {
            assert_eq!(step(n, Some(0), None), None);
        }
        assert_eq!(step(11, Some(0), None), Some(Limit::Memory));
        for n in 12..18 {
            assert_eq!(step(n, None, Some([90, 100])), Some(Limit::Memory));
        }
        assert_eq!(step(18, None, Some([90, 100])), None);
        for n in 19..22 {
            assert_eq!(step(n, Some(0), Some([90, 100])), None);
        }
        assert_eq!(step(22, Some(0), Some([90, 100])), Some(Limit::Shared));
        for n in 23..388 {
            assert_ne!(step(n, Some(0), None), Some(Limit::Memory));
        }
        assert_eq!(step(388, Some(0), None), Some(Limit::Memory));
    }

    #[test]
    fn recovery_keeps_its_last_reading_and_cooldown_survives_off() {
        let mut a = Advisor::default();
        let t = Instant::now();
        for n in 0..=30 {
            let mode = if n == 18 { Mode::Off } else { Mode::Auto };
            a.update(t + TICK * n, mode, false, n.into(), |_, _| Sample {
                waiting: if (8..=17).contains(&n) { 0 } else { 23 },
                ..sample()
            });
            let view = a.view(mode, 0x79, false);
            if (7..14).contains(&n) {
                assert!(matches!(view.notice(false), Some(Notice::Warning { headline, .. })
                    if headline == "Preparing shaders, 23 left"));
            } else {
                assert!(view.notice(false).is_none());
            }
        }
    }

    #[test]
    fn no_queries_on_idle_or_duplicate_ticks_and_no_time_credited_for_a_pause() {
        let t = Instant::now();
        let mut a = Advisor::default();
        let never = |_, _| panic!("unexpected query");
        a.update(t, Mode::Off, false, 0, never);
        assert!(a.deadline().is_none());
        a.update(t, Mode::Auto, false, 0, never);
        let backlog = |_, _| Sample {
            waiting: 20,
            ..sample()
        };
        for n in 1..=6 {
            a.update(t + TICK * n, Mode::Auto, false, n.into(), backlog);
            a.update(t + TICK * n, Mode::Auto, false, n.into(), never);
        }
        a.update(t + TICK * 7, Mode::Auto, false, 6, never);
        for n in 8..14 {
            a.update(t + TICK * n, Mode::Auto, false, n.into(), backlog);
            assert!(a.view(Mode::Auto, 0x79, false).notice(false).is_none());
        }
        a.update(t + TICK * 14, Mode::Auto, false, 14, backlog);
        assert_eq!(
            a.view(Mode::Auto, 0x79, false).banner(),
            Some(Limit::Shaders)
        );
        a.update(t + TICK * 15, Mode::Off, true, 15, backlog);
        let off = a.view(Mode::Off, 0x79, false);
        assert!(off.notice(false).is_none() && !off.takes_key());
        assert_eq!(off.limit, Some(Limit::Shaders));
        a.update(t + TICK * 16, Mode::Off, false, 16, never);
        assert!(a.deadline().is_none());
    }

    #[test]
    fn compact_only_shows_memory_and_a_healthy_film_does_not_warn() {
        let s = Sample {
            fps: 30.0,
            cap: Some(30),
            local: Some([98, 100]),
            ..sample()
        };
        assert_eq!(s.problems(), [false; 4]);
        for limit in [
            Limit::Cap(30),
            Limit::Unknown,
            Limit::Gpu,
            Limit::Cpu,
            Limit::Shaders,
            Limit::Shared,
            Limit::Video,
            Limit::Memory,
        ] {
            let v = View {
                limit: Some(limit),
                ..Default::default()
            };
            let memory = matches!(limit, Limit::Video | Limit::Memory | Limit::Shared);
            assert_eq!(v.limiter(false).is_some(), memory);
            let full = v.limiter(true);
            assert!(!v.with_generation(true).limiter(true).and_then(|l| l.tip).unwrap_or_default().contains("frame generation"));
            assert_eq!(full.is_some(), limit != Limit::Unknown);
            assert!(full.is_none_or(|l| l.urgent == memory && l.tip.is_some()));
        }
    }

    #[test]
    fn advice_tracks_output_instead_of_the_requested_mode() {
        let v = View { limit: Some(Limit::Gpu), features: Features { upscaling: true, ..Default::default() }, ..Default::default() };
        let tip = |v: View| v.limiter(true).unwrap().tip.unwrap();
        assert!(tip(v.with_generation(false)).contains("Turn on frame generation"));
        assert!(!tip(v.with_generation(true)).contains("frame generation"));
        for (rate, generating) in [(1.0, false), (1.05, false), (2.0, true)] {
            let mut stats = super::super::Figures::of_frames(&[20.0; 120]);
            stats.shown = Some((rate, "FSR"));
            let panel = stats.view(true, None);
            let advice = v.with_generation(!generating).panel_limiter(&panel).unwrap();
            assert_eq!(panel.frame_generation.is_some(), generating);
            assert_eq!(advice.tip.unwrap().contains("Turn on frame generation"), !generating);
        }
        assert!(Limit::Cap(30).help(v.features).contains("Films"));
        assert!(Limit::Cap(300).help(v.features).contains("Sync"));
        let pressure = View { limit: Some(Limit::Video), ..v };
        assert!(!tip(pressure).contains("Ray Reconstruction"));
        let with_rr = Features { reconstruction: true, ..pressure.features };
        assert!(tip(View { features: with_rr, ..pressure }).contains("Ray Reconstruction"));
        let with_nr = Features { neural: true, ..with_rr };
        assert!(tip(View { features: with_nr, ..pressure }).contains("Neural Rendering"));
    }

    #[test]
    fn progress_only_suppresses_the_duplicate_shader_bar() {
        let v = View { mode: Mode::Always, limit: Some(Limit::Shaders), live: Some(Reading::Queued(1200)), ..Default::default() };
        assert!(matches!(v.notice(false), Some(Notice::Limiter(l)) if l.figure.as_deref() == Some("1,200 left")));
        assert!(v.notice(true).is_none());
        let warning = View { warning: Some(Limit::Shaders), reading: Some(Reading::Queued(222)), ..v };
        assert!(matches!(warning.notice(true), Some(Notice::Warning { headline, .. }) if headline == "Preparing shaders, 222 left"));
        let gpu = View { limit: Some(Limit::Gpu), live: Some(Reading::Busy(97)), ..v };
        assert!(matches!(gpu.notice(true), Some(Notice::Limiter(l)) if l.figure.as_deref() == Some("97% busy")));
    }

    #[test]
    fn stable_warning_keeps_its_own_reading_while_live_advice_changes() {
        let v = View {
            mode: Mode::Auto, warning: Some(Limit::Memory), reading: Some(Reading::Commit(14)),
            limit: Some(Limit::Cpu), live: Some(Reading::Busy(55)), ..Default::default()
        };
        assert!(matches!(v.notice(false), Some(Notice::Warning { headline, .. }) if headline.ends_with("1.4 GB left")));
        assert_eq!(v.menu_limiter().unwrap().figure.as_deref(), Some("GPU 55% busy"));
        assert!(v.limiter(false).is_none());
    }

    #[test]
    fn dismiss_only_hides_auto_and_its_compact_duplicate() {
        let mut a = Advisor {
            limit: Some(Limit::Video),
            ..Default::default()
        };
        a.tracks[0].active = true;
        let override_key = a.view(Mode::Auto, 0x71, true);
        assert!(!override_key.takes_key());
        assert!(matches!(override_key.notice(false), Some(Notice::Warning { keys, .. })
            if keys.iter().flat_map(|k| &k.keys).all(|key| key != "F11")));
        let v = a.view(Mode::Auto, 0x71, false);
        assert!(v.takes_key());
        assert!(matches!(v.notice(false), Some(Notice::Warning { keys, .. })
            if keys[0].keys == ["F2"] && keys[1].keys == ["F11"]));
        a.press(v);
        let v = a.view(Mode::Auto, 0x71, false);
        assert!(!v.takes_key() && v.notice(false).is_none());
        assert!(v.limiter(false).is_none());
        assert_eq!(v.limiter(true).unwrap().headline, "VRAM is full");
        assert!(v.menu_limiter().unwrap().tip.unwrap().contains("dismissed"));
        let always = a.view(Mode::Always, 0x71, false);
        assert!(always.notice(false).is_some());
        a.press(always);
        let hidden = a.view(Mode::Always, 0x71, false);
        assert!(hidden.takes_key() && hidden.notice(false).is_none());
        assert!(hidden.banner_changed(a.view(Mode::Off, 0x71, false)));
        a.press(hidden);
        assert!(a.view(Mode::Always, 0x71, false).notice(false).is_some());
        assert!(a.view(Mode::Auto, 0x71, false).notice(false).is_none());
    }
}
