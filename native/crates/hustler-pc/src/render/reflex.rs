// VODKA Continued, 2026-12-28. Use Normal's direct NVAPI Reflex path when Streamline cannot initialize.
// VODKA Continued, 2026-12-28. Adapt skuzadev's Streamline frame limits (5080a450) to Native's pace clock.
// VODKA Continued, 2026-12-28. Adapt skuzadev's Reflex opt-in and frame activation tracking (0e53bc94) to Native.
// VODKA Continued, 2026-12-28. Match Normal's Reflex and Anti-Lag 2 controls and live feedback in Native F10.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Reflex: the driver holds the engine's update at the beginning of a frame until the card can take what it makes, so that the player's input is
//! read as late as it can be. It has to hear where each frame's simulation, submission and present begin and end, under one number; frame
//! generation needs the same. (The way of larp-dilih 1.2.2: GPL-3.0.)
//!
//! The number is given at the engine's tick ([`tick`]), waits for the render thread when the frame heaps turn ([`built`]), joins a row when that
//! thread begins the frame ([`posted`]), and the thread that feeds the queues takes the oldest ([`submits`]) for its present ([`present_call`]).
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use windows::Win32::System::Threading::GetCurrentThread;
use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;

use super::streamline;

pub(super) mod nvapi;

fn direct(nvidia: bool, requested: bool, streamline: bool, play: bool) -> bool {
    nvidia && requested && !streamline && play
}

/// Called once after selecting the device, before any title threads run.
pub(crate) fn install() -> bool {
    if streamline::reflex_ready() {
        return true;
    }
    let Some(card) = super::card::get() else { return false };
    let play = std::env::var_os("VODKA_NATIVE_VALIDATE").is_none() && super::only_compiles().is_none() && !super::only_collects();
    if direct(card.nvidia, streamline::wanted(), streamline::reflex_ready(), play) {
        nvapi::bind(&card.device);
    }
    nvapi::bound()
}

fn ready() -> bool {
    streamline::reflex_ready() || nvapi::bound()
}

fn intel_pause() -> bool {
    paused(super::xefg::presents() || (nvapi::bound() && super::framegen::plan().1 == super::framegen::Owner::Intel))
}

/// Streamline's numbers for what a marker says.
const SIMULATION: [u32; 2] = [0, 1];
const SUBMISSION: [u32; 2] = [2, 3];
const PRESENT: [u32; 2] = [4, 5];
/// More frames than these are never on their way: what is older did not come to its present.
const POSTED: usize = 4;

static LAST: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limit {
    Off,
    Base,
    Output,
    Fixed(u32),
}

impl Limit {
    fn parse(value: &str) -> Self {
        match value.trim() {
            "" | "0" | "off" => Self::Off,
            "1" | "base" => Self::Base,
            "output" => Self::Output,
            other => match other.parse() {
                Ok(us @ 1_000..=200_000) => Self::Fixed(us),
                _ => {
                    tracing::warn!("Invalid LARP_SL_REFLEX_LIMIT, leaving the Streamline limit off");
                    Self::Off
                }
            },
        }
    }

    fn interval(self, base: u32, dlss_extras: u32) -> u32 {
        if base == 0 {
            return 0;
        }
        match self {
            Self::Off => 0,
            Self::Base => base,
            Self::Output => base.div_ceil(dlss_extras.saturating_add(1)),
            Self::Fixed(us) => us,
        }
    }
}

/// Stable across a forced DLSS-G stop after Reflex has refused a shorter interval.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Output {
    base: u32,
    chosen: u32,
    requested: u32,
}

impl Output {
    fn timing(self, (accepted, extras): (u32, u32)) -> (u32, Option<Self>) {
        // Until a replacement is accepted we still pace the previous options.
        // Their refusal must not block the new request. After automatic Off
        // the original request stays selected and its refusal still applies.
        let current = self.requested != 0 && (extras == 0 || accepted == self.requested);
        (Limit::Output.interval(self.base, extras), current.then_some(self))
    }
}

fn timing(chosen: u32, requested: u32) -> (u32, Option<Output>) {
    static LIMIT: OnceLock<Limit> = OnceLock::new();
    let limit = LIMIT.get_or_init(|| Limit::parse(&std::env::var("LARP_SL_REFLEX_LIMIT").unwrap_or_default()));
    let base = super::pace::interval_us();
    if *limit == Limit::Output && base != 0 {
        Output { base, chosen, requested }.timing(streamline::generation_options())
    } else {
        (limit.interval(base, 0), None)
    }
}

/// Frames, and whether a tick gave their number.
#[derive(Default)]
struct Row {
    active: bool,
    raw: nvapi::Session,
    limit_us: u32,
    refused_output: Option<Output>,
    activation: u64,
    tick: Option<u64>,
    built: Option<u64>,
    posted: VecDeque<(u64, bool)>,
    current: Option<(u64, bool)>,
    submitting: Option<std::thread::ThreadId>,
    presenting: Option<(u64, bool)>,
}
static ROW: LazyLock<Mutex<Row>> = LazyLock::new(|| Mutex::new(Row::default()));

impl Row {
    fn apply(&mut self, given: &AtomicU64, mode: u32, paused: bool, limit_us: u32, output: Option<Output>, tell: impl FnOnce(u32, u32) -> i32) {
        let mode = if paused { 0 } else { mode };
        let limit_us = if mode == 0 { 0 } else { limit_us };
        // A refusal stops frame tokens, which turns generation off. Retrying
        // at the base rate would start the same rejected cycle again.
        let unchanged = match self.refused_output {
            Some(failed) => output == Some(failed),
            None => self.limit_us == limit_us,
        };
        if given.load(Relaxed) as u32 == mode && unchanged {
            return;
        }
        let said = tell(mode, limit_us);
        let active = mode != 0 && said == 0;
        if self.active != active {
            *self = Self { active, activation: self.activation.wrapping_add(1), ..Self::default() };
        }
        self.limit_us = limit_us;
        self.refused_output = if mode != 0 && said != 0 { output } else { None };
        given.store(attempt(mode, said), Relaxed);
        let name = ["off", "on", "on with boost"][mode.min(2) as usize];
        if nvapi::bound() {
            self.raw.start();
            tracing::info!("Reflex: {name} (NVAPI says {said})");
        } else {
            tracing::info!(limit_us, markers_opt = streamline::markers_to_optimize(), "Reflex: {name} (Streamline says {said})");
        }
    }

    fn begin(&mut self, activation: u64, frame: u64) -> bool {
        if !self.active || self.activation != activation {
            return false;
        }
        self.tick = Some(frame);
        true
    }

    fn post(&mut self, token: u64) {
        let built = self.built.take();
        if self.active && token == 0 {
            self.posted.push_back(built.map_or_else(|| (number(), false), |frame| (frame, true)));
            while self.posted.len() > POSTED {
                self.posted.pop_front();
            }
        }
    }

    fn end_submission(&mut self, waiting: Option<std::thread::ThreadId>) -> Option<u64> {
        if waiting.is_some() && waiting != self.submitting {
            return None;
        }
        self.submitting.take()?;
        self.current.map(|(frame, _)| frame)
    }
}

/// Sleeps, microseconds slept; presents under a tick's number and under one of their own; refused.
static COUNTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn row() -> MutexGuard<'static, Row> {
    ROW.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn with_xefg() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("LARP_REFLEX_WITH_XEFG").is_some_and(|v| v == "1"))
}

fn paused(intel: bool) -> bool {
    intel && !with_xefg()
}

fn number() -> u64 {
    LAST.fetch_add(1, Relaxed) + 1
}

/// A null-tag submission may outlive the last frame that needed Reflex.
pub(super) fn cleanup_number() -> u64 {
    number()
}

/// How long the two threads that make a frame take for it, and how much of that they work: the game's tick on its update thread, and the render thread
/// from one frame's beginning to the next. (Microseconds, the processor's own count of clocks, and how many. Whoever is at work all the time is what
/// the frame waits for.)
struct Took {
    of: [AtomicU64; 3],
}
static TICKED: Took = Took { of: [const { AtomicU64::new(0) }; 3] };
static BETWEEN: Took = Took { of: [const { AtomicU64::new(0) }; 3] };
static DRAWN: Took = Took { of: [const { AtomicU64::new(0) }; 3] };

/// A moment on this thread: the time, and what the thread has worked so far.
#[derive(Clone, Copy)]
struct Moment(Instant, u64);

impl Moment {
    fn now() -> Moment {
        let mut clocks = 0;
        // SAFETY: this thread's own handle and a number of ours.
        let _ = unsafe { QueryThreadCycleTime(GetCurrentThread().0, &mut clocks) };
        Moment(Instant::now(), clocks)
    }
}

impl Took {
    fn add(&self, from: Moment, to: Moment) {
        let time = to.0.saturating_duration_since(from.0).as_micros() as u64;
        // (A loading screen is no frame.)
        if time < 250_000 {
            for (sum, more) in self.of.iter().zip([time, to.1.saturating_sub(from.1), 1]) {
                sum.fetch_add(more, Relaxed);
            }
        }
    }

    /// Since the last time it was asked.
    fn said(&self, clocks_a_microsecond: f64) -> String {
        let [time, clocks, count] = self.of.each_ref().map(|n| n.swap(0, Relaxed) as f64);
        format!("{:.1} ms ({:.0} % of it at work)", time / count.max(1.0) / 1000.0, 100.0 * clocks / clocks_a_microsecond / time.max(1.0))
    }
}

/// What the processor counts in a microsecond, from the count itself.
fn clocks() -> f64 {
    static OF: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *OF.get_or_init(|| {
        let from = Moment::now();
        while from.0.elapsed().as_micros() < 2000 {
            std::hint::spin_loop();
        }
        let to = Moment::now();
        ((to.1 - from.1) as f64 / to.0.duration_since(from.0).as_micros().max(1) as f64).max(1.0)
    })
}

thread_local! {
    static LATELY: std::cell::Cell<Option<Moment>> = const { std::cell::Cell::new(None) };
}

/// Last attempt. Publish mode and result together so F10 never pairs a
/// rejection with another mode. The row also remembers the attempted limit.
static GIVEN: AtomicU64 = AtomicU64::new(u64::MAX);

fn attempt(mode: u32, code: i32) -> u64 {
    u64::from(mode) | (u64::from(code as u32) << 32)
}

pub(crate) fn status() -> String {
    let (chosen, mode) = streamline::reflex_modes();
    let mode = if nvapi::bound() { chosen } else { mode };
    let notice = status_for(chosen, mode, intel_pause(), ready() && !nvapi::failed(), GIVEN.load(Relaxed));
    if notice.is_empty() && chosen != 0 && nvapi::bound() {
        "Using the NVIDIA driver directly (NVAPI).".into()
    } else {
        notice.into()
    }
}

fn status_for(chosen: u32, mode: u32, paused: bool, ready: bool, given: u64) -> &'static str {
    if paused {
        return if chosen == 0 { "" } else { "Paused while XeSS owns presentation." };
    }
    if !ready {
        return if chosen == 0 { "" } else { "Not available: Reflex needs NVIDIA support through Streamline or NVAPI." };
    }
    if given as u32 != mode {
        return "Given to the driver at the title's next frame.";
    }
    if given >> 32 != 0 {
        return "The driver refused the mode.";
    }
    if chosen != mode { "DLSS frame generation requires Reflex On." } else { "" }
}

/// Serialize the mode change with markers. Sleep and the engine run outside this lock.
fn active() -> Option<MutexGuard<'static, Row>> {
    if !ready() {
        return None;
    }
    if nvapi::bound() {
        loop {
            let mut frames = row();
            let mode = streamline::reflex_modes().0;
            let paused = intel_pause();
            if mode != 0 && !paused && !nvapi::initialized() {
                drop(frames);
                nvapi::initialize();
                continue;
            }
            frames.apply(&GIVEN, mode, paused, 0, None, nvapi::mode);
            return frames.active.then_some(frames);
        }
    }
    let mut row = row();
    let (chosen, mode, requested) = streamline::reflex_request();
    let (limit, output) = timing(chosen, requested);
    row.apply(&GIVEN, mode, paused(super::xefg::presents()), limit, output, streamline::reflex_mode);
    row.active.then_some(row)
}

fn mark(kind: u32, frame: u64) {
    let code = if nvapi::bound() { nvapi::mark(kind, frame) } else { streamline::reflex_marker(kind, frame) };
    COUNTS[4].fetch_add((code != 0).into(), Relaxed);
}

/// The engine's functions as they were.
pub(crate) static TICKS: AtomicUsize = AtomicUsize::new(0);
pub(crate) static POSTS: AtomicUsize = AtomicUsize::new(0);

/// In place of the engine's tick, on its update thread.
pub(crate) extern "system" fn tick(state: usize) -> usize {
    // SAFETY: the function whose place this took.
    let function: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(TICKS.load(Acquire)) };
    let engine = |state| {
        super::antilag::tick_start();
        let from = Moment::now();
        if let Some(last) = LATELY.get() {
            BETWEEN.add(last, from);
        }
        let result = function(state);
        let to = Moment::now();
        TICKED.add(from, to);
        LATELY.set(Some(to));
        result
    };
    let Some((activation, sleep)) = active().map(|mut row| {
        let sleep = if nvapi::bound() { row.raw.before_tick() } else { streamline::should_sleep(row.limit_us != 0) };
        (row.activation, sleep)
    }) else {
        return engine(state);
    };
    let frame = number();
    if sleep {
        let began = Instant::now();
        let code = if nvapi::bound() { nvapi::sleep() } else { streamline::reflex_sleep(frame) };
        COUNTS[4].fetch_add((code != 0).into(), Relaxed);
        COUNTS[0].fetch_add(1, Relaxed);
        COUNTS[1].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
    }
    if let Some(mut row) = active() && row.begin(activation, frame) {
        mark(SIMULATION[0], frame);
    }
    let result = engine(state);
    let mut row = row();
    if row.tick == Some(frame) {
        row.tick = None;
        mark(SIMULATION[1], frame);
    }
    result
}

/// The frame heaps turn: the tick has a frame for the render thread.
pub(super) fn built() {
    if !ready() {
        return;
    }
    let mut row = row();
    if let Some(frame) = row.tick.take() {
        mark(SIMULATION[1], frame);
        row.built = Some(frame);
    }
}

/// In place of the engine's function with which its render thread begins a frame. (One that has its token already is shown again.)
pub(crate) extern "system" fn posted(token: u64) -> u64 {
    // SAFETY: the function whose place this took.
    let engine: extern "system" fn(u64) -> u64 = unsafe { std::mem::transmute(POSTS.load(Acquire)) };
    super::dlss::frame_begins();
    let now = Moment::now();
    if let Some(last) = LATELY.replace(Some(now)) {
        DRAWN.add(last, now);
    }
    if ready() && !intel_pause() {
        row().post(token);
    }
    engine(token)
}

/// The thread that feeds the queues begins a frame.
pub(super) fn submits() {
    let Some(mut row) = active() else { return };
    let frame = row.posted.pop_front().unwrap_or_else(|| (number(), false));
    row.current = Some(frame);
    row.submitting = Some(std::thread::current().id());
    mark(SUBMISSION[0], frame.0);
}

pub(super) fn before_pace() {
    if ready() && let Some(frame) = row().end_submission(Some(std::thread::current().id())) {
        mark(SUBMISSION[1], frame);
    }
}

/// The frame token is needed before drawing. A failed draw never calls Present.
pub(super) fn prepare_present() -> u64 {
    let Some(mut row) = active() else { return 0 };
    if let Some(frame) = row.end_submission(None) {
        mark(SUBMISSION[1], frame);
    }
    let current = row.current.take().unwrap_or_else(|| (number(), false));
    row.presenting = Some(current);
    current.0
}

/// Only the first DXGI call of a manual pair belongs to the title frame.
pub(super) fn present_call<T>(frame: u64, call: impl FnOnce() -> T) -> T {
    if frame == 0 {
        return call();
    }
    bracket(&ROW, frame, mark, call)
}

fn bracket<T>(frames: &Mutex<Row>, frame: u64, mut emit: impl FnMut(u32, u64), call: impl FnOnce() -> T) -> T {
    let activation = {
        let mut row = frames.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((pending, ticked)) = row.presenting && pending == frame {
            row.presenting = None;
            COUNTS[if ticked { 2 } else { 3 }].fetch_add(1, Relaxed);
            emit(PRESENT[0], frame);
            Some(row.activation)
        } else {
            None
        }
    };
    let start = nvapi::bound().then(Instant::now);
    let result = call();
    let took = start.map(|s| s.elapsed().as_micros() as u64);
    if let Some(activation) = activation {
        let mut row = frames.lock().unwrap_or_else(PoisonError::into_inner);
        if row.activation == activation {
            emit(PRESENT[1], frame);
            if let Some(us) = took { row.raw.shown(frame, us); }
        }
    }
    result
}

/// What the log says of it now and then.
pub(super) fn line() -> Option<String> {
    ready().then(|| {
        nvapi::auto_line();
        let [sleeps, slept, ticked, own, refused] = COUNTS.each_ref().map(|c| c.load(Relaxed));
        let clocks = clocks();
        let frame = format!(
            "a frame: the game's tick takes {}, between two {}; the render thread from one to the next {}",
            TICKED.said(clocks),
            BETWEEN.said(clocks),
            DRAWN.said(clocks)
        );
        format!(
            "{frame}; Reflex: {sleeps} sleeps of {:.2} ms on average; {ticked} presents under their tick's number, {own} under one of their own; {refused} calls refused",
            slept as f64 / 1000.0 / sleeps.max(1) as f64
        )
    })
}

#[cfg(test)]
mod feedback_tests {
    use super::*;

    #[test]
    fn direct_fallback_requires_nvidia_play_and_a_missing_streamline_backend() {
        for bits in 0..16 {
            assert_eq!(direct(bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0), bits == 11);
        }
    }

    #[test]
    fn the_limit_needs_a_clock_and_follows_only_accepted_dlss_extras() {
        for value in ["", "off", "0", "BASE", "Output", "999", "200001", "-1000", "4294967296"] {
            assert_eq!(Limit::parse(value), Limit::Off, "{value}");
        }
        for value in ["1", " base "] {
            assert_eq!(Limit::parse(value), Limit::Base);
        }
        for us in [1_000, 12_345, 200_000] {
            assert_eq!(Limit::parse(&us.to_string()), Limit::Fixed(us));
        }
        assert_eq!(Limit::parse(" output "), Limit::Output);
        for limit in [Limit::Off, Limit::Base, Limit::Output, Limit::Fixed(12_345)] {
            assert_eq!(limit.interval(0, 5), 0);
        }
        assert_eq!(Limit::Off.interval(33_333, 5), 0);
        assert_eq!(Limit::Base.interval(33_333, 5), 33_333);
        assert_eq!(Limit::Fixed(12_345).interval(33_333, 5), 12_345);
        for (extras, expected) in [(0, 33_333), (1, 16_667), (2, 11_111), (3, 8_334), (4, 6_667), (5, 5_556), (u32::MAX, 1)] {
            assert_eq!(Limit::Output.interval(33_333, extras), expected);
        }
    }

    #[test]
    fn output_refusal_does_not_restart_generation_on_every_other_frame() {
        let mut row = Row::default();
        let given = AtomicU64::new(u64::MAX);
        let mut calls = Vec::new();
        let output = Output { base: 16_666, chosen: 1, requested: 1 };
        let mut extras = 0;
        for _ in 0..16 {
            let (limit, guard) = output.timing((extras, extras));
            row.apply(&given, 1, false, limit, guard, |_, us| {
                calls.push(us);
                if us == 8_333 { -1 } else { 0 }
            });
            // With no token the next present has to turn DLSS-G off.
            extras = u32::from(row.active);
        }
        assert_eq!(calls, [16_666, 8_333]);
        assert!(!row.active);
        for next in [Output { base: 8_333, ..output }, Output { chosen: 0, ..output }, Output { requested: 2, ..output }] {
            row.apply(&given, 1, false, next.base, Some(next), |_, _| 0);
            assert!(row.active && row.refused_output.is_none());
            row.apply(&given, 1, false, 16_666, Some(output), |_, _| 0);
            row.apply(&given, 1, false, 8_333, Some(output), |_, _| -1);
            assert!(!row.active);
        }
        row.apply(&given, 2, false, 16_666, Some(Output { chosen: 2, ..output }), |_, _| 0);
        assert!(row.active);
    }

    #[test]
    fn an_old_multipliers_refusal_cannot_block_off_or_a_replacement_request() {
        for (requested, accepted, extras) in [(0, 1, 1), (1, 3, 3), (2, 3, 1), (3, 1, 1)] {
            let mut row = Row::default();
            let given = AtomicU64::new(u64::MAX);
            let output = Output { base: 16_666, chosen: 1, requested };
            let (old, guard) = output.timing((accepted, extras));
            assert!(old < output.base && guard.is_none());
            row.apply(&given, 1, false, old, guard, |_, _| -1);
            row.apply(&given, 1, false, old, guard, |_, _| panic!("still retiring"));
            let (base, guard) = output.timing((0, 0));
            row.apply(&given, 1, false, base, guard, |_, us| { assert_eq!(us, 16_666); 0 });
            assert!(row.active);
            if requested != 0 {
                // Even a driver-limited multiplier belongs to this new request.
                let (new, guard) = output.timing((requested, 1));
                row.apply(&given, 1, false, new, guard, |_, _| -1);
                let (base, guard) = output.timing((0, 0));
                row.apply(&given, 1, false, base, guard, |_, _| panic!("automatic Off"));
                assert!(!row.active);
            }
        }
    }

    #[test]
    fn a_limit_change_preserves_frames_until_refused_and_off_clears_the_limit() {
        let mut row = Row::default();
        let given = AtomicU64::new(u64::MAX);
        row.apply(&given, 1, false, 0, None, |_, limit| { assert_eq!(limit, 0); 0 });
        let before = row.activation;
        row.built = Some(15);
        row.apply(&given, 1, false, 8_333, None, |mode, limit| { assert_eq!((mode, limit), (1, 8_333)); 0 });
        assert_eq!((row.activation, row.built, row.limit_us), (before, Some(15), 8_333));
        row.apply(&given, 1, false, 8_333, None, |_, _| panic!("unchanged"));
        row.apply(&given, 1, false, 4_167, None, |_, _| -1);
        assert!(!row.active && row.built.is_none());
        assert_eq!(given.load(Relaxed), attempt(1, -1));
        row.apply(&given, 1, false, 4_167, None, |_, _| panic!("repeated refusal"));
        row.apply(&given, 1, false, 8_333, None, |_, _| 0);
        assert!(row.active && !row.begin(before, 16));
        row.apply(&given, 2, true, 8_333, None, |mode, limit| { assert_eq!((mode, limit), (0, 0)); 0 });
        row.apply(&given, 0, false, 12_000, None, |_, _| panic!("already off"));
        assert_eq!(row.limit_us, 0);
    }

    #[test]
    fn only_the_exact_xess_override_keeps_reflex_available_on_the_intel_chain() {
        const KEY: &str = "LARP_REFLEX_WITH_XEFG";
        const CHILD: &str = "VODKA_TEST_REFLEX_PROXY";
        if let Ok(value) = std::env::var(CHILD) {
            let pause = value != "1";
            assert!(!paused(false));
            assert_eq!(paused(true), pause);
            assert_eq!(status_for(1, 1, paused(true), true, attempt(1, 0)).contains("XeSS"), pause);
            assert_eq!(status_for(2, 2, paused(true), false, u64::MAX).contains("Streamline"), !pause);
            for mode in 0..=2 {
                let mut row = Row::default();
                let given = AtomicU64::new(u64::MAX);
                row.apply(&given, mode, paused(true), 0, None, |_, _| 0);
                assert_eq!(given.load(Relaxed), attempt(if pause { 0 } else { mode }, 0));
                assert_eq!(row.active, !pause && mode != 0);
                row.apply(&given, mode, paused(false), 0, None, |_, _| 0);
                assert_eq!(row.active, mode != 0);
            }
            return;
        }
        for value in [None, Some(""), Some("1"), Some("0"), Some("true"), Some("1 ")] {
            let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
            cmd.arg("--exact").arg("render::reflex::feedback_tests::only_the_exact_xess_override_keeps_reflex_available_on_the_intel_chain")
                .env(CHILD, value.unwrap_or("missing")).env_remove(KEY);
            if let Some(value) = value { cmd.env(KEY, value); }
            let output = cmd.output().unwrap();
            let log = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && log.contains("1 passed"), "{value:?}: {log}");
        }
    }

    #[test]
    fn pausing_discards_frames_in_flight_and_reactivation_skips_a_stale_sleep() {
        let mut row = Row::default();
        let given = AtomicU64::new(u64::MAX);
        row.apply(&given, 1, false, 0, None, |_, _| 0);
        let before = row.activation;
        row.built = Some(8);
        row.post(0);
        row.current = Some((7, true));
        row.presenting = Some((6, true));
        row.built = Some(9);
        assert!(row.begin(before, 10));
        row.apply(&given, 2, false, 0, None, |_, _| 0);
        assert_eq!(row.posted.front(), Some(&(8, true)));
        row.apply(&given, 2, true, 0, None, |mode, _| { assert_eq!(mode, 0); 0 });
        row.apply(&given, 1, true, 0, None, |_, _| panic!("repeated Off"));
        row.post(0);
        assert!(row.posted.is_empty() && row.current.is_none() && row.presenting.is_none());
        assert!(row.tick.is_none() && row.built.is_none() && !row.active);
        row.apply(&given, 1, false, 0, None, |_, _| -1);
        assert!(!row.active);
        row.apply(&given, 1, false, 0, None, |_, _| panic!("repeated refusal"));
        row.apply(&given, 2, false, 0, None, |_, _| 0);
        assert!(!row.begin(before, 11));
        assert!(row.begin(row.activation, 12));
        row.built = row.tick.take();
        row.post(1);
        assert!(row.posted.is_empty() && row.built.is_none());
        for frame in 13..=17 {
            row.built = Some(frame);
            row.post(0);
        }
        assert_eq!(row.posted.len(), POSTED);
        assert_eq!(row.posted.front(), Some(&(14, true)));
    }

    #[test]
    fn only_the_submitting_threads_first_wait_closes_submission_and_keeps_the_frame() {
        let mut row = Row::default();
        let here = std::thread::current().id();
        let other = std::thread::spawn(|| std::thread::current().id()).join().unwrap();
        let given = AtomicU64::new(u64::MAX);
        row.apply(&given, 1, false, 0, None, |_, _| 0);
        for wait in [true, false] {
            row.current = Some((31, true));
            row.submitting = Some(here);
            assert_eq!(row.end_submission(Some(other)), None);
            if wait {
                assert_eq!(row.end_submission(Some(here)), Some(31));
                assert_eq!(row.end_submission(Some(here)), None);
            }
            assert_eq!(row.end_submission(None), (!wait).then_some(31));
            assert_eq!(row.current, Some((31, true)));
        }
        row.submitting = Some(here);
        row.apply(&given, 0, false, 0, None, |_, _| 0);
        assert_eq!(row.end_submission(Some(here)), None);
        assert_eq!(row.current, None);
    }

    #[test]
    fn present_markers_follow_only_the_first_actual_call_even_when_it_fails() {
        let frames = Mutex::new(Row::default());
        let log = std::cell::RefCell::new(Vec::new());
        let emit = |kind, frame| log.borrow_mut().push((kind, frame));
        for result in [Ok(()), Err("failed")] {
            frames.lock().unwrap().presenting = Some((30, true));
            // A cancelled frame is superseded without issuing either marker.
            frames.lock().unwrap().presenting = Some((31, true));
            bracket(&frames, 30, emit, || ());
            assert!(log.borrow().is_empty());
            let returned = bracket(&frames, 31, emit, || {
                assert!(frames.try_lock().is_ok());
                assert_eq!(*log.borrow(), [(PRESENT[0], 31)]);
                result
            });
            assert_eq!(returned, result);
            bracket(&frames, 31, emit, || ());
            assert_eq!(log.take(), [(PRESENT[0], 31), (PRESENT[1], 31)]);
        }
    }

    #[test]
    fn feedback_tracks_the_last_attempt_including_refused_off_and_forced_on() {
        for mode in 0..=2 {
            let message = |last| status_for(mode, mode, false, true, last);
            assert!(message(u64::MAX).contains("next frame"));
            assert_eq!(message(attempt(mode, 0)), "");
            for code in [-1, 1, i32::MAX] {
                let last = attempt(mode, code);
                assert_eq!(last as u32, mode);
                assert!(message(last).contains("refused"));
                assert!(status_for(2, 2, false, true, attempt(1, code)).contains("next frame"));
            }
            assert_eq!(status_for(mode, mode, false, false, u64::MAX).contains("Streamline"), mode != 0);
            assert_eq!(status_for(mode, mode, true, false, u64::MAX).contains("XeSS"), mode != 0);
        }
        assert!(status_for(0, 1, false, true, attempt(1, 0)).contains("requires Reflex"));
        assert!(status_for(0, 1, false, true, attempt(1, 2)).contains("refused"));
    }
}
