// VODKA Continued, 2026-12-28. Match Normal's Reflex and Anti-Lag 2 controls and live feedback in Native F10.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! AMD Radeon Anti-Lag 2. Pace the game tick before input, and suspend pacing during frame generation.
//! Adapted from crates/larp-gpu/src/antilag.rs (upstream revisions 09023980 and 9ef8e0d3).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Foundation::{S_FALSE, S_OK};
use windows::core::{GUID, HRESULT, Interface};

/// `IAmdExtAntiLagApi` (`44085fbe-e839-40c5-bf38-0ebc5ab4d0a6`).
const IID_ANTI_LAG: GUID = GUID::from_u128(0x44085fbe_e839_40c5_bf38_0ebc5ab4d0a6);

/// SDK `APIData_v1`: 32 bytes.
#[repr(C)]
struct ApiDataV1 {
    size: u32,
    version: u32,
    /// [`MODE_ON`] or [`MODE_OFF`].
    mode: u32,
    control: *const u8,
    control_len: u32,
    max_fps: u32,
}
const _: () = {
    assert!(std::mem::size_of::<ApiDataV1>() == 32);
    assert!(std::mem::offset_of!(ApiDataV1, size) == 0);
    assert!(std::mem::offset_of!(ApiDataV1, version) == 4);
    assert!(std::mem::offset_of!(ApiDataV1, mode) == 8);
    assert!(std::mem::offset_of!(ApiDataV1, control) == 16);
    assert!(std::mem::offset_of!(ApiDataV1, control_len) == 24);
    assert!(std::mem::offset_of!(ApiDataV1, max_fps) == 28);
};

/// The SDK's modes (`ffx_antilag2_dx12.h`: 0 quiet, 1 on, 2 off).
const MODE_ON: u32 = 1;
const MODE_OFF: u32 = 2;

/// SDK `APIData_v2`: the frame generation markers, 176 bytes.
#[repr(C)]
struct ApiDataV2 {
    size: u32,
    version: u32,
    flags: u32,
    frame: u64,
    reserved: [u64; 19],
}
const _: () = {
    assert!(std::mem::size_of::<ApiDataV2>() == 176);
    assert!(std::mem::offset_of!(ApiDataV2, size) == 0);
    assert!(std::mem::offset_of!(ApiDataV2, version) == 4);
    assert!(std::mem::offset_of!(ApiDataV2, flags) == 8);
    assert!(std::mem::offset_of!(ApiDataV2, frame) == 16);
};

/// `APIData_v2::Flags` bits.
const SIGNAL_FG_FRAME_TYPE: u32 = 1 << 2;
const IS_INTERPOLATED_FRAME: u32 = 1 << 3;
const SIGNAL_END_OF_FRAME: u32 = 1 << 5;

impl ApiDataV1 {
    fn mode(mode: u32) -> ApiDataV1 {
        ApiDataV1 {
            size: 32,
            version: 1,
            mode,
            control: std::ptr::null(),
            control_len: 0,
            max_fps: 0,
        }
    }
}

impl ApiDataV2 {
    // None marks submission of the frame. Some identifies a real or interpolated present.
    fn marker(frame_type: Option<bool>) -> ApiDataV2 {
        let flags = match frame_type {
            None => SIGNAL_END_OF_FRAME,
            Some(false) => SIGNAL_FG_FRAME_TYPE,
            Some(true) => SIGNAL_FG_FRAME_TYPE | IS_INTERPOLATED_FRAME,
        };
        ApiDataV2 {
            size: std::mem::size_of::<ApiDataV2>() as u32,
            version: 2,
            flags,
            frame: 0,
            reserved: [0; 19],
        }
    }
}

/// `IUnknown` + `Update`.
#[repr(C)]
struct Vtbl {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(this: *mut c_void) -> u32,
    update: unsafe extern "system" fn(this: *mut c_void, data: *mut c_void) -> HRESULT,
}

struct Api(*mut c_void);
// SAFETY: driver interface is invoked serially at tick_start(), matching SDK rules.
unsafe impl Send for Api {}
// SAFETY: shared through the OnceLock; every call on it (`update`) is made
// with GIVING held, so no two overlap.
unsafe impl Sync for Api {}

impl Api {
    /// `UpdateAntiLagState` takes settings to change state or null to pace the frame.
    fn update(&self, data: Option<&mut ApiDataV1>) -> HRESULT {
        let ptr = data.map_or(std::ptr::null_mut(), std::ptr::from_mut);
        // SAFETY: AmdExtD3DCreateInterface returned a live interface with this
        // vtable. The SDK accepts null or a writable record valid through the call.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).update)(self.0, ptr.cast())
        }
    }

    /// Sends an `APIData_v2` frame generation marker through the same entry point.
    fn mark(&self, frame_type: Option<bool>) -> HRESULT {
        let mut data = ApiDataV2::marker(frame_type);
        // SAFETY: as `update`, with a v2 record the SDK header defines.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).update)(self.0, (&mut data as *mut ApiDataV2).cast())
        }
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        // SAFETY: `Api` owns the one reference AmdExtD3DCreateInterface handed
        // out and releases it exactly once.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).release)(self.0);
        }
    }
}

static WANTED: AtomicBool = AtomicBool::new(false);
// Keep ticking after an off request until the driver accepts MODE_OFF.
static TICKING: AtomicBool = AtomicBool::new(false);
/// The last mode the driver accepted, or [`NONE`] until the first success.
static GIVEN: AtomicU32 = AtomicU32::new(NONE);
/// The ask the driver was last given [`GIVEN`] for: whether the layer was
/// asked for Anti-Lag 2 at that call, which tells a change of the option
/// from one of frame generation in the log.
static ASKED: AtomicBool = AtomicBool::new(false);
const NONE: u32 = u32::MAX;
/// Serializes the driver's calls (the SDK's are not to overlap).
static GIVING: Mutex<()> = Mutex::new(());
/// Consecutive `MODE_ON` refusals tolerated before stopping retries until
/// Anti-Lag 2 is toggled off and back on.
const MAX_ENABLE_REFUSALS: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RefusalState {
    /// Incremented on [`set`] transitions so a late refusal from an in-flight
    /// driver call cannot overwrite a newer user toggle.
    epoch: u64,
    count: u32,
    last_hr: Option<HRESULT>,
}

impl RefusalState {
    fn reset(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.count = 0;
        self.last_hr = None;
    }

    fn clear_refusals(&mut self) {
        self.count = 0;
        self.last_hr = None;
    }

    fn record(&mut self, hr: HRESULT) -> bool {
        let was_capped = self.is_capped();
        self.count = self.count.saturating_add(1).min(MAX_ENABLE_REFUSALS);
        self.last_hr = Some(hr);
        !was_capped && self.is_capped()
    }

    fn is_capped(&self) -> bool {
        self.count >= MAX_ENABLE_REFUSALS
    }

    fn capped_hr(&self) -> Option<HRESULT> {
        self.is_capped().then_some(self.last_hr).flatten()
    }
}

/// Tracks consecutive refused enable attempts and the last refusal `HRESULT`.
/// Lock order: `GIVING` then `REFUSAL`. Never hold `REFUSAL` across a driver
/// call so `status()` and `set()` never block on driver pacing.
static REFUSAL: Mutex<RefusalState> = Mutex::new(RefusalState {
    epoch: 0,
    count: 0,
    last_hr: None,
});

/// Asks for Anti-Lag 2 (`on`) or for it off, from any thread at any time:
/// the settings do this at start and the menu while the title runs. The
/// driver hears it at the next game tick; while off, nothing is loaded.
///
/// Toggling `on` resets any accumulated or capped enable refusals so the
/// next enable gets a fresh bounded retry window ([`MAX_ENABLE_REFUSALS`]
/// consecutive attempts); passing the current value leaves refusal state
/// unchanged.
pub(crate) fn set(on: bool) {
    let _one = GIVING.lock().unwrap_or_else(PoisonError::into_inner);
    set_wanted(on, &WANTED, &REFUSAL);
    TICKING.store(on || GIVEN.load(Relaxed) == MODE_ON, Relaxed);
}

fn set_wanted(on: bool, wanted: &AtomicBool, refusal: &Mutex<RefusalState>) {
    let mut state = refusal.lock().unwrap_or_else(PoisonError::into_inner);
    if wanted.swap(on, Relaxed) != on {
        state.reset();
    }
}

fn enable_refusal_reason(hr: HRESULT) -> String {
    format!("driver refused Anti-Lag 2 initialization ({hr:?})")
}

/// For the settings menu: how Anti-Lag 2 stands now. Empty while it runs;
/// otherwise why it cannot, or where the last change went.
pub(crate) fn status() -> String {
    let wanted = wanted();
    let given = GIVEN.load(Relaxed);
    let api_state = API.get().map(|res| res.as_ref().map(|_| ()).map_err(String::as_str));
    // Only inspect the live device here. Without an AMD adapter there
    // may be no tick hook to discover a missing driver.
    let api_state = match api_state {
        None if wanted && !super::card::is_amd() => Some(Err("Anti-Lag 2 needs an AMD GPU.")),
        state => state,
    };
    status_for(wanted, api_state, wanted && fg_enabled(), given, &REFUSAL)
}

fn status_for(
    wanted: bool,
    api_state: Option<Result<(), &str>>,
    fg_enabled: bool,
    given: u32,
    refusal: &Mutex<RefusalState>,
) -> String {
    // A refused disable is retried until accepted, even during generation.
    if given == MODE_ON && (!wanted || fg_enabled) {
        return "Waiting for the driver to turn Anti-Lag 2 off.".to_owned();
    }
    if !wanted {
        return String::new();
    }
    // The driver's absence first: frame generation stopping would not help.
    if let Some(Err(why)) = api_state {
        return format!("Not available: {why}");
    }
    // Surface capped enable refusals ahead of frame generation and "next tick"
    // so unsupported drivers report why Anti-Lag 2 cannot enable.
    if let Some(hr) = refusal
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .capped_hr()
    {
        let why = enable_refusal_reason(hr);
        return format!("Not available: {why}");
    }
    if fg_enabled {
        return "Off while frame generation runs.".to_owned();
    }
    match api_state {
        Some(Ok(())) if given == MODE_ON => String::new(),
        _ => "Given to the driver at the title's next game tick.".to_owned(),
    }
}

pub(crate) fn should_run(wanted: bool, fg_enabled: bool) -> bool {
    wanted && !fg_enabled
}

fn wanted() -> bool {
    WANTED.load(Relaxed)
}

pub(crate) fn there() -> bool {
    super::card::has_amd()
}

fn fg_enabled() -> bool {
    super::framegen::on()
}

/// The driver's interface, or why there is none; looked for at the first
/// tick that asks for it, and never while the option is off.
static API: OnceLock<Result<Api, String>> = OnceLock::new();

/// The driver's interface: `make` allows the first call to create it.
fn api(make: bool) -> Option<&'static Api> {
    let loaded = if make {
        let device = &super::card::get()?.device;
        API.get_or_init(|| {
            let made = create(device);
            if let Err(why) = &made {
                tracing::info!("Anti-Lag 2 requested but unavailable: {why}");
            }
            made
        })
    } else {
        API.get()?
    };
    loaded.as_ref().ok()
}

fn create(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> Result<Api, String> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows::core::s;
    type Create = unsafe extern "system" fn(
        outer: *mut c_void,
        riid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT;
    // SAFETY: queries already-loaded AMD D3D12 user-mode driver DLL.
    let module = unsafe { GetModuleHandleA(s!("amdxc64.dll")) }
        .map_err(|_| "amdxc64.dll not loaded".to_owned())?;
    // SAFETY: resolves documented AMD extension factory export.
    let proc = unsafe { GetProcAddress(module, s!("AmdExtD3DCreateInterface")) }
        .ok_or_else(|| "driver does not export AmdExtD3DCreateInterface".to_owned())?;
    // SAFETY: matches AMD Anti-Lag 2 SDK factory signature.
    let create_fn: Create = unsafe { std::mem::transmute(proc) };
    let mut out = std::ptr::null_mut();
    // SAFETY: host D3D12 device passed as outer IUnknown; out is local stack storage.
    let hr = unsafe { create_fn(device.as_raw(), &IID_ANTI_LAG, &mut out) };
    if hr.is_err() || out.is_null() {
        return Err(format!("driver returned no IAmdExtAntiLagApi ({hr:?})"));
    }
    Ok(Api(out))
}

/// Mark the end of submitted rendering immediately before the swapchain present.
pub(crate) fn end_of_frame() {
    if !wanted() || GIVEN.load(Relaxed) != MODE_ON {
        return;
    }
    let Some(api) = api(false) else { return };
    let _one = GIVING.lock().unwrap_or_else(PoisonError::into_inner);
    if !wanted() || GIVEN.load(Relaxed) != MODE_ON || fg_enabled() {
        return;
    }
    let hr = api.mark(None);
    if hr != S_OK {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                ?hr,
                "Anti-Lag 2: the driver refused a frame generation marker (said once)"
            )
        });
    }
}

/// One game tick's start, on the title's update thread, before the tick
/// reads the pad: on while no frame is generated, told off once when
/// generation starts. Each active tick requests pacing, including the
/// tick that enables Anti-Lag 2.
///
/// Outside the game there is no tick, so the driver is not called there;
/// the last mode it was given stands. Turning the option off (the menu) is
/// retried on each tick until the driver accepts it, then nothing.
pub(crate) fn tick_start() {
    if !TICKING.load(Relaxed) {
        return;
    }
    let _one = GIVING.lock().unwrap_or_else(PoisonError::into_inner);
    let wanted = wanted();
    let run = should_run(wanted, fg_enabled()) && there();
    let Some(api) = api(run) else {
        return;
    };
    let hr = update_tick(wanted, run, &GIVEN, &ASKED, &REFUSAL, |data| {
        api.update(data)
    });
    if !wanted && GIVEN.load(Relaxed) != MODE_ON {
        TICKING.store(false, Relaxed);
    }
    if hr != S_OK {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                ?hr,
                run,
                "Anti-Lag 2: the driver refused a tick's update (said once)"
            )
        });
    }
}

fn update_tick(
    wanted: bool,
    run: bool,
    given: &AtomicU32,
    asked: &AtomicBool,
    refusal: &Mutex<RefusalState>,
    mut update: impl FnMut(Option<&mut ApiDataV1>) -> HRESULT,
) -> HRESULT {
    if !wanted {
        let mut state = refusal.lock().unwrap_or_else(PoisonError::into_inner);
        if state.count != 0 || state.last_hr.is_some() {
            state.reset();
        }
    }
    let previous = given.load(Relaxed);
    if !run && previous != MODE_ON {
        return S_OK;
    }
    let mode = if run { MODE_ON } else { MODE_OFF };
    // The cap is always zero, so only a mode change needs settings. Keep
    // even the first enable outside API's OnceLock so any non-S_OK result
    // (including S_FALSE, per ffx_antilag2_dx12.h) retries up to
    // MAX_ENABLE_REFUSALS times on subsequent ticks.
    if previous != mode {
        let seen_epoch = if mode == MODE_ON {
            let state = refusal.lock().unwrap_or_else(PoisonError::into_inner);
            if state.is_capped() {
                return S_OK;
            }
            Some(state.epoch)
        } else {
            None
        };
        let hr = update(Some(&mut ApiDataV1::mode(mode)));
        if hr != S_OK {
            if let Some(epoch) = seen_epoch {
                let newly_capped = {
                    let mut state = refusal.lock().unwrap_or_else(PoisonError::into_inner);
                    state.epoch == epoch && state.record(hr)
                };
                if newly_capped {
                    tracing::info!(
                        "Anti-Lag 2: stopping enable retries after {MAX_ENABLE_REFUSALS} consecutive refused attempts ({hr:?}); toggle off and on to retry"
                    );
                }
            }
            return hr;
        }
        if let Some(epoch) = seen_epoch {
            let mut state = refusal.lock().unwrap_or_else(PoisonError::into_inner);
            if state.epoch == epoch {
                state.clear_refusals();
            }
        }
        if previous == NONE {
            tracing::info!("Anti-Lag 2 active");
        } else if wanted != asked.load(Relaxed) {
            tracing::info!("Anti-Lag 2 {}", if run { "on" } else { "off" });
        } else {
            tracing::info!(
                "Anti-Lag 2: frame generation {}",
                if run {
                    "stopped, on again"
                } else {
                    "started, off"
                }
            );
        }
        asked.store(wanted, Relaxed);
        given.store(mode, Relaxed);
    }
    // The SDK's null call requests the delay, even on a transition tick, and
    // explicitly accepts S_OK or S_FALSE as success. Its result cannot undo
    // a mode the driver already accepted.
    let hr = update(None);
    if hr == S_OK || hr == S_FALSE {
        S_OK
    } else {
        hr
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL};

    #[test]
    fn sdk_layout_and_interface_id() {
        assert_eq!(size_of::<ApiDataV1>(), 32);
        assert_eq!(size_of::<ApiDataV2>(), 176);
        assert_eq!(
            IID_ANTI_LAG.to_u128().to_be_bytes(),
            [
                0x44, 0x08, 0x5f, 0xbe, 0xe8, 0x39, 0x40, 0xc5, 0xbf, 0x38, 0x0e, 0xbc, 0x5a, 0xb4,
                0xd0, 0xa6,
            ]
        );
    }

    #[test]
    fn real_device_without_amd_driver_declines_the_extension() {
        let _guard = crate::d3d::tests::one_at_a_time();
        let Some(gpu) = crate::render::testgpu::Gpu::get() else {
            return;
        };
        // SAFETY: looking up a loaded module does not load it or change its reference count.
        if unsafe {
            windows::Win32::System::LibraryLoader::GetModuleHandleA(windows::core::s!(
                "amdxc64.dll"
            ))
        }
        .is_err()
        {
            let why = create(&gpu.device).err().expect("no AMD module");
            eprintln!("D3D12 Anti-Lag 2: {why}");
            assert_eq!(why, "amdxc64.dll not loaded");
        }
    }

    #[test]
    fn mock_interface_receives_modes_pacing_and_markers_and_releases_once() {
        #[repr(C)]
        struct Mock {
            table: *const Vtbl,
            refs: u32,
            calls: Vec<(u32, u32, u32)>,
        }

        // SAFETY: all calls below use the live stack mock and valid input and output pointers.
        unsafe extern "system" fn query(
            this: *mut c_void,
            iid: *const GUID,
            out: *mut *mut c_void,
        ) -> HRESULT {
            unsafe {
                if *iid != IID_ANTI_LAG {
                    return E_FAIL;
                }
                *out = this;
                add_ref(this);
            }
            S_OK
        }
        unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
            let mock = unsafe { &mut *this.cast::<Mock>() };
            mock.refs += 1;
            mock.refs
        }
        unsafe extern "system" fn release(this: *mut c_void) -> u32 {
            let mock = unsafe { &mut *this.cast::<Mock>() };
            mock.refs -= 1;
            mock.refs
        }
        unsafe extern "system" fn update(this: *mut c_void, data: *mut c_void) -> HRESULT {
            let mock = unsafe { &mut *this.cast::<Mock>() };
            // Both records start with size, version and mode or flags.
            let words = if data.is_null() {
                [0; 3]
            } else {
                unsafe { *data.cast::<[u32; 3]>() }
            };
            mock.calls.push((words[0], words[1], words[2]));
            S_OK
        }

        let table = Vtbl {
            query,
            add_ref,
            release,
            update,
        };
        let mut mock = Mock {
            table: &table,
            refs: 1,
            calls: Vec::new(),
        };
        let this = std::ptr::from_mut(&mut mock).cast();
        let mut out = std::ptr::null_mut();
        // SAFETY: the table and mock live until after the final release.
        unsafe {
            assert_eq!((table.query)(this, &IID_ANTI_LAG, &mut out), S_OK);
            assert_eq!(out, this);
            assert_eq!((table.add_ref)(this), 3);
            assert_eq!((table.release)(this), 2);
            assert_eq!((table.release)(this), 1);
        }
        let api = Api(out);
        let given = AtomicU32::new(NONE);
        let asked = AtomicBool::new(false);
        let refusal = Mutex::new(RefusalState::default());
        for run in [true, true, false] {
            assert_eq!(
                update_tick(true, run, &given, &asked, &refusal, |d| api.update(d)),
                S_OK
            );
        }
        for frame_type in [None, Some(false), Some(true)] {
            assert_eq!(api.mark(frame_type), S_OK);
        }
        drop(api);
        assert_eq!(mock.refs, 0);
        assert_eq!(
            mock.calls,
            [
                (32, 1, 1),
                (0, 0, 0),
                (0, 0, 0),
                (32, 1, 2),
                (0, 0, 0),
                (176, 2, 32),
                (176, 2, 4),
                (176, 2, 12),
            ]
        );
    }

    #[test]
    fn changes_mode_once_and_paces_each_tick_before_input() {
        let given = AtomicU32::new(NONE);
        let asked = AtomicBool::new(false);
        let refusal = Mutex::new(RefusalState::default());
        let mut calls = Vec::new();
        for fg in [true, false, false, true, true, false] {
            let hr = update_tick(
                true,
                should_run(true, fg),
                &given,
                &asked,
                &refusal,
                |data| {
                    calls.push(data.map(|d| d.mode));
                    S_OK
                },
            );
            assert!(hr.is_ok());
        }
        assert_eq!(
            calls,
            [
                Some(MODE_ON),
                None,
                None,
                Some(MODE_OFF),
                None,
                Some(MODE_ON),
                None
            ]
        );
        assert_eq!(given.load(Relaxed), MODE_ON);
    }

    #[test]
    fn refused_mode_keeps_the_last_accepted_settings_and_retries() {
        let given = AtomicU32::new(NONE);
        let asked = AtomicBool::new(false);
        let refusal = Mutex::new(RefusalState::default());
        for (on, previous, mode) in [(true, NONE, MODE_ON), (false, MODE_ON, MODE_OFF)] {
            let hr = update_tick(on, on, &given, &asked, &refusal, |data| {
                assert_eq!(data.map(|d| d.mode), Some(mode));
                E_FAIL
            });
            assert_eq!(hr, E_FAIL);
            assert_eq!(given.load(Relaxed), previous);
            assert_eq!(asked.load(Relaxed), previous == MODE_ON);

            let mut calls = Vec::new();
            let hr = update_tick(on, on, &given, &asked, &refusal, |data| {
                calls.push(data.map(|d| d.mode));
                S_OK
            });
            assert_eq!(hr, S_OK);
            assert_eq!(calls, [Some(mode), None]);
            assert_eq!(given.load(Relaxed), mode);
            assert_eq!(asked.load(Relaxed), on);
        }
    }

    #[test]
    fn failed_delay_retries_only_the_delay_after_a_successful_enable() {
        let given = AtomicU32::new(NONE);
        let asked = AtomicBool::new(false);
        let refusal = Mutex::new(RefusalState::default());
        let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
            if data.is_some() { S_OK } else { E_FAIL }
        });
        assert_eq!(hr, E_FAIL);
        assert_eq!(given.load(Relaxed), MODE_ON);
        assert!(asked.load(Relaxed));

        let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
            assert!(data.is_none());
            S_FALSE
        });
        assert_eq!(hr, S_OK);
        assert_eq!(given.load(Relaxed), MODE_ON);

        let unexpected = HRESULT(2);
        let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
            assert!(data.is_none());
            unexpected
        });
        assert_eq!(hr, unexpected);
        assert_eq!(given.load(Relaxed), MODE_ON);
    }

    #[test]
    fn s_false_settings_retries_while_s_false_pacing_succeeds() {
        let given = AtomicU32::new(NONE);
        let asked = AtomicBool::new(false);
        let refusal = Mutex::new(RefusalState::default());
        for (on, previous, mode) in [(true, NONE, MODE_ON), (false, MODE_ON, MODE_OFF)] {
            let mut calls = Vec::new();
            let hr = update_tick(on, on, &given, &asked, &refusal, |data| {
                calls.push(data.map(|d| d.mode));
                S_FALSE
            });
            assert_eq!(hr, S_FALSE);
            assert_eq!(calls, [Some(mode)]);
            assert_eq!(given.load(Relaxed), previous);
            assert_eq!(asked.load(Relaxed), previous == MODE_ON);

            calls.clear();
            let hr = update_tick(on, on, &given, &asked, &refusal, |data| {
                calls.push(data.as_ref().map(|d| d.mode));
                if data.is_some() { S_OK } else { S_FALSE }
            });
            assert_eq!(hr, S_OK);
            assert_eq!(calls, [Some(mode), None]);
            assert_eq!(given.load(Relaxed), mode);
            assert_eq!(asked.load(Relaxed), on);
        }

        // Steady-state pacing with S_FALSE succeeds after re-enabling.
        let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
            if data.is_some() { S_OK } else { S_FALSE }
        });
        assert_eq!(hr, S_OK);
        assert_eq!(given.load(Relaxed), MODE_ON);

        let mut calls = Vec::new();
        let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
            calls.push(data.map(|d| d.mode));
            S_FALSE
        });
        assert_eq!(hr, S_OK);
        assert_eq!(calls, [None]);
        assert_eq!(given.load(Relaxed), MODE_ON);
    }

    #[test]
    fn transient_enable_refusal_below_cap_retries_and_clears_state() {
        let given = AtomicU32::new(NONE);
        let asked = AtomicBool::new(false);
        let refusal = Mutex::new(RefusalState::default());

        for expected_hr in [S_FALSE, E_FAIL] {
            let mut calls = Vec::new();
            let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
                calls.push(data.map(|d| d.mode));
                expected_hr
            });
            assert_eq!(hr, expected_hr);
            assert_eq!(calls, [Some(MODE_ON)]);
            assert_eq!(given.load(Relaxed), NONE);
            assert!(!asked.load(Relaxed));
            assert_eq!(
                status_for(true, Some(Ok(())), false, given.load(Relaxed), &refusal),
                "Given to the driver at the title's next game tick."
            );
        }

        let mut calls = Vec::new();
        let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
            calls.push(data.as_ref().map(|d| d.mode));
            if data.is_some() { S_OK } else { S_FALSE }
        });
        assert_eq!(hr, S_OK);
        assert_eq!(calls, [Some(MODE_ON), None]);
        assert_eq!(given.load(Relaxed), MODE_ON);
        assert!(asked.load(Relaxed));
        assert_eq!(
            status_for(true, Some(Ok(())), false, given.load(Relaxed), &refusal),
            ""
        );
        let state = *refusal.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(state.count, 0);
        assert_eq!(state.last_hr, None);

        // Positive control: frame generation off -> on clears nothing across pause,
        // so only the earlier S_OK reset gave a fresh retry window here.
        calls.clear();
        let hr = update_tick(true, false, &given, &asked, &refusal, |data| {
            calls.push(data.map(|d| d.mode));
            S_OK
        });
        assert_eq!(hr, S_OK);
        assert_eq!(calls, [Some(MODE_OFF), None]);
        for _ in 0..(MAX_ENABLE_REFUSALS - 1) {
            let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
                assert_eq!(data.map(|d| d.mode), Some(MODE_ON));
                E_FAIL
            });
            assert_eq!(hr, E_FAIL);
        }
        calls.clear();
        let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
            calls.push(data.map(|d| d.mode));
            S_OK
        });
        assert_eq!(hr, S_OK);
        assert_eq!(calls, [Some(MODE_ON), None]);
        assert_eq!(given.load(Relaxed), MODE_ON);
    }

    #[test]
    fn refused_enables_stop_at_cap_and_surface_reason_in_status() {
        let given = AtomicU32::new(NONE);
        let asked = AtomicBool::new(false);
        let refusal = Mutex::new(RefusalState::default());

        let refusals = [S_FALSE, E_FAIL, E_NOTIMPL];
        assert_eq!(refusals.len(), MAX_ENABLE_REFUSALS as usize);
        for expected_hr in refusals {
            let mut calls = Vec::new();
            let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
                calls.push(data.map(|d| d.mode));
                expected_hr
            });
            assert_eq!(hr, expected_hr);
            assert_eq!(calls, [Some(MODE_ON)]);
        }

        // Subsequent active ticks stop calling UpdateAntiLagState altogether.
        for _ in 0..3 {
            let mut calls = Vec::new();
            let hr = update_tick(true, true, &given, &asked, &refusal, |data| {
                calls.push(data.map(|d| d.mode));
                S_OK
            });
            assert_eq!(hr, S_OK);
            assert!(calls.is_empty());
            assert_eq!(given.load(Relaxed), NONE);
        }

        // Frame generation transitions while wanted == true do not reset the cap.
        for run in [false, true] {
            let mut calls = Vec::new();
            let hr = update_tick(true, run, &given, &asked, &refusal, |data| {
                calls.push(data.map(|d| d.mode));
                S_OK
            });
            assert_eq!(hr, S_OK);
            assert!(calls.is_empty());
        }

        let expected_reason = enable_refusal_reason(E_NOTIMPL);
        let expected_status = format!("Not available: {expected_reason}");
        let actual_status = status_for(true, Some(Ok(())), false, given.load(Relaxed), &refusal);
        assert_eq!(actual_status, expected_status);
        assert!(actual_status.contains(&format!("{E_NOTIMPL:?}")));
        assert!(actual_status.contains("driver refused Anti-Lag 2 initialization"));
        assert_ne!(
            actual_status,
            "Given to the driver at the title's next game tick."
        );

        // Capped refusal also takes precedence over frame generation status, while !wanted stays empty.
        assert_eq!(
            status_for(true, Some(Ok(())), true, given.load(Relaxed), &refusal),
            expected_status
        );
        assert_eq!(
            status_for(false, Some(Ok(())), false, given.load(Relaxed), &refusal),
            ""
        );
    }

    #[test]
    fn stale_refusal_cannot_consume_a_new_toggle_epoch() {
        let wanted = AtomicBool::new(true);
        let given = AtomicU32::new(NONE);
        let asked = AtomicBool::new(false);
        let refusal = Mutex::new(RefusalState::default());
        let hr = update_tick(true, true, &given, &asked, &refusal, |_| {
            set_wanted(false, &wanted, &refusal);
            set_wanted(true, &wanted, &refusal);
            E_FAIL
        });
        assert_eq!(hr, E_FAIL);
        let state = refusal.lock().unwrap();
        assert_eq!((state.epoch, state.count, state.last_hr), (2, 0, None));
    }

    #[test]
    fn toggling_off_and_on_resets_enable_refusal_cap() {
        let wanted = AtomicBool::new(false);
        let given = AtomicU32::new(NONE);
        let asked = AtomicBool::new(false);
        let refusal = Mutex::new(RefusalState::default());

        set_wanted(true, &wanted, &refusal);
        for _ in 0..MAX_ENABLE_REFUSALS {
            let hr = update_tick(
                wanted.load(Relaxed),
                true,
                &given,
                &asked,
                &refusal,
                |data| {
                    assert_eq!(data.map(|d| d.mode), Some(MODE_ON));
                    E_FAIL
                },
            );
            assert_eq!(hr, E_FAIL);
        }

        // Redundant set(true) preserves the refusal cap.
        set_wanted(true, &wanted, &refusal);
        let mut calls = Vec::new();
        let hr = update_tick(
            wanted.load(Relaxed),
            true,
            &given,
            &asked,
            &refusal,
            |data| {
                calls.push(data.map(|d| d.mode));
                S_OK
            },
        );
        assert_eq!(hr, S_OK);
        assert!(calls.is_empty());
        assert_eq!(
            status_for(
                wanted.load(Relaxed),
                Some(Ok(())),
                false,
                given.load(Relaxed),
                &refusal
            ),
            format!("Not available: {}", enable_refusal_reason(E_FAIL))
        );

        // Toggling off clears the refusal state and status, and toggling back on gives a fresh window.
        set_wanted(false, &wanted, &refusal);
        assert_eq!(
            status_for(
                wanted.load(Relaxed),
                Some(Ok(())),
                false,
                given.load(Relaxed),
                &refusal
            ),
            ""
        );
        {
            let state = *refusal.lock().unwrap_or_else(PoisonError::into_inner);
            assert_eq!(state.count, 0);
            assert_eq!(state.last_hr, None);
        }

        set_wanted(true, &wanted, &refusal);
        assert_eq!(
            status_for(
                wanted.load(Relaxed),
                Some(Ok(())),
                false,
                given.load(Relaxed),
                &refusal
            ),
            "Given to the driver at the title's next game tick."
        );
        for _ in 0..MAX_ENABLE_REFUSALS {
            let hr = update_tick(
                wanted.load(Relaxed),
                true,
                &given,
                &asked,
                &refusal,
                |data| {
                    assert_eq!(data.map(|d| d.mode), Some(MODE_ON));
                    S_FALSE
                },
            );
            assert_eq!(hr, S_FALSE);
        }
        calls.clear();
        let hr = update_tick(
            wanted.load(Relaxed),
            true,
            &given,
            &asked,
            &refusal,
            |data| {
                calls.push(data.map(|d| d.mode));
                S_OK
            },
        );
        assert_eq!(hr, S_OK);
        assert!(calls.is_empty());
        assert_eq!(
            status_for(
                wanted.load(Relaxed),
                Some(Ok(())),
                false,
                given.load(Relaxed),
                &refusal
            ),
            format!("Not available: {}", enable_refusal_reason(S_FALSE))
        );

        // Another off/on toggle succeeds when the driver accepts MODE_ON.
        set_wanted(false, &wanted, &refusal);
        set_wanted(true, &wanted, &refusal);
        calls.clear();
        let hr = update_tick(
            wanted.load(Relaxed),
            true,
            &given,
            &asked,
            &refusal,
            |data| {
                calls.push(data.map(|d| d.mode));
                S_OK
            },
        );
        assert_eq!(hr, S_OK);
        assert_eq!(calls, [Some(MODE_ON), None]);
        assert_eq!(given.load(Relaxed), MODE_ON);
        assert_eq!(
            status_for(
                wanted.load(Relaxed),
                Some(Ok(())),
                false,
                given.load(Relaxed),
                &refusal
            ),
            ""
        );
    }

    #[test]
    fn markers_are_the_sdk_bitfields() {
        // unused0, unused1, signalFgFrameType, isInterpolatedFrame,
        // signalGetUserInputIdx, signalEndOfFrameIdx: bits 0..5.
        assert_eq!(SIGNAL_FG_FRAME_TYPE, 4);
        assert_eq!(IS_INTERPOLATED_FRAME, 8);
        assert_eq!(SIGNAL_END_OF_FRAME, 32);
        let data = ApiDataV2::marker(None);
        assert_eq!(data.version, 2);
        assert_eq!(data.flags, SIGNAL_END_OF_FRAME);
    }

    #[test]
    fn anti_lag_starts_off_is_asked_and_yields_to_framegen() {
        // Off until the settings ask; asking loads nothing.
        assert!(!wanted());
        set(true);
        assert!(wanted());
        set(false);
        assert!(!wanted());

        assert!(!should_run(false, false));
        assert!(!should_run(false, true));
        assert!(should_run(true, false));
        assert!(!should_run(true, true));
    }
}

#[test]
fn feedback_waits_for_disable_and_explains_absence_before_a_pause() {
    let refusals = Mutex::new(RefusalState::default());
    for fg in [false, true] {
        let message = status_for(true, Some(Err("No adapter")), fg, NONE, &refusals);
        assert_eq!(message, "Not available: No adapter");
        assert_eq!(status_for(false, None, fg, NONE, &refusals), "");
        assert_eq!(status_for(false, Some(Ok(())), fg, MODE_OFF, &refusals), "");
        assert!(status_for(false, Some(Ok(())), fg, MODE_ON, &refusals).contains("Waiting"));
    }
    assert!(status_for(true, Some(Ok(())), true, MODE_ON, &refusals).contains("Waiting"));
    assert!(status_for(true, Some(Ok(())), true, MODE_OFF, &refusals).contains("frame generation"));
}
