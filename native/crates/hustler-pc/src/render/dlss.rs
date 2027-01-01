// VODKA Continued, 2026-12-28. Apply TAAU scale on the existing picture reset (ce75e9b6).
// VODKA Continued, 2026-12-28. Share skuzadev's DLSS mode, adapter and exposure choices (a7faaf53, 90aeb8ff, 01a10509).
// VODKA Continued, 2026-12-28. Honor the desktop NVIDIA default choice for Sinkleberg's Native Ray Reconstruction (53a195d9).
// VODKA Continued, 2026-12-28. Adapt the Normal RR preset F guard from larp-more-better b72e757d06 via skuzadev (07f9db80, fed3bf99).
// VODKA Continued, 2026-12-28. Preserve jitter from larp-more-better b72e757d06 via skuzadev (8c0a147c).
// VODKA Continued, 2026-12-28. Adapt skuzadev's Series S DLAA guard (bc10254c) to Native's checked render pools.
// VODKA Continued, 2026-12-28. Keep Native image quality preferences editable and report the last recorded upscaling pass.
// VODKA Continued, 2026-12-28. Adapt skuzadev's console-dependent upscaler defaults (8792e784).
// VODKA Continued, 2026-12-28. Make Sinkleberg's Reflex Frame Warp (#452) switchable in Native F10.
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's shared F9 panel and advice (a0c9b4d9, 0f4c4eb4).
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// VODKA Continued, 2026-12-26. Report unavailable NVIDIA settings in the Picture menu.
//! The title's FidelityFX entry points, shared by DLSS, FSR and XeSS.
//! The engine chooses its own upscaler (6) or these entry points (7) at a size reset.
//!
//! The work is recorded in a list by itself ([`super::recorder::Recorder::upscale`]), so nothing of the engine's state has to be set anew.
//! NVIDIA's core is called by pointer from the driver's own library, as in larp-dilih 1.2.2 (GPL-3.0), whose code this is.
#![allow(dead_code)]
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use super::{fsr, xess};

use super::sharpen;
use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList7, ID3D12Device, ID3D12Resource};
use windows::core::Interface;

/// Both sides of the size the engine draws at are multiples of this: it makes targets of a sixteenth of them.
const GRID: i32 = 16;

pub(crate) mod feedback;
pub(super) mod latewarp;
pub(crate) mod raw;
pub(super) mod resolve;
use super::framewarp;

// FidelityFX API constants (`ffx_api.h`, `ffx_upscale.h`).
const FFX_OK: u32 = 0;
const FFX_ERROR: u32 = 1;
const FFX_UNKNOWN_DESCTYPE: u32 = 2;
const FFX_PARAMETER: u32 = 6;
pub(super) const CREATE_UPSCALE: u64 = 0x0001_0000;
const DISPATCH_UPSCALE: u64 = 0x0001_0001;
const QUERY_PHASE_COUNT: u64 = 0x0001_0004;
const QUERY_JITTER_OFFSET: u64 = 0x0001_0005;
const QUERY_GPU_MEMORY: u64 = 0x0001_0008;
/// `FFX_UPSCALE_ENABLE_*` create flags.
const FFX_HDR: u32 = 1 << 0;
const FFX_DISPLAY_RESOLUTION_MV: u32 = 1 << 1;
const FFX_MV_JITTERED: u32 = 1 << 2;
const FFX_DEPTH_INVERTED: u32 = 1 << 3;
const FFX_AUTO_EXPOSURE: u32 = 1 << 5;

// Keep NR inside the NGX module so raw maps and entry points stay private.
#[path = "nr.rs"]
pub(crate) mod nr;

// NGX constants (`nvsdk_ngx_defs.h`).
const NGX_VERSION_API: u32 = 0x15;
const NGX_ENGINE_CUSTOM: i32 = 0;
const NGX_FEATURE_SUPER_SAMPLING: i32 = 1;
/// `NVSDK_NGX_Feature_RayReconstruction`.
const NGX_FEATURE_RAY_RECONSTRUCTION: i32 = 13;
const DLSS_IS_HDR: i32 = 1 << 0;
const DLSS_MV_LOW_RES: i32 = 1 << 1;
const DLSS_MV_JITTERED: i32 = 1 << 2;
const DLSS_DEPTH_INVERTED: i32 = 1 << 3;
const DLSS_AUTO_EXPOSURE: i32 = 1 << 6;
#[path = "../../../../../crates/larp-gpu/src/dlss/sr.rs"]
mod sr;

/// `NVSDK_NGX_SUCCEED`.
fn succeeded(result: u32) -> bool {
    result & 0xFFF0_0000 != 0xBAD0_0000
}

// The core's exports (`nvsdk_ngx.h`; `__cdecl`, the Win64 convention).
type InitProjectId = unsafe extern "C" fn(
    project: *const u8,
    engine: i32,
    engine_version: *const u8,
    data_path: *const u16,
    device: *mut c_void,
    version: u32,
    info: *const CommonInfo,
) -> u32;
type GetParams = unsafe extern "C" fn(out: *mut *mut Params) -> u32;
type DestroyParams = unsafe extern "C" fn(params: *mut Params) -> u32;
type CreateFeature =
    unsafe extern "C" fn(list: *mut c_void, feature: i32, params: *mut Params, handle: *mut *mut c_void) -> u32;
type EvaluateFeature =
    unsafe extern "C" fn(list: *mut c_void, handle: *const c_void, params: *const Params, progress: *const c_void) -> u32;
type ReleaseFeature = unsafe extern "C" fn(handle: *mut c_void) -> u32;
type LogCallback = unsafe extern "C" fn(message: *const u8, level: u32, feature: i32);

/// `NVSDK_NGX_FeatureCommonInfo`.
#[repr(C)]
struct CommonInfo {
    paths: *const *const u16,
    path_count: u32,
    internal: *mut c_void,
    log: Option<LogCallback>,
    log_level: u32,
    other_sinks_off: bool,
}

/// `NVSDK_NGX_Parameter`: a C++ object, its virtual function table first.
#[repr(C)]
struct Params {
    vtable: *const usize,
}

/// Where each `Set` and `Get` overload of `NVSDK_NGX_Parameter` is in its
/// table. Declared: `Set` for u64, f32, f64, u32, i32, D3D11, D3D12,
/// pointer, the same eight `Get`, then `Reset`. MSVC places the overloads
/// of one name in reverse order of declaration; which layout the core has
/// is found at start ([`probe`]).
#[derive(Clone, Copy, Debug)]
struct Layout {
    set_u32: usize,
    set_i32: usize,
    set_f32: usize,
    set_d3d12: usize,
    set_pointer: usize,
    get_u32: usize,
    get_i32: usize,
    get_f32: usize,
    name: &'static str,
}

const LAYOUTS: [Layout; 2] = [
    Layout {
        set_u32: 4,
        set_i32: 3,
        set_f32: 6,
        set_d3d12: 1,
        set_pointer: 0,
        get_u32: 12,
        get_i32: 11,
        get_f32: 14,
        name: "overloads in reverse order",
    },
    Layout {
        set_u32: 3,
        set_i32: 4,
        set_f32: 1,
        set_d3d12: 6,
        set_pointer: 7,
        get_u32: 11,
        get_i32: 12,
        get_f32: 9,
        name: "overloads in declared order",
    },
];

/// A parameter map of NGX's and the layout of its table.
#[derive(Clone, Copy)]
struct Map {
    params: *mut Params,
    layout: Layout,
}

impl Map {
    fn slot(&self, index: usize) -> usize {
        // SAFETY: a live map from the core; its table has 17 entries and
        // every index here is below that.
        unsafe { (*self.params).vtable.add(index).read() }
    }

    fn set_u32(&self, name: &std::ffi::CStr, value: u32) {
        // SAFETY: the table's entry for this overload ([`Layout`]).
        let f: unsafe extern "C" fn(*mut Params, *const u8, u32) =
            unsafe { std::mem::transmute(self.slot(self.layout.set_u32)) };
        // SAFETY: a live map and a terminated name.
        unsafe { f(self.params, name.as_ptr().cast(), value) };
    }

    fn set_i32(&self, name: &std::ffi::CStr, value: i32) {
        // SAFETY: as `set_u32`.
        let f: unsafe extern "C" fn(*mut Params, *const u8, i32) =
            unsafe { std::mem::transmute(self.slot(self.layout.set_i32)) };
        // SAFETY: as `set_u32`.
        unsafe { f(self.params, name.as_ptr().cast(), value) };
    }

    fn set_f32(&self, name: &std::ffi::CStr, value: f32) {
        // SAFETY: as `set_u32`.
        let f: unsafe extern "C" fn(*mut Params, *const u8, f32) =
            unsafe { std::mem::transmute(self.slot(self.layout.set_f32)) };
        // SAFETY: as `set_u32`.
        unsafe { f(self.params, name.as_ptr().cast(), value) };
    }

    fn set_resource(&self, name: &std::ffi::CStr, value: *mut c_void) {
        // SAFETY: as `set_u32`.
        let f: unsafe extern "C" fn(*mut Params, *const u8, *mut c_void) =
            unsafe { std::mem::transmute(self.slot(self.layout.set_d3d12)) };
        // SAFETY: as `set_u32`; NGX holds no reference to the resource.
        unsafe { f(self.params, name.as_ptr().cast(), value) };
    }

    /// `Set(name, void*)`: NGX reads what it points at while it evaluates.
    fn set_pointer(&self, name: &std::ffi::CStr, value: *mut c_void) {
        // SAFETY: as `set_u32`.
        let f: unsafe extern "C" fn(*mut Params, *const u8, *mut c_void) =
            unsafe { std::mem::transmute(self.slot(self.layout.set_pointer)) };
        // SAFETY: as `set_u32`.
        unsafe { f(self.params, name.as_ptr().cast(), value) };
    }

    /// A `Get` overload into eight bytes (wider than any of the kinds read).
    fn get(&self, index: usize, name: &std::ffi::CStr) -> Option<u64> {
        let mut out = 0u64;
        // SAFETY: the table's entry; every overload takes a pointer to at
        // most eight bytes.
        let f: unsafe extern "C" fn(*const Params, *const u8, *mut u64) -> u32 =
            unsafe { std::mem::transmute(self.slot(index)) };
        // SAFETY: a live map, a terminated name and eight writable bytes.
        let result = unsafe { f(self.params, name.as_ptr().cast(), &mut out) };
        succeeded(result).then_some(out)
    }

    fn get_i32(&self, name: &std::ffi::CStr) -> Option<i32> {
        self.get(self.layout.get_i32, name).map(|v| v as u32 as i32)
    }

    fn get_u32(&self, name: &std::ffi::CStr) -> Option<u32> {
        self.get(self.layout.get_u32, name).map(|v| v as u32)
    }
}

/// The core's functions and what init gave.
struct Ngx {
    capability: GetParams,
    nr: Result<nr::Models, &'static str>,
    allocate: GetParams,
    destroy: DestroyParams,
    create: CreateFeature,
    evaluate: EvaluateFeature,
    release: ReleaseFeature,
    layout: Layout,
    preset: Option<u32>,
    without_fp8: bool,
    rr_available: bool,
    rr_preset: u32,
}

// SAFETY: function pointers into the core, and plain values.
unsafe impl Send for Ngx {}
// SAFETY: as above; calls into NGX go under [`LOCK`].
unsafe impl Sync for Ngx {}

static NGX: OnceLock<Ngx> = OnceLock::new();

/// NGX, once [`prepare`] made it ready.
fn ngx() -> Option<&'static Ngx> {
    NGX.get()
}

/// NGX's calls are not thread-safe: every one goes under this.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A UTF-16 string, terminated.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// The folders the registry names for NGX's core, in the order NVIDIA's
/// own loader reads them (`nvsdk_ngx_loader.h`): the driver's keys (a
/// driver installed into the driver store), then the older location, which
/// is the one Wine and Proton set. The loader's first source, a query of
/// the adapter for the same path, is not made.
fn core_folders() -> Vec<String> {
    [
        (r"SYSTEM\CurrentControlSet\Services\nvlddmkm\Parameters\NGXCore", "NGXPath"),
        (r"SYSTEM\CurrentControlSet\Services\nvlddmkm\NGXCore", "NGXPath"),
        (r"SOFTWARE\NVIDIA Corporation\Global\NGXCore", "FullPath"),
    ]
    .into_iter()
    .filter_map(|(key, value)| registry_text(key, value))
    .collect()
}

/// A text value under `HKEY_LOCAL_MACHINE`.
fn registry_text(key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let key = wide(key);
    let value = wide(value);
    let mut buffer = vec![0u16; 1024];
    let mut bytes = (buffer.len() * 2) as u32;
    // SAFETY: terminated strings and a buffer of `bytes` bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..len]))
}

/// Loads NGX's core: from the registry's folders, else by name.
fn load_core() -> Result<(usize, String), String> {
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
    let mut tried = Vec::new();
    let named = core_folders().into_iter().map(|folder| format!(r"{}\_nvngx.dll", folder.trim_end_matches('\\')));
    for path in named.chain(["_nvngx.dll".to_owned(), "nvngx.dll".to_owned()]) {
        let w = wide(&path);
        // SAFETY: a terminated path.
        let module = unsafe { LoadLibraryW(w.as_ptr()) };
        if !module.is_null() {
            return Ok((module as usize, path));
        }
        tried.push(path);
    }
    Err(format!("no NGX core ({})", tried.join(", ")))
}

fn export(module: usize, name: &std::ffi::CStr) -> Result<usize, String> {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    // SAFETY: a loaded module and a terminated name.
    match unsafe { GetProcAddress(module as _, name.as_ptr().cast()) } {
        Some(f) => Ok(f as usize),
        None => Err(format!("the NGX core has no {}", name.to_string_lossy())),
    }
}

/// NGX's own log lines (`LARP_DLSS_LOG=1`).
unsafe extern "C" fn ngx_log(message: *const u8, _level: u32, _feature: i32) {
    if message.is_null() {
        return;
    }
    // SAFETY: NGX passes a terminated string, valid for the call.
    let text = unsafe { std::ffi::CStr::from_ptr(message.cast()) };
    tracing::debug!("NGX: the library says: {}", text.to_string_lossy().trim_end());
}

/// Which layout the core's parameter maps have: an integer and a float set
/// and read back on a map of its own. None if neither layout reads them.
fn probe(allocate: GetParams, destroy: DestroyParams) -> Option<Layout> {
    for layout in LAYOUTS {
        let mut params = std::ptr::null_mut();
        // SAFETY: the core's export; it writes the map's pointer.
        if !succeeded(unsafe { allocate(&mut params) }) || params.is_null() {
            return None;
        }
        let map = Map { params, layout };
        map.set_u32(c"larp.probe.u32", 0x1234_5678);
        map.set_f32(c"larp.probe.f32", 2.5);
        let whole = map.get_u32(c"larp.probe.u32") == Some(0x1234_5678)
            && map.get(layout.get_f32, c"larp.probe.f32").map(|v| v as u32) == Some(2.5f32.to_bits());
        // SAFETY: a map from `allocate`.
        unsafe { destroy(params) };
        if whole {
            return Some(layout);
        }
    }
    None
}

fn preset_name(preset: u32) -> String {
    match preset {
        0 => "NVIDIA default".to_owned(),
        1..=15 => char::from(b'A' + (preset - 1) as u8).to_string(),
        n => n.to_string(),
    }
}


/// Whether DLSS is asked for.
pub(crate) fn wanted() -> bool {
    std::env::var("LARP_PC_DLSS").is_ok_and(|v| v.trim() == "1")
}

const DLSS: u32 = 1;
const FSR: u32 = 2;
const XESS: u32 = 3;
const AUTO: u32 = 4;
static READY: AtomicU32 = AtomicU32::new(0);
static PREPARED: AtomicBool = AtomicBool::new(false);
/// It was made ready, and that did not work.
static REASON: OnceLock<super::Unavailable> = OnceLock::new();

/// Opening F10 must not initialize NGX or commit the pending resolution.
pub(crate) fn dlss_unavailable() -> Option<super::Unavailable> {
    use super::Unavailable::*;
    if !wanted() {
        Some(NotRequested)
    } else if PREPARED.load(Acquire) && !there() {
        Some(REASON.get().copied().unwrap_or(InitFailed))
    } else {
        ngx().is_none().then_some(NotReady)
    }
}

pub(crate) fn switched_off() -> bool {
    ASKED.load(Relaxed) == 0
}

pub(crate) fn there() -> bool {
    if PREPARED.load(Acquire) { READY.load(Relaxed) & (1 << DLSS) != 0 } else { wanted() }
}

pub(crate) fn any() -> bool {
    if PREPARED.load(Acquire) { READY.load(Relaxed) != 0 } else { there() || fsr::installed() || xess::installed() }
}

fn select(asked: u32, ready: u32) -> u32 {
    [DLSS, FSR, XESS].into_iter().find(|&id| (asked == AUTO || asked == id) && ready & (1 << id) != 0).unwrap_or(0)
}

pub(crate) fn menu_backend(asked: u32) -> u32 {
    if asked != AUTO && !PREPARED.load(Acquire) { return asked; }
    frame_backend(asked, READY.load(Acquire), crate::settings::raw_running())
}

/// The upscalers' libraries were looked for: who is not there by now does not come any more.
pub(super) fn prepared() -> bool {
    PREPARED.load(Acquire)
}

/// A DLL on disk alone cannot justify disabling the game's reflection filters.
pub(crate) fn raw_ready() -> bool {
    PREPARED.load(Acquire)
        && REQUEST.load(Acquire) != 0
        && RESETS.load(Acquire) != 0
        && select(ASKED.load(Relaxed), READY.load(Acquire)) == DLSS
        && rr_on()
}

/// Start protecting jitter on request, but keep it until the last external
/// frame is retired. TAAU and Frame Warp capture alone need no override.
pub(crate) fn needs_jitter() -> bool {
    active() || select(ASKED.load(Relaxed), READY.load(Acquire)) != 0
}

fn backend(choice: u64) -> u32 { (choice >> 32) as u32 }

pub(super) fn active() -> bool {
    matches!(backend(TAKEN.load(Acquire)), DLSS | FSR | XESS)
}

pub(super) fn active_dlss() -> bool {
    backend(TAKEN.load(Acquire)) == DLSS
}

static RR: AtomicBool = AtomicBool::new(false);
static RR_PRESET: AtomicU32 = AtomicU32::new(4);

pub(crate) fn choose_rr(value: Option<f64>) {
    RR.store(value == Some(1.0), Relaxed);
}

pub(super) fn rr_requested() -> bool {
    RR.load(Relaxed)
}

fn rr_hint(value: Option<f64>) -> u32 {
    if value == Some(larp_game::settings::RR_NVIDIA_DEFAULT) {
        return 0;
    }
    // Auto stays on D to avoid the night lighting flicker reported with F (#380).
    match value.map(|n| n as u32) {
        Some(n @ 4..=6) => n,
        _ => 4,
    }
}

/// As in Normal, an unknown release cannot establish that F is unsupported.
fn rr_for_driver(preset: u32, driver: Option<u32>) -> u32 {
    if preset == 6 && matches!(driver, Some(1..=57_999)) { 5 } else { preset }
}

pub(crate) fn choose_rr_preset(value: Option<f64>) {
    RR_PRESET.store(rr_hint(value), Relaxed);
}

pub(super) fn rr_on() -> bool {
    rr_requested() && ngx().is_some_and(|ngx| ngx.rr_available)
}

pub(crate) fn rr_there() -> bool {
    // Settings load before the device. Once initialized, the driver also has to agree.
    there() && ngx().map_or_else(|| rr_runtime_present(&folder()), |ngx| ngx.rr_available)
}

pub(super) fn rr_runtime_present(folder: &str) -> bool {
    const DLL: &str = "nvngx_dlssd.dll";
    let name = wide(DLL);
    // SAFETY: a terminated module name. NGX owns loading the feature DLL.
    let loaded = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(name.as_ptr()) };
    !loaded.is_null() || std::path::Path::new(folder).join(DLL).is_file()
        || std::env::current_exe().ok().is_some_and(|exe| exe.with_file_name(DLL).is_file())
}

// Native installs its own pool table and heap before the first settings
// apply. Only that apply can certify the settled back-buffer dimensions.
static BUDGETED: OnceLock<(u32, u32)> = OnceLock::new();
const QUALITY: f32 = 2.0 / 3.0;
const NEAR_NATIVE: f32 = 0.98;

pub(crate) fn approve_output(output: (u32, u32)) {
    let _ = BUDGETED.set(output);
}

fn series_s() -> bool {
    static SMALL: OnceLock<bool> = OnceLock::new();
    *SMALL.get_or_init(|| std::env::var("LARP_CONSOLE").is_ok_and(|v| v.trim().eq_ignore_ascii_case("series-s")))
}

fn eligible(small: bool, id: u32, output: Option<(u32, u32)>) -> bool {
    !small || (id == DLSS && matches!(output,
        Some((1280, 720 | 800) | (1664, 936) | (1680, 1050) | (1920, 1080 | 1200) | (2560, 1440))))
}

// F10 follows the last size the engine supplied, even on a scaled mode.
// Keep the original budget for the renderer so returning to that size
// restores a saved DLAA request without another menu change or reset.
static OBSERVED: AtomicU64 = AtomicU64::new(0);

fn output_key(w: i32, h: i32) -> u64 {
    if w <= 0 || h <= 0 { u64::MAX } else { (w as u64) << 32 | h as u64 }
}

fn matching_budget(approved: Option<(u32, u32)>, observed: u64) -> Option<(u32, u32)> {
    approved.filter(|&(w, h)| observed == 0 || observed == output_key(w as i32, h as i32))
}

fn menu_budget() -> Option<(u32, u32)> {
    matching_budget(BUDGETED.get().copied(), OBSERVED.load(Relaxed))
}

pub(crate) fn native_available() -> bool {
    eligible(series_s(), select(ASKED.load(Relaxed), READY.load(Acquire)), menu_budget())
}

fn resolved_scale(scale: f32, small: bool, id: u32, output: Option<(u32, u32)>) -> f32 {
    if small && scale >= NEAR_NATIVE && (scale != 1.0 || !eligible(small, id, output)) { QUALITY } else { scale }
}

pub(crate) fn taau_scale(scale: f32) -> f32 {
    // A full-resolution DLSS budget does not authorize full-resolution TAAU.
    resolved_scale(scale, series_s(), 0, None)
}

pub(crate) fn taau_status() -> &'static str {
    if choice() == NATIVE_CAPTURE {
        "Frame Warp uses its own render size. Your TAAU scale is saved."
    } else if let Some(reason) = crate::scale::held() {
        reason
    } else if crate::scale::limited() {
        "Series S uses 2/3 for full-resolution TAAU. Your choice is saved."
    } else if crate::scale::pending() {
        "Waiting for the next TAAU picture reset."
    } else {
        ""
    }
}

pub(crate) fn default_mode() -> f32 {
    resolved_scale(usual_scale(), series_s(), select(ASKED.load(Relaxed), READY.load(Acquire)), menu_budget())
}

fn requested_scale() -> f32 {
    match SCALE.load(Relaxed) {
        0 => usual_scale(),
        bits => f32::from_bits(bits),
    }
}

/// Match Normal's default_scale. A valid legacy scale remains the fallback
/// for a profile without an explicit upscaler mode.
fn fallback_scale(series_s: bool, asked: Option<f32>) -> f32 {
    asked.filter(|s| LEAST.contains(s)).unwrap_or(if series_s { QUALITY } else { 0.5 })
}

pub(crate) fn usual_scale() -> f32 {
    static SCALE: OnceLock<f32> = OnceLock::new();
    *SCALE.get_or_init(|| {
        let asked = std::env::var("LARP_PC_DLSS_SCALE").ok().and_then(|v| v.trim().parse::<f32>().ok());
        fallback_scale(series_s(), asked)
    })
}

#[test]
fn series_s_menu_recovers_on_return_to_the_budgeted_output() {
    let approved = Some((1920, 1080));
    for (observed, available) in [
        (0, true), (output_key(1920, 1080), true), (output_key(3840, 2160), false),
        (output_key(1920, 1200), false), (output_key(0, 0), false), (output_key(1920, 1080), true),
    ] {
        let budget = matching_budget(approved, observed);
        assert_eq!(eligible(true, DLSS, budget), available);
        assert_eq!(resolved_scale(1.0, true, DLSS, budget), if available { 1.0 } else { QUALITY });
        assert!(eligible(false, DLSS, budget));
    }
}

#[test]
fn dlaa_checks_the_real_rectangle_in_both_directions() {
    let full = (u64::from(DLSS) << 32) | u64::from(1.0f32.to_bits());
    for (w, h) in [(1280, 720), (1280, 800), (1664, 936), (1680, 1050),
        (1920, 1080), (1920, 1200), (2560, 1440)] {
        let output = [w, h];
        let size = [w as i32, h as i32];
        let approved = Some((w, h));
        assert_eq!(render_size(full, size, true, approved), (size, false));
        assert_eq!(render_size(full, size, false, None), (size, false));
        assert!(dlaa(full, output, true, approved));
        for other in [None, Some((w + 1, h)), Some((w, h + 1))] {
            assert!(!dlaa(full, output, true, other));
            assert_eq!(render_size(full, size, true, other), (size.map(|n| side(n, 2.0 / 3.0)), true));
        }
    }
    assert_eq!(render_size(full, [3840, 2160], true, Some((1920, 1080))), ([2560, 1440], true));
    assert!(!dlaa(full, [3840, 2160], true, Some((3840, 2160))));
    assert!(!dlaa(full, [0, 720], false, None));
    let scaled = (u64::from(DLSS) << 32) | u64::from(QUALITY.to_bits());
    assert!(!dlaa(scaled, [1280, 720], false, None));
    assert!(!dlaa(NATIVE_CAPTURE, [1280, 720], false, None));
    let fsr = (u64::from(FSR) << 32) | u64::from(1.0f32.to_bits());
    assert_eq!(render_size(fsr, [1920, 1080], false, None), ([1920, 1072], false));
}

#[test]
fn ngx_mode_and_reuse_follow_the_active_rectangle_not_the_capacity() {
    let size = [1280, 720];
    let native = FeatureSize::request(size, size, [1920, 1080], false, true);
    assert_eq!((native.quality, native.capacity), (5, size));
    for render in [[1280, 704], [1264, 720], [848, 480]] {
        let sr = FeatureSize::request(render, size, size, false, true);
        assert_eq!((sr.quality, sr.capacity), (2, size));
        assert_ne!(sr, native);
        assert_eq!(FeatureSize::request(render, size, size, true, true).capacity, render);
    }
    assert_eq!(FeatureSize::request(size, size, size, false, false).quality, 2);
    let performance = FeatureSize::request([640, 352], size, size, false, false);
    assert_eq!(performance.quality, 0);
    assert_eq!(performance.capacity, size);
    for (render, output) in [([640, 368], [1920, 1080]), ([1280, 720], [3840, 2160])] {
        let ultra = FeatureSize::request(render, output, output, false, false);
        assert_eq!((ultra.quality, ultra.capacity), (3, render));
        let shifted = [render[0] + 16, render[1]];
        assert!(!ultra.accepts(FeatureSize::request(shifted, output, output, false, false)));
    }
    assert_ne!(performance, FeatureSize::request([848, 480], size, size, false, false));
}

#[test]
fn only_budgets_supported_by_normal_enable_series_s_native_mode() {
    let supported = [(1280, 720), (1280, 800), (1664, 936), (1680, 1050),
        (1920, 1080), (1920, 1200), (2560, 1440)];
    for output in supported.into_iter().map(Some).chain([None, Some((0, 0)), Some((3840, 2160)),
        Some((2560, 1600)), Some((3840, 1080)), Some((5120, 1440))]) {
        for id in [0, DLSS, FSR, XESS] {
            let allowed = id == DLSS && output.is_some_and(|s| supported.contains(&s));
            assert_eq!(eligible(true, id, output), allowed);
            assert_eq!(resolved_scale(1.0, true, id, output), if allowed { 1.0 } else { QUALITY });
            assert!(eligible(false, id, output));
            for scale in [0.33, 0.5, 0.77, 0.979, 0.98, 0.999, 1.0] {
                assert_eq!(resolved_scale(scale, false, id, output), scale);
                if scale < 1.0 {
                    assert_eq!(resolved_scale(scale, true, id, output), if scale < 0.98 { scale } else { QUALITY });
                }
            }
        }
    }
    let output = Some((1920, 1080));
    assert!(eligible(true, select(AUTO, (1 << DLSS) | (1 << FSR)), output));
    assert!(!eligible(true, select(AUTO, 1 << FSR), output));
}

#[test]
fn scale_follows_the_console_unless_the_host_overrides_it() {
    for value in [None, Some(f32::NAN), Some(0.0), Some(1.1)] {
        assert_eq!(fallback_scale(false, value), 0.5);
        assert_eq!(fallback_scale(true, value), 2.0 / 3.0);
    }
    for small in [true, false] {
        for scale in [0.33, 0.5, 0.77, 1.0] {
            assert_eq!(fallback_scale(small, Some(scale)), scale);
        }
    }
}

const LEAST: std::ops::RangeInclusive<f32> = 0.33..=1.0;

/// What the player wants: the backend, and the part of the output's width and height that is drawn, as bits (0: the usual one).
static ASKED: AtomicU32 = AtomicU32::new(AUTO);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static SCALE: AtomicU32 = AtomicU32::new(0);
/// What the engine goes by: [`choice`] as it was when the engine last made its pictures ([`resets`]). All its sizes come out of one such time, so
/// between two of them it hears nothing of a change.
static TAKEN: AtomicU64 = AtomicU64::new(NOTHING);
const NOTHING: u64 = u64::MAX;

/// The option `upscaler`: values from larp-game, default automatic.
pub(crate) fn choose(upscaler: Option<f64>) {
    ASKED.store(upscaler.map_or(AUTO, |v| v as u32), Relaxed);
}

/// The option `upscaler_mode`: the part of the output's width and height.
pub(crate) fn choose_scale(scale: Option<f64>) {
    SCALE.store(scale.map(|s| s as f32).filter(|s| LEAST.contains(s)).map_or(0, f32::to_bits), Relaxed);
}

// Distinct from both the title's own path (0) and DLSS (upper word set).
const NATIVE_CAPTURE: u64 = 1;

fn frame_backend(asked: u32, ready: u32, raw: bool) -> u32 {
    // An unrelated size reset can start before the next frame has had a
    // chance to request stock filtering. It must not switch providers yet.
    if raw { DLSS } else { select(asked, ready) }
}

fn choice() -> u64 {
    let selected = frame_backend(ASKED.load(Relaxed), READY.load(Acquire), crate::settings::raw_running());
    if selected == 0 {
        if framewarp::wants_inputs() {
            return NATIVE_CAPTURE;
        }
        // TAAU uses the title's initializer and its own scale.
        return 0;
    }
    let scale = resolved_scale(requested_scale(), series_s(), selected, BUDGETED.get().copied());
    u64::from(selected) << 32 | u64::from(scale.to_bits())
}

/// What the engine is told: at its first question what is wanted, from then on what its last reset took.
fn taken() -> u64 {
    let wanted = choice();
    TAKEN.compare_exchange(NOTHING, wanted, Relaxed, Relaxed).map_or_else(|taken| taken, |_| wanted)
}

/// Whether DLSS is used, and at which part of the output.
fn used(taken: u64) -> Option<f64> {
    // (Two thirds as a number of 32 bits is a little too much.)
    (taken >> 32 != 0).then(|| (f64::from(f32::from_bits(taken as u32)) * 1e6).round() / 1e6)
}

#[cfg(test)]
fn scale() -> f64 {
    used(taken()).unwrap_or_else(|| if taken() == NATIVE_CAPTURE { 1.0 } else { 2.0 / 3.0 })
}

/// Where the engine keeps that it is to make its pictures anew (0: the place was not hooked, and a change counts from the next start on).
static REQUEST: AtomicUsize = AtomicUsize::new(0);
/// The engine's function that sets its sizes anew, the first of a reset to make anything.
pub(crate) static RESETS: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn request_at(address: usize) {
    REQUEST.store(address, Release);
}

/// In place of that function: from here on the engine hears of the change.
pub(crate) extern "system" fn resets() {
    raw::reset();
    DISPATCH_SIZE.store(0, Relaxed);
    feedback::clear();
    crate::engine::reflections::reset();
    let wanted = choice();
    // Keep the title initializer ready even if a provider fails during setup.
    crate::scale::reset();
    super::mip_bias::set_scale(used(wanted).map(|s| s as f32));
    let previous = TAKEN.swap(wanted, AcqRel);
    if previous != wanted {
        if matches!(backend(previous), DLSS | FSR | XESS) && backend(wanted) == 0 {
            // This also covers automatic fallback after a provider failure.
            crate::settings::upscaler_changed();
        }
        GENERATION.fetch_add(1, Release);
        match used(wanted) {
            Some(scale) => tracing::info!("Upscaler {} at {scale:.4} of the output", backend(wanted)),
            None if wanted == NATIVE_CAPTURE => tracing::info!("frame warp: native resolution without DLSS"),
            None => tracing::info!("Using the game upscaler"),
        }
    }
    // SAFETY: the function whose place this took.
    let engine: extern "system" fn() = unsafe { std::mem::transmute(RESETS.load(Acquire)) };
    engine()
}

/// The engine's render thread begins a frame: if the player wants something else than the engine goes by, it is asked to make its pictures anew. Only
/// here: it looks for the request twice at the end of a frame, and one it finds only the second time lets its other thread build a frame out of
/// what is just being taken away. (Found for the earlier layer, `larp-gpu`'s `dlss.rs`, GPL-3.0.)
pub(crate) fn frame_begins() {
    let request = REQUEST.load(Acquire);
    let taken = TAKEN.load(Relaxed);
    // (Pictures given up at the last change may still lie in the card's memory; there is not room for many sets of them.)
    let raw_reset = crate::settings::raw_frame_begins();
    let wanted = choice();
    let changed = raw_reset || (taken != NOTHING && taken != wanted) || crate::engine::reflections::pending()
        || (wanted == 0 && crate::scale::pending());
    if request != 0 && changed && super::pictures_given_up() < super::GIVEN_UP {
        // SAFETY: a byte of the engine's that its own code sets to 1 for this.
        unsafe { (request as *mut u8).write_volatile(1) };
        if raw_reset {
            crate::settings::raw_reset_requested();
        }
    }
}

/// One side of what the engine draws for a side of the output: on its grid, and no more than that.
fn side(output: i32, scale: f64) -> i32 {
    let lines = (f64::from(output) * scale / f64::from(GRID) + 0.5).floor() as i32;
    lines.min(output / GRID).max(1) * GRID
}

/// Probe every staged provider so a later menu change needs no new hooks.
pub(crate) fn prepare() -> bool {
    super::mip_bias::set_scale(None);
    let Some(card) = super::card::get() else { return false };
    // Hooks are installed only once. Arm a staged Frame Warp now so F10 can
    // enable it later, without starting NGX on a launch that opted out.
    let warp = wanted() && framewarp::installed();
    if wanted() {
        match initialize(&card.device, warp) {
            Ok(said) => tracing::info!("DLSS: {said}"),
            Err(why) => {
                if warp { framewarp::failed(); }
                tracing::warn!("DLSS unavailable: {why}");
            }
        }
    }
    if let Err(why) = fsr::prepare(&card.device) { tracing::warn!("FSR unavailable: {why}"); }
    if let Err(why) = xess::prepare(&card.device) { tracing::warn!("XeSS unavailable: {why}"); }
    let mask = (u32::from(ngx().is_some() && REASON.get().is_none() && wanted()) << DLSS) | (u32::from(fsr::there()) << FSR) | (u32::from(xess::there()) << XESS);
    READY.store(mask, Release);
    PREPARED.store(true, Release);
    mask != 0 || framewarp::prepared()
}

pub(super) fn ready(device: &ID3D12Device) -> Result<String, String> {
    initialize(device, false)
}

pub(super) fn initialize(device: &ID3D12Device, warp: bool) -> Result<String, String> {
    let _held = lock();
    if ngx().is_some() {
        if warp { framewarp::arm(); }
        return Ok("already initialized".into());
    }
    let (module, core) = load_core().inspect_err(|_| {
        let _ = REASON.set(super::Unavailable::MissingRuntime);
    })?;
    let init = export(module, c"NVSDK_NGX_D3D12_Init_ProjectID")?;
    let get_capability = export(module, c"NVSDK_NGX_D3D12_GetCapabilityParameters")?;
    let allocate = export(module, c"NVSDK_NGX_D3D12_AllocateParameters")?;
    let destroy = export(module, c"NVSDK_NGX_D3D12_DestroyParameters")?;
    let create = export(module, c"NVSDK_NGX_D3D12_CreateFeature")?;
    let evaluate = export(module, c"NVSDK_NGX_D3D12_EvaluateFeature")?;
    let release = export(module, c"NVSDK_NGX_D3D12_ReleaseFeature")?;
    // SAFETY: the core's functions, of these signatures (`nvsdk_ngx.h`).
    let (init, get_capability, allocate, destroy, create, evaluate, release) = unsafe {
        (
            std::mem::transmute::<usize, InitProjectId>(init),
            std::mem::transmute::<usize, GetParams>(get_capability),
            std::mem::transmute::<usize, GetParams>(allocate),
            std::mem::transmute::<usize, DestroyParams>(destroy),
            std::mem::transmute::<usize, CreateFeature>(create),
            std::mem::transmute::<usize, EvaluateFeature>(evaluate),
            std::mem::transmute::<usize, ReleaseFeature>(release),
        )
    };
    let folders = model_dirs();
    // Pin every NR model before the first capability probe. Absence of the
    // optional model does not prevent Super Resolution from initializing.
    let (driver, without_fp8, nr) = nr::discover(device, &folders);
    // The core also searches these folders during delayed loads.
    let paths: &'static [*const u16] = Box::leak(folders.iter().map(|folder| {
        Box::leak(wide(folder).into_boxed_slice()).as_ptr()
    }).collect::<Vec<_>>().into_boxed_slice());
    let log = std::env::var("LARP_DLSS_LOG").is_ok_and(|v| v == "1");
    let info: &'static CommonInfo = Box::leak(Box::new(CommonInfo {
        paths: paths.as_ptr(),
        path_count: paths.len() as u32,
        internal: std::ptr::null_mut(),
        log: log.then_some(ngx_log as LogCallback),
        log_level: u32::from(log),
        other_sinks_off: false,
    }));
    let data = wide(&std::env::temp_dir().to_string_lossy());
    const PROJECT: &std::ffi::CStr = c"6e0c1f52-5b0a-4c1e-9d63-2f1a7c9b4d10";
    // SAFETY: the core's function, with texts that end, our device, and what must stay for good.
    let result = unsafe {
        init(PROJECT.as_ptr().cast(), NGX_ENGINE_CUSTOM, c"1.0".as_ptr().cast(), data.as_ptr(), device.as_raw(), NGX_VERSION_API, info)
    };
    if !succeeded(result) {
        return Err(format!("the core does not begin ({result:#x}; {core})"));
    }
    let layout = probe(allocate, destroy).ok_or("the core's parameters are laid out in a way nobody knows")?;
    let mut caps = std::ptr::null_mut();
    // SAFETY: the core's function, which writes the pointer.
    let result = unsafe { get_capability(&mut caps) };
    let ((there, why), rr_available, nr) = if succeeded(result) && !caps.is_null() {
        let map = Map { params: caps, layout };
        let status = (map.get_i32(c"SuperSampling.Available"), map.get_i32(c"SuperSampling.FeatureInitResult"));
        let rr_available = map.get_i32(c"SuperSamplingDenoising.Available") == Some(1)
            && map.get_i32(c"SuperSamplingDenoising.NeedsUpdatedDriver").is_none_or(|v| v == 0)
            && folders.iter().any(|folder| rr_runtime_present(folder));
        let nr = nr.and_then(|models| models.select(&map));
        // SAFETY: the core's own, asked for above.
        unsafe { destroy(caps) };
        (status, rr_available, nr)
    } else if warp {
        ((None, None), false, Err("no capability data"))
    } else {
        return Err(format!("the core does not say what it can do ({result:#x})"));
    };
    if there != Some(1) && !warp {
        let _ = REASON.set(super::Unavailable::NoDlss);
        return Err(format!("not available ({there:?}, {why:?})"));
    }
    if warp && (!wanted() || there != Some(1)) {
        let _ = REASON.set(super::Unavailable::NoDlss);
    }
    let preset = sr::asked_preset(std::env::var("LARP_DLSS_PRESET").ok().as_deref());
    let requested = RR_PRESET.load(Relaxed);
    let rr_preset = rr_for_driver(requested, driver);
    if rr_available && rr_preset != requested && let Some(version) = driver {
        tracing::warn!("DLSS RR: NVIDIA driver {}.{:02} is below 580.00, using preset E instead of F", version / 100, version % 100);
    }
    tracing::info!("DLSS RR: available {rr_available}, preset {}", preset_name(rr_preset));
    let _ = NGX.set(Ngx { capability: get_capability, nr, allocate, destroy, create, evaluate, release, layout, preset, without_fp8, rr_available, rr_preset });
    if warp { framewarp::arm(); }
    let policy = preset.map_or_else(|| "Auto".to_owned(), preset_name);
    Ok(format!("ready ({core}, SR preset {policy})"))
}

/// Where NVIDIA's model is (`nvngx_dlss.dll`): beside the program in `dlss`, unless somebody says otherwise.
pub(super) fn folder() -> String {
    let beside = || std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("dlss").to_string_lossy().into_owned()));
    std::env::var("LARP_DLSS_PATH").ok().filter(|p| {
        !p.trim().is_empty() && !std::path::Path::new(p).file_name().is_some_and(|f| f.eq_ignore_ascii_case("dlss-nr-compat"))
    }).or_else(beside).unwrap_or_else(|| "dlss".into())
}

fn model_dirs() -> Vec<String> {
    let mut dirs = vec![folder()];
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
        && let Some(beside) = parent.join("dlss").to_str()
        && !dirs[0].eq_ignore_ascii_case(beside)
    {
        dirs.push(beside.to_owned());
    }
    dirs
}

/// The engine's functions as they were, and where it says what its libraries can do.
pub(crate) static MODE: AtomicUsize = AtomicUsize::new(0);
pub(crate) static SIZE: AtomicUsize = AtomicUsize::new(0);
static CAPS: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn caps_at(address: usize) {
    CAPS.store(address, Release);
}

/// In place of the engine's choice of the upscaler: AMD's library (7) wherever it would take its own (6) and has what the library needs.
pub(crate) extern "system" fn mode() -> u32 {
    // SAFETY: the function whose place this took; it finds out what there is when it is first called, so that is read behind it.
    let (chosen, caps) = unsafe {
        let engine: extern "system" fn() -> u32 = std::mem::transmute(MODE.load(Acquire));
        (engine(), (CAPS.load(Acquire) as *const u8).read_volatile())
    };
    if matches!(chosen, 6 | 7) && caps & 0x40 != 0 && (used(taken()).is_some() || taken() == NATIVE_CAPTURE) {
        return 7;
    }
    super::mip_bias::set_scale(None);
    if chosen == 7 { 6 } else { chosen }
}

/// A changed output cannot inherit another output's authorization.
fn dlaa(selected: u64, output: [u32; 2], small: bool, approved: Option<(u32, u32)>) -> bool {
    backend(selected) == DLSS && f32::from_bits(selected as u32) == 1.0 && !output.contains(&0)
        && (!small || (approved == Some((output[0], output[1])) && eligible(true, DLSS, approved)))
}

fn render_size(selected: u64, output: [i32; 2], small: bool, approved: Option<(u32, u32)>) -> ([i32; 2], bool) {
    if output.iter().all(|&v| v > 0) && dlaa(selected, output.map(|v| v as u32), small, approved) {
        // DLAA uses the exact output, including 1080-line modes.
        return (output, false);
    }
    let mismatch = small && backend(selected) != 0 && f32::from_bits(selected as u32) == 1.0;
    let scale = if mismatch { f64::from(QUALITY) } else {
        used(selected).unwrap_or_else(|| if selected == NATIVE_CAPTURE { 1.0 } else { f64::from(crate::scale::current()) })
    };
    (output.map(|n| side(n, scale)), mismatch)
}

/// In place of the engine's size for that library, which is the whole output on any console but the smaller one.
pub(crate) extern "system" fn size(of: usize, width: *mut i32, height: *mut i32, out_width: i32, out_height: i32) -> i32 {
    // SAFETY: the function whose place this took, and the two numbers it writes.
    unsafe {
        let engine: extern "system" fn(usize, *mut i32, *mut i32, i32, i32) -> i32 = std::mem::transmute(SIZE.load(Acquire));
        engine(of, width, height, out_width, out_height);
        let selected = taken();
        let ([rendered_w, rendered_h], mismatch) = render_size(
            selected, [out_width, out_height], series_s(), BUDGETED.get().copied());
        let observed = output_key(out_width, out_height);
        if series_s() && OBSERVED.swap(observed, Relaxed) != observed && mismatch {
            tracing::warn!(out_width, out_height, "Series S native mode unavailable for this output. Using Quality.");
        }
        if out_width > 0 && used(selected).is_some() {
            super::mip_bias::set_scale(Some(rendered_w as f32 / out_width as f32));
        }
        if crate::settings::raw_running() {
            raw::render_size([rendered_w as u32, rendered_h as u32]);
        }
        width.write(rendered_w);
        height.write(rendered_h);
        height.read()
    }
}

/// AMD's four functions, as ours.
pub(crate) fn instead(name: &str) -> Option<usize> {
    if !any() && !framewarp::prepared() { return None; }
    Some(match name {
        "ffxCreateContext" => create_context as *const () as usize,
        "ffxDestroyContext" => destroy_context as *const () as usize,
        "ffxDispatch" => dispatch as *const () as usize,
        "ffxQuery" => query as *const () as usize,
        _ => return None,
    })
}

/// DLSS for one pair of sizes.
struct Feature {
    of: u64,
    handle: usize,
    params: usize,
    size: FeatureSize,
}

impl Drop for Feature {
    fn drop(&mut self) {
        let Some(ngx) = NGX.get() else { return };
        let _held = lock();
        // SAFETY: the core's own, which no list uses any more.
        unsafe {
            let result = (ngx.release)(self.handle as *mut c_void);
            if !succeeded(result) {
                tracing::warn!("DLSS: a feature could not be given back ({result:#x})");
            }
            (ngx.destroy)(self.params as *mut Params);
        }
    }
}

/// A fresh history on every backend or size transition, including a trip through the title's own mode.
#[derive(Default)]
struct History {
    generation: Option<u64>,
    fsr: Option<Arc<Mutex<fsr::Context>>>,
    xess: Option<Arc<Mutex<xess::Context>>>,
    valid: bool,
}

impl History {
    fn begin(&mut self, generation: u64, requested: bool) -> bool {
        if self.generation != Some(generation) {
            *self = Self { generation: Some(generation), ..Self::default() };
        }
        let valid = std::mem::take(&mut self.valid);
        requested || !valid
    }
}

/// What the engine made.
struct Context {
    flags: u32,
    most: [u32; 2],
    output: [u32; 2],
    version: Option<u32>,
    history: Mutex<History>,
    features: Mutex<Features>,
}

#[derive(Default)]
struct Features {
    sr: Slot,
    rr: Slot,
    last_rr: Option<bool>,
    last_raw: Option<u64>,
}

#[derive(Default)]
struct Slot {
    feature: Option<Arc<Feature>>,
    /// The sizes there could be none for: not tried again.
    refused: Option<FeatureSize>,
}

fn kind(desc: *const u8) -> u64 {
    // SAFETY: a description of the engine's, which begins with its kind.
    unsafe { desc.cast::<u64>().read_unaligned() }
}

fn read<T: Copy>(desc: *const u8, offset: usize) -> T {
    // SAFETY: a field of the engine's description, as `ffx_upscale.h` lays it out.
    unsafe { desc.add(offset).cast::<T>().read_unaligned() }
}

fn once(said: &'static AtomicBool, say: impl FnOnce()) {
    if !said.swap(true, Relaxed) {
        say();
    }
}

fn unknown(call: &str, kind: u64) -> u32 {
    static SAID: AtomicBool = AtomicBool::new(false);
    once(&SAID, || tracing::warn!("DLSS: the engine wants something of the library that nobody answers: {call}, kind {kind:#x}"));
    FFX_UNKNOWN_DESCTYPE
}

extern "system" fn create_context(context: *mut *mut c_void, desc: *const u8, _: *const c_void) -> u32 {
    if context.is_null() || desc.is_null() {
        return FFX_PARAMETER;
    }
    if kind(desc) != CREATE_UPSCALE {
        return unknown("create", kind(desc));
    }
    // SAFETY: never leave a stale title handle on a failed SDK creation.
    unsafe { context.write(std::ptr::null_mut()) };
    let made = Context {
        flags: read(desc, 0x10), most: read(desc, 0x14), output: read(desc, 0x1c), version: fsr::title_version(desc),
        history: Mutex::default(), features: Mutex::default(),
    };
    if backend(taken()) == FSR {
        let Some(card) = super::card::get() else { return FFX_ERROR };
        let mut history = made.history.lock().unwrap_or_else(PoisonError::into_inner);
        history.begin(GENERATION.load(Acquire), true);
        if let Err(why) = made.make_fsr(&mut history, &card.device) {
            unavailable(FSR, &why);
            return FFX_ERROR;
        }
    }
    // SAFETY: the engine's place for it.
    unsafe { context.write(Box::into_raw(Box::new(made)).cast()) };
    FFX_OK
}

extern "system" fn destroy_context(context: *mut *mut c_void, _: *const c_void) -> u32 {
    if context.is_null() {
        return FFX_PARAMETER;
    }
    // SAFETY: the engine's place, with what `create_context` wrote; it is given back once.
    unsafe {
        let there = context.replace(std::ptr::null_mut()).cast::<Context>();
        if there.is_null() {
            return FFX_PARAMETER;
        }
        drop(Box::from_raw(there));
    }
    FFX_OK
}

/// The library's row of jitters.
fn halton(index: i32, base: i32) -> f32 {
    let (mut f, mut result, mut current) = (1.0f32, 0.0f32, index);
    while current > 0 {
        f /= base as f32;
        result += f * (current % base) as f32;
        current /= base;
    }
    result
}

extern "system" fn query(context: *mut *mut c_void, desc: *mut u8) -> u32 {
    if desc.is_null() {
        return FFX_PARAMETER;
    }
    let desc = desc.cast_const();
    let ask = |size| {
        if context.is_null() { return None; }
        // SAFETY: the engine owns this handle for the duration of the query.
        let ctx = unsafe { context.read().cast::<Context>().as_ref() }?;
        let history = ctx.history.lock().unwrap_or_else(PoisonError::into_inner);
        let fsr = history.fsr.as_ref()?;
        Some(fsr.lock().unwrap_or_else(PoisonError::into_inner).query(desc, size))
    };
    match kind(desc) {
        QUERY_PHASE_COUNT => {
            let (render, display, out): (u32, u32, *mut i32) = (read(desc, 0x10), read(desc, 0x14), read(desc, 0x18));
            if render == 0 || out.is_null() {
                return FFX_PARAMETER;
            }
            if let Some(code) = ask(0x20) { return code; }
            // SAFETY: the engine's place for the answer.
            unsafe { out.write((8.0f32 * (display as f32 / render as f32).powi(2)) as i32) };
            FFX_OK
        }
        QUERY_JITTER_OFFSET => {
            let (index, count): (i32, i32) = (read(desc, 0x10), read(desc, 0x14));
            let (x, y): (*mut f32, *mut f32) = (read(desc, 0x18), read(desc, 0x20));
            if count <= 0 || x.is_null() || y.is_null() {
                return FFX_PARAMETER;
            }
            if taken() == NATIVE_CAPTURE {
                // SAFETY: the engine's two checked output pointers.
                unsafe { x.write(0.0); y.write(0.0); }
                return FFX_OK;
            }
            if let Some(code) = ask(0x28) { return code; }
            let i = index.rem_euclid(count) + 1;
            // SAFETY: as above.
            unsafe {
                x.write(halton(i, 2) - 0.5);
                y.write(halton(i, 3) - 0.5);
            }
            FFX_OK
        }
        QUERY_GPU_MEMORY => {
            let out: *mut [u64; 2] = read(desc, 0x10);
            if out.is_null() {
                return FFX_PARAMETER;
            }
            if let Some(code) = ask(0x18) { return code; }
            // SAFETY: as above.
            unsafe { out.write_unaligned([0; 2]) };
            FFX_OK
        }
        other => unknown("query", other),
    }
}

/// The mode for how much of the output is drawn.
fn quality(ratio: f32) -> i32 {
    match ratio {
        r if r >= 0.98 => 5,
        r if r >= 0.65 => 2,
        r if r >= 0.57 => 1,
        r if r >= 0.49 => 0,
        _ => 3,
    }
}

/// Match Normal's feature request. The allocated ceiling may equal the
/// output even when the current frame is a much smaller SR subrectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FeatureSize {
    capacity: [u32; 2],
    output: [u32; 2],
    quality: i32,
    auto_exposure: bool,
}

impl FeatureSize {
    fn request(render: [u32; 2], output: [u32; 2], maximum: [u32; 2], rr: bool, allow_dlaa: bool) -> Self {
        let quality = match quality(render[0] as f32 / output[0].max(1) as f32) {
            5 if !allow_dlaa || render != output => 2,
            mode => mode,
        };
        // NGX rejected an output-sized feature at Ultra Performance on
        // RTX 3060 at both 1080p and 4K. Use the exact tiled input there.
        let capacity = if rr || matches!(quality, 3 | 5) { render } else {
            std::array::from_fn(|i| maximum[i].min(output[i]).max(render[i]))
        };
        Self { capacity, output, quality, auto_exposure: false }
    }

    fn for_sr(self, asked: Option<u32>, without_fp8: bool, flags: u32, has_texture: bool) -> Self {
        let preset = sr::sr_preset(asked, without_fp8, self.quality);
        let auto_exposure = flags & FFX_AUTO_EXPOSURE != 0 || !has_texture || sr::needs_auto_exposure(preset);
        Self { auto_exposure, ..self }
    }

    // As in Normal, an automatic feature can keep its history if the
    // texture returns. A manual feature needs replacing if it disappears.
    fn accepts(self, request: Self) -> bool {
        self.output == request.output && self.capacity == request.capacity && self.quality == request.quality
            && (self.auto_exposure || !request.auto_exposure)
    }
}

fn make(ngx: &Ngx, flags: u32, list: *mut c_void, size: FeatureSize, of: u64, rr: bool) -> Result<Feature, String> {
    let mut params = std::ptr::null_mut();
    // SAFETY: the core's function, which writes the pointer.
    let result = unsafe { (ngx.allocate)(&mut params) };
    if !succeeded(result) || params.is_null() {
        return Err(format!("no parameters ({result:#x})"));
    }
    let map = Map { params, layout: ngx.layout };
    let FeatureSize { capacity: render, output, quality, auto_exposure } = size;
    let preset = if rr { ngx.rr_preset } else { sr::sr_preset(ngx.preset, ngx.without_fp8, quality) };
    let has = |flag: u32| flags & flag != 0;
    let mut create = 0;
    for (on, flag) in [
        (has(FFX_HDR), DLSS_IS_HDR),
        (!has(FFX_DISPLAY_RESOLUTION_MV), DLSS_MV_LOW_RES),
        (has(FFX_MV_JITTERED), DLSS_MV_JITTERED),
        (has(FFX_DEPTH_INVERTED), DLSS_DEPTH_INVERTED),
        (auto_exposure, DLSS_AUTO_EXPOSURE),
    ] {
        create |= if on { flag } else { 0 };
    }
    map.set_u32(c"CreationNodeMask", 1);
    map.set_u32(c"VisibilityNodeMask", 1);
    map.set_u32(c"Width", render[0]);
    map.set_u32(c"Height", render[1]);
    map.set_u32(c"OutWidth", output[0]);
    map.set_u32(c"OutHeight", output[1]);
    map.set_i32(c"PerfQualityValue", quality);
    map.set_i32(c"DLSS.Feature.Create.Flags", create);
    map.set_i32(c"DLSS.Enable.Output.Subrects", 0);
    map.set_i32(c"FreeMemOnReleaseFeature", 1);
    let feature_id = if rr {
        map.set_i32(c"DLSS.Denoise.Mode", 1);
        map.set_u32(c"DLSS.Roughness.Mode", 1);
        map.set_u32(c"DLSS.Use.HW.Depth", 1);
        for hint in [
            c"RayReconstruction.Hint.Render.Preset.DLAA",
            c"RayReconstruction.Hint.Render.Preset.Quality",
            c"RayReconstruction.Hint.Render.Preset.Balanced",
            c"RayReconstruction.Hint.Render.Preset.Performance",
            c"RayReconstruction.Hint.Render.Preset.UltraPerformance",
            c"RayReconstruction.Hint.Render.Preset.UltraQuality",
        ] {
            map.set_u32(hint, preset);
        }
        NGX_FEATURE_RAY_RECONSTRUCTION
    } else {
        for hint in [
            c"DLSS.Hint.Render.Preset.DLAA",
            c"DLSS.Hint.Render.Preset.Quality",
            c"DLSS.Hint.Render.Preset.Balanced",
            c"DLSS.Hint.Render.Preset.Performance",
            c"DLSS.Hint.Render.Preset.UltraPerformance",
            c"DLSS.Hint.Render.Preset.UltraQuality",
        ] {
            map.set_u32(hint, preset);
        }
        NGX_FEATURE_SUPER_SAMPLING
    };
    let mut handle = std::ptr::null_mut();
    // SAFETY: a list that is being recorded, the core's parameters, and a place for the answer.
    let result = unsafe { (ngx.create)(list, feature_id, params, &mut handle) };
    if !succeeded(result) || handle.is_null() {
        // SAFETY: the core's own, from above.
        unsafe { (ngx.destroy)(params) };
        return Err(format!("no feature ({result:#x})"));
    }
    tracing::info!("DLSS feature {feature_id}: {}x{} becomes {}x{}, mode {quality}, preset {}, flags {create:#x}", render[0], render[1], output[0], output[1], preset_name(preset));
    Ok(Feature { handle: handle as usize, params: params as usize, size, of })
}

/// Pictures DLSS made, and those it did not.
static MADE: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);

// VODKA Continued, 2026-12-27. Feed the shared F9 resolution badge from the actual dispatch.
// Pack the four D3D12 texture dimensions together so a resize never tears the reading.
static DISPATCH_SIZE: AtomicU64 = AtomicU64::new(0);

fn packed_size([rw, rh]: [u32; 2], [ow, oh]: [u32; 2]) -> u64 {
    let sizes = [rw, rh, ow, oh];
    if sizes.iter().any(|&n| n == 0 || n > u32::from(u16::MAX)) {
        return 0;
    }
    sizes.into_iter().fold(0, |packed, n| (packed << 16) | u64::from(n))
}

fn unpacked_size(packed: u64) -> Option<([u32; 2], [u32; 2])> {
    let [rw, rh, ow, oh] = [48, 32, 16, 0].map(|shift| (packed >> shift) as u16 as u32);
    (packed != 0).then_some(([rw, rh], [ow, oh]))
}

pub(crate) fn dispatch_sizes() -> Option<([u32; 2], [u32; 2])> {
    active().then(|| unpacked_size(DISPATCH_SIZE.load(Relaxed))).flatten()
}

#[test]
fn the_hud_keeps_each_resolution_pair_together() {
    let (render, output) = ([1280, 720], [1920, 1080]);
    assert_eq!(unpacked_size(packed_size(render, output)), Some((render, output)));
    assert_eq!(unpacked_size(packed_size([0, 720], output)), None);
    assert_eq!(unpacked_size(packed_size(render, [1 << 16, 1080])), None);
}

/// What the log says of it now and then; nothing: it is not in use.
pub(crate) fn line() -> Option<String> {
    if !any() && !framewarp::wants_inputs() { return None; }
    Some(format!("Upscaler: {} pictures made, {} not", MADE.load(Relaxed), FAILED.load(Relaxed)))
}

fn failed(why: &str) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    FAILED.fetch_add(1, Relaxed);
    if SAID.fetch_add(1, Relaxed) < 8 {
        tracing::warn!("Upscaler: a picture is not made: {why}");
    }
}

/// The textures of one picture: colour, depth, motion, what it is lit by (if the engine says), and where it goes.
pub(crate) struct Given<'a> {
    pub(super) keep: Option<Arc<dyn Send + Sync>>,
    pub(super) copies: Option<Arc<super::framegen::Copies>>,
    pub(super) scene: Option<Box<super::framegen::Inputs>>,
    pub(super) reactive: Option<&'a ID3D12Resource>,
    pub(super) transparency: Option<&'a ID3D12Resource>,
    pub(crate) device: &'a ID3D12Device,
    pub(super) sharpen: Option<Arc<sharpen::Flight>>,
    pub(crate) color: &'a ID3D12Resource,
    pub(crate) depth: &'a ID3D12Resource,
    pub(crate) motion: &'a ID3D12Resource,
    pub(crate) exposure: Option<&'a ID3D12Resource>,
    pub(crate) output: &'a ID3D12Resource,
    pub(super) guides: Option<Arc<super::rr::Guides>>,
}

impl Given<'_> {
    pub(super) fn prepare(&mut self, size: [u32; 2], hdr: bool) {
        self.sharpen = sharpen::prepare_dlss_target(self.device, self.output, size, hdr);
    }

    pub(super) fn target(&self) -> &ID3D12Resource {
        self.sharpen.as_ref().map_or(self.output, |flight| &flight.src)
    }
}

fn unavailable(id: u32, why: &str) {
    if id == DLSS {
        crate::settings::stand_down_raw("DLSS could not produce a picture.");
    }
    READY.fetch_and(!(1 << id), AcqRel);
    failed(why);
    // frame_begins requests a safe size reset to the next available choice.
}

impl Context {
    fn make_fsr(&self, history: &mut History, device: &ID3D12Device) -> Result<(), String> {
        let context = fsr::Context::new(device, self.flags, self.most, self.output, self.version)?;
        history.fsr = Some(Arc::new(Mutex::new(context)));
        Ok(())
    }

    fn record(&self, history: &mut History, id: u32, device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, given: &mut Given, mut d: fsr::DispatchUpscale) -> Result<(), String> {
        if d.render.contains(&0) || d.upscale.contains(&0)
            || (0..2).any(|i| d.render[i] > self.most[i] || d.upscale[i] > self.output[i])
        {
            return Err("upscale dimensions outside the created context".into());
        }
        if id == FSR {
            if history.fsr.is_none() { self.make_fsr(history, device)?; }
            let runtime = history.fsr.as_ref().expect("created above");
            given.keep = Some(runtime.clone());
            runtime.lock().unwrap_or_else(PoisonError::into_inner).dispatch(list, given, d)
        } else {
            let exposure = given.exposure.is_some();
            if !history.xess.as_ref().is_some_and(|runtime| runtime.lock().unwrap_or_else(PoisonError::into_inner).matches(self.flags, exposure, &d)) {
                let context = xess::Context::new(device, self.flags, exposure, d.render, d.upscale)?;
                history.xess = Some(Arc::new(Mutex::new(context)));
                d.reset = 1;
            }
            let runtime = history.xess.as_ref().expect("created above");
            given.keep = Some(runtime.clone());
            runtime.lock().unwrap_or_else(PoisonError::into_inner).dispatch(list, given, d)
        }
    }
}

extern "system" fn dispatch(context: *mut *mut c_void, desc: *const u8) -> u32 {
    if context.is_null() || desc.is_null() {
        return FFX_PARAMETER;
    }
    if kind(desc) != DISPATCH_UPSCALE {
        return unknown("dispatch", kind(desc));
    }
    // SAFETY: the engine's place, with what `create_context` wrote, which is there until the engine gives it back.
    let Some(ctx) = (unsafe { context.read().cast::<Context>().as_ref() }) else { return FFX_PARAMETER };
    let id = backend(taken());
    if taken() != NATIVE_CAPTURE && (id == 0 || READY.load(Acquire) & (1 << id) == 0) { return FFX_ERROR; }
    let mut history = ctx.history.lock().unwrap_or_else(PoisonError::into_inner);
    let mut d: fsr::DispatchUpscale = read(desc, 0);
    let reset = history.begin(GENERATION.load(Acquire), d.reset != 0);
    d.reset = u8::from(reset);
    let list = d.command_list as usize;
    let mut objects = d.resources.map(|r| r.resource as usize);
    if id != FSR && !(id == DLSS && crate::settings::raw_running()) { objects[4..6].fill(0); }
    let (jitter, motion_scale, render, output) = (d.jitter, d.vectors_scale, d.render, d.upscale);
    let (milliseconds, before_exposure) = (d.frame_ms, d.pre_exposure);
    if output[0] > 0 {
        super::mip_bias::set_scale(Some(render[0] as f32 / output[0] as f32));
    }
    let has = |flag: u32| ctx.flags & flag != 0;
    let said = super::framegen::Said {
        render,
        frame_ms: milliseconds,
        motion_size: if has(FFX_DISPLAY_RESOLUTION_MV) { output } else { render },
        motion_scale,
        jitter,
        reset,
        planes: d.planes,
        fov: d.fov,
        depth_inverted: has(FFX_DEPTH_INVERTED),
        motion_jittered: has(FFX_MV_JITTERED),
    };
    let mut copies = None;
    let mut result = Err("nothing was recorded".to_owned());
    let mut pass = feedback::Pass::default();
    let rr = (id == DLSS && rr_on()).then_some(super::rr::Request { size: render, output, reset, jitter });
    let recorded = super::hooks::upscale(list, objects, rr, |list: &ID3D12GraphicsCommandList7, given: &mut Given| {
        let capture = taken() == NATIVE_CAPTURE;
        if !capture {
            given.prepare(output, ctx.flags & FFX_HDR != 0);
            pass.filter = given.sharpen.as_ref().map(|flight| flight.mode());
        }
        if capture || framewarp::wants_inputs() || super::framegen::on() || nr::active() {
            // SAFETY: an open list both are at home for, which keeps them.
            copies = unsafe { super::framegen::copies(list, given.depth, given.motion) }.inspect_err(|why| failed(why)).ok();
            given.copies = copies.clone();
        }
        let mut dispatch = || {
            if capture {
                result = (|| {
                    let copies = copies.as_ref().ok_or("no scene inputs")?;
                    let device = &super::card::get().ok_or("no device")?.device;
                    if copies.resolve.get().is_none() {
                        let _ = copies.resolve.set(resolve::Pass::new(device)?);
                    }
                    copies.resolve.get().ok_or("no resolve pass")?.record(device, list, given, render, output)
                })();
                return;
            }
            if id != DLSS {
                if let Some(card) = super::card::get() {
                    result = ctx.record(&mut history, id, &card.device, list, given, d);
                }
                return;
            }
            let Some(ngx) = ngx() else { return };
            let picture = Picture {
                render, output, reset, jitter, motion_scale, milliseconds, before_exposure,
                matrices: given.guides.as_ref().and_then(|guides| {
                    guides.raw.as_ref().map(|g| g.matrices).or_else(|| super::framegen::rr_matrices(&said))
                }),
            };
            result = evaluate(ngx, ctx, list, given, &picture).map(|rr| pass.rr = rr);
        };
        dispatch();
        if result.is_ok() {
            given.scene = copies.take().map(|c| super::framegen::recorded(c, said));
        }
    });
    match recorded.and(result) {
        Ok(()) => {
            history.valid = true;
            if taken() != NATIVE_CAPTURE {
                DISPATCH_SIZE.store(packed_size(render, output), Relaxed);
                pass.recorded(id);
                MADE.fetch_add(1, Relaxed);
            }
            FFX_OK
        }
        Err(why) => {
            feedback::clear();
            DISPATCH_SIZE.store(0, Relaxed);
            ctx.features.lock().unwrap_or_else(PoisonError::into_inner).last_rr = None;
            if id == 0 { framewarp::failed(); } else { unavailable(id, &why); }
            FFX_ERROR
        }
    }
}

impl Slot {
    fn ensure(&mut self, ngx: &Ngx, ctx: &Context, list: &ID3D12GraphicsCommandList7, render: [u32; 2], output: [u32; 2], rr: bool, has_exposure: bool) -> Result<bool, String> {
        let of = taken();
        let size = FeatureSize::request(render, output, ctx.most, rr,
            dlaa(of, output, series_s(), BUDGETED.get().copied()));
        let size = if rr { size } else {
            size.for_sr(ngx.preset, ngx.without_fp8, ctx.flags, has_exposure)
        };
        if self.feature.as_ref().is_some_and(|f| f.of == of && f.size.accepts(size)) {
            return Ok(false);
        }
        if self.refused == Some(size) {
            return Err("there is no feature for this size".into());
        }
        drop(self.feature.take());
        let _held = lock();
        match make(ngx, ctx.flags, list.as_raw(), size, of, rr) {
            Ok(feature) => {
                self.feature = Some(Arc::new(feature));
                self.refused = None;
                Ok(true)
            }
            Err(why) => {
                self.refused = Some(size);
                Err(why)
            }
        }
    }
}

fn history_reset(last_rr: Option<bool>, rr: bool, reset: bool, made: bool) -> bool {
    reset || made || last_rr != Some(rr)
}

struct Picture {
    render: [u32; 2],
    output: [u32; 2],
    reset: bool,
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    milliseconds: f32,
    before_exposure: f32,
    matrices: Option<[[[f32; 4]; 4]; 2]>,
}

impl Picture {
    fn parameters(&self, map: &Map, rr: bool) {
        if rr {
            let matrix = |i: usize| self.matrices.as_ref().map_or(std::ptr::null_mut(), |m| m[i].as_ptr().cast_mut().cast());
            map.set_pointer(c"WorldToViewMatrix", matrix(0));
            map.set_pointer(c"ViewToClipMatrix", matrix(1));
        }
        map.set_f32(c"Jitter.Offset.X", self.jitter[0]);
        map.set_f32(c"Jitter.Offset.Y", self.jitter[1]);
        map.set_f32(c"MV.Scale.X", self.motion_scale[0]);
        map.set_f32(c"MV.Scale.Y", self.motion_scale[1]);
        map.set_f32(c"Sharpness", 0.0);
        map.set_u32(c"DLSS.Render.Subrect.Dimensions.Width", self.render[0]);
        map.set_u32(c"DLSS.Render.Subrect.Dimensions.Height", self.render[1]);
        let exposure = self.before_exposure;
        map.set_f32(c"DLSS.Pre.Exposure", if exposure.is_finite() && exposure > 0.0 { exposure } else { 1.0 });
        map.set_f32(c"DLSS.Exposure.Scale", 1.0);
        map.set_f32(c"FrameTimeDeltaInMsec", self.milliseconds);
    }
}

fn evaluate(ngx: &Ngx, ctx: &Context, list: &ID3D12GraphicsCommandList7, given: &mut Given, picture: &Picture) -> Result<bool, String> {
    let Picture { render, output, reset, .. } = *picture;
    let mut features = ctx.features.lock().unwrap_or_else(PoisonError::into_inner);
    let last = features.last_rr.take();
    let last_raw = features.last_raw.take();
    let guides = given.guides.clone();
    let mut run = |guides: Option<&super::rr::Guides>| {
        let rr = guides.is_some();
        let raw = guides.and_then(|g| g.raw.as_ref());
        if raw.is_some_and(|g| !g.frame.current() || picture.matrices.is_none()) {
            return Err("raw guide camera or epoch has expired".to_owned());
        }
        let epoch = raw.map(|g| g.frame.generation);
        let slot = if rr { &mut features.rr } else { &mut features.sr };
        let made = slot.ensure(ngx, ctx, list, render, output, rr, given.exposure.is_some())?;
        let feature = slot.feature.as_ref().expect("feature was ensured");
        given.keep = Some(match given.keep.take() {
            Some(previous) => Arc::new((previous, feature.clone())) as Arc<dyn Send + Sync>,
            None => feature.clone(),
        });
        let map = Map { params: feature.params as *mut Params, layout: ngx.layout };
        let _held = lock();
        let mut color = given.color;
        let exposure = given.exposure.filter(|_| !rr && !feature.size.auto_exposure);
        if let Some(guides) = guides {
            let [diffuse, specular, normals, clean] = &guides.resources;
            color = clean;
            map.set_resource(c"DLSS.Input.DiffuseAlbedo", diffuse.as_raw());
            map.set_resource(c"DLSS.Input.SpecularAlbedo", specular.as_raw());
            map.set_resource(c"GBuffer.Normals", normals.as_raw());
            // Clear optional bindings every evaluation, including a return to
            // ordinary RR after a raw frame. The boot path uses hit distance.
            map.set_resource(c"GBuffer.Roughness", std::ptr::null_mut());
            map.set_resource(c"GBuffer.SpecularMvec", std::ptr::null_mut());
            map.set_resource(c"DLSSD.SpecularHitDistance", raw.map_or(std::ptr::null_mut(), |g| g.hit.as_raw()));
            map.set_resource(c"DLSS.Input.Bias.Current.Color.Mask", raw.map_or(std::ptr::null_mut(), |g| g.reactive.as_raw()));
        }
        map.set_resource(c"Color", color.as_raw());
        map.set_resource(c"Output", given.target().as_raw());
        map.set_resource(c"Depth", given.depth.as_raw());
        map.set_resource(c"MotionVectors", given.motion.as_raw());
        map.set_resource(c"ExposureTexture", exposure.map_or(std::ptr::null_mut(), Interface::as_raw));
        map.set_i32(c"Reset", i32::from(history_reset(last, rr, reset || last_raw != epoch, made)));
        picture.parameters(&map, rr);
        // SAFETY: an open list, its live feature, parameters and input resources.
        let result = unsafe { (ngx.evaluate)(list.as_raw(), feature.handle as *const c_void, map.params, std::ptr::null()) };
        if !succeeded(result) {
            // SR has a different parameter map. Clear the refused RR map
            // here before the raw view and its camera can be retired.
            if raw.is_some() {
                map.set_resource(c"DLSSD.SpecularHitDistance", std::ptr::null_mut());
                map.set_resource(c"DLSS.Input.Bias.Current.Color.Mask", std::ptr::null_mut());
                map.set_pointer(c"WorldToViewMatrix", std::ptr::null_mut());
                map.set_pointer(c"ViewToClipMatrix", std::ptr::null_mut());
            }
            return Err(format!("the core refuses ({result:#x})"));
        }
        features.last_rr = Some(rr);
        features.last_raw = epoch;
        if let Some(raw) = raw {
            raw.evaluated.store(true, Release);
        }
        Ok(())
    };
    if let Some(guides) = guides.as_deref().filter(|_| ngx.rr_available) {
        match run(Some(guides)) {
            Ok(()) => return Ok(true),
            Err(why) => {
                static SAID: AtomicBool = AtomicBool::new(false);
                once(&SAID, || tracing::warn!("DLSS RR: {why}, falling back to SR"));
            }
        }
    }
    run(None).map(|()| false)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    // The standalone frame generation test supplies its own DLSS inputs.
    pub(in crate::render) fn simulate_dlss(active: bool) {
        TAKEN.store(if active { u64::from(DLSS) << 32 | u64::from(1f32.to_bits()) } else { NOTHING }, Release);
    }

    pub(in crate::render) fn begins(render: [u32; 2]) -> *mut c_void {
        let mut desc = [0u8; 0x40];
        desc[..8].copy_from_slice(&CREATE_UPSCALE.to_le_bytes());
        desc[0x10..0x14].copy_from_slice(&(FFX_HDR | FFX_DEPTH_INVERTED).to_le_bytes());
        desc[0x14..0x18].copy_from_slice(&render[0].to_le_bytes());
        desc[0x18..0x1c].copy_from_slice(&render[1].to_le_bytes());
        let mut context = std::ptr::null_mut();
        assert_eq!(create_context(&mut context, desc.as_ptr(), std::ptr::null()), FFX_OK);
        context
    }

    pub(in crate::render) fn end(mut context: *mut c_void) {
        assert_eq!(destroy_context(&mut context, std::ptr::null()), FFX_OK);
    }

    /// One picture, as `dispatch` has it made.
    pub(in crate::render) fn picture(
        context: *mut c_void, list: &ID3D12GraphicsCommandList7, given: &mut Given, [render, output]: [[u32; 2]; 2], reset: bool,
    ) -> Result<(), String> {
        // SAFETY: a live test context from begins.
        let ctx = unsafe { &*context.cast::<Context>() };
        let picture = Picture {
            render, output, reset, jitter: [0.0; 2], motion_scale: [1.0; 2], milliseconds: 16.0, before_exposure: 1.0, matrices: None,
        };
        let used = evaluate(NGX.get().unwrap(), ctx, list, given, &picture)?;
        assert_eq!(ctx.features.lock().unwrap_or_else(PoisonError::into_inner).last_rr, Some(used));
        Ok(())
    }

    #[test]
    fn sr_presets_follow_quality_and_adapter_independently_of_rr() {
        for (width, mode, newer) in [(1920, 5, 11), (1280, 2, 11), (1120, 1, 11), (960, 0, 13), (640, 3, 12)] {
            let quality = quality(width as f32 / 1920.0);
            assert_eq!(mode, quality);
            for without_fp8 in [true, false] {
                for input in [None, Some("auto"), Some("default"), Some("A"), Some("E"), Some("9"), Some("N"), Some("99")] {
                    let choice = sr::asked_preset(input);
                    assert_eq!(choice, None);
                    assert_eq!(sr::sr_preset(choice, without_fp8, quality), if without_fp8 { 11 } else { newer });
                }
                for (word, hint) in [("J", 10), ("K", 11), (" l ", 12), ("M", 13), ("0", 0)] {
                    for name in [word, &hint.to_string()] {
                        assert_eq!(sr::sr_preset(sr::asked_preset(Some(name)), without_fp8, quality), hint);
                    }
                }
            }
        }
    }

    #[test]
    fn sr_exposure_tracks_the_requested_model_and_available_texture() {
        let output = [1920, 1080];
        let size = FeatureSize::request([960, 540], output, output, false, false);
        for preset in [0, 10, 11, 12, 13] {
            let size_with = |flags, texture| size.for_sr(Some(preset), false, flags, texture);
            assert_eq!(size_with(0, true).auto_exposure, !matches!(preset, 10 | 11));
            assert!(size_with(FFX_AUTO_EXPOSURE, true).auto_exposure);
            assert!(size_with(0, false).auto_exposure);
        }
        let manual = size.for_sr(None, true, 0, true);
        let auto = size.for_sr(None, true, 0, false);
        assert!(size.for_sr(None, false, 0, true).auto_exposure);
        assert!(!manual.auto_exposure && auto.auto_exposure);
        assert!(auto.accepts(manual) && auto.accepts(auto) && manual.accepts(manual));
        assert!(!manual.accepts(auto));
        assert!(!auto.accepts(FeatureSize { quality: 1, ..manual }));
        assert!(!auto.accepts(FeatureSize { output: [3840, 2160], ..manual }));
        assert!(!auto.accepts(FeatureSize { capacity: [1280, 720], ..manual }));
    }

    fn check_sr_preset(map: &Map, feature: &Feature, ngx: &Ngx) {
        let preset = sr::sr_preset(ngx.preset, ngx.without_fp8, feature.size.quality);
        println!("NGX SR mode {}, preset {}, auto exposure {}", feature.size.quality, preset_name(preset), feature.size.auto_exposure);
        for key in [
            c"DLSS.Hint.Render.Preset.DLAA",
            c"DLSS.Hint.Render.Preset.Quality",
            c"DLSS.Hint.Render.Preset.Balanced",
            c"DLSS.Hint.Render.Preset.Performance",
            c"DLSS.Hint.Render.Preset.UltraPerformance",
            c"DLSS.Hint.Render.Preset.UltraQuality",
        ] {
            assert_eq!(map.get_u32(key), Some(preset), "{key:?}");
        }
        let flags = map.get_i32(c"DLSS.Feature.Create.Flags").unwrap();
        assert_eq!(flags & DLSS_AUTO_EXPOSURE != 0, feature.size.auto_exposure);
    }

    pub(in crate::render) fn check_sr_mode(context: *mut c_void, quality: i32, render: [u32; 2], frame: u32, texture_at_start: bool) {
        // SAFETY: a live test context observed between calls on its thread.
        let features = unsafe { &*context.cast::<Context>() }.features.lock().unwrap();
        let feature = features.sr.feature.as_ref().unwrap();
        let _held = lock();
        let map = Map { params: feature.params as *mut Params, layout: NGX.get().unwrap().layout };
        assert_eq!(map.get_i32(c"PerfQualityValue"), Some(quality));
        let ngx = NGX.get().unwrap();
        let preset = sr::sr_preset(ngx.preset, ngx.without_fp8, quality);
        let started_manual = texture_at_start && matches!(preset, 10 | 11);
        assert_eq!(feature.size.auto_exposure, !started_manual || frame >= 2);
        assert_eq!(map.get_i32(c"Reset"), Some(i32::from(frame == 0 || (started_manual && frame == 2))));
        check_sr_preset(&map, feature, ngx);
        assert_eq!(feature.size.capacity, if quality == 3 { render } else { feature.size.output });
    }

    pub(in crate::render) fn last_picture(context: *mut c_void) -> (bool, i32) {
        // SAFETY: a live test context, observed between calls on its thread.
        let features = unsafe { &*context.cast::<Context>() }.features.lock().unwrap();
        let rr = features.last_rr.unwrap();
        let slot = if rr { &features.rr } else { &features.sr };
        let feature = slot.feature.as_ref().unwrap();
        let ngx = NGX.get().unwrap();
        let _held = lock();
        let map = Map { params: feature.params as *mut Params, layout: ngx.layout };
        if rr {
            assert_eq!(map.get_i32(c"DLSS.Feature.Create.Flags").unwrap() & DLSS_AUTO_EXPOSURE, 0);
            println!("NGX RR preset {}", preset_name(ngx.rr_preset));
            assert_eq!(map.get_i32(c"DLSS.Feature.Create.Flags"), Some(0x0b));
            assert_eq!(map.get_i32(c"DLSS.Denoise.Mode"), Some(1));
            assert_eq!(map.get_u32(c"DLSS.Roughness.Mode"), Some(1));
            assert_eq!(map.get_u32(c"DLSS.Use.HW.Depth"), Some(1));
            for key in [
                c"RayReconstruction.Hint.Render.Preset.DLAA",
                c"RayReconstruction.Hint.Render.Preset.Quality",
                c"RayReconstruction.Hint.Render.Preset.Balanced",
                c"RayReconstruction.Hint.Render.Preset.Performance",
                c"RayReconstruction.Hint.Render.Preset.UltraPerformance",
                c"RayReconstruction.Hint.Render.Preset.UltraQuality",
            ] {
                assert_eq!(map.get_u32(key), Some(ngx.rr_preset), "{key:?}");
            }
        }
        if !rr {
            check_sr_preset(&map, feature, ngx);
        }
        (rr, map.get_i32(c"Reset").unwrap())
    }

    pub(in crate::render) fn finish(mut context: *mut c_void) {
        assert_eq!(destroy_context(&mut context, std::ptr::null()), FFX_OK);
        assert!(context.is_null());
    }

    #[test]
    fn rr_f_uses_e_only_on_known_nvidia_drivers_before_580() {
        for driver in [None, Some(0), Some(57_999), Some(58_000), Some(62_147)] {
            for preset in [0, 4, 5] {
                assert_eq!(rr_for_driver(preset, driver), preset);
            }
            assert_eq!(rr_for_driver(6, driver), if driver == Some(57_999) { 5 } else { 6 });
        }
        assert_eq!(rr_for_driver(rr_hint(Some(6.0)), Some(53_900)), 5);
        assert_eq!(rr_for_driver(rr_hint(None), Some(53_900)), 4);
    }

    #[test]
    fn rr_auto_uses_d_and_history_follows_the_last_successful_mode() {
        assert_eq!(rr_hint(Some(larp_game::settings::RR_NVIDIA_DEFAULT)), 0);
        assert_eq!([None, Some(0.0), Some(4.0), Some(5.0), Some(6.0)].map(rr_hint), [4, 4, 4, 5, 6]);
        for rr in [false, true] {
            assert!(history_reset(None, rr, false, false));
            assert!(history_reset(Some(!rr), rr, false, false));
            assert!(history_reset(Some(rr), rr, true, false));
            assert!(history_reset(Some(rr), rr, false, true));
            assert!(!history_reset(Some(rr), rr, false, false));
        }
    }

    #[test]
    fn automatic_and_manual_routes_respect_availability() {
        for (mask, expected) in [(0, 0), (8, XESS), (12, FSR), (14, DLSS), (10, DLSS)] {
            assert_eq!(select(AUTO, mask), expected);
            assert_eq!(select(0, mask), 0);
            for id in [DLSS, FSR, XESS] {
                assert_eq!(select(id, mask), if mask & (1 << id) == 0 { 0 } else { id });
            }
        }
        let mut history = History::default();
        assert!(history.begin(0, false));
        history.valid = true;
        assert!(!history.begin(0, false));
        assert!(history.begin(0, false), "missed dispatch");
        history.valid = true;
        assert!(history.begin(1, false), "changed backend");
        history.valid = true;
        assert!(history.begin(1, true), "camera cut");
    }

    pub(in crate::render) struct Vendor {
        context: Context,
        generation: u64,
        id: u32,
        device: ID3D12Device,
    }

    impl Vendor {
        pub(in crate::render) fn new(device: &ID3D12Device, most: [u32; 2], output: [u32; 2]) -> Self {
            let context = Context {
                flags: FFX_HDR | FFX_DEPTH_INVERTED | FFX_AUTO_EXPOSURE, most, output, version: None,
                history: Mutex::default(), features: Mutex::default(),
            };
            Self { context, id: 0, generation: 0, device: device.clone() }
        }

        pub(in crate::render) fn switch(&mut self, amd: bool, generation: u64) {
            self.generation = generation;
            self.id = if amd { FSR } else { XESS };
            let mut history = self.context.history.lock().unwrap();
            assert!(history.begin(generation, false));
            assert!(history.fsr.is_none() && history.xess.is_none());
            if amd {
                fsr::prepare(&self.device).unwrap();
                self.context.make_fsr(&mut history, &self.device).unwrap();
            } else {
                xess::prepare(&self.device).unwrap();
            }
        }

        pub(in crate::render) fn picture(&self, list: &ID3D12GraphicsCommandList7, given: &mut Given, index: u32) -> Result<(), String> {
            let ctx = &self.context;
            let mut handle = std::ptr::from_ref(ctx).cast_mut().cast();
            let mut phases = 0i32;
            let mut count = [QUERY_PHASE_COUNT, 0, u64::from(ctx.most[0]) | (u64::from(ctx.output[0]) << 32), &raw mut phases as u64];
            assert_eq!(query(&mut handle, count.as_mut_ptr().cast()), FFX_OK);
            assert_eq!(phases, 18);
            let (mut x, mut y) = (0f32, 0f32);
            let mut offset = [QUERY_JITTER_OFFSET, 0, u64::from(index) | ((phases as u64) << 32), &raw mut x as u64, &raw mut y as u64];
            assert_eq!(query(&mut handle, offset.as_mut_ptr().cast()), FFX_OK);
            assert!((x - halton(index as i32 + 1, 2) + 0.5).abs() < 1e-5);
            assert!((y - halton(index as i32 + 1, 3) + 0.5).abs() < 1e-5);
            if self.id == FSR && index == 0 {
                let mut bytes = [0u64; 2];
                let mut memory = [QUERY_GPU_MEMORY, 0, &raw mut bytes as u64];
                assert_eq!(query(&mut handle, memory.as_mut_ptr().cast()), FFX_OK);
                println!("FSR phases {phases}, jitter {x}, {y}, GPU bytes {bytes:?}");
            }
            let mut history = ctx.history.lock().unwrap();
            // SAFETY: all fields are plain numbers or raw pointers. The recorder replaces all resources.
            let mut d: fsr::DispatchUpscale = unsafe { std::mem::zeroed() };
            d.header.kind = DISPATCH_UPSCALE;
            d.render = ctx.most;
            d.upscale = ctx.output;
            d.jitter = [x, y];
            d.vectors_scale = [1.0; 2];
            d.pre_exposure = 1.0;
            d.frame_ms = 16.0;
            d.reset = u8::from(history.begin(self.generation, false));
            assert_eq!(d.reset != 0, index == 0);
            d.planes = [1000.0, 0.1];
            d.fov = 1.0;
            d.meters = 1.0;
            ctx.record(&mut history, self.id, &self.device, list, given, d)?;
            history.valid = true;
            Ok(())
        }
    }

    #[test]
    fn loss_of_dlss_only_switches_provider_after_the_raw_filter_reset() {
        let remaining = (1 << FSR) | (1 << XESS);
        for (asked, fallback) in [(AUTO, FSR), (DLSS, 0)] {
            assert_eq!(frame_backend(asked, remaining | (1 << DLSS), true), DLSS);
            assert_eq!(frame_backend(asked, remaining, true), DLSS);
            assert_eq!(frame_backend(asked, remaining, false), fallback);
        }
    }

    #[test]
    fn a_choice_counts_from_the_next_reset_on() {
        use crate::render::mip_bias;
        let _card_test = crate::d3d::tests::one_at_a_time();
        extern "system" fn engine() {}
        extern "system" fn original_size(_: usize, _: *mut i32, _: *mut i32, _: i32, _: i32) -> i32 {
            0
        }
        READY.store((1 << DLSS) | (1 << FSR) | (1 << XESS), Relaxed);
        TAKEN.store(NOTHING, Relaxed);
        RESETS.store(engine as *const () as usize, Release);
        let mut byte = 0u8;
        request_at(&raw mut byte as usize);
        // Reflection detail requests a reset even without an active upscaler.
        crate::engine::reflections::choose(true);
        frame_begins();
        assert_eq!(byte, 1);
        crate::engine::reflections::choose(false);
        byte = 0;
        // Nothing is asked of the engine before it asked for the first time.
        choose_scale(Some(0.5));
        frame_begins();
        assert_eq!((byte, scale()), (0, 0.5));
        frame_begins();
        assert_eq!(byte, 0);
        choose_scale(Some(1.0));
        assert_eq!(scale(), 0.5);
        frame_begins();
        assert_eq!(byte, 1);
        resets();
        // No output has been certified by a title in this fixture.
        let full = if series_s() { 0.666667 } else { 1.0 };
        assert_eq!((scale(), used(taken())), (full, Some(full)));
        assert!(active_dlss());
        crate::render::streamline::generate(Some(2.0));
        for id in [FSR, XESS, DLSS] {
            byte = 0;
            let before = backend(taken());
            choose(Some(f64::from(id)));
            frame_begins();
            assert_eq!((byte, backend(taken())), (1, before));
            resets();
            assert_eq!((backend(taken()), active_dlss(), scale()), (id, id == DLSS, full));
            assert_eq!(crate::render::streamline::count(), if id == DLSS && crate::render::streamline::frames_there() { 2 } else { 0 });
        }
        assert_eq!(crate::render::streamline::requested(), 2);
        crate::render::streamline::generate(None);
        assert_eq!(mip_bias::render_ratio(), full as f32);
        // Saving an unrelated TAAU scale leaves the active provider alone.
        byte = 0;
        crate::scale::choose(Some("1/2"));
        frame_begins();
        assert_eq!((byte, backend(taken())), (0, DLSS));
        // Off, and another size meanwhile: one change, and none for the size.
        choose(Some(0.0));
        assert!(needs_jitter());
        resets();
        assert!(!needs_jitter());
        assert_eq!(crate::render::streamline::count(), 0);
        crate::render::streamline::generate(None);
        byte = 0;
        choose_scale(Some(2.0 / 3.0));
        frame_begins();
        assert_eq!((byte, used(taken())), (0, None));
        assert_eq!(mip_bias::render_ratio(), 0.0);
        assert_eq!(crate::scale::current(), 0.5);
        assert_eq!(render_size(0, [3840, 2160], false, None).0, [1920, 1088]);
        assert_eq!(render_size(NATIVE_CAPTURE, [3840, 2160], false, None).0, [3840, 2160]);
        crate::scale::choose(None);
        frame_begins();
        assert_eq!((byte, crate::scale::current()), (1, 0.5));
        resets();
        byte = 0;
        frame_begins();
        assert_eq!((byte, crate::scale::current()), (0, QUALITY));
        choose(None);
        assert!(needs_jitter());
        resets();
        assert_eq!([side(3840, scale()), side(2160, scale())], [2560, 1440]);
        // A grid-rounded width supersedes the nominal ratio at reset.
        let old = SIZE.swap(original_size as *const () as usize, AcqRel);
        let (mut w, mut h) = (0, 0);
        size(0, &mut w, &mut h, 2560, 1440);
        SIZE.store(old, Release);
        assert_eq!((w, h), (1712, 960));
        assert_eq!(mip_bias::render_ratio(), 1712.0 / 2560.0);
        choose_scale(None);
        // Reset to the standalone default at the next engine size reset.
        let usual = resolved_scale(usual_scale(), series_s(), DLSS, None);
        byte = 0;
        frame_begins();
        assert_eq!(byte, u8::from(usual != 2.0 / 3.0));
        assert_eq!(taken() as u32, (2.0f32 / 3.0).to_bits());
        resets();
        assert_eq!(taken() as u32, usual.to_bits());
        byte = 0;
        frame_begins();
        assert_eq!(byte, 0);
        // Auto can fall through to another provider, then back to TAAU.
        READY.store(1 << FSR, Release);
        resets();
        assert_eq!(backend(taken()), FSR);
        assert!(needs_jitter());
        READY.store(0, Release);
        assert!(needs_jitter());
        resets();
        assert!(!needs_jitter());
        choose(Some(f64::from(XESS)));
        assert!(!needs_jitter());
        choose(None);
        mip_bias::set_scale(None);
        request_at(0);
        READY.store(0, Relaxed);
        TAKEN.store(NOTHING, Relaxed);
    }

    #[test]
    fn the_engine_draws_on_its_grid() {
        assert_eq!([side(3840, 2.0 / 3.0), side(2160, 2.0 / 3.0)], [2560, 1440]);
        assert_eq!([side(2560, 2.0 / 3.0), side(1440, 2.0 / 3.0)], [1712, 960]);
        assert_eq!(side(1080, 1.0), 1072);
    }

    #[test]
    fn the_jitter_is_the_library_s() {
        assert_eq!([halton(1, 2), halton(2, 2), halton(3, 2)], [0.5, 0.25, 0.75]);
        assert!((halton(1, 3) - 1.0 / 3.0).abs() < 1e-6 && (halton(4, 3) - 4.0 / 9.0).abs() < 1e-6);
    }
}
