// VODKA Continued, 2026-12-28. Adapt skuzadev's Reflex sleep and marker policies (2f8e90c2, 15449c1f).
// VODKA Continued, 2026-12-28. Apply the desktop's NVIDIA package policy to Play native (ciborg900 #448).
// VODKA Continued, 2026-12-28. Match Normal's Reflex and Anti-Lag 2 controls and live feedback in Native F10.
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-28. Adapt Sanjxz's DLSS-G extent checks (626106f7) and pause on missing inputs.
// VODKA Continued, 2026-12-28. Report Sinkleberg's FSR and XeSS generators (#440) alongside DLSS-G in F10.
// VODKA Continued, 2026-12-28. Keep the F9 readings and the frame history on the same clock.
// VODKA Continued, 2026-12-28. Allow higher DLSS-G rates only within Streamline's reported limit.
// VODKA Continued, 2026-12-26. Revisit a low startup count after actual generation.
// VODKA Continued, 2026-12-26. Distinguish reported, accepted and shown frame counts for F10.
// VODKA Continued, 2026-12-26. Retry rejected higher multipliers on later presents.
// VODKA Continued, 2026-12-26. Keep accepted resize Off through the first present.
// VODKA Continued, 2026-12-26. Track the frame count accepted by Streamline.
// VODKA Continued, 2026-12-26. Report unavailable NVIDIA settings in the Picture menu.
// VODKA Continued, 2026-12-26. Keep accepted frame generation options on resize failure.
// VODKA Continued, 2026-12-27. Go on when Streamline warns that the card's memory is full, after Darner b7aeb708 by TrustNo1 (GPL-3.0-or-later).
//! NVIDIA Streamline: DLSS frame generation and Reflex, as larp-dilih 1.2.2 drives them (GPL-3.0; its way is Darner's).
//!
//! Streamline shows the frames: the window's buffers are its proxy, and one present of ours becomes the generated frames and the engine's own, at
//! the driver's pace. It is used with manual hooking: only the objects handed to `slUpgradeInterface` are proxies. The graphics queue is made
//! through its proxy of the device, and the native queue behind that does all our work.
//!
//! Loaded with `LARP_PC_STREAMLINE=1`, and nothing of this is without it. What it then does the player says by the options `frame_generation` and
//! `reflex`, also while the game runs (`LARP_FRAME_GENERATION`, `LARP_REFLEX` win over them, as with every option). NVIDIA's files are in
//! `streamline` beside the program (`LARP_PC_STREAMLINE_PATH`). What is missing is said in the log, and the game runs without it.
#![allow(dead_code, clippy::not_unsafe_ptr_arg_deref)]

#[cfg(test)]
use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Mutex, OnceLock};
#[cfg(test)]
use std::time::{Duration, Instant};

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D12::{D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_DESC, ID3D12CommandQueue, ID3D12Device, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::IDXGIFactory2;
use windows::core::Interface;

use super::int8::{dlss_int8_fg, dlss_int8_ini, dlss_int8_modes, dlss_int8_wanted, providers};
use super::streamline_abi as abi;

const INTERPOSER: &str = "sl.interposer.dll";
/// The one [`super::dlss`] gives NGX.
const PROJECT_ID: &CStr = c"6e0c1f52-5b0a-4c1e-9d63-2f1a7c9b4d10";
const ENGINE_VERSION: &CStr = c"1.0";
const VIEWPORT: u32 = 0;
/// The state the copies of depth and motion are in at the present: read by any shader but a pixel's.
pub(crate) const INPUT_STATE: u32 = 0x40;

/// What the player chose last: see [`count`] and [`reflex_request`].
static COUNT: AtomicU32 = AtomicU32::new(0);
/// Off unless chosen: it gives up smoothness and some FPS for less input lag. ([`mode_with`] turns it on for DLSS-G, which needs it.)
static MODE: AtomicU32 = AtomicU32::new(0);

/// How many frames are to be generated to each of the engine's (2x is one);
/// none where frame generation is not there, whatever was chosen.
pub(crate) fn count() -> u32 {
    if frames_there() && super::dlss::active_dlss() && super::framegen::allows_dlss() { requested() } else { 0 }
}

pub(super) fn requested() -> u32 {
    COUNT.load(Relaxed)
}

/// The option `frame_generation`; from the next frame on.
pub(crate) fn generate(count: Option<f64>) {
    COUNT.store(requested_extras(count), Relaxed);
}

/// Chosen mode, effective mode and the DLSS-G request that can force Reflex On.
pub(super) fn reflex_request() -> (u32, u32, u32) {
    let chosen = MODE.load(Relaxed);
    let requested = count();
    (chosen, mode_with(chosen, requested, generating), requested)
}

/// Read the player's choice once so the panel can explain a DLSS-G override.
pub(super) fn reflex_modes() -> (u32, u32) {
    let (chosen, effective, _) = reflex_request();
    (chosen, effective)
}

fn mode_with(chosen: u32, requested: u32, accepted: impl FnOnce() -> u32) -> u32 {
    // A provider switch can clear the request before DLSS-G accepts Off.
    // Only consult the accepted options when about to drop Reflex.
    if chosen != 0 { return chosen; }
    u32::from(requested != 0 || accepted() != 0)
}

/// The option `reflex`; from the next frame on.
pub(crate) fn hold_back(mode: Option<f64>) {
    MODE.store(mode.map_or(0, |n| n.clamp(0.0, 2.0) as u32), Relaxed);
}

pub(super) fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| std::env::var("LARP_PC_STREAMLINE").is_ok_and(|v| v.trim() == "1"))
}

/// Whether Streamline is requested and nothing has failed so far.
pub(crate) fn there() -> bool {
    wanted() && MISSING.get().is_none()
}

/// Whether the option `frame_generation` does something: [`there`], and the card was not refused it.
pub(crate) fn frames_there() -> bool {
    there() && NO_FRAMES.get().is_none()
}

pub(super) fn folder() -> PathBuf {
    if let Some(dir) = std::env::var_os("LARP_PC_STREAMLINE_PATH").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("streamline")));
    beside.unwrap_or_else(|| PathBuf::from("streamline"))
}

/// The library's exports.
struct Sl {
    init: abi::SlInit,
    is_feature_supported: abi::SlIsFeatureSupported,
    set_tag_for_frame: abi::SlSetTagForFrame,
    get_feature_requirements: abi::SlGetFeatureRequirements,
    get_feature_version: abi::SlGetFeatureVersion,
    upgrade_interface: abi::SlUpgradeInterface,
    set_constants: abi::SlSetConstants,
    get_native_interface: abi::SlGetNativeInterface,
    get_feature_function: abi::SlGetFeatureFunction,
    get_new_frame_token: abi::SlGetNewFrameToken,
    set_d3d_device: abi::SlSetD3DDevice,
    evaluate_feature: abi::SlEvaluateFeature,
}

static SL: OnceLock<Sl> = OnceLock::new();

/// Frame generation's own functions.
#[derive(Clone, Copy)]
struct Dlssg {
    set_options: abi::SlDlssgSetOptions,
    get_state: abi::SlDlssgGetState,
}

/// The per-feature functions, once the device is set.
struct Functions {
    /// None where the card was refused frame generation.
    dlssg: Option<Dlssg>,
    reflex_set_options: abi::SlReflexSetOptions,
    reflex_sleep: abi::SlReflexSleep,
    pcl_set_marker: abi::SlPclSetMarker,
}

static FUNCTIONS: OnceLock<Functions> = OnceLock::new();

/// Streamline's proxies, kept for the run: the device the graphics queue
/// was made with, and that queue, which the swap chain is made on unless
/// it has a queue of its own ([`present_queue_wanted`]).
struct Proxies {
    _device: ID3D12Device,
    queue: ID3D12CommandQueue,
}


// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Proxies {}
// SAFETY: as above.
unsafe impl Sync for Proxies {}

static PROXIES: OnceLock<Proxies> = OnceLock::new();

/// Why nothing of Streamline's is there (empty before the start looked); set
/// once.
static MISSING: OnceLock<String> = OnceLock::new();
/// Why frame generation alone is not there while Reflex is; set once.
static NO_FRAMES: OnceLock<String> = OnceLock::new();
static REASON: OnceLock<super::Unavailable> = OnceLock::new();

fn failure(code: i32) -> super::Unavailable {
    use super::Unavailable::*;
    match code {
        abi::RESULT_DRIVER_OUT_OF_DATE => UpdateDriver,
        abi::RESULT_OS_OUT_OF_DATE => UpdateWindows,
        abi::RESULT_OS_DISABLED_HWS => Scheduling,
        abi::RESULT_NO_SUPPORTED_ADAPTER_FOUND | abi::RESULT_ADAPTER_NOT_SUPPORTED | abi::RESULT_FEATURE_NOT_SUPPORTED => Unsupported,
        _ => InitFailed,
    }
}

/// Only the actual swap chain can establish frame generation readiness.
pub(crate) fn unavailable() -> Option<super::Unavailable> {
    use super::Unavailable::*;
    if !wanted() {
        Some(NotRequested)
    } else if MISSING.get().is_some() || NO_FRAMES.get().is_some() {
        Some(REASON.get().copied().unwrap_or(InitFailed))
    } else {
        (!ready()).then_some(NotReady)
    }
}

/// Keep the native row useful when a different generator is available but
/// this one could not start. Never print the driver's error or private paths.
pub(super) fn generation_notice() -> &'static str {
    use super::Unavailable::*;
    if INTEL_AT_START.load(Relaxed) {
        return "Restart with DLSS selected. XeSS reserved presentation at startup.";
    }
    match unavailable() {
        Some(NotRequested) => "Enable NVIDIA support and restart for DLSS frame generation.",
        Some(MissingRuntime) => "Install Streamline and restart for DLSS frame generation.",
        Some(UpdateDriver) => "DLSS frame generation requires a newer NVIDIA driver.",
        Some(UpdateWindows) => "DLSS frame generation requires a newer Windows version.",
        Some(Scheduling) => "DLSS frame generation needs hardware-accelerated GPU scheduling.",
        Some(Unsupported) => "DLSS generation is unsupported in this session. Check the launcher or choose FSR.",
        Some(NotReady) => "Waiting for the Streamline swap chain.",
        _ => "DLSS generation failed to start. Check the play log.",
    }
}

static INTEL_AT_START: AtomicBool = AtomicBool::new(false);

/// The host's swap chain is Streamline's proxy.
static SWAP_CHAIN_PROXIED: AtomicBool = AtomicBool::new(false);
/// Highest confirmed extra frame limit for these buffers. Zero means unknown.
static MOST: AtomicU32 = AtomicU32::new(0);

// Streamline can report one extra before the first generated frame even
// on a card that supports higher rates. A 4x or higher report needs no
// warm-up. Only the presentation path updates this cache.
fn record_limit(cache: &AtomicU32, reported: u32, shown: u32) {
    if (reported >= 3 || shown >= 2) && reported > cache.load(Relaxed) {
        cache.store(reported, Relaxed);
    }
}
/// The MFG Unlocker is loaded: it raises the count inside DLSS-G while the
/// driver still says the card's own most, which then does not hold.
static UNLOCKED: AtomicBool = AtomicBool::new(false);
// Streamline 2.14.16 sl_dlss_g.h counts interpolated frames, not total frames.
// https://github.com/NVIDIA-RTX/Streamline/blob/v2.14.16/include/sl_dlss_g.h#L157-L163
const MAX_EXTRAS: u32 = 5;
static CUSTOM_HELPER: AtomicBool = AtomicBool::new(false);

fn requested_extras(count: Option<f64>) -> u32 {
    count.map_or(0, |n| n.clamp(0.0, f64::from(MAX_EXTRAS)) as u32)
}

/// Third-party generation paths retain the previous ceiling (4x).
const UNLOCKED_MOST: u32 = 3;

/// A frame generation that is not the card's own is loaded: the MFG
/// Unlocker, or DLSS INT8 making the frames.
static STOOD_IN: AtomicBool = AtomicBool::new(false);

static INT8_GENERATION: AtomicBool = AtomicBool::new(false);

pub(super) fn stack() -> larp_overlay::generation::DlssStack {
    use larp_overlay::generation::DlssStack;
    if INT8_GENERATION.load(Relaxed) {
        DlssStack::Int8
    } else if STOOD_IN.load(Relaxed) {
        DlssStack::Unlocker
    } else {
        DlssStack::Native
    }
}

#[derive(Clone, Copy)]
enum Sleep {
    Auto,
    Always,
    Off,
}

impl Sleep {
    fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Self::Auto,
            "1" | "on" | "true" | "always" => Self::Always,
            "0" | "off" | "false" => Self::Off,
            _ => {
                tracing::warn!("Invalid LARP_SL_REFLEX_SLEEP, using auto");
                Self::Auto
            }
        }
    }

    fn enabled(self, limited: bool, stood_in: bool, extras: impl FnOnce() -> u32) -> bool {
        match self {
            Self::Auto => limited || !stood_in || extras() == 0,
            Self::Always => true,
            Self::Off => false,
        }
    }
}

/// A helper generating frames skips sleep in Auto unless Reflex is pacing them.
pub(super) fn should_sleep(limited: bool) -> bool {
    static POLICY: OnceLock<Sleep> = OnceLock::new();
    let policy = POLICY.get_or_init(|| Sleep::parse(&std::env::var("LARP_SL_REFLEX_SLEEP").unwrap_or_default()));
    policy.enabled(limited, STOOD_IN.load(Relaxed), generating)
}

/// The most that may be asked for, where the driver says `said`.
fn most_of(said: u32) -> u32 {
    limit_for(said, UNLOCKED.load(Relaxed), STOOD_IN.load(Relaxed) || CUSTOM_HELPER.load(Relaxed))
}

fn limit_for(reported: u32, unlocked: bool, substitute: bool) -> u32 {
    if unlocked {
        UNLOCKED_MOST
    } else {
        reported.min(if substitute { UNLOCKED_MOST } else { MAX_EXTRAS })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Resize {
    Stable,
    // Off was accepted before ResizeBuffers. Present once before asking for On again.
    HoldOff,
    // Off was refused. Options still refer to the old buffers.
    Retry,
}

// A low initial probe may be provisional. Only a successful present
// with generated frames can schedule a higher count for the next frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Raise {
    None,
    Watch,
    Paused,
    Try(u32),
}

/// Last accepted request and its driver-limited extra frames (0 off).
/// A later capability report does not change the options already given.
struct Given {
    // The last usable frame, separately from the driver's accepted options.
    sizes: Option<[[u32; 2]; 3]>,
    minimum: u32,
    probe_after_resize: bool,
    // A token may be missing when we turn Off. Clear tags at the next opportunity.
    tags: bool,
    field: bool,
    requested: u32,
    applied: u32,
    resize: Resize,
    // A refused high request and the next lower count to try for it.
    retry: Option<(u32, u32)>,
    raise: Raise,
}

impl Given {
    const OFF: Self = Self {
        sizes: None, minimum: 0, probe_after_resize: false, tags: false, field: false,
        requested: 0, applied: 0, resize: Resize::Stable, retry: None, raise: Raise::None,
    };

    fn remember_minimum(&mut self, minimum: u32) {
        if minimum > 0 {
            self.minimum = minimum;
        }
    }

    // Probe only on the presenting thread, before tagging the first frame
    // with changed options. A new minimum can reject that very frame.
    fn prepare<T>(&mut self, inputs: Option<T>, size: [u32; 2], count: u32, probe: impl FnOnce() -> u32) -> Option<T> {
        let inputs = inputs?;
        let fits = |minimum: u32| size.into_iter().all(|n| n >= minimum.max(1));
        if count == 0 || size.contains(&0) || (!self.probe_after_resize && !fits(self.minimum)) {
            return None;
        }
        if self.probe_after_resize || self.resize == Resize::Retry || self.requested != count {
            // The new buffers may allow a lower minimum. A failed or empty
            // probe cannot override the last positive report.
            self.probe_after_resize = false;
            self.remember_minimum(probe());
        }
        fits(self.minimum).then_some(inputs)
    }

    // Off needs no token. Submit it whenever untagged inputs interrupt
    // an accepted On, including every retry until it is accepted.
    fn options(&mut self, tagged: bool, count: u32, said: u32, options: &mut abi::DlssgOptions) -> Option<u32> {
        if !tagged {
            self.interrupt();
        }
        let wanted = if tagged { count } else { 0 };
        let change = self.needs(wanted);
        if !change && !matches!(self.raise, Raise::Try(_)) {
            return None;
        }
        if !tagged {
            options.mode = abi::DLSSG_OFF;
        } else if !change && let Raise::Try(next) = self.raise {
            options.num_frames_to_generate = next;
        } else {
            // One extra is the conservative trial when the probe could not tell us.
            options.num_frames_to_generate = self.proposal(count, most_of(said));
        }
        Some(wanted)
    }

    fn interrupt(&mut self) {
        self.sizes = None;
        self.pause_raise();
    }

    fn on(&self) -> bool {
        self.applied != 0
    }

    // Changing the request cancels any pending fallback, even if the last
    // accepted state already matches (e.g. Off during the very first retry).
    fn needs(&mut self, count: u32) -> bool {
        if self.retry.is_some_and(|(requested, _)| requested != count) {
            // Cancel a refused increase without reopening its original ceiling.
            if self.retry.is_some_and(|(previous, _)| previous == self.requested) {
                self.raise = Raise::None;
            }
            self.retry = None;
        }
        if self.requested != count {
            self.pause_raise();
        } else if self.raise == Raise::Paused {
            self.raise = Raise::Watch;
        }
        self.resize == Resize::Retry || self.requested != count
    }

    fn proposal(&self, count: u32, most: u32) -> u32 {
        self.retry.map_or(count, |(_, next)| next).min(most)
    }

    // A dropped input may cause a refused Off. Keep the working
    // setting eligible but require a fresh sample after tagging resumes.
    fn pause_raise(&mut self) {
        if self.raise != Raise::None {
            self.raise = Raise::Paused;
        }
    }

    fn observe(&mut self, most: u32, code: i32, shown: u32) {
        if code == abi::RESULT_WARN_OUT_OF_VRAM {
            self.raise = Raise::None;
        } else if self.raise == Raise::Watch && self.resize == Resize::Stable && code == abi::RESULT_OK && shown >= 2 {
            let next = self.proposal(self.requested, most);
            if next > self.applied {
                self.raise = Raise::Try(next);
            }
        }
    }

    fn before_resize(&mut self) {
        self.interrupt();
        self.probe_after_resize = true;
        self.retry = None;
    }

    fn hold_off(&self) -> bool {
        self.resize == Resize::HoldOff
    }

    fn release_token<T>(&self, number: u64, existing: Option<T>, get: impl FnOnce(u64) -> Option<T>) -> Option<T> {
        if !self.tags || self.hold_off() {
            return None;
        }
        if number == 0 {
            get(super::reflex::cleanup_number())
        } else {
            existing
        }
    }

    fn finish_present(&mut self, succeeded: bool) {
        if succeeded && self.hold_off() {
            self.resize = Resize::Stable;
        }
    }

    fn resized(&mut self, code: i32) -> bool {
        self.raise = Raise::None;
        let accepted = self.accepted(0, 0, code);
        self.resize = if accepted { Resize::HoldOff } else { Resize::Retry };
        accepted
    }

    // Keep the previous options until Streamline accepts their replacement.
    fn accepted(&mut self, requested: u32, applied: u32, code: i32) -> bool {
        if !matches!(code, abi::RESULT_OK | abi::RESULT_WARN_OUT_OF_VRAM) {
            // If a high count is refused, try a lower one on a later
            // present. Never turn a refused Off into an On request.
            let refused = matches!(code, abi::RESULT_INVALID_PARAMETER | abi::RESULT_FEATURE_NOT_SUPPORTED);
            if self.requested == requested && self.resize == Resize::Stable {
                // An optional increase failed. Keep the working count. Try an
                // intermediate count only if it would still be an increase.
                self.raise = Raise::None;
                if refused && applied > self.applied + 1 {
                    self.retry = Some((requested, applied - 1));
                    // The failed submission can change the next reported
                    // limit. Require a fresh sample before retrying.
                    self.raise = Raise::Watch;
                }
            } else if applied > 1 && refused {
                self.retry = Some((requested, applied - 1));
            }
            return false;
        }
        // Do not retry a refused count or raise after a VRAM warning.
        let raise = if code == abi::RESULT_OK && applied < requested && self.retry.is_none() {
            Raise::Watch
        } else {
            Raise::None
        };
        // A resize Off refused before ResizeBuffers may succeed at the
        // next present. That plain picture must also succeed before On.
        let resize = if self.resize == Resize::Retry && applied == 0 { Resize::HoldOff } else { Resize::Stable };
        *self = Self { requested, applied, resize, retry: None, raise, ..*self };
        true
    }
}

static GIVEN: Mutex<Given> = Mutex::new(Given::OFF);

fn given() -> std::sync::MutexGuard<'static, Given> {
    GIVEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the driver last said after a present: the frames it showed for it
/// (the title's and the generated), and its status.
static SHOWN: AtomicU32 = AtomicU32::new(0);
static STATUS: AtomicU32 = AtomicU32::new(0);
/// Successful presents with a valid nonzero frame generation sample.
static PRESENTS_ON: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
pub(crate) fn sampled_presents() -> u64 {
    PRESENTS_ON.load(Relaxed)
}

/// And all the frames the window showed for them.
static SHOWN_ALL: AtomicU64 = AtomicU64::new(0);

macro_rules! once {
    ($level:ident, $($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::$level!($($arg)*));
    }};
}

/// Whether a call did what it was asked for. (That the card's memory is full is a warning, which comes with answers that are right.)
fn fine(code: i32) -> bool {
    matches!(code, abi::RESULT_OK | abi::RESULT_WARN_OUT_OF_VRAM)
}

/// How many frames may be generated to each of the engine's, by what `slDLSSGGetState` answered: one where it did not.
fn reported(code: i32, said: u32) -> u32 {
    if fine(code) { said.max(1) } else { 1 }
}

/// Loads Streamline and asks for frame generation and Reflex, where it was
/// chosen; before the host device is made. Fails soft: what is not there is
/// logged and left off.
pub(crate) fn init(card: LUID) {
    let intel = super::framegen::intel_requested();
    if intel {
        INTEL_AT_START.store(true, Relaxed);
        if !super::reflex::with_xefg() {
            let _ = MISSING.set("XeSS owns presentation".into());
            return;
        }
        // Keep the native queue and swap chain for XeSS. device_made
        // already supports Reflex without DLSS-G or any proxy objects.
        let _ = NO_FRAMES.set("XeSS owns presentation".into());
    }
    if !wanted() {
        let _ = MISSING.set("not asked for".into());
        return;
    }
    // VODKA Continued, 2026-12-29. Cover setup even before the device or features are available.
    let Ok(_starting) = super::teardown::STREAMLINE.begin() else { return };
    if !intel && !helper() {
        chosen_runtime();
    }
    if let Err(why) = load_and_init(card, intel) {
        tracing::warn!(folder = %folder().display(), "Streamline: {why}; DLSS frame generation and Streamline Reflex unavailable");
        let _ = MISSING.set(why);
    }
}

static HELPER: AtomicBool = AtomicBool::new(false);

pub(super) fn helper_loaded() -> bool {
    HELPER.load(Relaxed)
}

/// A library of the player's own that has to be there before Streamline (`LARP_PC_FG_HELPER`: its whole path), such as one that lets a card
/// generate more than one frame. True if one was named.
fn helper() -> bool {
    let Some(path) = std::env::var_os("LARP_PC_FG_HELPER").filter(|p| !p.is_empty()) else { return false };
    CUSTOM_HELPER.store(library(Path::new(&path)), Relaxed);
    true
}

#[path = "../../../../mfg_menu.rs"]
mod mfg_menu;

static PACKAGE_NOTICE: OnceLock<&'static str> = OnceLock::new();

pub(crate) fn package_notice() -> Option<&'static str> {
    PACKAGE_NOTICE.get().copied()
}

fn package_problem(message: &'static str) {
    tracing::warn!("{message}");
    let _ = PACKAGE_NOTICE.set(message);
}

// The desktop only knows the card. Wait until after the Native file and
// launch defaults have resolved. XeSS already returned before Streamline.
fn desktop_mfg(minimum: Option<&str>, dlss: bool, extras: u32) -> bool {
    dlss && match minimum {
        Some("2") => extras >= 1,
        Some("3") => extras >= 2,
        _ => false,
    }
}

/// What the launcher chose for this card's frame generation, loaded before Streamline and NGX as the normal renderer does: the MFG Unlocker, the
/// DLSS INT8 package, or neither.
fn chosen_runtime() {
    let minimum = std::env::var("VODKA_NATIVE_MFG_FROM").ok();
    let desktop = desktop_mfg(minimum.as_deref(), super::framegen::allows_dlss(), requested());
    let unlocker = if desktop {
        let file = std::env::var_os("VODKA_NATIVE_MFG_FILE").filter(|p| !p.is_empty());
        if file.is_none() {
            package_problem("MFG is missing or unverified. Check the launcher package or custom DLL and restart.");
        }
        file
    } else {
        std::env::var_os("LARP_MFG_UNLOCKER").filter(|p| !p.is_empty())
    };
    let [its_turn, package] = providers(unlocker.is_some(), dlss_int8_wanted(), dlss_int8_fg());
    if !its_turn && std::env::var_os("VODKA_NATIVE_INT8_MISSING").is_some() {
        package_problem("DLSS INT8 is missing or unverified. Check the launcher package and restart.");
    }
    if let Some(path) = unlocker.filter(|_| its_turn) {
        let as_streamline_says = std::env::var("LARP_MFG_STREAMLINE_MOST").is_ok_and(|v| v.trim() == "1");
        if desktop && let Ok(root) = std::env::current_dir() {
            mfg_menu::mark_mfg_menu_seen(&root);
        }
        if std::path::absolute(&path).is_ok_and(|path| library(&path)) {
            STOOD_IN.store(true, Relaxed);
            UNLOCKED.store(!as_streamline_says, Relaxed);
        } else {
            package_problem("MFG could not load. Check the package and restart.");
        }
    }
    if package {
        int8();
    } else if dlss_int8_wanted() && !desktop {
        tracing::warn!("frame generation: DLSS INT8 is not loaded, its upscaling either: the MFG Unlocker is, and the two cannot share a process (LARP_DLSS_INT8_FG)");
    }
}

/// The DLSS INT8 package: told its modes and whether it generates the frames.
fn int8() {
    let value = std::env::var("LARP_DLSS_INT8").unwrap_or_default();
    let Ok(Some((sr, rr))) = dlss_int8_modes(&value) else { return };
    let dir = match std::env::var_os("LARP_DLSS_INT8_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => std::path::absolute(dir),
        None => std::env::current_exe().map(|exe| exe.with_file_name("dlss-int8")),
    };
    let Ok(dir) = dir else {
        return package_problem("DLSS INT8 folder could not be resolved. Check the package and restart.");
    };
    let generation = dlss_int8_fg();
    if let Err(why) = load_int8(&dir, sr, rr, generation, library) {
        package_problem(why);
    } else if generation {
        INT8_GENERATION.store(true, Relaxed);
        STOOD_IN.store(true, Relaxed);
    }
}

fn load_int8(dir: &Path, sr: &str, rr: &str, generation: bool, load: impl FnOnce(&Path) -> bool) -> Result<(), &'static str> {
    let dll = dir.join("dlssg_sm86.dll");
    let backend = dir.join("dlssg_sm86").join("backend").join("sm86_backend.dll");
    if let Some(missing) = [&dll, &backend].into_iter().find(|p| !p.is_file()) {
        tracing::warn!("frame generation: DLSS INT8 is asked for and {} is not there", missing.display());
        return Err("DLSS INT8 files are missing. Check the package and restart.");
    }
    let ini = dir.join("dlssg_sm86.ini");
    if let Err(error) = std::fs::write(&ini, dlss_int8_ini(sr, rr, generation)) {
        tracing::warn!("frame generation: {} could not be written ({error})", ini.display());
        return Err("Cannot write DLSS INT8 settings. Check folder permissions and restart.");
    }
    if !load(&dll) {
        return Err("DLSS INT8 could not load. Check the package and restart.");
    }
    Ok(())
}

/// Loads a library that has to be there before Streamline, for the run. True if it is there.
fn library(path: &Path) -> bool {
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
    let file = wide(path);
    // SAFETY: a path that ends; it stays for good.
    let there = path.is_file() && !unsafe { LoadLibraryW(file.as_ptr()) }.is_null();
    if there {
        HELPER.store(true, Relaxed);
        tracing::info!("frame generation: {} is loaded", path.display());
    } else {
        tracing::warn!("frame generation: {} was not loaded ({})", path.display(), std::io::Error::last_os_error());
    }
    there
}

fn requested_features(reflex_only: bool) -> (&'static [u32], u64) {
    let flags = abi::DISABLE_CL_STATE_TRACKING | abi::DISABLE_DEBUG_TEXT | abi::USE_MANUAL_HOOKING;
    if reflex_only {
        (&[abi::FEATURE_REFLEX, abi::FEATURE_PCL], flags)
    } else {
        (&[abi::FEATURE_DLSS_G, abi::FEATURE_REFLEX, abi::FEATURE_PCL], flags | abi::USE_DXGI_FACTORY_PROXY | abi::USE_FRAME_BASED_RESOURCE_TAGGING)
    }
}

fn load_and_init(luid: LUID, reflex_only: bool) -> Result<(), String> {
    let dir = folder();
    let path = std::path::absolute(dir.join(INTERPOSER)).map_err(|e| e.to_string())?;
    if !path.is_file() {
        let _ = REASON.set(super::Unavailable::MissingRuntime);
        return Err(format!("no {INTERPOSER} in {} (LARP_PC_STREAMLINE_PATH)", dir.display()));
    }
    verify_signature(&path)?;
    let sl = match SL.get() {
        Some(sl) => sl,
        None => {
            let loaded = load(&path)?;
            SL.get_or_init(|| loaded)
        }
    };
    let dir_wide = wide(&dir);
    // Its own folder first, then DLSS's: NGX, which it sets up, finds that model too.
    let dlss_wide = wide(Path::new(&super::dlss::folder()));
    let paths = [dir_wide.as_ptr(), dlss_wide.as_ptr()];
    let log_dir = std::env::var_os("LARP_STREAMLINE_LOG").filter(|v| !v.is_empty() && v != "0").map(PathBuf::from);
    let log_wide = log_dir.as_deref().map(wide);
    let (features, flags) = requested_features(reflex_only);
    let preferences = abi::Preferences {
        base: abi::BaseStructure::new(abi::PREFERENCES, 1),
        show_console: false,
        log_level: if log_dir.is_some() { abi::LOG_VERBOSE } else { abi::LOG_DEFAULT },
        paths_to_plugins: paths.as_ptr(),
        num_paths_to_plugins: paths.len() as u32,
        path_to_logs_and_data: log_wide.as_ref().map_or(std::ptr::null(), |w| w.as_ptr()),
        allocate_callback: std::ptr::null(),
        release_callback: std::ptr::null(),
        log_message_callback: Some(log_message),
        // No downloads: only what is in the folder runs.
        flags,
        features_to_load: features.as_ptr(),
        num_features_to_load: features.len() as u32,
        application_id: 0,
        engine: abi::ENGINE_CUSTOM,
        engine_version: ENGINE_VERSION.as_ptr(),
        project_id: PROJECT_ID.as_ptr(),
        render_api: abi::RENDER_API_D3D12,
    };
    // SAFETY: a filled preferences structure; the library copies what it keeps.
    let code = unsafe { (sl.init)(&preferences, abi::SDK_VERSION) };
    if code != abi::RESULT_OK {
        let _ = REASON.set(failure(code));
        return Err(format!("slInit failed: {} ({code})", abi::result_name(code)));
    }
    // No slShutdown on a later feature or device refusal. DLL teardown remains unsafe.
    super::teardown::STREAMLINE.keep();
    let supported = |feature: u32, name: &str| -> Result<(), String> {
        let info = abi::AdapterInfo {
            base: abi::BaseStructure::new(abi::ADAPTER_INFO, 1),
            device_luid: std::ptr::from_ref(&luid).cast(),
            device_luid_size: size_of_val(&luid) as u32,
            vk_physical_device: std::ptr::null_mut(),
        };
        // SAFETY: an adapter description that lives through the call.
        let code = unsafe { (sl.is_feature_supported)(feature, &info) };
        let needs = requirements(sl, feature);
        if code == abi::RESULT_OK {
            tracing::info!(requirements = needs, "Streamline: {name} is supported on this card");
            Ok(())
        } else {
            let _ = REASON.set(failure(code));
            let hint = match code {
                abi::RESULT_OS_DISABLED_HWS => " (turn on Hardware-accelerated GPU scheduling in Windows' graphics settings)",
                abi::RESULT_DRIVER_OUT_OF_DATE => " (update the NVIDIA driver)",
                _ => "",
            };
            Err(format!("{name} is not supported here: {} ({code}){hint}; {needs}", abi::result_name(code)))
        }
    };
    let reflex = supported(abi::FEATURE_REFLEX, "Reflex");
    if reflex_only {
        reflex?;
    } else if let Some(why) = frames_refused(reflex, supported(abi::FEATURE_DLSS_G, "DLSS frame generation"))? {
        tracing::warn!("Streamline: {why}; no frame generation, Reflex stays");
        let _ = NO_FRAMES.set(why);
    }
    tracing::info!(library = %path.display(), sdk = "2.14.16", "Streamline loaded (manual hooking, no downloads)");
    Ok(())
}

/// Reflex runs on every card NVIDIA's frame generation does not, so only its
/// refusal ends Streamline; frame generation's is kept aside.
fn frames_refused(reflex: Result<(), String>, frames: Result<(), String>) -> Result<Option<String>, String> {
    reflex.map(|()| frames.err())
}

fn requirements(sl: &Sl, feature: u32) -> String {
    // SAFETY: plain data; pointers null, counts zero.
    let mut r: abi::FeatureRequirements = unsafe { std::mem::zeroed() };
    r.base = abi::BaseStructure::new(abi::FEATURE_REQUIREMENTS, 2);
    // SAFETY: a structure to fill.
    if unsafe { (sl.get_feature_requirements)(feature, &mut r) } != abi::RESULT_OK {
        return "requirements not known".into();
    }
    format!(
        "OS {} (needs {}), driver {} (needs {}){}{}",
        r.os_version_detected,
        r.os_version_required,
        r.driver_version_detected,
        r.driver_version_required,
        if r.flags & abi::REQUIRES_HARDWARE_SCHEDULING != 0 { ", hardware GPU scheduling" } else { "" },
        if r.flags & abi::REQUIRES_VSYNC_OFF != 0 { ", v-sync off" } else { "" },
    )
}

fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn load(path: &Path) -> Result<Sl, String> {
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    let file = wide(path);
    // Its own folder and System32 only, never the current folder.
    // SAFETY: a terminated full path.
    let module =
        unsafe { LoadLibraryExW(file.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if module.is_null() {
        return Err(format!("{INTERPOSER} did not load ({})", std::io::Error::last_os_error()));
    }
    let find = |name: &CStr| {
        // SAFETY: a loaded module and a terminated name.
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }
            .map(|f| f as *const c_void)
            .ok_or_else(|| format!("{INTERPOSER} has no {}", name.to_string_lossy()))
    };
    macro_rules! get {
        ($name:literal, $t:ty) => {
            // SAFETY: the export of that name has the header's signature.
            unsafe { std::mem::transmute::<*const c_void, $t>(find($name)?) }
        };
    }
    // The module stays loaded for the run.
    Ok(Sl {
        init: get!(c"slInit", abi::SlInit),
        is_feature_supported: get!(c"slIsFeatureSupported", abi::SlIsFeatureSupported),
        set_tag_for_frame: get!(c"slSetTagForFrame", abi::SlSetTagForFrame),
        get_feature_requirements: get!(c"slGetFeatureRequirements", abi::SlGetFeatureRequirements),
        get_feature_version: get!(c"slGetFeatureVersion", abi::SlGetFeatureVersion),
        upgrade_interface: get!(c"slUpgradeInterface", abi::SlUpgradeInterface),
        set_constants: get!(c"slSetConstants", abi::SlSetConstants),
        get_native_interface: get!(c"slGetNativeInterface", abi::SlGetNativeInterface),
        get_feature_function: get!(c"slGetFeatureFunction", abi::SlGetFeatureFunction),
        get_new_frame_token: get!(c"slGetNewFrameToken", abi::SlGetNewFrameToken),
        set_d3d_device: get!(c"slSetD3DDevice", abi::SlSetD3DDevice),
        evaluate_feature: get!(c"slEvaluateFeature", abi::SlEvaluateFeature),
    })
}

/// Streamline's own log lines: errors and warnings in the log (each the
/// first time and then every thousandth), the rest at debug.
unsafe extern "C" fn log_message(kind: u32, message: *const c_char) {
    if message.is_null() {
        return;
    }
    // SAFETY: a terminated message for the call.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    let text = text.trim_end();
    if text.contains("was not requested by the host") {
        return;
    }
    match kind {
        abi::LOG_ERROR | abi::LOG_WARN => {
            static SEEN: Mutex<Option<std::collections::HashMap<String, u64>>> = Mutex::new(None);
            // Without its leading `[time][thread]` marks, which change.
            let key = text.rsplit(']').next().unwrap_or(text).trim().to_owned();
            let times = {
                let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
                let seen = seen.get_or_insert_with(Default::default);
                if seen.len() >= 4096 && !seen.contains_key(&key) {
                    1
                } else {
                    let n = seen.entry(key).or_insert(0);
                    *n += 1;
                    *n
                }
            };
            if times == 1 || times.is_multiple_of(1000) {
                if kind == abi::LOG_ERROR {
                    tracing::error!(target: "streamline", times, "{text}");
                } else {
                    tracing::warn!(target: "streamline", times, "{text}");
                }
            }
        }
        _ => tracing::debug!(target: "streamline", "{text}"),
    }
}

/// The host device is made: Streamline is given it, its feature functions
/// are fetched, and the graphics queue is made through its proxy of the
/// device. The native queue behind that proxy, for all the host's graphics
/// work; `None` to make the queue as before.
pub(crate) fn device_made(device: &ID3D12Device) -> Option<ID3D12CommandQueue> {
    let sl = SL.get()?;
    if MISSING.get().is_some() {
        return None;
    }
    let fail = |why: String| {
        tracing::warn!("Streamline: {why}; its frame generation is off for this run");
        let _ = MISSING.set(why);
        None
    };
    // SAFETY: the native device.
    let code = unsafe { (sl.set_d3d_device)(device.as_raw()) };
    if code != abi::RESULT_OK {
        return fail(format!("slSetD3DDevice failed: {} ({code})", abi::result_name(code)));
    }
    let function = |feature: u32, name: &CStr| -> Result<*mut c_void, String> {
        let mut f = std::ptr::null_mut();
        // SAFETY: a terminated name and an out pointer.
        let code = unsafe { (sl.get_feature_function)(feature, name.as_ptr(), &mut f) };
        if code != abi::RESULT_OK || f.is_null() {
            return Err(format!("no {} ({}, {code})", name.to_string_lossy(), abi::result_name(code)));
        }
        Ok(f)
    };
    macro_rules! f {
        ($feature:expr, $name:literal, $t:ty) => {
            // SAFETY: the function of that name has the header's signature.
            match function($feature, $name) {
                Ok(f) => unsafe { std::mem::transmute::<*mut c_void, $t>(f) },
                Err(why) => return fail(why),
            }
        };
    }
    let dlssg = if NO_FRAMES.get().is_none() {
        Some(Dlssg {
            set_options: f!(abi::FEATURE_DLSS_G, c"slDLSSGSetOptions", abi::SlDlssgSetOptions),
            get_state: f!(abi::FEATURE_DLSS_G, c"slDLSSGGetState", abi::SlDlssgGetState),
        })
    } else {
        None
    };
    let functions = Functions {
        dlssg,
        reflex_set_options: f!(abi::FEATURE_REFLEX, c"slReflexSetOptions", abi::SlReflexSetOptions),
        reflex_sleep: f!(abi::FEATURE_REFLEX, c"slReflexSleep", abi::SlReflexSleep),
        pcl_set_marker: f!(abi::FEATURE_PCL, c"slPCLSetMarker", abi::SlPclSetMarker),
    };
    let loaded_features = [(abi::FEATURE_DLSS_G, "DLSS frame generation"), (abi::FEATURE_REFLEX, "Reflex")];
    for (feature, name) in loaded_features {
        if feature == abi::FEATURE_DLSS_G && functions.dlssg.is_none() {
            continue;
        }
        let mut version = abi::FeatureVersion {
            base: abi::BaseStructure::new(abi::FEATURE_VERSION, 1),
            version_sl: abi::Version::default(),
            version_ngx: abi::Version::default(),
        };
        // SAFETY: a structure to fill.
        if unsafe { (sl.get_feature_version)(feature, &mut version) } == abi::RESULT_OK {
            tracing::info!(streamline = %version.version_sl, ngx = %version.version_ngx, "Streamline: {name} loaded");
        }
    }
    // Reflex alone needs no proxy: the queue and the swap chain stay ours.
    if functions.dlssg.is_none() {
        let _ = FUNCTIONS.set(functions);
        return None;
    }
    // The graphics queue through the device's proxy.
    let mut raw = device.as_raw();
    // SAFETY: an owned reference of ours; on success `raw` is a new proxy
    // that holds its own reference to the device.
    let code = unsafe { (sl.upgrade_interface)(&mut raw) };
    if code != abi::RESULT_OK || raw.is_null() || raw == device.as_raw() {
        return fail(format!("the device was not upgraded: {} ({code})", abi::result_name(code)));
    }
    // SAFETY: the proxy's one reference, now ours.
    let proxy_device = unsafe { ID3D12Device::from_raw(raw) };
    let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
    // SAFETY: plain queue creation through the proxy.
    let proxy_queue: ID3D12CommandQueue = match unsafe { proxy_device.CreateCommandQueue(&desc) } {
        Ok(q) => q,
        Err(e) => return fail(format!("no queue from the device's proxy ({e})")),
    };
    let mut native = std::ptr::null_mut();
    // SAFETY: a proxy queue; the native one comes back with a reference.
    let code = unsafe { (sl.get_native_interface)(proxy_queue.as_raw(), &mut native) };
    if code != abi::RESULT_OK || native.is_null() {
        return fail(format!("no native queue behind the proxy: {} ({code})", abi::result_name(code)));
    }
    // SAFETY: the reference slGetNativeInterface added.
    let native = unsafe { ID3D12CommandQueue::from_raw(native) };
    let _ = FUNCTIONS.set(functions);
    let _ = PROXIES.set(Proxies { _device: proxy_device, queue: proxy_queue });
    tracing::info!("Streamline: the host's graphics queue was made through its proxy of the device");
    Some(native)
}

/// For the swap chain: Streamline's proxy of `factory` and the queue proxy
/// to make it on (its own where there is one, [`present_queue_wanted`]);
/// `None` to make it as before.
pub(crate) fn swap_chain_factory(factory: &IDXGIFactory2) -> Option<(IDXGIFactory2, ID3D12CommandQueue)> {
    let sl = SL.get()?;
    FUNCTIONS.get()?;
    let proxies = PROXIES.get()?;
    let queue = proxies.queue.clone();
    let mut raw = factory.as_raw();
    // SAFETY: as for the device: a new proxy with its own reference.
    let code = unsafe { (sl.upgrade_interface)(&mut raw) };
    if code != abi::RESULT_OK || raw.is_null() || raw == factory.as_raw() {
        let why = format!("the DXGI factory was not upgraded: {} ({code})", abi::result_name(code));
        tracing::warn!("Streamline: {why}; its frame generation is off");
        let _ = MISSING.set(why);
        return None;
    }
    // SAFETY: the proxy's reference, now ours.
    Some((unsafe { IDXGIFactory2::from_raw(raw) }, queue))
}

/// The swap chain was made through the proxy, or could not be (`error`):
/// then it was made as before and Streamline's frame generation stays off.
pub(crate) fn swap_chain_made(proxied: bool, error: Option<&windows::core::Error>) {
    SWAP_CHAIN_PROXIED.store(proxied, Release);
    if proxied {
        tracing::info!("Streamline: the swap chain is Streamline's proxy; its frame generation can run on the host's presents");
    } else {
        let why = format!("the swap chain could not be made through the proxy ({})", error.map(|e| e.to_string()).unwrap_or_default());
        tracing::warn!("Streamline: {why}; made as before, its frame generation off");
        let _ = MISSING.set(why);
    }
}

/// Streamline's frame generation can run: loaded, the device handed over,
/// and the swap chain its proxy.
pub(crate) fn ready() -> bool {
    FUNCTIONS.get().is_some_and(|f| f.dlssg.is_some()) && SWAP_CHAIN_PROXIED.load(Acquire)
}

/// The most frames Streamline's frame generation makes to each of the
/// title's, or why it is not there. Before the swap chain is made, what the
/// start found.
pub fn offered() -> Result<u32, String> {
    if let Some(why) = MISSING.get().or_else(|| NO_FRAMES.get()) {
        return Err(why.clone());
    }
    if FUNCTIONS.get().is_none() {
        return Err("Streamline did not start".into());
    }
    Ok(MOST.load(Relaxed).max(1))
}

// Reflex, for `crate::reflex` while Streamline is in: Streamline's
// frame generation needs its sleep and markers to come through Streamline.

/// Streamline's Reflex can take the layer's sleep and markers.
pub(crate) fn reflex_ready() -> bool {
    FUNCTIONS.get().is_some()
}

fn optimize(value: &str) -> bool {
    let value = value.trim();
    value == "1" || value.eq_ignore_ascii_case("on") || value.eq_ignore_ascii_case("true")
}

/// Diagnostic opt-in, matching sl_reflex.h and recompdev/tequila 0704de8a7e (GPL-3.0).
pub(super) fn markers_to_optimize() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("LARP_SL_REFLEX_MARKERS_OPT").is_ok_and(|value| optimize(&value)))
}

/// The driver's low latency mode through Streamline: 0 off, 1 on, 2 on with
/// boost. Streamline's result.
pub(crate) fn reflex_mode(mode: u32, frame_limit_us: u32) -> i32 {
    let Some(f) = FUNCTIONS.get() else { return -1 };
    let options = abi::ReflexOptions {
        base: abi::BaseStructure::new(abi::REFLEX_OPTIONS, 1),
        mode,
        frame_limit_us,
        use_markers_to_optimize: markers_to_optimize(),
        virtual_key: 0,
        id_thread: 0,
    };
    // SAFETY: filled options.
    unsafe { (f.reflex_set_options)(&options) }
}

fn token(frame: u64) -> Option<*mut abi::FrameToken> {
    let sl = SL.get()?;
    let index = (frame as u32).max(1);
    let mut token = std::ptr::null_mut();
    // SAFETY: an out pointer and an index.
    let code = unsafe { (sl.get_new_frame_token)(&mut token, &index) };
    (code == abi::RESULT_OK && !token.is_null()).then_some(token)
}

/// Reflex's sleep before the simulation of `frame`.
pub(crate) fn reflex_sleep(frame: u64) -> i32 {
    let (Some(f), Some(token)) = (FUNCTIONS.get(), token(frame)) else { return -1 };
    // SAFETY: thread-safe per `sl_reflex.h` for a live frame token.
    unsafe { (f.reflex_sleep)(token) }
}

/// A latency marker (`NV_LATENCY_MARKER_TYPE`, the same numbers as
/// Streamline's `PCLMarker`) for `frame`.
pub(crate) fn reflex_marker(kind: u32, frame: u64) -> i32 {
    let (Some(f), Some(token)) = (FUNCTIONS.get(), token(frame)) else { return -1 };
    // SAFETY: thread-safe per `sl_pcl.h` for a live frame token.
    unsafe { (f.pcl_set_marker)(kind, token) }
}

/// What a frame gives frame generation: our copies of its depth and motion
/// vectors (in [`INPUT_STATE`]) and what its upscaler dispatch said.
#[derive(Clone, Copy)]
pub(crate) struct Frame<'a> {
    pub depth: &'a ID3D12Resource,
    pub vectors: &'a ID3D12Resource,
    pub render: [u32; 2],
    pub vectors_size: [u32; 2],
    /// FidelityFX's: multiplies the motion vectors into render pixels.
    pub vectors_scale: [f32; 2],
    /// In render pixels.
    pub jitter: [f32; 2],
    pub reset: bool,
    pub planes: [f32; 2],
    /// Vertical, radians.
    pub fov: f32,
    pub depth_inverted: bool,
    pub vectors_jittered: bool,
    /// The title's camera for this frame and how it moved since the frame
    /// before ([`Camera`]); without it, a camera at the origin that never
    /// moves (the larp-framegen build's constants).
    pub camera: Option<Camera>,
    /// The frame's colour without the interface, at the back buffer's size,
    /// in the state given; tagged where there is one.
    pub distortion: Option<(&'a ID3D12Resource, [u32; 2])>,
    pub hudless: Option<(&'a ID3D12Resource, u32)>,
}

/// The title's camera as Streamline takes it (row vectors, its layout):
/// camera space to clip space and back, without jitter; this frame's clip
/// space to the frame before's and back; the camera's place and axes in the
/// world; and its projection.
#[derive(Clone, Copy)]
pub(crate) struct Camera {
    pub view_to_clip: abi::Float4x4,
    pub clip_to_view: abi::Float4x4,
    pub clip_to_prev_clip: abi::Float4x4,
    pub prev_clip_to_clip: abi::Float4x4,
    pub position: [f32; 3],
    pub up: [f32; 3],
    pub right: [f32; 3],
    pub forward: [f32; 3],
    pub near: f32,
    pub far: f32,
    /// Vertical, radians.
    pub fov: f32,
    pub aspect: f32,
}

const IDENTITY: abi::Float4x4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// A left-handed perspective projection in Streamline's layout (row
/// vectors): depth 0 at `near` and 1 at `far`, or reversed (Darner's).
fn projection(near: f32, far: f32, fov_y: f32, aspect: f32, inverted: bool) -> abi::Float4x4 {
    // A plane that is not a number (or a near plane at infinity) gives no
    // projection.
    if far.is_nan() || !(near > 0.0 && near.is_finite() && fov_y > 0.0 && fov_y < std::f32::consts::PI && aspect > 0.0) {
        return IDENTITY;
    }
    let y = 1.0 / (fov_y * 0.5).tan();
    let x = y / aspect;
    let infinite = !far.is_finite() || far > 1e30 || far <= near;
    let (a, b) = match (infinite, inverted) {
        (false, false) => (far / (far - near), -near * far / (far - near)),
        (false, true) => (near / (near - far), far * near / (far - near)),
        (true, false) => (1.0, -near),
        (true, true) => (0.0, near),
    };
    [[x, 0.0, 0.0, 0.0], [0.0, y, 0.0, 0.0], [0.0, 0.0, a, 1.0], [0.0, 0.0, b, 0.0]]
}

/// The inverse of [`projection`]'s form.
fn unprojection(m: &abi::Float4x4) -> abi::Float4x4 {
    let (x, y, a, b) = (m[0][0], m[1][1], m[2][2], m[3][2]);
    if x == 0.0 || y == 0.0 || b == 0.0 {
        return IDENTITY;
    }
    [[1.0 / x, 0.0, 0.0, 0.0], [0.0, 1.0 / y, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0 / b], [0.0, 0.0, 1.0, -a / b]]
}

/// Whether the title's camera is given to Streamline where there is one
/// (the default); `LARP_PC_FG_CAMERA=0` gives the projection only, as
/// Darner does, camera motion left to the motion vectors. Read once.
pub(crate) fn title_camera() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("LARP_PC_FG_CAMERA").is_none_or(|v| v != "0");
        if !on {
            tracing::info!("Streamline: LARP_PC_FG_CAMERA=0: the projection only, not the title's camera");
        }
        on
    })
}

/// The frame's camera as given to Streamline: none with
/// `LARP_PC_FG_CAMERA=0`.
fn camera_of<'a>(f: &'a Frame) -> Option<&'a Camera> {
    f.camera.as_ref().filter(|_| title_camera())
}

/// The frame never reached the swap chain. Discard interpolation history,
/// keeping accepted options until Streamline accepts their replacement.
pub(super) fn missed() {
    given().interrupt();
}

fn within(size: [u32; 2], (width, height): (u64, u32)) -> bool {
    !size.contains(&0) && u64::from(size[0]) <= width && size[1] <= height
}

fn texture_size(t: &ID3D12Resource) -> (u64, u32) {
    // SAFETY: a live texture held through this call.
    let desc = unsafe { t.GetDesc() };
    (desc.Width, desc.Height)
}

// Streamline takes the extent of the active back buffer with a null resource.
fn backbuffer(size: [u32; 2]) -> abi::ResourceTag {
    abi::ResourceTag::new(std::ptr::null_mut(), abi::BUFFER_BACKBUFFER, abi::ONLY_VALID_NOW, abi::Extent::sized(size))
}

/// Whether a frame's numbers are fit to give Streamline: its jitter, motion
/// vector scale and planes are numbers (the far plane may be infinite: an
/// endless projection), and its render and motion vector sizes are not 0
/// and fit in the copies (`copies`: depth's and the motion vectors' width
/// and height).
pub(super) fn fit(jitter: [f32; 2], vectors_scale: [f32; 2], planes: [f32; 2], sizes: [[u32; 2]; 2], copies: [(u64, u32); 2]) -> bool {
    let finite = jitter.iter().chain(&vectors_scale).all(|v| v.is_finite());
    let planes = !planes.iter().any(|p| p.is_nan()) && planes[0].min(planes[1]).is_finite();
    let sizes = sizes.into_iter().zip(copies).all(|(size, copy)| within(size, copy));
    finite && planes && sizes
}

/// A frame's constants. With the title's camera ([`Frame::camera`]) its
/// matrices, place and axes, so DLSS-G knows how the camera moved between
/// the frames (what a moving object uncovers is placed by it). Without, as
/// Darner makes them: the projection made of the field of view, the aspect
/// and the depth range; camera motion only in the motion vectors, the camera
/// at the origin and clip-to-previous-clip the identity. With
/// `LARP_PC_FG_CAMERA=0` ([`title_camera`]) always the latter.
fn constants(f: &Frame) -> abi::Constants {
    let scale = |i: usize| {
        let s = if f.vectors_scale[i] == 0.0 { f.vectors_size[i] as f32 } else { f.vectors_scale[i] };
        s / f.vectors_size[i].max(1) as f32
    };
    if let Some(c) = camera_of(f) {
        return abi::Constants {
            base: abi::BaseStructure::new(abi::CONSTANTS, 2),
            camera_view_to_clip: c.view_to_clip,
            clip_to_camera_view: c.clip_to_view,
            clip_to_lens_clip: IDENTITY,
            clip_to_prev_clip: c.clip_to_prev_clip,
            prev_clip_to_clip: c.prev_clip_to_clip,
            jitter_offset: f.jitter,
            mvec_scale: [scale(0), scale(1)],
            camera_pinhole_offset: [0.0, 0.0],
            camera_pos: c.position,
            camera_up: c.up,
            camera_right: c.right,
            camera_fwd: c.forward,
            camera_near: c.near,
            camera_far: c.far,
            camera_fov: c.fov,
            camera_aspect_ratio: c.aspect,
            motion_vectors_invalid_value: 0.0,
            depth_inverted: abi::boolean(f.depth_inverted),
            camera_motion_included: abi::TRUE,
            motion_vectors_3d: abi::FALSE,
            reset: abi::boolean(f.reset),
            orthographic_projection: abi::FALSE,
            motion_vectors_dilated: abi::FALSE,
            motion_vectors_jittered: abi::boolean(f.vectors_jittered),
            min_relative_linear_depth_object_separation: 40.0,
        };
    }
    let (near, far) = (f.planes[0].min(f.planes[1]), f.planes[0].max(f.planes[1]));
    let aspect = f.render[0].max(1) as f32 / f.render[1].max(1) as f32;
    let to_clip = projection(near, far, f.fov, aspect, f.depth_inverted);
    abi::Constants {
        base: abi::BaseStructure::new(abi::CONSTANTS, 2),
        camera_view_to_clip: to_clip,
        clip_to_camera_view: unprojection(&to_clip),
        clip_to_lens_clip: IDENTITY,
        clip_to_prev_clip: IDENTITY,
        prev_clip_to_clip: IDENTITY,
        jitter_offset: f.jitter,
        mvec_scale: [scale(0), scale(1)],
        camera_pinhole_offset: [0.0, 0.0],
        camera_pos: [0.0, 0.0, 0.0],
        camera_up: [0.0, 1.0, 0.0],
        camera_right: [1.0, 0.0, 0.0],
        camera_fwd: [0.0, 0.0, 1.0],
        camera_near: near,
        camera_far: far,
        camera_fov: f.fov,
        camera_aspect_ratio: aspect,
        motion_vectors_invalid_value: 0.0,
        depth_inverted: abi::boolean(f.depth_inverted),
        camera_motion_included: abi::TRUE,
        motion_vectors_3d: abi::FALSE,
        reset: abi::boolean(f.reset),
        orthographic_projection: abi::FALSE,
        motion_vectors_dilated: abi::FALSE,
        motion_vectors_jittered: abi::boolean(f.vectors_jittered),
        min_relative_linear_depth_object_separation: 40.0,
    }
}

/// Before the host presents a title frame of `size` through Streamline's
/// swap chain: the frame's constants and tags (with `frame`, the inputs of
/// its upscaler dispatch; without, tags emptied: a menu or a load), and the
/// options for `count` frames generated to it (0 off), given when they
/// change. `number` is the frame's number in Reflex's markers. True if
/// this frame can supply camera history for the next one.
pub(crate) fn present(number: u64, frame: Option<&Frame>, size: [u32; 2], buffers: u32, count: u32) -> bool {
    if !ready() {
        return false;
    }
    let (Some(sl), Some(functions)) = (SL.get(), FUNCTIONS.get().and_then(|f| f.dlssg)) else { return false };
    let frame_token = (number != 0).then(|| token(number)).flatten();
    let mut given = given();
    if given.hold_off() {
        return false;
    }
    // A missing token prevents tagging. Off takes only the viewport and
    // must still be submitted, including retries after a refusal.
    if frame_token.is_none() && number != 0 {
        once!(warn, number, "Streamline: no frame token, requesting generation Off");
    }
    let viewport = abi::ViewportHandle::new(VIEWPORT);
    let frame = frame.filter(|f| {
        let copies = [f.depth, f.vectors].map(texture_size);
        let fit = fit(f.jitter, f.vectors_scale, f.planes, [f.render, f.vectors_size], copies)
            && f.hudless.is_none_or(|(t, _)| within(size, texture_size(t)))
            && f.distortion.is_none_or(|(t, extent)| within(extent, texture_size(t)));
        if !fit {
            once!(
                warn,
                render = ?f.render,
                motion_vectors = ?f.vectors_size,
                copies = ?copies,
                jitter = ?f.jitter,
                mvec_scale = ?f.vectors_scale,
                planes = ?f.planes,
                "Streamline: a frame not tagged: its numbers are not finite or its sizes do not fit the copies (the first is logged)"
            );
        }
        fit
    });
    let mut options = abi::DlssgOptions::new(abi::DLSSG_ON);
    options.flags = abi::DLSSG_RETAIN_RESOURCES_WHEN_OFF;
    options.on_error_callback = Some(present_error);
    if !size.contains(&0) {
        options.num_back_buffers = buffers;
        options.color_width = size[0];
        options.color_height = size[1];
    }
    let mut said = 1;
    let mut low_memory = false;
    let inputs = given.prepare(frame.zip(frame_token), size, count, || {
        let mut state = abi::DlssgState::default();
        // SAFETY: a structure to fill and complete options for this viewport.
        let code = unsafe { (functions.get_state)(&viewport, &mut state, &options) };
        let most = if fine(code) { state.num_frames_to_generate_max } else { 0 };
        low_memory = code == abi::RESULT_WARN_OUT_OF_VRAM;
        said = reported(code, most);
        record_limit(&MOST, most_of(most), 0);
        if fine(code) { state.min_width_or_height } else { 0 }
    });
    let tagged = match inputs {
        Some((f, token)) => {
            let sizes = [f.render, f.vectors_size, size];
            let mut constants = constants(f);
            // Other sizes than the last tagged frame's: start anew.
            if given.sizes != Some(sizes) {
                constants.reset = abi::TRUE;
            }
            // SAFETY: constants for this frame and viewport.
            let code = unsafe { (sl.set_constants)(&constants, token, &viewport) };
            if code != abi::RESULT_OK {
                once!(warn, "Streamline frame generation: slSetConstants: {} ({code})", abi::result_name(code));
            }
            let mut depth = abi::Resource::texture(f.depth.as_raw(), INPUT_STATE);
            let mut vectors = abi::Resource::texture(f.vectors.as_raw(), INPUT_STATE);
            // The colour without the interface where there is one; else the
            // tag emptied, so none of an earlier frame's is taken.
            let mut hudless = f.hudless.map(|(t, state)| abi::Resource::texture(t.as_raw(), state));
            let hudless_tag = match hudless.as_mut() {
                Some(r) => abi::ResourceTag::new(r, abi::BUFFER_HUDLESS_COLOR, abi::VALID_UNTIL_PRESENT, abi::Extent::sized(size)),
                None => abi::ResourceTag::new(std::ptr::null_mut(), abi::BUFFER_HUDLESS_COLOR, abi::VALID_UNTIL_PRESENT, abi::Extent::sized(size)),
            };
            let mut distortion = f.distortion.map(|(t, _)| abi::Resource::texture(t.as_raw(), INPUT_STATE));
            let field = distortion.as_mut().map_or(std::ptr::null_mut(), std::ptr::from_mut);
            let extent = f.distortion.map_or(size, |(_, extent)| extent);
            let tags = [
                abi::ResourceTag::new(&mut depth, abi::BUFFER_DEPTH, abi::VALID_UNTIL_PRESENT, abi::Extent::sized(f.render)),
                abi::ResourceTag::new(&mut vectors, abi::BUFFER_MOTION_VECTORS, abi::VALID_UNTIL_PRESENT, abi::Extent::sized(f.vectors_size)),
                hudless_tag,
                backbuffer(size),
                abi::ResourceTag::new(field, abi::BUFFER_DISTORTION, abi::VALID_UNTIL_PRESENT, abi::Extent::sized(extent)),
            ];
            // Clear a previous field exactly once before presenting an unwarped frame.
            let tags = &tags[..if given.field || distortion.is_some() { 5 } else { 4 }];
            // SAFETY: tags of live textures in the state they are in at the
            // present, which follows the lists that wrote them on the queue.
            let tagged = unsafe { (sl.set_tag_for_frame)(token, &viewport, tags.as_ptr(), tags.len() as u32, std::ptr::null_mut()) };
            given.tags = true;
            if tagged == abi::RESULT_OK {
                given.field = distortion.is_some();
            } else {
                if distortion.is_some() {
                    given.field = true;
                    super::framewarp::refused();
                }
                once!(warn, "Streamline frame generation: slSetTagForFrame: {} ({tagged})", abi::result_name(tagged));
            }
            once!(
                info,
                render = ?f.render,
                motion_vectors = ?f.vectors_size,
                picture = ?size,
                near = constants.camera_near,
                far = constants.camera_far,
                fov = constants.camera_fov,
                depth_inverted = f.depth_inverted,
                jitter = ?constants.jitter_offset,
                mvec_scale = ?constants.mvec_scale,
                camera = camera_of(f).is_some(),
                hudless = f.hudless.is_some(),
                "Streamline frame generation: the first frame with depth and motion vectors tagged"
            );
            // Said once each, when the title's camera or the colour without
            // the interface comes or goes.
            static HAD: AtomicU32 = AtomicU32::new(u32::MAX);
            let has = u32::from(camera_of(f).is_some()) | (u32::from(f.hudless.is_some()) << 1);
            if HAD.swap(has, Relaxed) != has {
                tracing::info!(
                    camera = camera_of(f).is_some(),
                    hudless = f.hudless.is_some(),
                    "Streamline: the title's camera (else a still one at the origin) and the colour without the interface, as given now"
                );
            }
            let done = code == abi::RESULT_OK && tagged == abi::RESULT_OK;
            if done {
                given.sizes = Some(sizes);
            }
            done
        }
        None => false,
    };
    if !tagged && !size.contains(&0) && let Some(token) = given.release_token(number, frame_token, token) {
        // Release any previously tagged inputs, including a field whose submission failed.
        let tags = [abi::BUFFER_DEPTH, abi::BUFFER_MOTION_VECTORS, abi::BUFFER_HUDLESS_COLOR, abi::BUFFER_BACKBUFFER, abi::BUFFER_DISTORTION]
            .map(|kind| abi::ResourceTag::new(std::ptr::null_mut(), kind, abi::ONLY_VALID_NOW, abi::Extent::sized([0, 0])));
        let count = if given.field { 5 } else { 4 };
        // SAFETY: null resource tags clear references. No resource is sampled.
        if unsafe { (sl.set_tag_for_frame)(token, &viewport, tags.as_ptr(), count, std::ptr::null_mut()) } == abi::RESULT_OK {
            given.tags = false;
            given.field = false;
        }
    }
    if let Some(wanted) = given.options(tagged, count, said, &mut options) {
        let on = wanted != 0;
        // SAFETY: filled options for the viewport, on the presenting thread.
        let mut code = unsafe { (functions.set_options)(&viewport, &options) };
        // A count the driver refuses although the Unlocker is loaded: its own most, for the rest of the run.
        if on && UNLOCKED.load(Relaxed) && code != abi::RESULT_OK && code != abi::RESULT_WARN_OUT_OF_VRAM && options.num_frames_to_generate > said {
            tracing::warn!(asked = options.num_frames_to_generate, said, "Streamline frame generation: the unlocked count was refused");
            UNLOCKED.store(false, Relaxed);
            MOST.store(most_of(said), Relaxed);
            options.num_frames_to_generate = said;
            // SAFETY: as above.
            code = unsafe { (functions.set_options)(&viewport, &options) };
        }
        let applied = if on { options.num_frames_to_generate } else { 0 };
        tracing::info!(
            on,
            requested = wanted,
            generated_each = applied,
            code,
            result = abi::result_name(code),
            "Streamline frame generation options submitted"
        );
        // Keep the actual set_options result in the log. An earlier
        // warning on the probe still rules out speculative increases.
        let outcome = if low_memory && code == abi::RESULT_OK { abi::RESULT_WARN_OUT_OF_VRAM } else { code };
        if given.accepted(wanted, applied, outcome) && !on {
            SHOWN.store(0, Relaxed);
        }
    }
    if !given.on() {
        given.sizes = None;
    }
    tagged && given.on()
}

unsafe extern "C" fn present_error(error: *const i32) {
    // SAFETY: the error for the call.
    let code = unsafe { error.as_ref() }.copied().unwrap_or(0);
    once!(warn, hresult = format_args!("{:#x}", code as u32), "Streamline frame generation: a present failed");
}

fn displayed(succeeded: bool, code: i32, status: u32, reported: u32) -> u32 {
    if succeeded && fine(code) && status == 0 { reported } else { 0 }
}

/// After the host's present through Streamline's swap chain: what the
/// driver showed for it, and a change of its status, for the log.
pub(crate) fn presented(succeeded: bool) {
    if !ready() {
        return;
    }
    let watching = {
        let mut given = given();
        given.finish_present(succeeded);
        if !given.on() {
            return;
        }
        given.raise == Raise::Watch
    };
    let Some(functions) = FUNCTIONS.get().and_then(|f| f.dlssg) else { return };
    let mut state = abi::DlssgState::default();
    let viewport = abi::ViewportHandle::new(VIEWPORT);
    // SAFETY: a structure to fill, no options.
    let code = unsafe { (functions.get_state)(&viewport, &mut state, std::ptr::null()) };
    // A failed present or an invalid sample cannot inherit the previous
    // multiplier, even when the last options are still accepted.
    let shown = displayed(succeeded, code, state.status, state.num_frames_actually_presented);
    SHOWN.store(shown, Relaxed);
    if !fine(code) {
        return;
    }
    if code == abi::RESULT_WARN_OUT_OF_VRAM {
        once!(info, "Streamline: it says that the card's memory is full; frame generation goes on");
    }
    if shown > 0 {
        PRESENTS_ON.fetch_add(1, Relaxed);
        SHOWN_ALL.fetch_add(u64::from(shown), Relaxed);
    }
    record_limit(&MOST, most_of(state.num_frames_to_generate_max), shown);
    {
        let mut given = given();
        given.remember_minimum(state.min_width_or_height);
        if watching {
            given.observe(most_of(state.num_frames_to_generate_max), code, shown);
        }
    }
    let before = STATUS.swap(state.status, Relaxed);
    if state.status != before {
        tracing::warn!(
            status = format_args!("{:#x}", state.status),
            "Streamline frame generation: status changed (0 fine, 1 picture too small, 2 Reflex not seen, 4 HDR format, \
             8 constants not valid, 16 back buffer index not asked)"
        );
    }
}

/// Ask Streamline to stop generation before the swap chain buffers change.
/// If accepted, show the first frame without interpolation. If refused,
/// refresh the options at present even when the requested count is unchanged.
pub(crate) fn resizing() {
    // The next tagged frame starts anew.
    MOST.store(0, Relaxed);
    if !ready() {
        return;
    }
    let Some(functions) = FUNCTIONS.get().and_then(|f| f.dlssg) else { return };
    let mut given = given();
    given.before_resize();
    if given.on() {
        let options = abi::DlssgOptions::new(abi::DLSSG_OFF);
        let viewport = abi::ViewportHandle::new(VIEWPORT);
        // SAFETY: filled options.
        let code = unsafe { (functions.set_options)(&viewport, &options) };
        if given.resized(code) {
            SHOWN.store(0, Relaxed);
        } else {
            once!(warn, "Streamline frame generation: resize could not switch it off: {} ({code})", abi::result_name(code));
        }
    }
}

/// Totals including the base frame, as reported to the settings panel.
/// Zero means no limit or output sample yet, or Off for the accepted options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Generation {
    pub(crate) limit: u32,
    pub(crate) accepted: u32,
    pub(crate) shown: u32,
}

impl Generation {
    fn of(limit: u32, applied: u32, shown: u32) -> Self {
        let total = |extra: u32| if extra == 0 { 0 } else { extra.saturating_add(1) };
        Self { limit: total(limit), accepted: total(applied), shown: if applied == 0 { 0 } else { shown } }
    }
}

/// Read the accepted options on the presenting thread after the status query.
pub(super) fn generation() -> Generation {
    Generation::of(MOST.load(Relaxed), generating(), shown_each())
}

/// Frames the driver showed for the title's last presented one (its own and
/// the generated), 0 while Streamline's frame generation is off.
pub fn shown_each() -> u32 {
    SHOWN.load(Relaxed)
}

/// So many frames the window shows for one of the engine's, by what the driver said in about the last second; nothing while none are generated.
/// (For one caller, who comes several times a second.)
#[cfg(test)]
pub(crate) fn shown_for_one() -> Option<f32> {
    static SEEN: Mutex<VecDeque<(Instant, u64, u64)>> = Mutex::new(VecDeque::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if generating() == 0 {
        seen.clear();
        return None;
    }
    let now = (Instant::now(), PRESENTS_ON.load(Relaxed), SHOWN_ALL.load(Relaxed));
    seen.push_back(now);
    while seen.len() > 2 && now.0 - seen[1].0 >= Duration::from_secs(1) {
        seen.pop_front();
    }
    let (_, ours, all) = seen[0];
    let of = now.1.checked_sub(ours).filter(|&n| n > 0)?;
    Some(now.2.saturating_sub(all) as f32 / of as f32)
}

/// Even with the setting switched Off, finish a pending resize at present.
pub(crate) fn needs_off() -> bool {
    let mut given = given();
    // Cancel a pending lower trial even when no On request has succeeded.
    given.needs(0) || given.resize == Resize::HoldOff || given.tags
}

/// The request that led to the current options and the extras accepted for it.
pub(super) fn generation_options() -> (u32, u32) {
    let given = given();
    (given.requested, given.applied)
}

/// Extra frames in the last accepted options (0 off). See [`shown_each`] for actual output.
pub(crate) fn generating() -> u32 {
    given().applied
}

/// `Ok`: the file has a valid signature.
#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

fn verify_signature(path: &std::path::Path) -> Result<(), String> {
    verify(path, None)
}

/// [`verify_signature`], and that the certificate `path` is signed with is
/// issued to `signer` (its subject's simple display name, the name Windows
/// shows under Digital Signatures): a valid signature of anyone else's is
/// refused.
pub(super) fn verify_signed_by(path: &std::path::Path, signer: &str) -> Result<(), String> {
    verify(path, Some(signer))
}

fn verify(path: &std::path::Path, signer: Option<&str>) -> Result<(), String> {
    #[repr(C)]
    struct FileInfo {
        size: u32,
        path: *const u16,
        file: *mut c_void,
        subject: *const Guid,
    }
    #[repr(C)]
    struct TrustData {
        size: u32,
        policy_callback_data: *mut c_void,
        sip_client_data: *mut c_void,
        ui_choice: u32,
        revocation_checks: u32,
        union_choice: u32,
        file: *mut FileInfo,
        state_action: u32,
        state_data: *mut c_void,
        url_reference: *const u16,
        provider_flags: u32,
        ui_context: u32,
        signature_settings: *mut c_void,
    }
    /// The start of `CRYPT_PROVIDER_CERT` (`wintrust.h`): what is read of it.
    #[repr(C)]
    struct ProviderCert {
        size: u32,
        cert: *const c_void,
    }
    #[link(name = "wintrust")]
    unsafe extern "system" {
        fn WinVerifyTrust(window: *mut c_void, action: *const Guid, data: *mut TrustData) -> i32;
        fn WTHelperProvDataFromStateData(state: *mut c_void) -> *mut c_void;
        fn WTHelperGetProvSignerFromChain(
            provider: *mut c_void,
            signer: u32,
            counter_signer: i32,
            counter: u32,
        ) -> *mut c_void;
        fn WTHelperGetProvCertFromChain(signer: *mut c_void, cert: u32) -> *mut ProviderCert;
    }
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CertGetNameStringW(
            cert: *const c_void,
            kind: u32,
            flags: u32,
            kind_parameter: *const c_void,
            name: *mut u16,
            length: u32,
        ) -> u32;
    }
    /// `CERT_NAME_SIMPLE_DISPLAY_TYPE`.
    const SIMPLE_DISPLAY: u32 = 4;
    const GENERIC_VERIFY_V2: Guid = Guid(0x00aac56b, 0xcd44, 0x11d0, [0x8c, 0xc2, 0x00, 0xc0, 0x4f, 0xc2, 0x95, 0xee]);
    let name = wide(path);
    let mut file = FileInfo { size: size_of::<FileInfo>() as u32, path: name.as_ptr(), file: std::ptr::null_mut(), subject: std::ptr::null() };
    let mut data = TrustData {
        size: size_of::<TrustData>() as u32,
        policy_callback_data: std::ptr::null_mut(),
        sip_client_data: std::ptr::null_mut(),
        ui_choice: 2,        // WTD_UI_NONE
        revocation_checks: 0, // WTD_REVOKE_NONE
        union_choice: 1,     // WTD_CHOICE_FILE
        file: &mut file,
        state_action: 1, // WTD_STATEACTION_VERIFY
        state_data: std::ptr::null_mut(),
        url_reference: std::ptr::null(),
        // NR verification must stay offline, including chain retrieval.
        // Preserve Streamline's existing policy for its own components.
        provider_flags: if signer.is_some() { 0x1010 } else { 0x10 }, // WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE
        ui_context: 0,
        signature_settings: std::ptr::null_mut(),
    };
    // SAFETY: structures of the layouts `wintrust.h` gives, alive for the
    // calls; the signer's certificate is read from the verification's
    // state while it is open (the first certificate of the first signer's
    // chain is the one it signed with), and the state is closed again.
    let (status, signed_by) = unsafe {
        let status = WinVerifyTrust(std::ptr::null_mut(), &GENERIC_VERIFY_V2, &mut data);
        let signed_by = if status == 0 && signer.is_some() {
            let provider = WTHelperProvDataFromStateData(data.state_data);
            let first = if provider.is_null() {
                std::ptr::null_mut()
            } else {
                WTHelperGetProvSignerFromChain(provider, 0, 0, 0)
            };
            let cert = if first.is_null() {
                std::ptr::null_mut()
            } else {
                WTHelperGetProvCertFromChain(first, 0)
            };
            if cert.is_null() || (*cert).cert.is_null() {
                None
            } else {
                let mut name = [0u16; 256];
                let length = CertGetNameStringW(
                    (*cert).cert,
                    SIMPLE_DISPLAY,
                    0,
                    std::ptr::null(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                );
                // The count includes the terminating null; 1 is no name.
                (length > 1).then(|| String::from_utf16_lossy(&name[..length as usize - 1]))
            }
        } else {
            None
        };
        data.state_action = 2; // WTD_STATEACTION_CLOSE
        WinVerifyTrust(std::ptr::null_mut(), &GENERIC_VERIFY_V2, &mut data);
        (status, signed_by)
    };
    if status != 0 {
        return Err(format!("{} is not validly signed (WinVerifyTrust {:#010x})", path.display(), status as u32));
    }
    match (signer, signed_by) {
        (None, _) => Ok(()),
        (Some(wanted), Some(name)) if name == wanted => Ok(()),
        (Some(wanted), Some(name)) => {
            Err(format!("{} is signed by {name}, not {wanted}", path.display()))
        }
        (Some(wanted), None) => Err(format!(
            "{}: who signed it could not be read (wanted {wanted})",
            path.display()
        )),
    }
}

/// What the log says of it now and then; nothing: it is not in use.
pub(crate) fn line() -> Option<String> {
    FUNCTIONS.get()?.dlssg?;
    let (ours, all) = (PRESENTS_ON.load(Relaxed), SHOWN_ALL.load(Relaxed));
    Some(format!(
        "frame generation: {ours} of the engine's frames became {all} shown ({:.2} for one); the driver's status {:#x}; {} extra per frame in the last accepted options",
        all as f64 / ours.max(1) as f64,
        STATUS.load(Relaxed),
        generating(),
    ))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn int8_reports_startup_failures_and_accepts_upscaling_alone() {
        use std::fs;
        let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("native-int8-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dll = root.join("dlssg_sm86.dll");
        let ini = root.join("dlssg_sm86.ini");
        let backend = root.join("dlssg_sm86/backend/sm86_backend.dll");
        fs::write(&dll, b"fixture").unwrap();
        let rejected = || load_int8(&root, "M-INT8", "Mixed", true, |_| panic!("not ready")).unwrap_err();
        assert!(rejected().contains("missing"));
        fs::create_dir_all(backend.parent().unwrap()).unwrap();
        fs::write(backend, b"fixture").unwrap();
        fs::create_dir(&ini).unwrap();
        assert!(rejected().contains("write"));
        fs::remove_dir(&ini).unwrap();
        for generation in [false, true] {
            let start = |ok| load_int8(&root, "M-INT8", "Mixed", generation, |path| {
                assert_eq!(path, dll);
                ok
            });
            assert!(start(false).unwrap_err().contains("load"));
            assert!(start(true).is_ok());
            assert_eq!(fs::read_to_string(&ini).unwrap(), dlss_int8_ini("M-INT8", "Mixed", generation));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn desktop_hook_uses_the_effective_native_rate_and_provider() {
        for minimum in [None, Some("2"), Some("3"), Some("4")] {
            for extras in 0..=5 {
                for dlss in [false, true] {
                    let active = desktop_mfg(minimum, dlss, extras);
                    let rate = extras + 1;
                    assert_eq!(active, dlss && ((minimum == Some("2") && rate >= 2) || (minimum == Some("3") && rate >= 3)));
                    // Ada can also have INT8 upscaling selected. Only one
                    // package can load, and 2x does not need an unlocker.
                    assert_eq!(providers(active, true, false), [active, !active]);
                }
            }
        }
    }

    #[test]
    fn frame_generation_reports_the_support_check_result() {
        use crate::render::Unavailable::*;
        for (code, why) in [(2, UpdateDriver), (3, UpdateWindows), (4, Scheduling), (6, Unsupported), (7, Unsupported), (32, Unsupported), (-1, InitFailed)] {
            assert_eq!(failure(code), why);
        }
    }

    #[test]
    fn a_low_startup_report_is_provisional_until_generation_starts() {
        let limit = AtomicU32::new(0);
        record_limit(&limit, 1, 0);
        record_limit(&limit, 1, 1);
        assert_eq!(limit.load(Relaxed), 0);
        record_limit(&limit, 3, 1);
        record_limit(&limit, 1, 2);
        assert_eq!(limit.load(Relaxed), 3);
        limit.store(0, Relaxed);
        record_limit(&limit, 1, 2);
        assert_eq!(limit.load(Relaxed), 1);
    }

    #[test]
    fn generation_reports_totals_without_guessing_the_limit_or_output() {
        assert_eq!(Generation::of(0, 0, 3), Generation { limit: 0, accepted: 0, shown: 0 });
        assert_eq!(Generation::of(0, 1, 0), Generation { limit: 0, accepted: 2, shown: 0 });
        assert_eq!(Generation::of(3, 1, 1), Generation { limit: 4, accepted: 2, shown: 1 });
        assert_eq!(Generation::of(1, 3, 4), Generation { limit: 2, accepted: 4, shown: 4 });
        assert_eq!(Generation::of(5, 3, 4), Generation { limit: 6, accepted: 4, shown: 4 });
    }

    #[test]
    fn five_and_six_require_the_corresponding_driver_capacity() {
        assert_eq!(requested_extras(None), 0);
        assert_eq!(requested_extras(Some(6.0)), 5);
        for requested in 0..=5 {
            assert_eq!(requested_extras(Some(f64::from(requested))), requested);
            for driver in 0..=7 {
                for (unlock, helper) in [(false, false), (true, true), (false, true)] {
                    let limit = limit_for(driver, unlock, helper);
                    let next = Given::OFF.proposal(requested, limit);
                    let expected = if unlock { 3 } else if helper { driver.min(3) } else { driver.min(5) };
                    assert_eq!(next, requested.min(expected));
                }
            }
        }
        assert_eq!(limit_for(u32::MAX, false, false), 5);
        assert_eq!(Generation::of(5, 5, 6), Generation { limit: 6, accepted: 6, shown: 6 });
        assert_eq!(Generation::of(5, 4, 1), Generation { limit: 6, accepted: 5, shown: 1 });
    }

    #[test]
    fn six_can_ramp_after_a_probe_and_back_off_without_retrying_a_refusal() {
        let mut g = Given::OFF;
        assert!(g.accepted(5, 1, abi::RESULT_OK));
        g.observe(limit_for(5, false, false), abi::RESULT_OK, 2);
        assert!(g.raise == Raise::Try(5));
        assert!(!g.accepted(5, 5, abi::RESULT_FEATURE_NOT_SUPPORTED));
        assert!(g.raise == Raise::Watch);
        g.observe(5, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::Try(4));
        assert_eq!(g.applied, 1);
        assert!(g.accepted(5, 4, abi::RESULT_OK));
        g.observe(5, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::None);
        assert_eq!(g.applied, 4);
        assert!(g.needs(0));
        assert!(g.accepted(0, 0, abi::RESULT_OK));
        assert!(!g.on());
        assert!(g.accepted(5, 3, abi::RESULT_WARN_OUT_OF_VRAM));
        g.observe(5, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::None);
    }

    #[test]
    fn rejected_increase_waits_for_a_new_limit_and_never_repeats_the_refusal() {
        let mut g = Given::OFF;
        assert!(g.accepted(5, 1, abi::RESULT_OK));
        g.observe(5, abi::RESULT_OK, 2);
        assert!(!g.accepted(5, 5, abi::RESULT_INVALID_PARAMETER));
        assert!(g.raise == Raise::Watch);
        for (most, code, shown) in [(5, -1, 6), (5, abi::RESULT_OK, 0), (5, abi::RESULT_OK, 1), (1, abi::RESULT_OK, 2)] {
            g.observe(most, code, shown);
            assert!(g.raise == Raise::Watch);
        }
        g.observe(3, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::Try(3));
        assert!(!g.accepted(5, 3, abi::RESULT_FEATURE_NOT_SUPPORTED));
        g.observe(5, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::Try(2));
    }

    #[test]
    fn a_memory_warning_stops_both_new_and_retried_increases() {
        for retry in [false, true] {
            let mut g = Given::OFF;
            assert!(g.accepted(5, 1, abi::RESULT_OK));
            if retry {
                g.observe(5, abi::RESULT_OK, 2);
                assert!(!g.accepted(5, 5, abi::RESULT_INVALID_PARAMETER));
            }
            g.observe(5, abi::RESULT_WARN_OUT_OF_VRAM, 2);
            g.observe(5, abi::RESULT_OK, 2);
            assert!(g.raise == Raise::None);
            assert_eq!(g.applied, 1);
        }
    }

    #[test]
    fn resuming_a_limited_request_requires_a_new_sample() {
        let mut g = Given::OFF;
        assert!(g.accepted(3, 1, abi::RESULT_OK));
        g.observe(3, abi::RESULT_OK, 2);
        assert!(g.needs(0));
        assert!(!g.accepted(0, 0, -1));
        g.observe(3, abi::RESULT_OK, 2);
        assert!(!g.needs(3));
        assert!(g.raise == Raise::Watch);
        g.observe(3, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::Try(3));
        g.pause_raise();
        g.observe(3, abi::RESULT_OK, 2);
        assert!(!g.needs(3));
        g.observe(1, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::Watch);
        g.observe(2, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::Try(2));
    }

    #[test]
    fn only_a_probe_limited_setting_can_follow_a_higher_live_limit() {
        let mut g = Given::OFF;
        assert!(g.accepted(3, 1, abi::RESULT_OK));
        g.observe(1, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::Watch);
        g.observe(3, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::Try(3));
        assert!(!g.accepted(3, 3, abi::RESULT_INVALID_PARAMETER));
        assert_eq!(g.applied, 1);
        assert!(g.raise == Raise::Watch);
        g.observe(3, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::Try(2));
        assert!(g.accepted(3, 2, abi::RESULT_OK));
        g.observe(3, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::None);
        assert_eq!(g.applied, 2);

        assert!(g.accepted(0, 0, abi::RESULT_OK));
        assert!(g.accepted(3, 1, abi::RESULT_WARN_OUT_OF_VRAM));
        g.observe(3, abi::RESULT_OK, 2);
        assert!(g.raise == Raise::None);
    }

    #[test]
    fn lower_the_count_only_on_explicit_refusal() {
        let mut given = Given::OFF;
        assert!(given.needs(3));
        assert_eq!(given.proposal(3, 3), 3);
        assert!(!given.accepted(3, 3, -1));
        assert_eq!(given.proposal(3, 3), 3);
        assert!(!given.accepted(3, 3, abi::RESULT_INVALID_PARAMETER));
        assert!(given.needs(3));
        assert_eq!(given.proposal(3, 3), 2);
        assert_eq!(given.proposal(3, 1), 1);
        assert!(!given.on());
        assert!(!given.accepted(3, 2, abi::RESULT_FEATURE_NOT_SUPPORTED));
        assert!(given.needs(3));
        assert_eq!(given.proposal(3, 3), 1);
        assert!(given.accepted(3, 1, abi::RESULT_OK));
        assert!(!given.needs(3));
        assert_eq!(given.applied, 1);
        assert!(given.needs(0));
        assert!(!given.accepted(0, 0, abi::RESULT_INVALID_PARAMETER));
        assert!(given.on() && given.needs(0));
        assert!(given.accepted(0, 0, abi::RESULT_OK));
        assert!(!given.on());
        assert!(given.needs(3));
        assert_eq!(given.proposal(3, 3), 3);
        assert!(!given.accepted(3, 3, abi::RESULT_INVALID_PARAMETER));
        assert!(!given.needs(0));
        assert!(given.needs(3));
        assert_eq!(given.proposal(3, 3), 3);
    }

    #[test]
    fn applied_count_survives_rejection_and_cap_changes() {
        let mut given = Given::OFF;
        assert!(given.accepted(3, 1, abi::RESULT_OK));
        assert_eq!(given.applied, 1);
        assert!(!given.needs(3));
        assert!(given.needs(2));
        assert!(!given.accepted(2, 2, -1));
        assert_eq!(given.applied, 1);
        assert!(!given.needs(3));
        assert!(!given.resized(-1));
        assert!(given.needs(3));
        assert_eq!(given.applied, 1);
        assert!(given.accepted(3, 2, abi::RESULT_WARN_OUT_OF_VRAM));
        assert_eq!(given.applied, 2);
        assert!(!given.needs(3));
        assert!(given.resized(abi::RESULT_OK));
        assert_eq!(given.applied, 0);
    }

    #[test]
    fn only_an_accepted_resize_holds_off_one_present() {
        for code in [abi::RESULT_OK, abi::RESULT_WARN_OUT_OF_VRAM, -1] {
            for next in 0..=3 {
                let mut given = Given::OFF;
                assert!(!given.hold_off());
                assert!(given.accepted(3, 2, abi::RESULT_OK));
                let disabled = code != -1;
                assert_eq!(given.resized(code), disabled);
                assert_eq!(given.hold_off(), disabled);
                given.finish_present(false);
                given.interrupt();
                assert_eq!(given.hold_off(), disabled);
                given.finish_present(true);
                assert!(!given.hold_off());
                assert_eq!(given.applied, if disabled { 0 } else { 2 });
                assert_eq!(given.needs(next), !disabled || next != 0);
                assert!(given.accepted(next, next, abi::RESULT_OK));
                assert!(!given.needs(next));
            }
        }
    }

    #[test]
    fn rejected_resize_preserves_the_last_accepted_options_until_present() {
        for count in 1..=3 {
            for next in 0..=3 {
                let mut given = Given::OFF;
                assert!(given.accepted(count, count, abi::RESULT_OK));
                assert!(!given.needs(count));
                assert!(!given.resized(-1));
                assert!(given.on() && given.applied == count);
                assert!(given.needs(next));
                assert!(!given.accepted(next, next, -1));
                assert!(given.needs(next));
                assert!(given.on() && given.applied == count);
                assert!(given.accepted(next, next, abi::RESULT_OK));
                assert!(!given.needs(next));
                assert_eq!((given.on(), given.applied), (next != 0, next));
                assert!(given.resized(abi::RESULT_WARN_OUT_OF_VRAM));
                assert!(!given.needs(0) && !given.on());
            }
        }
    }

    #[test]
    fn auto_skips_sleep_only_for_a_generating_helper_without_a_reflex_limit() {
        for input in ["", " auto ", "AUTO", "unknown"] {
            let sleep = Sleep::parse(input);
            assert!(sleep.enabled(false, false, || 1));
            assert!(sleep.enabled(false, true, || 0));
            assert!(!sleep.enabled(false, true, || 1));
            assert!(sleep.enabled(true, true, || 5));
        }
        for input in ["1", "ON", " true ", "always"] {
            assert!(Sleep::parse(input).enabled(false, true, || 1));
        }
        for input in ["0", " off ", "False"] {
            assert!(!Sleep::parse(input).enabled(false, false, || 0));
            assert!(!Sleep::parse(input).enabled(true, true, || 1));
        }
    }

    #[test]
    fn marker_optimization_is_diagnostic_only() {
        for value in ["", "0", "false", "always", "yes", "2"] { assert!(!optimize(value)); }
        for value in ["1", " on ", "TRUE", "On"] { assert!(optimize(value)); }
    }

    #[test]
    fn xess_allows_only_reflex_and_markers_without_nvidia_proxies() {
        let (features, flags) = requested_features(true);
        assert_eq!(features, [abi::FEATURE_REFLEX, abi::FEATURE_PCL]);
        assert_ne!(flags & abi::USE_MANUAL_HOOKING, 0);
        assert_eq!(flags & (abi::USE_DXGI_FACTORY_PROXY | abi::USE_FRAME_BASED_RESOURCE_TAGGING), 0);
        let (normal, normal_flags) = requested_features(false);
        assert_eq!(normal, [abi::FEATURE_DLSS_G, abi::FEATURE_REFLEX, abi::FEATURE_PCL]);
        assert_eq!(normal_flags, flags | abi::USE_DXGI_FACTORY_PROXY | abi::USE_FRAME_BASED_RESOURCE_TAGGING);
    }

    #[test]
    fn reflex_outlives_a_refusal_of_frame_generation() {
        let refused = || Err("refused".to_owned());
        assert_eq!(frames_refused(Ok(()), refused()), Ok(Some("refused".to_owned())));
        assert_eq!(frames_refused(Ok(()), Ok(())), Ok(None));
        assert_eq!(frames_refused(refused(), Ok(())), Err("refused".to_owned()));
    }

    #[test]
    fn only_a_valid_present_can_publish_generated_output() {
        for code in [abi::RESULT_OK, abi::RESULT_WARN_OUT_OF_VRAM] {
            for n in 1..=6 {
                assert_eq!(displayed(true, code, 0, n), n);
                assert_eq!(displayed(false, code, 0, n), 0);
                assert_eq!(displayed(true, code, 1, n), 0);
                assert_eq!(displayed(true, abi::RESULT_INVALID_PARAMETER, 0, n), 0);
            }
        }
    }

    #[test]
    fn a_full_card_takes_no_generated_frames_away() {
        assert_eq!([abi::RESULT_OK, abi::RESULT_WARN_OUT_OF_VRAM].map(|code| reported(code, 3)), [3, 3]);
        assert_eq!([abi::RESULT_OK, abi::RESULT_WARN_OUT_OF_VRAM].map(|code| reported(code, 0)), [1, 1]);
        assert_eq!([1, abi::RESULT_FEATURE_NOT_SUPPORTED, -1].map(|code| (fine(code), reported(code, 3))), [(false, 1); 3]);
    }

    #[test]
    fn reflex_stays_on_while_frames_are_generated() {
        let mut g = Given::OFF;
        assert_eq!(mode_with(0, 0, || g.applied), 0);
        assert_eq!(mode_with(0, 2, || unreachable!()), 1);
        assert!(g.accepted(2, 2, abi::RESULT_OK));
        assert_eq!(mode_with(1, 2, || unreachable!()), 1);
        assert_eq!(mode_with(2, 2, || unreachable!()), 2);
        // Disabled or switched providers. Keep Reflex through a refused Off.
        assert_eq!(mode_with(0, 0, || g.applied), 1);
        assert!(!g.accepted(0, 0, abi::RESULT_INVALID_PARAMETER));
        assert_eq!(mode_with(0, 0, || g.applied), 1);
        assert!(g.accepted(0, 0, abi::RESULT_OK));
        assert_eq!(mode_with(0, 0, || g.applied), 0);
        assert_eq!(mode_with(2, 0, || unreachable!()), 2);
    }

    #[test]
    fn the_first_probe_can_reject_the_picture_before_tagging_it() {
        let mut g = Given::OFF;
        for size in [[0, 0], [0, 1440], [2560, 0]] {
            assert!(g.prepare(Some(()), size, 2, || unreachable!()).is_none());
        }
        assert!(g.prepare(Some(()), [1920, 719], 2, || 720).is_none());
        g.remember_minimum(0);
        assert!(g.prepare(Some(()), [719, 1440], 2, || unreachable!()).is_none());
        assert!(g.prepare(Some(()), [1920, 720], 2, || 720).is_some());
        assert!(g.accepted(2, 2, abi::RESULT_OK));
        assert!(g.prepare(Some(()), [1920, 720], 2, || unreachable!()).is_some());
        // A fresh state sample raises the minimum even if the setting is unchanged.
        g.remember_minimum(768);
        assert!(g.prepare(Some(()), [1920, 720], 2, || unreachable!()).is_none());
        assert!(g.prepare(Some(()), [1920, 1080], 0, || unreachable!()).is_none());
        assert!(g.prepare(Some(()), [1920, 1080], 3, || 1200).is_none());
    }

    #[test]
    fn resize_only_replaces_a_known_minimum_with_a_positive_report() {
        for (reported, expected) in [(0, 720), (480, 480), (1080, 1080)] {
            let mut g = Given::OFF;
            g.remember_minimum(720);
            assert!(g.accepted(1, 1, abi::RESULT_OK));
            g.before_resize();
            assert!(g.resized(abi::RESULT_OK));
            g.finish_present(true);
            let size = [640, 480];
            assert!(g.prepare(Some(()), [0, 480], 1, || unreachable!()).is_none());
            assert!(g.prepare(None::<()>, size, 1, || unreachable!()).is_none());
            assert_eq!(g.prepare(Some(()), size, 1, || reported).is_some(), expected <= 480);
            assert_eq!(g.minimum, expected);
            if expected > 480 {
                assert!(g.prepare(Some(()), size, 1, || unreachable!()).is_none());
            }
        }
    }

    #[test]
    fn a_retried_resize_off_still_requires_a_successful_plain_present() {
        let mut g = Given::OFF;
        assert!(g.accepted(2, 2, abi::RESULT_OK));
        g.before_resize();
        assert!(!g.resized(-1));
        assert!(g.needs(0));
        assert!(g.accepted(0, 0, abi::RESULT_OK));
        g.finish_present(false);
        assert!(g.hold_off());
        g.finish_present(true);
        assert!(!g.hold_off());
        assert!(g.needs(2));
    }

    #[test]
    fn pending_tags_can_be_cleared_after_resize_without_reactivating_reflex() {
        let mut g = Given::OFF;
        assert_eq!(g.release_token(0, None, Some), None);
        assert!(g.accepted(1, 1, abi::RESULT_OK));
        g.tags = true;
        g.before_resize();
        assert!(g.resized(abi::RESULT_OK));
        assert_eq!(g.release_token(0, None, Some), None);
        g.finish_present(true);
        assert!(!g.on());
        let first = g.release_token(0, None, Some).unwrap();
        let retry = g.release_token(0, None, Some).unwrap();
        assert!(retry > first && first != 0);
        assert_eq!(g.release_token(4, Some(4), |_| panic!("replaced existing token")), Some(4));
        assert_eq!(g.release_token(5, None, |_| panic!("retried a missing input token")), None::<u64>);
        g.tags = false;
        assert_eq!(g.release_token(0, None, Some), None);
    }

    #[test]
    fn a_missing_token_interrupts_history_even_when_off_is_refused() {
        let mut g = Given::OFF;
        let size = [5120, 1440];
        assert!(g.accepted(5, 1, abi::RESULT_OK));
        g.sizes = Some([size; 3]);
        g.tags = true;
        g.observe(5, abi::RESULT_OK, 2);
        assert!(matches!(g.raise, Raise::Try(5)));
        for code in [abi::RESULT_INVALID_PARAMETER, abi::RESULT_OK] {
            let input = Some(()).zip(None::<()>);
            let tagged = g.prepare(input, size, 5, || unreachable!()).is_some();
            let mut options = abi::DlssgOptions::new(abi::DLSSG_ON);
            let wanted = g.options(tagged, 5, 5, &mut options).expect("submit Off even without a token");
            assert_eq!((wanted, options.mode), (0, abi::DLSSG_OFF));
            let stopped = g.accepted(wanted, 0, code);
            assert_eq!(stopped, code == abi::RESULT_OK);
            assert_eq!(g.on(), !stopped);
            assert!(g.sizes.is_none() && g.tags);
            assert!(!matches!(g.raise, Raise::Try(_)));
        }
        let mut options = abi::DlssgOptions::new(abi::DLSSG_ON);
        assert!(g.options(false, 5, 1, &mut options).is_none());
        let tagged = g.prepare(Some(()), size, 5, || 720).is_some();
        assert_eq!(g.options(tagged, 5, 5, &mut options), Some(5));
        assert_eq!(options.mode, abi::DLSSG_ON);
        assert!(g.sizes.is_none());
    }

    #[test]
    fn backbuffer_has_only_an_extent_and_optional_inputs_must_fit() {
        let tag = backbuffer([3840, 1080]);
        assert!(tag.resource.is_null());
        assert_eq!(tag.kind, abi::BUFFER_BACKBUFFER);
        assert_eq!(tag.lifecycle, abi::ONLY_VALID_NOW);
        assert_eq!([tag.extent.left, tag.extent.top, tag.extent.width, tag.extent.height], [0, 0, 3840, 1080]);
        for size in [[0, 1], [1, 0], [3841, 1080], [3840, 1081]] {
            assert!(!within(size, (3840, 1080)));
        }
        assert!(within([3840, 1080], (3840, 1080)));
        assert!(within([1280, 720], (3840, 1080)));
    }

    #[test]
    fn frames_with_unfit_numbers_are_not_tagged() {
        let copies = [(1920, 1080), (1920, 1080)];
        let sizes = [[1280, 720], [1280, 720]];
        assert!(fit([0.25, -0.25], [1.0, 1.0], [0.1, 1000.0], sizes, copies));
        // An endless far plane is a projection still.
        assert!(fit([0.0; 2], [1.0, 1.0], [f32::INFINITY, 0.1], sizes, copies));
        assert!(!fit([f32::NAN, 0.0], [1.0, 1.0], [0.1, 1000.0], sizes, copies));
        assert!(!fit([0.0; 2], [f32::INFINITY, 1.0], [0.1, 1000.0], sizes, copies));
        assert!(!fit([0.0; 2], [1.0, 1.0], [f32::NAN, 1000.0], sizes, copies));
        assert!(!fit([0.0; 2], [1.0, 1.0], [f32::INFINITY; 2], sizes, copies));
        assert!(!fit([0.0; 2], [1.0, 1.0], [0.1, 1000.0], [[1921, 720], [1280, 720]], copies));
        assert!(!fit([0.0; 2], [1.0, 1.0], [0.1, 1000.0], [[1280, 720], [1280, 1081]], copies));
        assert!(!fit([0.0; 2], [1.0, 1.0], [0.1, 1000.0], [[0, 720], [1280, 720]], copies));
    }

    #[test]
    fn planes_not_numbers_give_no_projection() {
        assert_eq!(projection(0.1, f32::NAN, 1.0, 1.5, true), IDENTITY);
        assert_eq!(projection(f32::NAN, 1000.0, 1.0, 1.5, true), IDENTITY);
        assert_ne!(projection(0.1, f32::INFINITY, 1.0, 1.5, true), IDENTITY);
    }
}
