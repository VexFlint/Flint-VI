// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Private one-shot handoff for a native game restart.
//! One page-file backed mapping per game process. Each supervisor reads after
//! the game exits with EXIT. A crash, partial request or stale mapping must
//! never launch a game. No executable, environment or working directory is
//! accepted over this channel.

pub const KEY: &str = "VODKA_NATIVE_RESTART";
pub const EXIT: u32 = 0x564f_4401;

// Allow up to three UTF-8 bytes for each Windows command-line code unit.
// Store a length plus one so a zeroed mapping differs from empty arguments.
#[cfg(any(windows, test))]
const CAPACITY: usize = 32767 * 3;
#[cfg(any(windows, test))]
const SIZE: usize = 4 + CAPACITY;

#[cfg(any(windows, test))]
fn encode(args: &str) -> std::io::Result<Vec<u8>> {
    if args.len() > CAPACITY || args.contains('\0') || args.encode_utf16().count() > 32767 {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut data = vec![0; SIZE];
    data[..4].copy_from_slice(&(args.len() as u32 + 1).to_le_bytes());
    data[4..4 + args.len()].copy_from_slice(args.as_bytes());
    Ok(data)
}

#[cfg(any(windows, test))]
fn decode(data: &[u8]) -> std::io::Result<String> {
    let bad = std::io::ErrorKind::InvalidData;
    let length = u32::from_le_bytes(data.get(..4).ok_or(bad)?.try_into().unwrap());
    let count = length.checked_sub(1).ok_or(bad)? as usize;
    let bytes = data[4..].get(..count).ok_or(bad)?;
    let args = std::str::from_utf8(bytes).map_err(|_| bad)?;
    if args.contains('\0') || args.encode_utf16().count() > 32767 {
        return Err(bad.into());
    }
    Ok(args.to_owned())
}

/// Start the replacement only after the old game's handles have closed.
/// The collector and the launcher each supervise their direct child.
pub fn supervise(
    mut command: impl FnMut(Option<&str>) -> std::process::Command,
    mut run: impl FnMut(std::process::Command) -> std::io::Result<std::process::ExitStatus>,
) -> std::io::Result<std::process::ExitStatus> {
    #[cfg(not(windows))]
    return run(command(None));

    #[cfg(windows)]
    {
        let mut cmd = command(None);
        loop {
            let request = channel::Request::attach(&mut cmd)?;
            let status = run(cmd)?;
            if status.code() != Some(EXIT as i32) {
                return Ok(status);
            }
            cmd = command(Some(&request.read()?));
        }
    }
}

#[cfg(windows)]
pub use channel::send;

#[cfg(windows)]
mod channel {
    use super::*;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::{
        ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MapViewOfFile, OpenFileMappingW,
        PAGE_READWRITE, UnmapViewOfFile,
    };
    use windows::core::{GUID, HSTRING};

    fn name(id: &str) -> io::Result<HSTRING> {
        if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(HSTRING::from(format!(r"Local\VodkaRestart-{id}")))
    }

    pub struct Request(OwnedHandle);

    impl Request {
        pub fn attach(cmd: &mut std::process::Command) -> io::Result<Self> {
            let id = format!("{:032x}", GUID::new()?.to_u128());
            let name = name(&id)?;
            // SAFETY: the name is live and the returned mapping is owned here.
            let handle = unsafe {
                let raw = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    0,
                    SIZE as u32,
                    &name,
                )?;
                let existing = GetLastError() == ERROR_ALREADY_EXISTS;
                let owned = OwnedHandle::from_raw_handle(raw.0);
                if existing {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                owned
            };
            cmd.env(KEY, id);
            Ok(Self(handle))
        }

        pub fn read(self) -> io::Result<String> {
            let mut data = vec![0u8; SIZE];
            // SAFETY: map exactly SIZE bytes and take a bounded local copy before parsing.
            unsafe {
                let view = MapViewOfFile(HANDLE(self.0.as_raw_handle()), FILE_MAP_READ, 0, 0, SIZE);
                if view.Value.is_null() {
                    return Err(io::Error::last_os_error());
                }
                std::ptr::copy_nonoverlapping(view.Value.cast::<u8>(), data.as_mut_ptr(), SIZE);
                UnmapViewOfFile(view)?;
            }
            decode(&data)
        }
    }

    pub fn send(id: &str, arguments: &str) -> io::Result<()> {
        let name = name(id)?;
        let data = encode(arguments)?;
        // SAFETY: the mapping has to cover the whole bounded record. The
        // sender owns its handle and unmaps before reporting success.
        unsafe {
            let raw = OpenFileMappingW(FILE_MAP_WRITE.0, false, &name)?;
            let handle = OwnedHandle::from_raw_handle(raw.0);
            let view = MapViewOfFile(HANDLE(handle.as_raw_handle()), FILE_MAP_WRITE, 0, 0, SIZE);
            if view.Value.is_null() {
                return Err(io::Error::last_os_error());
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), view.Value.cast::<u8>(), SIZE);
            UnmapViewOfFile(view)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_preserves_raw_arguments() {
        for args in [
            "",
            r#"-name "été 雪" -flag "with spaces" \\x"#,
            &"雪".repeat(32767),
        ] {
            assert_eq!(decode(&encode(args).unwrap()).unwrap(), args);
        }
        assert!(encode(&"a".repeat(32768)).is_err());
        assert!(encode("a\0b").is_err());
    }

    #[test]
    fn reject_unwritten_truncated_and_invalid_requests() {
        for data in [
            &[0; SIZE][..],
            &[0; 3],
            &[3, 0, 0, 0, 1],
            &[2, 0, 0, 0, 0],
            &[2, 0, 0, 0, 255],
            &[255; 4],
        ] {
            assert!(decode(data).is_err());
        }
    }
}
