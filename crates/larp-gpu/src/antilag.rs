//! AMD Radeon Anti-Lag 2 (the F10 menu's option, or `LARP_ANTILAG2`; on by
//! default with an AMD card, off with others): asks the AMD driver
//! (`amdxc64.dll`, `AmdExtD3DCreateInterface`) to pace each frame's game tick
//! right before the title reads input.
//!
//! Ported from the v0.4.5.1 module (`eikkapine/jaxe` snapshot `amd`
//! `09023980`, via RedHex `9ef8e0d3`), with the per-tick call changed for
//! Proton (below).
//!
//! The SDK asks for its `Update` immediately before the application reads
//! the frame's input, which for this title is the start of a game tick on
//! its update thread (`apps/larp` `hooks::ingame_ticking`, before
//! `reflex::tick_begin`). The submit thread runs the frame a tick or two
//! after the update that read the input, so a call there would pace the
//! wrong frame; the update thread is where Reflex sleeps for the same
//! reason ([`crate::reflex`]). Outside the game (menus, the loading screen)
//! no tick runs and the driver is not called: the last mode it was given
//! stands until the next tick.
//!
//! # What an `Update` is, under Wine/Proton
//!
//! The title's host device is vkd3d-proton's, and `AmdExtD3DCreateInterface`
//! in Proton's `amdxc64.dll` answers the `IAmdExtAntiLagApi` IID by asking
//! the device for it (`QueryInterface`), so the interface is vkd3d-proton's
//! own `d3d12_amd_ext_anti_lag`. Read from GE-Proton11-17's `d3d12core.dll`
//! (disassembled, never run), its `UpdateAntiLagState(data)` is:
//!
//! - `data` is `APIData_v1` (`size == 0x20`, `version == 1`): the mode
//!   (`data.mode == 1` is on) and the frame cap (`data.max_fps`) are stored
//!   under a spin lock and nothing else happens. No Vulkan call is made;
//!   `APIData_v2` (`size == 0xb0`) is accepted and ignored; any other
//!   version returns `E_INVALIDARG`. Nothing is paced.
//! - `data == NULL`: the frame's pacing. It calls `vkAntiLagUpdateAMD`
//!   (`VK_AMD_anti_lag`, `VkAntiLagDataAMD` with the stored mode and cap,
//!   no presentation info), and, with the mode on, notes the frame in
//!   vkd3d-proton's own bookkeeping around it.
//! - It returns `S_OK` without doing anything when the device was made
//!   without `VK_AMD_anti_lag` (its field at `+0x24a8` is zero).
//!
//! So here the mode is set once, at creation and at each change
//! (`Update(&v1)`), and each game tick that runs it calls `Update(NULL)`.
//! v0.4.5.1 called `Update(&v1)` at each tick, which under Proton only
//! stored the mode again and paced nothing; the v0.4.5.1 comment that a
//! second `Update` "counts as another frame" does not hold for this
//! backend (the configuring call is no frame, the `NULL` one is).
//! On a native AMD driver (not Wine) the SDK's own call is `Update(&v1)` at
//! each frame and `NULL` is not known to be accepted; it is kept as it was
//! there, and not tested.
//!
//! - Automatically off while frame generation runs (Anti-Lag 2 and
//!   generated frames both pace the queue): the driver is told off once as
//!   soon as [`crate::dlssfg`] generates, and on again once it stops.
//! - Nothing is looked for, loaded or called until it is wanted; the
//!   default is on with an AMD card only.
//! - A silent no-op, logged once, when the AMD driver extension is
//!   unavailable (a card of another make, `amdxc64.dll` not loaded, or a
//!   driver that does not export `AmdExtD3DCreateInterface` or refuses the
//!   interface). The tick path then costs one atomically-loaded flag.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};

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
const _: () = assert!(std::mem::size_of::<ApiDataV1>() == 32);

/// The SDK's modes (`ffx_antilag2_dx12.h`: 0 quiet, 1 on, 2 off), which
/// are `VK_ANTI_LAG_MODE_{DRIVER_CONTROL,ON,OFF}_AMD` too.
const MODE_ON: u32 = 1;
const MODE_OFF: u32 = 2;

impl ApiDataV1 {
    fn mode(mode: u32) -> ApiDataV1 {
        ApiDataV1 { size: 32, version: 1, mode, control: std::ptr::null(), control_len: 0, max_fps: 0 }
    }
}

/// `IUnknown` + `Update`.
#[repr(C)]
struct Vtbl {
    _query: usize,
    _add_ref: usize,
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
    /// `Update(&APIData_v1)`: the mode (and no frame cap). Under
    /// Wine/Proton it only stores them (module comment).
    fn configure(&self, mode: u32) -> HRESULT {
        let mut data = ApiDataV1::mode(mode);
        // SAFETY: live interface returned by AmdExtD3DCreateInterface; first word is its vtable;
        // `data` lives through the call.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).update)(self.0, (&raw mut data).cast())
        }
    }

    /// `Update(NULL)`: this tick's frame, paced in the mode last configured
    /// (vkd3d-proton: `vkAntiLagUpdateAMD`).
    fn frame(&self) -> HRESULT {
        // SAFETY: live interface returned by AmdExtD3DCreateInterface; first
        // word is its vtable; `NULL` is vkd3d-proton's frame call (module
        // comment, from its `UpdateAntiLagState`: `test rdx,rdx; je` to the
        // path that builds `VkAntiLagDataAMD` and calls `vkAntiLagUpdateAMD`).
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).update)(self.0, std::ptr::null_mut())
        }
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        // SAFETY: `Api` owns the one reference AmdExtD3DCreateInterface handed
        // out; releasing it once here frees an interface `create()` refused.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).release)(self.0);
        }
    }
}

/// What the layer's settings ask for: [`DEFAULT`] until they give a value
/// (the file, `LARP_ANTILAG2`, or the F10 menu, through `larp_hle::settings`).
static WANTED: AtomicU8 = AtomicU8::new(DEFAULT);
const OFF: u8 = 0;
const ON: u8 = 1;
/// Nothing asked: on with an AMD card, off with any other.
const DEFAULT: u8 = 2;
/// The mode last given to the driver ([`MODE_ON`] or [`MODE_OFF`]),
/// [`NONE`] before the first tick that gave one.
static GIVEN: AtomicU32 = AtomicU32::new(NONE);
/// Whether the layer was asked for Anti-Lag 2 at the call the driver was
/// last given [`GIVEN`] for, which tells a change of the option from one of
/// frame generation in the log.
static ASKED: AtomicU8 = AtomicU8::new(OFF);
const NONE: u32 = u32::MAX;
/// Serializes the driver's calls (the SDK's are not to overlap).
static GIVING: Mutex<()> = Mutex::new(());

/// Asks for Anti-Lag 2 (`Some(true)`), for it off, or for the default
/// (`None`: on with an AMD card), from any thread at any time: the settings
/// do this at start and the menu while the title runs. The driver hears it
/// at the next game tick; while off, nothing is loaded.
pub fn set(on: Option<bool>) {
    WANTED.store(
        match on {
            Some(true) => ON,
            Some(false) => OFF,
            None => DEFAULT,
        },
        Relaxed,
    );
}

/// For the settings menu: how Anti-Lag 2 stands now. Empty while it runs;
/// otherwise why it cannot, or where the last change went.
pub fn status() -> String {
    if !wanted() {
        return String::new();
    }
    // The driver's absence first: frame generation stopping would not help.
    if let Some(Err(why)) = API.get() {
        return format!("Not there: {why}.");
    }
    if fg_enabled() {
        return "Off while frame generation runs.".to_owned();
    }
    match API.get() {
        Some(Ok(_)) if GIVEN.load(Relaxed) == MODE_ON => String::new(),
        _ => "Given to the driver at the title's next game tick.".to_owned(),
    }
}

pub(crate) fn should_run(wanted: bool, fg_enabled: bool) -> bool {
    wanted && !fg_enabled
}

/// Whether the settings leave it wanted: asked on, or left at default with
/// an AMD card (the host's, once it is known).
fn wanted() -> bool {
    wanted_by(WANTED.load(Relaxed), crate::vendor::amd())
}

fn wanted_by(asked: u8, amd: bool) -> bool {
    match asked {
        ON => true,
        OFF => false,
        _ => amd,
    }
}

/// Whether frames are being generated: the same condition `crate::dlssfg`
/// takes its generation gate by, so Anti-Lag yields exactly while a
/// generated frame is pacing the queue.
///
/// - larp's own FSR/DLSS path: a count was taken at a present
///   (`generated_each() != 0`);
/// - Streamline's DLSS-G: it owns the frame generation and a count is asked
///   for (`streamline::active()` and `asked_count() != 0`), since that
///   backend generates at each present without a count of ours.
fn fg_enabled() -> bool {
    crate::dlssfg::generated_each() != 0
        || (crate::streamline::active() && crate::dlssfg::asked_count() != 0)
}

/// The driver's interface, or why there is none; looked for at the first
/// tick that asks for it, and never while the option is off.
static API: OnceLock<Result<Api, String>> = OnceLock::new();

/// The driver's interface: `make` allows the first call to create it.
fn api(make: bool) -> Option<&'static Api> {
    let loaded = if make {
        API.get_or_init(|| {
            let made = crate::host::host()
                .map(|h| h.device.clone())
                .ok_or_else(|| "no host device".to_owned())
                .and_then(|device| create(&device));
            match &made {
                Ok(_) => tracing::info!("Anti-Lag 2 active"),
                Err(why) => tracing::info!("Anti-Lag 2 requested but unavailable: {why}"),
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
    let api = Api(out);
    let hr = api.configure(MODE_ON);
    if hr.is_err() {
        return Err(format!("driver refused Anti-Lag 2 initialization ({hr:?})"));
    }
    Ok(api)
}

/// What a tick says to the driver.
#[derive(Debug, PartialEq, Eq)]
enum Say {
    /// Nothing: not running, and the driver was not given the mode on.
    Nothing,
    /// Configure the mode, then (if it runs) the frame's own call.
    Mode { mode: u32, frame: bool },
    /// Only the frame's call: the mode stands as given.
    Frame,
}

/// What the tick at which the option `run`s (or does not) says, given the
/// mode last given, on Wine/Proton (`proton`) or not.
fn say(run: bool, given: u32, proton: bool) -> Say {
    match (run, given == MODE_ON, proton) {
        (false, false, _) => Say::Nothing,
        (false, true, _) => Say::Mode { mode: MODE_OFF, frame: false },
        // Native driver: the SDK's own call, the mode, at each frame.
        (true, _, false) => Say::Mode { mode: MODE_ON, frame: false },
        (true, false, true) => Say::Mode { mode: MODE_ON, frame: true },
        (true, true, true) => Say::Frame,
    }
}

/// One game tick's start, on the title's update thread, before the tick
/// reads the pad: on while no frame is generated, told off once when
/// generation starts. Under Wine/Proton the mode is given when it changes
/// and the frame's pacing at every tick (module comment).
///
/// Outside the game there is no tick, so the driver is not called there;
/// the last mode it was given stands. Turning the option off (the menu) is
/// given at the next tick, once, and then nothing.
pub fn tick_start() {
    let wanted = wanted();
    // Off, and the driver is not on (never told, or already told off):
    // nothing to load or take back. This is all a tick costs without the
    // option, before and after it was ever on.
    if !wanted && GIVEN.load(Relaxed) != MODE_ON {
        return;
    }
    let run = should_run(wanted, fg_enabled());
    let _one = GIVING.lock().unwrap_or_else(PoisonError::into_inner);
    let given = GIVEN.load(Relaxed);
    // Only a tick that runs Anti-Lag 2 may create the interface: frame
    // generation starting or the option going off uses the one there is.
    let fresh = run && API.get().is_none();
    let proton = crate::vendor::wine();
    let said = say(run, given, proton);
    if said == Say::Nothing {
        return;
    }
    let Some(api) = api(run) else {
        return;
    };
    let mut hr = HRESULT(0);
    match said {
        Say::Mode { mode, frame } => {
            // An interface made at this tick was configured on by `create`.
            if !fresh || mode != MODE_ON {
                hr = api.configure(mode);
            }
            if hr.is_ok() && frame {
                hr = api.frame();
            }
        }
        Say::Frame => hr = api.frame(),
        Say::Nothing => {}
    }
    let mode = if run { MODE_ON } else { MODE_OFF };
    if hr.is_err() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(?hr, run, "Anti-Lag 2: the driver refused a tick's update (said once)"));
    } else if given != NONE && run != (given == MODE_ON) {
        if u8::from(wanted) != ASKED.load(Relaxed) {
            tracing::info!("Anti-Lag 2 {}", if run { "on" } else { "off" });
        } else {
            tracing::info!("Anti-Lag 2: frame generation {}", if run { "stopped, on again" } else { "started, off" });
        }
    }
    ASKED.store(u8::from(wanted), Relaxed);
    GIVEN.store(mode, Relaxed);
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT, MODE_OFF, MODE_ON, NONE, OFF, ON, Say, say, set, should_run, wanted_by};

    #[test]
    fn antilag2_default_follows_the_card_is_asked_and_yields_to_framegen() {
        // Asked on or off wins over the card; left at default it is on with
        // an AMD card and off with any other.
        assert!(wanted_by(ON, false));
        assert!(!wanted_by(OFF, true));
        assert!(wanted_by(DEFAULT, true));
        assert!(!wanted_by(DEFAULT, false));
        // `set` takes the three states (the settings' `None` is the default).
        for (asked, stored) in [(Some(true), ON), (Some(false), OFF), (None, DEFAULT)] {
            set(asked);
            assert_eq!(super::WANTED.load(std::sync::atomic::Ordering::Relaxed), stored);
        }
        set(None);

        assert!(!should_run(false, false));
        assert!(!should_run(false, true));
        assert!(should_run(true, false));
        assert!(!should_run(true, true));
    }

    #[test]
    fn under_proton_the_mode_is_given_on_change_and_the_frame_at_every_tick() {
        // First running tick: mode on, then the frame; after it, the frame
        // alone at every tick (the configuring call paces nothing there).
        assert_eq!(say(true, NONE, true), Say::Mode { mode: MODE_ON, frame: true });
        assert_eq!(say(true, MODE_ON, true), Say::Frame);
        assert_eq!(say(true, MODE_ON, true), Say::Frame);
        // Frame generation starts: off once, then nothing; it stops: on again.
        assert_eq!(say(false, MODE_ON, true), Say::Mode { mode: MODE_OFF, frame: false });
        assert_eq!(say(false, MODE_OFF, true), Say::Nothing);
        assert_eq!(say(true, MODE_OFF, true), Say::Mode { mode: MODE_ON, frame: true });
        // Never told anything and not running: nothing, nothing loaded.
        assert_eq!(say(false, NONE, true), Say::Nothing);
    }

    #[test]
    fn on_a_native_driver_the_mode_is_given_at_every_tick_as_it_was() {
        assert_eq!(say(true, NONE, false), Say::Mode { mode: MODE_ON, frame: false });
        assert_eq!(say(true, MODE_ON, false), Say::Mode { mode: MODE_ON, frame: false });
        assert_eq!(say(false, MODE_ON, false), Say::Mode { mode: MODE_OFF, frame: false });
        assert_eq!(say(false, MODE_OFF, false), Say::Nothing);
    }
}
