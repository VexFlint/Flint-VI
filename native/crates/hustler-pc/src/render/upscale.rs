// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Shared runtime discovery. Never search the current directory or PATH.
use std::path::PathBuf;
use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW};

pub(super) fn folder(name: &str, files: &[&str]) -> Option<PathBuf> {
    let key = name.to_ascii_uppercase();
    if std::env::var(format!("LARP_PC_{key}")).as_deref() == Ok("0") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let complete = |folder: &PathBuf| files.iter().all(|file| folder.join(file).is_file());
    if let Some(path) = std::env::var_os(format!("LARP_{key}_PATH")).filter(|p| !p.is_empty()) {
        return std::path::absolute(path).ok().filter(complete);
    }
    [dir.join(name), dir.to_owned()].into_iter().find(complete)
}

pub(super) fn load(folder: &std::path::Path, name: &str) -> Result<usize, String> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<_> = folder.join(name).as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: absolute, terminated path. Keep the module for the lifetime of its exports.
    let module = unsafe {
        LoadLibraryExW(
            path.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )
    };
    if module.is_null() {
        return Err(format!("cannot load {name}: {}", std::io::Error::last_os_error()));
    }
    Ok(module as usize)
}

pub(super) fn export(module: usize, name: &std::ffi::CStr) -> Result<usize, String> {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    // SAFETY: handle kept by load, terminated export name.
    unsafe { GetProcAddress(module as _, name.as_ptr().cast()) }
        .map(|f| f as usize)
        .ok_or_else(|| format!("missing {}", name.to_string_lossy()))
}
