//! Extra GPU record space at boot. The renderer already reserves 14 MiB above the
//! title's 18 MiB for aligned materials. Grow that 32 MiB baseline to the requested
//! total, dropping the extra materials first and then records if allocation fails.
//! The draw allocator still needs a per-thread destination if all 40,000 are live.

use std::cell::UnsafeCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use larp_game::hooks::{Function, Hooks, RecordPools};

/// Extra bytes added to GPU slabs R3 and R4 before `FUN_145c5ff00` allocates
/// them (4 MiB each, rounded to 64 KiB by the title).
const R3_EXTRA_BYTES: u64 = 4 * 1024 * 1024;
const R4_EXTRA_BYTES: u64 = 4 * 1024 * 1024;
/// Alignment and safety headroom reserved inside each extra slab allocation.
const SLAB_HEADROOM_BYTES: u64 = 1024 * 1024;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;
const STOCK_MATERIAL_MIB: u64 = 18 + 14;
const DEFAULT_MATERIAL_MIB: u64 = 64;
const MAX_MATERIAL_MIB: u64 = 256;
const SLICE_ALIGNMENT: u64 = 128;
const SLAB_PAGE_BYTES: u64 = 64 * KIB;

const RECORD48_STRIDE: u64 = 48;
const RECORD32_STRIDE: u64 = 32;

/// Stock 48-byte record pool count (20,000); we never shrink below stock.
const MIN_RECORD_COUNT: u32 = 20_000;
/// Default expanded count: 2x stock and equal to the 40,000-slot static BSS
/// per-frame deferred-free ring capacity (`0x27108 = 40_000 * 4 + 8`).
const DEFAULT_RECORD_COUNT: u32 = 40_000;
/// Hard ceiling matching the 40,000-slot static BSS per-frame deferred-free
/// ring (strictly below `u16::MAX`, `0x1FFFF` sentinel, and `0x60_0000 / 48`).
const MAX_RECORD_COUNT: u32 = 40_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PoolConfig {
    Default,
    Explicit(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MaterialBudget {
    bytes: u64,
}

impl MaterialBudget {
    const DEFAULT: Self = Self::from_mib(DEFAULT_MATERIAL_MIB);

    const fn from_mib(mib: u64) -> Self {
        let mib = if mib < STOCK_MATERIAL_MIB {
            STOCK_MATERIAL_MIB
        } else if mib > MAX_MATERIAL_MIB {
            MAX_MATERIAL_MIB
        } else {
            mib
        };
        Self { bytes: mib * MIB }
    }

    const fn reservation(self) -> u64 {
        match self.bytes - STOCK_MATERIAL_MIB * MIB {
            0 => 0,
            growth => growth + SLAB_PAGE_BYTES,
        }
    }

    const fn kib(self) -> u32 {
        (self.bytes / KIB) as u32
    }
}

struct At {
    rp: RecordPools,
    base: usize,
    records: Option<PoolConfig>,
    material: Option<MaterialBudget>,
}

static AT: OnceLock<At> = OnceLock::new();
static RECORDS_GROWN: AtomicBool = AtomicBool::new(false);
static MATERIAL_GROWN: AtomicBool = AtomicBool::new(false);
static LOGGED_RECORD32: AtomicBool = AtomicBool::new(false);

static ORIG_GPU_SLABS_INIT: AtomicUsize = AtomicUsize::new(0);
static ORIG_FRAMEHEAP_LAYOUT_INIT: AtomicUsize = AtomicUsize::new(0);
static ORIG_GPUPOOL_COUNT_LOOKUP: AtomicUsize = AtomicUsize::new(0);

fn at() -> &'static At {
    AT.get().expect("poolfix hooks installed before title runs")
}

/// Parses `LARP_RECORD_POOL`: unset/`1`/`on`/`true`/`auto` -> `Default`,
/// `0`/`off`/`false`/`no` -> `None`, integer -> clamped `Explicit(n)`.
fn parse_config(value: Option<&str>) -> Result<Option<PoolConfig>, String> {
    let Some(raw) = value else {
        return Ok(Some(PoolConfig::Default));
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Some(PoolConfig::Default));
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "0" | "off" | "false" | "no" => Ok(None),
        "1" | "on" | "true" | "auto" | "yes" => Ok(Some(PoolConfig::Default)),
        _ => match trimmed.parse::<u32>() {
            Ok(0) => Ok(None),
            Ok(n) => Ok(Some(PoolConfig::Explicit(n.clamp(MIN_RECORD_COUNT, MAX_RECORD_COUNT)))),
            Err(_) => Err(format!("invalid LARP_RECORD_POOL={raw:?}")),
        },
    }
}

fn parse_material_budget(value: Option<&str>) -> Result<Option<MaterialBudget>, String> {
    let trimmed = value.unwrap_or_default().trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "" | "on" | "true" | "auto" | "yes" => Ok(Some(MaterialBudget::DEFAULT)),
        "0" | "off" | "false" | "no" => Ok(None),
        _ => trimmed
            .parse()
            .map(|mib| Some(MaterialBudget::from_mib(mib)))
            .map_err(|_| format!("invalid LARP_MATERIAL_POOL_MIB={trimmed:?}")),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SlabGrowth {
    records: bool,
    material_bytes: u64,
}

impl SlabGrowth {
    fn attempts(records: bool, material: Option<MaterialBudget>) -> impl Iterator<Item = Self> {
        let material_bytes = material.map_or(0, MaterialBudget::reservation);
        let stock = Self { records: false, material_bytes: 0 };
        let without_material = Self { records, material_bytes: 0 };
        [(material_bytes != 0).then_some(Self { records, material_bytes }), records.then_some(without_material), Some(stock)]
            .into_iter()
            .flatten()
    }

    fn sizes(self, stock_r3: u64, stock_r4: u64) -> Option<(u64, u64)> {
        let (record_r3, record_r4) = if self.records { (R3_EXTRA_BYTES, R4_EXTRA_BYTES) } else { (0, 0) };
        Some((stock_r3.checked_add(record_r3)?.checked_add(self.material_bytes)?, stock_r4.checked_add(record_r4)?))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct R3Layout {
    material_start: u64,
    material_end: u64,
    records_start: u64,
    end: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct R3Slab {
    capacity: u64,
    heap_offset: u64,
    frame_kib: [u32; 2],
}

impl R3Slab {
    fn layout(self, material_kib: u32, records: u32) -> Option<R3Layout> {
        let frame_bytes = |kib: u32| u32::try_from(u64::from(kib) * KIB).ok().map(u64::from);
        let material_bytes = i32::try_from(u64::from(material_kib) * KIB).ok()? as u64;
        let material_start = frame_bytes(self.frame_kib[0])? + 2 * frame_bytes(self.frame_kib[1])?;
        let material_end = material_start + material_bytes;
        let records_start = self.heap_offset.checked_add(material_end)?.checked_next_multiple_of(RECORD48_STRIDE)? - self.heap_offset;
        let record_bytes = u64::from(records) * RECORD48_STRIDE;
        let end = if records == 0 { material_end } else { (records_start + record_bytes).next_multiple_of(SLICE_ALIGNMENT) };
        Some(R3Layout { material_start, material_end, records_start, end })
    }

    fn fits(self, material_kib: u32, records: u32) -> bool {
        self.layout(material_kib, records).is_some_and(|layout| layout.end <= self.capacity)
    }

    fn plan(self, stock: Slices, wanted: Slices) -> Slices {
        let records = if self.fits(stock.material_kib, wanted.records) { wanted.records } else { stock.records };
        let spare = self
            .layout(stock.material_kib, records)
            .and_then(|layout| self.capacity.checked_sub(layout.end))
            .map_or(0, |bytes| bytes / KIB);
        let wanted_kib = wanted.material_kib.max(stock.material_kib);
        let growth = u64::from(wanted_kib - stock.material_kib).min(spare) as u32;
        let grown = stock.material_kib + growth;
        let material_kib = [grown, grown.saturating_sub(1)].into_iter().find(|&kib| kib > stock.material_kib && self.fits(kib, records));
        Slices { material_kib: material_kib.unwrap_or(stock.material_kib), records }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slices {
    material_kib: u32,
    records: u32,
}

/// Computes a safe grown count strictly bounded by `MAX_RECORD_COUNT` and the
/// extra slab bytes available for `stride`-byte entries. Never shrinks `stock`
/// and leaves `stock == 0` untouched.
fn bounded_target(stock: u32, desired: u32, stride: u64, extra_slab_bytes: u64) -> u32 {
    if stock == 0 {
        return 0;
    }
    let usable = extra_slab_bytes.saturating_sub(SLAB_HEADROOM_BYTES);
    let max_delta = (usable / stride).min(u64::from(u32::MAX)) as u32;
    let budget_cap = stock.saturating_add(max_delta).min(MAX_RECORD_COUNT);
    desired.min(budget_cap).max(stock)
}

fn record48_target_count(stock: u32, cfg: PoolConfig) -> u32 {
    let desired = match cfg {
        PoolConfig::Default => DEFAULT_RECORD_COUNT,
        PoolConfig::Explicit(n) => n,
    };
    bounded_target(stock, desired, RECORD48_STRIDE, R3_EXTRA_BYTES)
}

fn record32_target_count(stock: u32, cfg: PoolConfig) -> u32 {
    let desired = match cfg {
        PoolConfig::Default => DEFAULT_RECORD_COUNT,
        PoolConfig::Explicit(n) => n,
    };
    bounded_target(stock, desired, RECORD32_STRIDE, R4_EXTRA_BYTES)
}

// The allocator releases its lock before the 48-byte write. Each worker needs its
// own destination until that write finishes. No scratch pointer enters the pool.
#[repr(align(64))]
struct Scratch {
    cell: UnsafeCell<[u8; 64]>,
}

thread_local! {
    static SCRATCH: Scratch = const { Scratch { cell: UnsafeCell::new([0; 64]) } };
}

/// Records asked for with none left.
static REFUSED: AtomicU64 = AtomicU64::new(0);

/// The pool is full: where to write the record instead.
extern "system" fn full() -> *mut u8 {
    let n = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
    if n.is_power_of_two() {
        tracing::warn!(count = n, "record pool: full; affected draws may temporarily lack textures");
    }
    SCRATCH.with(|scratch| scratch.cell.get().cast())
}

/// In place of the allocator's final index and pointer moves: the same, after a null record is turned into [`full`]'s memory and the index of
/// the record for none (at `none`).
fn taken_stub(full: usize, none: usize) -> Vec<u8> {
    let mut stub = vec![0x48, 0x85, 0xFF, 0x75, 0]; // test rdi,rdi; jnz behind
    stub.extend([0x48, 0x83, 0xEC, 0x28, 0x48, 0xB8]); // sub rsp,28h; mov rax, full
    stub.extend((full as u64).to_le_bytes());
    stub.extend([0xFF, 0xD0, 0x48, 0x83, 0xC4, 0x28, 0x48, 0x89, 0xC7, 0x48, 0xB9]); // call rax; add rsp,28h; mov rdi,rax; mov rcx, none
    stub.extend((none as u64).to_le_bytes());
    stub.extend([0x8B, 0x01]); // mov eax,[rcx]
    stub[4] = (stub.len() - 5) as u8;
    stub.extend([0x89, 0x06, 0x48, 0x89, 0xF8, 0xC3]); // mov [rsi],eax; mov rax,rdi; ret
    stub
}

// render::hooks installs its own detours over the first three pushes of both
// functions after engine::install. Leave those bytes intact. The renderer calls
// its trampoline, which runs those pushes and enters our hook at the next whole
// instruction. Undo them before entering Rust, then replay them on every call
// into the remaining prologue. A retry thus bypasses the renderer's size increment.
const SLAB_PREFIX: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x56];
const LAYOUT_PREFIX: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55];

#[unsafe(naked)]
unsafe extern "system" fn slabs_entry() {
    core::arch::naked_asm!("pop rsi", "pop r14", "pop r15", "jmp {}", sym hook_gpu_slabs_init)
}

#[unsafe(naked)]
unsafe extern "system" fn original_slabs() -> u64 {
    core::arch::naked_asm!("push r15", "push r14", "push rsi", "jmp qword ptr [rip + {}]", sym ORIG_GPU_SLABS_INIT)
}

#[unsafe(naked)]
unsafe extern "system" fn layout_entry() {
    core::arch::naked_asm!("pop r13", "pop r14", "pop r15", "jmp {}", sym hook_frameheap_layout_init)
}

#[unsafe(naked)]
unsafe extern "system" fn original_layout(_: usize, _: usize, _: i32) -> u64 {
    core::arch::naked_asm!("push r15", "push r14", "push r13", "jmp qword ptr [rip + {}]", sym ORIG_FRAMEHEAP_LAYOUT_INIT)
}

/// # Safety
/// The full prologue is readable and no title code has run. The prefix is
/// exactly the pushes paired with the entry and replay functions above.
unsafe fn after_pushes(base: usize, f: Function, prefix: &[u8]) -> Result<Function, String> {
    // SAFETY: by contract. Check the complete signature, including the renderer's part.
    let bytes = unsafe { std::slice::from_raw_parts((base + f.rva) as *const u8, f.entry.len()) };
    if bytes != f.entry || !f.entry.starts_with(prefix) || !f.rip_relative.is_empty() {
        return Err(format!("the engine: unexpected GPU prologue at +{:#x}", f.rva));
    }
    Ok(Function { rva: f.rva + prefix.len(), entry: &f.entry[prefix.len()..], rip_relative: &[] })
}

/// # Safety
/// The verified build is mapped at base and the title has not started.
pub(super) unsafe fn install(base: usize, hooks: &'static Hooks) -> Result<(), String> {
    let records = parse_config(std::env::var("LARP_RECORD_POOL").ok().as_deref()).unwrap_or_else(|why| {
        tracing::warn!("{why}, using the default record count");
        Some(PoolConfig::Default)
    });
    let material = parse_material_budget(std::env::var("LARP_MATERIAL_POOL_MIB").ok().as_deref()).unwrap_or_else(|why| {
        tracing::warn!("{why}, using the default material budget");
        Some(MaterialBudget::DEFAULT)
    });
    // SAFETY: by contract.
    unsafe { place(base, hooks, records, material) }
}

unsafe fn place(base: usize, hooks: &Hooks, records: Option<PoolConfig>, material: Option<MaterialBudget>) -> Result<(), String> {
    if records.is_none() && material.is_none_or(|m| m.reservation() == 0) {
        return Ok(());
    }
    let rp = super::known(hooks.record_pools, "GPU record pools")?;
    let room = super::known(hooks.record_room, "draw record allocator")?;
    // SAFETY: the image matches this build. Both suffix hooks restore the original
    // ABI, and the loader checks each displaced instruction before replacing it.
    unsafe {
        let slabs = after_pushes(base, rp.gpu_slabs_init, SLAB_PREFIX)?;
        let layout = after_pushes(base, rp.frameheap_layout_init, LAYOUT_PREFIX)?;
        AT.set(At { rp, base, records, material }).map_err(|_| "GPU pools already installed")?;
        super::before(base, &slabs, slabs_entry as *const () as usize, &ORIG_GPU_SLABS_INIT, "GPU slabs")?;
        super::before(base, &layout, layout_entry as *const () as usize, &ORIG_FRAMEHEAP_LAYOUT_INIT, "frame layout")?;
        if records.is_some() {
            super::before(
                base,
                &rp.gpupool_count_lookup,
                hook_gpupool_count_lookup as *const () as usize,
                &ORIG_GPUPOOL_COUNT_LOOKUP,
                "GPU pool counts",
            )?;
            // The allocator has released its lock. Only RSI, RDI and EAX are live here.
            let stub = taken_stub(full as *const () as usize, base + room.none);
            larp_loader::call_stub(base + room.taken.rva, room.taken.entry, &stub)
                .map_err(|e| format!("the engine: draw record fallback: {e}"))?;
        }
    }
    Ok(())
}

extern "system" fn hook_gpu_slabs_init() -> u64 {
    let t = at();
    RECORDS_GROWN.store(false, Ordering::Release);
    MATERIAL_GROWN.store(false, Ordering::Release);
    // SAFETY: this hook is reached only after publishing the suffix trampoline.
    let orig = || unsafe { original_slabs() };
    let r3_ptr = (t.base + t.rp.r3_slab_size) as *mut u64;
    let r4_ptr = (t.base + t.rp.r4_slab_size) as *mut u64;

    // SAFETY: `r3_slab_size` and `r4_slab_size` are the title's own u64 slab size
    // globals read exclusively by `FUN_145c5ff00` once during boot.
    let (old_r3, old_r4) = unsafe { (r3_ptr.read_unaligned(), r4_ptr.read_unaligned()) };
    if old_r3 == 0 || old_r4 == 0 {
        return orig();
    }

    let mut ret = 0;
    for growth in SlabGrowth::attempts(t.records.is_some(), t.material) {
        let Some((new_r3, new_r4)) = growth.sizes(old_r3, old_r4) else {
            continue;
        };
        unsafe {
            r3_ptr.write_unaligned(new_r3);
            r4_ptr.write_unaligned(new_r4);
        }
        ret = orig();
        if (ret as u8) != 0 {
            RECORDS_GROWN.store(growth.records, Ordering::Release);
            MATERIAL_GROWN.store(growth.material_bytes != 0, Ordering::Release);
            tracing::info!(
                "poolfix: GPU slabs R3 {} -> {} MiB ({} MiB for materials), R4 {} -> {} MiB",
                old_r3 >> 20,
                new_r3 >> 20,
                growth.material_bytes >> 20,
                old_r4 >> 20,
                new_r4 >> 20
            );
            return ret;
        }
        tracing::warn!(?growth, "poolfix: R3/R4 slab allocation failed");
    }
    ret
}

unsafe fn r3_slab(t: &At, cfg_ptr: usize) -> R3Slab {
    unsafe {
        let global = |rva: usize| ((t.base + rva) as *const u64).read_unaligned();
        R3Slab {
            capacity: global(t.rp.r3_slice_capacity),
            heap_offset: global(t.rp.r3_slice_base).wrapping_sub(global(t.rp.gpu_heap_base)),
            frame_kib: ((cfg_ptr + t.rp.r3_frame_kib_offset) as *const [u32; 2]).read_unaligned(),
        }
    }
}

unsafe fn deepen_slices(t: &At, cfg_ptr: usize) {
    let records_ptr = (cfg_ptr + t.rp.record48_count_offset) as *mut u32;
    let material_ptr = (cfg_ptr + t.rp.material_kib_offset) as *mut u32;
    let (slab, stock) = unsafe {
        let stock = Slices { material_kib: material_ptr.read_unaligned(), records: records_ptr.read_unaligned() };
        (r3_slab(t, cfg_ptr), stock)
    };
    let records = t.records.filter(|_| RECORDS_GROWN.load(Ordering::Acquire));
    let material = t.material.filter(|_| MATERIAL_GROWN.load(Ordering::Acquire) && stock.material_kib != 0);
    let wanted = Slices {
        material_kib: material.map_or(stock.material_kib, MaterialBudget::kib),
        records: records.map_or(stock.records, |cfg| record48_target_count(stock.records, cfg)),
    };
    let planned = slab.plan(stock, wanted);
    unsafe {
        records_ptr.write_unaligned(planned.records);
        material_ptr.write_unaligned(planned.material_kib);
    }
    if planned.records < wanted.records || planned.material_kib < wanted.material_kib {
        tracing::warn!(?slab, ?wanted, ?planned, "poolfix: R3 has no room for the wanted slices");
    }
    tracing::info!(
        "poolfix: R3 material slice {} -> {} KiB, 48-byte render record pool {} -> {}, {:?} of {:#x} bytes",
        stock.material_kib,
        planned.material_kib,
        stock.records,
        planned.records,
        slab.layout(planned.material_kib, planned.records),
        slab.capacity
    );
}

extern "system" fn hook_frameheap_layout_init(cfg_ptr: usize, r4_bytes: usize, param_3: i32) -> u64 {
    let grown = RECORDS_GROWN.load(Ordering::Acquire) || MATERIAL_GROWN.load(Ordering::Acquire);
    if grown && cfg_ptr != 0 {
        unsafe { deepen_slices(at(), cfg_ptr) };
    }
    // SAFETY: replay the prefix and forward all arguments and the return value.
    unsafe { original_layout(cfg_ptr, r4_bytes, param_3) }
}

/// Hook 3 (`0x50CEF10`): deepens the 32-byte GPU record pool (`pool[9]`) across
/// all four title consumers (R4 sizing, `atMemoryPool` setup, and gfx/compute
/// SRV binds).
extern "system" fn hook_gpupool_count_lookup(pool_idx: u32) -> u32 {
    let t = at();
    let orig: extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(ORIG_GPUPOOL_COUNT_LOOKUP.load(Ordering::Acquire)) };
    let stock = orig(pool_idx);

    if pool_idx == t.rp.record32_pool_index
        && RECORDS_GROWN.load(Ordering::Acquire)
        && let Some(cfg) = t.records
    {
        let grown = record32_target_count(stock, cfg);
        if grown > stock && !LOGGED_RECORD32.swap(true, Ordering::AcqRel) {
            let extra_kib = (u64::from(grown - stock) * RECORD32_STRIDE) >> 10;
            tracing::info!("poolfix: 32-byte GPU record pool[{pool_idx}] {stock} -> {grown} (+{extra_kib} KiB in R4)");
        }
        return grown;
    }

    stock
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_config_parses_default_disable_and_clamped_explicit() {
        assert_eq!(parse_config(None), Ok(Some(PoolConfig::Default)));
        assert_eq!(parse_config(Some("")), Ok(Some(PoolConfig::Default)));
        assert_eq!(parse_config(Some("1")), Ok(Some(PoolConfig::Default)));
        assert_eq!(parse_config(Some("auto")), Ok(Some(PoolConfig::Default)));
        assert_eq!(parse_config(Some("0")), Ok(None));
        assert_eq!(parse_config(Some("off")), Ok(None));
        assert_eq!(parse_config(Some("FALSE")), Ok(None));
        assert_eq!(parse_config(Some("32000")), Ok(Some(PoolConfig::Explicit(32_000))));
        assert_eq!(parse_config(Some("50000")), Ok(Some(PoolConfig::Explicit(40_000))));
        assert_eq!(parse_config(Some("500")), Ok(Some(PoolConfig::Explicit(MIN_RECORD_COUNT))));
        assert_eq!(parse_config(Some("999999")), Ok(Some(PoolConfig::Explicit(MAX_RECORD_COUNT))));
        assert!(parse_config(Some("bogus")).is_err());
    }

    #[test]
    fn targets_respect_u16_sentinel_and_slab_budgets() {
        // Hard invariants from the target title image:
        // 1. Sub-pool indices stored in u16 by gpupool_record48_rebuild_q (< 65,535).
        assert!(MAX_RECORD_COUNT < u32::from(u16::MAX));
        // 2. Free-list empty sentinel is 0x1FFFF.
        assert!(MAX_RECORD_COUNT < 0x1_FFFF);
        // 3. FUN_140cc0f80 checks byte_size < 0x60_0000 for g_heap_events_pool.
        assert!(u64::from(MAX_RECORD_COUNT) * RECORD48_STRIDE < 0x60_0000);

        // Zero stock stays zero.
        assert_eq!(record48_target_count(0, PoolConfig::Default), 0);
        assert_eq!(record32_target_count(0, PoolConfig::Default), 0);

        // Default expansion grows 20,000 -> 40,000 (matching the 40,000-slot BSS free ring).
        assert_eq!(MAX_RECORD_COUNT, 40_000);
        assert_eq!(record48_target_count(20_000, PoolConfig::Default), 40_000);
        assert_eq!(record32_target_count(20_000, PoolConfig::Default), 40_000);
        // Cap stays strictly at 40,000 (matching the 40,000-slot per-frame deferred-free ring).
        assert_eq!(record32_target_count(40_000, PoolConfig::Default), 40_000);
        // Never shrinks if stock already exceeds target.
        assert_eq!(record48_target_count(50_000, PoolConfig::Default), 50_000);
        // Explicit counts above 40,000 clamp to 40,000 and fit inside the 4 MiB R3/R4 slab growth budget.
        let r48 = record48_target_count(20_000, PoolConfig::Explicit(60_000));
        assert_eq!(r48, 40_000);
        assert!(u64::from(r48 - 20_000) * RECORD48_STRIDE <= R3_EXTRA_BYTES - SLAB_HEADROOM_BYTES);
        let r32 = record32_target_count(16_384, PoolConfig::Explicit(65_000));
        assert_eq!(r32, 40_000);
        assert!(u64::from(r32 - 16_384) * RECORD32_STRIDE <= R4_EXTRA_BYTES - SLAB_HEADROOM_BYTES);
    }

    const STOCK: Slices = Slices { material_kib: 32 * 1024, records: 20_000 };
    const WANTED: Slices = Slices { material_kib: (DEFAULT_MATERIAL_MIB * 1024) as u32, records: 40_000 };

    fn slab_of(growth: SlabGrowth, heap_offset: u64) -> R3Slab {
        let frame_kib = [4096, 12_416];
        let stock = R3Slab { capacity: 0, heap_offset, frame_kib }.layout(STOCK.material_kib, STOCK.records).unwrap();
        let (capacity, _) = growth.sizes(stock.end.next_multiple_of(SLAB_PAGE_BYTES), MIB).unwrap();
        R3Slab { capacity, heap_offset, frame_kib }
    }

    #[test]
    fn material_budget_parses_default_disable_and_clamped_explicit() {
        let mib = |n: u64| Ok(Some(MaterialBudget { bytes: n * MIB }));
        for unset in [None, Some(""), Some(" "), Some("auto"), Some("ON")] {
            assert_eq!(parse_material_budget(unset), mib(64));
        }
        for off in ["0", "off", "False", "no"] {
            assert_eq!(parse_material_budget(Some(off)), Ok(None));
        }
        assert_eq!(parse_material_budget(Some(" 96 ")), mib(96));
        assert_eq!(parse_material_budget(Some("1")), mib(32));
        assert_eq!(parse_material_budget(Some("4096")), mib(256));
        assert!(parse_material_budget(Some("-1")).is_err());
        assert!(parse_material_budget(Some("64MiB")).is_err());
    }

    #[test]
    fn slab_growth_gives_up_materials_before_records_and_ends_at_stock() {
        let growth = |records, mib: u64| SlabGrowth { records, material_bytes: if mib == 0 { 0 } else { mib * MIB + SLAB_PAGE_BYTES } };
        let attempts = |records, material| SlabGrowth::attempts(records, material).collect::<Vec<_>>();
        let budget = Some(MaterialBudget::DEFAULT);
        assert_eq!(attempts(true, budget), [growth(true, 32), growth(true, 0), growth(false, 0)]);
        assert_eq!(attempts(false, budget), [growth(false, 32), growth(false, 0)]);
        assert_eq!(attempts(true, None), [growth(true, 0), growth(false, 0)]);
        assert_eq!(attempts(true, Some(MaterialBudget::from_mib(32))), [growth(true, 0), growth(false, 0)]);
        assert_eq!(growth(true, 32).sizes(47 * MIB, 100 * MIB), Some((83 * MIB + SLAB_PAGE_BYTES, 104 * MIB)));
        assert_eq!(growth(false, 32).sizes(47 * MIB, 100 * MIB), Some((79 * MIB + SLAB_PAGE_BYTES, 100 * MIB)));
        assert_eq!(growth(true, 32).sizes(u64::MAX - MIB, 0), None);
    }

    #[test]
    fn a_64_mib_material_slice_and_the_grown_records_fit_without_overlap_at_any_heap_offset() {
        let growth = SlabGrowth { records: true, material_bytes: MaterialBudget::DEFAULT.reservation() };
        for heap_offset in (0..48).map(|page| page * SLAB_PAGE_BYTES) {
            let slab = slab_of(growth, heap_offset);
            assert_eq!(slab.plan(STOCK, WANTED), WANTED);
            let layout = slab.layout(WANTED.material_kib, WANTED.records).unwrap();
            assert_eq!(layout.material_start, (4096 + 2 * 12_416) * KIB);
            assert_eq!(layout.material_end - layout.material_start, 64 * MIB);
            assert!(layout.records_start >= layout.material_end);
            assert!(layout.records_start < layout.material_end + RECORD48_STRIDE);
            assert_eq!((heap_offset + layout.records_start) % RECORD48_STRIDE, 0);
            assert!(layout.records_start + 40_000 * RECORD48_STRIDE <= layout.end);
            assert_eq!(layout.end % SLICE_ALIGNMENT, 0);
            assert!(layout.end <= slab.capacity);
        }
    }

    #[test]
    fn every_material_budget_fits_the_slab_reserved_from_it() {
        for mib in STOCK_MATERIAL_MIB..=MAX_MATERIAL_MIB {
            let budget = MaterialBudget::from_mib(mib);
            for records in [STOCK.records, WANTED.records] {
                let growth = SlabGrowth { records: records != STOCK.records, material_bytes: budget.reservation() };
                let wanted = Slices { material_kib: budget.kib(), records };
                assert_eq!(slab_of(growth, 0x47_0000).plan(STOCK, wanted), wanted);
            }
        }
    }

    #[test]
    fn slices_never_outgrow_the_slab_or_shrink_below_stock() {
        let stock_slab = slab_of(SlabGrowth { records: false, material_bytes: 0 }, 0x47_0000);
        let least = stock_slab.layout(STOCK.material_kib, STOCK.records).unwrap().end;
        for extra in (0..60 * MIB).step_by(777_777) {
            let slab = R3Slab { capacity: least + extra, ..stock_slab };
            let planned = slab.plan(STOCK, WANTED);
            assert!(slab.fits(planned.material_kib, planned.records));
            assert!((STOCK.material_kib..=WANTED.material_kib).contains(&planned.material_kib));
            assert!([STOCK.records, WANTED.records].contains(&planned.records));
            if planned.material_kib < WANTED.material_kib {
                assert!(!slab.fits(planned.material_kib + 2, planned.records));
            }
        }
        assert_eq!(R3Slab { capacity: least, ..stock_slab }.plan(STOCK, WANTED), STOCK);
        let larger = Slices { material_kib: 80 * 1024, ..STOCK };
        let roomy = R3Slab { capacity: 512 * MIB, ..stock_slab };
        assert_eq!(roomy.plan(larger, WANTED), Slices { material_kib: 80 * 1024, records: 40_000 });
        assert_eq!(roomy.layout(2 * 1024 * 1024, 0), None);
        assert_eq!(R3Slab { heap_offset: u64::MAX, ..roomy }.plan(STOCK, WANTED), STOCK);
    }

    /// Exercise both layers of actual detours in startup order. The outer layer models
    /// render::hooks adding its 14 MiB once, even if the inner allocator must retry.
    #[cfg(windows)]
    #[test]
    fn renderer_prefixes_chain_into_the_pool_hooks_and_retry_without_double_growth() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree};
        static OUTER_SLABS: AtomicUsize = AtomicUsize::new(0);
        static OUTER_LAYOUT: AtomicUsize = AtomicUsize::new(0);
        static FAILURES: AtomicUsize = AtomicUsize::new(0);
        extern "system" fn allocate() -> u64 {
            let mut n = FAILURES.load(Ordering::Relaxed);
            while n > 0 {
                match FAILURES.compare_exchange_weak(n, n - 1, Ordering::Relaxed, Ordering::Relaxed) {
                    Ok(_) => return 0x100,
                    Err(cur) => n = cur,
                }
            }
            0x101
        }
        extern "system" fn renderer_slabs() -> u64 {
            // SAFETY: the fixture has the same size word and function signature.
            unsafe {
                *((at().base + at().rp.r3_slab_size) as *mut u64) += 14 * MIB;
                std::mem::transmute::<usize, extern "system" fn() -> u64>(OUTER_SLABS.load(Ordering::Acquire))()
            }
        }
        type Layout = extern "system" fn(*mut [u32; 8], usize, i32) -> u64;
        extern "system" fn renderer_layout(cfg: *mut [u32; 8], a: usize, b: i32) -> u64 {
            // SAFETY: the caller supplies the fixture's eight settings.
            unsafe {
                (*cfg)[7] += 14 * 1024;
                std::mem::transmute::<usize, Layout>(OUTER_LAYOUT.load(Ordering::Acquire))(cfg, a, b)
            }
        }

        let mut hooks = *crate::engine::places().unwrap();
        let rp = hooks.record_pools.as_mut().unwrap();
        rp.gpu_slabs_init.rva = 0;
        rp.frameheap_layout_init.rva = 64;
        rp.gpupool_count_lookup.rva = 128;
        rp.gpupool_count_lookup.entry = &[0x48, 0x8B, 0x05, 0x79, 0, 0, 0]; // load stock from +256
        rp.r3_slab_size = 264;
        rp.r4_slab_size = 272;
        rp.r3_slice_base = 280;
        rp.r3_slice_capacity = 288;
        rp.gpu_heap_base = 296;
        let room = hooks.record_room.as_mut().unwrap();
        room.taken.rva = 192;
        room.none = 304;
        let rp = *rp;
        // SAFETY: private page of complete synthetic functions and aligned data.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as *mut u8;
            assert!(!page.is_null());
            let base = page as usize;
            let put = |offset, bytes: &[u8]| std::ptr::copy_nonoverlapping(bytes.as_ptr(), page.add(offset), bytes.len());
            for f in [rp.gpu_slabs_init, rp.frameheap_layout_init, rp.gpupool_count_lookup, room.taken] {
                put(f.rva, f.entry);
            }
            // Reverse each exact prologue. Slabs tail-call allocate, layout returns rdx + r8.
            let mut tail = vec![0x48, 0x83, 0xC4, 0x40, 0x5B, 0x5F, 0x5E, 0x41, 0x5E, 0x41, 0x5F, 0x48, 0xB8];
            tail.extend((allocate as *const () as usize).to_le_bytes());
            tail.extend([0xFF, 0xE0]);
            put(rp.gpu_slabs_init.entry.len(), &tail);
            put(
                64 + rp.frameheap_layout_init.entry.len(),
                &[0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0x4A, 0x8D, 0x04, 0x02, 0xC3],
            );
            put(135, &[0xC3]);
            put(256, &20_000u64.to_le_bytes());
            place(base, &hooks, Some(PoolConfig::Default), Some(MaterialBudget::DEFAULT)).unwrap();
            larp_loader::detour(base, SLAB_PREFIX, &[], renderer_slabs as *const () as usize, &OUTER_SLABS).unwrap();
            larp_loader::detour(base + 64, LAYOUT_PREFIX, &[], renderer_layout as *const () as usize, &OUTER_LAYOUT).unwrap();
            let slabs = std::mem::transmute::<usize, extern "system" fn() -> u64>(base);
            let layout = std::mem::transmute::<usize, Layout>(base + 64);
            let lookup = std::mem::transmute::<usize, extern "system" fn(u32) -> u32>(base + 128);
            assert_eq!(lookup(9), 20_000);
            for (failures, r3, r4, records, materials) in [
                (0, 97 * MIB + SLAB_PAGE_BYTES, 104 * MIB, 40_000, 64),
                (1, 65 * MIB, 104 * MIB, 40_000, 32),
                (2, 61 * MIB, 100 * MIB, 20_000, 32),
            ] {
                FAILURES.store(failures, Ordering::Relaxed);
                put(264, &(47 * MIB).to_le_bytes());
                put(272, &(100 * MIB).to_le_bytes());
                assert_eq!(slabs(), 0x101);
                assert_eq!(page.add(264).cast::<[u64; 2]>().read(), [r3, r4]);
                put(288, &r3.to_le_bytes());
                let mut cfg = [0, 0, 0, 0, 4096, 12_416, 20_000, 18 * 1024];
                assert_eq!(layout(&mut cfg, 5, 6), 11);
                assert_eq!(&cfg[6..], &[records, materials * 1024]);
                assert_eq!(lookup(9), records);
                assert_eq!(lookup(8), 20_000);
            }
            assert_ne!(VirtualFree(page.cast(), 0, MEM_RELEASE), 0);
        }
    }

    fn room() -> larp_game::hooks::RecordRoom {
        crate::engine::places().unwrap().record_room.unwrap()
    }

    static NONE: u32 = 77;
    type Allocator = extern "system" fn(&mut u32, *mut u8, u32) -> *mut u8;

    /// Run the stub as the title does: rsi points at the caller's index, rdi is the record or null, eax its index.
    fn with_stub(test: impl FnOnce(Allocator)) {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn VirtualAlloc(at: *const u8, bytes: usize, how: u32, protect: u32) -> *mut u8;
            fn VirtualFree(at: *mut u8, bytes: usize, how: u32) -> i32;
        }
        let stub = taken_stub(full as *const () as usize, &raw const NONE as usize);
        assert_eq!(room().taken.entry, &stub[stub.len() - 6..stub.len() - 1]);
        // push rsi; push rdi; sub rsp,28h; mov rsi,rcx; mov rdi,rdx; mov eax,r8d; call behind; add rsp,28h; pop rdi;
        // pop rsi; ret. The call leaves the stack as the title's own does.
        let mut code = vec![0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x48, 0x89, 0xD7, 0x44, 0x89, 0xC0];
        code.extend([0xE8, 7, 0, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xC3]);
        code.extend(&stub);
        // SAFETY: code of ours in a page of its own, called with the signature it is written for.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 4096, 0x3000, 0x40); // reserve and commit, executable and writable
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len());
            test(std::mem::transmute::<*mut u8, Allocator>(page));
            assert_ne!(VirtualFree(page, 0, 0x8000), 0); // MEM_RELEASE after all workers join
        }
    }

    #[test]
    fn a_full_pool_gives_the_record_for_none_and_memory_of_ours() {
        with_stub(|run| {
            let mut index = 0;
            let mut record = [0u8; 48];
            assert_eq!(run(&mut index, record.as_mut_ptr(), 5), record.as_mut_ptr());
            assert_eq!(index, 5);
            let fallback = run(&mut index, std::ptr::null_mut(), 0xDEAD);
            assert_eq!(fallback, SCRATCH.with(|scratch| scratch.cell.get().cast()));
            assert_eq!(index, NONE);
        });
    }

    #[test]
    fn concurrent_full_pool_writes_have_distinct_scratch_records() {
        const WORKERS: usize = 8;
        assert_eq!(room().record, 48);
        assert_eq!(size_of::<Scratch>(), 64);
        let ready = std::sync::Barrier::new(WORKERS);
        with_stub(|run| {
            std::thread::scope(|scope| {
                let mut workers = Vec::new();
                for pattern in 1..=WORKERS as u8 {
                    let ready = &ready;
                    workers.push(scope.spawn(move || {
                        let mut index = 0;
                        let ptr = run(&mut index, std::ptr::null_mut(), 0xDEAD);
                        ready.wait(); // Keep every TLS allocation live before comparing addresses.
                        assert_eq!(index, NONE);
                        assert_eq!(ptr, SCRATCH.with(|scratch| scratch.cell.get().cast()));
                        assert_eq!(ptr.addr() % 64, 0);
                        // SAFETY: checked against this worker's own 64-byte cell above.
                        unsafe {
                            ptr.write_bytes(pattern, 48);
                            assert_eq!(ptr.cast::<[u8; 48]>().read(), [pattern; 48]);
                        }
                        ptr.addr()
                    }));
                }
                let addresses: std::collections::HashSet<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
                assert_eq!(addresses.len(), WORKERS);
            })
        });
    }
}
