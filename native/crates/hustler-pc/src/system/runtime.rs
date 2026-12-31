// VODKA Continued, 2026-12-29. Keep local network policy on optional imports and runtime lookups.
// VODKA Continued, 2026-12-29. Adapt Normal's xgameruntime and kernel exports for Native imports.
//! The linked runtime startup is replaced in services.rs. A named lookup must reach the same offline objects.
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};

use larp_pe::{ImageInfo, ImportSymbol};
use windows::core::PCWSTR;
use windows_sys::Win32::Foundation::{ERROR_PROC_NOT_FOUND, FreeLibrary, HMODULE, SetLastError};
use windows_sys::Win32::System::LibraryLoader as host;

use super::{identity, services};
use super::services::abi::{Guid, NOT_SUPPORTED, S_OK};

const DLL: &str = "xgameruntime.dll";

extern "system" fn begin() -> i32 {
    S_OK
}

extern "system" fn initialize(_: u64, _: u64) -> i32 {
    S_OK
}

extern "system" fn initialize_ex(_: u64, _: u64, _: u64) -> i32 {
    S_OK
}

extern "system" fn initialize_ex2(_: u64, _: u64, _: u64, _: *const c_void) -> i32 {
    S_OK
}

extern "system" fn end() {}

extern "system" fn query(provider: *const Guid, iid: *const Guid, out: *mut *mut c_void) -> i32 {
    if let Some(object) = services::service(provider, iid)
        && !out.is_null()
    {
        // SAFETY: the caller provided room for one pointer. The object lives for the entire process.
        unsafe { out.write(std::ptr::from_ref(object).cast_mut().cast()) };
        return S_OK;
    }
    NOT_SUPPORTED
}

extern "system" fn report(hr: i32, message: *const c_char) {
    // The title's text can contain personal paths. Keep only the code and whether text was supplied.
    tracing::warn!(hr = format_args!("{:#010x}", hr as u32), has_message = !message.is_null(), "XErrorReport: the title reports an error");
}

fn export(name: &[u8]) -> Option<*const c_void> {
    let address = match name {
        b"XGameRuntimeInitialize" => begin as *const (),
        b"XGameRuntimeUninitialize" | b"UninitializeApiImpl" => end as *const (),
        b"InitializeApiImpl" => initialize as *const (),
        b"InitializeApiImplEx" => initialize_ex as *const (),
        b"InitializeApiImplEx2" => initialize_ex2 as *const (),
        b"QueryApiImpl" => query as *const (),
        b"XErrorReport" => report as *const (),
        _ => return None,
    };
    Some(address.cast())
}

/// A stable identity for this module only. No Windows loader call may receive it.
pub(super) fn module() -> HMODULE {
    static RUNTIME: u32 = 0;
    (&raw const RUNTIME).cast_mut().cast()
}

pub(super) fn ours(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
    name.eq_ignore_ascii_case(DLL) || name.eq_ignore_ascii_case("xgameruntime")
}

fn local(path: &str) -> Option<HMODULE> {
    if ours(path) { Some(module()) } else { identity::named(path) }
}

fn narrow(name: *const u8) -> Option<HMODULE> {
    if name.is_null() {
        return None;
    }
    // SAFETY: a non-null library name is a NUL-terminated string.
    local(&unsafe { CStr::from_ptr(name.cast()) }.to_string_lossy())
}

fn wide(name: *const u16) -> Option<HMODULE> {
    if name.is_null() {
        return None;
    }
    let path = PCWSTR(name);
    // SAFETY: a non-null library name is a NUL-terminated wide string.
    local(&String::from_utf16_lossy(unsafe { path.as_wide() }))
}

extern "system" fn get_a(name: *const u8) -> HMODULE {
    if let Some(handle) = narrow(name) {
        return handle;
    }
    // SAFETY: forward the original argument, including a null name for the main program.
    unsafe { host::GetModuleHandleA(name) }
}

extern "system" fn get_w(name: *const u16) -> HMODULE {
    if let Some(handle) = wide(name) {
        return handle;
    }
    // SAFETY: same as get_a.
    unsafe { host::GetModuleHandleW(name) }
}

extern "system" fn load_a(name: *const u8) -> HMODULE {
    load_ex_a(name, null_mut(), 0)
}

extern "system" fn load_w(name: *const u16) -> HMODULE {
    load_ex_w(name, null_mut(), 0)
}

extern "system" fn load_ex_a(name: *const u8, file: *mut c_void, flags: u32) -> HMODULE {
    if let Some(handle) = narrow(name) {
        return handle;
    }
    // SAFETY: all arguments are the caller's, under the same contract.
    unsafe { host::LoadLibraryExA(name, file, flags) }
}

extern "system" fn load_ex_w(name: *const u16, file: *mut c_void, flags: u32) -> HMODULE {
    if let Some(handle) = wide(name) {
        return handle;
    }
    // SAFETY: same as load_ex_a.
    unsafe { host::LoadLibraryExW(name, file, flags) }
}

fn named_override(symbol: &CStr, belongs_to: impl Fn(&CStr) -> bool) -> Option<usize> {
    if symbol == c"MFCreateSourceResolver" {
        return belongs_to(c"mfplat.dll").then(super::media::factory);
    }
    if let Some(address) = super::files::api::named(symbol, &belongs_to) {
        return Some(address);
    }
    let (family, address) = entry(symbol.to_str().ok()?)?;
    let matches = if family == CRT {
        belongs_to(c"ucrtbase.dll")
    } else {
        belongs_to(c"kernel32.dll") || belongs_to(c"kernelbase.dll")
    };
    matches.then_some(address)
}

extern "system" fn procedure(handle: HMODULE, name: *const u8) -> *const c_void {
    let handle = if handle.is_null() { super::base() as HMODULE } else { handle };
    if handle != module() {
        if let Some(address) = super::network::procedure(handle, name) {
            return address;
        }
        // A title can obtain its loader by name too. Do not interpret ordinals as strings.
        if !handle.is_null() && name as usize >= 0x1_0000 {
            // SAFETY: a name above the ordinal range is NUL-terminated.
            let symbol = unsafe { CStr::from_ptr(name.cast()) };
            if let Some(address) = named_override(symbol, |dll| {
                // SAFETY: inspect loaded system modules by their static names, without taking references.
                unsafe { host::GetModuleHandleA(dll.as_ptr().cast()) == handle }
            }) {
                return address as *const c_void;
            }
        }
        // SAFETY: the caller's host handle and original name or ordinal.
        return unsafe { host::GetProcAddress(handle, name) }.map_or(null(), |f| f as *const c_void);
    }
    // Values up to 0xffff are ordinals, never string pointers. This runtime exports by name only.
    if name as usize >= 0x1_0000 {
        // SAFETY: GetProcAddress takes a NUL-terminated name when not passed an ordinal.
        if let Some(address) = export(unsafe { CStr::from_ptr(name.cast()) }.to_bytes()) {
            return address;
        }
    }
    // SAFETY: only this thread's last error is changed.
    unsafe { SetLastError(ERROR_PROC_NOT_FOUND) };
    null()
}

extern "system" fn free(handle: HMODULE) -> i32 {
    if handle == module() || identity::mapped(handle) {
        return 1;
    }
    // SAFETY: the caller's reference to a host library.
    unsafe { FreeLibrary(handle) }
}

const LOADER: &str = "api-ms-win-core-libraryloader-";
pub(super) const CRT: &str = "api-ms-win-crt-runtime-";

fn entry(name: &str) -> Option<(&'static str, usize)> {
    let address = match name {
        "GetModuleFileNameA" => identity::file_a as *const (),
        "GetModuleFileNameW" => identity::file_w as *const (),
        "DisableThreadLibraryCalls" => identity::disable_calls as *const (),
        "GetUserDefaultLocaleName" => return Some(("api-ms-win-core-localization-", identity::language as *const () as usize)),
        "OutputDebugStringA" => return Some(("api-ms-win-core-debug-", identity::said as *const () as usize)),
        "OutputDebugStringW" => return Some(("api-ms-win-core-debug-", identity::said_w as *const () as usize)),
        "__p___argc" => return Some((CRT, identity::argc as *const () as usize)),
        "__p___argv" => return Some((CRT, identity::argv as *const () as usize)),
        "GetModuleHandleA" => get_a as *const (),
        "GetModuleHandleW" => get_w as *const (),
        "LoadLibraryA" => load_a as *const (),
        "LoadLibraryW" => load_w as *const (),
        "LoadLibraryExA" => load_ex_a as *const (),
        "LoadLibraryExW" => load_ex_w as *const (),
        "GetProcAddress" => procedure as *const (),
        "FreeLibrary" => free as *const (),
        "Sleep" => return super::waits::entry(),
        _ => return super::threads::entry(name).or_else(|| super::ending::entry(name)),
    };
    Some((LOADER, address as usize))
}

pub(super) fn imported(dll: &str, name: &str) -> Option<usize> {
    let (family, address) = entry(name)?;
    let host = if family == CRT {
        dll.eq_ignore_ascii_case("ucrtbase.dll")
    } else {
        dll.eq_ignore_ascii_case("kernel32.dll") || dll.eq_ignore_ascii_case("kernelbase.dll")
    };
    (host || dll.get(..family.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(family))).then_some(address)
}

/// Unlike the fixed direct calls, these imports are optional. Only replace slots the program requests.
pub(super) fn places(info: &ImageInfo) -> Result<Vec<(u32, usize)>, String> {
    let mut places = Vec::new();
    let mut fixed = super::ending::imports();
    fixed.extend(super::title::imports());
    fixed.extend(super::threads::imports());
    let mut network = None;
    for library in &info.imports {
        let dll = library.dll.to_ascii_lowercase();
        if let Some(api) = super::network::Api::library(&dll) {
            let required = network.get_or_insert_with(super::network::imports);
            for entry in &library.entries {
                let name = entry.symbol.to_string();
                if let Some(i) = required.iter().position(|(library, symbol, _)| dll.eq_ignore_ascii_case(library) && name == *symbol) {
                    required.swap_remove(i);
                    continue;
                }
                let address = api.lookup(&name).ok_or_else(|| format!("unsupported offline import {dll}!{name}"))?;
                places.push((entry.iat_slot_rva, address));
            }
            continue;
        }
        let runtime = ours(&dll);
        for entry in &library.entries {
            let address = match &entry.symbol {
                ImportSymbol::Name { name, .. } if runtime => export(name.as_bytes()).map(|at| at as usize),
                ImportSymbol::Name { name, .. } => {
                    if let Some(i) = fixed.iter().position(|(library, symbol, _)| dll.eq_ignore_ascii_case(library) && name == symbol) {
                        fixed.swap_remove(i);
                        continue;
                    }
                    imported(&dll, name)
                }
                ImportSymbol::Ordinal(_) => None,
            };
            if let Some(address) = address {
                places.push((entry.iat_slot_rva, address));
            } else if runtime {
                return Err(format!("unsupported {DLL} import {}", entry.symbol));
            }
        }
    }
    Ok(places)
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_pe::{ImportEntry, ImportModule};
    use windows_sys::Win32::Foundation::GetLastError;

    fn library(dll: &str, slot: u32, names: &[&str]) -> ImportModule {
        let entries = names.iter().enumerate().map(|(index, name)| ImportEntry {
            symbol: ImportSymbol::Name { hint: 0, name: name.to_string() },
            iat_slot_rva: slot + 8 * index as u32,
        }).collect();
        ImportModule { dll: dll.into(), entries }
    }

    #[test]
    fn socket_names_and_ordinal_imports_agree_on_local_only_handlers() {
        let mut sockets = library("WS2_32.dll", 8, &["connect", "WSAConnect", "WSASendTo", "bind", "sendto"]);
        for (slot, number) in [(48, 4), (56, 4), (64, 2), (72, 20), (80, 51)] {
            sockets.entries.push(ImportEntry { symbol: ImportSymbol::Ordinal(number), iat_slot_rva: slot });
        }
        let info = ImageInfo {
            imports: vec![
                sockets,
                library("WinHTTP.dll", 88, &["WinHttpOpen", "WinHttpConnect", "WinHttpConnect", "WinHttpGetProxyForUrl"]),
                library("other.dll", 120, &["WSAConnect", "WinHttpConnect"]),
                library("WINHTTP.DLL", 136, &["WinHttpConnect"]),
                library(r"sub\ws2_32.dll", 144, &["connect"]),
            ],
            ..ImageInfo::default()
        };
        let slots = places(&info).unwrap();
        let fixed = super::super::network::imports();
        let at = |name: &str| fixed.iter().find(|(_, symbol, _)| *symbol == name).unwrap().2;
        let local = |slot| slots.iter().find(|(n, _)| *n == slot).unwrap().1;
        assert_eq!(slots.iter().map(|(slot, _)| *slot).collect::<Vec<_>>(), [8, 16, 24, 32, 40, 56, 80, 104, 112, 136, 144]);
        assert_eq!((local(8), local(32), local(40)), (at("#4"), at("#2"), at("#20")));
        assert_eq!(local(56), local(8));
        assert_eq!(local(104), at("WinHttpConnect"));
        assert_eq!(local(136), local(104));
        assert_eq!(local(144), local(8));
        assert_ne!(at("#4"), at("#23"));
        assert_ne!(at("WinHttpOpen"), at("WinHttpConnect"));
    }

    #[test]
    fn imports_and_lookups_have_the_same_eight_entry_points() {
        let names = [
            "XGameRuntimeInitialize", "XGameRuntimeUninitialize", "InitializeApiImpl", "InitializeApiImplEx",
            "InitializeApiImplEx2", "UninitializeApiImpl", "QueryApiImpl", "XErrorReport",
        ];
        let info = ImageInfo { imports: vec![library("XGameRuntime.DLL", 8, &names)], ..ImageInfo::default() };
        let slots = places(&info).unwrap();
        assert_eq!(slots.len(), names.len());
        let handle = load_ex_a(c"XGameRuntime.dll".as_ptr().cast(), null_mut(), 0);
        assert_eq!(handle, module());
        for (index, name) in names.iter().enumerate() {
            let name = std::ffi::CString::new(*name).unwrap();
            let address = procedure(handle, name.as_ptr().cast());
            assert!(!address.is_null());
            assert_eq!(slots[index], (8 * (index as u32 + 1), address as usize));
        }

        // SAFETY: the slots above are in the order of Normal's named exports, with those signatures.
        unsafe {
            let start: extern "system" fn() -> i32 = std::mem::transmute(slots[0].1);
            let stop: extern "system" fn() = std::mem::transmute(slots[1].1);
            let init: extern "system" fn(u64, u64) -> i32 = std::mem::transmute(slots[2].1);
            let ex: extern "system" fn(u64, u64, u64) -> i32 = std::mem::transmute(slots[3].1);
            let ex2: extern "system" fn(u64, u64, u64, *const c_void) -> i32 = std::mem::transmute(slots[4].1);
            let done: extern "system" fn() = std::mem::transmute(slots[5].1);
            let error: extern "system" fn(i32, *const c_char) = std::mem::transmute(slots[7].1);
            assert_eq!(start(), S_OK);
            assert_eq!(init(1, 2), S_OK);
            assert_eq!(ex(1, 2, 3), S_OK);
            assert_eq!(ex2(1, 2, 3, null()), S_OK);
            error(NOT_SUPPORTED, null());
            error(-1, c"offline fixture".as_ptr());
            done();
            stop();
        }
        assert_eq!(free(handle), 1);
    }

    #[test]
    fn runtime_names_ignore_path_and_case_but_symbols_are_exact() {
        let path = c"test/dir/Xgameruntime".as_ptr().cast();
        let wide: Vec<_> = "folder\\XGAMERUNTIME.DLL\0".encode_utf16().collect();
        assert_eq!(get_a(path), module());
        assert_eq!(get_w(wide.as_ptr()), module());
        assert_eq!(load_a(path), module());
        assert_eq!(load_w(wide.as_ptr()), module());
        assert_eq!(load_ex_w(wide.as_ptr(), null_mut(), 0), module());
        assert!(!ours("XGameRuntime.dll.bak"));
        assert!(!ours("OtherXGameRuntime"));
        assert_eq!(free(module()), 1);
        assert_eq!(procedure(module(), c"XErrorReport".as_ptr().cast()), report as *const c_void);
        for name in [null(), 1 as *const u8, 0xffff as *const u8, c"xerrorreport".as_ptr().cast(), c"Other".as_ptr().cast()] {
            // SAFETY: this test's thread-local last error.
            unsafe { SetLastError(0) };
            assert!(procedure(module(), name).is_null());
            assert_eq!(unsafe { GetLastError() }, ERROR_PROC_NOT_FOUND);
        }
    }

    #[test]
    fn title_lookups_select_the_right_libraries() {
        let kernel = |dll: &CStr| dll == c"kernel32.dll";
        let crt = |dll: &CStr| dll == c"ucrtbase.dll";
        for symbol in [c"GetModuleFileNameA", c"GetModuleFileNameW", c"GetUserDefaultLocaleName", c"OutputDebugStringA", c"OutputDebugStringW"] {
            assert!(named_override(symbol, kernel).is_some(), "{symbol:?}");
            assert!(named_override(symbol, crt).is_none());
        }
        for symbol in [c"__p___argc", c"__p___argv"] {
            assert!(named_override(symbol, crt).is_some(), "{symbol:?}");
            assert!(named_override(symbol, kernel).is_none());
        }
        assert!(named_override(c"getmodulefilenamea", kernel).is_none());
    }

    #[test]
    fn shutdown_lookups_and_repeated_slots_use_the_fixed_handlers() {
        for (library_name, name, address) in super::super::ending::imports() {
            let crt = library_name.starts_with(CRT);
            let symbol = std::ffi::CString::new(name).unwrap();
            let from = |owner: &CStr| named_override(&symbol, |dll| dll == owner);
            assert_eq!(from(c"ucrtbase.dll"), crt.then_some(address), "{name}");
            for owner in [c"kernel32.dll", c"kernelbase.dll"] {
                assert_eq!(from(owner), (!crt).then_some(address), "{name}");
            }
            assert!(from(c"other.dll").is_none());
            let host = if crt { "UCRTBASE.dll" } else { "KERNELBASE.dll" };
            let other = if crt { "kernel32.dll" } else { "ucrtbase.dll" };
            let info = ImageInfo {
                imports: vec![
                    library(&library_name.to_ascii_uppercase(), 16, &[name, name]),
                    library(host, 32, &[name]),
                    library(other, 40, &[name]),
                    library("other.dll", 48, &[name]),
                ],
                ..ImageInfo::default()
            };
            assert_eq!(places(&info).unwrap(), [(24, address), (32, address)], "{name}");
        }
    }

    #[test]
    fn invalid_parameter_is_local_and_tls_registration_stays_with_the_executable() {
        let invalid = c"_invalid_parameter_noinfo_noreturn";
        let crt = |dll: &CStr| dll == c"ucrtbase.dll";
        let address = named_override(invalid, crt).unwrap();
        let name = invalid.to_str().unwrap();
        assert_ne!(address, 0);
        assert_eq!(imported("api-ms-win-crt-runtime-l1-1-0.dll", name), Some(address));
        assert_eq!(imported("UCRTBASE.dll", name), Some(address));
        assert!(imported("kernel32.dll", name).is_none());
        assert!(imported("api-ms-win-core-processthreads-l1-1-0.dll", "exit").is_none());
        assert!(imported("api-ms-win-core-errorhandling-l1-1-0.dll", "TerminateProcess").is_none());
        assert!(named_override(c"Exit", crt).is_none());
        assert!(named_override(c"_register_thread_local_exe_atexit_callback", crt).is_none());
        assert!(imported("ucrtbase.dll", "_register_thread_local_exe_atexit_callback").is_none());
    }

    #[test]
    fn game_sleep_timing_only_overrides_the_supported_imports_when_requested() {
        const CHILD: &str = "VODKA_TEST_WAIT_TIMING";
        let Ok(expected) = std::env::var(CHILD) else {
            for (frames, audio, enabled) in [
                ("", "", false), ("0", "0", false), ("", "on", false), ("on", "", true),
                ("1", "0", true), ("0", " 1 ", true), ("1", "1", true),
            ] {
                let output = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "system::runtime::tests::game_sleep_timing_only_overrides_the_supported_imports_when_requested"])
                    .env(CHILD, enabled.to_string())
                    .env("LARP_CARD_TIMES", frames)
                    .env("LARP_AUDIO_TIMING", audio)
                    .output()
                    .unwrap();
                let log = String::from_utf8_lossy(&output.stdout);
                assert!(output.status.success() && log.contains("1 passed"), "{frames:?} {audio:?}: {log}");
            }
            return;
        };
        let info = ImageInfo {
            imports: vec![
                library("api-ms-win-core-synch-l1-2-0.dll", 16, &["Sleep", "SleepEx"]),
                library("KERNEL32.DLL", 40, &["Sleep"]),
                library("kernelbase.dll", 48, &["Sleep"]),
                library("OTHER.dll", 56, &["Sleep"]),
            ],
            ..ImageInfo::default()
        };
        let sleep = named_override(c"Sleep", |dll| dll == c"kernel32.dll");
        assert_eq!(sleep.is_some(), expected == "true");
        assert_eq!(named_override(c"Sleep", |dll| dll == c"kernelbase.dll"), sleep);
        assert!(named_override(c"Sleep", |_| false).is_none());
        let expected: Vec<_> = sleep.into_iter().flat_map(|at| [(16, at), (40, at), (48, at)]).collect();
        assert_eq!(places(&info).unwrap(), expected);
    }

    #[test]
    fn named_thread_imports_follow_the_game_policy_without_duplicate_slots() {
        let fixed = super::super::threads::imports();
        for (dll, name, address) in fixed {
            let info = ImageInfo {
                imports: vec![
                    library(dll, 16, &[name, name]),
                    library("KERNELBASE.DLL", 40, &[name]),
                    library("OTHER.dll", 48, &[name]),
                ],
                ..ImageInfo::default()
            };
            assert_eq!(places(&info).unwrap(), [(24, address), (40, address)], "{name}");
            let symbol = std::ffi::CString::new(name).unwrap();
            assert_eq!(named_override(&symbol, |lib| lib == c"kernel32.dll"), Some(address));
            assert_eq!(named_override(&symbol, |lib| lib == c"kernelbase.dll"), Some(address));
            assert_eq!(named_override(&symbol, |_| false), None);
        }
    }

    #[test]
    fn title_imports_match_lookups_without_replacing_the_fixed_slots_twice() {
        let info = ImageInfo {
            imports: vec![
                library("api-ms-win-core-debug-l1-1-0.dll", 16, &["OutputDebugStringA", "OutputDebugStringA", "OutputDebugStringW"]),
                library("api-ms-win-core-localization-l1-2-0.dll", 48, &["GetUserDefaultLocaleName"]),
                library("KERNELBASE.DLL", 56, &["GetUserDefaultLocaleName", "OutputDebugStringW", "__p___argv"]),
                library("api-ms-win-crt-runtime-l1-1-0.dll", 80, &["__p___argc", "__p___argv", "OutputDebugStringW"]),
                library("api-ms-win-core-libraryloader-l1-1-0.dll", 104, &["GetModuleFileNameA", "GetModuleFileNameW", "DisableThreadLibraryCalls"]),
                library("OTHER.dll", 136, &["GetModuleFileNameA", "OutputDebugStringA", "__p___argc"]),
            ],
            ..ImageInfo::default()
        };
        let kernel = |symbol| named_override(symbol, |dll| dll == c"kernel32.dll").unwrap();
        let crt = |symbol| named_override(symbol, |dll| dll == c"ucrtbase.dll").unwrap();
        assert_eq!(places(&info).unwrap(), [
            (24, kernel(c"OutputDebugStringA")), (32, kernel(c"OutputDebugStringW")),
            (56, kernel(c"GetUserDefaultLocaleName")), (64, kernel(c"OutputDebugStringW")),
            (80, crt(c"__p___argc")), (88, crt(c"__p___argv")),
            (104, kernel(c"GetModuleFileNameA")), (112, kernel(c"GetModuleFileNameW")), (120, kernel(c"DisableThreadLibraryCalls")),
        ]);
    }

    #[test]
    fn file_lookups_use_only_their_own_module_family() {
        let kernel = |dll: &CStr| dll == c"kernel32.dll";
        let crt = |dll: &CStr| dll == c"ucrtbase.dll";
        let cpp = |dll: &CStr| dll == c"msvcp140.dll";
        assert!(named_override(c"CreateFileW", kernel).is_some());
        assert!(named_override(c"CreateFileW", crt).is_none());
        assert!(named_override(c"_wopen", crt).is_some());
        assert!(named_override(c"_wopen", kernel).is_none());
        assert!(named_override(c"?_Fiopen@std@@YAPEAU_iobuf@@PEB_WHH@Z", cpp).is_some());
        assert!(named_override(c"?_Fiopen@std@@YAPEAU_iobuf@@PEB_WHH@Z", kernel).is_none());
    }

    #[test]
    fn media_lookups_match_only_the_source_resolver_in_mfplat() {
        let mfplat = |dll: &CStr| dll == c"mfplat.dll";
        assert_eq!(named_override(c"MFCreateSourceResolver", mfplat), Some(super::super::media::factory()));
        assert_eq!(named_override(c"MFStartup", mfplat), None);
        assert_eq!(named_override(c"MFCreateSourceResolver", |_| false), None);
        assert_eq!(named_override(c"GetProcAddress", mfplat), None);
    }

    #[test]
    fn indirect_loader_lookups_still_use_the_local_runtime() {
        for dll in [c"kernel32.dll", c"kernelbase.dll"] {
            let kernel = get_a(dll.as_ptr().cast());
            assert!(!kernel.is_null());
            let load = procedure(kernel, c"LoadLibraryExA".as_ptr().cast());
            let lookup = procedure(kernel, c"GetProcAddress".as_ptr().cast());
            assert_eq!(load, load_ex_a as *const c_void);
            assert_eq!(lookup, procedure as *const c_void);
            // SAFETY: both addresses were checked against our own functions above.
            let load: extern "system" fn(*const u8, *mut c_void, u32) -> HMODULE = unsafe { std::mem::transmute(load) };
            let lookup: extern "system" fn(HMODULE, *const u8) -> *const c_void = unsafe { std::mem::transmute(lookup) };
            let local = load(c"XGameRuntime".as_ptr().cast(), null_mut(), 0);
            assert_eq!(local, module());
            assert_eq!(lookup(local, c"XErrorReport".as_ptr().cast()), report as *const c_void);
            let name = c"GetLastError".as_ptr().cast();
            // SAFETY: inspect a named export of a library already in this process.
            let original = unsafe { host::GetProcAddress(kernel, name) }.map_or(null(), |f| f as *const c_void);
            assert_eq!(lookup(kernel, name), original);
        }
    }

    #[test]
    fn import_paths_use_the_same_runtime_names_as_dynamic_loads() {
        for name in ["XGameRuntime", r"folder\XGameRuntime.dll", "dir/xgameruntime"] {
            let info = ImageInfo { imports: vec![library(name, 16, &["XErrorReport"])], ..ImageInfo::default() };
            assert_eq!(places(&info).unwrap(), [(16, report as *const () as usize)]);
            assert!(!super::super::program::given(name, &info.imports[0].entries[0].symbol));
        }
    }

    #[test]
    fn only_the_requested_loader_slots_and_named_runtime_imports_are_bound() {
        let mut info = ImageInfo::default();
        assert_eq!(places(&info).unwrap(), []);
        info.imports = vec![
            library("OTHER.DLL", 8, &["GetProcAddress", "QueryApiImpl"]),
            library("KERNEL32.dll", 24, &["GetProcAddress", "LoadLibraryExA", "GetLastError", "QueryApiImpl"]),
            library("kernelbase.dll", 56, &["FreeLibrary", "GetModuleHandleW", "GetModuleHandleA"]),
            library("api-ms-win-core-libraryloader-l1-2-0.dll", 80, &["LoadLibraryA", "LoadLibraryW", "LoadLibraryExW"]),
        ];
        assert_eq!(places(&info).unwrap(), [
            (24, procedure as *const () as usize), (32, load_ex_a as *const () as usize), (56, free as *const () as usize),
            (64, get_w as *const () as usize), (72, get_a as *const () as usize), (80, load_a as *const () as usize),
            (88, load_w as *const () as usize), (96, load_ex_w as *const () as usize),
        ]);
        info.imports = vec![library(DLL, 8, &["GetProcAddress"])];
        assert!(places(&info).is_err());
        info.imports[0].entries[0].symbol = ImportSymbol::Ordinal(1);
        assert!(places(&info).is_err());
    }
}
