// VODKA Continued, 2026-12-27. Apply desktop shortcut defaults and report the live menu key.
// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Handle desktop Stop before and during native play.
//! A manual-reset event belongs to one launch, including its interactive collector
//! and any replacement game. Closing the launcher alone does not signal Stop.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::OnceLock;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    EVENT_MODIFY_STATE, INFINITE, OpenEventW, SYNCHRONIZATION_ACCESS_RIGHTS, SYNCHRONIZATION_SYNCHRONIZE,
    SetEvent, WaitForSingleObject,
};
use windows::core::HSTRING;

#[path = "../../../../shortcuts.rs"]
pub(crate) mod shortcuts;

pub(crate) fn keys() -> Option<&'static shortcuts::Channel> {
    static KEYS: OnceLock<Option<shortcuts::Channel>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let id = std::env::var("VODKA_NATIVE_DESKTOP_STOP").ok()?;
        shortcuts::Channel::connect(&id, None).ok()
    })
    .as_ref()
}

fn open(id: &str) -> Option<OwnedHandle> {
    open_with(id, SYNCHRONIZATION_SYNCHRONIZE)
}

fn open_with(id: &str, access: SYNCHRONIZATION_ACCESS_RIGHTS) -> Option<OwnedHandle> {
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let name = HSTRING::from(format!(r"Local\VodkaNativeStop-{id}"));
    // SAFETY: the name lives through OpenEventW. Ownership of the new handle passes to OwnedHandle.
    match unsafe { OpenEventW(access, false, &name) } {
        Ok(handle) => Some(unsafe { OwnedHandle::from_raw_handle(handle.0) }),
        Err(e) => {
            tracing::warn!("desktop Stop unavailable: {e}");
            None
        }
    }
}

// Closing the first-run prompt is a cancellation even when the launcher never sent Stop.
pub(super) fn cancel_preparation() {
    if let Ok(id) = std::env::var("VODKA_NATIVE_DESKTOP_STOP") {
        signal_close(&id);
    }
}

fn signal_close(id: &str) {
    let Some(handle) = open_with(id, EVENT_MODIFY_STATE) else { return };
    // SAFETY: this launch's event stays open until the call returns.
    if let Err(error) = unsafe { SetEvent(HANDLE(handle.as_raw_handle())) } {
        tracing::warn!("cannot report cancelled preparation: {error}");
    }
}

fn event() -> Option<&'static OwnedHandle> {
    static EVENT: OnceLock<Option<OwnedHandle>> = OnceLock::new();
    EVENT.get_or_init(|| open(&std::env::var("VODKA_NATIVE_DESKTOP_STOP").ok()?)).as_ref()
}

fn wait(event: &OwnedHandle, timeout: u32) -> bool {
    // SAFETY: the handle stays open throughout the wait.
    unsafe { WaitForSingleObject(HANDLE(event.as_raw_handle()), timeout) == WAIT_OBJECT_0 }
}

/// Use existing startup waits until normal shutdown is safe.
pub(crate) fn stopped() -> bool {
    event().is_some_and(|event| wait(event, 0))
}

/// Wait without polling on the game thread. A pending request survives a restart.
pub(super) fn watch() {
    let Some(event) = event() else { return };
    let watch = move || {
        if wait(event, INFINITE) {
            crate::system::end("the player stopped the game in the launcher");
        }
    };
    if let Err(e) = std::thread::Builder::new().name("pc-desktop-stop".into()).spawn(watch) {
        tracing::warn!("cannot listen for desktop Stop: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Threading::CreateEventW;
    use windows::core::GUID;

    #[test]
    fn collector_and_replacement_see_the_same_pending_stop() {
        assert!(open("bad").is_none());
        let id = format!("{:032x}", GUID::new().unwrap().to_u128());
        let name = HSTRING::from(format!(r"Local\VodkaNativeStop-{id}"));
        // SAFETY: own the event for the whole test and close it once.
        let owner = unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, &name).unwrap().0) };
        let collector = open(&id).unwrap();
        assert!(!wait(&collector, 0));
        signal_close(&id);
        assert!(wait(&owner, 0));
        assert!(wait(&collector, 0));
        assert!(wait(&open(&id).unwrap(), 0));
        drop(owner);
        assert!(wait(&collector, 0));
    }
}
