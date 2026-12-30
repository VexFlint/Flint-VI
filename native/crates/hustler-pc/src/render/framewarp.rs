// VODKA Continued, 2026-12-28. Port Neural Rendering controls by amazedturnip via skuzadev to Sinkleberg's #445.
// VODKA Continued, 2026-12-28. Make Sinkleberg's Reflex Frame Warp (#452) switchable in Native F10.
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's shared F9 panel and advice (a0c9b4d9, 0f4c4eb4).
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Experimental NVIDIA Reflex 2 Frame Warp (`nvngx_latewarp.dll`, NGX Feature ID 15).
//!
//! The look latch and pad polls publish coherent watermarks. At presentation,
//! estimate only the motion newer than the rendered view, with a radial angle
//! budget and an orbit inferred from recent camera positions. Keep UI unwarped.
//!
//! Attribution:
//! - Disabled texture retirement is adapted from @NebulaeTUT (PR #3741).
//! - The online axis calibrator and trust gate are ported from
//!   `chasmlol/reflex2-framewarp-reshade`.
//! - The camera tuning controls, mirrored margins and field experiment adapt
//!   `tomk134/vodka-fw` v0.7.0-fw4 (`02792df`, GPL-3.0-or-later).
//! - The stick velocity predictor (`cam_rate`, `stick_mean`), the mouse
//!   slow-pan smoother (`mouse_rate`, exact/rate blend), warp timing
//!   normalization (`span`), `slow_fade`, the eased calibrator weight and the
//!   enabled-mode defaults are adapted from `tomk134/vodka-fw` Build 21
//!   (commit `0ede3b2`, `patches/vodka-v0.7.3-framewarp.patch`,
//!   GPL-3.0-or-later) by tomk134. VODKA keeps its
//!   own analytic field, fence-leased margin and tag-failure policy, and
//!   clears every predictor state on resets and missed presents.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::{
    dlss::latewarp::NgxLatewarpState,
    framegen::{self, View},
};

mod field;
mod margin;
// VODKA Continued, 2026-12-28. Adapt skuza-oss's F9 GPU timer (09a4fe7e) to Native presentation slots.
mod timing;

pub(crate) use timing::reset as reset_timing;
use larp_overlay::perf::FrameWarp;

static ENABLED: AtomicBool = AtomicBool::new(false);
// Capability belongs to this launch. The player's preference can change every frame.
static ARMED: AtomicBool = AtomicBool::new(false);
static ENV_INIT: OnceLock<CameraTuning> = OnceLock::new();

// Adapted from tomk134/vodka-fw v0.7.0-fw4 (02792df) with the Build 21
// defaults (0ede3b2), both GPL-3.0-or-later.
// Both controls apply to prediction only. Keep training on the full observed motion.
// Both default to 0: moving the eye around the pivot uncovers a strip beside
// near objects (the character first) that the warp cannot fill, and a stick
// pushed sideways is rarely level, so its foretold pitch pushes a band without
// a picture onto the top or bottom of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CameraTuning {
    orbit: f64,
    stick_pitch: f64,
}

impl CameraTuning {
    fn parse(orbit: Option<&str>, stick_pitch: Option<&str>) -> Self {
        fn fraction(value: Option<&str>) -> f64 {
            value
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .map_or(0.0, |v| v.clamp(0.0, 1.0))
        }
        Self {
            orbit: fraction(orbit),
            stick_pitch: fraction(stick_pitch),
        }
    }
}

/// An on/off environment switch: `0|off|false|no` and `1|on|true|yes`.
/// Anything else (or unset) keeps `default`.
fn switch(value: Option<&str>, default: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if matches!(v.as_str(), "0" | "off" | "false" | "no") => false,
        Some(v) if matches!(v.as_str(), "1" | "on" | "true" | "yes") => true,
        _ => default,
    }
}

/// Tunables (initialized once from `LARP_FRAME_WARP_*`, live-updatable).
/// On unless `LARP_FRAME_WARP_WITH_FG` disables it: with DLSS-G running and this
/// off, no warp is ever recorded.
static WITH_FG: AtomicBool = AtomicBool::new(true);
/// Default 1.9 deg keeps `nvngx_latewarp.dll` on its clean single-pass gather kernel (<2.0 deg).
const DEFAULT_REACH_DEG: f32 = 1.9;
static MAX_DEG_BITS: AtomicU32 = AtomicU32::new(DEFAULT_REACH_DEG.to_bits());
static INPUT_DELAY_MS_BITS: AtomicU32 = AtomicU32::new(0.0f32.to_bits());

/// Parses `LARP_FRAME_WARP_MAX_DEG` using the same finite-and-clamped policy
/// for the runtime and the shared settings file.
pub fn parse_reach_env(text: &str) -> Option<f32> {
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|d| d.is_finite())
        .map(|d| d.clamp(0.5, 15.0))
}

/// The most the warp turns a frame (degrees, before the camera's, frame rate's
/// and zoom's shares): a valid `LARP_FRAME_WARP_MAX_DEG` wins, then the
/// setting, then 1.9. Always within `0.5..=15`.
fn resolve_reach(env: Option<&str>, setting: Option<f32>) -> f32 {
    env.and_then(parse_reach_env)
        .or(setting.filter(|d| d.is_finite()))
        .unwrap_or(DEFAULT_REACH_DEG)
        .clamp(0.5, 15.0)
}

/// `frame_warp_reach` from settings.ini (`None`: default 1.9 degrees).
/// `LARP_FRAME_WARP_MAX_DEG` takes precedence when it holds a number.
pub fn set_reach(degrees: Option<f32>) {
    let env = std::env::var("LARP_FRAME_WARP_MAX_DEG").ok();
    let reach = resolve_reach(env.as_deref(), degrees);
    if MAX_DEG_BITS.swap(reach.to_bits(), Ordering::Relaxed) != reach.to_bits() {
        tracing::info!(max_deg = reach, "frame warp: reach changed");
    }
}

/// Why Frame Warp is or is not warping, as of the last presented frame.
/// Expanded F9 reports this unless a backend failure takes precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum WarpState {
    /// Armed: nothing to warp on the last frame (a still camera or a reset).
    Ready = 0,
    /// The last frame was warped.
    Active = 1,
    /// `nvngx_latewarp.dll` was not found.
    MissingDll = 2,
    /// NGX or feature 15 failed (sticky for this session).
    NgxFailed = 3,
    /// No HUD-less generation target or `LARP_FRAME_WARP_WITH_FG=0` under DLSS-G.
    BlockedByFg = 4,
    /// Streamline refused the distortion field (until resize).
    FieldRefused = 5,
    /// The picture is stretched to the window, which bypasses the warp.
    Stretched = 6,
    /// Mouse input is in use and its scale is not yet known.
    CalibratingMouse = 7,
    /// Single-plane present (HUD baked into the scene buffer): warp skipped to keep HUD still.
    NoUiPlane = 8,
    /// The launcher did not request NVIDIA support.
    NotRequested = 9,
    /// No usable depth and camera sample reached this present.
    NoInputs = 10,
}

impl WarpState {
    pub(crate) fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Active,
            2 => Self::MissingDll,
            3 => Self::NgxFailed,
            4 => Self::BlockedByFg,
            5 => Self::FieldRefused,
            6 => Self::Stretched,
            7 => Self::CalibratingMouse,
            8 => Self::NoUiPlane,
            9 => Self::NotRequested,
            10 => Self::NoInputs,
            _ => Self::Ready,
        }
    }
}

static STATE: AtomicU8 = AtomicU8::new(WarpState::Ready as u8);

static NGX_FAILED: AtomicBool = AtomicBool::new(false);
static FIELD_REFUSED: AtomicBool = AtomicBool::new(false);

fn note(state: WarpState) {
    if active() {
        STATE.store(state as u8, Ordering::Relaxed);
    }
}

pub(super) fn refused() {
    FIELD_REFUSED.store(true, Ordering::Relaxed);
    note(WarpState::FieldRefused);
}

pub(super) fn resized() {
    timing::reset();
    FIELD_REFUSED.store(false, Ordering::Relaxed);
    missed_present();
}

pub(super) fn failed() {
    NGX_FAILED.store(true, Ordering::Release);
    hustler_input::set_warp_tracking(false);
    note(WarpState::NgxFailed);
}

pub(super) fn installed() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| {
        std::path::Path::new(&super::dlss::folder())
            .join("nvngx_latewarp.dll")
            .is_file()
    })
}

/// A staged runtime can be armed once NGX starts, even with the switch Off.
/// Hook installation is a startup operation. Frame selection remains live.
pub(super) fn arm() {
    ARMED.store(true, Ordering::Release);
}

pub(super) fn prepared() -> bool {
    ARMED.load(Ordering::Acquire) && !NGX_FAILED.load(Ordering::Acquire)
}

pub(crate) fn install() {
    if prepared() {
        if active() {
            camera_tuning();
        }
        hustler_input::set_warp_tracking(active());
        hustler_input::install_warp_callbacks(hustler_input::WarpCallbacks {
            raw_mouse: record_mouse_counts,
            consumed_look: |x, y| mark_input_consumed([x, y]),
            discard_mouse,
            look_locked: set_look_locked,
            pad_stick: record_stick,
        });
    }
}

pub(crate) fn enable(on: bool) {
    if active() == on {
        return;
    }
    ENABLED.store(false, Ordering::Release);
    // Never train the first frame after a switch on movement from the last
    // enabled interval. Discard unpublished mouse counts and held stick rates too.
    hustler_input::set_warp_tracking(false);
    if let Some(pose) = POSE.0.get() {
        let mut tracker = pose.lock().unwrap_or_else(|e| e.into_inner());
        *tracker = PoseTracker::new(*camera_tuning());
    }
    GENERATION.fetch_add(1, Ordering::AcqRel);
    timing::reset();
    STATE.store(WarpState::Ready as u8, Ordering::Relaxed);
    ENABLED.store(on, Ordering::Release);
    if on && prepared() {
        camera_tuning();
        hustler_input::set_warp_tracking(true);
    }
}

fn active() -> bool {
    ENABLED.load(Ordering::Acquire)
}

pub(super) fn wants_inputs() -> bool {
    active() && prepared()
}

fn current_state() -> Option<WarpState> {
    if !active() {
        return None;
    }
    Some(if !installed() {
        WarpState::MissingDll
    } else if NGX_FAILED.load(Ordering::Acquire) {
        WarpState::NgxFailed
    } else if !prepared() {
        WarpState::NotRequested
    } else {
        WarpState::from_u8(STATE.load(Ordering::Relaxed))
    })
}

/// Keep the saved preference editable even when this launch cannot run it.
pub(crate) fn menu_status() -> Option<&'static str> {
    use WarpState::*;
    Some(match current_state()? {
        MissingDll => "nvngx_latewarp.dll missing (Launcher -> Get Runtimes or copy to dlss/)",
        NotRequested => "NVIDIA support is off. Enable NVIDIA runtimes and restart.",
        NgxFailed => "NVIDIA Reflex 2 unavailable: NGX feature 15 failed (see log)",
        BlockedByFg if !with_fg_active() => "Paused: frame generation is on and LARP_FRAME_WARP_WITH_FG=0",
        BlockedByFg => "Paused: frame generation needs DLSS-G and a separate scene",
        FieldRefused => "Paused: DLSS-G refused the distortion field (until resize)",
        Stretched => "Paused: picture stretched to the window",
        NoUiPlane => "Paused: no separate UI plane (HUD is part of the scene)",
        NoInputs => "Waiting for depth and camera data. Check the upscaler if this persists.",
        CalibratingMouse => "NVIDIA Reflex 2 (calibrating mouse...)",
        Ready => "NVIDIA Reflex 2 ready (warps while the camera turns)",
        Active => "NVIDIA Reflex 2 (NGX)",
    })
}

/// F9 uses the same labels and units as the Normal performance panel.
pub(crate) fn status() -> Option<FrameWarp> {
    let state = current_state()?;
    let gpu_us = if state == WarpState::Active { timing::latest() } else { None };
    let degrees = LAST_WARP_DEG_X100.load(Ordering::Relaxed) as f32 / 100.0;
    let age = LAST_AGE_MS_X10.load(Ordering::Relaxed) as f32 / 10.0;
    Some(panel(state, with_fg_active(), degrees, age, gpu_us))
}

fn panel(state: WarpState, with_fg: bool, degrees: f32, age: f32, gpu_us: Option<u32>) -> FrameWarp {
    let (text, problem) = match state {
        WarpState::Ready => ("Ready", false),
        WarpState::Active => {
            return match gpu_us {
                Some(us) => FrameWarp::Active { input_age_ms: age, gpu_ms: us as f32 / 1000.0, degrees },
                None => FrameWarp::Note { text: format!("{degrees:.1}°, {age:.1} ms"), problem: false },
            };
        }
        WarpState::NoInputs => ("Waiting for scene data", false),
        WarpState::NotRequested => ("NVIDIA support off", true),
        WarpState::MissingDll => ("Missing Frame Warp library", true),
        WarpState::NgxFailed => ("NVIDIA feature failed", true),
        WarpState::BlockedByFg if !with_fg => ("Off with frame generation", false),
        WarpState::BlockedByFg => ("Incompatible frame generation", true),
        WarpState::FieldRefused => ("Warp rejected", true),
        WarpState::Stretched => ("Off while stretched", false),
        WarpState::CalibratingMouse => ("Calibrating mouse", false),
        WarpState::NoUiPlane => ("Off without UI plane", false),
    };
    FrameWarp::Note { text: text.to_owned(), problem }
}

#[cfg(test)]
#[test]
fn only_active_warp_shows_a_completed_measurement() {
    use WarpState::*;
    let view = |state, gpu| panel(state, true, 1.4, 21.6, gpu);
    assert_eq!(view(Active, Some(120)), FrameWarp::Active { input_age_ms: 21.6, gpu_ms: 0.12, degrees: 1.4 });
    assert_eq!(view(Active, None), FrameWarp::Note { text: "1.4°, 21.6 ms".into(), problem: false });
    for state in [Ready, NoInputs, NoUiPlane, FieldRefused, CalibratingMouse, MissingDll, NotRequested, Stretched, NgxFailed, BlockedByFg] {
        assert_eq!(view(state, Some(120)), view(state, None));
    }
    assert!(matches!(view(BlockedByFg, None), FrameWarp::Note { problem: true, .. }));
    assert!(matches!(panel(BlockedByFg, false, 0.0, 0.0, None), FrameWarp::Note { problem: false, .. }));
}

static BLOCK_LOCKED: AtomicBool = AtomicBool::new(false);
static TRACE: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(1);

fn look_locked() -> bool {
    BLOCK_LOCKED.load(Ordering::Acquire) || crate::panels::open()
}

static LAST_AGE_MS_X10: AtomicU32 = AtomicU32::new(0);
static LAST_WARP_DEG_X100: AtomicU32 = AtomicU32::new(0);
fn camera_tuning() -> &'static CameraTuning {
    ENV_INIT.get_or_init(|| {
        TRACE.store(
            std::env::var("LARP_FRAME_WARP_TRACE").as_deref() == Ok("1"),
            Ordering::Relaxed,
        );
        let with_fg = std::env::var("LARP_FRAME_WARP_WITH_FG").ok();
        WITH_FG.store(switch(with_fg.as_deref(), true), Ordering::Relaxed);
        if let Ok(v) = std::env::var("LARP_FRAME_WARP_MAX_DEG")
            && let Ok(deg) = v.trim().parse::<f32>()
            && deg.is_finite()
        {
            MAX_DEG_BITS.store(deg.clamp(0.5, 15.0).to_bits(), Ordering::Relaxed);
        }
        if let Ok(v) = std::env::var("LARP_FRAME_WARP_INPUT_DELAY_MS")
            && let Ok(ms) = v.trim().parse::<f32>()
            && ms.is_finite()
        {
            INPUT_DELAY_MS_BITS.store(ms.clamp(0.0, 50.0).to_bits(), Ordering::Relaxed);
        }
        let orbit = std::env::var("LARP_FRAME_WARP_ORBIT").ok();
        let pitch = std::env::var("LARP_FRAME_WARP_PITCH").ok();
        let tuning = CameraTuning::parse(orbit.as_deref(), pitch.as_deref());
        tracing::info!(
            with_fg = WITH_FG.load(Ordering::Relaxed),
            fg_field = fg_field(),
            orbit = tuning.orbit,
            stick_pitch = tuning.stick_pitch,
            edge_pad = edge_pad(),
            max_deg = f32::from_bits(MAX_DEG_BITS.load(Ordering::Relaxed)),
            input_delay_ms = f32::from_bits(INPUT_DELAY_MS_BITS.load(Ordering::Relaxed)),
            "frame warp: effective tuning (LARP_FRAME_WARP_* overrides applied)"
        );
        tuning
    })
}
/// Whether Frame Warp should also warp the HUDless frame when DLSS FG / MFG is on.
#[inline]
pub(crate) fn with_fg_active() -> bool {
    active() && WITH_FG.load(Ordering::Relaxed)
}

/// The optional field describes a rotation around the eye. A translated
/// view needs depth-dependent disocclusion handling and cannot use it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WarpPath {
    Direct,
    FrameGeneration,
    RotationField,
}

impl WarpPath {
    pub(crate) fn for_generation(has_ui_plane: bool, field: bool, refused: bool) -> Option<Self> {
        if !has_ui_plane {
            return None;
        }
        match (field, refused) {
            (false, _) => Some(Self::FrameGeneration),
            (true, false) => Some(Self::RotationField),
            (true, true) => None,
        }
    }

    fn radius(self, radius: f64) -> f64 {
        if self == Self::RotationField {
            0.0
        } else {
            radius
        }
    }
}
/// DLSS-G bidirectional distortion field (`LARP_FRAME_WARP_FG_FIELD`, on unless
/// `0|off|false|no`). Without it DLSS-G pairs a warped picture with unwarped
/// depth and motion vectors.
fn fg_field() -> bool {
    static FIELD: OnceLock<bool> = OnceLock::new();
    *FIELD.get_or_init(|| {
        switch(
            std::env::var("LARP_FRAME_WARP_FG_FIELD").ok().as_deref(),
            true,
        )
    })
}

/// Default mirrored margin per edge, in output pixels.
const DEFAULT_EDGE_PAD: u32 = 96;

fn margin_pixels(value: Option<&str>) -> u32 {
    // Output pixels per edge (96 unless set; 0 disables), aligned to whole
    // compute groups. A value that is not a whole number keeps the default.
    value
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(DEFAULT_EDGE_PAD)
        .min(256)
        / 8
        * 8
}

fn edge_pad() -> u32 {
    static PAD: OnceLock<u32> = OnceLock::new();
    *PAD.get_or_init(|| margin_pixels(std::env::var("LARP_FRAME_WARP_EDGE_PAD").ok().as_deref()))
}

// ============================================================================
// 1. Live Raw Mouse + Controller Input Tracker & Online Camera Calibration
// ============================================================================

/// Fixed-point scale for integrated controller stick units (`sx * dt`, 1e-6 precision).
const STICK_SCALE: f64 = 1_000_000.0;

/// The longest interval over which one poll can stand for the held stick.
const STICK_FRESH_NS: u64 = 50_000_000;

static EPOCH: OnceLock<Instant> = OnceLock::new();

#[inline]
fn now_ns() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// Snapshot of consumed raw mouse + stick totals captured right beside a frame's
/// camera in `framegen::recorded()`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ConsumedInput {
    mouse_ts: u64,
    stick_ts: u64,
    /// Changes when a poll seeds a new continuous run of stick reports.
    stick_epoch: u64,
    scale: [f64; 2],
    generation: u64,
    first: bool,
    vehicle: bool,
    frame_ns: u64,
    pub(crate) mouse_x: i64,
    pub(crate) mouse_y: i64,
    pub(crate) stick_x: i64,
    pub(crate) stick_y: i64,
}

/// Snapshot both axes and both devices under one lock at viewport capture.
pub(crate) fn snapshot_consumed() -> ConsumedInput {
    if !wants_inputs() {
        return ConsumedInput::default();
    }
    let tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
    ConsumedInput {
        generation: GENERATION.load(Ordering::Acquire),
        first: crate::engine::first_person::on(),
        vehicle: hustler_input::in_vehicle(),
        frame_ns: now_ns(),
        ..tracker.consumed
    }
}

/// Called from `hustler_input::mouselook`'s dedicated raw-input thread on every `WM_INPUT`
/// mouse motion event while the mouse is captured and look is unlocked.
#[inline]
pub fn record_mouse_counts(dx: i32, dy: i32) {
    if !active() || (dx == 0 && dy == 0) || look_locked() {
        return;
    }
    let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
    let (x, y) = tracker.live_mouse;
    tracker.push_mouse(now_ns(), x + i64::from(dx), y + i64::from(dy));
}

pub fn mark_input_consumed(scale: [f32; 2]) {
    if active() {
        let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
        tracker.consumed.scale = scale.map(f64::from);
        tracker.consume_mouse(now_ns());
    }
}

pub fn discard_mouse() {
    if active() {
        let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
        if tracker.live_mouse != (tracker.consumed.mouse_x, tracker.consumed.mouse_y) {
            tracker.consume_mouse(now_ns());
            GENERATION.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// Called from `hustler_input::mouselook` when `LookInputBlock` locks or unlocks camera look.
#[inline]
pub fn set_look_locked(locked: bool) {
    if BLOCK_LOCKED.swap(locked, Ordering::AcqRel) != locked {
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}
/// Called from `hustler_input::frame` whenever a real controller state
/// is polled (`rx`, `ry` in `-1.0..=1.0`, up positive).
pub fn record_stick(rx: f32, ry: f32) {
    if !active() || look_locked() {
        return;
    }
    let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
    if active() && !look_locked() {
        let generation = GENERATION.load(Ordering::Acquire);
        tracker.integrate_stick(now_ns(), generation, rx, ry);
    }
}

/// Radial deadzone + gentle quadratic curve for analog stick input.
fn stick_curve(rx: f32, ry: f32) -> (f64, f64) {
    const DEADZONE: f64 = 0.12;
    let x = f64::from(rx);
    let y = f64::from(ry);
    let mag = (x * x + y * y).sqrt();
    if mag <= DEADZONE || !mag.is_finite() {
        return (0.0, 0.0);
    }
    let norm = ((mag - DEADZONE) / (1.0 - DEADZONE)).min(1.0);
    let shaped = norm * (0.45 + 0.55 * norm);
    let scale = shaped / mag;
    (x * scale, y * scale)
}

/// Median-window online axis calibrator with trust gate (ported from
/// `chasmlol/reflex2-framewarp-reshade`).
const CAL_WINDOW: usize = 15;
const CAL_MIN_SAMPLES: usize = 8;
const TRUST_MOST: i32 = 24;
const TRUST_ON: i32 = 10;
const TRUST_CUT: i32 = 3;

#[derive(Clone, Debug)]
pub(crate) struct AxisCalibrator {
    /// Learned radians per input unit (signed: automatically captures axis sign & Y-invert).
    per_unit: f64,
    known: bool,
    window: [f64; CAL_WINDOW],
    count: usize,
    next: usize,
    trust: i32,
    /// The weight the scale is used at (0 to 1): the trust's smoothstep, eased
    /// so trust won and lost a frame at a time does not shake the prediction
    /// (tomk134/vodka-fw Build 21).
    eased: f64,
    min_delta: f64,
    max_delta: f64,
    min_abs_per_unit: f64,
}

impl AxisCalibrator {
    fn new(min_delta: f64, max_delta: f64, min_abs_per_unit: f64) -> Self {
        Self {
            per_unit: 0.0,
            known: false,
            window: [0.0; CAL_WINDOW],
            count: 0,
            next: 0,
            trust: 0,
            eased: 0.0,
            min_delta,
            max_delta,
            min_abs_per_unit,
        }
    }

    #[inline]
    #[cfg(test)]
    pub(crate) fn is_trusted(&self) -> bool {
        self.known && self.trust >= TRUST_ON
    }

    #[inline]
    #[cfg(test)]
    pub(crate) fn per_unit(&self) -> f64 {
        if self.is_trusted() {
            self.per_unit
        } else {
            0.0
        }
    }

    fn reset(&mut self) {
        *self = Self::new(self.min_delta, self.max_delta, self.min_abs_per_unit);
    }

    fn observe_mouse(&mut self, delta: f64, angle: f64, scale: f64, old: f64) {
        if (delta != 0.0 || self.known)
            && scale.is_finite()
            && scale.abs() >= self.min_abs_per_unit
            && (!self.known || (scale - old).abs() > 0.04 * old.abs())
        {
            self.reset();
            self.per_unit = scale;
            self.known = true;
            self.trust = 5;
        }
        self.measure(delta, angle);
    }

    fn weighted_scale(&self) -> f64 {
        if !self.known {
            return 0.0;
        }
        self.per_unit * self.eased
    }

    /// Updates calibration from one observed frame transition (`delta` input units
    /// produced `angle` radians of camera rotation), then eases the weight
    /// toward the trust's smoothstep: halfway down, 35% up per frame.
    pub(crate) fn measure(&mut self, delta: f64, angle: f64) {
        self.judge(delta, angle);
        let weight = (self.trust as f64 / TRUST_ON as f64).clamp(0.0, 1.0);
        let weight = weight * weight * (3.0 - 2.0 * weight);
        self.eased += (weight - self.eased) * if weight < self.eased { 0.5 } else { 0.35 };
    }

    fn judge(&mut self, delta: f64, angle: f64) {
        if delta.abs() < 1e-9 {
            // Camera turned on its own (cutscene, auto-center, vehicle, smoothing tail).
            if angle.abs() > 0.01 {
                self.trust = (self.trust - TRUST_CUT).max(0);
            }
            return;
        }
        if self.known {
            let told = self.per_unit * delta;
            let off = (angle - told).abs();
            // Tolerance: up to 1.5 units + 20% of predicted turn (allows minor frame jitter
            // while rejecting wrong sensitivity, ADS zoom changes, or heavy 3P lag).
            let tol = (1.5 * self.per_unit.abs()).min(0.0025) + 0.20 * told.abs();
            if off <= tol {
                self.trust = (self.trust + 1).min(TRUST_MOST);
            } else {
                self.trust = (self.trust - TRUST_CUT).max(0);
            }
        }
        if delta.abs() < self.min_delta || delta.abs() > self.max_delta {
            return;
        }
        self.window[self.next] = angle / delta;
        self.next = (self.next + 1) % CAL_WINDOW;
        self.count = (self.count + 1).min(CAL_WINDOW);
        if self.count < CAL_MIN_SAMPLES {
            return;
        }
        let mut sorted = [0.0f64; CAL_WINDOW];
        sorted[..self.count].copy_from_slice(&self.window[..self.count]);
        sorted[..self.count].sort_by(f64::total_cmp);
        let middle = sorted[self.count / 2];
        let agree = sorted[..self.count]
            .iter()
            .filter(|&&v| (v - middle).abs() <= 0.15 * middle.abs())
            .count();
        if middle.abs() >= self.min_abs_per_unit && agree * 10 >= self.count * 6 {
            // A smoothed camera can lag input by several frames. Do not let
            // that transient reverse a known mouse axis or amplify it wildly.
            if self.known
                && self.min_delta >= 1.0
                && !(0.15..=3.0).contains(&(middle / self.per_unit))
            {
                return;
            }
            self.per_unit = middle;
            self.known = true;
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct MouseSample {
    ts_ns: u64,
    x: i64,
    y: i64,
}

struct PoseTracker {
    tuning: CameraTuning,
    consumed: ConsumedInput,
    live_mouse: (i64, i64),
    correction: [f64; 2],
    orbit: Orbit,
    latest: Option<(View, ConsumedInput)>,
    budget: f64,
    mouse_history: VecDeque<MouseSample>,
    stick_generation: u64,
    stick_rx: f32,
    stick_ry: f32,
    /// Online calibrators for raw mouse counts (yaw from dx, pitch from dy).
    mouse_yaw: AxisCalibrator,
    mouse_pitch: AxisCalibrator,
    /// The title's own camera turn rate (radians/s, right and up), smoothed
    /// the more the slower it turns, and when it was last measured. The stick
    /// is predicted from it: the title eases and accelerates its stick camera
    /// in ways no fixed stick gain follows (tomk134/vodka-fw Build 21).
    cam_rate: [f64; 2],
    cam_rate_ns: u64,
    /// Smoothed time between rendered frames (seconds, 0 before the first).
    frame_s: f64,
    /// Mean shaped stick deflection over the last frame (right and up).
    stick_mean: [f64; 2],
    /// Non-zero (`+1.0` or `-1.0`) when a stick reversal happened while camera
    /// inertia was still carrying the old direction; suppresses that old camera
    /// sign across consecutive frames until the camera reverses or stick stops.
    suppressed_cam_sign: [f64; 2],
    /// Smoothed time from a frame's consumed input to its warp (seconds, 0
    /// before the first), which the prediction is normalized to.
    span: f64,
    /// Previous real rendered camera & its consumed input snapshot.
    prev_view: Option<View>,
    prev_consumed: Option<ConsumedInput>,
}

impl PoseTracker {
    fn new(tuning: CameraTuning) -> Self {
        Self {
            tuning,
            consumed: ConsumedInput::default(),
            live_mouse: (0, 0),
            correction: [0.0; 2],
            orbit: Orbit::default(),
            latest: None,
            budget: 0.7,
            mouse_history: VecDeque::with_capacity(512),
            stick_generation: 0,
            stick_rx: 0.0,
            stick_ry: 0.0,
            mouse_yaw: AxisCalibrator::new(6.0, 4000.0, 2e-5),
            mouse_pitch: AxisCalibrator::new(6.0, 4000.0, 2e-5),
            cam_rate: [0.0; 2],
            cam_rate_ns: 0,
            frame_s: 0.0,
            stick_mean: [0.0; 2],
            suppressed_cam_sign: [0.0; 2],
            span: 0.0,
            prev_view: None,
            prev_consumed: None,
        }
    }

    fn consume_mouse(&mut self, ts: u64) {
        (self.consumed.mouse_x, self.consumed.mouse_y) = self.live_mouse;
        self.consumed.mouse_ts = ts;
    }

    fn push_mouse(&mut self, ts_ns: u64, x: i64, y: i64) {
        self.live_mouse = (x, y);
        if self.mouse_history.len() >= 512 {
            self.mouse_history.pop_front();
        }
        self.mouse_history.push_back(MouseSample { ts_ns, x, y });
    }

    fn live_mouse_at(&self, target: u64, base: ConsumedInput) -> (i64, i64) {
        self.mouse_history
            .iter()
            .rev()
            .find(|s| s.ts_ns <= target && s.ts_ns > base.mouse_ts)
            .map_or((base.mouse_x, base.mouse_y), |s| (s.x, s.y))
    }

    /// The previous report holds until this poll. POSE owns the timestamp,
    /// direction and both cumulative totals, so a snapshot sees them together.
    fn integrate_stick(&mut self, ts_ns: u64, generation: u64, rx: f32, ry: f32) {
        let prev_ts = self.consumed.stick_ts;
        if ts_ns == 0 || ts_ns < prev_ts {
            return;
        }
        let elapsed = ts_ns - prev_ts;
        if prev_ts == 0 || generation != self.stick_generation || elapsed > STICK_FRESH_NS {
            // Never charge the old direction across a pause or a look lock.
            self.consumed.stick_epoch = self.consumed.stick_epoch.wrapping_add(1);
        } else if elapsed != 0 {
            let dt = elapsed as f64 * 1e-9;
            let (sx, sy) = stick_curve(self.stick_rx, self.stick_ry);
            self.consumed.stick_x += (sx * dt * STICK_SCALE).round() as i64;
            self.consumed.stick_y += (sy * dt * STICK_SCALE).round() as i64;
        }
        self.consumed.stick_ts = ts_ns;
        self.stick_generation = generation;
        self.stick_rx = rx;
        self.stick_ry = ry;
    }

    /// Forgets everything learned from the camera's recent motion. Unlike
    /// tomk134's build, this also clears the stick velocity, frame time and
    /// warp timing estimates, so a missed present or camera cut never lets a
    /// stale rate lead the next frame.
    fn reset_prediction(&mut self) {
        self.orbit = Orbit::default();
        self.correction = [0.0; 2];
        self.cam_rate = [0.0; 2];
        self.cam_rate_ns = 0;
        self.frame_s = 0.0;
        self.stick_mean = [0.0; 2];
        self.suppressed_cam_sign = [0.0; 2];
        self.span = 0.0;
        self.mouse_history.clear();
        for a in [&mut self.mouse_yaw, &mut self.mouse_pitch] {
            a.reset();
        }
    }

    /// The mouse's turn rate (radians/s) from its last reports up to `cutoff`:
    /// over as many as make 16 counts and at least 8 ms, back to 150 ms, so a
    /// slow pan (a count every few milliseconds) reads as evenly as a fast one.
    /// `None` once the reports have stopped (adapted from tomk134/vodka-fw Build 21).
    fn mouse_rate(&self, cutoff: u64) -> Option<[f64; 2]> {
        let mut iter = self
            .mouse_history
            .iter()
            .rev()
            .skip_while(|s| s.ts_ns > cutoff);
        let last = iter.next()?;
        let gap = cutoff.saturating_sub(last.ts_ns);
        if gap >= 80_000_000 {
            return None;
        }
        let mut first = last;
        let mut reports = 0u64;
        for s in iter {
            let span = last.ts_ns.saturating_sub(s.ts_ns);
            if span > 150_000_000 {
                break;
            }
            first = s;
            reports += 1;
            let travel = ((last.x - s.x) as f64).hypot((last.y - s.y) as f64);
            if travel >= 16.0 && span >= 8_000_000 {
                break;
            }
        }
        let span = last.ts_ns.saturating_sub(first.ts_ns);
        if reports == 0 || span < 8_000_000 {
            return None;
        }
        // Stopped: nothing for three report intervals (at least 12 ms).
        if gap > (3 * span / reports).max(12_000_000) {
            return None;
        }
        let counts = [(last.x - first.x) as f64, (last.y - first.y) as f64];
        if counts == [0.0; 2] {
            return None;
        }
        let seconds =
            span.max(cutoff.saturating_sub(first.ts_ns).saturating_sub(2_000_000)) as f64 * 1e-9;
        Some([
            self.mouse_yaw.weighted_scale() * counts[0] / seconds,
            self.mouse_pitch.weighted_scale() * counts[1] / seconds,
        ])
    }

    /// The stick's turn rate (radians/s): the title camera's own last measured
    /// rate, scaled per axis by how the stick is held now against its mean over
    /// that frame. An axis released, reversed or barely held predicts nothing;
    /// one pushed further predicts up to 25% more. A stick report older than
    /// 50 ms or a camera rate older than 150 ms predicts nothing.
    fn stick_rate(&self, now: u64) -> [f64; 2] {
        if self.consumed.stick_ts == 0
            || now.saturating_sub(self.consumed.stick_ts) >= STICK_FRESH_NS
            || self.cam_rate_ns == 0
            || now.saturating_sub(self.cam_rate_ns) >= 150_000_000
        {
            return [0.0; 2];
        }
        let (sx, sy) = stick_curve(self.stick_rx, self.stick_ry);
        let held = |now: f64, mean: f64| {
            if mean.abs() < 0.02 || now * mean <= 0.0 {
                0.0
            } else {
                (now / mean).min(1.25)
            }
        };
        let rate = [
            self.cam_rate[0] * held(sx, self.stick_mean[0]),
            self.cam_rate[1] * held(sy, self.stick_mean[1]) * self.tuning.stick_pitch,
        ];
        let part = slow_fade(rate[0].hypot(rate[1]));
        rate.map(|r| r * part)
    }

    fn missed_present(&mut self) {
        self.prev_view = None;
        self.prev_consumed = None;
        self.latest = None;
        self.reset_prediction();
    }

    fn predict(
        &mut self,
        view: &View,
        c: ConsumedInput,
        now: u64,
        delay: u64,
        reset: bool,
    ) -> Prediction {
        let prev = self.prev_view.zip(self.prev_consumed);
        self.prev_view = Some(*view);
        self.prev_consumed = Some(c);
        let Some((v, p)) = prev else {
            return Prediction::default();
        };
        let (yaw, pitch, jump) = observed_camera_delta(&v, view);
        let dt = c.frame_ns.saturating_sub(p.frame_ns);
        if reset
            || !c.compatible(p)
            || dt == 0
            || dt > 120_000_000
            || yaw.hypot(pitch) > 0.61
            || jump > 6.0
            || (v.fov - view.fov).abs() > 0.12
            || dot3(axis(&v, 1), axis(view, 1)) < 0.9
        {
            self.reset_prediction();
            return Prediction::default();
        }
        let mouse = [
            (c.mouse_x - p.mouse_x) as f64,
            (c.mouse_y - p.mouse_y) as f64,
        ];
        let stick = [
            (c.stick_x - p.stick_x) as f64 / STICK_SCALE,
            (c.stick_y - p.stick_y) as f64 / STICK_SCALE,
        ];
        let observed = [yaw, pitch];
        let error = [yaw - self.correction[0], pitch - self.correction[1]];
        if stick == [0.0; 2] {
            self.mouse_yaw
                .observe_mouse(mouse[0], yaw, c.scale[0], p.scale[0]);
            self.mouse_pitch
                .observe_mouse(mouse[1], pitch, c.scale[1], p.scale[1]);
        }
        // The title camera's own turn rate. A slow pan is smoothed over about a
        // quarter second and a fast turn over about a frame: a rate's
        // unevenness is all there is to see on a slow pan, while a fast
        // turn's start and stop must be followed.
        let seconds = dt as f64 * 1e-9;
        self.frame_s = if self.frame_s == 0.0 {
            seconds
        } else {
            self.frame_s + (seconds - self.frame_s) * 0.1
        };
        let frame_s = self.frame_s.max(1e-4);
        let seen = [yaw / frame_s, pitch / frame_s];
        let fresh = self.cam_rate_ns != 0 && now.saturating_sub(self.cam_rate_ns) < 150_000_000;
        let speed = seen[0]
            .hypot(seen[1])
            .max(self.cam_rate[0].hypot(self.cam_rate[1]))
            .to_degrees();
        let quick = ((speed - 4.0) / 36.0).clamp(0.0, 1.0);
        let follow = if fresh {
            1.0 - (-seconds / (0.27 - 0.233 * quick)).exp()
        } else {
            1.0
        };
        let prev_stick_mean = self.stick_mean;
        // A frame can span two polls one time and three the next. Only the
        // mean uses report time. Camera motion still uses the frame interval.
        let continuous = c.stick_epoch == p.stick_epoch && p.stick_ts != 0;
        let sampled = continuous && c.stick_ts > p.stick_ts;
        let unchanged = continuous
            && c.stick_ts == p.stick_ts
            && stick == [0.0; 2]
            && now.saturating_sub(c.stick_ts) < STICK_FRESH_NS;
        let new_stick_mean = if sampled {
            let stick_s = (c.stick_ts - p.stick_ts) as f64 * 1e-9;
            stick.map(|axis| axis / stick_s)
        } else if unchanged {
            // No new integral is not a release. Keep the last direction for
            // reversal suppression, but do not extrapolate it again below.
            prev_stick_mean
        } else if p.stick_ts == 0 && c.stick_ts == 0 {
            stick.map(|axis| axis / seconds)
        } else {
            // First poll, regressed clock, stale report or a broken span.
            [0.0; 2]
        };
        for i in 0..2 {
            let stick_reversed = prev_stick_mean[i] * new_stick_mean[i] < 0.0;
            if self.suppressed_cam_sign[i] != 0.0 {
                if new_stick_mean[i].abs() < 0.02 || stick_reversed {
                    self.suppressed_cam_sign[i] = 0.0;
                } else if seen[i] * self.suppressed_cam_sign[i] > 0.0
                    || (unchanged && seen[i] == 0.0)
                {
                    // Camera inertia is still turning in the old pre-reversal
                    // direction; keep velocity suppressed across consecutive frames.
                    self.cam_rate[i] = 0.0;
                    continue;
                } else {
                    self.suppressed_cam_sign[i] = 0.0;
                    self.cam_rate[i] = seen[i];
                    continue;
                }
            }
            if self.cam_rate[i] * seen[i] < 0.0 {
                // Camera reversed direction on this axis: snap immediately instead of
                // letting the opposite-sign EMA lead in the old direction.
                self.cam_rate[i] = seen[i];
            } else if stick_reversed {
                // Stick reversed while camera inertia still carries the old sign:
                // suppress that old direction until the camera actually reverses.
                let old_sign = if self.cam_rate[i] != 0.0 {
                    self.cam_rate[i].signum()
                } else if seen[i] != 0.0 {
                    seen[i].signum()
                } else {
                    0.0
                };
                self.suppressed_cam_sign[i] = old_sign;
                self.cam_rate[i] = 0.0;
            } else {
                self.cam_rate[i] += (seen[i] - self.cam_rate[i]) * follow;
            }
        }
        self.cam_rate_ns = now;
        self.stick_mean = new_stick_mean;
        let input_turn = mouse != [0.0; 2] || stick != [0.0; 2];
        if !c.first && !c.vehicle {
            self.orbit.observe(&v, view, input_turn);
        }
        // Prefer a newer validated viewport if the render thread has advanced.
        // Its consumed watermark replaces the old one for the residual only.
        let newer = self.latest.filter(|(n, b)| {
            let (x, y, d) = observed_camera_delta(view, n);
            delay == 0
                && b.compatible(c)
                && b.frame_ns > c.frame_ns
                && b.frame_ns <= now
                && b.frame_ns - c.frame_ns < 55_000_000
                && (n.fov - view.fov).abs() < 0.015
                && (b.mouse_x != c.mouse_x
                    || b.mouse_y != c.mouse_y
                    || b.stick_x != c.stick_x
                    || b.stick_y != c.stick_y)
                && x.hypot(y) < 0.15
                && d < 0.6
                && dot3(axis(n, 1), axis(view, 1)) > 0.99
        });
        let (base, b) = newer.unwrap_or((*view, c));
        let (lx, ly, _) = observed_camera_delta(view, &base);
        let (mx, my) = if delay == 0 {
            self.live_mouse
        } else {
            self.live_mouse_at(now.saturating_sub(delay), b)
        };
        let remaining = [(mx - b.mouse_x) as f64, (my - b.mouse_y) as f64];
        // Unconsumed polls plus the held stick's extrapolation: whether the
        // stick still drives the camera, not how far it turns it.
        let mut pad = [
            (self.consumed.stick_x - b.stick_x) as f64 / STICK_SCALE,
            (self.consumed.stick_y - b.stick_y) as f64 / STICK_SCALE,
        ];
        let elapsed = now.saturating_sub(self.consumed.stick_ts);
        if self.consumed.stick_ts != 0 && elapsed < STICK_FRESH_NS {
            let (sx, sy) = stick_curve(self.stick_rx, self.stick_ry);
            let seconds = elapsed.min(35_000_000) as f64 * 1e-9;
            pad[0] += sx * seconds;
            pad[1] += sy * seconds;
        }
        let use_mouse = remaining != [0.0; 2]
            || (pad == [0.0; 2]
                && (mouse != [0.0; 2] || (stick == [0.0; 2] && b.mouse_ts >= b.stick_ts)));
        let ts = if use_mouse { b.mouse_ts } else { b.stick_ts };
        // The warp runs a few milliseconds earlier or later after the frame's
        // input from one frame to the next while frames are shown at an even
        // pace: predict the turn of the smoothed, even time.
        let consumed = if use_mouse { c.mouse_ts } else { c.stick_ts };
        let span = now.saturating_sub(consumed) as f64 * 1e-9;
        let mut even = 1.0;
        if consumed > 0 && span > 0.002 && span < 0.1 {
            self.span = if self.span == 0.0 {
                span
            } else {
                self.span + (span - self.span) * 0.08
            };
            even = (self.span / span).clamp(0.6, 1.6);
        }
        let mut raw = [lx, ly];
        if ts > 0 && now.saturating_sub(ts) < 100_000_000 {
            // The even time from the input this is predicted from (this frame's
            // or a newer frame's) to the warp.
            let whole = if self.span > 0.0 {
                self.span
            } else {
                span.min(0.1)
            };
            let reach = if span > 0.0 {
                whole * (now.saturating_sub(ts) as f64 * 1e-9 / span).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let turn = if use_mouse {
                // Many counts are the turn itself. A few are one count more or
                // less from frame to frame, a large part of a slow pan's step:
                // there the turn is the mouse's rate over the even time.
                let rate = self
                    .mouse_rate(now.saturating_sub(delay))
                    .unwrap_or([0.0; 2]);
                let exact = ((remaining[0].hypot(remaining[1]) - 2.0) / 6.0).clamp(0.0, 1.0);
                let scale = [
                    self.mouse_yaw.weighted_scale(),
                    self.mouse_pitch.weighted_scale(),
                ];
                let turn: [f64; 2] = std::array::from_fn(|i| {
                    exact * scale[i] * remaining[i] * even + (1.0 - exact) * rate[i] * reach
                });
                let part = if reach > 0.0 {
                    slow_fade(turn[0].hypot(turn[1]) / reach)
                } else {
                    1.0
                };
                turn.map(|t| t * part)
            } else if pad != [0.0; 2] && sampled && self.consumed.stick_epoch == c.stick_epoch {
                self.stick_rate(now).map(|r| r * reach)
            } else {
                [0.0; 2]
            };
            for i in 0..2 {
                raw[i] += turn[i];
            }
        }
        // Reduce the spatial budget at longer native frame intervals. Smooth
        // changes to the correction, never the underlying rendered camera.
        let response = if c.first {
            0.006
        } else if c.vehicle {
            0.022
        } else {
            0.013
        };
        let alpha = 1.0 - (-seconds / response).exp();
        let time_gain = (0.0167 / seconds).clamp(0.45, 1.0);
        self.budget += (time_gain - self.budget) * 0.2;
        let profile = if c.first {
            1.0
        } else if c.vehicle {
            0.36
        } else {
            0.68
        };
        let zoom = (view.fov as f64 / 0.95).clamp(0.45, 1.0);
        let limit = (f32::from_bits(MAX_DEG_BITS.load(Ordering::Relaxed)) as f64).to_radians()
            * profile
            * self.budget
            * zoom;
        let goal = radial_clamp(raw, limit);
        for i in 0..2 {
            let old = self.correction[i];
            let weight = if old * goal[i] < 0.0 || goal[i] == 0.0 {
                alpha.max(0.88)
            } else {
                alpha
            };
            self.correction[i] += (goal[i] - old) * weight;
        }
        let mag = self.correction[0].hypot(self.correction[1]);
        if mag > limit {
            self.correction = self.correction.map(|x| x * limit / mag);
        }
        // The stick needs no calibration. The mouse does, until its scale is
        // known and held.
        let trusted = newer.is_some()
            || !use_mouse
            || [&self.mouse_yaw, &self.mouse_pitch]
                .iter()
                .any(|a| a.known && a.eased > 0.05);
        // At zero, rotate in place. orbit_view still limits the resulting shift to 5 cm.
        Prediction {
            turn: self.correction,
            radius: self.orbit.effective() * self.tuning.orbit,
            trusted,
            // Only a mouse that has ever moved can be calibrating.
            calibrating: !trusted && !self.mouse_history.is_empty(),
            age_ms: if ts == 0 {
                0.0
            } else {
                (now.saturating_sub(ts) as f64 * 1e-6).min(100.0)
            },
            observed,
            error,
            raw,
            newer: newer.is_some(),
        }
    }
}

impl ConsumedInput {
    fn compatible(self, other: Self) -> bool {
        self.generation == other.generation
            && self.first == other.first
            && self.vehicle == other.vehicle
    }
}

pub(super) fn publish_view(view: Option<View>, c: ConsumedInput) {
    let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
    tracker.latest = view.map(|v| (v, c));
}

/// A submitted miss reached presentation. An abandoned recording or an
/// earlier miss superseded on the same present does not take this path.
pub(crate) fn missed_present() {
    if wants_inputs() {
        timing::reset();
        POSE.lock()
            .unwrap_or_else(|e| e.into_inner())
            .missed_present();
        note(WarpState::Ready);
    }
}

#[derive(Default)]
struct Prediction {
    turn: [f64; 2],
    radius: f64,
    age_ms: f64,
    trusted: bool,
    /// Mouse input in use, its scale not yet known.
    calibrating: bool,
    observed: [f64; 2],
    error: [f64; 2],
    raw: [f64; 2],
    newer: bool,
}

/// The part of a predicted turn that is made, by its speed (radians/s): none
/// under 1 deg/s, all of it from 4 deg/s, smoothstep between. A lead that small
/// cannot be seen, and its unevenness can (tomk134/vodka-fw Build 21).
fn slow_fade(speed: f64) -> f64 {
    let t = ((speed.to_degrees() - 1.0) / 3.0).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn radial_clamp(turn: [f64; 2], limit: f64) -> [f64; 2] {
    let mag = turn[0].hypot(turn[1]);
    if !mag.is_finite() || mag < 1e-10 {
        return [0.0; 2];
    }
    turn.map(|x| x * soft_clamp(mag, limit) / mag)
}

fn axis(v: &View, row: usize) -> [f64; 3] {
    std::array::from_fn(|i| v.to_world[row][i])
}

// For an orbit around a fixed pivot, position = pivot + radius * camera_back.
// Reject poorly explained translation and inconsistent radius estimates.
#[derive(Default)]
struct Orbit {
    radius: f64,
    confidence: f64,
}

impl Orbit {
    fn observe(&mut self, prev: &View, cur: &View, driven: bool) {
        let back = std::array::from_fn(|i| cur.to_world[2][i] - prev.to_world[2][i]);
        let moved = std::array::from_fn(|i| cur.to_world[3][i] - prev.to_world[3][i]);
        let angle_sq = dot3(back, back);
        if !driven || angle_sq < 0.003_f64.powi(2) {
            if dot3(moved, moved) > 0.0004 {
                self.confidence *= 0.65;
            }
            return;
        }
        let r = dot3(moved, back) / angle_sq;
        let residual = std::array::from_fn(|i| moved[i] - r * back[i]);
        if !(0.45..=6.0).contains(&r) || dot3(residual, residual) > 0.12 * dot3(moved, moved) {
            self.confidence *= 0.55;
        } else if self.confidence < 0.05 {
            self.radius = r;
            self.confidence = 0.1;
        } else if (r - self.radius).abs() > 0.35 * self.radius {
            self.confidence *= 0.5;
        } else {
            self.radius += (r - self.radius) * 0.18;
            self.confidence = (self.confidence + 0.14).min(1.0);
        }
    }

    fn effective(&self) -> f64 {
        self.radius * ((self.confidence - 0.25) / 0.75).clamp(0.0, 1.0)
    }
}

static POSE: LazyPose = LazyPose::new();

struct LazyPose(OnceLock<Mutex<PoseTracker>>);
impl LazyPose {
    const fn new() -> Self {
        Self(OnceLock::new())
    }
    fn get(&self) -> &Mutex<PoseTracker> {
        self.0
            .get_or_init(|| Mutex::new(PoseTracker::new(*camera_tuning())))
    }
    fn lock(&self) -> std::sync::LockResult<std::sync::MutexGuard<'_, PoseTracker>> {
        self.get().lock()
    }
}

// ============================================================================
// 2. Camera Geometry & Matrix Helpers
// ============================================================================

#[inline]
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn norm3(v: [f64; 3]) -> [f64; 3] {
    let l = dot3(v, v).sqrt();
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// Rodrigues rotation of `v` around unit axis `k` by `angle` radians.
fn rotate_axis(v: [f64; 3], k: [f64; 3], angle: f64) -> [f64; 3] {
    let (s, c) = angle.sin_cos();
    let kxv = cross3(k, v);
    let kdv = dot3(k, v);
    [
        v[0] * c + kxv[0] * s + k[0] * kdv * (1.0 - c),
        v[1] * c + kxv[1] * s + k[1] * kdv * (1.0 - c),
        v[2] * c + kxv[2] * s + k[2] * kdv * (1.0 - c),
    ]
}

/// Soft-knee clamp so fast flicks saturate smoothly below `limit`.
#[inline]
pub(crate) fn soft_clamp(x: f64, limit: f64) -> f64 {
    if limit <= 0.0 {
        return 0.0;
    }
    let knee = limit * 0.75;
    let a = x.abs();
    if a <= knee {
        x
    } else {
        let excess = a - knee;
        let span = limit - knee;
        let out = knee + span * (excess / (excess + span));
        out.copysign(x)
    }
}

/// Yaw around world Z and pitch from elevation, matching orbit_view.
fn observed_camera_delta(prev: &View, cur: &View) -> (f64, f64, f64) {
    let f_prev = [
        -prev.to_world[2][0],
        -prev.to_world[2][1],
        -prev.to_world[2][2],
    ];
    let f_cur = axis(cur, 2).map(|x| -x);
    let dyaw = (f_prev[1] * f_cur[0] - f_prev[0] * f_cur[1])
        .atan2(f_prev[0] * f_cur[0] + f_prev[1] * f_cur[1]);
    let elevation = |f: [f64; 3]| f[2].atan2(f[0].hypot(f[1]));
    let dpitch = elevation(f_cur) - elevation(f_prev);
    let dx = cur.to_world[3][0] - prev.to_world[3][0];
    let dy = cur.to_world[3][1] - prev.to_world[3][1];
    let dz = cur.to_world[3][2] - prev.to_world[3][2];
    (dyaw, dpitch, (dx * dx + dy * dy + dz * dz).sqrt())
}

/// Builds a target [`View`] rotated from `rendered` by `(yaw_right_rad, pitch_up_rad)`.
#[cfg(test)]
fn build_target_view(rendered: &View, yaw: f64, pitch: f64) -> View {
    orbit_view(rendered, yaw, pitch, 0.0)
}

fn orbit_view(rendered: &View, yaw_right_rad: f64, pitch_up_rad: f64, radius: f64) -> View {
    let right0 = [
        rendered.to_world[0][0],
        rendered.to_world[0][1],
        rendered.to_world[0][2],
    ];
    let back0 = [
        rendered.to_world[2][0],
        rendered.to_world[2][1],
        rendered.to_world[2][2],
    ];
    let fwd0 = [-back0[0], -back0[1], -back0[2]];
    let pos0 = [
        rendered.to_world[3][0],
        rendered.to_world[3][1],
        rendered.to_world[3][2],
    ];

    let w_up = [0.0, 0.0, 1.0]; // Z-up even at steep pitch.
    let yaw_angle = -yaw_right_rad;
    let right1 = norm3(rotate_axis(right0, w_up, yaw_angle));
    let fwd1 = norm3(rotate_axis(fwd0, w_up, yaw_angle));

    let cur_pitch = dot3(fwd1, w_up).clamp(-1.0, 1.0).asin();
    const MAX_PITCH: f64 = 1.48;
    let bound = MAX_PITCH.max(cur_pitch.abs());
    let clamped_dp = (cur_pitch + pitch_up_rad).clamp(-bound, bound) - cur_pitch;

    let fwd2 = norm3(rotate_axis(fwd1, right1, clamped_dp));
    let up2 = norm3(cross3(right1, fwd2));
    let right2 = norm3(cross3(fwd2, up2));
    let back2 = [-fwd2[0], -fwd2[1], -fwd2[2]];

    // Keep the inferred pivot stationary. Bound translation at 5 cm even
    // if a noisy radius estimate coincides with a fast turn.
    let shift = std::array::from_fn(|i| radius * (back2[i] - back0[i]));
    let gain = 0.05 / dot3(shift, shift).sqrt().max(0.05);
    let pos0 = std::array::from_fn(|i| pos0[i] + gain * shift[i]);
    let to_world = [
        [right2[0], right2[1], right2[2], 0.0],
        [up2[0], up2[1], up2[2], 0.0],
        [back2[0], back2[1], back2[2], 0.0],
        [pos0[0], pos0[1], pos0[2], 1.0],
    ];
    let from_world = [
        [right2[0], up2[0], back2[0], 0.0],
        [right2[1], up2[1], back2[1], 0.0],
        [right2[2], up2[2], back2[2], 0.0],
        [
            -dot3(pos0, right2),
            -dot3(pos0, up2),
            -dot3(pos0, back2),
            1.0,
        ],
    ];
    View {
        to_world,
        from_world,
        to_clip: rendered.to_clip,
        from_clip: rendered.from_clip,
        near: rendered.near,
        far: rendered.far,
        fov: rendered.fov,
        aspect: rendered.aspect,
    }
}

#[inline]
pub(super) fn to_f32_16(m: &[[f64; 4]; 4]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for r in 0..4 {
        for c in 0..4 {
            out[r * 4 + c] = m[r][c] as f32;
        }
    }
    out
}

fn transition(
    res: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: unsafe { std::mem::transmute_copy(res) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

pub(super) struct WarpFrameInputs {
    pub(super) view: View,
    pub(super) consumed: ConsumedInput,
    pub(super) depth: ID3D12Resource,
    pub(super) depth_size: [u32; 2],
    pub(super) depth_inverted: bool,
    pub(super) reset: bool,
    pub(super) scale: [f32; 2],
}

#[cfg(test)]
mod camera_tests;
#[cfg(test)]
mod gpu_tests;
#[cfg(test)]
mod tests;
fn root_param_constants(shader_register: u32, num_32bit_values: u32) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Constants: D3D12_ROOT_CONSTANTS {
                ShaderRegister: shader_register,
                RegisterSpace: 0,
                Num32BitValues: num_32bit_values,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}
fn root_signature_from_params(
    device: &ID3D12Device,
    params: &[D3D12_ROOT_PARAMETER],
) -> windows::core::Result<ID3D12RootSignature> {
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: params.as_ptr(),
        NumStaticSamplers: 0,
        pStaticSamplers: std::ptr::null(),
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
    };
    // SAFETY: `desc` points at the live `params` slice and the serialized
    // blob bytes are consumed completely before `blob` is dropped.
    unsafe {
        let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
        let blob = blob.ok_or_else(windows::core::Error::empty)?;
        let bytes =
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes)
    }
}

/// One entry of the presenter's output ring. Air::open waits for its fence
/// before any entry can be changed, including after a failed evaluation.
/// Keeping the feature in the same slot avoids any time-based retirement.
#[derive(Default)]
pub(super) struct Slot {
    timer: timing::Timer,
    ngx: Option<NgxLatewarpState>,
    margin: margin::Margin,
    output: Option<ID3D12Resource>,
    field: Option<field::Field>,
    depth: Option<ID3D12Resource>,
}

#[derive(Default)]
pub(super) struct Picture {
    pub(super) scene: Option<ID3D12Resource>,
    pub(super) field: Option<(ID3D12Resource, [u32; 2])>,
}

fn path(
    ui: bool,
    stretched: bool,
    generating: bool,
    with_fg: bool,
    field: bool,
    refused: bool,
) -> Result<WarpPath, WarpState> {
    if !ui {
        Err(WarpState::NoUiPlane)
    } else if stretched {
        Err(WarpState::Stretched)
    } else if !generating {
        Ok(WarpPath::Direct)
    } else if !with_fg {
        Err(WarpState::BlockedByFg)
    } else {
        WarpPath::for_generation(ui, field, refused).ok_or(WarpState::FieldRefused)
    }
}

fn predict(inputs: &WarpFrameInputs, path: WarpPath) -> Option<View> {
    let now = now_ns();
    let delay_ns =
        (f32::from_bits(INPUT_DELAY_MS_BITS.load(Ordering::Relaxed)) as f64 * 1_000_000.0) as u64;
    let c = inputs.consumed;
    let pred = {
        let mut tracker = POSE.lock().unwrap_or_else(|e| e.into_inner());
        let reset = inputs.reset
            || look_locked()
            || c.generation != GENERATION.load(Ordering::Acquire)
            || c.first != crate::engine::first_person::on()
            || c.vehicle != hustler_input::in_vehicle();
        tracker.predict(&inputs.view, c, now, delay_ns, reset)
    };
    note(if pred.calibrating {
        WarpState::CalibratingMouse
    } else {
        WarpState::Ready
    });
    let [dyaw, dpitch] = pred.turn;
    let turn_deg = dyaw.hypot(dpitch).to_degrees();
    let age_ms = pred.age_ms;
    LAST_AGE_MS_X10.store((age_ms * 10.0).round() as u32, Ordering::Relaxed);
    LAST_WARP_DEG_X100.store((turn_deg * 100.0).round() as u32, Ordering::Relaxed);
    if TRACE.load(Ordering::Relaxed) {
        tracing::info!(frame_ns = c.frame_ns, mouse_ns = c.mouse_ts, pad_ns = c.stick_ts,
            first = c.first, vehicle = c.vehicle, observed = ?pred.observed, raw = ?pred.raw,
            applied = ?pred.turn, next_frame_residual = ?pred.error, radius = path.radius(pred.radius),
            newer = pred.newer, trusted = pred.trusted, age_ms, "frame warp: camera trace (radians)");
    }

    if !pred.trusted || !turn_deg.is_finite() || turn_deg < 0.02 {
        return None;
    }
    Some(orbit_view(
        &inputs.view,
        dyaw,
        dpitch,
        path.radius(pred.radius),
    ))
}

impl Slot {
    /// # Safety
    /// The presentation fence for this slot has passed, including all queries.
    pub(super) unsafe fn completed(&mut self) {
        // SAFETY: Air has proved the owning submission complete.
        unsafe { self.timer.complete() };
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record(
        &mut self,
        device: &ID3D12Device,
        queue: &ID3D12CommandQueue,
        list: &ID3D12GraphicsCommandList7,
        color: &ID3D12Resource,
        color_state: D3D12_RESOURCE_STATES,
        format: DXGI_FORMAT,
        size: [u32; 2],
        ui: bool,
        inputs: Option<&framegen::Inputs>,
        generating: bool,
        bare: bool,
    ) -> Picture {
        let mut picture = Picture::default();
        if !wants_inputs() {
            *self = Self::default();
            return picture;
        }
        // SAFETY: the scene is retained by the flight.
        let desc = unsafe { color.GetDesc() };
        let stretched = (desc.Width, desc.Height) != (u64::from(size[0]), size[1]);
        let path = path(
            ui,
            stretched,
            generating,
            with_fg_active() && bare,
            fg_field(),
            FIELD_REFUSED.load(Ordering::Relaxed),
        );
        let inputs = inputs.and_then(framegen::Inputs::warp);
        let (Ok(path), Some(inputs)) = (path, inputs) else {
            missed_present();
            note(path.err().unwrap_or(WarpState::NoInputs));
            return picture;
        };
        let target = predict(&inputs, path);
        if path == WarpPath::RotationField && (target.is_some() || self.field.is_some()) {
            let made = field::Field::ensure(&mut self.field, device, size);
            if let Err(e) = made {
                tracing::warn!(%e, "frame warp: could not create distortion field");
                refused();
                return picture;
            }
            if let Some(field) = &self.field {
                if !field.record(
                    list,
                    &inputs.view,
                    target.as_ref().unwrap_or(&inputs.view),
                    inputs.scale,
                ) {
                    refused();
                    return picture;
                }
                picture.field = Some((field.texture.clone(), field.size));
            }
        }
        if let Some(target) = target {
            match self.evaluate(
                device,
                timing::due(inputs.consumed.generation, path).map(|ticket| (queue, ticket)),
                list,
                color,
                color_state,
                format,
                size,
                &inputs,
                &target,
                edge_pad(),
            ) {
                Some(out) => {
                    picture.scene = Some(out);
                    note(WarpState::Active);
                }
                None => {
                    picture.field = None;
                    note(WarpState::NgxFailed);
                }
            }
        }
        picture
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate(
        &mut self,
        device: &ID3D12Device,
        timed_queue: Option<(&ID3D12CommandQueue, timing::Ticket)>,
        list: &ID3D12GraphicsCommandList7,
        color: &ID3D12Resource,
        color_state: D3D12_RESOURCE_STATES,
        format: DXGI_FORMAT,
        size: [u32; 2],
        inputs: &WarpFrameInputs,
        target: &View,
        pad: u32,
    ) -> Option<ID3D12Resource> {
        const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
        const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        // A resize drains Air and discards every slot before changing sizes.
        if self.output.is_none() {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: size[0].into(),
                Height: size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            };
            self.output = framegen::texture(device, &desc, REST)
                .map_err(|e| {
                    tracing::warn!(%e, "frame warp: output allocation failed");
                    failed();
                })
                .ok();
        }
        let out = self.output.as_ref()?;
        self.depth = Some(inputs.depth.clone());
        // SAFETY: engine textures arrive in COMMON, NR output in PIXEL_SHADER_RESOURCE.
        // Restore both color states even on a partial NGX failure.
        unsafe {
            list.ResourceBarrier(&[
                transition(color, color_state, READ),
                transition(out, REST, WRITE),
            ])
        };
        let mut padded = false;
        let ok = self.timer.measure(device, timed_queue, list, || {
            let result = self.margin.record(device, list, color, out, inputs, target, pad);
            padded = result.is_some();
            result.unwrap_or_else(|| {
                if self.ngx.is_none() {
                    self.ngx = NgxLatewarpState::new();
                }
                self.ngx.as_mut().is_some_and(|ngx| {
                    ngx.evaluate(
                        list,
                        color,
                        &inputs.depth,
                        out,
                        size,
                        inputs.depth_size,
                        inputs.depth_inverted,
                        inputs.reset,
                        target,
                        &inputs.view,
                    )
                })
            })
        });
        // SAFETY: see above.
        unsafe {
            list.ResourceBarrier(&[
                transition(out, WRITE, REST),
                transition(color, READ, color_state),
            ])
        };
        if !ok && !padded {
            failed();
        }
        ok.then(|| out.clone())
    }
}
