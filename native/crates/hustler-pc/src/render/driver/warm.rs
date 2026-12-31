// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-28. Let the live pipeline queue request pressure checks after the probe.
// VODKA Continued, 2026-12-28. Retain the allocation identity for explicit DXCache checks.
// VODKA Continued, 2026-12-28. Share the startup schedule with the launcher's cache estimate.
// VODKA Continued, 2026-12-28. Adapted from Normal's larp-gpu drivercache.rs.
// skuzadev (e55a8b27, 01a27665, 9c450bb5) and skuza-oss. NVIDIA reports by fromthemoonx (#4708, #4984).
//! Decide only whether to force a new shader into the driver's cache at startup.
//! Driver-managed DXCache mappings are separate from the pipelines Native keeps
//! and from the Windows cache the preparation worker has to identify.

use windows_sys::Win32::System::Memory::{MEM_MAPPED, MEMORY_BASIC_INFORMATION, VirtualQuery};

pub(in crate::render) mod adaptive;
mod list;
mod scheduled;
pub(in crate::render) use list::observe;
pub(in crate::render) use scheduled::start;

const LARGE_VIEW: usize = 1 << 30;
const RAM_MARGIN: u64 = 512 << 20;
const ONE_FILE_FREE: u64 = 16 << 30;
const ONE_FILE_MARGIN: u64 = 256 << 20;
const PAGE: usize = 4096;

pub(in crate::render) fn at_startup(nvidia: bool) -> bool {
    if !nvidia {
        return true;
    }
    let warm = std::env::var("LARP_DRIVER_CACHE_WARM").ok();
    let trim = std::env::var("LARP_DRIVER_CACHE_TRIM").ok();
    let probe = requested(native_windows(), warm.as_deref(), trim.as_deref(), || {
        let dir = cache_dir()?;
        let files = cache_inventory(&dir)?;
        if files.is_empty() {
            return None;
        }
        let resolved = final_nt_path(&dir);
        let views = find(resolved.as_deref());
        Some(fits(&files, &views, super::free_memory()))
    });
    tracing::info!(probe, "PC renderer: NVIDIA startup shader cache probe");
    probe
}

fn native_windows() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    // SAFETY: inspect an export of the already loaded system module.
    unsafe {
        let dll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        !dll.is_null() && GetProcAddress(dll, c"wine_get_version".as_ptr().cast()).is_none()
    }
}

fn adaptive(trim: Option<&str>) -> bool {
    matches!(trim.unwrap_or("1").trim(), "1" | "pressure")
}

// As in Normal, only an adaptive schedule requests a startup probe.
fn requested(native: bool, warm: Option<&str>, trim: Option<&str>, auto: impl FnOnce() -> Option<bool>) -> bool {
    if !native || !adaptive(trim) {
        return false;
    }
    match warm.unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "0" | "off" | "false" => false,
        "1" | "on" | "true" => true,
        _ => auto().unwrap_or(false),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct View {
    base: usize,
    path: String,
    len: usize,
}

fn fits(files: &[(String, u64)], views: &[View], free: u64) -> bool {
    if files.is_empty() {
        return false;
    }
    let first = !views.iter().any(|view| view.len >= LARGE_VIEW);
    let mut bytes = 0u64;
    let mut largest = 0u64;
    for (name, size) in files {
        if !first {
            // A partial mapping counts, even if its folder is a junction.
            if *size < LARGE_VIEW as u64 || views.iter().any(|view| {
                view.path.rsplit('\\').next().is_some_and(|leaf| leaf.eq_ignore_ascii_case(name))
            }) {
                continue;
            }
            largest = largest.max(*size);
        }
        bytes = bytes.saturating_add(*size);
    }
    if !first && largest == 0 {
        return false;
    }
    let Some(all) = bytes.checked_add(RAM_MARGIN) else { return false };
    // With at least 16 GiB free Normal allows just the largest remaining
    // file to fit. The first probe always budgets for the whole folder.
    let needed = if !first && free >= ONE_FILE_FREE { all.min(largest.saturating_add(ONE_FILE_MARGIN)) } else { all };
    free >= needed
}

fn cache_dir() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("NVIDIA").join("DXCache"))
}

// Only top-level metadata. Never read a cache file or add a path to the deletion list.
fn cache_inventory(dir: &std::path::Path) -> Option<Vec<(String, u64)>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let mut files = Vec::new();
    for (i, entry) in entries.enumerate() {
        if i >= 65_536 {
            return None;
        }
        let entry = entry.ok()?;
        let metadata = entry.metadata().ok()?;
        if metadata.is_file() {
            files.push((entry.file_name().into_string().ok()?, metadata.len()));
        }
    }
    Some(files)
}

fn final_nt_path(dir: &std::path::Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, GetFinalPathNameByHandleW, OPEN_EXISTING, VOLUME_NAME_NT,
    };
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated path; no access rights, only to name the folder.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut name = [0u16; 1024];
    // SAFETY: a valid handle; writes at most name.len() words.
    let n = unsafe {
        GetFinalPathNameByHandleW(handle, name.as_mut_ptr(), name.len() as u32, VOLUME_NAME_NT)
    };
    // SAFETY: the handle opened above.
    unsafe { CloseHandle(handle) };
    let n = n as usize;
    (n > 0 && n < name.len()).then(|| cache_prefix(&String::from_utf16_lossy(&name[..n])))?
}

// Match the resolved folder boundary, never an entire volume or a sibling.
fn cache_prefix(nt: &str) -> Option<String> {
    let trimmed = nt.trim_end_matches('\\');
    let rest = trimmed.strip_prefix("\\Device\\")?;
    // At least volume plus one folder.
    (rest.matches('\\').count() >= 1).then(|| format!("{}\\", trimmed.to_ascii_lowercase()))
}

fn in_driver_cache(path: &str, resolved: Option<&str>) -> bool {
    let path = path.to_ascii_lowercase();
    path.contains("\\nvidia\\dxcache\\") || resolved.is_some_and(|dir| path.starts_with(dir))
}

fn query(at: usize) -> Option<MEMORY_BASIC_INFORMATION> {
    // SAFETY: plain data filled in by the query.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    (unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) } != 0).then_some(m)
}

fn mapped_path(at: usize) -> Option<String> {
    use windows_sys::Win32::System::ProcessStatus::K32GetMappedFileNameW;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut name = [0u16; 1024];
    // SAFETY: queries a mapping in this process and writes at most name.len() words.
    let n = unsafe {
        K32GetMappedFileNameW(
            GetCurrentProcess(),
            at as *const _,
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    (n > 0 && (n as usize) < name.len()).then(|| String::from_utf16_lossy(&name[..n as usize]))
}

// Find the end of one allocation, including all regions with different
// protections. Walking them page by page can stall the startup worker.
fn walk_regions(
    alloc_base: usize,
    from: usize,
    mut query: impl FnMut(usize) -> Option<MEMORY_BASIC_INFORMATION>,
) -> usize {
    let mut lo = from;
    let mut step = 64usize << 10; // start at 64 KiB
    let mut hi: Option<usize> = None;
    while let Some(probe) = lo.checked_add(step) {
        if let Some(m) = query(probe)
            && m.AllocationBase as usize == alloc_base
        {
            lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
            step = step.saturating_mul(2).min(1usize << 30);
        } else {
            hi = Some(probe);
            break;
        }
    }
    let Some(mut hi) = hi else {
        return lo;
    };
    // A single region can end the allocation, as can the last
    // successful probe. Check that boundary before bisecting back
    // through neighbouring allocations. On failure keep searching.
    if let Some(m) = query(lo) {
        if m.AllocationBase as usize != alloc_base {
            return lo;
        }
        lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
    }
    while lo < hi {
        let mid = lo + ((hi - lo) / 2);
        let aligned = mid & !(PAGE - 1);
        if aligned <= lo {
            if let Some(m) = query(lo)
                && m.AllocationBase as usize == alloc_base
            {
                lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
            }
            break;
        }
        if let Some(m) = query(aligned)
            && m.AllocationBase as usize == alloc_base
        {
            lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
        } else {
            hi = aligned;
        }
    }
    lo
}

fn find(resolved: Option<&str>) -> Vec<View> {
    let mut views = Vec::new();
    let mut at = 0usize;
    while let Some(region) = query(at) {
        let base = region.AllocationBase as usize;
        let Some(next) = (region.BaseAddress as usize).checked_add(region.RegionSize) else { break };
        if next <= at {
            break;
        }
        let end = if base == 0 { next } else { walk_regions(base, next, query) };
        if region.Type == MEM_MAPPED && at == base && end - at >= 4 << 20
            && let Some(path) = mapped_path(at).filter(|p| in_driver_cache(p, resolved))
        {
            views.push(View { base, path, len: end - at });
        }
        at = end;
    }
    views
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: u64 = 1 << 30;
    fn view(name: &str, len: u64) -> View {
        View { base: PAGE, path: format!(r"\Device\Volume\moved\{name}"), len: len as usize }
    }

    #[test]
    fn only_auto_on_an_adaptive_schedule_needs_an_inventory() {
        for trim in [None, Some(" 1 "), Some("pressure")] {
            for warm in ["0", " FaLSe", "OFF "] {
                assert!(!requested(true, Some(warm), trim, || panic!()));
            }
            for warm in ["1", " ON ", "true"] {
                assert!(requested(true, Some(warm), trim, || panic!()));
            }
            for warm in [None, Some("auto"), Some("other")] {
                assert!(!requested(true, warm, trim, || None));
                assert!(!requested(true, warm, trim, || Some(false)));
                assert!(requested(true, warm, trim, || Some(true)));
            }
        }
        for trim in ["0", "2", "report", "PRESSURE", "never", ""] {
            assert!(!requested(true, Some("1"), Some(trim), || panic!()));
        }
        assert!(!requested(false, Some("1"), None, || panic!()));
        assert!(at_startup(false));
    }

    #[test]
    fn first_probe_counts_small_files_and_requires_known_headroom() {
        let files = [("one".into(), G), ("two".into(), 81)];
        assert!(!fits(&[], &[], u64::MAX));
        assert!(!fits(&files, &[], 0));
        assert!(!fits(&files, &[], G + RAM_MARGIN + 80));
        assert!(fits(&files, &[], G + RAM_MARGIN + 81));
        assert!(!fits(&files, &[view("one", G - 1)], G + RAM_MARGIN));
        assert!(!fits(&[("one".into(), u64::MAX)], &[], u64::MAX));
    }

    #[test]
    fn second_probe_respects_partial_mappings_and_the_large_memory_exception() {
        let files = [("one".into(), 16 * G), ("two".into(), 16 * G), ("three".into(), G), ("small".into(), G - 1)];
        let first = view("ONE", G);
        assert!(!fits(&files, &[], 17 * G));
        assert!(!fits(&files, std::slice::from_ref(&first), 16 * G + ONE_FILE_MARGIN - 1));
        assert!(fits(&files, std::slice::from_ref(&first), 16 * G + ONE_FILE_MARGIN));
        let partial = [first, view("Two", 4 << 20)];
        assert!(!fits(&files, &partial, G + RAM_MARGIN - 1));
        assert!(fits(&files, &partial, G + RAM_MARGIN));
        assert!(!fits(&files[..2], &partial, u64::MAX));
    }

    #[test]
    fn resolved_cache_paths_preserve_folder_boundaries() {
        let dir = cache_prefix(r"\Device\Volume\Moved\\").unwrap();
        assert_eq!(cache_prefix(r"\Device\Volume\"), None);
        assert!(in_driver_cache(r"\Device\Volume\moved\one", Some(&dir)));
        assert!(!in_driver_cache(r"\Device\Volume\Moved2\one", Some(&dir)));
        assert!(in_driver_cache(r"\Device\Volume\nViDia\DXCache\a", None));
        assert!(!in_driver_cache(r"\Device\Volume\NVIDIA\DXCache2\a", None));
    }

    #[test]
    fn fallback_stops_at_the_next_allocation_and_walks_fragmented_tails() {
        let base = 16 * PAGE;
        let from = base + PAGE;
        for tail in [0, 1, 15, 16, 17, 128, 65_536] {
            let end = from + tail * PAGE;
            let mut calls = 0;
            let found = walk_regions(base, from, |at| {
                calls += 1;
                Some(MEMORY_BASIC_INFORMATION {
                    AllocationBase: (if at < end { base } else { end }) as *mut _,
                    BaseAddress: at as *mut _,
                    RegionSize: PAGE,
                    ..Default::default()
                })
            });
            assert_eq!(found, end);
            if tail == 0 {
                assert_eq!(calls, 2);
            } else {
                assert!(calls < 64);
            }
        }
    }
}
