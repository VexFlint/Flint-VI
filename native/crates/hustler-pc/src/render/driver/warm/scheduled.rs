// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-28. Reuse the verified DXCache view checks for adaptive passes.
// VODKA Continued, 2026-12-28. Explicit NVIDIA cache schedules from Normal's larp-gpu drivercache.rs.
// skuza-oss b7669275, skuzadev 0585b408 and 3b8f25be. Relocated caches from #3816.
//! The diagnostic schedule measures residency. An interval requests a pass
//! over newly mapped views only. Neither mode forces a startup probe.

use std::path::Path;
use std::time::Duration;
use windows_sys::Win32::System::Memory::WIN32_MEMORY_REGION_INFORMATION;

use super::{PAGE, View, mapped_path, query};

pub(super) const LOOKS: u32 = 5;
const PIECE: usize = 64 << 20;
const MAPPED_DATA_FILE: u32 = 1 << 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Schedule {
    Report,
    Seconds(u64),
}

impl Schedule {
    fn explicit(value: &str) -> Option<Self> {
        match value.trim() {
            "report" => Some(Self::Report),
            s => s.parse::<u64>().ok().filter(|&n| n >= 2).map(Self::Seconds),
        }
    }

    fn run(self, mut sleep: impl FnMut(Duration), mut inspect: impl FnMut(u32)) {
        let seconds = match self {
            Self::Report => 60,
            Self::Seconds(n) => n,
        };
        for look in 1..=LOOKS {
            sleep(Duration::from_secs(seconds));
            inspect(look);
        }
    }
}

pub(in crate::render) fn start(pipelines: &Path) {
    let Some(schedule) = std::env::var("LARP_DRIVER_CACHE_TRIM").ok().and_then(|s| Schedule::explicit(&s)) else { return };
    let pipelines = pipelines.to_owned();
    let worker = move || {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_IDLE};
        // SAFETY: change only this diagnostic worker's own priority.
        unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE); }
        let mut done = Vec::new();
        schedule.run(std::thread::sleep, |look| {
            let pass = if schedule == Schedule::Report { Pass::Report } else { Pass::Fresh };
            check(&pipelines, pass, &mut done, Some(look));
        });
    };
    if let Err(error) = std::thread::Builder::new().name("pc-driver-cache".into()).spawn(worker) {
        tracing::warn!(%error, "PC renderer: could not start the driver cache worker");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pass {
    Report,
    Fresh,
    Recheck,
}

pub(super) fn check(pipelines: &Path, pass: Pass, done: &mut Vec<View>, look: Option<u32>) -> Option<Stats> {
    let dir = super::cache_dir().filter(|d| d.is_absolute())?;
    let Some(root) = super::final_nt_path(&dir) else {
        tracing::debug!(look, "PC renderer: driver cache directory unavailable");
        return None;
    };
    let mut views = super::find(Some(&root));
    views.retain(|view| eligible(&dir, &root, &view.path));
    super::list::record(&dir, pipelines, &views);
    let stats = inspect(pass, done, &views, resident, take_out);
    if look.is_some() || stats.attempted() {
        tracing::info!(
            look, looks = LOOKS, views = views.len(), mapped_mb = stats.mapped >> 20,
            report = pass == Pass::Report, resident_mb = ?stats.resident.map(|bytes| bytes >> 20),
            trimmed = stats.trimmed, skipped = stats.skipped, "PC renderer: driver shader cache (LARP_DRIVER_CACHE_TRIM)"
        );
    }
    Some(stats)
}

// The startup matcher can see a shared junction, or another folder with
// the same suffix. Require a direct, regular cache file under this root.
fn eligible(dir: &Path, root: &str, path: &str) -> bool {
    path.to_ascii_lowercase().strip_prefix(root).is_some_and(|name| super::list::made(dir, name).is_some())
}

#[derive(Default)]
pub(super) struct Stats {
    pub(super) mapped: u64,
    resident: Option<u64>,
    trimmed: usize,
    skipped: usize,
}

impl Stats {
    pub(super) fn attempted(&self) -> bool {
        self.trimmed != 0 || self.skipped != 0
    }
}

fn inspect(
    pass: Pass,
    done: &mut Vec<View>,
    views: &[View],
    mut measure: impl FnMut(&View) -> Option<u64>,
    mut trim: impl FnMut(&View) -> bool,
) -> Stats {
    let mut stats = Stats::default();
    stats.mapped = views.iter().map(|view| view.len as u64).sum();
    if pass == Pass::Report {
        stats.resident = views.iter().try_fold(0u64, |bytes, view| bytes.checked_add(measure(view)?));
        return stats;
    }
    done.retain(|view| pass == Pass::Fresh && views.contains(view));
    for view in views {
        if !done.contains(view) {
            if trim(view) {
                stats.trimmed += 1;
                done.push(view.clone());
            } else {
                stats.skipped += 1;
            }
        }
    }
    stats
}

fn allocation_info(at: usize) -> Option<WIN32_MEMORY_REGION_INFORMATION> {
    use std::ffi::c_void;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows_sys::Win32::System::Memory::MemoryRegionInfo;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    type Query = unsafe extern "system" fn(*mut c_void, *const c_void, i32, *mut c_void, usize, *mut usize) -> i32;
    static API: std::sync::OnceLock<Option<Query>> = std::sync::OnceLock::new();
    let query = API.get_or_init(|| {
        if !super::native_windows() {
            return None;
        }
        // SAFETY: the memory API set resolves to an already loaded system
        // module. The signature matches QueryVirtualMemoryInformation.
        unsafe {
            let module = GetModuleHandleA(c"api-ms-win-core-memory-l1-1-4.dll".as_ptr().cast());
            if module.is_null() {
                return None;
            }
            let proc = GetProcAddress(module, c"QueryVirtualMemoryInformation".as_ptr().cast())?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(proc))
        }
    });
    let query = query.as_ref()?;

    let mut info = WIN32_MEMORY_REGION_INFORMATION::default();
    // SAFETY: the query inspects our own address space and fills the
    // supplied structure. The allocation can disappear between queries.
    let ok = unsafe {
        query(
            GetCurrentProcess(),
            at as *const _,
            MemoryRegionInfo,
            std::ptr::from_mut(&mut info).cast(),
            size_of_val(&info),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(info)
}

fn covers_piece(
    view: &View,
    at: usize,
    last: usize,
    info: &WIN32_MEMORY_REGION_INFORMATION,
) -> bool {
    // SAFETY: the query initialized the union; all bit patterns are valid u32s.
    let flags = unsafe { info.Anonymous.Flags };
    flags & MAPPED_DATA_FILE != 0
        && info.AllocationBase as usize == view.base
        && info.RegionSize == view.len
        && view.base <= at
        && at <= last
        && view
            .base
            .checked_add(info.RegionSize)
            .is_some_and(|end| last < end)
}

fn still_view(view: &View, at: usize, last: usize) -> bool {
    // VirtualQuery can scan the whole remaining run of identical pages
    // at each endpoint, repeatedly walking the tail of a multi-GiB view.
    if let Some(info) = allocation_info(at) {
        return covers_piece(view, at, last, &info);
    }
    // Wine, older Windows, or a failed query. Never retry a known mismatch.
    same_extent(view, at, last, query)
}

// Replacing the view with a shorter or longer mapping at the same address
// can leave an entire piece intact. Verify the far end and the next boundary.
fn same_extent(
    view: &View,
    at: usize,
    last: usize,
    mut read: impl FnMut(usize) -> Option<windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION>,
) -> bool {
    use windows_sys::Win32::System::Memory::MEM_MAPPED;
    let Some(end) = view.base.checked_add(view.len) else { return false };
    if view.base > at || at > last || last >= end {
        return false;
    }
    [view.base, at, last, end - 1].into_iter().all(|addr| {
        read(addr).is_some_and(|m| m.Type == MEM_MAPPED && m.AllocationBase as usize == view.base)
    }) && read(end).is_some_and(|m| m.AllocationBase as usize != view.base)
}

// Never follow an allocation into a new mapping, even at the same address.
// A skipped or unsuccessful view can be checked afresh at the next look.
fn pieces(
    view: &View,
    mut same: impl FnMut(usize, usize) -> bool,
    mut visit: impl FnMut(usize, usize) -> bool,
) -> bool {
    let Some(end) = view.base.checked_add(view.len) else { return false };
    if view.base == 0 || !view.base.is_multiple_of(PAGE) || view.len == 0 || !view.len.is_multiple_of(PAGE) {
        return false;
    }
    let mut at = view.base;
    while at < end {
        let n = PIECE.min(end - at);
        if !same(at, at + n - 1) || !visit(at, n) {
            return false;
        }
        at += n;
    }
    true
}

fn matches(view: &View, at: usize, last: usize) -> bool {
    still_view(view, at, last) && mapped_path(at).as_deref() == Some(view.path.as_str())
}

fn take_out(view: &View) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_NOT_LOCKED, GetLastError};
    use windows_sys::Win32::System::Memory::VirtualUnlock;
    pieces(view, |at, last| matches(view, at, last), |at, n| {
        // SAFETY: a revalidated piece of this process's mapped cache.
        // Windows also removes unlocked pages when reporting NOT_LOCKED.
        let accepted = unsafe { VirtualUnlock(at as *const _, n) != 0 || GetLastError() == ERROR_NOT_LOCKED };
        std::thread::sleep(Duration::from_millis(2));
        accepted
    })
}

fn resident(view: &View) -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::K32QueryWorkingSetEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut entries = Vec::<[usize; 2]>::with_capacity(PIECE / PAGE);
    let mut pages = 0u64;
    let complete = pieces(view, |at, last| matches(view, at, last), |at, n| {
        entries.clear();
        entries.extend((0..n / PAGE).map(|i| [at + i * PAGE, 0]));
        // SAFETY: this process and a writable array of address/attribute pairs.
        if unsafe { K32QueryWorkingSetEx(GetCurrentProcess(), entries.as_mut_ptr().cast(), size_of_val(&entries[..]) as u32) } == 0 {
            return false;
        }
        pages += entries.iter().filter(|e| e[1] & 1 != 0).count() as u64;
        std::thread::sleep(Duration::from_millis(1));
        true
    });
    complete.then_some(pages * PAGE as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> View {
        View { base: PAGE, len: 2 * PIECE + PAGE, path: r"\Device\Volume\NVIDIA\DXCache\1.nvph".into() }
    }

    #[test]
    fn only_explicit_intervals_and_reports_schedule_five_delayed_looks() {
        for value in ["0", "1", "pressure", "off", "", "REPORT", "01", "-4", "18446744073709551616"] {
            assert_eq!(Schedule::explicit(value), None);
        }
        for (value, seconds) in [(" report ", 60), ("2", 2), (" 99 ", 99)] {
            let mut elapsed = Duration::ZERO;
            let mut looks = Vec::new();
            Schedule::explicit(value).unwrap().run(|dt| elapsed += dt, |look| looks.push(look));
            assert_eq!(looks, [1, 2, 3, 4, 5]);
            assert_eq!(elapsed, Duration::from_secs(seconds * 5));
        }
    }

    #[test]
    fn report_never_releases_pages_and_a_failed_query_is_unknown() {
        let v = view();
        let mut done = Vec::new();
        for measured in [Some(0), Some(PAGE as u64), None] {
            let stats = inspect(Pass::Report, &mut done, std::slice::from_ref(&v), |_| measured, |_| panic!());
            assert_eq!((stats.resident, stats.mapped, stats.trimmed), (measured, v.len as u64, 0));
            assert!(done.is_empty());
        }
    }

    #[test]
    fn retry_skipped_views_but_never_repeat_a_completed_view_until_it_changes() {
        let mut done = Vec::new();
        let mut run = |views: &[View], accept| {
            let stats = inspect(Pass::Fresh, &mut done, views, |_| panic!(), |_| accept);
            (stats.trimmed, stats.skipped)
        };
        assert_eq!(run(&[view()], false), (0, 1));
        assert_eq!(run(&[view()], true), (1, 0));
        assert_eq!(run(&[view()], false), (0, 0));
        assert_eq!(run(&[View { path: "new".into(), ..view() }], true), (1, 0));
        assert_eq!(run(&[], false), (0, 0));
        assert_eq!(run(&[view()], true), (1, 0));
    }

    #[test]
    fn an_explicit_recheck_includes_returning_views() {
        let mut done = vec![view()];
        let stats = inspect(Pass::Recheck, &mut done, &[view()], |_| panic!(), |_| true);
        assert_eq!(stats.trimmed, 1);
        assert_eq!(done, [view()]);
    }

    #[test]
    fn failed_recheck_keeps_the_mapping_and_partly_processed_views_count_for_cooldown() {
        let mut done = vec![view()];
        let mut calls = 0;
        let stats = inspect(Pass::Recheck, &mut done, &[view()], |_| panic!(), |v| {
            pieces(v, |_, _| true, |_, _| { calls += 1; calls == 1 })
        });
        assert_eq!(calls, 2);
        assert!(stats.attempted());
        assert_eq!(stats.mapped, view().len as u64);
        assert_eq!((stats.trimmed, stats.skipped), (0, 1));
        assert!(done.is_empty());
        assert!(inspect(Pass::Fresh, &mut done, &[view()], |_| panic!(), |_| true).attempted());
        let seen = inspect(Pass::Fresh, &mut done, &[view()], |_| panic!(), |_| panic!());
        assert!(!seen.attempted());
        assert_eq!(seen.mapped, stats.mapped);
    }

    #[test]
    fn piece_walk_stops_at_a_replacement_or_a_failed_call() {
        let mut calls = Vec::new();
        let mut record = |at, n| { calls.push((at, n)); true };
        assert!(!pieces(&view(), |at, last| at == PAGE && last == PAGE + PIECE - 1, &mut record));
        assert_eq!(calls, [(PAGE, PIECE)]);
        let mut sizes = Vec::new();
        assert!(pieces(&view(), |_, _| true, |_, n| { sizes.push(n); true }));
        assert_eq!(sizes, [PIECE, PIECE, PAGE]);
        let mut failures = 0;
        assert!(!pieces(&view(), |_, _| true, |_, _| { failures += 1; false }));
        assert_eq!(failures, 1);
        for len in [0, PAGE + 1, usize::MAX] {
            assert!(!pieces(&View { len, ..view() }, |_, _| panic!(), |_, _| panic!()));
        }
    }

    #[test]
    fn a_relocated_cache_only_accepts_direct_regular_cache_files() {
        let dir = crate::render::compiled::tests::folder("scheduled-views");
        std::fs::create_dir_all(dir.join("nested")).unwrap();
        for name in ["abc.nvph", "nested/abc.nvph", "other.bin", "bad-name.nvph"] {
            std::fs::write(dir.join(name), [1]).unwrap();
        }
        let root = super::super::cache_prefix(r"\Device\Volume\Shared").unwrap();
        let accepts = |path| eligible(&dir, &root, path);
        assert!(accepts(r"\Device\Volume\SHARED\ABC.NVPH"));
        for path in [
            r"\Device\Volume\Shared\nested\abc.nvph", r"\Device\Volume\Shared\other.bin",
            r"\Device\Volume\Shared\bad-name.nvph", r"\Device\Volume\Shared\gone.nvph",
            r"\Device\Volume\Shared2\abc.nvph", r"\Device\Volume\Other\NVIDIA\DXCache\abc.nvph",
        ] {
            assert!(!accepts(path), "{path}");
        }
    }

    #[test]
    fn fallback_rejects_a_resized_mapping_before_the_first_piece() {
        use windows_sys::Win32::System::Memory::{MEM_MAPPED, MEMORY_BASIC_INFORMATION};
        let view = View { len: 2 * PIECE, ..view() };
        for length in [PIECE, view.len, view.len + PAGE] {
            let read = |addr| Some(MEMORY_BASIC_INFORMATION {
                Type: MEM_MAPPED,
                AllocationBase: (if addr < view.base + length { view.base } else { view.base + length }) as *mut _,
                ..Default::default()
            });
            let mut calls = 0;
            let complete = pieces(&view, |at, last| same_extent(&view, at, last, read), |_, _| { calls += 1; true });
            assert_eq!(complete, length == view.len);
            assert_eq!(calls, if complete { 2 } else { 0 });
        }
        assert!(!same_extent(&view, view.base, view.base + 1, |_| None));
    }

    #[test]
    fn both_endpoints_must_still_belong_to_the_original_file_view() {
        let v = view();
        let mut info = WIN32_MEMORY_REGION_INFORMATION::default();
        info.AllocationBase = v.base as *mut _;
        info.RegionSize = v.len;
        info.Anonymous.Flags = MAPPED_DATA_FILE;
        assert!(covers_piece(&v, v.base, v.base + v.len - 1, &info));
        assert!(!covers_piece(&v, v.base, v.base + v.len, &info));
        info.RegionSize -= PAGE;
        assert!(!covers_piece(&v, v.base, v.base + 1, &info));
        info.RegionSize = v.len;
        info.Anonymous.Flags = 0;
        assert!(!covers_piece(&v, v.base, v.base + 1, &info));
    }
}
