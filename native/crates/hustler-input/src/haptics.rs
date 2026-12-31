// VODKA Continued, 2026-12-28. Share skuzadev's DualSense Bluetooth audio between runtimes.
// VODKA Continued, 2026-12-27. Share Normal's DualSense filter and timing with Native.
// Chris346logo/dualsense-ps5-parity 1.3 (GPL-3.0-or-later) via skuzadev.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/fb5e9039b0ba4ff4da8501c2b15316e16f7d60b0
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense controls via skuzadev (9cc2bd79).
//! DualSense haptics (`LARP_DS_HAPTICS`, default on when a PlayStation
//! controller is detected; `0` disables): the PS5 build's haptic sounds,
//! played on the controller's actuators. Ported from lobomfz/VIctory-xmem#273
//! (`crates/victory-loader/src/haptics.rs`, f9b5585), Windows only.
//!
//! Sounds meant for the pad's actuators carry effect route 7, which both
//! builds' mixers send to the `PadHaptics` mix group. A mix group is one of
//! the title's software submixes: per channel, a buffer of 256 floats each
//! mixer frame (pointers at group+0x670, channel count at group+0x7d0). The
//! PS5 build hands that stereo submix to its pad's haptics port; the Xbox
//! build makes the same group but gives it no output (no sends, nothing at
//! group+0x7b0), so it reaches no speaker.
//!
//! A hook in front of the mixer's per-group output step (`0x144e59960`, run
//! on the title's mixer thread once per frame for each live group) copies
//! that group's two channels into a ring; a thread of ours plays the ring on
//! channels 3 and 4 (the actuators) of the controller's 4-channel USB audio
//! endpoint, "Speakers (DualSense Wireless Controller)", through WASAPI in
//! shared mode. Channel 2 carries the controller speaker while routed. When the
//! group has nothing to play the title skips it, and the endpoint plays
//! silence.
//!
//! Gain: the title's audio settings give haptics +14 dB on PC with a PS5
//! controller (`Haptics_PC_With_PS5_Controller_Gain`, our case: Windows
//! audio to the controller) and +20 dB on the PS5 (`Haptics_PS5_Gain`); the
//! Xbox build applies neither. The default is +8 dB: in play the group peaks
//! around -5 dBFS, so +14 clips the loudest events, and +8 felt right on a
//! wired pad. `LARP_HAPTICS_GAIN_DB` overrides it.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};
use std::sync::atomic::AtomicU64;

#[path = "../../../../crates/larp-hle/src/modules/gameinput/haptics/rumble.rs"]
mod rumble;
#[path = "../../../../crates/larp-hle/src/modules/gameinput/haptics/bluetooth.rs"]
pub(super) mod bluetooth;
#[path = "../../../../crates/larp-hle/src/modules/gameinput/haptics/usb.rs"]
pub(super) mod usb;

static LOG: AtomicBool = AtomicBool::new(false);

/// Drop the route itself on focus loss so the main output takes over.
pub(super) fn focused_stream(id: Option<u64>) -> Option<u64> {
    id.filter(|_| crate::frame::focused())
}

fn bluetooth_route(id: Option<u64>) {
    crate::speaker::route(focused_stream(id));
}

/// The Bluetooth reader has the same connection id as the stream. When
/// that changes, a late report cannot start motors on the next controller.
pub(super) fn bluetooth_motors(id: u64, speeds: (u16, u16)) {
    if carrying(id) {
        rumble::ask(if crate::frame::focused() { speeds } else { (0, 0) });
    }
}

include!("../../../../crates/larp-hle/src/modules/gameinput/haptics/filter.rs");

/// Connection id plus one, only while its actuator stream is open.
static STREAM: AtomicU64 = AtomicU64::new(0);

pub(super) fn carrying(id: u64) -> bool {
    STREAM.load(Ordering::Acquire).checked_sub(1) == Some(id)
}

use crate::playstation;

/// The mixer's per-group output step (title offset) and its first 17 bytes
/// (`push rsi; push rdi; push rbx; sub rsp, 0xa0; mov rsi, [rcx+0x7b0]`, all
/// position independent).
const OUTPUT_STEP: usize = 0x4e5_9960;
const OUTPUT_PROLOGUE: [u8; 17] = [
    0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xa0, 0x00, 0x00, 0x00, 0x48, 0x8b, 0xb1, 0xb0, 0x07, 0x00,
    0x00,
];
/// The mix group manager (a pointer, title offset) and the `PadHaptics`
/// group's index (u16, a field of the audio engine object at 0x14aa31d00).
pub(super) const MANAGER: usize = 0xa92_4088;
const PAD_HAPTICS_ID: usize = 0xaa3_6944;
/// In the manager: group count (u32) and the groups (pointer).
pub(super) const GROUP_COUNT: usize = 0x14;
pub(super) const GROUPS: usize = 0x18;
pub(super) const GROUP_SIZE: usize = 0x820;
/// In a group: channel buffer pointers, channel count.
pub(super) const GROUP_BUFFERS: usize = 0x670;
pub(super) const GROUP_CHANNELS: usize = 0x7d0;

/// Samples per channel in a mixer frame.
pub(super) const FRAME: usize = 256;
/// The mixer's and the controller's rate.
const RATE: u32 = 48_000;
/// Ring capacity in stereo frames (~85 ms); older audio is dropped beyond it.
const RING: usize = 4096;
const DEFAULT_GAIN_DB: f32 = 8.0;

static IMAGE: AtomicUsize = AtomicUsize::new(0);
static TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
static HOOKED: AtomicBool = AtomicBool::new(false);
static PLAYER_STARTED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static STOPPING: AtomicBool = AtomicBool::new(false);
/// Linear gain, as f32 bits.
static GAIN: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HapticsSetting {
    Off,
    Auto,
    ForceOn,
}

fn parse_haptics_setting(raw: Option<&str>) -> HapticsSetting {
    let Some(val) = raw.map(str::trim) else {
        return HapticsSetting::Auto;
    };
    if val.is_empty() {
        return HapticsSetting::Auto;
    }
    if val == "0"
        || val.eq_ignore_ascii_case("off")
        || val.eq_ignore_ascii_case("false")
        || val.eq_ignore_ascii_case("no")
    {
        return HapticsSetting::Off;
    }
    if val == "1"
        || val.eq_ignore_ascii_case("on")
        || val.eq_ignore_ascii_case("true")
        || val.eq_ignore_ascii_case("yes")
    {
        return HapticsSetting::ForceOn;
    }
    HapticsSetting::Auto
}

/// Stereo frames from the mixer to the player.
struct Ring {
    data: Box<[[f32; 2]]>,
    start: usize,
    len: usize,
}

impl Ring {
    fn new(capacity: usize) -> Self {
        Self {
            data: vec![[0.0; 2]; capacity].into_boxed_slice(),
            start: 0,
            len: 0,
        }
    }

    fn push(&mut self, left: &[f32], right: &[f32]) {
        let cap = self.data.len();
        for (&l, &r) in left.iter().zip(right) {
            if self.len == cap {
                self.start = (self.start + 1) % cap;
                self.len -= 1;
            }
            self.data[(self.start + self.len) % cap] = [l, r];
            self.len += 1;
        }
    }

    /// Takes up to `out.len()` frames; returns how many.
    fn pop_into(&mut self, out: &mut [[f32; 2]]) -> usize {
        let n = out.len().min(self.len);
        let cap = self.data.len();
        for (i, o) in out[..n].iter_mut().enumerate() {
            *o = self.data[(self.start + i) % cap];
        }
        self.start = (self.start + n) % cap;
        self.len -= n;
        n
    }

    /// Drops the oldest frames beyond `max`, so latency stays bounded when
    /// the mixer runs a little faster than the controller.
    fn trim(&mut self, max: usize) {
        if self.len > max {
            let extra = self.len - max;
            self.start = (self.start + extra) % self.data.len();
            self.len = max;
        }
    }

    /// Whether nothing in it is louder than `floor`.
    fn silent(&self, floor: f32) -> bool {
        let cap = self.data.len();
        (0..self.len).all(|i| self.data[(self.start + i) % cap].iter().all(|x| x.abs() <= floor))
    }

    fn clear(&mut self) {
        self.start = 0;
        self.len = 0;
    }
}

static RING_STATE: Mutex<Option<Ring>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Ring>> {
    RING_STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Writes `frames` (stereo, before gain) into `out`, an interleaved buffer of
/// `channels` channels, on channels 3 and 4; every other channel is zero.
fn interleave(frames: &[[f32; 2]], gain: f32, channels: usize, out: &mut [f32]) {
    out.fill(0.0);
    if channels < 4 {
        return;
    }
    for (frame, o) in frames.iter().zip(out.chunks_exact_mut(channels)) {
        o[2] = (frame[0] * gain).clamp(-1.0, 1.0);
        o[3] = (frame[1] * gain).clamp(-1.0, 1.0);
    }
}

/// The actuator gain's range in dB.
const GAIN_DB_RANGE: std::ops::RangeInclusive<f32> = -24.0..=24.0;

/// The linear actuator gain for `db`, clamped to [`GAIN_DB_RANGE`]; `None`
/// for NaN or an infinity.
fn linear_gain(db: f32) -> Option<f32> {
    db.is_finite().then(|| 10f32.powf(db.clamp(*GAIN_DB_RANGE.start(), *GAIN_DB_RANGE.end()) / 20.0))
}

/// The start gain from `LARP_HAPTICS_GAIN_DB`'s text: [`DEFAULT_GAIN_DB`]
/// when it is unset or not a number, and clamped, so a
/// value such as `40` cannot turn every effect into a clipped full-strength
/// buzz.
fn gain_from_text(text: Option<&str>) -> f32 {
    let db = text.and_then(|v| v.trim().parse::<f32>().ok()).filter(|db| db.is_finite());
    if let Some(db) = db.filter(|db| !GAIN_DB_RANGE.contains(db)) {
        tracing::warn!(db, "LARP_HAPTICS_GAIN_DB is outside -24..+24 dB; clamped");
    }
    db.and_then(linear_gain).unwrap_or_else(|| 10f32.powf(DEFAULT_GAIN_DB / 20.0))
}

fn gain_from_env() -> f32 {
    gain_from_text(std::env::var("LARP_HAPTICS_GAIN_DB").ok().as_deref())
}

/// The `PadHaptics` group, once the title has made it.
///
/// # Safety
/// The title's image is mapped at `base`.
unsafe fn pad_haptics_group(base: usize) -> Option<usize> {
    // SAFETY: globals of the mapped image; the manager and its groups are the
    // title's, alive while its mixer runs.
    unsafe {
        let manager = std::ptr::read_volatile((base + MANAGER) as *const usize);
        if manager == 0 {
            return None;
        }
        let id = std::ptr::read_volatile((base + PAD_HAPTICS_ID) as *const u16);
        let count = std::ptr::read_volatile((manager + GROUP_COUNT) as *const u32);
        let groups = std::ptr::read_volatile((manager + GROUPS) as *const usize);
        (id != 0xffff && u32::from(id) < count && groups != 0)
            .then(|| groups + usize::from(id) * GROUP_SIZE)
    }
}

/// In front of the mixer's per-group output step.
unsafe extern "system" fn output_step(group: usize) -> usize {
    let feedback = crate::Feedback::current();
    if feedback.enabled() && ACTIVE.load(Ordering::Relaxed) && crate::frame::focused() {
        let base = IMAGE.load(Ordering::Relaxed);
        // SAFETY: the title's group, on its mixer thread, after the frame's mix and effects.
        unsafe {
            if pad_haptics_group(base) == Some(group) {
                take(group, feedback);
            }
        }
    }
    if crate::speaker::armed() {
        // SAFETY: the same checked image and live mixer group as above.
        unsafe {
            if crate::speaker::is_pad(group) {
                crate::speaker::take(group);
            } else if let Some(bus) = crate::speaker::bus(IMAGE.load(Ordering::Relaxed), group) {
                crate::speaker::take_bus(group, bus);
            }
        }
    }
    let original = TRAMPOLINE.load(Ordering::Relaxed);
    // SAFETY: our trampoline executes the displaced prologue and jumps back.
    unsafe { std::mem::transmute::<usize, unsafe extern "system" fn(usize) -> usize>(original)(group) }
}

/// Copies the group's frame into the ring.
///
/// # Safety
/// `group` is the title's `PadHaptics` group, during its output step.
unsafe fn take(group: usize, feedback: crate::Feedback) {
    // SAFETY: fields of the title's group; its buffers hold FRAME floats each.
    unsafe {
        let channels = std::ptr::read_volatile((group + GROUP_CHANNELS) as *const u32) as usize;
        let buffers = (group + GROUP_BUFFERS) as *const *const f32;
        if channels == 0 {
            return;
        }
        let left = *buffers;
        let right = if channels >= 2 { *buffers.add(1) } else { left };
        if left.is_null() || right.is_null() {
            return;
        }
        let left = std::slice::from_raw_parts(left, FRAME);
        let right = std::slice::from_raw_parts(right, FRAME);
        if let Some(ring) = lock().as_mut()
            && feedback.allows()
        {
            ring.push(left, right);
        }
    }
}

/// Starts the WASAPI player thread and enables ring capture once (at startup
/// when a PlayStation pad is present or `LARP_DS_HAPTICS=1`, or later when a
/// PlayStation pad connects after launch).
fn start_player() {
    if STOPPING.load(Ordering::Acquire) || PLAYER_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    *lock() = Some(Ring::new(RING));
    ACTIVE.store(true, Ordering::Release);
    if let Err(e) = std::thread::Builder::new()
        .name("input: haptics".into())
        .spawn(player::run)
    {
        ACTIVE.store(false, Ordering::Release);
        PLAYER_STARTED.store(false, Ordering::Release);
        tracing::warn!(error = %e, "haptics: the player thread did not start");
        return;
    }
    tracing::info!(
        gain_db = format_args!(
            "{:.1}",
            20.0 * f32::from_bits(GAIN.load(Ordering::Relaxed)).log10()
        ),
        "haptics: the PadHaptics submix goes to the DualSense's actuators (LARP_DS_HAPTICS, LARP_HAPTICS_GAIN_DB)"
    );
}

static WAKE_SEQ: Mutex<u64> = Mutex::new(0);
static WAKE: Condvar = Condvar::new();

fn wake_seq() -> u64 {
    *WAKE_SEQ
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) fn wake_player() {
    let mut seq = WAKE_SEQ
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *seq = seq.wrapping_add(1);
    WAKE.notify_all();
}

fn wait_for_retry(since_seq: u64, timeout: std::time::Duration) {
    let guard = WAKE_SEQ
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = WAKE.wait_timeout_while(guard, timeout, |seq| {
        *seq == since_seq && !STOPPING.load(Ordering::Acquire)
    });
}

/// Called by [`playstation`] when a PlayStation pad connects after
/// launch so USB PadHaptics starts automatically even if the pad was asleep or
/// unplugged at startup, and wakes an already-running player thread immediately
/// on USB replug instead of waiting out the 3-second retry sleep.
pub(super) fn on_playstation_connected() {
    if HOOKED.load(Ordering::Acquire) && !STOPPING.load(Ordering::Acquire) {
        start_player();
        wake_player();
    }
}

/// Drop mixed audio without tearing down the controller or overriding the
/// user's choice of haptics backend.
pub(super) fn clear_pending() {
    if let Some(ring) = lock().as_mut() {
        ring.clear();
    }
}

/// Stops ring capture and signals the WASAPI player thread to stop on exit.
/// Safe and idempotent when called repeatedly or when haptics was never started.
pub(super) fn stop() {
    STOPPING.store(true, Ordering::Release);
    ACTIVE.store(false, Ordering::Release);
    clear_pending();
    wake_player();
}

#[cfg(test)]
pub(super) fn player_started_for_test() -> bool {
    PLAYER_STARTED.load(Ordering::Acquire)
}

#[cfg(test)]
pub(super) fn reset_for_test() {
    STOPPING.store(false, Ordering::Release);
    ACTIVE.store(false, Ordering::Release);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HookDisabledBy {
    Haptics,
    DualSense,
}

// Both transports require a live HID owner. ForceOn starts the player
// before a controller connects, but cannot bypass endpoint ownership.
fn hook_disabled_by(
    setting: HapticsSetting,
    mode: impl FnOnce() -> playstation::Mode,
) -> Option<HookDisabledBy> {
    match setting {
        HapticsSetting::Off => Some(HookDisabledBy::Haptics),
        HapticsSetting::Auto | HapticsSetting::ForceOn => {
            (mode() == playstation::Mode::Off).then_some(HookDisabledBy::DualSense)
        }
    }
}

/// Puts the hook in front of the mixer's output step and starts the player
/// when enabled (on by default when a PlayStation controller is detected or
/// connects later; `LARP_DS_HAPTICS=0` disables it).
///
/// # Safety
/// `base` is where the title's image is mapped, and nothing of it runs yet.
pub(super) unsafe fn install(base: usize, size: usize) {
    let setting = parse_haptics_setting(std::env::var("LARP_DS_HAPTICS").ok().as_deref());
    match hook_disabled_by(setting, playstation::mode) {
        Some(HookDisabledBy::Haptics) => {
            tracing::debug!("haptics: disabled by LARP_DS_HAPTICS=0");
            return;
        }
        Some(HookDisabledBy::DualSense) => {
            if setting == HapticsSetting::ForceOn {
                tracing::warn!("haptics: LARP_DUALSENSE=0 prevents controller output. Restore Auto for DualSense and restart.");
            } else {
                tracing::debug!("haptics: skipped because LARP_DUALSENSE=0");
            }
            return;
        }
        None => {}
    }
    GAIN.store(gain_from_env().to_bits(), Ordering::Relaxed);
    IMAGE.store(base, Ordering::Relaxed);
    let ours: unsafe extern "system" fn(usize) -> usize = output_step;
    // SAFETY: whole instructions of a function in mapped code, none relative; the hook has its signature.
    let placed = unsafe { larp_loader::detour(base + OUTPUT_STEP, &OUTPUT_PROLOGUE, &[], ours as usize, &TRAMPOLINE) };
    if let Err(error) = placed {
        tracing::warn!(%error, "haptics: none, the mixer's output step is not as expected");
        return;
    }
    // SAFETY: the mapped image has not started yet. The shared mixer checks
    // all expected sites first and leaves the main output active on failure.
    if let Err(error) = unsafe { crate::speaker::install(base, size) } {
        tracing::warn!(%error, "controller speaker: sounds stay on the main output");
    }
    HOOKED.store(true, Ordering::Release);
    if setting == HapticsSetting::ForceOn || playstation::present() {
        start_player();
    } else {
        tracing::info!(
            "haptics: mixer hook ready in standby (will start automatically when a PlayStation pad connects; LARP_DS_HAPTICS=0 disables)"
        );
    }
}

/// Plays the ring on the controller's audio endpoint.
mod player {
    use super::{Band, GAIN, LOW, RATE, STOPPING, STREAM, Stream, TARGET, TOP_UP, excess, interleave, lock, rumble};
    use super::usb::{Flow, Rise, Strength};
    use crate::playstation;
    use crate::{endpoint::{self, Container}, playstation::audio_owner};
    use crate::{Feedback, speaker};
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::{
        AUDCLNT_SHAREMODE_SHARED, DEVICE_STATE_ACTIVE, IAudioClient, IAudioRenderClient, IMMDevice,
        IMMDeviceEnumerator, MMDeviceEnumerator, eRender,
    };
    use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        STGM_READ,
    };
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::core::GUID;

    /// `PKEY_Device_FriendlyName`.
    const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };
    /// Buffer asked of WASAPI and how full we keep it (100 ns units / frames).
    const BUFFER_HNS: i64 = 400_000;
    /// `WAVE_FORMAT_IEEE_FLOAT` and `WAVE_FORMAT_EXTENSIBLE`.
    const FLOAT_TAG: u16 = 3;
    const EXTENSIBLE_TAG: u16 = 0xfffe;
    /// `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT`.
    const FLOAT_SUBTYPE: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

    /// The first wait before Bluetooth is tried again, and the longest.
    pub(super) const AGAIN: Duration = Duration::from_millis(250);
    const AGAIN_MOST: Duration = Duration::from_secs(8);

    /// The wait after `wait`, for a try that went on for `played`.
    pub(super) fn next_wait(wait: Duration, played: Duration) -> Duration {
        if played >= Duration::from_secs(5) { AGAIN } else { (wait * 2).min(AGAIN_MOST) }
    }

    pub fn run() {
        // SAFETY: COM on this thread of ours.
        if let Err(e) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
            tracing::warn!(error = %e, "haptics: no COM; not played");
            return;
        }
        let mut announced = false;
        // A pad (this connection of it) whose link did not carry the stream.
        let mut given_up = None;
        // The pad last played on over Bluetooth, and the wait before the next
        // try: longer each time one ends at once.
        let mut tried = None;
        let mut again = AGAIN;
        while !STOPPING.load(Ordering::Acquire) {
            let before_probe = super::wake_seq();
            if let Some(id) = playstation::media_pad() {
                if given_up != Some(id) {
                    announced = false;
                    if tried != Some(id) {
                        tried = Some(id);
                        again = AGAIN;
                    }
                    let began = Instant::now();
                    super::clear_pending();
                    let routing = Routing;
                    let played = super::bluetooth::play(id, || STREAM.store(id + 1, Ordering::Release));
                    let pause = again;
                    again = next_wait(again, began.elapsed());
                    drop(routing);
                    if let Err(why) = played {
                        given_up = Some(id);
                        tracing::warn!(why, "haptics: this Bluetooth link does not carry them; plain rumble, and the speaker's sounds on the main output, until the pad reconnects");
                    }
                    super::clear_pending();
                    super::wait_for_retry(before_probe, pause);
                    continue;
                }
                super::clear_pending();
                super::wait_for_retry(before_probe, Duration::from_secs(1));
                continue;
            }
            // SAFETY: COM calls with parameters built here.
            match unsafe { find() } {
                Ok(Some(((device, owner), name))) => {
                    announced = false;
                    // SAFETY: as above.
                    if let Err(e) = unsafe { play(&device, &name, owner) }
                        && !STOPPING.load(Ordering::Acquire)
                    {
                        tracing::warn!(error = %e, "haptics: playback stopped; looking for the controller again");
                    }
                }
                Ok(None) if !announced => {
                    tracing::warn!(
                        "haptics: no matching four-channel output for a single wired DualSense"
                    );
                    announced = true;
                }
                Ok(None) => {}
                Err(e) => tracing::warn!(error = %e, "haptics: could not list audio endpoints"),
            }
            if let Some(ring) = lock().as_mut() {
                ring.clear();
            }
            if STOPPING.load(Ordering::Acquire) {
                break;
            }
            super::wait_for_retry(before_probe, Duration::from_secs(3));
        }
    }

    /// Probe only endpoints already matched to the active HID connection.
    /// A failed or stereo endpoint must not exclude a later working one.
    pub(super) fn select_endpoint<D, E, I, F>(candidates: I, mut probe_channels: F) -> Option<(D, String)>
    where
        I: IntoIterator<Item = (D, String)>,
        F: FnMut(&D, &str) -> Result<u16, E>,
        E: std::fmt::Display,
    {
        for (device, name) in candidates {
            match probe_channels(&device, &name) {
                Ok(4) => return Some((device, name)),
                Ok(channels) => {
                    tracing::debug!(name, channels, "haptics: skipping non-4-channel controller endpoint");
                }
                Err(error) => {
                    tracing::debug!(name, %error, "haptics: skipping unavailable controller endpoint");
                }
            }
        }
        None
    }

    /// Any WASAPI error, even after starting playback, must restore the main output.
    struct Routing;

    impl Drop for Routing {
        fn drop(&mut self) {
            speaker::route(None);
            STREAM.store(0, Ordering::Release);
            rumble::ask((0, 0));
        }
    }

    type Owner = (u64, Container);
    type Output = (IMMDevice, Owner);

    /// A translated or stale endpoint name is insufficient. Require the same
    /// physical device and a DualSense, then check its channel count.
    unsafe fn find() -> windows::core::Result<Option<(Output, String)>> {
        let Some(owner) = audio_owner() else {
            return Ok(None);
        };
        // SAFETY: COM calls with parameters built here; the property and the
        // mix format are read, then freed.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let list = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let count = list.GetCount()?;
            let mut candidates = Vec::with_capacity(count as usize);
            for i in 0..count {
                let Ok(device) = list.Item(i) else {
                    continue;
                };
                let Ok(store) = device.OpenPropertyStore(STGM_READ) else {
                    continue;
                };
                let Ok(mut value) = store.GetValue(&FRIENDLY_NAME) else {
                    continue;
                };
                let inner = &value.Anonymous.Anonymous;
                let name = if inner.vt == VT_LPWSTR && !inner.Anonymous.pwszVal.is_null() {
                    inner.Anonymous.pwszVal.to_string().unwrap_or_default()
                } else {
                    String::new()
                };
                let _ = PropVariantClear(&mut value);
                if endpoint::container(&device) == Some(owner.1) && endpoint::dualsense(&device, &name) {
                    candidates.push(((device, owner), name));
                }
            }
            Ok(select_endpoint(candidates, |(device, _), _| {
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                let format = client.GetMixFormat()?;
                if format.is_null() {
                    return Ok(0);
                }
                let channels = (*format).nChannels;
                CoTaskMemFree(Some(format as *const _));
                Ok::<u16, windows::core::Error>(channels)
            }))
        }
    }

    unsafe fn play(device: &IMMDevice, name: &str, owner: Owner) -> windows::core::Result<()> {
        // SAFETY: COM calls with parameters built here; the render buffer is
        // written only between `GetBuffer` and `ReleaseBuffer`.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            if format.is_null() {
                tracing::warn!(name, "haptics: controller returned null mix format; retrying");
                return Ok(());
            }
            let f = *format;
            let float = f.wFormatTag == FLOAT_TAG
                || (f.wFormatTag == EXTENSIBLE_TAG && f.cbSize >= 22 && {
                    // WAVEFORMATEXTENSIBLE: SubFormat after the 18-byte header and 6 more bytes.
                    let sub = (format as *const u8)
                        .add(24)
                        .cast::<GUID>()
                        .read_unaligned();
                    sub == FLOAT_SUBTYPE
                });
            let channels = usize::from(f.nChannels);
            let rate = f.nSamplesPerSec;
            let bits = f.wBitsPerSample;
            let result =
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, BUFFER_HNS, 0, format, None);
            CoTaskMemFree(Some(format as *const _));
            result?;
            if channels != 4 || audio_owner() != Some(owner) {
                return Ok(());
            }
            if !(float && bits == 32 || !float && bits == 16) {
                tracing::warn!(
                    bits,
                    float,
                    "haptics: the controller's mix format is not 32-bit float or 16-bit; not played"
                );
                return Ok(());
            }
            if rate != RATE {
                tracing::warn!(
                    rate,
                    "haptics: the controller's rate is not 48 kHz; haptics will play off pitch"
                );
            }
            let size = client.GetBufferSize()?;
            let render: IAudioRenderClient = client.GetService()?;
            super::clear_pending();
            client.Start()?;
            let _routing = Routing;
            STREAM.store(owner.0 + 1, Ordering::Release);
            let mut flow = Flow::new(std::time::Instant::now());
            let mut interval = std::time::Instant::now();
            let mut band = Band::new();
            let (mut rise, mut settle) = (Rise::default(), Rise::default());
            let (mut haptics, mut speech) = (Stream::default(), Stream::default());
            let mut applied = Feedback::default();
            let mut strength = Strength::new(super::usb::strength());
            tracing::info!(
                name,
                channels,
                rate,
                bits,
                buffer = size,
                "haptics: playing on the controller's channels 3 and 4"
            );
            let target = TARGET.min(size);
            let mut frames = vec![[0f32; 2]; size as usize];
            let mut mixed = vec![0f32; size as usize * channels];
            let mut voice = vec![0f32; size as usize];
            while !STOPPING.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(3));
                if STOPPING.load(Ordering::Acquire) || audio_owner() != Some(owner) {
                    break;
                }
                // Only reroute once the current HID reader has confirmed the
                // output path. Muting the game's vibration never silences calls.
                let owns = speaker::usb_owner(owner.1) == Some(owner.0);
                let speaker_ready = owns && speaker::usb_headphones(owner.1) == Some(false);
                speaker::route((speaker_ready && crate::frame::focused()).then_some(owner.0));
                let now = Feedback::current();
                if now != applied {
                    client.Stop()?;
                    client.Reset()?;
                    client.Start()?;
                    applied = now;
                    band.reset();
                    haptics = Stream::default();
                    strength = Strength::new(super::usb::strength());
                    flow = Flow::new(std::time::Instant::now());
                }
                let padding = client.GetCurrentPadding()?;
                if flow.stopped(padding, std::time::Instant::now()) {
                    tracing::warn!("controller audio: endpoint stopped draining");
                    break;
                }
                let room = target.saturating_sub(padding) as usize;
                if room == 0 {
                    continue;
                }
                let asked = super::usb::strength();
                rumble::ask(if applied.allows() && crate::frame::focused() {
                    crate::playstation::audio_motors(owner.0)
                } else {
                    (0, 0)
                });
                let queued = if applied.allows() {
                    let mut guard = lock();
                    let Some(ring) = guard.as_mut() else {
                        break;
                    };
                    if haptics.ready(ring.len) {
                        ring.trim(ring.len - excess(ring.len, padding));
                        ring.len
                    } else {
                        0
                    }
                } else {
                    0
                };
                let waiting = if speaker::routed() && speech.ready(speaker::queued()) {
                    speaker::drop_oldest(excess(speaker::queued(), padding));
                    speaker::queued()
                } else {
                    0
                };
                let got = match speaker::together(queued, waiting).min(room) {
                    0 if (haptics.playing || speech.playing || band.rumbling()) && padding < LOW => {
                        ((LOW + TOP_UP - padding) as usize).min(room)
                    }
                    n => n,
                };
                if got > 0 {
                    let moved = match lock().as_mut() {
                        Some(ring) if haptics.playing => ring.pop_into(&mut frames[..got]),
                        _ => 0,
                    };
                    frames[moved..got].fill([0.0; 2]);
                    let spoken = if speech.playing { speaker::drain_into(&mut voice[..got]) } else { 0 };
                    if haptics.playing || band.rumbling() {
                        let gain = f32::from_bits(GAIN.load(Ordering::Relaxed));
                        for frame in &mut frames[..got] {
                            *frame = band.push(rise.push(*frame).map(|x| x * gain));
                        }
                    }
                    for frame in &mut frames[..got] {
                        *frame = settle.push(strength.push(*frame, asked));
                    }
                    if !applied.allows() || !crate::frame::focused() {
                        frames[..got].fill([0.0; 2]);
                    }
                    let out = &mut mixed[..got * channels];
                    interleave(&frames[..got], 1.0, channels, out);
                    if speaker::routed() {
                        speaker::interleave(&voice[..spoken], channels, out);
                    }
                    let data = render.GetBuffer(got as u32)?;
                    if float {
                        std::ptr::copy_nonoverlapping(out.as_ptr(), data.cast::<f32>(), out.len());
                    } else {
                        let data = std::slice::from_raw_parts_mut(data.cast::<i16>(), out.len());
                        for (d, &s) in data.iter_mut().zip(out.iter()) {
                            *d = (s * 32767.0) as i16;
                        }
                    }
                    render.ReleaseBuffer(got as u32, 0)?;
                    flow.gave(got);
                    if haptics.playing && !haptics.played(got, moved) && !band.rumbling() {
                        band.reset();
                    }
                    if speech.playing {
                        speech.played(got, spoken);
                    }
                    if interval.elapsed() >= Duration::from_secs(10) {
                        interval = std::time::Instant::now();
                        speaker::tell_first_sounds();
                        let (over, gaps) = speaker::trouble();
                        tracing::debug!(over, gaps, quiet = speaker::silent(1e-5), "controller speaker");
                    }
                }
            }
            let _ = client.Stop();
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gain at `hz` of what [`Band`] gives the pad, read the way the
    /// pad reads it (every 16th sample), against the input's.
    fn gain_db(hz: f64) -> f64 {
        let mut band = Band::new();
        let n = 48_000;
        let tone = |i: usize| 0.5 * (2.0 * std::f64::consts::PI * hz * i as f64 / 48_000.0).sin();
        let picked: Vec<f64> = (0..n).map(|i| f64::from(band.push([tone(i) as f32; 2])[0])).step_by(STEP).collect();
        // After the filter's start, the 3 kHz samples' power against the
        // tone's (0.125 for 0.5 amplitude).
        let tail = &picked[picked.len() / 2..];
        let power = tail.iter().map(|x| x * x).sum::<f64>() / tail.len() as f64;
        10.0 * (power / 0.125).log10()
    }

    #[test]
    fn passes_the_band_and_folds_nothing_back() {
        for hz in [30.0, 100.0, 250.0, 500.0, 1000.0] {
            let db = gain_db(hz);
            assert!(db.abs() < 0.3, "{hz} Hz: {db:.2} dB");
        }
        // Above 1.5 kHz the pad would read a tone folded below it.
        for hz in [1600.0, 2000.0, 2700.0, 3100.0, 4500.0, 9000.0] {
            let db = gain_db(hz);
            assert!(db < -38.0, "{hz} Hz folds back at {db:.1} dB");
        }
    }

    #[test]
    fn streams_start_and_end_together() {
        let mut s = Stream::default();
        assert!(!s.ready(0));
        // A whole start's worth queued: it starts at once, and keeps going
        // while frames come.
        assert!(s.ready(768));
        assert!(s.played(256, 256));
        assert!(s.played(2000, 0));
        // 2400 frames with nothing from it: the sound is over.
        assert!(!s.played(400, 0));
        assert!(!s.playing);
        // The mixer ahead of the pad: back to a start's worth in all.
        assert_eq!(excess(100, 1000), 0);
        assert_eq!(excess(2500, 500), 2500 + 500 - 768);
        assert_eq!(excess(2000, 1000), 2000);
    }

    #[test]
    fn title_slider_mutes_all_feedback_and_discards_pending_data() {
        use crate::Feedback;
        use crate::feedback::set_strength as apply;

        // The settings, the audio ring and the triggers' gate are the process's. This opens no pad.
        if !crate::alone(concat!(module_path!(), "::title_slider_mutes_all_feedback_and_discards_pending_data"), &[("LARP_DS_TRIGGERS", &"1")]) {
            return;
        }

        apply(10);
        let original = Feedback::current();
        let motors = original.motors(10, 20);
        assert_eq!(motors.speeds(), (10, 20));
        let mut ring = Ring::new(8);
        ring.push(&[1.0], &[1.0]);
        *lock() = Some(ring);
        let active = playstation::Triggers { left: [0x21; 11], right: [0; 11] };
        playstation::keep(original, active);
        assert_eq!(playstation::triggers(), active);

        apply(0);
        assert_eq!(motors.speeds(), (0, 0));
        assert_eq!(lock().as_ref().unwrap().len, 0);
        assert_eq!(playstation::triggers(), playstation::Triggers::default());
        playstation::keep(Feedback::current(), active);
        apply(1);
        // A late event from before the mute must also stay silent.
        playstation::keep(original, active);
        assert_eq!(playstation::triggers(), playstation::Triggers::default());
        assert_eq!(motors.speeds(), (0, 0));
        let resumed = Feedback::current();
        assert_eq!(resumed.motors(10, 20).speeds(), (10, 20));
        playstation::keep(resumed, active);
        assert_eq!(playstation::triggers(), active);
    }

    #[test]
    fn ring_keeps_order_and_drops_oldest() {
        let mut r = Ring::new(4);
        r.push(&[1.0, 2.0, 3.0], &[-1.0, -2.0, -3.0]);
        r.push(&[4.0, 5.0], &[-4.0, -5.0]);
        let mut out = [[0.0; 2]; 8];
        assert_eq!(r.pop_into(&mut out), 4);
        assert_eq!(
            out[..4],
            [[2.0, -2.0], [3.0, -3.0], [4.0, -4.0], [5.0, -5.0]]
        );
        assert_eq!(r.pop_into(&mut out), 0);
        r.push(&[1.0, 2.0, 3.0], &[0.0; 3]);
        r.trim(1);
        assert_eq!(r.pop_into(&mut out), 1);
        assert_eq!(out[0], [3.0, 0.0]);
    }

    #[test]
    fn interleaves_on_channels_3_and_4() {
        let mut out = [9.0f32; 8];
        interleave(&[[0.1, -0.2], [0.5, 0.9]], 2.0, 4, &mut out);
        assert_eq!(out, [0.0, 0.0, 0.2, -0.4, 0.0, 0.0, 1.0, 1.0]);
        // Fewer than 4 channels: nothing is played.
        let mut out = [9.0f32; 4];
        interleave(&[[0.1, 0.2], [0.3, 0.4]], 1.0, 2, &mut out);
        assert_eq!(out, [0.0; 4]);
    }

    #[test]
    fn endpoint_selection_skips_failing_and_stereo_endpoints_to_reach_usb_4ch() {
        let candidates = vec![
            (1u32, "Speakers (Wireless Controller)".to_owned()),
            (2u32, "Headset (Wireless Controller)".to_owned()),
            (3u32, "Speakers (DualSense Wireless Controller)".to_owned()),
        ];
        let picked = player::select_endpoint(candidates, |&id, _| match id {
            1 => Err("AUDCLNT_E_DEVICE_INVALIDATED"),
            2 => Ok(2),
            3 => Ok(4),
            other => panic!("unknown endpoint {other}"),
        });
        assert_eq!(
            picked,
            Some((3u32, "Speakers (DualSense Wireless Controller)".to_owned()))
        );

        // When every matching candidate fails or is non-4-channel, returns None cleanly.
        let none = player::select_endpoint(
            vec![
                (10u32, "Speakers (Wireless Controller)".to_owned()),
                (11u32, "Headset (DualSense Wireless Controller)".to_owned()),
            ],
            |&id, _| if id == 10 { Err("unavailable") } else { Ok(2) },
        );
        assert_eq!(none, None);
    }

    #[test]
    fn wake_player_interrupts_reconnect_wait_promptly() {
        use std::time::{Duration, Instant};

        let seq = wake_seq();
        let waker = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(20));
            wake_player();
        });
        let started = Instant::now();
        wait_for_retry(seq, Duration::from_secs(3));
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "retry wait should wake promptly on USB reconnect or shutdown"
        );
        waker.join().unwrap();
    }

    #[test]
    fn mixer_hook_respects_haptics_and_dualsense_modes() {
        use playstation::Mode;

        for mode in [Mode::Off, Mode::Auto, Mode::Both, Mode::Native] {
            let blocker = |raw| hook_disabled_by(parse_haptics_setting(raw), || mode);
            assert_eq!(blocker(Some("0")), Some(HookDisabledBy::Haptics));
            for raw in [None, Some("auto"), Some("1")] {
                assert_eq!(
                    blocker(raw),
                    (mode == Mode::Off).then_some(HookDisabledBy::DualSense)
                );
            }
        }
    }

    #[test]
    fn disabled_haptics_skips_dualsense_mode_lookup() {
        let mode = || -> playstation::Mode {
            panic!("disabled haptics should not consult LARP_DUALSENSE")
        };
        assert_eq!(
            hook_disabled_by(HapticsSetting::Off, mode),
            Some(HookDisabledBy::Haptics)
        );
    }

    #[test]
    fn haptics_env_parser_trims_whitespace() {
        assert_eq!(parse_haptics_setting(None), HapticsSetting::Auto);
        assert_eq!(parse_haptics_setting(Some("")), HapticsSetting::Auto);
        assert_eq!(parse_haptics_setting(Some("   ")), HapticsSetting::Auto);
        assert_eq!(parse_haptics_setting(Some("0")), HapticsSetting::Off);
        // Windows cmd `set LARP_DS_HAPTICS=0 && ...` leaves a trailing space.
        assert_eq!(parse_haptics_setting(Some("0 ")), HapticsSetting::Off);
        assert_eq!(parse_haptics_setting(Some(" off ")), HapticsSetting::Off);
        assert_eq!(parse_haptics_setting(Some("FALSE")), HapticsSetting::Off);
        assert_eq!(parse_haptics_setting(Some("1")), HapticsSetting::ForceOn);
        assert_eq!(parse_haptics_setting(Some("1 ")), HapticsSetting::ForceOn);
        assert_eq!(parse_haptics_setting(Some(" true ")), HapticsSetting::ForceOn);
    }

    #[test]
    fn the_gain_is_clamped() {
        let db = |db: f32| 10f32.powf(db / 20.0);
        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(close(gain_from_text(Some("40")), db(24.0)));
        assert!(close(gain_from_text(Some("-100")), db(-24.0)));
        assert!(close(gain_from_text(Some(" 8 ")), db(8.0)));
        assert!(close(gain_from_text(Some("0")), 1.0));
        for junk in [None, Some(""), Some("x"), Some("NaN"), Some("inf")] {
            assert!(close(gain_from_text(junk), db(DEFAULT_GAIN_DB)), "{junk:?}");
        }
    }
}
