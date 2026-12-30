// VODKA Continued, 2026-12-29. Keep media on local drives and share Normal's resolver.
use larp_pe::{ImageInfo, ImportSymbol};
use windows::core::PCWSTR;
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

use super::services::abi::{HRESULT, S_OK};
use super::{files, program};

#[path = "../../../../../crates/larp-hle/src/modules/media/resolver.rs"]
mod resolver;
#[cfg(test)]
pub(super) use resolver::Resolver;
use resolver::{E_POINTER, UNSUPPORTED_SCHEME, percent_decode};

const NAME: &str = "MFCreateSourceResolver";

fn host_factory() -> Option<usize> {
    program::of_windows(
        "mfplat.dll",
        &ImportSymbol::Name {
            hint: 0,
            name: NAME.into(),
        },
    )
}

pub(super) fn factory() -> usize {
    resolver::MFCreateSourceResolver as *const () as usize
}

pub(super) fn places(info: &ImageInfo) -> impl Iterator<Item = (u32, usize)> + '_ {
    info.imports
        .iter()
        .filter(|library| {
            let name = library.dll.rsplit(['\\', '/']).next().unwrap_or_default();
            name.eq_ignore_ascii_case("mfplat.dll") || name.eq_ignore_ascii_case("mfplat")
        })
        .flat_map(|library| &library.entries)
        .filter_map(|entry| match &entry.symbol {
            ImportSymbol::Name { name, .. } if name == NAME => {
                Some((entry.iat_slot_rva, factory()))
            }
            _ => None,
        })
}

/// Decode only file URLs. A plain filename containing percent signs is already a path.
fn file_name(url: &str) -> Option<String> {
    if !url
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
    {
        return Some(url.to_owned());
    }
    let rest = &url[5..];
    let path = if let Some(rest) = rest.strip_prefix("//") {
        let (host, path) = rest.split_once('/')?;
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return None;
        }
        path
    } else {
        rest.strip_prefix('/').unwrap_or(rest)
    };
    Some(percent_decode(path))
}

fn local(url: &str, local_drive: impl FnOnce(u16) -> bool) -> Option<Vec<u16>> {
    on_drives(files::drives(), url, local_drive)
}

fn on_drives(
    drives: &[files::Drive],
    url: &str,
    local_drive: impl FnOnce(u16) -> bool,
) -> Option<Vec<u16>> {
    let path = file_name(url)?.replace('/', "\\");
    let bare = match path.strip_prefix(r"\\?\") {
        Some(drive)
            if matches!(
                drive.as_bytes(),
                [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..]
            ) =>
        {
            drive
        }
        Some(_) => return None,
        None => &path,
    };
    if bare.is_empty() || bare.starts_with('\\') || bare.chars().any(char::is_control) {
        return None;
    }
    // Keep relative media in the title folder. Never pass a scheme or authority to the host.
    let path = match bare.split_once(':') {
        Some((drive, tail)) if !tail.contains(':') => {
            let drive = match drive {
                alias if alias.eq_ignore_ascii_case("xg") => "g",
                alias if alias.eq_ignore_ascii_case("xd") => "d",
                _ if drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic() => drive,
                _ => return None,
            };
            format!(r"{drive}:\{}", tail.trim_start_matches('\\'))
        }
        Some(_) => return None,
        None => bare.to_owned(),
    };
    let mut mapped = files::media_path(drives, &path);
    // Check again after translation. A mount itself could point to a network share or mapped network drive.
    let actual = String::from_utf16(&mapped).ok()?;
    let bare = actual.strip_prefix(r"\\?\").unwrap_or(&actual);
    let [letter, b':', b'\\' | b'/', ..] = bare.as_bytes() else {
        return None;
    };
    if !letter.is_ascii_alphabetic() || !local_drive(u16::from(*letter)) {
        return None;
    }
    mapped.push(0);
    Some(mapped)
}

fn local_drive(letter: u16) -> bool {
    let root = [letter, b':' as u16, b'\\' as u16, 0];
    // SAFETY: a NUL-terminated drive root. Allow removable, fixed, optical and RAM drives.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}

fn checked(url: *const u16) -> Result<Vec<u16>, HRESULT> {
    if url.is_null() {
        return Err(E_POINTER);
    }
    // SAFETY: a non-null source URL from the title is a NUL-terminated wide string.
    let text = unsafe { PCWSTR(url).to_string() }.map_err(|_| UNSUPPORTED_SCHEME)?;
    local(&text, local_drive).ok_or(UNSUPPORTED_SCHEME)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;

    fn expected(folder: &std::path::Path, name: &str) -> Vec<u16> {
        folder
            .join(name)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect()
    }

    #[test]
    fn media_uses_the_engines_game_temporary_and_storage_mounts() {
        let game = super::super::game();
        let clip = expected(&game.folder, r"video\clip a.mp4");
        for path in [
            r"G:\video\clip a.mp4",
            r"\\?\G:\video\clip a.mp4",
            "xG:/video/clip a.mp4",
            "video/clip a.mp4",
            "FILE:///g:/video/clip%20a.mp4",
            "file://LOCALHOST/G:/video/clip%20a.mp4",
            "file:/g:/video/clip%20a.mp4",
        ] {
            assert_eq!(local(path, |_| true).as_ref(), Some(&clip), "{path}");
        }
        assert_eq!(
            local("file:t:/%e2%82%ac.mp4", |_| true),
            Some(expected(&game.temporary, "€.mp4"))
        );
        assert_eq!(
            local("file:///G:/cache/%2e%2e/clip.mp4", |_| true),
            Some(expected(&game.folder, "clip.mp4"))
        );
        for source in [
            "../outside.mp4",
            "file:///G:/%2e%2e/outside.mp4",
            "T:/../clip.mp4",
        ] {
            assert_eq!(local(source, |_| true), None);
        }
        let drive = files::mount(&game.storage).unwrap();
        assert_eq!(
            local(&format!("{drive}:/video/../clip.mp4"), |_| true),
            Some(expected(&game.storage, "clip.mp4"))
        );
        assert_eq!(local(&format!("{drive}:/../outside.mp4"), |_| true), None);
    }

    #[test]
    fn relative_names_stay_under_the_title_folder_on_a_real_game_drive() {
        let folder = std::path::Path::new(r"G:\Games\Title");
        let drives = [files::Drive::new(b'g', folder)];
        let resolve = |url| on_drives(&drives, url, |_| true);
        assert_eq!(
            resolve("Games/Title/clip.mp4"),
            Some(expected(folder, r"Games\Title\clip.mp4"))
        );
        assert_eq!(
            resolve("Games/Title/../clip.mp4"),
            Some(expected(folder, r"Games\clip.mp4"))
        );
        assert_eq!(
            resolve("g:/games/title/clip.mp4"),
            Some(expected(folder, "clip.mp4"))
        );
        assert_eq!(
            resolve("G:/Games/Title/dir/../clip.mp4"),
            Some(expected(folder, "clip.mp4"))
        );
        assert_eq!(resolve("G:/Games/Title/../clip.mp4"), None);
        assert_eq!(resolve("file:///G:/Games/Title/%2e%2e/clip.mp4"), None);
        assert_eq!(
            resolve("G:/Games/TitleTwo/clip.mp4"),
            Some(expected(folder, r"Games\TitleTwo\clip.mp4"))
        );
    }

    #[test]
    fn a_verbatim_media_mount_round_trips_without_repeating_the_folder() {
        let name = format!(
            r"\\?\G:\Games\{}\Title",
            "long\\".repeat(60).trim_end_matches('\\')
        );
        let folder = std::path::Path::new(&name);
        let drives = [files::Drive::new(b'g', folder)];
        let resolve = |url: &str| on_drives(&drives, url, |_| true);
        let clip = expected(folder, "clip.mp4");
        let translated = resolve("g:/clip.mp4").unwrap();
        assert_eq!(translated, clip);
        let path = String::from_utf16(&translated[..translated.len() - 1]).unwrap();
        assert_eq!(resolve(&path), Some(clip.clone()));
        assert_eq!(resolve(&path[4..]), Some(clip));
        assert_eq!(resolve(&format!(r"{name}\..\outside.mp4")), None);
    }

    #[test]
    fn only_file_urls_decode_escapes_and_require_two_hex_digits() {
        let folder = &super::super::game().folder;
        for name in ["a%+4b", "a%-1b", "100%", "a%zzb", "a%a"] {
            assert_eq!(
                local(&format!("file:///G:/{name}"), |_| true),
                Some(expected(folder, name))
            );
        }
        assert_eq!(local("g:/a%20b", |_| true), Some(expected(folder, "a%20b")));
        assert_eq!(
            local("file:///g:/a%2520b", |_| true),
            Some(expected(folder, "a%20b"))
        );
    }

    #[test]
    fn reject_remote_and_ambiguous_sources_before_opening_anything() {
        for source in [
            "",
            "http://test.invalid/clip",
            "rtsp:clip",
            "file://test.invalid/G:/clip",
            "file:////test.invalid/share",
            r"file:\\test.invalid\share",
            r"\\test.invalid\share",
            r"\\?\UNC\test.invalid\share",
            "//test.invalid/share",
            r"\/test.invalid\share",
            "file:///%5C%5Ctest.invalid/share",
            "file:///G:/clip%00tail",
            "file:///https%3A//test.invalid",
            "g:/file:stream",
            "file://localhost",
            " file:http://test.invalid",
            "data:video/mp4,",
        ] {
            assert!(local(source, |_| true).is_none(), "{source}");
        }
        assert_eq!(local("g:/clip.mp4", |_| false), None);
        assert_eq!(local("file:///Q:/clip.mp4", |_| false), None);
        assert_eq!(checked(std::ptr::null()), Err(E_POINTER));
        assert_eq!(checked([0xd800, 0].as_ptr()), Err(UNSUPPORTED_SCHEME));
    }
}
