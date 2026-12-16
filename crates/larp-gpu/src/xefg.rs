//! Intel XeSS frame generation (`LARP_XESS_FG=<2..4>`, the multiplier: 2x to 4x, within what the card offers) from
//! Intel's `libxess_fg.dll` and `libxell.dll` in `LARP_XESS_PATH`, or `xess\` beside `flint-vi.exe`. Off unless
//! `LARP_XESS_FG` is set: nothing is loaded and every entry point below returns at an atomic load.
//!
//! Unlike [`crate::dlssfg`], whose own pacer shows the frames it generates, XeSS FG is a swap chain: Intel's proxy
//! is made in place of ours ([`swap_chain`]) and generates and paces the frames itself at each present. It needs
//! Intel's latency library (XeLL) beside it, whose markers carry each frame's present id. It runs on any DirectX 12
//! card (the point of it on an RTX 20/30 laptop, which has no DLSS frame generation); Intel caps other makes at 2x.
//!
//! Each frame's inputs are the ones the upscaler's dispatch gives frame generation
//! ([`crate::dlssfg::dispatched`]: our copies of its depth and motion vectors, its jitter and motion-vector scale,
//! the camera), tagged on the list that copies the frame into the back buffer ([`tag`]), with the picture before
//! the title's interface as the HUD-less picture: the interface is kept out of the generated frames. Works with any
//! upscaler of the layer's (DLSS, FSR, DittoSR), not with the title's own (no dispatch of ours gives the inputs).
//!
//! Ported from vodka 0.7.6's `xefg.rs` (GPL-3.0, as larp). While Intel's swap chain presents, FSR/DLSS frame
//! generation ([`crate::dlssfg`]), Streamline's ([`crate::slfg`]), AMD's swap chain ([`crate::fsrfg`]) and Reflex
//! ([`crate::reflex`], which XeLL replaces) stay off: one generator, one latency library.

use std::ffi::{CStr, OsStr, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATES, ID3D12CommandQueue, ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::{DXGI_SWAP_CHAIN_DESC1, IDXGIFactory2, IDXGISwapChain3, IDXGISwapChain4};
use windows::core::{GUID, Interface};

type Handle = *mut c_void;
type LogFn = unsafe extern "C" fn(*const c_char, u32, *mut c_void);

const SUCCESS: i32 = 0;
// xefg_swapchain.h, xefg_swapchain_d3d12.h, xell.h (XeSS SDK 3.0).
const INIT_INVERTED_DEPTH: u32 = 1 << 0;
const INIT_HIGH_RES_MV: u32 = 1 << 2;
const INIT_JITTERED_MV: u32 = 1 << 4;
const RES_HUDLESS_COLOR: u32 = 0;
const RES_DEPTH: u32 = 1;
const RES_MOTION_VECTOR: u32 = 2;
const RV_ONLY_NOW: u32 = 1;
const UI_MODE_BACKBUFFER_HUDLESS: u32 = 4;
const LOG_WARNING: u32 = 2;
const XELL_SIMULATION_START: u32 = 0;
const XELL_SIMULATION_END: u32 = 1;
const XELL_RENDERSUBMIT_START: u32 = 2;
const XELL_RENDERSUBMIT_END: u32 = 3;
const XELL_PRESENT_START: u32 = 4;
const XELL_PRESENT_END: u32 = 5;

/// The libraries of Intel's SDK that are loaded, by file name.
const FG_DLL: &str = "libxess_fg.dll";
const XELL_DLL: &str = "libxell.dll";

#[repr(C)]
struct InitParams {
    application_swap_chain: *mut c_void,
    init_flags: u32,
    max_interpolated_frames: u32,
    creation_node_mask: u32,
    visible_node_mask: u32,
    temp_buffer_heap: *mut c_void,
    buffer_heap_offset: u64,
    temp_texture_heap: *mut c_void,
    texture_heap_offset: u64,
    pipeline_library: *mut c_void,
    ui_mode: u32,
}

#[repr(C)]
struct ResourceData {
    kind: u32,
    validity: u32,
    base: [u32; 2],
    size: [u32; 2],
    resource: *mut c_void,
    incoming_state: i32,
}

#[repr(C)]
struct FrameConstants {
    view: [f32; 16],
    projection: [f32; 16],
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    reset_history: u32,
    frame_render_time: f32,
}

#[repr(C)]
#[derive(Default)]
struct PresentStatus {
    frames_presented: u32,
    frame_gen_result: i32,
    is_frame_gen_enabled: u32,
}

#[repr(C)]
#[derive(Default)]
struct Properties {
    required_descriptor_count: u32,
    temp_buffer_heap_size: u64,
    temp_texture_heap_size: u64,
    constant_buffer_size: u64,
    max_supported_interpolations: u32,
}

#[repr(C)]
#[derive(Default)]
struct Version {
    major: u16,
    minor: u16,
    patch: u16,
    reserved: u16,
}

#[repr(C)]
struct SleepParams {
    minimum_interval_us: u32,
    bits: u32,
}

const _: () = {
    assert!(size_of::<InitParams>() == 72);
    assert!(size_of::<ResourceData>() == 40);
    assert!(size_of::<FrameConstants>() == 152);
    assert!(size_of::<Properties>() == 40);
};

struct Api {
    create: unsafe extern "C" fn(*mut c_void, *mut Handle) -> i32,
    set_logging: unsafe extern "C" fn(Handle, u32, LogFn, *mut c_void) -> i32,
    set_latency: unsafe extern "C" fn(Handle, Handle) -> i32,
    init_from_desc: unsafe extern "C" fn(Handle, HWND, *const DXGI_SWAP_CHAIN_DESC1, *const c_void, *mut c_void, *mut c_void, *const InitParams) -> i32,
    swap_chain_ptr: unsafe extern "C" fn(Handle, *const GUID, *mut *mut c_void) -> i32,
    properties: unsafe extern "C" fn(Handle, *mut Properties) -> i32,
    set_interpolated: unsafe extern "C" fn(Handle, u32) -> i32,
    set_enabled: unsafe extern "C" fn(Handle, u32) -> i32,
    tag_resource: unsafe extern "C" fn(Handle, *mut c_void, u32, *const ResourceData) -> i32,
    tag_constants: unsafe extern "C" fn(Handle, u32, *const FrameConstants) -> i32,
    set_present_id: unsafe extern "C" fn(Handle, u32) -> i32,
    last_status: unsafe extern "C" fn(Handle, *mut PresentStatus) -> i32,
    xell_create: unsafe extern "C" fn(*mut c_void, *mut Handle) -> i32,
    xell_sleep_mode: unsafe extern "C" fn(Handle, *const SleepParams) -> i32,
    xell_sleep: unsafe extern "C" fn(Handle, u32) -> i32,
    xell_marker: unsafe extern "C" fn(Handle, u32, u32) -> i32,
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();
static VERSION: OnceLock<String> = OnceLock::new();

/// The multiplier a `LARP_XESS_FG` value asks for: `2` to `4`, with the `x` people put after it, spaces and
/// quotes (as cmd keeps them) ignored. `Ok(0)`: off (no value, `0`, `1` (one picture for each of the title's: none
/// generated), or an off word). `Err`: a value that is none of these, which the caller warns of and reads as off.
fn multiplier_of(value: &str) -> Result<u32, ()> {
    let said = value.trim().trim_matches('"').trim();
    if said.is_empty() {
        return Ok(0);
    }
    let digits = said.trim_end_matches(['x', 'X']).trim_end();
    match digits.parse::<u32>() {
        Ok(0 | 1) => Ok(0),
        Ok(n @ 2..=4) => Ok(n),
        Ok(_) => Err(()),
        Err(_) => match larp_core::switch::on_off(said) {
            Some(false) => Ok(0),
            _ => Err(()),
        },
    }
}

/// [`multiplier_of`] of the variable's value as read, warning of one that is none.
fn multiplier_in(value: Option<&OsStr>) -> u32 {
    let Some(value) = value else { return 0 };
    match value.to_str().map(multiplier_of) {
        Some(Ok(n)) => n,
        _ => {
            tracing::warn!("LARP_XESS_FG: {value:?} is not 2, 3 or 4 (or 0 for off); XeSS frame generation stays off");
            0
        }
    }
}

/// The multiplier asked for (`LARP_XESS_FG`: 2 to 4; anything else: off).
fn asked() -> u32 {
    static ASKED: OnceLock<u32> = OnceLock::new();
    *ASKED.get_or_init(|| multiplier_in(std::env::var_os("LARP_XESS_FG").as_deref()))
}

/// XeSS frame generation is asked for in this run (the upscaler dispatch then gathers its inputs).
pub(crate) fn on() -> bool {
    asked() > 0
}

/// Intel's swap chain presents in this run (made at the swap chain's creation). Read without [`RUNNING`]'s lock: the
/// presenting thread holds it through XeLL's wait ([`sleep`]), and other threads ask this each frame.
pub(crate) fn presents() -> bool {
    PRESENTS.load(Acquire)
}

static PRESENTS: AtomicBool = AtomicBool::new(false);

/// The frames shown to each of the title's while XeSS FG generates now (0: not generating).
static SHOWN_EACH: AtomicU32 = AtomicU32::new(0);
/// If the user asked for a higher multiplier than Intel's SDK allows on this GPU
/// (e.g. 3x/4x on NVIDIA/AMD, where Intel caps `libxess_fg` to 2x), stores the
/// capped multiplier (`> 0`) so the overlay and logs can explain why.
static CAPPED_TO: AtomicU32 = AtomicU32::new(0);
static GENERATED: AtomicU64 = AtomicU64::new(0);

/// For the overlay: XeSS FG's version and the multiplier while it generates.
pub(crate) fn status() -> Option<(String, u32)> {
    let each = SHOWN_EACH.load(Relaxed);
    (each > 1).then(|| (VERSION.get().cloned().unwrap_or_default(), each))
}

/// If XeSS FG was clamped below the requested multiplier (Intel caps non-Intel
/// GPUs at 2x), returns `(requested, active)`.
pub(crate) fn capped() -> Option<(u32, u32)> {
    capped_of(asked(), CAPPED_TO.load(Relaxed))
}

/// [`capped`] of the multiplier asked for and the one stored at the swap chain's creation (0: not capped).
fn capped_of(asked: u32, cap: u32) -> Option<(u32, u32)> {
    (cap > 0 && asked > cap).then_some((asked, cap))
}

/// What the settings menu says of XeSS frame generation: how it stands against what was asked for.
pub(crate) fn status_line() -> String {
    let why = match API.get() {
        Some(Err(why)) => Some(why.as_str()),
        _ => None,
    };
    describe(&Standing {
        why,
        presents: presents(),
        upscaler: crate::dlss::on(),
        shown: status(),
        capped: capped(),
    })
}

/// How XeSS frame generation stands, as [`describe`] takes it.
struct Standing<'a> {
    /// Why Intel's libraries are not there, if they are not.
    why: Option<&'a str>,
    /// Intel's swap chain is the one presenting.
    presents: bool,
    /// The layer's upscaler is on (its dispatch gives the inputs).
    upscaler: bool,
    /// Its version and the pictures shown to each of the title's, while it generates.
    shown: Option<(String, u32)>,
    /// What was asked for and what Intel's SDK allows, if less.
    capped: Option<(u32, u32)>,
}

/// The settings menu's line. Plain English: these lines are not in the translations.
fn describe(standing: &Standing<'_>) -> String {
    if let Some(why) = standing.why {
        return format!("XeSS frame generation is unavailable: {why}.");
    }
    if !standing.presents {
        return "XeSS frame generation starts with the next swap chain; see the log if this stays.".to_owned();
    }
    if !standing.upscaler {
        return larp_core::i18n::text("status.fg_needs_upscaler").to_owned();
    }
    let mut said = match &standing.shown {
        Some((version, each)) => format!("XeSS frame generation {version}: {} for each of the title's, {each} shown.", each - 1),
        None => "XeSS frame generation is on and waits for a frame with its inputs.".to_owned(),
    };
    if let Some((asked, active)) = standing.capped {
        said.push_str(&format!(" {asked}x was asked for, but Intel's SDK offers {active}x on this card (3x and 4x need an Intel Arc)."));
    }
    said
}

/// The folders Intel's libraries are looked for in, in this order: the one `LARP_XESS_PATH` names (alone: what it
/// names is what is meant), else `xess\` beside `flint-vi.exe` and the folder of `flint-vi.exe` itself.
fn library_dirs(named: Option<PathBuf>, exe_dir: Option<&Path>) -> Vec<PathBuf> {
    if let Some(named) = named {
        return vec![named];
    }
    exe_dir.map(|dir| vec![dir.join("xess"), dir.to_path_buf()]).unwrap_or_default()
}

/// The first of `dirs` that holds both libraries (`has` says whether a file is there), else why none does.
fn find_dir(dirs: &[PathBuf], has: impl Fn(&Path) -> bool) -> Result<PathBuf, String> {
    if let Some(found) = dirs.iter().find(|dir| has(&dir.join(FG_DLL)) && has(&dir.join(XELL_DLL))) {
        return Ok(found.clone());
    }
    let looked = dirs.iter().map(|dir| dir.display().to_string()).collect::<Vec<_>>().join(", ");
    Err(format!(
        "{FG_DLL} and {XELL_DLL} are not in {}; put Intel's two DLLs in xess\\ beside flint-vi.exe or name their folder in LARP_XESS_PATH",
        if looked.is_empty() { "any folder (the executable's is not known)" } else { looked.as_str() }
    ))
}

fn resolve_xess_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().ok();
    let dirs = library_dirs(larp_core::config::env_path("LARP_XESS_PATH"), exe.as_deref().and_then(Path::parent));
    find_dir(&dirs, Path::is_file)
}

/// The export `name` of `module`, as the function pointer type `T` it is declared as in Intel's headers.
fn symbol<T: Copy>(module: windows_sys::Win32::Foundation::HMODULE, name: &CStr) -> Result<T, String> {
    const { assert!(size_of::<T>() == size_of::<usize>()) };
    // SAFETY: a loaded module and a terminated name.
    let address = unsafe { windows_sys::Win32::System::LibraryLoader::GetProcAddress(module, name.as_ptr().cast()) }
        .map(|f| f as usize)
        .ok_or_else(|| format!("no {}", name.to_string_lossy()))?;
    // SAFETY: `T` is the pointer-sized `extern "C"` function type of the export, which the SDK's headers give
    // and the callers state; an address is a function pointer's bits.
    Ok(unsafe { std::mem::transmute_copy::<usize, T>(&address) })
}

fn load() -> Result<Api, String> {
    use windows_sys::Win32::System::LibraryLoader::{LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
    let dir = resolve_xess_dir()?;
    let dir = dir.to_string_lossy();
    let open = |name: &str| -> Result<_, String> {
        let path = format!(r"{}\{name}", dir.trim_end_matches(['\\', '/']));
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        // SAFETY: a terminated path.
        let module = unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        if module.is_null() { Err(format!("{path} could not be loaded")) } else { Ok(module) }
    };
    let xell = open(XELL_DLL)?;
    let fg = open(FG_DLL)?;
    let mut v = Version::default();
    let get_version: unsafe extern "C" fn(*mut Version) -> i32 = symbol(fg, c"xefgSwapChainGetVersion")?;
    // SAFETY: room for the answer.
    if unsafe { get_version(&mut v) } == SUCCESS {
        let _ = VERSION.set(format!("{}.{}.{}", v.major, v.minor, v.patch));
    }
    Ok(Api {
        create: symbol(fg, c"xefgSwapChainD3D12CreateContext")?,
        set_logging: symbol(fg, c"xefgSwapChainSetLoggingCallback")?,
        set_latency: symbol(fg, c"xefgSwapChainSetLatencyReduction")?,
        init_from_desc: symbol(fg, c"xefgSwapChainD3D12InitFromSwapChainDesc")?,
        swap_chain_ptr: symbol(fg, c"xefgSwapChainD3D12GetSwapChainPtr")?,
        properties: symbol(fg, c"xefgSwapChainGetProperties")?,
        set_interpolated: symbol(fg, c"xefgSwapChainSetNumInterpolatedFrames")?,
        set_enabled: symbol(fg, c"xefgSwapChainSetEnabled")?,
        tag_resource: symbol(fg, c"xefgSwapChainD3D12TagFrameResource")?,
        tag_constants: symbol(fg, c"xefgSwapChainTagFrameConstants")?,
        set_present_id: symbol(fg, c"xefgSwapChainSetPresentId")?,
        last_status: symbol(fg, c"xefgSwapChainGetLastPresentStatus")?,
        xell_create: symbol(xell, c"xellD3D12CreateContext")?,
        xell_sleep_mode: symbol(xell, c"xellSetSleepMode")?,
        xell_sleep: symbol(xell, c"xellSleep")?,
        xell_marker: symbol(xell, c"xellAddMarkerData")?,
    })
}

fn api() -> Option<&'static Api> {
    match API.get_or_init(load) {
        Ok(api) => Some(api),
        Err(why) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(why, "XeSS frame generation: not loaded; frames are presented as they are");
            }
            None
        }
    }
}

unsafe extern "C" fn log(message: *const c_char, level: u32, _: *mut c_void) {
    if message.is_null() {
        return;
    }
    // SAFETY: the SDK passes a terminated message for the call.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    if level >= 3 {
        tracing::warn!(%text, "XeSS frame generation");
    } else {
        tracing::info!(%text, "XeSS frame generation");
    }
}

/// The running context: XeSS FG's and XeLL's, the present id both carry, the flags it was made with.
struct Running {
    fg: Handle,
    xell: Handle,
    id: u32,
    flags: u32,
    enabled: bool,
    tagged: bool,
    /// The frame id last given to `xellSleep`.
    slept: Option<u32>,
    meter: Meter,
}

/// What a log line every 5 s says of the presents through Intel's swap chain: the times between them, the pictures
/// shown, XeLL's waits, and the frames generation paused for (no inputs, or switched off and on again).
struct Meter {
    start: std::time::Instant,
    last: Option<std::time::Instant>,
    presents: u32,
    shown: u64,
    longest_ms: f32,
    over_50: u32,
    over_100: u32,
    untagged: u32,
    pauses: u32,
    sleep_ms: f64,
    sleep_longest_ms: f32,
}

impl Meter {
    fn new() -> Meter {
        Meter {
            start: std::time::Instant::now(),
            last: None,
            presents: 0,
            shown: 0,
            longest_ms: 0.0,
            over_50: 0,
            over_100: 0,
            untagged: 0,
            pauses: 0,
            sleep_ms: 0.0,
            sleep_longest_ms: 0.0,
        }
    }

    fn presented(&mut self, shown: u32) {
        let now = std::time::Instant::now();
        if let Some(last) = self.last {
            let ms = now.duration_since(last).as_secs_f32() * 1000.0;
            self.longest_ms = self.longest_ms.max(ms);
            self.over_50 += u32::from(ms > 50.0);
            self.over_100 += u32::from(ms > 100.0);
        }
        self.last = Some(now);
        self.presents += 1;
        self.shown += u64::from(shown.max(1));
        let secs = now.duration_since(self.start).as_secs_f64();
        if secs >= 5.0 {
            tracing::info!(
                "XeSS frame generation: {:.1} presents a second, {:.1} pictures shown; between presents longest {:.1} ms, {} over 50 ms, {} over 100 ms; {} without inputs, {} paused; XeLL waited {:.1} ms a present, longest {:.1}",
                f64::from(self.presents) / secs,
                self.shown as f64 / secs,
                self.longest_ms,
                self.over_50,
                self.over_100,
                self.untagged,
                self.pauses,
                self.sleep_ms / f64::from(self.presents.max(1)),
                self.sleep_longest_ms,
            );
            let last = self.last;
            *self = Meter::new();
            self.last = last;
        }
    }
}

// SAFETY: used under the presenter's lock, one thread at a time.
unsafe impl Send for Running {}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn held() -> std::sync::MutexGuard<'static, Option<Running>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Intel's proxy swap chain for `hwnd` in place of a plain one, when XeSS FG is asked for; `None` (asked for or
/// not) leaves the plain one to the caller. Depth inverted, motion vectors at render size without jitter: the
/// title's; a frame of another kind is presented without generation.
///
/// Called again when the title's window is replaced and the swap chain is made anew: what the first call made is
/// let go of first (Intel's SDK offers the layer no call that destroys a context, so the old contexts stay in
/// memory, idle), and the new ones take its place.
pub(crate) fn swap_chain(
    factory: &IDXGIFactory2,
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    hwnd: HWND,
    desc: &DXGI_SWAP_CHAIN_DESC1,
) -> Option<IDXGISwapChain3> {
    if !on() {
        return None;
    }
    PRESENTS.store(false, Release);
    SHOWN_EACH.store(0, Relaxed);
    *held() = None;
    let api = api()?;
    let mut xell = null_mut();
    // SAFETY: the host device and room for the handle.
    if unsafe { (api.xell_create)(device.as_raw(), &mut xell) } != SUCCESS || xell.is_null() {
        tracing::warn!("XeSS frame generation: XeLL could not be made; presenting without it");
        return None;
    }
    // SAFETY: a made XeLL context. Latency reduction on (`bLowLatencyMode`, bit 0): Intel's swap chain generates
    // nothing while it is off ("Frame generation will be disabled if XeLL is not initialized and enabled",
    // xess_fg_developer_guide); each frame id is first given to `xellSleep` ([`sleep`]).
    unsafe { (api.xell_sleep_mode)(xell, &SleepParams { minimum_interval_us: 0, bits: 1 }) };
    let mut fg = null_mut();
    // SAFETY: as above.
    if unsafe { (api.create)(device.as_raw(), &mut fg) } != SUCCESS || fg.is_null() {
        tracing::warn!("XeSS frame generation: not supported on this device; presenting without it");
        return None;
    }
    let flags = INIT_INVERTED_DEPTH;
    let params = InitParams {
        application_swap_chain: null_mut(),
        init_flags: flags,
        // The most the card offers (a fixed number past it is refused: "invalid argument" off Intel cards, which
        // offer one); the multiplier asked is set below within it.
        max_interpolated_frames: u32::MAX,
        creation_node_mask: 0,
        visible_node_mask: 0,
        temp_buffer_heap: null_mut(),
        buffer_heap_offset: 0,
        temp_texture_heap: null_mut(),
        texture_heap_offset: 0,
        pipeline_library: null_mut(),
        ui_mode: UI_MODE_BACKBUFFER_HUDLESS,
    };
    let mut chain = null_mut();
    // SAFETY: live handles; the description, factory and queue outlive the call.
    let code = unsafe {
        (api.set_logging)(fg, LOG_WARNING, log, null_mut());
        (api.set_latency)(fg, xell);
        let code = (api.init_from_desc)(fg, hwnd, desc, null(), queue.as_raw(), factory.as_raw(), &params);
        if code == SUCCESS { (api.swap_chain_ptr)(fg, &IDXGISwapChain4::IID, &mut chain) } else { code }
    };
    if code != SUCCESS || chain.is_null() {
        tracing::warn!(code, "XeSS frame generation: its swap chain could not be made; presenting without it");
        return None;
    }
    let mut props = Properties::default();
    // SAFETY: a made context and room for the answer.
    unsafe { (api.properties)(fg, &mut props) };
    let (interpolated, most) = interpolated_within(asked(), props.max_supported_interpolations);
    let actual = interpolated.saturating_add(1);
    if asked() > most {
        CAPPED_TO.store(actual, Relaxed);
        tracing::warn!(
            asked = asked(),
            most,
            "XeSS frame generation: requested {}x, but Intel libxess_fg caps non-Intel GPUs at {}x (3x/4x require Intel Arc); running at {}x",
            asked(),
            most,
            actual,
        );
    } else {
        CAPPED_TO.store(0, Relaxed);
    }
    // SAFETY: as above.
    unsafe { (api.set_interpolated)(fg, interpolated) };
    // SAFETY: the SDK hands out an IDXGISwapChain4 with a reference for us.
    let swap_chain: IDXGISwapChain3 = match unsafe { IDXGISwapChain4::from_raw(chain) }.cast() {
        Ok(sc) => sc,
        Err(e) => {
            tracing::warn!(error = %e, "XeSS frame generation: swap chain did not cast to IDXGISwapChain3; presenting without it");
            return None;
        }
    };
    tracing::info!(
        version = VERSION.get().map_or("?", String::as_str),
        asked = asked(),
        most,
        multiplier = actual,
        "XeSS frame generation: its swap chain presents (flint-vi.exe stays on Intel's swap chain until it is closed)"
    );
    *held() = Some(Running { fg, xell, id: 0, flags, enabled: false, tagged: false, slept: None, meter: Meter::new() });
    PRESENTS.store(true, Release);
    Some(swap_chain)
}

/// The frames Intel's swap chain is told to interpolate between the title's, for `asked` pictures shown for each of
/// them and the `offered` interpolated frames its SDK allows on the card (Intel's cards offer more than one, other
/// makes one: 2x), and the most pictures the card can show for each (offered plus the title's own).
fn interpolated_within(asked: u32, offered: u32) -> (u32, u32) {
    (asked.saturating_sub(1).min(offered.max(1)), offered.saturating_add(1))
}

/// The init flags a frame's depth and motion vectors need: the ones the context was made with must be those.
fn init_flags(depth_inverted: bool, vectors_jittered: bool, vectors_at_output: bool) -> u32 {
    (if depth_inverted { INIT_INVERTED_DEPTH } else { 0 })
        | (if vectors_jittered { INIT_JITTERED_MV } else { 0 })
        | (if vectors_at_output { INIT_HIGH_RES_MV } else { 0 })
}

fn flat(m: [[f32; 4]; 4]) -> [f32; 16] {
    let mut out = [0.0; 16];
    for (i, row) in m.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(row);
    }
    out
}

const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// The frame's start for XeLL: its wait before the frame, and the first markers of its id.
fn begin_frame(api: &Api, r: &mut Running) {
    sleep(api, r);
    // SAFETY: a live XeLL context; markers of the frame's id.
    unsafe {
        for marker in [XELL_SIMULATION_START, XELL_SIMULATION_END, XELL_RENDERSUBMIT_START] {
            (api.xell_marker)(r.xell, r.id, marker);
        }
    }
    r.tagged = false;
}

/// Tags the frame about to be presented, on `list` (the one that copies it into the back buffer): its depth and
/// motion vectors, `hudless` (the picture before the interface, in `hudless_state`, `size`) and constants.
/// Without inputs (no dispatch of the layer's upscaler this frame) generation pauses.
///
/// Returns the depth and motion vector copies tagged: the caller holds them on the list until it has run. Intel's
/// swap chain records its reads of them into `list` (valid only now), and the copies' other holders (the layer's
/// slot, the title's list that wrote them) may let go of them before this list runs: a new pair is made when the
/// title's textures change size, and the title's list is reset once it has landed, while this one may still wait
/// on the card. Without this hold the card could read freed memory.
#[must_use]
pub(crate) fn tag(
    list: &ID3D12GraphicsCommandList,
    hudless: &ID3D12Resource,
    hudless_state: D3D12_RESOURCE_STATES,
    size: [u32; 2],
) -> Option<[ID3D12Resource; 2]> {
    let mut running = held();
    let r = running.as_mut()?;
    let api = api()?;
    let id = r.id;
    begin_frame(api, r);
    let Some(input) = crate::dlssfg::take_for_xefg() else {
        r.meter.untagged += 1;
        set_enabled(api, r, false);
        return None;
    };
    let want = init_flags(input.depth_inverted, input.vectors_jittered, input.vectors_at_output);
    if want != r.flags {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(made = r.flags, frame = want, "XeSS frame generation: the frame's motion vectors or depth are of another kind; presented as they are (said once)");
        }
        set_enabled(api, r, false);
        return None;
    }
    let tag = |kind: u32, res: &ID3D12Resource, size: [u32; 2], state: D3D12_RESOURCE_STATES| ResourceData {
        kind,
        validity: RV_ONLY_NOW,
        base: [0, 0],
        size,
        resource: res.as_raw(),
        incoming_state: state.0,
    };
    let rest = crate::dlssfg::XEFG_INPUT_STATE;
    let (view, projection) = input.camera.map_or((IDENTITY, IDENTITY), |(v, p)| (flat(v), flat(p)));
    let constants = FrameConstants {
        view,
        projection,
        jitter: input.jitter,
        motion_scale: input.vectors_scale,
        reset_history: u32::from(input.reset || !r.enabled),
        frame_render_time: 0.0,
    };
    let raw = list.as_raw();
    // SAFETY: a live context and an open list; the resources live until the list has run (the caller holds the
    // copies on it, and ours of the HUD-less picture is the caller's too).
    let code = unsafe {
        let mut code = (api.tag_resource)(r.fg, raw, id, &tag(RES_DEPTH, &input.depth, input.vectors_size, rest));
        if code == SUCCESS {
            code = (api.tag_resource)(r.fg, raw, id, &tag(RES_MOTION_VECTOR, &input.vectors, input.vectors_size, rest));
        }
        if code == SUCCESS {
            code = (api.tag_resource)(r.fg, raw, id, &tag(RES_HUDLESS_COLOR, hudless, size, hudless_state));
        }
        if code == SUCCESS {
            code = (api.tag_constants)(r.fg, id, &constants);
        }
        code
    };
    if code != SUCCESS {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(code, "XeSS frame generation: a frame could not be tagged; presented as it is (said once)");
        }
        set_enabled(api, r, false);
        // Some may have been tagged (recorded into the list) before the failure.
        return Some([input.depth, input.vectors]);
    }
    r.tagged = true;
    set_enabled(api, r, true);
    Some([input.depth, input.vectors])
}

/// A frame the caller cannot tag (its picture is drawn at another size than the window's, or adjusted, so the
/// HUD-less picture is not the back buffer's): XeLL's markers all the same, the frame's inputs let go, generation
/// paused for it.
pub(crate) fn skip_frame() {
    let mut running = held();
    let Some(r) = running.as_mut() else { return };
    let Some(api) = api() else { return };
    begin_frame(api, r);
    drop(crate::dlssfg::take_for_xefg());
    r.meter.untagged += 1;
    set_enabled(api, r, false);
}

/// XeLL's wait before the frame of `r.id`, once per id: the first XeLL call with a new id while latency reduction is on.
fn sleep(api: &Api, r: &mut Running) {
    if r.slept != Some(r.id) {
        let started = std::time::Instant::now();
        // SAFETY: a live XeLL context.
        unsafe { (api.xell_sleep)(r.xell, r.id) };
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        r.meter.sleep_ms += f64::from(ms);
        r.meter.sleep_longest_ms = r.meter.sleep_longest_ms.max(ms);
        r.slept = Some(r.id);
    }
}

fn set_enabled(api: &Api, r: &mut Running, on: bool) {
    if r.enabled != on {
        // SAFETY: a live context.
        unsafe { (api.set_enabled)(r.fg, u32::from(on)) };
        r.enabled = on;
        if !on {
            r.meter.pauses += 1;
            SHOWN_EACH.store(0, Relaxed);
        }
    }
}

/// Right before the present call: the frame's id handed to the swap chain.
pub(crate) fn before_present() {
    let running = held();
    // Not running: nothing to load (the loader's "not loaded" line is for a run that asked).
    let Some(r) = running.as_ref() else { return };
    let Some(api) = api() else { return };
    // SAFETY: live contexts.
    unsafe {
        (api.xell_marker)(r.xell, r.id, XELL_RENDERSUBMIT_END);
        (api.set_present_id)(r.fg, r.id);
        (api.xell_marker)(r.xell, r.id, XELL_PRESENT_START);
    }
}

/// Right after the present call: what the present showed.
pub(crate) fn after_present() {
    let mut running = held();
    let Some(r) = running.as_mut() else { return };
    let Some(api) = api() else { return };
    let mut status = PresentStatus::default();
    // SAFETY: live contexts and room for the answer.
    unsafe {
        (api.xell_marker)(r.xell, r.id, XELL_PRESENT_END);
        (api.last_status)(r.fg, &mut status);
    }
    r.id = r.id.wrapping_add(1);
    r.meter.presented(status.frames_presented);
    // The next frame starts here on the presenting thread: XeLL's wait for it.
    sleep(api, r);
    if r.enabled && status.frame_gen_result < 0 {
        // Said for the first few: generation is enabled again at the next tagged frame, so a lasting failure would
        // otherwise say it every other frame.
        static SAID: AtomicU32 = AtomicU32::new(0);
        if SAID.fetch_add(1, Relaxed) < 20 {
            tracing::warn!(result = status.frame_gen_result, "XeSS frame generation: generating failed; paused for this frame");
        }
        set_enabled(api, r, false);
        return;
    }
    if status.frames_presented > 1 {
        if GENERATED.fetch_add(u64::from(status.frames_presented - 1), Relaxed) == 0 {
            tracing::info!(shown = status.frames_presented, "XeSS frame generation: generating");
        }
        SHOWN_EACH.store(status.frames_presented, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_multiplier_is_two_to_four_with_an_optional_x() {
        for (value, expected) in [("2", 2), ("3", 3), ("4", 4), ("2x", 2), ("3X", 3), (" 4x ", 4), ("\"3\"", 3), (" \" 2 \" ", 2)] {
            assert_eq!(multiplier_of(value), Ok(expected), "{value:?}");
        }
    }

    #[test]
    fn no_multiplier_and_one_picture_for_each_are_off_without_a_complaint() {
        for value in ["", "   ", "0", "1", "1x", "off", "OFF", "false", "no", "\"\""] {
            assert_eq!(multiplier_of(value), Ok(0), "{value:?}");
        }
    }

    #[test]
    fn a_value_that_is_no_multiplier_is_an_error_for_the_caller_to_warn_of() {
        for value in ["5", "6x", "100", "-2", "2.5", "abc", "on", "yes", "true", "2 x 2", "x", "99999999999999999999"] {
            assert_eq!(multiplier_of(value), Err(()), "{value:?}");
        }
    }

    #[test]
    fn the_variable_as_read_is_off_unless_it_names_a_multiplier() {
        assert_eq!(multiplier_in(None), 0);
        assert_eq!(multiplier_in(Some(OsStr::new("2"))), 2);
        assert_eq!(multiplier_in(Some(OsStr::new("4x"))), 4);
        assert_eq!(multiplier_in(Some(OsStr::new("7"))), 0);
        assert_eq!(multiplier_in(Some(OsStr::new("on"))), 0);
        assert_eq!(multiplier_in(Some(OsStr::new(""))), 0);
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            // An unpaired surrogate: no text, so off.
            assert_eq!(multiplier_in(Some(&std::ffi::OsString::from_wide(&[0x32, 0xD800]))), 0);
        }
    }

    #[test]
    fn a_named_folder_is_the_only_one_looked_in() {
        let named = PathBuf::from(r"D:\intel");
        assert_eq!(library_dirs(Some(named.clone()), Some(Path::new(r"C:\game\bin"))), vec![named.clone()]);
        assert_eq!(library_dirs(Some(named.clone()), None), vec![named]);
    }

    #[test]
    fn without_a_named_folder_xess_beside_the_exe_comes_before_the_exe_folder() {
        let exe_dir = Path::new(r"C:\game\bin");
        assert_eq!(library_dirs(None, Some(exe_dir)), vec![exe_dir.join("xess"), exe_dir.to_path_buf()]);
        assert!(library_dirs(None, None).is_empty());
    }

    #[test]
    fn a_folder_counts_only_with_both_libraries_in_it() {
        let dirs = [PathBuf::from(r"C:\game\bin\xess"), PathBuf::from(r"C:\game\bin")];
        let only = |present: &'static [&'static str]| {
            move |path: &Path| present.iter().any(|p| Path::new(p) == path)
        };
        // Both in the first.
        let both_in_xess: &[&str] = &[r"C:\game\bin\xess\libxess_fg.dll", r"C:\game\bin\xess\libxell.dll"];
        assert_eq!(find_dir(&dirs, only(both_in_xess)), Ok(dirs[0].clone()));
        // One in the first, both in the second: the second.
        let split: &[&str] = &[
            r"C:\game\bin\xess\libxess_fg.dll",
            r"C:\game\bin\libxess_fg.dll",
            r"C:\game\bin\libxell.dll",
        ];
        assert_eq!(find_dir(&dirs, only(split)), Ok(dirs[1].clone()));
        // The two libraries in different folders are not a folder with both.
        let apart: &[&str] = &[r"C:\game\bin\xess\libxess_fg.dll", r"C:\game\bin\libxell.dll"];
        assert!(find_dir(&dirs, only(apart)).is_err());
    }

    #[test]
    fn the_error_names_what_was_looked_for_and_where() {
        let dirs = [PathBuf::from(r"C:\game\bin\xess"), PathBuf::from(r"C:\game\bin")];
        let said = find_dir(&dirs, |_| false).unwrap_err();
        for part in ["libxess_fg.dll", "libxell.dll", r"C:\game\bin\xess", r"C:\game\bin", "LARP_XESS_PATH"] {
            assert!(said.contains(part), "{part} is not in {said:?}");
        }
        assert!(find_dir(&[], |_| true).unwrap_err().contains("executable"));
    }

    #[test]
    fn intel_cards_offer_what_was_asked_and_other_makes_two_times() {
        // (asked, offered by the SDK) -> (interpolated frames, most pictures shown for each)
        assert_eq!(interpolated_within(2, 1), (1, 2));
        assert_eq!(interpolated_within(4, 1), (1, 2));
        assert_eq!(interpolated_within(3, 3), (2, 4));
        assert_eq!(interpolated_within(4, 3), (3, 4));
        // The SDK said none: still one, as the reference does (a card that offers none refuses the context).
        assert_eq!(interpolated_within(2, 0), (1, 1));
        assert_eq!(interpolated_within(2, u32::MAX), (1, u32::MAX));
    }

    #[test]
    fn a_cap_is_reported_only_when_the_asked_multiplier_is_above_it() {
        assert_eq!(capped_of(4, 2), Some((4, 2)));
        assert_eq!(capped_of(3, 2), Some((3, 2)));
        assert_eq!(capped_of(2, 2), None);
        assert_eq!(capped_of(2, 0), None);
        assert_eq!(capped_of(4, 0), None);
    }

    #[test]
    fn the_init_flags_follow_the_frames_kind() {
        assert_eq!(init_flags(true, false, false), INIT_INVERTED_DEPTH);
        assert_eq!(init_flags(false, false, false), 0);
        assert_eq!(init_flags(true, true, true), INIT_INVERTED_DEPTH | INIT_JITTERED_MV | INIT_HIGH_RES_MV);
        // What the context is made with: inverted depth, motion vectors at render size without jitter.
        assert_eq!(init_flags(true, false, false), INIT_INVERTED_DEPTH);
        assert_ne!(init_flags(true, true, false), INIT_INVERTED_DEPTH);
    }

    #[test]
    fn a_matrix_is_flattened_a_row_after_the_other() {
        let m = [[1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0], [9.0, 10.0, 11.0, 12.0], [13.0, 14.0, 15.0, 16.0]];
        let expected: Vec<f32> = (1..=16).map(|n| n as f32).collect();
        assert_eq!(flat(m).to_vec(), expected);
        assert_eq!(flat([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]), IDENTITY);
    }

    #[test]
    fn nothing_runs_until_the_swap_chain_is_made() {
        // The state of a run that never asked: no swap chain of Intel's, nothing shown, no cap.
        assert!(!presents());
        assert_eq!(status(), None);
        assert_eq!(capped_of(0, CAPPED_TO.load(Relaxed)), None);
    }

    fn standing() -> Standing<'static> {
        Standing { why: None, presents: true, upscaler: true, shown: None, capped: None }
    }

    #[test]
    fn the_status_says_why_the_libraries_are_not_there() {
        let said = describe(&Standing { why: Some("no libxell.dll"), ..standing() });
        assert_eq!(said, "XeSS frame generation is unavailable: no libxell.dll.");
    }

    #[test]
    fn the_status_waits_for_the_swap_chain_then_the_upscaler_then_the_inputs() {
        assert!(describe(&Standing { presents: false, ..standing() }).contains("next swap chain"));
        assert_eq!(
            describe(&Standing { upscaler: false, ..standing() }),
            larp_core::i18n::text("status.fg_needs_upscaler")
        );
        assert!(describe(&standing()).contains("waits for a frame with its inputs"));
    }

    #[test]
    fn the_status_counts_the_pictures_shown_and_the_cap() {
        let said = describe(&Standing { shown: Some(("3.0.1".to_owned(), 2)), ..standing() });
        assert_eq!(said, "XeSS frame generation 3.0.1: 1 for each of the title's, 2 shown.");
        let said = describe(&Standing { shown: Some(("3.0.1".to_owned(), 2)), capped: Some((4, 2)), ..standing() });
        assert!(said.starts_with("XeSS frame generation 3.0.1"), "{said}");
        assert!(said.contains("4x was asked for") && said.contains("offers 2x"), "{said}");
    }
}
