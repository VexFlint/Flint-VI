// VODKA Continued, 2026-12-29. Optional memory services adapted from Normal's
// crates/larp-hle/src/modules/xmem.rs (ce75e9b6). See native/NOTICE.md.
//! The title's memory report and the optional requests outside the engine's own pools.
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

// Use the same limits as Normal, with the model passed to Native by the launcher.
#[allow(dead_code)]
#[path = "../../../larp-gpu/src/console.rs"]
mod console;

pub(super) fn optional(name: &str) -> Option<usize> {
    Some(match name {
        "XMemAllocatePhysicalPages" => allocate as *const (),
        "XMemFreePhysicalPages" => free as *const (),
        "XMemGetWorkingSetStatistics" => statistics as *const (),
        "XMemIsToolsMemAvailable" => tools as *const (),
        "XMemMapPhysicalPages" => map as *const (),
        "XMemMapPhysicalPagesScatter" => scatter as *const (),
        "XMemTransferMemory" => transfer as *const (),
        _ => return None,
    } as usize)
}

#[repr(C)]
#[derive(Default)]
struct WorkingSet {
    title_limit: usize,
    title_used: usize,
    tools_limit: usize,
    tools_used: usize,
    stack_used: u32,
    physical_pages: u32,
    gpu_optimal_limit: usize,
    gpu_optimal_used: usize,
    tools_gpu_optimal_limit: usize,
    tools_gpu_optimal_used: usize,
    kernel_pool_used: u32,
    kernel_pool_limit: u32,
}

struct Budget {
    optimal: usize,
    standard: AtomicUsize,
}

impl Budget {
    fn new(model: &str) -> Self {
        let console = if model.ends_with('S') { console::Console::SeriesS } else { console::Console::SeriesX };
        let (optimal, standard) = console.title_memory();
        Self { optimal, standard: AtomicUsize::new(standard) }
    }

    fn report(&self, committed: usize) -> WorkingSet {
        WorkingSet {
            title_limit: self.optimal + self.standard.load(Relaxed),
            title_used: committed,
            gpu_optimal_limit: self.optimal,
            ..Default::default()
        }
    }

    fn transfer(&self, kind: u32, bytes: usize) -> bool {
        const TITLE_TO_SYSTEM: u32 = 0;
        if bytes == 0 {
            return true;
        }
        let Some(size) = bytes.checked_next_multiple_of(2 << 20) else { return false };
        kind == TITLE_TO_SYSTEM && self.standard.fetch_update(Relaxed, Relaxed, |left| left.checked_sub(size)).is_ok()
    }
}

fn budget() -> &'static Budget {
    static BUDGET: OnceLock<Budget> = OnceLock::new();
    BUDGET.get_or_init(|| Budget::new(super::game().model))
}

extern "system" fn statistics(_which: u32, out: *mut WorkingSet) -> i32 {
    if out.is_null() {
        return 0;
    }
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS { cb: size, ..Default::default() };
    // SAFETY: the current process, with room for its counters.
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) } == 0 {
        return 0;
    }
    // SAFETY: the caller supplies one WorkingSet, checked non-null above.
    unsafe { out.write(budget().report(counters.PagefileUsage)) };
    1
}

extern "system" fn transfer(kind: u32, size: usize) -> i32 {
    budget().transfer(kind, size).into()
}

extern "system" fn tools() -> i32 {
    0
}

// The engine uses memory.rs and streamed.rs instead. A failing HRESULT here
// would mean success to a BOOL caller or look like a non-null mapping.
macro_rules! unavailable {
    ($name:literal) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!(concat!($name, " is unavailable on Native")));
    }};
}

extern "system" fn allocate(_flags: u64, _count: *mut usize, _pages: *mut usize) -> i32 {
    unavailable!("XMemAllocatePhysicalPages");
    0
}

extern "system" fn free(_count: usize, _pages: *const usize) -> i32 {
    unavailable!("XMemFreePhysicalPages");
    0
}

extern "system" fn map(_address: *mut c_void, _count: usize, _pages: *const usize) -> *mut c_void {
    unavailable!("XMemMapPhysicalPages");
    std::ptr::null_mut()
}

extern "system" fn scatter(_addresses: *const *mut c_void, _count: usize, _pages: *const usize) -> i32 {
    unavailable!("XMemMapPhysicalPagesScatter");
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};

    const MIB: usize = 1 << 20;

    #[test]
    fn optional_names_resolve_to_their_own_functions() {
        for (name, expected) in [
            ("XMemIsToolsMemAvailable", tools as *const ()),
            ("XMemGetWorkingSetStatistics", statistics as *const ()),
            ("XMemTransferMemory", transfer as *const ()),
            ("XMemMapPhysicalPagesScatter", scatter as *const ()),
            ("XMemMapPhysicalPages", map as *const ()),
            ("XMemAllocatePhysicalPages", allocate as *const ()),
            ("XMemFreePhysicalPages", free as *const ()),
        ] {
            assert_eq!(optional(name), Some(expected as usize));
        }
        assert_eq!(optional("XMemMapPhysicalPagesEx"), None);
        assert_eq!(optional("XMemVirtualAlloc"), None);
    }

    #[test]
    fn both_models_transfer_only_whole_standard_pages() {
        for (model, optimal, standard) in [("Xbox Series S", 0, 7776 * MIB), ("Xbox Series X", 10240 * MIB, 3584 * MIB)] {
            let title = Budget::new(model);
            let report = title.report(15 << 30);
            assert_eq!(report.title_limit, optimal + standard);
            assert_eq!(report.gpu_optimal_limit, optimal);
            assert_eq!(report.title_used, 15 << 30);
            assert_eq!((report.tools_limit, report.tools_used), (0, 0));
            assert!(title.transfer(1, 0));
            assert!(!title.transfer(1, 1));
            assert!(!title.transfer(0, usize::MAX));
            assert!(!title.transfer(0, standard + 1));
            assert!(title.transfer(0, 2 * MIB + 1));
            assert_eq!(title.report(0).title_limit, optimal + standard - 4 * MIB);
            assert!(title.transfer(0, standard - 4 * MIB));
            assert!(!title.transfer(0, 1));
            assert_eq!(title.report(0).title_limit, optimal);
        }
    }

    #[test]
    fn simultaneous_transfers_cannot_claim_the_last_page_twice() {
        let title = Budget::new("Xbox Series S");
        assert!(title.transfer(0, 7774 * MIB));
        std::thread::scope(|scope| {
            let other = scope.spawn(|| title.transfer(0, 1));
            assert_ne!(title.transfer(0, 1), other.join().unwrap());
        });
        assert_eq!(title.report(0).title_limit, 0);
    }

    #[test]
    fn memory_queries_keep_the_normal_layout_and_the_retail_limits() {
        assert_eq!(size_of::<WorkingSet>(), 80);
        assert_eq!(std::mem::offset_of!(WorkingSet, gpu_optimal_limit), 40);
        assert_eq!(std::mem::offset_of!(WorkingSet, kernel_pool_limit), 76);
        assert_eq!(statistics(0, null_mut()), 0);
        assert_eq!(tools(), 0);
        assert_eq!(transfer(0, 0), 1);
        assert_eq!(transfer(1, 1), 0);
        let mut report = WorkingSet { tools_limit: 1, physical_pages: 1, ..Default::default() };
        assert_eq!(statistics(0x2000_0001, &mut report), 1);
        assert!(report.title_used > 0);
        assert_eq!(report.title_limit, budget().report(0).title_limit);
        assert_eq!((report.tools_limit, report.physical_pages), (0, 0));
    }

    #[test]
    fn physical_pages_never_claim_success_or_touch_the_callers_buffers() {
        let mut count = 1;
        let mut page = 123;
        let mut byte = 47u8;
        let address = (&raw mut byte).cast();
        assert_eq!(allocate(0, &mut count, &mut page), 0);
        assert_eq!(free(count, &page), 0);
        assert_eq!(map(address, count, &page), null_mut());
        assert_eq!(scatter(&address, count, &page), 0);
        assert_eq!((count, page, byte), (1, 123, 47));
        assert_eq!(allocate(0, null_mut(), null_mut()), 0);
        assert_eq!(free(0, null()), 0);
        assert_eq!(map(null_mut(), 0, null()), null_mut());
        assert_eq!(scatter(null(), 0, null()), 0);
    }
}
