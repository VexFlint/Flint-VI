// VODKA Continued, 2026-12-28. Adapt Normal's NVAPI binding (Antigravity ce75e9b6)
// and skuzadev's CPU pacing (3a56f63f, e81d5d48, ec055d6b), GPL-3.0.
//! Device-only Reflex fallback. The application profile is never opened here.
//! Bind the selected device once and resolve NVAPI only on the first active mode.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::core::Interface;

use super::{COUNTS, GIVEN, LAST, row};
use super::super::{driver_profile::Driver, framegen, xefg};

static DEVICE: OnceLock<ID3D12Device> = OnceLock::new();
static API: OnceLock<Result<Api, String>> = OnceLock::new();

pub(super) fn bind(device: &ID3D12Device) {
    let _ = DEVICE.set(device.clone());
}

pub(super) fn bound() -> bool {
    DEVICE.get().is_some()
}

pub(super) fn failed() -> bool {
    matches!(API.get(), Some(Err(_)))
}

fn load() -> Result<Api, String> {
    let device = DEVICE.get().ok_or("no selected NVIDIA device")?;
    let driver = Driver::load().map_err(|e| e.0)?;
    // SAFETY: The function identifiers and C signatures match nvapi.h.
    // DEVICE owns a reference for the process lifetime.
    unsafe {
        Ok(Api {
            device: device.as_raw() as usize,
            set_sleep_mode: driver.get(SET_SLEEP_MODE).map_err(|e| e.0)?,
            sleep: driver.get(SLEEP).map_err(|e| e.0)?,
            marker: driver.get(SET_LATENCY_MARKER).map_err(|e| e.0)?,
            latency: driver.get(GET_LATENCY).ok(),
        })
    }
}

pub(super) fn initialized() -> bool {
    API.get().is_some()
}

pub(super) fn initialize() {
    API.get_or_init(|| load().inspect_err(|why| tracing::warn!("Reflex: NVAPI unavailable ({why})")));
}

fn api() -> Option<&'static Api> {
    API.get()?.as_ref().ok()
}

pub(super) fn mode(mode: u32, _: u32) -> i32 {
    let Some(api) = api() else { return if mode == 0 { 0 } else { -1 } };
    api.give_mode(mode != 0, mode == 2)
}

pub(super) fn mark(kind: u32, frame: u64) -> i32 {
    let Some(api) = api() else { return -1 };
    let mut marker = Marker { version: version::<Marker>(), frame, kind, reserved0: 0, reserved: [0; 56] };
    // SAFETY: the selected device and a V1 marker valid for the call.
    unsafe { (api.marker)(api.device as *mut c_void, &mut marker) }
}

pub(super) fn sleep() -> i32 {
    let Some(api) = api() else { return -1 };
    // SAFETY: the device that accepted this mode.
    unsafe { (api.sleep)(api.device as *mut c_void) }
}

const SET_SLEEP_MODE: u32 = 0xAC1C_A9E0;
const SLEEP: u32 = 0x852C_D1D2;
const SET_LATENCY_MARKER: u32 = 0xD998_4C05;
const GET_LATENCY: u32 = 0x1A58_7F9C;

/// `NV_SET_SLEEP_MODE_PARAMS_V1`.
#[repr(C)]
struct SleepMode {
    version: u32,
    low_latency: u8,
    boost: u8,
    /// The shortest frame the driver's sleep allows, 0 for no limit.
    minimum_interval_us: u32,
    use_markers: u8,
    use_min_queue_time: u8,
    reserved: [u8; 30],
}

/// `NV_LATENCY_MARKER_PARAMS_V1`.
#[repr(C)]
struct Marker {
    version: u32,
    frame: u64,
    kind: u32,
    reserved0: u64,
    reserved: [u8; 56],
}

/// `NV_LATENCY_RESULT_PARAMS_V1::FrameReport`: what the driver saw of one
/// frame, by the number its markers carried.
#[repr(C)]
#[derive(Clone, Copy)]
struct FrameReport {
    frame: u64,
    input_sample: u64,
    /// Each pair a start and an end.
    simulation: [u64; 2],
    submit: [u64; 2],
    present: [u64; 2],
    driver: [u64; 2],
    os_queue: [u64; 2],
    gpu_start: u64,
    gpu_end: u64,
    /// From `gpu_start` to `gpu_end` without the idle stretches between.
    gpu_active_us: u32,
    /// From the `gpu_end` of the frame before to this one's.
    gpu_frame_us: u32,
    reserved: [u8; 120],
}

impl FrameReport {
    const ZERO: Self = Self {
        frame: 0,
        input_sample: 0,
        simulation: [0; 2],
        submit: [0; 2],
        present: [0; 2],
        driver: [0; 2],
        os_queue: [0; 2],
        gpu_start: 0,
        gpu_end: 0,
        gpu_active_us: 0,
        gpu_frame_us: 0,
        reserved: [0; 120],
    };

    fn has_gpu_times(&self) -> bool {
        self.gpu_start != 0 && self.gpu_end > self.gpu_start && self.gpu_active_us != 0
    }
}

/// `NV_LATENCY_RESULT_PARAMS_V1`: the newest finished frame is the last
/// report, and all are zero until the driver has enough of them.
#[repr(C)]
struct LatencyResults {
    version: u32,
    reports: [FrameReport; REPORTS],
    reserved: [u8; 32],
}

const REPORTS: usize = 64;

const _: () = assert!(size_of::<SleepMode>() == 44 && size_of::<Marker>() == 88);
// The sizes and places a C++ compiler gives NVIDIA's `nvapi.h`.
const _: () = {
    use std::mem::offset_of;
    assert!(size_of::<FrameReport>() == 240);
    assert!(offset_of!(FrameReport, simulation) == 16);
    assert!(offset_of!(FrameReport, submit) == 32);
    assert!(offset_of!(FrameReport, present) == 48);
    assert!(offset_of!(FrameReport, driver) == 64);
    assert!(offset_of!(FrameReport, os_queue) == 80);
    assert!(offset_of!(FrameReport, gpu_start) == 96);
    assert!(offset_of!(FrameReport, gpu_end) == 104);
    assert!(offset_of!(FrameReport, gpu_active_us) == 112);
    assert!(offset_of!(FrameReport, gpu_frame_us) == 116);
    assert!(offset_of!(FrameReport, reserved) == 120);
    assert!(size_of::<LatencyResults>() == 15_400 && align_of::<LatencyResults>() == 8);
    assert!(offset_of!(LatencyResults, reports) == 8);
    assert!(offset_of!(LatencyResults, reserved) == 15_368);
    assert!(version::<LatencyResults>() == 0x1_3C28);
};

/// A structure's version word: its size, and version 1 above it.
const fn version<T>() -> u32 {
    size_of::<T>() as u32 | 1 << 16
}

impl SleepMode {
    fn new(low_latency: bool, boost: bool) -> Self {
        Self {
            version: version::<Self>(),
            low_latency: u8::from(low_latency),
            boost: u8::from(boost),
            minimum_interval_us: 0,
            use_markers: 1,
            use_min_queue_time: 0,
            reserved: [0; 30],
        }
    }
}

struct Api {
    /// The host device (it lives as long as the process), as NVAPI takes it.
    device: usize,
    set_sleep_mode: unsafe extern "C" fn(*mut c_void, *mut SleepMode) -> i32,
    sleep: unsafe extern "C" fn(*mut c_void) -> i32,
    marker: unsafe extern "C" fn(*mut c_void, *mut Marker) -> i32,
    /// Not there with an old driver: Reflex works without it, and the
    /// automatic policy then keeps the sleep.
    latency: Option<unsafe extern "C" fn(*mut c_void, *mut LatencyResults) -> i32>,
}

impl Api {
    /// Gives the driver its low latency mode: NVAPI's status.
    fn give_mode(&self, low_latency: bool, boost: bool) -> i32 {
        let mut mode = SleepMode::new(low_latency, boost);
        // SAFETY: the host device and a structure of the version it names.
        // The mode is the device's: a swap chain made later takes it.
        unsafe { (self.set_sleep_mode)(self.device as *mut c_void, &mut mode) }
    }
}

/// `LARP_REFLEX_CPU_SLEEP`: the driver's sleep while the processor limits
/// the frame rate, through NVAPI only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CpuSleep {
    /// None while [`CpuBound`] says so.
    Auto,
    /// Before every tick.
    Always,
    /// None, whatever the limit.
    Never,
}

fn parse_cpu_sleep(value: &str) -> CpuSleep {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => CpuSleep::Auto,
        "always" => CpuSleep::Always,
        "never" => CpuSleep::Never,
        _ => {
            tracing::warn!( "Invalid LARP_REFLEX_CPU_SLEEP, using auto");
            CpuSleep::Auto
        }
    }
}

fn cpu_sleep_policy() -> CpuSleep {
    static POLICY: OnceLock<CpuSleep> = OnceLock::new();
    *POLICY.get_or_init(|| parse_cpu_sleep(&std::env::var("LARP_REFLEX_CPU_SLEEP").unwrap_or_default()))
}

/// Whether a tick sleeps through NVAPI. `held`: frame generation or a limit
/// paces the frames by this sleep, so it stays in every policy.
const fn should_sleep(policy: CpuSleep, cpu_bound: bool, held: bool) -> bool {
    held || match policy {
        CpuSleep::Auto => !cpu_bound,
        CpuSleep::Always => true,
        CpuSleep::Never => false,
    }
}

/// One presented frame's waits, in microseconds.
#[derive(Clone, Copy, Default)]
struct Load {
    /// The submitting thread stood waiting for the card.
    gpu_wait_us: u64,
    /// Inside the swap chain's `Present`, which blocks on a full queue.
    present_us: u64,
    /// The frame cap's waits.
    paced_us: u64,
}

/// The card's busy share by the driver's reports of its last
/// [`SHARE_FRAMES`] finished frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reading {
    busy: u64,
    /// The newest report's frame, and how many numbers it is behind the last
    /// one presented: counted again at every frame ([`Reading::at`]).
    newest: u64,
    behind: u64,
}

impl Reading {
    /// This reading with `presented` as the last frame presented, while it
    /// still says something of the card.
    fn at(self, presented: u64) -> Result<Self, Unread> {
        // A number never presented wraps to a large distance.
        let behind = presented.wrapping_sub(self.newest);
        if behind > STALE { Err(Unread::Stale(behind)) } else { Ok(Self { behind, ..self }) }
    }
}

/// Why there is no [`Reading`]. The card counts as busy then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unread {
    /// Not asked yet.
    Not,
    NoFunction,
    /// NVAPI's status.
    Refused(i32),
    /// Too few frames finished since the mode was turned on.
    Few,
    /// The newest report is this many frame numbers behind.
    Stale(u64),
    /// The newest report is still this frame's, as at the reading before.
    Frozen(u64),
    /// Our reports out of order or twice for one frame.
    Disordered,
    /// Other markers left too few of our frames or no reliable GPU times.
    Foreign,
    /// A report without the card's times.
    Untimed,
}

/// How far the newest report may be behind the last frame presented. The
/// driver's header wants some 90 frames for its 64 reports, which leaves
/// about this many on their way.
const STALE: u64 = 32;

/// Wait for a full window of our reports so a warm-up with only overlay
/// markers does not use up the session's diagnostic sample.
fn log_foreign(own: &[&FrameReport], foreign: &[&FrameReport]) {
    static LOG: std::sync::Once = std::sync::Once::new();
    LOG.call_once(|| {
        let game = own[own.len() - 1];
        let overlay = foreign.iter().rev().copied().find(|r| r.has_gpu_times()).unwrap_or(foreign[0]);
        tracing::info!(
            own = own.len(),
            timed_own = own.iter().filter(|r| r.has_gpu_times()).count(),
            foreign = foreign.len(),
            timed_foreign = foreign.iter().filter(|r| r.has_gpu_times()).count(),
            own_frame = game.frame,
            own_gpu_start = game.gpu_start,
            own_gpu_end = game.gpu_end,
            own_gpu_active_us = game.gpu_active_us,
            own_gpu_frame_us = game.gpu_frame_us,
            foreign_frame = %format_args!("{:#018x}", overlay.frame),
            foreign_gpu_start = overlay.gpu_start,
            foreign_gpu_end = overlay.gpu_end,
            foreign_gpu_active_us = overlay.gpu_active_us,
            foreign_gpu_frame_us = overlay.gpu_frame_us,
            "Reflex: foreign latency markers in the driver's reports"
        );
    });
}

/// Compare the driver's raw clock with its microsecond fields without
/// assuming increasing end times on the clean path.
fn log_clean_times(previous: &FrameReport, last: &FrameReport) {
    static LOG: std::sync::Once = std::sync::Once::new();
    LOG.call_once(|| {
        tracing::info!(
            frame = last.frame,
            gpu_end_delta = %(i128::from(last.gpu_end) - i128::from(previous.gpu_end)),
            gpu_frame_us = last.gpu_frame_us,
            gpu_end_minus_start = last.gpu_end - last.gpu_start,
            gpu_active_us = last.gpu_active_us,
            "Reflex: clean latency report GPU clock sample"
        );
    });
}

/// The card's busy share from the driver's reports: how long it ran each
/// frame's work, without the gaps inside the frame, against the time from
/// frame to frame. Work sent in many small pieces all through a frame
/// (`LARP_SEND_AS_PREPARED`) keeps something on the queues nearly all the
/// time, so the queues' fences show a busy card where this does not.
///
/// The newest [`WINDOW`] reports have to be good. The share is the mean over
/// up to [`SHARE_FRAMES`], as far back as good reports go on: with the
/// processor at its limit the frames' lengths jitter so much that the mean of
/// only [`WINDOW`] of them shows a busy card every few seconds.
///
/// `since` is the last frame number from before the mode was given.
/// Our ticks can issue numbers ahead of `presented`. Ignore these until
/// their present. Only numbers above `last_issued` must be someone else's.
fn gpu_busy(
    reports: &[FrameReport; REPORTS],
    since: u64,
    presented: u64,
    last_issued: u64,
) -> Result<Reading, Unread> {
    let mut own = [&reports[0]; REPORTS];
    let mut foreign = own;
    let (mut ours, mut others) = (0, 0);
    for r in reports {
        if r.frame > last_issued {
            foreign[others] = r;
            others += 1;
        } else if r.frame > since && r.frame <= presented {
            own[ours] = r;
            ours += 1;
        }
    }
    let (own, foreign) = (&own[..ours], &foreign[..others]);
    let mixed = !foreign.is_empty();
    if own.len() < WINDOW {
        return Err(if mixed { Unread::Foreign } else { Unread::Few });
    }
    if mixed {
        log_foreign(own, foreign);
    }
    let mut from = own.len() - WINDOW;
    let newest = &own[from..];
    if newest.windows(2).any(|pair| pair[0].frame >= pair[1].frame) {
        return Err(Unread::Disordered);
    }
    let timed = |r: &FrameReport| r.has_gpu_times() && (mixed || r.gpu_frame_us != 0);
    if newest.iter().any(|r| !timed(r)) || (mixed && newest.windows(2).any(|pair| pair[0].gpu_end >= pair[1].gpu_end)) {
        return Err(if mixed { Unread::Foreign } else { Unread::Untimed });
    }

    // With other markers, gpu_frame_us can start at the overlay's end.
    // Take one extra end as the start of our first complete interval.
    let limit = SHARE_FRAMES + usize::from(mixed);
    while from > 0 && own.len() - from < limit {
        let older = own[from - 1];
        if older.frame >= own[from].frame || !timed(older) || (mixed && older.gpu_end >= own[from].gpu_end) {
            break;
        }
        from -= 1;
    }
    let last = newest[WINDOW - 1];
    let counted = &own[from + usize::from(mixed)..];
    let span = if mixed {
        // Sum of consecutive end deltas, checked for strict increase above.
        last.gpu_end - own[from].gpu_end
    } else {
        counted.iter().map(|r| u64::from(r.gpu_frame_us)).sum()
    };
    let mut active: u64 = counted.iter().map(|r| u64::from(r.gpu_active_us)).sum();
    // An overlay marking inside Present can be credited with part of our
    // GPU work. Count ends in (anchor, last] unless our report owns that end.
    for r in foreign {
        if r.has_gpu_times()
            && r.gpu_end > own[from].gpu_end
            && r.gpu_end <= last.gpu_end
            && counted.binary_search_by_key(&r.gpu_end, |game| game.gpu_end).is_err()
        {
            active += u64::from(r.gpu_active_us);
        }
    }
    let busy = active * 100 / span;
    let reading = Reading { busy: busy.min(100), newest: last.frame, behind: 0 }.at(presented)?;
    if !mixed {
        log_clean_times(newest[WINDOW - 2], last);
    }
    Ok(reading)
}

/// Why the sleep stays, or comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keeps {
    /// Frame generation or a limit needs it ([`Pacing`]).
    Pacing = 0,
    /// Nothing is known of the card ([`Unread`]).
    Unread = 1,
    GpuBusy = 2,
    GpuWait = 3,
    Present = 4,
    /// The frame cap holds the frames back, whatever the card does.
    Cap = 5,
}

impl Keeps {
    /// Whether the card may be the limit, or is not known not to be.
    const fn card(self) -> bool {
        !matches!(self, Self::Pacing | Self::Cap)
    }
}

/// What a presented frame changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// The ticks go without the sleep from here.
    Begins,
    Ends(Keeps),
}

/// Tells the stretches in which the processor limits the frame rate.
///
/// The waits for the card alone cannot: the title waits for its frame fence
/// by reading its memory, and the driver's sleep keeps the queue short, so
/// the submitting thread seldom waits even with the card at its limit. The
/// card's busy share ([`gpu_busy`]) tells the two apart, and the waits only
/// end a stretch early. Going without the sleep takes [`CpuBound::need`]
/// frames in a row; the sleep is back at the first frame that waits, or
/// once the card was read as busy for [`BUSY_FRAMES`] in a row.
struct CpuBound {
    presents: [u64; WINDOW],
    at: usize,
    /// Frames in a row that let a stretch begin, and how many it takes.
    calm: u32,
    need: u32,
    /// Frames in a row with the card's share at the upper mark of
    /// [`BUSY_PERCENT`].
    busy: u32,
    /// How many more calm frames than busy ones the sleep had since `need`
    /// last changed ([`EASE_FRAMES`]).
    eased: u32,
    /// Frames of the stretch under way, `None` while the tick sleeps.
    without: Option<u32>,
    /// Frames per [`Keeps`] since the last line.
    kept: [u32; 6],
}

/// Frames from one call for the reports to the next.
const WINDOW: usize = 4;
// A mixed window needs at least two ends to measure one interval.
const _: () = assert!(WINDOW >= 2);
/// The frames the card's busy share is a mean of.
const SHARE_FRAMES: usize = 16;
/// More than [`SHARE_FRAMES`]: one long frame with an idle card lowers every
/// share it is part of, and alone must not begin a stretch.
const CALM_FRAMES: u32 = 32;
const _: () = assert!(SHARE_FRAMES <= REPORTS && CALM_FRAMES as usize >= SHARE_FRAMES + 2 * WINDOW);
/// A busy card ends a stretch with the fourth reading in a row that shows it.
/// With the share's own delay the sleep is back about 30 frames after the
/// card became the limit.
const BUSY_FRAMES: u32 = 3 * WINDOW as u32 + 1;
/// A stretch the card ends before this many frames doubles what the next
/// one takes, up to [`CALM_MOST`]: a scene at the edge of both limits does
/// not switch back and forth. The frame cap says nothing of the card, so a
/// stretch it ends costs the next one nothing.
const SHORT_STRETCH: u32 = 240;
const CALM_MOST: u32 = 128;
/// This many more calm frames than busy ones with the sleep halve what the
/// next stretch takes, down to [`CALM_FRAMES`]: a busy scene that is over
/// does not hold back the rest of the session. Busy is from the lower mark of
/// [`BUSY_PERCENT`] here: the driver's sleep leaves gaps, and a card at its
/// limit then often shows only some 90 %.
const EASE_FRAMES: u32 = 128;
/// The card's busy share in percent, and a wait in microseconds: below the
/// first a stretch may begin, from the second on it ends.
const BUSY_PERCENT: [u64; 2] = [88, 96];
const WAIT_US: [u64; 2] = [500, 2_000];
const PRESENT_US: [u64; 2] = [2_000, 5_000];

impl CpuBound {
    const fn new() -> Self {
        Self { presents: [0; WINDOW], at: 0, calm: 0, need: CALM_FRAMES, busy: 0, eased: 0, without: None, kept: [0; 6] }
    }

    /// The mean `Present` of the last [`WINDOW`] frames.
    fn present_us(&self) -> u64 {
        self.presents.iter().sum::<u64>() / WINDOW as u64
    }

    /// What speaks for the sleep at this frame. The cap comes last: with a
    /// busy card too, the card is the reason. In a stretch a busy card alone
    /// has to last ([`BUSY_FRAMES`]), the waits do not.
    fn keeps(&self, load: Load, busy: Option<u64>, held: bool) -> Option<Keeps> {
        let level = usize::from(self.without.is_some());
        if held {
            return Some(Keeps::Pacing);
        }
        let Some(busy) = busy else { return Some(Keeps::Unread) };
        let waits = [
            (load.gpu_wait_us >= WAIT_US[level], Keeps::GpuWait),
            (self.present_us() >= PRESENT_US[level], Keeps::Present),
            (load.paced_us >= WAIT_US[level], Keeps::Cap),
        ]
        .into_iter()
        .find_map(|(over, why)| over.then_some(why));
        if busy < BUSY_PERCENT[level] || (waits.is_none() && level == 1 && self.busy < BUSY_FRAMES) {
            return waits;
        }
        Some(Keeps::GpuBusy)
    }

    /// A frame with the sleep, and what spoke for it. A wait, a pacer or an
    /// unknown card says nothing here.
    fn ease(&mut self, keeps: Option<Keeps>) {
        match keeps {
            None => self.eased += 1,
            Some(Keeps::GpuBusy) => self.eased = self.eased.saturating_sub(1),
            Some(_) => {}
        }
        if self.eased >= EASE_FRAMES {
            self.eased = 0;
            self.need = (self.need / 2).max(CALM_FRAMES);
        }
    }

    /// A frame was presented, with the card's busy share as last read
    /// (`None`: not known). Whether a stretch began or ended with it.
    fn frame(&mut self, load: Load, busy: Option<u64>, held: bool) -> Option<Change> {
        self.presents[self.at] = load.present_us;
        self.at = (self.at + 1) % WINDOW;
        let full = busy.is_some_and(|busy| busy >= BUSY_PERCENT[1]);
        self.busy = if full { self.busy.saturating_add(1) } else { 0 };
        let keeps = self.keeps(load, busy, held);
        if let Some(why) = keeps {
            self.kept[why as usize] += 1;
        }
        let Some(frames) = self.without else {
            self.calm = if keeps.is_none() { self.calm + 1 } else { 0 };
            self.ease(keeps);
            if self.calm < self.need {
                return None;
            }
            self.calm = 0;
            self.without = Some(0);
            return Some(Change::Begins);
        };
        let Some(why) = keeps else {
            let frames = frames.saturating_add(1);
            self.without = Some(frames);
            if frames >= SHORT_STRETCH {
                self.need = CALM_FRAMES;
            }
            return None;
        };
        if why.card() && frames < SHORT_STRETCH {
            self.need = (self.need * 2).min(CALM_MOST);
        }
        self.eased = 0;
        self.without = None;
        Some(Change::Ends(why))
    }
}

/// What the driver's reports are held against, kept with [`super::Row`].
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Stamp {
    /// Counts each time a mode was given to the driver: on, off, or on with
    /// another boost. 0 before the first. Nothing read or concluded in one
    /// generation counts in another.
    generation: u64,
    /// The last frame number given before this generation.
    since: u64,
    /// The highest frame number whose present has begun.
    presented: u64,
}

/// [`CpuBound`] with the driver's reports it goes by, for one generation of
/// the mode ([`Stamp`]).
struct Watch {
    generation: u64,
    bound: CpuBound,
    /// As of the last frame: too old a reading is none, also between two
    /// calls.
    reading: Result<Reading, Unread>,
    /// The newest report's frame at the last usable call.
    seen: u64,
    /// Frames until the reports are read again: one call returns the last
    /// [`REPORTS`], so every [`WINDOW`] frames is enough.
    next: usize,
    /// Reports up to this frame number are from before the generation.
    since: u64,
    /// Since the last line: readings, those that gave a busy share, the sum
    /// of these shares, and the calls' microseconds and the longest.
    readings: u64,
    usable: u64,
    busy_sum: u64,
    read_us: u64,
    read_longest_us: u64,
    /// Kept here: large for the stack of a title's thread.
    results: LatencyResults,
}

static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

impl Watch {
    const fn new() -> Self {
        Self {
            generation: 0,
            bound: CpuBound::new(),
            reading: Err(Unread::Not),
            seen: 0,
            next: 0,
            since: 0,
            readings: 0,
            usable: 0,
            busy_sum: 0,
            read_us: 0,
            read_longest_us: 0,
            results: LatencyResults { version: 0, reports: [FrameReport::ZERO; REPORTS], reserved: [0; 32] },
        }
    }

    /// Starts anew for `generation` (0: for none, with nothing to follow):
    /// nothing measured before, and no report up to `since`, counts in it.
    fn reset(&mut self, generation: u64, since: u64) {
        self.generation = generation;
        self.bound = CpuBound::new();
        self.reading = Err(Unread::Not);
        self.seen = 0;
        self.next = 0;
        self.since = self.since.max(since);
    }

    /// One presented frame: whether a stretch began or ended with it, in
    /// [`Watch::generation`]. `stamp` gives [`super::Row`]' stamp as it is when
    /// asked. The mode can change during the driver's call, so it is asked
    /// again after it, and a reading from across a change is dropped.
    fn frame(&mut self, api: &Api, load: Load, held: bool, stamp: impl Fn() -> Stamp) -> Option<Change> {
        let now = stamp();
        if self.generation != now.generation {
            self.reset(now.generation, now.since);
        }
        if self.due() {
            self.read(api, now.presented);
            let after = stamp();
            if self.generation != after.generation {
                self.reset(after.generation, after.since);
                return None;
            }
        }
        self.reading = self.reading.and_then(|r| r.at(now.presented));
        self.bound.frame(load, self.reading.ok().map(|r| r.busy), held)
    }

    /// One more frame. Whether the reports are read at it.
    fn due(&mut self) -> bool {
        let due = self.next == 0;
        self.next = if due { WINDOW - 1 } else { self.next - 1 };
        due
    }

    /// Reads the reports, with `presented` as the last frame presented.
    fn read(&mut self, api: &Api, presented: u64) {
        let Some(latency) = api.latency else {
            self.reading = Err(Unread::NoFunction);
            return;
        };
        // Nothing of an earlier call is taken for this one's.
        self.results.reports.fill(FrameReport::ZERO);
        self.results.version = version::<LatencyResults>();
        let before = Instant::now();
        // SAFETY: the host device and a structure of the version it names.
        let status = unsafe { latency(api.device as *mut c_void, &mut self.results) };
        let us = before.elapsed().as_micros() as u64;
        self.read_us += us;
        self.read_longest_us = self.read_longest_us.max(us);
        self.readings += 1;
        self.reading = if status == 0 {
            // Read after the call to include numbers issued while it ran.
            gpu_busy(&self.results.reports, self.since, presented, LAST.load(Relaxed).max(presented))
        } else {
            Err(Unread::Refused(status))
        };
        let Ok(reading) = self.reading else { return };
        // A stretch begins only with reports that go on. One under way may
        // outlast a call without a new report, until the last is too old.
        if reading.newest <= self.seen && self.bound.without.is_none() {
            self.reading = Err(Unread::Frozen(reading.newest));
            return;
        }
        self.seen = self.seen.max(reading.newest);
        self.usable += 1;
        self.busy_sum += reading.busy;
    }
}

/// The generation ([`Stamp`]) whose ticks go without the driver's sleep
/// ([`CpuBound`]), 0 for none. It says nothing in any other generation, so a
/// verdict stored late, after the mode changed, has no effect.
static CPU_BOUND: AtomicU64 = AtomicU64::new(0);

/// Whether `verdict` ([`CPU_BOUND`]) is of `generation`.
const fn cpu_bound_in(verdict: u64, generation: u64) -> bool {
    generation != 0 && verdict == generation
}

/// A change to the selected mode starts a new run of driver reports.
/// Pausing only the device's sleep keeps the marker stream alive.
#[derive(Default)]
pub(super) struct Session {
    stamp: Stamp,
    paused: bool,
    present_us: u64,
}

static PACED: AtomicU64 = AtomicU64::new(0);
static WAITED: AtomicU64 = AtomicU64::new(0);
static UNSLEPT: AtomicU64 = AtomicU64::new(0);

impl Session {
    pub(super) fn start(&mut self) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.stamp = Stamp { generation: NEXT.fetch_add(1, Relaxed), since: LAST.load(Relaxed), presented: 0 };
        self.paused = false;
        self.present_us = 0;
        PACED.store(0, Relaxed);
        WAITED.store(0, Relaxed);
    }

    pub(super) fn shown(&mut self, frame: u64, us: u64) {
        self.stamp.presented = self.stamp.presented.max(frame);
        self.present_us = us;
    }

    fn pace(&mut self, api: &Api, boost: bool, policy: CpuSleep, verdict: u64, held: bool) -> bool {
        let sleeps = should_sleep(policy, cpu_bound_in(verdict, self.stamp.generation), held);
        if sleeps == self.paused {
            if api.give_mode(sleeps, sleeps && boost) == 0 {
                self.paused = !sleeps;
            } else {
                COUNTS[4].fetch_add(1, Relaxed);
            }
        }
        !self.paused
    }

    pub(super) fn before_tick(&mut self) -> bool {
        let Some(api) = api() else { return false };
        let sleeps = self.pace(api, GIVEN.load(Relaxed) as u32 == 2, cpu_sleep_policy(), CPU_BOUND.load(Relaxed), held());
        if !sleeps { UNSLEPT.fetch_add(1, Relaxed); }
        sleeps
    }
}

/// A live edit may clear the request while a previously selected pair
/// is still being drawn. Serialize the snapshot with the tick's decision.
#[derive(Default)]
struct Pairs {
    count: Mutex<usize>,
}

pub(in crate::render) struct Pair<'a>(&'a Pairs);

impl Drop for Pair<'_> {
    fn drop(&mut self) {
        *self.0.count.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
    }
}

type Plan = (Option<framegen::Generator>, framegen::Owner);

impl Pairs {
    fn begin(&self, plan: impl FnOnce() -> Plan) -> (Plan, Option<Pair<'_>>) {
        let mut count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        let plan = plan();
        let pair = (plan.0 == Some(framegen::Generator::Fsr)).then(|| {
            *count += 1;
            Pair(self)
        });
        (plan, pair)
    }

    fn held(&self, requested: impl FnOnce() -> bool) -> bool {
        let count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        *count != 0 || requested()
    }
}

static PAIRS: Pairs = Pairs { count: Mutex::new(0) };

pub(in crate::render) fn plan() -> (Plan, Option<Pair<'static>>) {
    if bound() { PAIRS.begin(framegen::plan) } else { (framegen::plan(), None) }
}

fn held() -> bool {
    PAIRS.held(|| framegen::direct_pacing() || xefg::presents())
}

pub(in crate::render) fn paced(us: u64) {
    if bound() && us != 0 { PACED.fetch_add(us, Relaxed); }
}

pub(in crate::render) fn waited(us: u64) {
    if bound() && us != 0 { WAITED.fetch_add(us, Relaxed); }
}

/// Read the driver outside the frame lock. Only the same mode generation
/// can act on this result, even when the menu changes during the query.
pub(in crate::render) fn presented(frame: u64, generating: bool) {
    if frame == 0 || !bound() || cpu_sleep_policy() != CpuSleep::Auto { return; }
    let Some(api) = api() else { return };
    let mut watch = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    let load = {
        let row = row();
        if !row.active || frame <= row.raw.stamp.since { return; }
        Load {
            present_us: row.raw.present_us,
            gpu_wait_us: WAITED.swap(0, Relaxed),
            paced_us: PACED.swap(0, Relaxed),
        }
    };
    let Some(change) = watch.frame(api, load, generating || held(), || row().raw.stamp) else { return };
    let mut row = row();
    if row.active && row.raw.stamp.generation == watch.generation {
        let verdict = if change == Change::Begins { watch.generation } else { 0 };
        CPU_BOUND.store(verdict, Relaxed);
        let boost = GIVEN.load(Relaxed) as u32 == 2;
        let sleeps = row.raw.pace(api, boost, CpuSleep::Auto, verdict, generating || held());
        tracing::info!(?change, sleeps, "Reflex: NVAPI pacing changed");
    }
}

/// The mean of usable readings. A real share can round down to zero.
struct DriverShare {
    sum: u64,
    usable: u64,
}

impl std::fmt::Display for DriverShare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.sum.checked_div(self.usable) {
            Some(percent) => write!(f, "{percent}%"),
            None => f.write_str("unavailable"),
        }
    }
}

/// The log's line of what the automatic policy went by since the last.
pub(super) fn auto_line() {
    if !bound() || cpu_sleep_policy() != CpuSleep::Auto || !row().active {
        return;
    }
    let unslept = UNSLEPT.swap(0, Relaxed);
    let mut watch = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    let [pacing, unread, busy, wait, present, cap] = std::mem::take(&mut watch.bound.kept);
    let readings = std::mem::take(&mut watch.readings);
    let usable = std::mem::take(&mut watch.usable);
    let share = DriverShare { sum: std::mem::take(&mut watch.busy_sum), usable };
    let read_us = std::mem::take(&mut watch.read_us) / readings.max(1);
    let longest_us = std::mem::take(&mut watch.read_longest_us);
    tracing::info!(
        last = ?watch.reading,
        next = watch.bound.need,
        "Reflex auto since the last line: mean driver GPU active/frame time {share} ({usable} of {readings} readings usable, \
         {read_us} us each, the longest {longest_us} us); ticks without a sleep {unslept}; frames that kept the sleep: frame \
         generation or a limit {pacing}, no reading {unread}, a busy GPU {busy}, waits for the GPU {wait}, a blocked present \
         {present}, the frame cap {cap}"
    );
}

#[cfg(test)]
mod tests;
