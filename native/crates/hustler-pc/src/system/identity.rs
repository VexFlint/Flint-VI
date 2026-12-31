// VODKA Continued, 2026-12-29. Keep the title's original name when the launcher runs its PC copy.
use std::ffi::{CStr, c_char};
use std::sync::OnceLock;

use windows::core::PCWSTR;
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HMODULE, SetLastError};
use windows_sys::Win32::System::LibraryLoader as host;

use super::{base, game, movies};
use crate::title::PROGRAM;

#[path = "../../../../../crates/larp-hle/src/modules/kernel/identity.rs"]
mod shared;

fn images() -> impl Iterator<Item = (&'static str, usize)> {
    std::iter::once((PROGRAM, base())).chain(movies::libraries().iter().map(|(name, image)| (name.as_str(), image.base())))
}

fn find(path: &str, images: impl Iterator<Item = (&'static str, usize)>) -> Option<HMODULE> {
    let file = path.rsplit(['\\', '/']).next()?;
    images.filter(|(_, at)| *at != 0).find_map(|(name, at)| {
        let matches = name.eq_ignore_ascii_case(file)
            || !file.contains('.') && name.strip_suffix(".dll").is_some_and(|stem| stem.eq_ignore_ascii_case(file));
        matches.then_some(at as HMODULE)
    })
}

pub(super) fn named(path: &str) -> Option<HMODULE> {
    find(path, images())
}

pub(super) fn mapped(module: HMODULE) -> bool {
    !module.is_null() && images().any(|(_, at)| at == module as usize)
}

fn original(module: HMODULE) -> Option<String> {
    let name = if module.is_null() {
        PROGRAM
    } else {
        images().find(|(_, at)| *at == module as usize)?.0
    };
    Some(game().folder.join(name).to_string_lossy().into_owned())
}

fn pseudo(module: HMODULE) -> bool {
    if module != super::runtime::module() {
        return false;
    }
    // SAFETY: this thread's last error. The offline runtime has no host module.
    unsafe { SetLastError(windows_sys::Win32::Foundation::ERROR_MOD_NOT_FOUND) };
    true
}

pub(super) extern "system" fn file_a(module: HMODULE, out: *mut u8, size: u32) -> u32 {
    if pseudo(module) {
        return 0;
    }
    // SAFETY: the caller supplies room for size bytes. Unknown images belong to Windows.
    unsafe {
        match original(module) {
            Some(path) => shared::copy_truncated(path.as_bytes(), out, size),
            None => host::GetModuleFileNameA(module, out, size),
        }
    }
}

pub(super) extern "system" fn file_w(module: HMODULE, out: *mut u16, size: u32) -> u32 {
    if pseudo(module) {
        return 0;
    }
    // SAFETY: as above, in UTF-16 units.
    unsafe {
        match original(module) {
            Some(path) => shared::copy_truncated(&path.encode_utf16().collect::<Vec<_>>(), out, size),
            None => host::GetModuleFileNameW(module, out, size),
        }
    }
}

pub(super) extern "system" fn disable_calls(module: HMODULE) -> i32 {
    if pseudo(module) {
        return 0;
    }
    if let Some(done) = larp_loader::disable_thread_calls(module as usize) {
        return i32::from(done);
    }
    // SAFETY: forward the caller's module to its loader.
    unsafe { host::DisableThreadLibraryCalls(module) }
}

pub(super) fn benchmark() -> bool {
    std::env::var_os("VODKA_NATIVE_BENCHMARK").as_deref() == Some(std::ffi::OsStr::new("1"))
}

// VIrage supplies its port command even to a prepared Native executable.
// Only the title arguments after the separator belong to the game.
fn title_arguments(args: &[String], benchmark: bool) -> &[String] {
    if benchmark && matches!(args, [run, _, execute, ..] if run == "run" && execute == "--execute") {
        return args.iter().position(|arg| arg == "--").map_or(&[], |i| &args[i + 1..]);
    }
    args
}

fn arguments() -> &'static shared::TitleArgs {
    static ARGS: OnceLock<shared::TitleArgs> = OnceLock::new();
    ARGS.get_or_init(|| {
        // Both launchers pass the game arguments directly, including a restart's replacements.
        let args: Vec<_> = std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect();
        shared::TitleArgs::new(&game().folder.join(PROGRAM), title_arguments(&args, benchmark()))
    })
}

pub(super) extern "C" fn argc() -> *mut i32 {
    arguments().argc as *mut i32
}

pub(super) extern "C" fn argv() -> *mut *mut *mut c_char {
    arguments().argv as *mut *mut *mut c_char
}

pub(crate) extern "system" fn language(out: *mut u16, room: i32) -> i32 {
    static WISH: OnceLock<Option<String>> = OnceLock::new();
    let wish = WISH.get_or_init(|| shared::parse_game_language(std::env::var("LARP_GAME_LANGUAGE").ok().as_deref()));
    if let Some(locale) = wish {
        let n = shared::write_locale_wide(locale, out, room);
        if n == 0 {
            // SAFETY: the thread's own last error.
            unsafe { SetLastError(ERROR_INSUFFICIENT_BUFFER) };
        }
        n
    } else {
        // SAFETY: the caller's output and capacity.
        unsafe { windows_sys::Win32::Globalization::GetUserDefaultLocaleName(out, room) }
    }
}

pub(super) extern "system" fn said(line: *const c_char) {
    if !line.is_null() {
        // SAFETY: a non-null debug message is NUL-terminated.
        shared::log_title_output(&unsafe { CStr::from_ptr(line) }.to_string_lossy());
    }
}

pub(super) extern "system" fn said_w(line: *const u16) {
    if !line.is_null() {
        let message = PCWSTR(line);
        // SAFETY: a non-null debug message is NUL-terminated UTF-16.
        shared::log_title_output(&String::from_utf16_lossy(unsafe { message.as_wide() }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{ERROR_MOD_NOT_FOUND, GetLastError};

    #[test]
    fn native_benchmark_drops_the_runner_prefix_only_for_its_own_launch() {
        let args = ["run", "game.exe", "--execute", "--", "-skipToIIS"].map(String::from);
        assert_eq!(title_arguments(&args, true), &args[4..]);
        assert!(title_arguments(&args[..3], true).is_empty());
        assert_eq!(title_arguments(&args, false), &args);
        assert_eq!(title_arguments(&args[4..], true), &args[4..]);
    }

    #[test]
    fn title_images_use_the_original_filename_only() {
        let images = || [(PROGRAM, 1), ("bink2scarlett.dll", 2)].into_iter();
        assert_eq!(find(&format!("dir/{}", PROGRAM.to_uppercase()), images()), Some(1 as HMODULE));
        assert_eq!(find(r"dir\Bink2Scarlett", images()), Some(2 as HMODULE));
        assert_eq!(find("bink2scarlett.dll", images()), Some(2 as HMODULE));
        for miss in ["", "other.dll", "bink2scarlett.dll.bak", "larp.exe", "bink2scarlett.exe"] {
            assert_eq!(find(miss, images()), None);
        }
        let path = game().folder.join(PROGRAM).to_string_lossy().into_owned();
        let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
        let mut dst = vec![0xAAAA; wide.len() + 1];
        assert_eq!(file_w(null_mut(), dst.as_mut_ptr(), 3), 3);
        // SAFETY: this thread's last error.
        assert_eq!(unsafe { GetLastError() }, ERROR_INSUFFICIENT_BUFFER);
        assert_eq!(&dst[..4], &[wide[0], wide[1], 0, 0xAAAA]);
        assert_eq!(file_w(null_mut(), dst.as_mut_ptr(), wide.len() as u32), wide.len() as u32 - 1);
        assert_eq!(dst[..wide.len()], wide);
        assert_eq!(dst[wide.len()], 0xAAAA);
        let mut out = vec![1; path.len() + 1];
        assert_eq!(file_a(null_mut(), out.as_mut_ptr(), out.len() as u32) as usize, path.len());
        assert_eq!(&out[..path.len()], path.as_bytes());
        assert_eq!(out[path.len()], 0);
        let local = super::super::runtime::module();
        assert_eq!(file_w(local, dst.as_mut_ptr(), 3), 0);
        // SAFETY: this thread's last error.
        assert_eq!(unsafe { GetLastError() }, ERROR_MOD_NOT_FOUND);
        assert_eq!(disable_calls(local), 0);
    }

    #[test]
    fn debug_output_and_locale_keep_the_title_contract() {
        let message = "first\r\n  details\rnext\n";
        assert_eq!(shared::title_log_lines(message).collect::<Vec<_>>(), ["first", "  details", "next"]);
        said(null());
        said_w(null());
        said(c"synthetic\nsecond".as_ptr());
        let wide: Vec<_> = "synthetic\r\n日本\0".encode_utf16().collect();
        said_w(wide.as_ptr());
        let language = shared::parse_game_language(Some(" pt_BR ")).unwrap();
        assert_eq!(language, "pt-BR");
        let mut out = [0xCC; 7];
        for cap in [-1, 0, 5] {
            assert_eq!(shared::write_locale_wide(&language, out.as_mut_ptr(), cap), 0);
            assert_eq!(out, [0xCC; 7]);
        }
        assert_eq!(shared::write_locale_wide(&language, out.as_mut_ptr(), 6), 6);
        assert_eq!(String::from_utf16_lossy(&out[..6]), "pt-BR\0");
        assert_eq!(out[6], 0xCC);
    }
}
