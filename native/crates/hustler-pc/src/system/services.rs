// VODKA Continued, 2026-12-29. Route the known accessibility interface to Normal's offline speech service.
//! The game's own small functions for the system's services, replaced one by one ("The services" in docs/PC_SYSTEM.md).
//!
//! A hundred and sixty of them each asked a helper for an object of the console's and called one of its methods. Those the game needs are ours
//! now. The helper also supplies the known offline interfaces. The library for the console's online service, part of
//! the game, is never begun.
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use windows::Win32::Foundation::{E_NOTIMPL, S_OK};
use windows::core::HRESULT;
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;

use super::tasks::{lock, xasync};
use super::{Game, files, game, game as service_title, put, saves, tasks, title, user};
use crate::render::pictures::capture_png;
use title::language as package_language;

#[path = "../../../../../crates/larp-hle/src/modules/xgame_abi.rs"]
pub(super) mod abi;
mod xgameruntime {
    pub(super) use super::abi::*;
    pub(super) use super::super::{registration as token, text};

    pub(super) fn put_string(text: &str, size: usize, buffer: *mut u8, used: *mut usize) -> HRESULT {
        super::super::put_text(text, size, buffer, used).0
    }
}
#[path = "../../../../../crates/larp-hle/src/modules/speech.rs"]
mod speech;
#[path = "../../../../../crates/larp-hle/src/modules/xgameui.rs"]
mod xgameui;
#[path = "../../../../../crates/larp-hle/src/modules/xgame/objects.rs"]
mod xgame;
#[path = "../../../../../crates/larp-hle/src/modules/xsystem/objects.rs"]
mod xsystem;
#[path = "../../../../../crates/larp-hle/src/modules/xnetworking.rs"]
mod xnetworking;
#[path = "../../../../../crates/larp-hle/src/modules/xuser.rs"]
pub(super) mod xuser;
#[path = "../../../../../crates/larp-hle/src/modules/storage.rs"]
pub(super) mod storage;
#[path = "../../../../../crates/larp-hle/src/modules/xpackage.rs"]
pub(super) mod xpackage;
#[path = "../../../../../crates/larp-hle/src/modules/xstore.rs"]
pub(super) mod xstore;
#[path = "../../../../../crates/larp-hle/src/modules/display.rs"]
pub(super) mod display;
#[path = "save_service.rs"]
mod xgamesave;
use xgameruntime::{Guid, Interface, Object};

const AREAS: &[&[Interface]] = &[
    speech::INTERFACES, xgameui::INTERFACES, xgame::INTERFACES, xsystem::INTERFACES, xnetworking::INTERFACES, xuser::INTERFACES,
    storage::INTERFACES, xpackage::INTERFACES, xstore::INTERFACES, display::INTERFACES, xasync::INTERFACES, xgamesave::INTERFACES,
];

fn display_info(preference: u32) -> Result<Option<[f32; 3]>, ()> {
    if preference > 1 {
        return Err(());
    }
    crate::render::hdr::title_info()
}

fn package_folder() -> Option<std::path::PathBuf> {
    Some(game().folder.clone())
}

fn owned_ids() -> &'static [String] {
    &game().owned
}

// The shared method tables include the object pointer. Keep direct calls
// and interface queries on the same title, launch path and feature list.
extern "system" fn title_id(_: *const Object, out: *mut u32) -> i32 {
    title::id(out).0
}

extern "system" fn launch_new_game(_: *const Object, exe: *const std::ffi::c_char, args: *const std::ffi::c_char, player: *const std::ffi::c_void) {
    title::begin_anew(exe, args, player as usize)
}

extern "system" fn is_feature_available(_: *const Object, feature: u32) -> bool {
    title::has(feature)
}

fn model() -> &'static str {
    game().model
}

/// The ways these functions begin: `mov rax, rsp`, one or two registers kept, room on the stack.
const R30: &[u8] = &[0x48, 0x8B, 0xC4, 0x57, 0x48, 0x83, 0xEC, 0x30];
const R40: &[u8] = &[0x48, 0x8B, 0xC4, 0x57, 0x48, 0x83, 0xEC, 0x40];
const S40: &[u8] = &[0x48, 0x8B, 0xC4, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x40];
const S50: &[u8] = &[0x48, 0x8B, 0xC4, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x50];
const S70: &[u8] = &[0x48, 0x8B, 0xC4, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x70];
const B20: &[u8] = &[0x40, 0x53, 0x48, 0x83, 0xEC, 0x20];
const B30: &[u8] = &[0x40, 0x53, 0x48, 0x83, 0xEC, 0x30];
const D30: &[u8] = &[0x40, 0x57, 0x48, 0x83, 0xEC, 0x30];
const BD0: &[u8] = &[0x40, 0x53, 0x48, 0x81, 0xEC, 0xD0, 0, 0, 0];
const K08: &[u8] = &[0x48, 0x89, 0x5C, 0x24, 0x08];
const K10: &[u8] = &[0x48, 0x89, 0x5C, 0x24, 0x10];
const K20: &[u8] = &[0x48, 0x89, 0x5C, 0x24, 0x20];

/// Where each is in the game's program, how it begins, and what stands in its place.
struct Service {
    rva: usize,
    entry: &'static [u8],
    ours: usize,
}

macro_rules! services {
    ($($rva:literal $entry:ident $ours:path;)+) => {
        fn services() -> Vec<Service> {
            vec![$(Service { rva: $rva, entry: $entry, ours: $ours as *const () as usize },)+]
        }
    };
}

services! {
    // The console's runtime as a whole: its begin and its end, the helper, and the online service's library.
    0x55E_2A70 K08 begun;
    0x55D_CF80 B20 ended;
    0x55D_E048 K08 query_service;
    0x55E_A1B0 K10 not_online;

    0x55D_CAC0 R30 tasks::status;
    0x55D_D794 R40 tasks::create_queue;
    0x55D_D9B0 R40 tasks::next_of_queue;
    0x55D_DA38 B30 tasks::close_queue;
    0x55D_DA98 S40 tasks::end_queue;
    0x55D_DC5C R30 tasks::size;
    0x55D_DCD4 B30 tasks::cancel;
    0x55D_DD30 R30 tasks::run;

    0x55D_CB38 R30 user::again;
    0x55D_CBB0 B30 user::close;
    0x55D_CD58 S40 user::when_changed;
    0x55D_D04C R30 user::id;
    0x55D_D0C4 R30 user::local_id;
    0x55D_E0C8 R30 user::differ;
    0x55D_E140 R30 user::add_async;
    0x55D_E1B8 R30 user::added;
    0x55D_E230 R30 user::by_id;
    0x55D_E2B0 R30 user::by_local_id;
    0x55D_E330 R30 user::is_guest;
    0x55D_E3A8 R30 user::state;
    0x55D_E420 S50 user::name;
    0x55D_E4CC R30 user::age_group;
    0x55D_E548 S50 user::may;
    0x55D_E5F4 S40 user::ask_leave_async;
    0x55D_E690 R30 user::leave;
    0x55D_E6FC S70 user::token_async;
    0x55D_E7DC R30 tasks::size;
    0x55D_E858 S50 user::token;
    0x55D_E904 R30 user::no_longer;

    0x55D_CA58 R30 title::has;
    0x55D_EB88 K20 title::kind;
    0x55D_D264 D30 title::id;
    0x55E_2E38 R40 title::begin_anew;
    0x55D_D13C R40 title::machine_id;
    0x55D_D1D0 R40 title::device_id;
    0x55D_EAF4 R40 title::sandbox;
    0x55D_EA0C BD0 title::machine;
    0x55D_CDFC R30 title::high_range;
    0x55D_EC88 D30 title::stay_on;
    0x55D_ECF8 B30 title::release_display;
    0x55E_09A0 R40 title::folder;
    0x55E_0A34 D30 title::room;
    0x55E_0E30 R30 title::network;
    0x55D_FFC8 R30 title::package;
    0x55E_0044 B30 title::is_package;
    0x55E_00A4 S50 title::watch_package;
    0x55E_0160 B30 title::nothing;
    0x55E_01C0 R30 title::progress;
    0x55E_0230 S40 title::when_progress;
    0x55E_02D0 S40 title::parts_there;
    0x55E_0684 S40 title::each_package;
    0x55E_0FCC R30 title::store;
    0x55E_1050 B30 title::nothing;
    0x55E_2658 R40 title::licence_async;
    0x55E_26E8 R30 title::licence;
    0x55E_15DC R30 title::is_owned;
    0x55E_164C B30 title::nothing;
    0x55E_2510 S50 title::when_lost;
    0x55E_25C0 R40 title::no_longer;

    0x55D_F210 S40 saves::open_async;
    0x55D_F2B0 R30 saves::opened;
    0x55D_F32C B30 saves::close_store;
    0x55D_F394 R30 saves::room_async;
    0x55D_F410 R30 saves::room;
    0x55D_F48C R40 saves::remove_async;
    0x55D_F518 R30 saves::plain_answer;
    0x55D_F588 S40 saves::slot_info;
    0x55D_F62C R40 saves::each_slot;
    0x55D_F6C0 R40 saves::slot;
    0x55D_F754 B30 saves::close_slot;
    0x55D_F7BC S40 saves::each_part;
    0x55D_F864 S50 saves::read_parts;
    0x55D_F918 S40 saves::read_async;
    0x55D_F9BC S40 saves::parts_read;
    0x55D_FA60 R40 saves::update;
    0x55D_FAF4 B30 saves::close_update;
    0x55D_FB5C S40 saves::write_part;
    0x55D_FC04 R30 saves::write_async;
    0x55D_FC84 R30 saves::plain_answer;
}

/// Where the game's program begins, once its services are ours.
static BASE: AtomicUsize = AtomicUsize::new(0);

pub(super) fn installed() -> bool {
    BASE.load(Relaxed) != 0
}

/// The console's library is not looked for: there is nothing to begin.
extern "system" fn begun(_: usize, _: usize) -> HRESULT {
    S_OK
}
extern "system" fn ended() {}

/// (Everything else of the library's says by itself that it was never begun.)
extern "system" fn not_online(_: usize) -> HRESULT {
    E_NOTIMPL
}

/// Only an exact provider and interface pair identifies the method layout.
pub(super) fn service(provider: *const Guid, interface: *const Guid) -> Option<&'static Object> {
    if provider.is_null() || interface.is_null() {
        return None;
    }
    // SAFETY: QueryApiImpl takes two readable GUIDs. They can be embedded in packed data.
    let pair = unsafe { (provider.read_unaligned(), interface.read_unaligned()) };
    let mut interfaces = AREAS.iter().flat_map(|area| area.iter());
    interfaces.find(|(p, i, _)| (*p, *i) == pair).map(|&(_, _, object)| object)
}

extern "system" fn query_service(provider: *const Guid, interface: *const Guid, out: *mut usize) -> HRESULT {
    if let Some(object) = service(provider, interface) {
        if out.is_null() {
            return HRESULT(xgameruntime::NOT_SUPPORTED);
        }
        return put(out, std::ptr::from_ref(object) as usize);
    }
    static SAID: Mutex<BTreeSet<[usize; 2]>> = Mutex::new(BTreeSet::new());
    let mut up = [std::ptr::null_mut(); 2];
    // SAFETY: room for as many as asked for.
    unsafe { RtlCaptureStackBackTrace(1, 2, up.as_mut_ptr(), std::ptr::null_mut()) };
    let who = up.map(|at| (at as usize).wrapping_sub(BASE.load(Relaxed)));
    if lock(&SAID).insert(who) {
        tracing::info!("the game asks for a service there is none of: +{:x}, asked at +{:x}", who[0], who[1]);
    }
    let _ = put(out, 0);
    E_NOTIMPL
}

/// Before any code of the game's runs. An error stops the start: a part of them ours and a part not is no state to run in.
///
/// # Safety
/// `base` is where the game's program is mapped, of the build this table is for.
pub(super) unsafe fn install(base: usize, of: Game) -> Result<(), String> {
    super::GAME.set(of).map_err(|_| "a second game in one process")?;
    let services = services();
    for Service { rva, entry, ours } in &services {
        // SAFETY: a function of the build's, whose beginning is compared first; ours has its signature, and nothing of the game runs yet.
        unsafe { larp_loader::replace(base + rva, entry, *ours) }.map_err(|e| format!("the service at +{rva:x}: {e}"))?;
    }
    BASE.store(base, Relaxed);
    let Game { id, saves, storage, .. } = game();
    tracing::info!("{} services of the system are ours: {id:08X}, saves in {}, files in {}", services.len(), saves.display(), storage.display());
    Ok(())
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod service_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_is_there_once() {
        let services = services();
        let places: BTreeSet<usize> = services.iter().map(|service| service.rva).collect();
        assert_eq!(places.len(), services.len());
        assert!(services.iter().all(|service| service.entry.len() >= 5 && service.ours != 0));
    }

    /// `HUSTLER_TEST_PROGRAM=<the game's exe>`: each begins as the table says, and is a function's beginning.
    #[test]
    #[ignore = "needs the game's program"]
    fn the_table_is_the_programs() {
        let file = std::fs::read(std::env::var_os("HUSTLER_TEST_PROGRAM").expect("HUSTLER_TEST_PROGRAM")).unwrap();
        let info = larp_pe::ImageInfo::parse(&file).unwrap();
        for Service { rva, entry, .. } in services() {
            let section = info.sections.iter().find(|s| (s.rva..s.rva + s.virtual_size).contains(&(rva as u32))).unwrap();
            let at = section.file_offset as usize + rva - section.rva as usize;
            assert_eq!(&file[at..at + entry.len()], entry, "+{rva:x}");
            assert!(matches!(file[at - 1], 0xCC | 0xC3), "+{rva:x} is no beginning");
        }
    }

    #[test]
    fn game_ui_requires_the_exact_interface_and_provider() {
        use windows::core::GUID;
        let provider = GUID::from_u128(0xdfcd4649_4ff8_4043_ba07_35d607df98b0);
        let iid = GUID::from_u128(0xeaf669df_5542_4590_99a3_8dc061f837cc);
        let p = (&raw const provider).cast();
        let i = (&raw const iid).cast();
        let mut out = 0;
        assert_eq!(query_service(p, i, &mut out), S_OK);
        assert_eq!(out, &raw const xgameui::OBJECT as usize);
        assert!(title::has(8));
        let null = std::ptr::null();
        for (provider, interface) in [(null, i), (p, null), (i, p), (p, &speech::INTERFACES[0].1), (&speech::INTERFACES[0].0, i)] {
            out = 1;
            assert_eq!(query_service(provider, interface, &mut out), E_NOTIMPL);
            assert_eq!(out, 0);
        }
        assert_eq!(query_service(p, i, std::ptr::null_mut()), HRESULT(xgameruntime::NOT_SUPPORTED));
    }

    #[test]
    fn game_ui_completes_profile_and_preserves_unicode_for_a_retry() {
        use super::super::tasks::{self, Block};
        use std::ffi::{c_char, c_void};
        use std::ptr::{null, null_mut};
        use xgameruntime::{E_INVALIDARG, E_NOT_SUFFICIENT_BUFFER, Object};

        type This = *const Object;
        type Card = extern "system" fn(This, *mut Block, *const c_void, u64) -> i32;
        type Close = extern "system" fn(This, *mut Block) -> i32;
        type Entry = extern "system" fn(This, *mut Block, *const c_char, *const c_char, *const c_char, u32, u32) -> i32;
        type Size = extern "system" fn(This, *mut Block, *mut u32) -> i32;
        type Read = extern "system" fn(This, *mut Block, u32, *mut c_char, *mut u32) -> i32;

        let this = &raw const xgameui::OBJECT;
        // SAFETY: the 2026 interface's first word points to its static method table.
        let (open, close, ask, size, read): (Card, Close, Entry, Size, Read) = unsafe {
            let table = this.cast::<*const *const ()>().read();
            (std::mem::transmute(*table.add(7)), std::mem::transmute(*table.add(8)),
             std::mem::transmute(*table.add(17)), std::mem::transmute(*table.add(18)), std::mem::transmute(*table.add(19)))
        };
        let block = tasks::tests::block(null(), null_mut(), None);
        assert_eq!(open(this, block, null(), 0), 0);
        assert_eq!(tasks::status(block, false), S_OK);
        assert_eq!(close(this, block), 0);
        // Null requests fail before any dialog can open.
        assert_eq!(ask(this, null_mut(), null(), null(), null(), 0, 0), E_INVALIDARG);
        for (max, input, expected) in [(2, "é🚗xyz", "é🚗"), (0, "abcあ", "abcあ"), (8, "", "")] {
            assert_eq!(xgameui::start_text(block, max, move || Some(input.into())), 0);
            assert_eq!(tasks::status(block, true), S_OK);
            assert_eq!(size(this, block, null_mut()), E_INVALIDARG);
            let mut needed = 0;
            assert_eq!(size(this, block, &mut needed), 0);
            assert_eq!(needed as usize, expected.len() + 1);
            assert_eq!(close(this, block), E_INVALIDARG);
            assert_eq!(tasks::outcome::<usize>(block), Err(HRESULT(E_INVALIDARG)));
            let mut bytes = [0xffu8; 24];
            let buf = bytes.as_mut_ptr().cast();
            let mut used = 99;
            assert_eq!(read(this, block, needed, null_mut(), &mut used), E_NOT_SUFFICIENT_BUFFER);
            assert_eq!(read(this, block, needed - 1, buf, &mut used), E_NOT_SUFFICIENT_BUFFER);
            assert_eq!((bytes, used), ([0xff; 24], 99));
            assert_eq!(open(this, block, null(), 0), E_INVALIDARG);
            assert!(tasks::answered(block, Ok(tasks::Outcome::nothing())).is_err());
            assert_eq!(read(this, block, needed, buf, &mut used), 0);
            assert_eq!(used, needed);
            assert_eq!(&bytes[..expected.len()], expected.as_bytes());
            assert_eq!(&bytes[expected.len()..][..2], &[0, 0xff]);
            assert_eq!(read(this, block, needed, buf, null_mut()), 0x8000_000Eu32 as i32);
        }
        assert_eq!(xgameui::start_text(block, 4, || None), 0);
        assert_eq!(tasks::status(block, true).0, xasync::E_ABORT);
        assert_eq!(read(this, block, 0, null_mut(), null_mut()), xasync::E_ABORT);
        // SAFETY: our block with no callback and no pending call.
        unsafe { drop(Box::from_raw(block)) };
    }

    #[test]
    fn only_the_known_speech_interface_enables_silent_narration() {
        use windows::core::GUID;
        let provider = GUID::from_u128(0x3e241977_6237_41e9_8559_102c2d9983f1);
        let iid = GUID::from_u128(0xd722b373_8c4d_4692_9e51_d6ad9b37aa7d);
        let p = (&raw const provider).cast();
        let i = (&raw const iid).cast();
        let mut out = 0;
        assert_eq!(query_service(p, i, &mut out), S_OK);
        assert_eq!(out, &raw const speech::OBJECT as usize);
        assert!(title::has(0) && title::has(13));
        assert!(title::has(1) && title::has(9) && !title::has(17));
        let null = std::ptr::null();
        for (provider, interface) in [(null, i), (p, null), (p, p), (i, i), (i, p)] {
            out = 1;
            assert_eq!(query_service(provider, interface, &mut out), E_NOTIMPL);
            assert_eq!(out, 0);
        }
        assert_eq!(query_service(p, i, std::ptr::null_mut()), HRESULT(xgameruntime::NOT_SUPPORTED));
    }

    #[test]
    fn nothing_is_there_for_the_rest() {
        let mut out = 5;
        let null = std::ptr::null();
        assert_eq!((query_service(null, null, &mut out), out), (E_NOTIMPL, 0));
        assert_eq!(query_service(null, null, std::ptr::null_mut()), E_NOTIMPL);
        assert_eq!(begun(0, 0), S_OK);
        assert!(not_online(0).is_err());
        ended();
    }
}
