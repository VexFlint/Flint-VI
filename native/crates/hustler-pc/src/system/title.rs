// VODKA Continued, 2026-12-29. Advertise the shared accessibility and silent speech service.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! What the game asks about itself, the machine and what comes with it ("The game and its machine" in docs/PC_SYSTEM.md): a PC with all of the game on
//! its disk and no network.
use std::ffi::{c_char, c_void};

use windows::core::HRESULT;

use super::imports::Ours;
use super::services::storage::{self, SpaceInfo as Room};
use super::services::display;
use super::services::xstore;
use super::tasks::Block;
use super::{game, put, put_text, text};

// ---- The game ----------------------------------------------------------------------------------------------------------------------------

/// Whether a part of the system is there at all, by the console's numbers.
pub(super) extern "system" fn has(part: u32) -> bool {
    const ACCESSIBILITY: u32 = 0;
    const CAPTURE: u32 = 1;
    const TASKS: u32 = 2;
    const PROVIDERS: u32 = 3;
    const DISPLAY: u32 = 4;
    const GAME: u32 = 5;
    const INVITES: u32 = 6;
    const SAVES: u32 = 7;
    const GAME_UI: u32 = 8;
    const LAUNCHER: u32 = 9;
    const NETWORK: u32 = 10;
    const PACKAGE: u32 = 11;
    const STORAGE: u32 = 12;
    const SPEECH: u32 = 13;
    const STORE: u32 = 14;
    const MACHINE: u32 = 15;
    const QUEUES: u32 = 16;
    const PLAYER: u32 = 18;
    const ERROR_REPORT: u32 = 19;
    const EVENTS: u32 = 20;
    [ACCESSIBILITY, CAPTURE, TASKS, PROVIDERS, DISPLAY, GAME, INVITES, SAVES, GAME_UI, LAUNCHER, NETWORK, PACKAGE, STORAGE, SPEECH, STORE, MACHINE, QUEUES, PLAYER, ERROR_REPORT, EVENTS]
        .contains(&part)
}

pub(super) extern "system" fn id(out: *mut u32) -> HRESULT {
    put(out, game().id)
}

/// The game begins anew with other arguments: this program ends.
pub(super) extern "system" fn begin_anew(exe: *const c_char, arguments: *const c_char, _player: usize) -> ! {
    let (exe, arguments) = (text(exe).unwrap_or_default(), text(arguments).unwrap_or_default());
    tracing::info!("the game begins anew: {exe} {arguments}");
    super::ending::anew(&exe, &arguments);
    loop {
        std::thread::park();
    }
}

// ---- The machine -------------------------------------------------------------------------------------------------------------------------

/// (The game looks at these and tells its services, of which there are none here. They are nobody's.)
pub(super) extern "system" fn machine_id(size: usize, buffer: *mut u8, used: *mut usize) -> HRESULT {
    put_text("00000000000000000000000000000000000001", size, buffer, used)
}
pub(super) extern "system" fn device_id(size: usize, buffer: *mut u8, used: *mut usize) -> HRESULT {
    put_text("VkljdG9yeSBvZmZsaW5lIGRldmljZSBpZGVudGl0eSE=", size, buffer, used)
}
/// Not a developer's machine.
pub(super) extern "system" fn sandbox(size: usize, buffer: *mut u8, used: *mut usize) -> HRESULT {
    put_text("RETAIL", size, buffer, used)
}

/// The system and the machine by name; the game picks its settings by the latter.
#[repr(C)]
pub(super) struct Machine {
    system: [u16; 4],
    beneath: [u16; 4],
    family: [u8; 64],
    model: [u8; 64],
}

pub(super) extern "system" fn machine(out: *mut Machine) -> *mut Machine {
    let named = |name: &str| {
        let mut out = [0; 64];
        out[..name.len()].copy_from_slice(name.as_bytes());
        out
    };
    let system = [10, 0, 22000, 0];
    let machine = Machine { system, beneath: system, family: named("Xbox"), model: named(game().model) };
    let _ = put(out, machine);
    out
}

/// Both preferences ask for HDR. Windows already chose the refresh rate and colour space together.
pub(super) extern "system" fn high_range(wish: u32, out: *mut [f32; 3]) -> u32 {
    display::try_enable_hdr(&display::HDR_OBJECT, wish, out.cast())
}

#[test]
fn hdr_preferences_and_optional_luminance() {
    let info = [0.001, 800.0, 350.0];
    for wish in [0, 1] {
        let mut out = [0.0; 3];
        assert_eq!(display::hdr_result(wish, &mut out, Ok(Some(info))), 1);
        assert_eq!(display::hdr_result(wish, std::ptr::null_mut(), Ok(Some(info))), 1);
        assert_eq!(display::hdr_result(wish, &mut out, Ok(None)), 2);
        assert_eq!(display::hdr_result(wish, &mut out, Err(())), 0);
        assert_eq!(out, info);
    }
    assert_eq!(high_range(2, std::ptr::null_mut()), 0);
}

pub(super) extern "system" fn stay_on(out: *mut usize) -> HRESULT {
    HRESULT(display::acquire_deferral(&display::SHELL_OBJECT, out.cast()))
}
pub(super) extern "system" fn release_display(handle: usize) {
    display::close_deferral(&display::SHELL_OBJECT, handle as *mut _)
}

pub(super) extern "system" fn nothing(_: usize) {}

/// Which kind of console the engine takes this for: 6 is a Series S, 7 a Series X. (It lays its memory out by that, and picks its settings.)
pub(super) extern "system" fn kind() -> u32 {
    const SMALL: u32 = 6;
    const LARGE: u32 = 7;
    if game().model.ends_with('S') { SMALL } else { LARGE }
}

pub(super) use super::identity::language;

pub(super) fn imports() -> Vec<Ours> {
    vec![("api-ms-win-core-localization-l1-2-0.dll", "GetUserDefaultLocaleName", language as *const () as usize)]
}

// ---- The disk ----------------------------------------------------------------------------------------------------------------------------

pub(super) extern "system" fn folder(size: usize, buffer: *mut u8, used: *mut usize) -> HRESULT {
    HRESULT(storage::path(&storage::OBJECT, size, buffer, used))
}

pub(super) extern "system" fn room(out: *mut Room) -> HRESULT {
    HRESULT(storage::space_info(&storage::OBJECT, out))
}

// ---- The network -------------------------------------------------------------------------------------------------------------------------

/// Bytes 12 to 15: it is known, near its limit, over it, abroad.
#[repr(C)]
#[derive(Debug, PartialEq)]
pub(super) struct Network {
    reach: u32,
    cost: u32,
    kind: u32,
    known: bool,
    limits: [bool; 3],
}

/// There is none. (Asked some three hundred times a second.)
pub(super) extern "system" fn network(out: *mut Network) -> HRESULT {
    const NONE: u32 = 1;
    put(out, Network { reach: NONE, cost: 0, kind: 0, known: true, limits: [false; 3] })
}

// ---- What comes with the game ------------------------------------------------------------------------------------------------------------

use super::services::xpackage::{self, Progress};

pub(super) extern "system" fn package(size: usize, buffer: *mut u8) -> HRESULT {
    HRESULT(xpackage::current_identifier(&xpackage::OBJECT, size, buffer))
}
pub(super) extern "system" fn is_package() -> bool {
    xpackage::is_packaged(&xpackage::OBJECT)
}
pub(super) extern "system" fn watch_package(
    name: *const c_char,
    parts: u32,
    part: *const c_void,
    every: u32,
    queue: usize,
    out: *mut usize,
) -> HRESULT {
    HRESULT(xpackage::create_monitor(&xpackage::OBJECT, name, parts, part, every, queue as *const _, out.cast()))
}
pub(super) extern "system" fn when_progress(watch: usize, context: usize, tell: usize, out: *mut u64) -> HRESULT {
    HRESULT(xpackage::register_progress(&xpackage::OBJECT, watch as *const _, context as *mut _, tell as *const _, out))
}
pub(super) extern "system" fn progress(watch: usize, out: *mut Progress) {
    xpackage::progress(&xpackage::OBJECT, watch as *const _, out)
}
pub(super) extern "system" fn parts_there(name: *const c_char, parts: u32, part: *const c_void, out: *mut u32) -> HRESULT {
    HRESULT(xpackage::find_availability(&xpackage::OBJECT, name, parts, part, out))
}
pub(super) extern "system" fn each_package(kind: u32, scope: u32, context: usize, tell: usize) -> HRESULT {
    HRESULT(xpackage::enumerate(&xpackage::OBJECT, kind, scope, context as *mut _, tell as *const _))
}

// ---- The store ---------------------------------------------------------------------------------------------------------------------------

pub(super) extern "system" fn store(player: usize, out: *mut usize) -> HRESULT {
    HRESULT(xstore::create_context(&xstore::OBJECT, player as *const _, out.cast()))
}

pub(super) extern "system" fn licence_async(store: usize, product: *const c_char, block: *mut Block) -> HRESULT {
    HRESULT(xstore::license_for_durables_async(&xstore::OBJECT, store as *const _, product, block))
}
pub(super) extern "system" fn licence(block: *mut Block, out: *mut usize) -> HRESULT {
    HRESULT(xstore::license_result(&xstore::OBJECT, block, out.cast()))
}
pub(super) extern "system" fn is_owned(licence: usize) -> bool {
    xstore::is_license_valid(&xstore::OBJECT, licence as *const _)
}
pub(super) extern "system" fn when_lost(licence: usize, queue: usize, context: usize, tell: usize, out: *mut u64) -> HRESULT {
    HRESULT(xstore::register(&xstore::OBJECT, licence as *const _, queue as *const _, context as *mut _, tell as *const _, out))
}
pub(super) extern "system" fn no_longer(licence: usize, registration: u64, wait: bool) -> bool {
    xstore::unregister(&xstore::OBJECT, licence as *const _, registration, wait)
}

#[cfg(test)]
mod tests {
    use super::super::tasks::tests::block;
    use super::*;
    use std::ffi::CStr;
    use windows::Win32::Foundation::S_OK;

    #[test]
    fn the_game_hears_what_it_is_and_where() {
        let mut number = 0;
        assert_eq!((id(&mut number), number), (S_OK, 0x1234_ABCD));
        let mut room = [0xFF_u8; 0x100];
        let said = |room: &[u8]| CStr::from_bytes_until_nul(room).unwrap().to_str().unwrap().to_owned();
        assert_eq!((package(0x21, room.as_mut_ptr()), said(&room)), (S_OK, "1234ABCD".into()));
        assert!(package(8, room.as_mut_ptr()).is_err());
        assert_eq!(folder(room.len(), room.as_mut_ptr(), std::ptr::null_mut()), S_OK);
        assert_eq!(said(&room), r"Z:\");
        assert_eq!(size_of::<Machine>(), 0x90);
        let mut made = Machine { system: [0; 4], beneath: [0; 4], family: [1; 64], model: [1; 64] };
        let at = &raw mut made;
        assert_eq!(machine(at), at);
        assert_eq!((said(&made.family), said(&made.model), made.system), ("Xbox".into(), "A PC".into(), [10, 0, 22000, 0]));
        assert!(has(10) && has(1) && has(9) && !has(17));
    }

    #[test]
    fn all_of_it_is_there_and_nothing_else_is() {
        let ours = c"1234ABCD".as_ptr();
        let (mut handle, mut state) = (0, 9);
        assert_eq!(watch_package(ours, 0, std::ptr::null(), 100, 0, &mut handle), S_OK);
        assert_eq!(watch_package(c"other".as_ptr(), 0, std::ptr::null(), 100, 0, &mut handle), HRESULT(xpackage::NO_PACKAGE));
        assert_eq!((parts_there(ours, 0, std::ptr::null(), &mut state), state), (S_OK, 0));
        assert_eq!((size_of::<Progress>(), size_of::<Network>(), size_of::<Room>()), (32, 16, 32));
        let mut net = Network { reach: 9, cost: 9, kind: 9, known: false, limits: [true; 3] };
        assert_eq!(network(&mut net), S_OK);
        assert_eq!(net, Network { reach: 1, cost: 0, kind: 0, known: true, limits: [false; 3] });
    }

    #[test]
    fn owned_is_what_the_player_says_they_own() {
        let mut context = 0;
        assert_eq!(store(0, &mut context), S_OK);
        let one = block(std::ptr::null(), std::ptr::null_mut(), None);
        for (product, owned) in [(c"9abc", true), (c"9ABC", true), (c"9ABCD", false), (c"", false)] {
            let mut licence_of = 0;
            assert_eq!(licence_async(context, product.as_ptr(), one), S_OK);
            assert_eq!(licence(one, &mut licence_of), S_OK);
            assert_eq!(is_owned(licence_of), owned, "{product:?}");
        }
        assert!(!is_owned(0));
        // SAFETY: the test's own block, which has its answer.
        drop(unsafe { Box::from_raw(one) });
    }
}
