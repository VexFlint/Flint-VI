// VODKA Continued, 2026-12-29. Connect Normal's named file calls to Native's mounted drives.
//! The five fixed imports still use the engine-facing adapters. Additional imports are optional.
use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

use larp_pe::{ImageInfo, ImportSymbol};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

use super::{PATH_CAP, drives, real, spelled, translated};
use crate::system::program;

type Handle = *mut c_void;
type File = *mut c_void;

macro_rules! host {
    ("msvcp140.dll", $name:literal: $ty:ty) => {{
        // The title may use its own C++ runtime. Its streams must come from that same library.
        // SAFETY: both names are static and the caller holds a reference to its library.
        let library = unsafe { super::GetModuleHandleA(c"msvcp140.dll".as_ptr().cast()) };
        if library.is_null() {
            return std::ptr::null_mut();
        }
        let Some(address) =
            (unsafe { super::GetProcAddress(library, concat!($name, "\0").as_ptr()) })
        else {
            return std::ptr::null_mut();
        };
        // SAFETY: the requested overload has the signature at the call site.
        unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(address) }
    }};
    ($dll:literal, $name:literal: $ty:ty) => {{
        static ADDRESS: super::OnceLock<usize> = super::OnceLock::new();
        let address = *ADDRESS.get_or_init(|| {
            let symbol = super::ImportSymbol::Name {
                hint: 0,
                name: $name.into(),
            };
            super::program::of_windows($dll, &symbol)
                .expect(concat!("missing host file function ", $name))
        });
        // SAFETY: the system library exports this function with this signature.
        unsafe { std::mem::transmute::<usize, $ty>(address) }
    }};
}

#[path = "../../../../../crates/larp-hle/src/modules/files/calls.rs"]
mod calls;

fn mapped(name: &str, valid: bool) -> Option<Vec<u16>> {
    let name = spelled(name);
    let bare = [r"\??\", r"\\?\", r"\?\"]
        .iter()
        .find_map(|p| name.strip_prefix(p))
        .unwrap_or(&name);
    let drives = drives();
    let guest = matches!(bare.as_bytes(), [letter, b':', ..] if drives.iter().any(|drive| drive.letter == letter.to_ascii_lowercase()));
    if !guest && translated(drives, bare).is_none() {
        return None;
    }
    // A lossy spelling can identify a mount but must never select a different file on it.
    if !valid {
        return Some(vec![0]);
    }
    let mut path = real(drives, &name);
    // Keep a rejected virtual name empty. Falling back to the original path could reach a real drive.
    path.push(0);
    Some(path)
}

struct Wide(*const u16, Option<Vec<u16>>);

impl Wide {
    fn ptr(&self) -> *const u16 {
        self.1.as_ref().map_or(self.0, |name| name.as_ptr())
    }
}

fn wide(path: *const u16) -> Wide {
    if path.is_null() {
        return Wide(path, None);
    }
    // SAFETY: the title supplies a terminated wide path.
    let Some(len) = (0..PATH_CAP).find(|&i| unsafe { *path.add(i) } == 0) else {
        return Wide(path, Some(vec![0]));
    };
    let text = unsafe { std::slice::from_raw_parts(path, len) };
    let translated = match String::from_utf16(text) {
        Ok(name) => mapped(&name, true),
        Err(_) => mapped(&String::from_utf16_lossy(text), false),
    };
    Wide(path, translated)
}

fn narrow(path: *const c_char) -> Option<Vec<u16>> {
    if path.is_null() {
        return None;
    }
    // SAFETY: the title supplies a terminated path. Native uses UTF-8 for narrow mounted names.
    let Some(len) = (0..PATH_CAP).find(|&i| unsafe { *path.add(i) } == 0) else {
        return Some(vec![0]);
    };
    let text = unsafe { std::slice::from_raw_parts(path.cast::<u8>(), len) };
    match std::str::from_utf8(text) {
        Ok(name) => mapped(name, true),
        Err(_) => mapped(&String::from_utf8_lossy(text), false),
    }
}

fn widen(mode: *const c_char) -> Vec<u16> {
    if mode.is_null() {
        return vec![0];
    }
    // SAFETY: the title passes a terminated ASCII mode string.
    unsafe { CStr::from_ptr(mode) }
        .to_bytes()
        .iter()
        .map(|&c| u16::from(c))
        .chain([0])
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Library {
    Kernel,
    Runtime,
    Cpp,
}

fn library(dll: &str) -> Option<Library> {
    let dll = dll.to_ascii_lowercase();
    match dll.as_str() {
        "kernel32.dll" | "kernelbase.dll" => Some(Library::Kernel),
        "ucrtbase.dll" => Some(Library::Runtime),
        "msvcp140.dll" => Some(Library::Cpp),
        name if name.starts_with("api-ms-win-core-file-")
            || name.starts_with("api-ms-win-core-processenvironment-") =>
        {
            Some(Library::Kernel)
        }
        name if [
            "api-ms-win-crt-stdio-",
            "api-ms-win-crt-filesystem-",
            "api-ms-win-crt-time-",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix)) =>
        {
            Some(Library::Runtime)
        }
        _ => None,
    }
}

fn entry(name: &str) -> Option<(Library, usize)> {
    use Library::{Cpp, Kernel, Runtime};
    let (dll, address) = match name {
        "CreateFileW" => (Kernel, calls::CreateFileW as *const ()),
        "CreateFileA" => (Kernel, calls::CreateFileA as *const ()),
        "CreateFile2" => (Kernel, calls::CreateFile2 as *const ()),
        "DeleteFileA" => (Kernel, calls::DeleteFileA as *const ()),
        "DeleteFileW" => (Kernel, calls::DeleteFileW as *const ()),
        "RemoveDirectoryW" => (Kernel, calls::RemoveDirectoryW as *const ()),
        "SetFileAttributesW" => (Kernel, calls::SetFileAttributesW as *const ()),
        "GetFileAttributesA" => (Kernel, super::attributes as *const ()),
        "CreateDirectoryW" => (Kernel, calls::CreateDirectoryW as *const ()),
        "GetFileAttributesW" => (Kernel, calls::GetFileAttributesW as *const ()),
        "GetFileAttributesExW" => (Kernel, calls::GetFileAttributesExW as *const ()),
        "GetDiskFreeSpaceExW" => (Kernel, calls::GetDiskFreeSpaceExW as *const ()),
        "GetDiskFreeSpaceW" => (Kernel, calls::GetDiskFreeSpaceW as *const ()),
        "FindFirstFileW" => (Kernel, calls::FindFirstFileW as *const ()),
        "FindFirstFileExW" => (Kernel, calls::FindFirstFileExW as *const ()),
        "MoveFileExW" => (Kernel, calls::MoveFileExW as *const ()),
        "SetCurrentDirectoryA" => (Kernel, calls::SetCurrentDirectoryA as *const ()),
        "_wfopen" => (Runtime, super::open_wide as *const ()),
        "_wfopen_s" => (Runtime, calls::_wfopen_s as *const ()),
        "_wfsopen" => (Runtime, calls::_wfsopen as *const ()),
        "fopen" => (Runtime, super::open_stream as *const ()),
        "fopen_s" => (Runtime, calls::fopen_s as *const ()),
        "_open" => (Runtime, calls::_open as *const ()),
        "_wopen" => (Runtime, calls::_wopen as *const ()),
        "_wstat64" => (Runtime, super::about as *const ()),
        "_stat64i32" => (Runtime, calls::_stat64i32 as *const ()),
        "remove" => (Runtime, super::remove as *const ()),
        "_wchmod" => (Runtime, calls::_wchmod as *const ()),
        "_wutime64" => (Runtime, calls::_wutime64 as *const ()),
        calls::FIOPEN => (Cpp, calls::fiopen as *const ()),
        calls::FIOPEN_WIDE => (Cpp, calls::fiopen_wide as *const ()),
        _ => return None,
    };
    Some((dll, address as usize))
}

pub(in crate::system) fn named(symbol: &CStr, belongs_to: impl Fn(&CStr) -> bool) -> Option<usize> {
    let (library, address) = entry(symbol.to_str().ok()?)?;
    match library {
        Library::Kernel => belongs_to(c"kernel32.dll") || belongs_to(c"kernelbase.dll"),
        Library::Runtime => belongs_to(c"ucrtbase.dll"),
        Library::Cpp => belongs_to(c"msvcp140.dll"),
    }
    .then_some(address)
}

pub(in crate::system) fn imported(dll: &str, name: &str) -> Option<usize> {
    let (family, address) = entry(name)?;
    (library(dll)? == family).then_some(address)
}

pub(in crate::system) fn places(info: &ImageInfo) -> Vec<(u32, usize)> {
    let mut fixed = super::imports();
    let mut out = Vec::new();
    for module in &info.imports {
        for item in &module.entries {
            let ImportSymbol::Name { name, .. } = &item.symbol else {
                continue;
            };
            if let Some(index) = fixed
                .iter()
                .position(|(dll, symbol, _)| module.dll.eq_ignore_ascii_case(dll) && name == symbol)
            {
                // The required import table covers the first slot for this exact pair.
                fixed.swap_remove(index);
                continue;
            }
            if let Some(address) = imported(&module.dll, name) {
                out.push((item.iat_slot_rva, address));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_pe::{ImportEntry, ImportModule};
    use std::ffi::CString;
    use std::io::Read;
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_SHARE_READ, INVALID_FILE_ATTRIBUTES, OPEN_EXISTING,
    };

    fn wide_name(name: &str) -> Vec<u16> {
        name.encode_utf16().chain([0]).collect()
    }

    fn library_with(dll: &str, start: u32, names: &[&str]) -> ImportModule {
        let entries = names
            .iter()
            .enumerate()
            .map(|(index, name)| ImportEntry {
                symbol: ImportSymbol::Name {
                    hint: 0,
                    name: name.to_string(),
                },
                iat_slot_rva: start + 8 * index as u32,
            })
            .collect();
        ImportModule {
            dll: dll.into(),
            entries,
        }
    }

    #[test]
    fn invalid_wide_names_do_not_alias_a_real_replacement_character() {
        let malformed = [84, 58, 92, 0xd800, 0];
        let replacement = [84, 58, 92, 0xfffd, 0];
        assert_ne!(wide(malformed.as_ptr()).1, wide(replacement.as_ptr()).1);
        assert_eq!(wide(malformed.as_ptr()).1, Some(vec![0]));
        let foreign = [0xd800, 0];
        assert_eq!(wide(foreign.as_ptr()).ptr(), foreign.as_ptr());
        assert!(unsafe { super::super::wide(malformed.as_ptr()) }.is_empty());
    }

    #[test]
    fn narrow_calls_share_the_engine_file_encoding() {
        let name = CString::new("T:/café.bin").unwrap();
        let original = unsafe { super::super::path_of(name.as_ptr()) }.unwrap();
        let expected = super::super::there(&original);
        assert_eq!(narrow(name.as_ptr()), Some(expected.clone()));
        assert_eq!(wide(wide_name("T:/café.bin").as_ptr()).1, Some(expected));
        let invalid = c"T:/\xff.bin";
        assert_eq!(narrow(invalid.as_ptr()), Some(vec![0]));
        assert!(unsafe { super::super::path_of(invalid.as_ptr()) }.is_none());
    }

    #[test]
    fn static_and_named_file_bindings_agree_on_all_path_functions() {
        let kernel = [
            "CreateFileW",
            "CreateFileA",
            "CreateFile2",
            "DeleteFileA",
            "DeleteFileW",
            "RemoveDirectoryW",
            "SetFileAttributesW",
            "GetFileAttributesA",
            "CreateDirectoryW",
            "GetFileAttributesW",
            "GetFileAttributesExW",
            "GetDiskFreeSpaceExW",
            "GetDiskFreeSpaceW",
            "FindFirstFileW",
            "FindFirstFileExW",
            "MoveFileExW",
            "SetCurrentDirectoryA",
        ];
        let crt = [
            "_wfopen",
            "_wfopen_s",
            "_wfsopen",
            "fopen",
            "fopen_s",
            "_open",
            "_wopen",
            "_wstat64",
            "_stat64i32",
            "remove",
            "_wchmod",
            "_wutime64",
        ];
        let cpp = [
            "?_Fiopen@std@@YAPEAU_iobuf@@PEBDHH@Z",
            "?_Fiopen@std@@YAPEAU_iobuf@@PEB_WHH@Z",
        ];
        let mut info = ImageInfo::default();
        let mut wanted = Vec::new();
        for (dll, names) in [
            ("kernel32.dll", kernel.as_slice()),
            ("ucrtbase.dll", crt.as_slice()),
            ("msvcp140.dll", cpp.as_slice()),
        ] {
            let start = wanted.len() as u32 * 8;
            info.imports
                .push(library_with(&dll.to_ascii_uppercase(), start, names));
            for name in names {
                let name = CString::new(*name).unwrap();
                let address = named(&name, |owner| owner.to_bytes() == dll.as_bytes()).unwrap();
                assert_ne!(address, 0);
                wanted.push((wanted.len() as u32 * 8, address));
            }
        }
        assert_eq!(wanted.len(), 31);
        assert_eq!(places(&info), wanted);
    }

    #[test]
    fn fixed_slots_are_not_replaced_twice_and_unrelated_imports_are_untouched() {
        let mut info = ImageInfo::default();
        let direct = super::super::imports();
        for (i, &(dll, name, address)) in direct.iter().enumerate() {
            info.imports.push(library_with(dll, 8 * i as u32, &[name]));
            assert_eq!(entry(name).unwrap().1, address);
        }
        assert!(places(&info).is_empty());
        info.imports.extend([
            library_with(
                "api-ms-win-core-file-l1-1-0.dll",
                40,
                &["GetFileAttributesA", "ReadFile", "CreateFile2"],
            ),
            library_with("api-ms-win-crt-stdio-l1-1-0.dll", 64, &["fopen_s", "fread"]),
            library_with("api-ms-win-crt-time-l1-1-0.dll", 80, &["_wutime64"]),
            library_with("api-ms-win-crt-filesystem-l1-1-0.dll", 88, &["_wopen"]),
            library_with(
                "api-ms-win-core-processenvironment-l1-1-0.dll",
                96,
                &["SetCurrentDirectoryA"],
            ),
            library_with(
                "kernelbase.dll",
                104,
                &["DeleteFileW", "fopen", "deletefilew"],
            ),
            library_with("other.dll", 128, &["DeleteFileW", "fopen"]),
        ]);
        info.imports[0].entries.push(ImportEntry {
            symbol: ImportSymbol::Ordinal(1),
            iat_slot_rva: 144,
        });
        let mut required = crate::system::imports::places(&info, &direct).unwrap();
        required.extend(places(&info));
        assert_eq!(
            required.iter().map(|&(slot, _)| slot).collect::<Vec<_>>(),
            [0, 8, 16, 24, 32, 40, 56, 64, 80, 88, 96, 104]
        );
    }

    #[test]
    fn only_mounted_names_are_translated_and_a_refusal_cannot_fall_back_to_the_host() {
        let foreign = wide_name("relative.txt");
        assert_eq!(wide(foreign.as_ptr()).ptr(), foreign.as_ptr());
        assert_eq!(narrow(c"relative.txt".as_ptr()), None);
        let file = wide_name("G:/cache/../fixture.bin");
        let expected = super::super::there("g:/fixture.bin");
        assert_eq!(wide(file.as_ptr()).1, Some(expected.clone()));
        assert_eq!(narrow(c"xg:/fixture.bin".as_ptr()), Some(expected));
        let storage = super::super::mount(&crate::system::game().storage).unwrap();
        let denied = format!("{storage}:/../outside");
        assert_eq!(wide(wide_name(&denied).as_ptr()).1, Some(vec![0]));
        assert_eq!(
            narrow(CString::new(denied).unwrap().as_ptr()),
            Some(vec![0])
        );
        assert_eq!(wide(vec![1; PATH_CAP].as_ptr()).1, Some(vec![0]));
        assert_eq!(narrow(vec![1; PATH_CAP].as_ptr()), Some(vec![0]));
    }

    #[test]
    fn both_create_file_variants_read_only_the_synthetic_temporary_file() {
        let root = &crate::system::game().temporary;
        std::fs::create_dir_all(root).unwrap();
        let path = root.join("virtual-call.bin");
        std::fs::write(&path, b"mounted file").unwrap();
        let name = wide_name("T:/child/../virtual-call.bin");
        let ansi = c"t:/virtual-call.bin";
        let expected = wide_name(path.to_str().unwrap());
        assert_eq!(wide(name.as_ptr()).1.as_ref(), Some(&expected));
        assert_eq!(narrow(ansi.as_ptr()).as_ref(), Some(&expected));
        assert_ne!(
            calls::GetFileAttributesW(name.as_ptr()),
            INVALID_FILE_ATTRIBUTES
        );
        for wide in [false, true] {
            let raw = if wide {
                calls::CreateFileW(
                    name.as_ptr(),
                    GENERIC_READ,
                    FILE_SHARE_READ,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            } else {
                calls::CreateFileA(
                    ansi.as_ptr(),
                    GENERIC_READ,
                    FILE_SHARE_READ,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            assert_ne!(raw, INVALID_HANDLE_VALUE);
            // SAFETY: CreateFile returned a new file handle. File owns it until the end of this iteration.
            let mut file = unsafe { std::fs::File::from_raw_handle(raw) };
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, b"mounted file");
        }
        std::fs::remove_file(path).unwrap();
    }
}
