// VODKA Continued, 2026-12-27. Show both the effective limit and Windows budget in the overlays.
// VODKA Continued, 2026-12-27. Apply the desktop startup restriction before device setup.
// VODKA Continued, 2026-12-27. Native performance advisor (main f71bf6b6).
// VODKA Continued, 2026-12-27. Log which DRED settings the native renderer requested.
// VODKA Continued, 2026-12-27. Apply the launch cap to native local memory pressure and reporting.
// VODKA Continued, 2026-12-26. Isolate tests sharing the renderer device and counters.
// VODKA Continued, 2026-12-26. Adapted AMD preparation from cryptical1864, Hustler #7 (GPL-3.0-or-later).
// https://git.gtahub.st/skodar/CoinTosser/pulls/7 at 9db0484506c152a78df407e1802ec41949fca086
//! The card this renderer draws with (`docs/PC_RENDER.md`, "The card"): which one, what it has to be able to do, its device.
//!
//! A console has one chip, and the game was built for it. A PC has any card or several, so what the game takes for granted is asked here, once and
//! before anything is made: a card that is not enough is named together with all it lacks.
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, PCSTR};

use super::{crash, driver_profile, sampler_places};
use crate::d3d::err;

include!("capabilities.rs");

// VODKA Continued, 2026-12-28. Sample the renderer's local pools on the panels worker.
pub(super) mod local;
// VODKA Continued, 2026-12-29. Use the existing pressure reading for the launcher history.
mod observed;
pub(crate) use super::hooks::{copied_bytes, hud_pools};

/// The card's device and the queue for graphics, once [`make`] has made them, and the bytes of memory it has.
pub(super) struct Card {
    pub(super) device: ID3D12Device,
    pub(super) graphics: ID3D12CommandQueue,
    amd: bool,
    /// Radeon RX 9000 and AI PRO R9700: what Ray Regeneration runs on.
    pub(super) rdna4: bool,
    pub(super) nvidia: bool,
    pub(super) memory: u64,
    /// (Kept, so that the samplers keep their places.)
    _samplers: Vec<ID3D12RootSignature>,
}

static CARD: OnceLock<Card> = OnceLock::new();

pub(super) fn get() -> Option<&'static Card> {
    CARD.get()
}

/// Local usage and the effective budget for pressure decisions and F9.
/// Keep the actual card size and non-local memory independent of this cap.
pub(super) fn memory_used() -> Option<[u64; 2]> {
    let [used, system] = memory_of(DXGI_MEMORY_SEGMENT_GROUP_LOCAL)?;
    Some([used, local_budget(system)])
}

pub(super) fn shared_usage() -> Option<[u64; 2]> {
    memory_of(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL)
}

fn requested_bytes(value: &str) -> Option<u64> {
    let mb = value.trim().parse::<u64>().ok()?;
    if mb < 512 { return None; }
    mb.checked_mul(1 << 20)
}

pub(super) fn local_budget(system: u64) -> u64 {
    // The request is per launch. Windows can revise its budget at any time.
    static CAP: OnceLock<Option<u64>> = OnceLock::new();
    let cap = CAP.get_or_init(|| {
        let bytes = requested_bytes(&std::env::var("LARP_CARD_BUDGET_MB").ok()?)?;
        tracing::info!("PC renderer: local memory budget capped at {} MiB", bytes >> 20);
        Some(bytes)
    });
    capped_budget(system, *cap)
}

fn capped_budget(system: u64, cap: Option<u64>) -> u64 {
    cap.map_or(system, |bytes| bytes.min(system))
}

static VRAM_LIMIT_BYTES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn set_vram_limit_mb(mb: Option<u64>) {
    VRAM_LIMIT_BYTES.store(mb.unwrap_or_default().saturating_mul(1 << 20), Relaxed);
    if get().is_some() {
        IS_SHORT.store(memory_used().is_some_and(|[used, room]| low_memory(used, room)), Relaxed);
    }
}

fn cap_budget(room: u64, pretend_bytes: u64, launcher_bytes: u64, limit_bytes: u64) -> u64 {
    [pretend_bytes, launcher_bytes, limit_bytes].into_iter().filter(|&cap| cap != 0).fold(room, u64::min)
}

/// Startup overrides and the live limit can only reduce the local DXGI budget.
pub(super) fn pretended(room: u64) -> u64 {
    static CAPS: OnceLock<[u64; 2]> = OnceLock::new();
    let [pretend, launcher] = *CAPS.get_or_init(|| {
        ["LARP_PRETEND_BUDGET_MB", "LARP_CARD_BUDGET_MB"].map(|name| {
            std::env::var(name).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or_default().saturating_mul(1 << 20)
        })
    });
    cap_budget(room, pretend, launcher, VRAM_LIMIT_BYTES.load(Relaxed))
}

/// So much of what Windows gives us is left free, or the card's memory is short.
const SHORT: u64 = 768 << 20;
static IS_SHORT: AtomicBool = AtomicBool::new(false);

pub(super) fn low_memory(used: u64, budget: u64) -> bool {
    budget.saturating_sub(used) < SHORT
}

#[cfg(test)]
thread_local! {
    pub(super) static PRETEND_SHORT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static PRIORITIES: std::cell::RefCell<Vec<D3D12_RESIDENCY_PRIORITY>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A frame ended: whether the card's memory is short is looked at anew.
pub(super) fn look() {
    let revision = crate::settings::vram_revision();
    let reading = hud_memory();
    IS_SHORT.store(reading.is_some_and(|[used, room, _]| low_memory(used, room)), Relaxed);
    if let Some(sample) = reading {
        observed::frame(revision, sample);
    }
}

/// Whether the card's memory is short: what is only kept for the next one who might want it goes back at once then.
pub(super) fn short() -> bool {
    #[cfg(test)]
    if PRETEND_SHORT.get() {
        return true;
    }
    IS_SHORT.load(Relaxed)
}

/// What is kept for so long with nothing in it is not wanted any more.
const KEPT: Duration = Duration::from_secs(5);

/// Whether memory nothing has been in since then goes back to the card. (By the clock and not by frames alone: those are longest when there is not
/// enough memory.)
pub(super) fn is_done_with(since: Instant) -> bool {
    short() || since.elapsed() >= KEPT
}

#[cfg(test)]
static HEAP_PRIORITIES: Mutex<BTreeMap<usize, (D3D12_RESIDENCY_PRIORITY, u64)>> = Mutex::new(BTreeMap::new());

#[cfg(test)]
pub(super) fn clear_priorities() {
    HEAP_PRIORITIES.lock().unwrap_or_else(PoisonError::into_inner).clear();
}

#[cfg(test)]
pub(super) fn heap_priority(heap: &ID3D12Heap) -> Option<(D3D12_RESIDENCY_PRIORITY, u64)> {
    HEAP_PRIORITIES.lock().unwrap_or_else(PoisonError::into_inner).get(&(heap.as_raw() as usize)).copied()
}

/// When the card's memory is short, ask Windows to put away the textures of the files first. The textures drawn to and the heaps of the space come
/// above ordinary textures, and the fields above them all. A placed texture counts with its heap.
pub(super) fn priority(device: &ID3D12Device, memory: &ID3D12Pageable, how: D3D12_RESIDENCY_PRIORITY) {
    let Ok(device) = device.cast::<ID3D12Device1>() else { return };
    // SAFETY: a live heap or committed resource. Both lists live for the call. On failure the default priority stands.
    let _set = unsafe { device.SetResidencyPriority(1, &Some(memory.clone()), &how) };
    #[cfg(test)]
    if _set.is_ok() {
        PRIORITIES.with_borrow_mut(|all| all.push(how));
        let mut by_heap = HEAP_PRIORITIES.lock().unwrap_or_else(PoisonError::into_inner);
        let key = memory.as_raw() as usize;
        let count = by_heap.get(&key).map_or(0, |&(_, n)| n) + 1;
        by_heap.insert(key, (how, count));
    }
}

/// Active card memory kept above ordinary file textures (`HIGH`), or above render targets too (`MAXIMUM` when `above` holds).
pub(super) fn stays(device: &ID3D12Device, heap: &ID3D12Heap, above: bool) {
    let how = if above { D3D12_RESIDENCY_PRIORITY_MAXIMUM } else { D3D12_RESIDENCY_PRIORITY_HIGH };
    if let Ok(pageable) = heap.cast::<ID3D12Pageable>() {
        priority(device, &pageable, how);
    }
}

/// An empty heap kept only in reserve yields to live textures and active heaps when local memory is short.
pub(super) fn idle(device: &ID3D12Device, heap: &ID3D12Heap) {
    if let Ok(pageable) = heap.cast::<ID3D12Pageable>() {
        priority(device, &pageable, D3D12_RESIDENCY_PRIORITY_LOW);
    }
}

/// The bytes in the card's memory, how many there is room for, and how many lie beside it: ordinary memory the card reads, slowly. Some are there on
/// purpose, and what was put away for want of room comes on top.
pub(super) fn memory() -> Option<[u64; 3]> {
    let ([used, room], [beside, _]) = (memory_used()?, memory_of(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL)?);
    Some([used, room, beside])
}

/// The same in a few words, for the log.
pub(super) fn memory_line([used, room, beside]: [u64; 3]) -> String {
    format!("{} of {} MiB on the card, {} beside it", used >> 20, room >> 20, beside >> 20)
}

/// What this process has of one kind of memory, and what Windows gives it.
fn memory_of(kind: DXGI_MEMORY_SEGMENT_GROUP) -> Option<[u64; 2]> {
    let [used, budget] = queried_memory(kind)?;
    let room = if kind == DXGI_MEMORY_SEGMENT_GROUP_LOCAL { pretended(budget) } else { budget };
    Some([used, room])
}

/// One DXGI reading, with the live limit reported separately from Windows' own budget.
pub(crate) fn hud_memory() -> Option<[u64; 3]> {
    let [used, budget] = queried_memory(DXGI_MEMORY_SEGMENT_GROUP_LOCAL)?;
    Some([used, local_budget(pretended(budget)), budget])
}

fn queried_memory(kind: DXGI_MEMORY_SEGMENT_GROUP) -> Option<[u64; 2]> {
    static ADAPTER: OnceLock<Option<IDXGIAdapter3>> = OnceLock::new();
    let device = &get()?.device;
    // SAFETY: plain creations and questions.
    let adapter = ADAPTER.get_or_init(|| unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        factory.EnumAdapterByLuid(device.GetAdapterLuid()).ok()
    });
    let mut said = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: as above.
    unsafe { adapter.as_ref()?.QueryVideoMemoryInfo(0, kind, &mut said) }.ok()?;
    Some([said.CurrentUsage, said.Budget])
}

/// The cards of this PC, the one Windows (or the player, in its settings) wants for a game first.
fn cards() -> Result<Vec<(IDXGIAdapter1, DXGI_ADAPTER_DESC1)>, String> {
    // SAFETY: plain creations and queries.
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).map_err(err("the list of graphics cards"))?;
        let all = (0..).map_while(|i| factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(i, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).ok());
        Ok(all
            .filter_map(|card| card.GetDesc1().ok().map(|said| (card, said)))
            // (Windows lists a program that draws on the processor among them.)
            .filter(|(_, said)| said.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            .collect())
    }
}

const AMD: u32 = 0x1002;

fn preferred_is_amd<T>(cards: &[(T, DXGI_ADAPTER_DESC1)], requested: Option<&str>) -> bool {
    let pick = match requested.filter(|id| !id.is_empty()) {
        Some(id) => cards.iter().find(|(_, desc)| adapter_id(desc.AdapterLuid) == id),
        None => cards.first(),
    };
    pick.is_some_and(|(_, desc)| desc.VendorId == AMD)
}

fn preferred_amd_adapter() -> bool {
    static PREFERRED: OnceLock<bool> = OnceLock::new();
    *PREFERRED.get_or_init(|| {
        let requested = std::env::var("VODKA_NATIVE_ADAPTER").ok();
        cards().is_ok_and(|all| preferred_is_amd(&all, requested.as_deref()))
    })
}

pub(super) fn has_amd() -> bool {
    get().map_or_else(preferred_amd_adapter, |card| card.amd)
}

pub(super) fn rdna4(vendor: u32, device: u32) -> bool {
    vendor == AMD && matches!(device, 0x7550 | 0x7551 | 0x7590)
}

pub(super) fn is_amd() -> bool {
    get().is_some_and(|card| card.amd)
}

#[cfg(test)]
pub(super) fn test_card(vendor: u32) -> Option<IDXGIAdapter1> {
    cards().ok()?.into_iter().find(|(_, desc)| desc.VendorId == vendor).map(|(card, _)| card)
}

#[cfg(test)]
pub(super) fn test_amd(device: &ID3D12Device) -> bool {
    // SAFETY: test devices are created independently of the global card.
    let id = unsafe { device.GetAdapterLuid() };
    cards().unwrap().iter().any(|(_, desc)| desc.AdapterLuid == id && desc.VendorId == AMD)
}

fn adapter_id(luid: LUID) -> String {
    format!("{:08x}{:08x}", luid.HighPart as u32, luid.LowPart)
}

/// Only the launcher-pinned GPU can be identified before D3D12 capability checks.
fn pinned_amd<T>(cards: Vec<(T, DXGI_ADAPTER_DESC1)>, requested: &str) -> Option<(T, DXGI_ADAPTER_DESC1)> {
    cards.into_iter().find(|(_, desc)| {
        desc.VendorId == AMD && adapter_id(desc.AdapterLuid) == requested
    })
}

pub(super) fn amd_before_device() -> Option<(Vec<u8>, LUID)> {
    let requested = std::env::var("VODKA_NATIVE_ADAPTER").ok()?;
    let (card, said) = pinned_amd(cards().ok()?, &requested)?;
    // SAFETY: a DXGI query on the selected adapter. No device has been created.
    let driver = unsafe { card.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok()?;
    let words = [said.VendorId, said.DeviceId, said.SubSysId, said.Revision].map(u32::to_le_bytes).concat();
    Some(([&words[..], &driver.to_le_bytes()].concat(), said.AdapterLuid))
}

/// What is to watch over the device has to be there before it: the debug layer (`LARP_D3D12_DEBUG`) and the record of what the card was at when
/// it stopped (`LARP_D3D12_DRED`, [`crash`]). Both cost speed.
fn watched() {
    // SAFETY: plain calls, before there is a device.
    unsafe {
        if std::env::var_os("LARP_D3D12_DEBUG").is_some() {
            let mut layer: Option<ID3D12Debug> = None;
            match D3D12GetDebugInterface(&mut layer) {
                Ok(()) => layer.iter().for_each(|l| l.EnableDebugLayer()),
                Err(e) => tracing::warn!(error = %e, "PC renderer: there is no debug layer of Direct3D on this PC (LARP_D3D12_DEBUG)"),
            }
        }
        if crash::watched() {
            let mut record: Option<ID3D12DeviceRemovedExtendedDataSettings> = None;
            match D3D12GetDebugInterface(&mut record).map(|()| record) {
                Ok(Some(r)) => {
                    let breadcrumbs = crash::breadcrumbs();
                    if breadcrumbs {
                        r.SetAutoBreadcrumbsEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
                    }
                    r.SetPageFaultEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
                    tracing::info!("PC renderer: DRED requested for {}", if breadcrumbs { "page faults and breadcrumbs" } else { "page faults" });
                }
                Ok(None) => tracing::warn!("PC renderer: DRED settings unavailable"),
                Err(e) => tracing::warn!(error = %e, "PC renderer: there is no record of what the card does (LARP_D3D12_DRED)"),
            }
        }
    }
}

/// A message of the debug layer's without its numbers: one says the same of many objects.
fn kind(text: &str) -> String {
    let number = |word: &str| word.starts_with("0x") || word.bytes().all(|c| c.is_ascii_digit());
    text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !number(word)).collect::<Vec<_>>().join(" ")
}

/// What the debug layer says goes into the log: what it says of many objects for the first two of them, and so many different things at the most.
fn hear(device: &ID3D12Device) {
    const TIMES: usize = 2;
    const KINDS: usize = 500;
    unsafe extern "system" fn said(_: D3D12_MESSAGE_CATEGORY, severity: D3D12_MESSAGE_SEVERITY, id: D3D12_MESSAGE_ID, text: PCSTR, _: *mut c_void) {
        static HEARD: Mutex<BTreeMap<(i32, String), usize>> = Mutex::new(BTreeMap::new());
        if severity.0 > D3D12_MESSAGE_SEVERITY_WARNING.0 {
            return;
        }
        // SAFETY: the layer's text, there until this returns.
        let text = unsafe { text.to_string() }.unwrap_or_default();
        let mut heard = HEARD.lock().unwrap_or_else(PoisonError::into_inner);
        let kinds = heard.len();
        let times = heard.entry((id.0, kind(&text))).or_default();
        *times += 1;
        if *times <= TIMES && kinds < KINDS {
            drop(heard);
            // (It also has something to say while a thread goes, which can write no log any more.)
            let _ = std::panic::catch_unwind(|| tracing::warn!("PC renderer: Direct3D's debug layer ({}): {text}", id.0));
        }
    }
    if std::env::var_os("LARP_D3D12_DEBUG").is_some()
        && let Ok(messages) = device.cast::<ID3D12InfoQueue1>()
    {
        let mut kept = 0;
        // SAFETY: a function that is always there.
        let heard = unsafe { messages.RegisterMessageCallback(Some(said), D3D12_MESSAGE_CALLBACK_FLAG_NONE, std::ptr::null_mut(), &mut kept) };
        tracing::info!("PC renderer: Direct3D's debug layer watches{}", if heard.is_ok() { "; what it says stands here" } else { "" });
    }
}

/// `D3D12_ERROR_INVALID_REDIST`: the runtime that the program names is not where it says.
const NO_RUNTIME: i32 = 0x887E_0003_u32 as i32;

fn device_of(card: &IDXGIAdapter1) -> Result<ID3D12Device, String> {
    let mut device: Option<ID3D12Device> = None;
    // SAFETY: a plain creation.
    unsafe { D3D12CreateDevice(card, D3D_FEATURE_LEVEL_12_0, &mut device) }.map_err(|e| {
        let why = err("no Direct3D 12 device")(e.clone());
        // (The program names the runtime it wants: `system::program`.)
        if e.code().0 == NO_RUNTIME { format!("{why} (the folder D3D12 with Microsoft's D3D12Core.dll belongs beside the program)") } else { why }
    })?;
    device.ok_or_else(|| "no Direct3D 12 device".into())
}

/// Makes the device of the first card that can do all it takes. An error says what each card lacks. Call once.
pub(super) fn make() -> Result<(), String> {
    watched();
    let mut refused = Vec::new();
    let requested = std::env::var("VODKA_NATIVE_ADAPTER").ok();
    for (card, said) in cards()? {
        let id = adapter_id(said.AdapterLuid);
        if requested.as_ref().is_some_and(|expected| *expected != id) {
            refused.push(format!("skipping {id}, a different GPU prepared the shaders"));
            continue;
        }
        let name = String::from_utf16_lossy(&said.Description).trim_end_matches('\0').to_owned();
        // This setting persists outside the installation. Never change it
        // during validation or ordinary native play.
        if said.VendorId == driver_profile::NVIDIA
            && std::env::var_os("VODKA_NATIVE_VALIDATE").is_none()
            && std::env::var("VODKA_NATIVE_ALLOW_PROFILE").as_deref() == Ok("1")
            && super::only_compiles().is_none()
            && !super::only_collects()
        {
            driver_profile::ask_for_room();
        }
        if said.VendorId == driver_profile::NVIDIA && super::only_compiles().is_none() {
            super::streamline::init(said.AdapterLuid);
        }
        let device = match device_of(&card) {
            Ok(device) => device,
            Err(why) => {
                refused.push(format!("{name}: {why}"));
                continue;
            }
        };
        let can = Can::of(&device);
        let lacks = can.lacks();
        if !lacks.is_empty() {
            refused.push(format!("{name} does not have {}", lacks.join(", ")));
            continue;
        }
        hear(&device);
        // (What the game's heaps are made of is opened from here on, before the game has it.)
        crate::system::pieces::open_with(&device)?;
        // (Before anything else is made with the device.)
        let samplers = sampler_places::take(&device)?;
        // SAFETY: plain creations and queries.
        let (graphics, driver) = unsafe {
            // (Frame generation wants the queue made its way.)
            let graphics: ID3D12CommandQueue = match super::streamline::device_made(&device) {
                Some(queue) => queue,
                None => device
                    .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
                    .map_err(err("the queue for graphics"))?,
            };
            (graphics, card.CheckInterfaceSupport(&IDXGIDevice::IID).unwrap_or(0) as u64)
        };
        let version: Vec<_> = (0..4).rev().map(|i| (driver >> (16 * i) & 0xffff).to_string()).collect();
        tracing::info!("PC renderer: the card: {name}, {} MiB, driver {}; {can:x?}", said.DedicatedVideoMemory >> 20, version.join("."));
        if !super::only_collects() && super::only_compiles().is_none() && std::env::var_os("VODKA_NATIVE_VALIDATE").is_none() {
            observed::adapter(name, said.VendorId, driver);
        }
        let _ = CARD.set(Card { device, graphics, amd: said.VendorId == AMD, rdna4: rdna4(said.VendorId, said.DeviceId), nvidia: said.VendorId == driver_profile::NVIDIA, memory: said.DedicatedVideoMemory as u64, _samplers: samplers });
        return Ok(());
    }
    Err(if refused.is_empty() { "this PC has no graphics card".into() } else { refused.join("; ") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_budget_and_pressure_boundaries() {
        assert_eq!(requested_bytes("511"), None);
        assert_eq!(requested_bytes("512"), Some(512 << 20));
        assert_eq!(requested_bytes("17592186044416"), None);
        let cap = requested_bytes("6144");
        assert_eq!(capped_budget(0, cap), 0);
        assert_eq!(capped_budget(4 << 30, cap), 4 << 30);
        assert_eq!(capped_budget(8 << 30, cap), 6 << 30);
        assert_eq!(capped_budget(8 << 30, None), 8 << 30);
        assert!(!low_memory(4 << 30, (4 << 30) + SHORT));
        assert!(low_memory(4 << 30, (4 << 30) + SHORT - 1));
        assert!(low_memory(u64::MAX, 0));
    }

    #[test]
    fn preferred_adapter_ignores_secondary_integrated_radeon_behind_discrete_gpu() {
        let desc = |vendor, low| DXGI_ADAPTER_DESC1 {
            VendorId: vendor,
            AdapterLuid: LUID { HighPart: 0, LowPart: low },
            ..Default::default()
        };
        let hybrid = [(1, desc(0x10de, 1)), (2, desc(AMD, 2))];
        assert!(!preferred_is_amd(&hybrid, None));
        assert!(!preferred_is_amd(&hybrid, Some("0000000000000001")));
        assert!(preferred_is_amd(&hybrid, Some("0000000000000002")));
        assert!(preferred_is_amd(&[(1, desc(AMD, 1)), (2, desc(0x10de, 2))], None));
    }

    #[test]
    fn smallest_nonzero_cap_wins_without_raising_the_hardware_budget() {
        assert_eq!(cap_budget(9, 0, 0, 0), 9);
        assert_eq!(cap_budget(9, 3, 5, 7), 3);
        assert_eq!(cap_budget(9, 0, 5, 7), 5);
        assert_eq!(cap_budget(9, 7, 5, 3), 3);
        assert_eq!(cap_budget(2, 7, 5, 3), 2);
        assert_eq!(cap_budget(0, 7, 5, 3), 0);
    }

    #[test]
    fn live_limit_round_trips_in_bytes() {
        let _guard = crate::d3d::tests::one_at_a_time();
        for (mb, bytes) in [(Some(6500), 6500 << 20), (Some(u64::MAX), u64::MAX), (Some(0), 0), (None, 0)] {
            set_vram_limit_mb(mb);
            assert_eq!(VRAM_LIMIT_BYTES.load(Relaxed), bytes);
        }
    }

    #[test]
    fn real_local_budget_can_be_capped_and_restored() {
        let _guard = crate::d3d::tests::one_at_a_time();
        let Some(gpu) = crate::render::testgpu::Gpu::get() else { return };
        // SAFETY: query the local segment of the test device's adapter.
        let (name, room) = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let adapter: IDXGIAdapter3 = factory.EnumAdapterByLuid(gpu.device.GetAdapterLuid()).unwrap();
            let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info).unwrap();
            (String::from_utf16_lossy(&adapter.GetDesc1().unwrap().Description), info.Budget)
        };
        let before = pretended(room);
        set_vram_limit_mb(Some(6144));
        let capped = pretended(room);
        set_vram_limit_mb(None);
        let restored = pretended(room);
        eprintln!("{}: DXGI {room}, before {before}, capped {capped}, restored {restored}", name.trim_end_matches('\0'));
        if std::env::var_os("LARP_PRETEND_BUDGET_MB").is_none() && std::env::var_os("LARP_CARD_BUDGET_MB").is_none() {
            assert_eq!(before, room);
        }
        assert_eq!(capped, before.min(6_442_450_944));
        assert_eq!(restored, before);
    }

    #[test]
    fn preparation_uses_only_the_pinned_amd_adapter() {
        let desc = |vendor, low| DXGI_ADAPTER_DESC1 {
            VendorId: vendor,
            AdapterLuid: LUID { HighPart: -2, LowPart: low },
            ..Default::default()
        };
        let pick = |id| pinned_amd(vec![(1, desc(AMD, 1)), (2, desc(0x10de, 2)), (3, desc(AMD, 3))], id).map(|(n, _)| n);
        // No family is refused by its name: what the device can do decides.
        let mut older = desc(AMD, 1);
        for (c, unit) in older.Description.iter_mut().zip("RX 6800 XT".encode_utf16()) {
            *c = unit;
        }
        assert_eq!(pinned_amd(vec![(1, older), (3, desc(AMD, 3))], "fffffffe00000001").map(|(n, _)| n), Some(1));
        assert_eq!(pick("fffffffe00000003"), Some(3));
        assert_eq!(pick("fffffffe00000001"), Some(1));
        for id in ["fffffffe00000002", "fffffffe00000004", "0000000000000003", "3", ""] {
            assert_eq!(pick(id), None);
        }
    }

    #[test]
    fn a_card_that_is_not_enough_is_told_all_it_lacks() {
        assert_eq!(Can::default().lacks().len(), 6);
        let enough = Can { model: 0x66, binding: 3, tiles: 2, mesh: 10, rays: 11, barriers: true };
        assert_eq!(enough.lacks(), Vec::<&str>::new());
        assert_eq!(Can { rays: 10, barriers: false, ..enough }.lacks().iter().map(|l| &l[..6]).collect::<Vec<_>>(), ["ray tr", "enhanc"]);
    }

    #[test]
    fn what_is_said_of_many_objects_is_one_kind() {
        let said = |object, slot| kind(&format!("ID3D12Device::CreateView: Resource (0x{object:016X}:'window {object:#x}') in slot {slot} is no 2D texture"));
        assert_eq!(said(0x255_B8B8_5D10_u64, 7), said(0x9, 341_573));
        assert_ne!(said(9, 7), kind("ID3D12Device::CreateView: Resource (0x9:'window 0x9') in slot 7 is no 3D texture"));
    }

    #[test]
    fn the_card_the_tests_draw_with_is_enough() {
        let _card_test = crate::d3d::tests::one_at_a_time();
        if crate::render::testgpu::Gpu::get().is_none() {
            return;
        }
        let all = cards().unwrap();
        let enough = all.iter().any(|(card, _)| device_of(card).is_ok_and(|device| Can::of(&device).lacks().is_empty()));
        assert!(enough, "{:?}", all.iter().map(|(card, _)| device_of(card).map(|d| Can::of(&d))).collect::<Vec<_>>());
    }
}
