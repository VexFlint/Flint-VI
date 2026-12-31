use super::*;
use windows::core::GUID;

// Independent of the shared declarations so host and guest cannot drift together.
const PAIRS: [(u128, u128); 24] = [
    (0xe349bd1a_fc20_4e40_b99c_4178cc6b409f, 0x6fd71f09_7513_49f0_89bc_bfaf5df6f852),
    (0xe349bd1a_fc20_4e40_b99c_4178cc6b409f, 0x1861cf2e_e18b_4834_a9f5_b4a4e6efb4cf),
    (0xb884675d_b738_4a9c_815d_9a9a1e0c6c9b, 0xb884675d_b738_4a9c_815d_9a9a1e0c6c9b),
    (0x973a344e_24bf_4d0f_8457_56c534892b29, 0x2549f142_6419_4a06_97b5_931aab7c2f34),
    (0x8836fe87_edb9_4fe3_8dad_05f0d2cd5b40, 0x8836fe87_edb9_4fe3_8dad_05f0d2cd5b40),
    (0x0651aae2_4012_4077_bf84_8b9097090e2c, 0x0651aae2_4012_4077_bf84_8b9097090e2c),
    (0xbbfbdcc7_bfe7_409b_a5ca_edf054960b4d, 0xbbfbdcc7_bfe7_409b_a5ca_edf054960b4d),
    (0x37e56907_2f10_41e8_b72f_36edb185331a, 0x37e56907_2f10_41e8_b72f_36edb185331a),
    (0x37e56907_2f10_41e8_b72f_36edb185331a, 0xbf2346b2_39af_4658_b5ea_44713c7e83b3),
    (0x01acd177_91f9_4763_a38e_ccbb55ce32e0, 0xeb9bf948_18dc_4d82_bbcc_40e0a809c4c0),
    (0x01acd177_91f9_4763_a38e_ccbb55ce32e0, 0x01acd177_91f9_4763_a38e_ccbb55ce32e0),
    (0x01acd177_91f9_4763_a38e_ccbb55ce32e0, 0xcef4fac0_7676_4a94_a119_4c43f9eb5b74),
    (0x7d824997_10dc_45ab_86b7_2737767c0bf1, 0x0cc6a956_e7e1_4fdf_9341_9d5da649ebc8),
    (0xf4faf4d4_2d04_4fce_b3e0_474a713a3e84, 0xd29411df_0794_4553_8b27_95fc02d0f75d),
    (0xf4faf4d4_2d04_4fce_b3e0_474a713a3e84, 0x41a4e10c_5a7e_41d9_8c37_37bde62a07d6),
    (0xaf406016_e850_4aa8_a88d_2f3dcb9dac7e, 0x0b9d556e_ab70_43f4_baa0_9999ac4cb040),
    (0x0dd112ac_7c24_448c_b92b_3960fb5bd30c, 0xb09d803c_2414_4a05_82c6_66dfdc9e9a44),
    (0x0dd112ac_7c24_448c_b92b_3960fb5bd30c, 0x2d42fea5_e71d_4b76_97cd_c50afbb3ae5d),
    (0x03f0fe74_fdd9_4e5c_b630_f9339c47acc5, 0x35f07670_706e_4bfb_9476_090798c5ebf3),
    (0x1b339674_328d_4283_a200_3171f18d3639, 0x1b339674_328d_4283_a200_3171f18d3639),
    (0xa4f1aee2_4bf1_4485_b008_a7c26d52ac27, 0x22e672d7_b4e3_406c_bd50_8f0d25236f9e),
    (0x073b7dcb_1fcf_4030_94be_e3c9eb623428, 0x073b7dcb_1fcf_4030_94be_e3c9eb623428),
    (0x704c3f58_e629_4cc2_b197_30511b996fe2, 0x704c3f58_e629_4cc2_b197_30511b996fe2),
    (0x704c3f58_e629_4cc2_b197_30511b996fe2, 0x1bfff3af_f14a_40a3_8e35_9ada906593f9),
];

fn lookup(provider: u128, interface: u128) -> (HRESULT, usize) {
    let (p, i) = (GUID::from_u128(provider), GUID::from_u128(interface));
    let mut out = usize::MAX;
    let result = query_service((&raw const p).cast(), (&raw const i).cast(), &mut out);
    (result, out)
}

#[test]
fn the_offline_services_resolve_only_the_known_pairs() {
    for (provider, _) in PAIRS {
        for (_, interface) in PAIRS {
            let (hr, object) = lookup(provider, interface);
            if PAIRS.contains(&(provider, interface)) {
                assert_eq!(hr, S_OK);
                assert_ne!(object, 0);
            } else {
                assert_eq!((hr, object), (E_NOTIMPL, 0));
            }
        }
    }
}

#[test]
fn named_queries_return_the_same_objects_and_leave_misses_untouched() {
    use larp_pe::{ImageInfo, ImportEntry, ImportModule, ImportSymbol};
    let entry = ImportEntry { symbol: ImportSymbol::Name { hint: 0, name: "QueryApiImpl".into() }, iat_slot_rva: 8 };
    let library = ImportModule { dll: "XGameRuntime.dll".into(), entries: vec![entry] };
    let info = ImageInfo { imports: vec![library], ..ImageInfo::default() };
    let address = super::super::runtime::places(&info).unwrap()[0].1;
    // SAFETY: the named export's signature is the one in Normal's xgameruntime.
    let query: extern "system" fn(*const Guid, *const Guid, *mut *mut c_void) -> i32 = unsafe { std::mem::transmute(address) };
    let pairs: Vec<_> = AREAS.iter().flat_map(|area| area.iter()).collect();
    assert_eq!(pairs.len(), 26);
    let sentinel = std::ptr::dangling_mut::<c_void>();
    for &(provider, iid, object) in &pairs {
        let mut direct = 0;
        assert_eq!(query_service(provider, iid, &mut direct), S_OK);
        let mut out = sentinel;
        assert_eq!(query(provider, iid, &mut out), xgameruntime::S_OK);
        assert_eq!(out as usize, direct);
        assert_eq!(out.cast_const().cast::<Object>(), std::ptr::from_ref(*object));
        assert_eq!(query(provider, iid, null_mut()), xgameruntime::NOT_SUPPORTED);
        for p in [null(), provider as *const Guid] {
            for i in [null(), iid as *const Guid] {
                if p.is_null() || i.is_null() {
                    out = sentinel;
                    assert_eq!(query(p, i, &mut out), xgameruntime::NOT_SUPPORTED);
                    assert_eq!(out, sentinel);
                }
            }
        }
        for &(_, other, _) in &pairs {
            if !pairs.iter().any(|(p, i, _)| p == provider && i == other) {
                out = sentinel;
                assert_eq!(query(provider, other, &mut out), xgameruntime::NOT_SUPPORTED);
                assert_eq!(out, sentinel);
            }
        }
    }
}

type This = *const Object;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};
use tasks::Block;
use xgameruntime::{E_INVALIDARG, E_NOT_SUFFICIENT_BUFFER};

fn object(index: usize, expected: &'static Object) -> This {
    let (provider, iid) = PAIRS[index];
    let (hr, address) = lookup(provider, iid);
    assert_eq!(hr, S_OK);
    assert_eq!(address, std::ptr::from_ref(expected) as usize);
    address as This
}

// The test uses only the documented slots of the static objects checked above.
macro_rules! method {
    ($object:expr, $slot:expr, $ty:ty) => {{
        // SAFETY: each call gives the slot's signature in the guest method table.
        unsafe {
            let table = $object.cast::<*const *const ()>().read();
            std::mem::transmute::<*const (), $ty>(*table.add($slot))
        }
    }};
}

#[test]
fn the_title_and_feature_table_match_native_direct_calls() {
    let title = object(3, &xgame::TITLE_OBJECT);
    let id = method!(title, 3, extern "system" fn(This, *mut u32) -> i32);
    let mut value = 0;
    assert_eq!(id(title, null_mut()), E_INVALIDARG);
    assert_eq!((id(title, &mut value), value), (0, game().id));
    let features = object(4, &xgame::FEATURES_OBJECT);
    let has = method!(features, 3, extern "system" fn(This, u32) -> bool);
    for n in (0..=22).chain([u32::MAX]) {
        assert_eq!(has(features, n), title::has(n));
        assert_eq!(has(features, n), matches!(n, 0..=16 | 18..=20));
    }
}

#[test]
fn system_strings_and_analytics_match_the_direct_retail_answers() {
    type Get = extern "system" fn(This, usize, *mut u8, *mut usize) -> i32;
    type Direct = extern "system" fn(usize, *mut u8, *mut usize) -> HRESULT;
    for system in [object(0, &xsystem::OBJECT), object(1, &xsystem::OBJECT)] {
        let direct: [Direct; 3] = [title::machine_id, title::sandbox, title::device_id];
        for (offset, answer) in direct.into_iter().enumerate() {
            let get = method!(system, 3 + offset, Get);
            let mut expected = [0xFF; 64];
            let mut size = 0;
            assert_eq!(answer(64, expected.as_mut_ptr(), &mut size), S_OK);
            assert_eq!(size, [39, 7, 45][offset]);
            let mut bytes = [0xFF; 64];
            let mut used = 0;
            assert_eq!(get(system, size, null_mut(), &mut used), E_NOT_SUFFICIENT_BUFFER);
            assert_eq!(get(system, size - 1, bytes.as_mut_ptr(), &mut used), E_NOT_SUFFICIENT_BUFFER);
            assert_eq!((bytes, used), ([0xFF; 64], 0));
            assert_eq!(get(system, size, bytes.as_mut_ptr(), &mut used), 0);
            assert_eq!((bytes, used), (expected, size));
            assert_eq!(bytes[used - 1], 0);
        }
    }
    let analytics = object(2, &xsystem::ANALYTICS_OBJECT);
    type Info = xsystem::AnalyticsInfo;
    let info = method!(analytics, 3, extern "system" fn(This, *mut Info) -> *mut Info);
    assert!(info(analytics, null_mut()).is_null());
    let mut out = std::mem::MaybeUninit::<Info>::uninit();
    assert_eq!(info(analytics, out.as_mut_ptr()), out.as_mut_ptr());
    // SAFETY: the analytics method wrote the entire record.
    let out = unsafe { out.assume_init() };
    assert_eq!(CStr::from_bytes_until_nul(&out.form).unwrap().to_bytes(), game().model.as_bytes());
}

#[test]
fn invite_and_network_tokens_are_distinct_and_events_are_dropped() {
    type Register = extern "system" fn(This, *const c_void, *mut c_void, *const c_void, *mut u64) -> i32;
    type Unregister = extern "system" fn(This, u64, bool) -> bool;
    let mut previous = 0;
    for (service, slot) in [(object(5, &xgame::INVITES_OBJECT), 3), (object(8, &xnetworking::OBJECT), 16)] {
        let register = method!(service, slot, Register);
        let unregister = method!(service, slot + 1, Unregister);
        assert_eq!(register(service, null(), null_mut(), null(), null_mut()), E_INVALIDARG);
        let mut token = 0;
        assert_eq!(register(service, null(), null_mut(), null(), &mut token), 0);
        assert!(token != previous && token != 0);
        previous = token;
        assert!(unregister(service, token, slot == 3));
    }
    let events = object(6, &xgame::EVENTS_OBJECT);
    type Write = extern "system" fn(This, *const c_void, *const c_char, *const c_char, *const c_char, *const c_char, *const c_char) -> i32;
    let write = method!(events, 3, Write);
    assert_eq!(write(events, null(), null(), null(), c"example".as_ptr(), null(), null()), 0);
}

#[test]
fn networking_reports_an_offline_stack_and_only_the_preferred_port() {
    use xnetworking::{ConnectivityHint, UNREACHABLE};
    for net in [object(7, &xnetworking::OBJECT), object(8, &xnetworking::OBJECT)] {
        let hint = method!(net, 15, extern "system" fn(This, *mut ConnectivityHint) -> i32);
        let mut out = std::mem::MaybeUninit::<ConnectivityHint>::uninit();
        assert_eq!(hint(net, out.as_mut_ptr()), 0);
        // SAFETY: the method returned a complete hint.
        let out = unsafe { out.assume_init() };
        assert_eq!((out.initialized, out.level, out.cost, out.interface_type), (true, 1, 0, 0));
        assert!(!out.roaming && !out.approaching_data_limit && !out.over_data_limit);
        let get = method!(net, 3, extern "system" fn(This, *mut u16) -> i32);
        let mut port = 0;
        assert_eq!((get(net, &mut port), port), (0, 3074));
        let start = method!(net, 4, extern "system" fn(This, *mut Block) -> i32);
        let read = method!(net, 5, extern "system" fn(This, *mut Block, *mut u16) -> i32);
        let request = method!(net, 8, extern "system" fn(This, *const c_char, *mut Block) -> i32);
        let block = tasks::tests::block(null(), null_mut(), None);
        assert_eq!(start(net, block), 0);
        assert_eq!(read(net, block, null_mut()), E_NOT_SUFFICIENT_BUFFER);
        assert_eq!(request(net, null(), block), E_INVALIDARG);
        port = 0;
        assert_eq!((read(net, block, &mut port), port), (0, 3074));
        assert_eq!(read(net, block, &mut port), 0x8000_000Eu32 as i32);
        assert_eq!(request(net, null(), block), 0);
        assert_eq!(tasks::status(block, false).0, UNREACHABLE);
        let verify = method!(net, 14, extern "system" fn(This, *mut c_void, *const c_void) -> i32);
        assert_eq!(verify(net, null_mut(), null()), UNREACHABLE);
        // SAFETY: no callback or pending call remains.
        unsafe { drop(Box::from_raw(block)) };
    }
}

type Player = *const xuser::User;

#[test]
fn both_user_interfaces_and_direct_calls_share_the_same_player_and_save_id() {
    let block = tasks::tests::block(null(), null_mut(), None);
    for service in [object(9, &xuser::OBJECT), object(10, &xuser::OBJECT)] {
        let add = method!(service, 7, extern "system" fn(This, u32, *mut Block) -> i32);
        let result = method!(service, 8, extern "system" fn(This, *mut Block, *mut Player) -> i32);
        let mut handle = null();
        assert_eq!(user::add_async(0, block), S_OK);
        assert_eq!(result(service, block, &mut handle), 0);
        let mut direct = 0;
        assert_eq!(add(service, 1, block), 0);
        assert_eq!(user::added(block, null_mut()).0, E_NOT_SUFFICIENT_BUFFER);
        assert_eq!(user::added(block, &mut direct), S_OK);
        assert_ne!(direct, 0);
        assert_eq!(direct, handle as usize);
        let mut duplicate = 0;
        assert_eq!(user::again(direct, &mut duplicate), S_OK);
        assert_eq!(duplicate, direct);
        assert_eq!(user::ID, 0x0009_0000_0000_0001);
        for (slot, expected) in [(9, 1), (11, user::ID)] {
            let id = method!(service, slot, extern "system" fn(This, Player, *mut u64) -> i32);
            let find = method!(service, slot + 1, extern "system" fn(This, u64, *mut Player) -> i32);
            let mut value = 0;
            assert_eq!((id(service, handle, &mut value), value), (0, expected));
            let mut found = null();
            assert_eq!(find(service, value + 1, &mut found), xuser::USER_NOT_FOUND);
            assert!(found.is_null());
            assert_eq!((find(service, value, &mut found), found), (0, handle));
        }
        let check = method!(service, 20, extern "system" fn(This, Player, u32, u32, *mut bool, *mut u32) -> i32);
        let (mut allowed, mut reason) = (false, 7);
        assert_eq!(check(service, handle, 0, 254, &mut allowed, &mut reason), 0);
        assert!(allowed && reason == 0);
        assert_eq!(user::ask_leave_async(direct, 0, 254, block), S_OK);
        assert_eq!(user::leave(block), S_OK);
        let size = method!(service, 24, extern "system" fn(This, *mut Block, *mut usize) -> i32);
        assert_eq!(user::token_async(direct, 0, null(), null(), 0, null(), 0, null(), block), S_OK);
        let mut bytes = 99;
        assert_eq!(size(service, block, &mut bytes), xuser::FAILED_TO_GET_TOKEN);
        assert_eq!(bytes, 99);
        assert_eq!(user::token(block, 0, null_mut(), null_mut(), null_mut()).0, xuser::FAILED_TO_GET_TOKEN);
    }
    // SAFETY: each call completed on this block with no callbacks.
    unsafe { drop(Box::from_raw(block)) };
}

#[test]
fn player_name_and_device_queries_are_local_only() {
    let device = object(12, &xuser::DEVICE_OBJECT);
    let find = method!(device, 3, extern "system" fn(This, *const c_void, *mut Player) -> i32);
    let mut player = null();
    let pad = [1u8; 32];
    assert_eq!(find(device, pad.as_ptr().cast(), &mut player), xuser::USER_NOT_FOUND);
    assert!(player.is_null());
    for (service, slot) in [(object(11, &xuser::GAMERTAG_OBJECT), 3), (object(10, &xuser::OBJECT), 15)] {
        let name = method!(service, slot, extern "system" fn(This, Player, u32, usize, *mut u8, *mut usize) -> i32);
        for part in 0..=3 {
            let expected: &[u8] = if part == 2 { b"\0" } else { b"Player\0" };
            let mut buffer = [0xFF; 9];
            let mut used = 0;
            assert_eq!(name(service, xuser::user(), part, expected.len() - 1, buffer.as_mut_ptr(), &mut used), E_NOT_SUFFICIENT_BUFFER);
            assert_eq!((buffer, used), ([0xFF; 9], 0));
            assert_eq!(name(service, xuser::user(), part, expected.len(), buffer.as_mut_ptr(), &mut used), 0);
            assert_eq!(&buffer[..used], expected);
            assert_eq!(buffer[used], 0xFF);
        }
    }
}

#[test]
fn both_storage_interfaces_return_the_drive_and_preserve_short_buffers() {
    const FAIL: i32 = 0x8000_4005u32 as i32;
    for index in [13, 14] {
        let store = object(index, &storage::OBJECT);
        let size = method!(store, 3, extern "system" fn(This, *mut usize) -> i32);
        let path = method!(store, 4, extern "system" fn(This, usize, *mut u8, *mut usize) -> i32);
        let (mut len, mut used) = (0, usize::MAX);
        let mut out = [0xFF; 5];
        assert_eq!(size(store, null_mut()), E_INVALIDARG);
        assert_eq!((size(store, &mut len), len), (0, 4));
        assert_eq!(path(store, len - 1, out.as_mut_ptr(), &mut used), FAIL);
        assert_eq!(title::folder(len - 1, out.as_mut_ptr(), &mut used).0, FAIL);
        assert_eq!(path(store, len, null_mut(), &mut used), E_NOT_SUFFICIENT_BUFFER);
        assert_eq!((out, used), ([0xFF; 5], usize::MAX));
        assert_eq!(path(store, len, out.as_mut_ptr(), &mut used), 0);
        assert_eq!((&out, used), (b"Z:\\\0\xff", len));
    }
}

#[test]
fn the_room_is_what_the_folder_leaves() {
    use storage::SpaceInfo;
    let folder = &game().storage;
    std::fs::create_dir_all(folder.join("in")).unwrap();
    let file = files::tests::engine_path(c"Z:/in/one");
    assert_eq!(file, folder.join("in/one"));
    assert_eq!(files::tests::engine_path(c"z:/cache/.././in/one"), file);
    assert_eq!(files::tests::engine_path(c"Z:/a/./b/../../in/one"), file);
    std::fs::write(&file, [0; 300]).unwrap();
    let mut now = SpaceInfo { available_free: 0, total_free: 0, used: 0, total: 0 };
    assert_eq!(title::room(&mut now), S_OK);
    assert_eq!(now, SpaceInfo { available_free: 700.min(storage::disk_free(folder)), total_free: 700, used: 300, total: 1000 });
    let block = tasks::tests::block(null(), null_mut(), None);
    for index in [13, 14] {
        let store = object(index, &storage::OBJECT);
        let room = method!(store, 5, extern "system" fn(This, *mut SpaceInfo) -> i32);
        let ask = method!(store, 6, extern "system" fn(This, u64, *mut Block) -> i32);
        let result = method!(store, 7, extern "system" fn(This, *mut Block) -> i32);
        let mut info = now;
        info.used = 0;
        assert_eq!(room(store, null_mut()), E_INVALIDARG);
        assert_eq!((room(store, &mut info), info), (0, now));
        assert_eq!(ask(store, 0, null_mut()), E_INVALIDARG);
        for (bytes, expected) in [(700, 0), (701, xasync::E_ABORT), (u64::MAX, xasync::E_ABORT), (0, 0)] {
            assert_eq!(ask(store, bytes, block), 0);
            assert_eq!(tasks::status(block, true).0, expected);
            assert_eq!(result(store, block), expected);
        }
    }
    // SAFETY: no callback or pending call remains.
    unsafe { drop(Box::from_raw(block)) };
    std::fs::write(file, [0; 1001]).unwrap();
    assert_eq!(title::room(&mut now), S_OK);
    assert_eq!((now.used, now.total_free, now.available_free), (1001, 0, 0));
}

#[test]
fn the_installed_package_reports_one_byte_count_and_monitor() {
    use xpackage::Progress;
    let package = object(15, &xpackage::OBJECT);
    let identify = method!(package, 3, extern "system" fn(This, usize, *mut u8) -> i32);
    let packaged = method!(package, 4, extern "system" fn(This) -> bool);
    let monitor = method!(package, 5, extern "system" fn(This, *const c_char, u32, *const c_void, u32, PackageHandle, *mut PackageHandle) -> i32);
    let progress = method!(package, 7, extern "system" fn(This, PackageHandle, *mut Progress));
    let register = method!(package, 9, extern "system" fn(This, PackageHandle, *mut c_void, *const c_void, *mut u64) -> i32);
    assert!(packaged(package) && title::is_package());
    let mut name = [0xFF; 9];
    assert_eq!(identify(package, 8, name.as_mut_ptr()), E_NOT_SUFFICIENT_BUFFER);
    assert_eq!(identify(package, 9, name.as_mut_ptr()), 0);
    assert_eq!(&name, b"1234ABCD\0");
    let id = name.as_ptr().cast();
    let mut watch = null();
    assert_eq!(monitor(package, null(), 0, null(), 0, null(), &mut watch), xpackage::NO_PACKAGE);
    assert_eq!(monitor(package, id, 0, null(), 0, null(), &mut watch), 0);
    let mut direct = 0;
    assert_eq!(title::watch_package(id, 0, null(), 0, 0, &mut direct), S_OK);
    assert_ne!(direct, 0);
    assert_eq!(watch as usize, direct);
    let (mut a, mut b) = (0, 0);
    assert_eq!(register(package, watch, null_mut(), null(), &mut a), 0);
    assert_eq!(title::when_progress(direct, 0, 0, &mut b), S_OK);
    assert_ne!(a, b);

    let folder = &game().folder;
    std::fs::create_dir_all(folder.join("chunks")).unwrap();
    std::fs::create_dir_all(folder.join("empty")).unwrap();
    assert_eq!(storage::used_bytes(&folder.join("empty")), 0);
    std::fs::write(folder.join("title"), [0; 301]).unwrap();
    std::fs::write(folder.join("chunks/data"), [0; 42]).unwrap();
    let mut seen = Progress { total_bytes: 0, installed_bytes: 0, launch_bytes: 0, launchable: false, completed: false };
    let mut again = seen;
    title::progress(direct, &mut seen);
    assert_eq!(seen, Progress { total_bytes: 343, installed_bytes: 343, launch_bytes: 343, launchable: true, completed: true });
    std::fs::write(folder.join("title"), [0; 9]).unwrap();
    progress(package, watch, &mut again);
    assert_eq!(again, seen);
    let close = method!(package, 6, extern "system" fn(This, PackageHandle));
    close(package, watch);
}

type PackageHandle = *const c_void;

#[test]
fn installed_chunks_skip_downloads_and_other_packages_cannot_mount() {
    let package = object(15, &xpackage::OBJECT);
    let ready = method!(package, 12, extern "system" fn(This, *const c_char, u32, *const c_void, *mut u32) -> i32);
    let start = method!(package, 16, extern "system" fn(This, *const c_char, u32, *const c_void, u32, bool, *mut Block) -> i32);
    let result = method!(package, 17, extern "system" fn(This, *mut Block, *mut PackageHandle) -> i32);
    let estimate = method!(package, 18, extern "system" fn(This, *const c_char, u32, *const c_void, *mut u64, *mut bool) -> i32);
    let remove = method!(package, 19, extern "system" fn(This, *const c_char, u32, *const c_void) -> i32);
    let mount = method!(package, 37, extern "system" fn(This, *const c_char, *mut Block) -> i32);
    let mounted = method!(package, 38, extern "system" fn(This, *mut Block, *mut PackageHandle) -> i32);
    let id = c"1234ABCD".as_ptr();
    let other = c"other".as_ptr();
    let (mut bytes, mut confirm, mut state) = (1, true, 9);
    assert_eq!(estimate(package, id, 0, null(), &mut bytes, &mut confirm), 0);
    assert_eq!((bytes, confirm), (0, false));
    assert_eq!(remove(package, id, 0, null()), 0);
    assert_eq!(ready(package, other, 0, null(), &mut state), xpackage::NO_PACKAGE);
    assert_eq!(state, 9);
    assert_eq!((ready(package, id, 0, null(), &mut state), state), (0, 0));

    let block = tasks::tests::block(null(), null_mut(), None);
    let mut watch = null();
    assert_eq!(start(package, id, 0, null(), 0, true, block), 0);
    assert_eq!(mounted(package, block, &mut watch), E_INVALIDARG);
    assert_eq!(result(package, block, null_mut()), E_NOT_SUFFICIENT_BUFFER);
    assert_eq!(result(package, block, &mut watch), 0);
    let mut direct = 0;
    assert_eq!(title::watch_package(id, 0, null(), 0, 0, &mut direct), S_OK);
    assert_eq!(watch as usize, direct);
    assert_eq!(start(package, other, 0, null(), 0, false, block), 0);
    assert_eq!(result(package, block, &mut watch), xpackage::NO_PACKAGE);
    assert_eq!(mount(package, other, block), 0);
    assert_eq!(mounted(package, block, &mut watch), xpackage::NO_PACKAGE);
    // SAFETY: the calls have all finished and no callback is registered.
    unsafe { drop(Box::from_raw(block)) };
}

#[test]
fn package_language_uses_the_same_override_as_the_game() {
    let package = object(15, &xpackage::OBJECT);
    let locale = method!(package, 11, extern "system" fn(This, usize, *mut c_char) -> i32);
    let mut wide = [0; 85];
    let count = title::language(wide.as_mut_ptr(), 85);
    let expected = if count > 1 { String::from_utf16_lossy(&wide[..count as usize - 1]) } else { "en-US".to_owned() };
    if std::env::var("LARP_GAME_LANGUAGE").as_deref() == Ok("pt_BR") {
        assert_eq!(expected, "pt-BR");
    }
    let mut text = [0xFFu8; 256];
    assert_eq!(locale(package, expected.len(), text.as_mut_ptr().cast()), E_NOT_SUFFICIENT_BUFFER);
    assert_eq!(text[0], 0xFF);
    assert_eq!(locale(package, expected.len() + 1, text.as_mut_ptr().cast()), 0);
    assert_eq!(CStr::from_bytes_until_nul(&text).unwrap().to_bytes(), expected.as_bytes());
}

type StoreHandle = *const c_void;

#[test]
fn both_store_interfaces_use_the_native_add_on_list_and_task_results() {
    let block = tasks::tests::block(null(), null_mut(), None);
    let mut direct = 0;
    assert_eq!(title::store(0, &mut direct), S_OK);
    assert_ne!(direct, 0);
    for index in [16, 17] {
        let store = object(index, &xstore::OBJECT);
        let create = method!(store, 3, extern "system" fn(This, StoreHandle, *mut StoreHandle) -> i32);
        let check = method!(store, 71, extern "system" fn(This, StoreHandle, *const c_char, *mut Block) -> i32);
        let result = method!(store, 72, extern "system" fn(This, *mut Block, *mut StoreHandle) -> i32);
        let valid = method!(store, 22, extern "system" fn(This, StoreHandle) -> bool);
        let query = method!(store, 10, extern "system" fn(This, *mut Block, *mut StoreHandle) -> i32);
        let mut context = null();
        assert_eq!(create(store, null(), &mut context), 0);
        assert_eq!(context as usize, direct);
        let products = [(c"9abc".as_ptr(), true), (c"9ABCD".as_ptr(), false), (c"9AB".as_ptr(), false), (c"".as_ptr(), false), (null(), false)];
        for (product, owned) in products {
            let mut license = null();
            assert_eq!(title::licence_async(direct, product, block), S_OK);
            assert_eq!(query(store, block, &mut license), E_INVALIDARG);
            assert_eq!(result(store, block, &mut license), 0);
            assert_eq!(valid(store, license), owned);
            assert_eq!(check(store, context, product, block), 0);
            let mut answer = 0;
            assert_eq!(title::licence(block, null_mut()).0, E_NOT_SUFFICIENT_BUFFER);
            assert_eq!(title::licence(block, &mut answer), S_OK);
            assert_eq!(answer, license as usize);
            assert_eq!(title::is_owned(answer), owned);
        }
    }
    // SAFETY: no callback or pending call remains.
    unsafe { drop(Box::from_raw(block)) };
}

#[test]
fn the_offline_store_leaves_online_outputs_untouched() {
    use xstore::NETWORK_ERROR;
    let store = object(16, &xstore::OBJECT);
    let block = tasks::tests::block(null(), null_mut(), None);
    let products = method!(store, 9, extern "system" fn(This, StoreHandle, u32, u32, *mut Block) -> i32);
    let result = method!(store, 10, extern "system" fn(This, *mut Block, *mut StoreHandle) -> i32);
    let more = method!(store, 16, extern "system" fn(This, StoreHandle) -> bool);
    let next = method!(store, 17, extern "system" fn(This, StoreHandle, *mut Block) -> i32);
    let mut query = null();
    assert_eq!(products(store, null(), 0, 10, block), 0);
    assert_eq!(result(store, block, &mut query), 0);
    assert!(!query.is_null() && !more(store, query));
    assert_eq!(next(store, query, block), 0);
    assert_eq!(result(store, block, &mut query), xasync::E_ILLEGAL_METHOD_CALL);

    let updates = method!(store, 55, extern "system" fn(This, StoreHandle, *mut Block) -> i32);
    let count = method!(store, 56, extern "system" fn(This, *mut Block, *mut u32) -> i32);
    let mut total = 7;
    assert_eq!(updates(store, null(), block), 0);
    assert_eq!(count(store, block, &mut total), NETWORK_ERROR);
    assert_eq!(total, 7);
    let purchase = method!(store, 49, extern "system" fn(This, StoreHandle, *const c_char, *const c_char, *const c_char, *mut Block) -> i32);
    assert_eq!(purchase(store, null(), null(), null(), null(), block), 0);
    assert_eq!(tasks::status(block, true).0, NETWORK_ERROR);
    // SAFETY: no callback or pending call remains.
    unsafe { drop(Box::from_raw(block)) };
}

#[test]
fn the_store_uses_the_manifest_product_and_an_initialized_response() {
    use xstore::GameLicense;
    let store = object(17, &xstore::OBJECT);
    let identify = method!(store, 65, extern "system" fn(This, *const c_char, usize, *mut u8) -> i32);
    let mut out = [0xff; 9];
    assert_eq!(identify(store, c"other".as_ptr(), 9, out.as_mut_ptr()), xpackage::NO_PACKAGE);
    assert_eq!(identify(store, c"TESTPRODUCT1".as_ptr(), 8, out.as_mut_ptr()), E_NOT_SUFFICIENT_BUFFER);
    assert_eq!(out, [0xff; 9]);
    assert_eq!(identify(store, c"TESTPRODUCT1".as_ptr(), 9, out.as_mut_ptr()), 0);
    assert_eq!(&out, b"1234ABCD\0");
    let block = tasks::tests::block(null(), null_mut(), None);
    let begin = method!(store, 28, extern "system" fn(This, StoreHandle, *mut Block) -> i32);
    let read = method!(store, 29, extern "system" fn(This, *mut Block, *mut GameLicense) -> i32);
    assert_eq!(begin(store, null(), block), 0);
    let mut len = 0;
    assert_eq!(tasks::size(block, &mut len), S_OK);
    assert_eq!((len, size_of::<GameLicense>()), (104, 104));
    assert_eq!(read(store, block, null_mut()), E_NOT_SUFFICIENT_BUFFER);
    let mut words = [u64::MAX; 13];
    assert_eq!(read(store, block, words.as_mut_ptr().cast()), 0);
    let bytes = words.map(u64::to_ne_bytes);
    let bytes = bytes.as_flattened();
    assert_eq!(&bytes[..18], b"TESTPRODUCT1/0010\0");
    assert!(bytes[19..].iter().all(|&byte| byte == 0));
    // SAFETY: no callback or pending call remains.
    unsafe { drop(Box::from_raw(block)) };
}

#[test]
fn display_interfaces_reject_unknown_modes_uris_and_null_output() {
    let hdr = object(18, &display::HDR_OBJECT);
    let enable = method!(hdr, 4, extern "system" fn(This, u32, *mut c_void) -> u32);
    assert_eq!(enable(hdr, 2, null_mut()), 0);
    let shell = object(19, &display::SHELL_OBJECT);
    let launch = method!(shell, 3, extern "system" fn(This, *const c_void, *const c_char) -> i32);
    assert_eq!(launch(shell, null(), c"unavailable:".as_ptr()), xgameruntime::NOT_SUPPORTED);
    let acquire = method!(shell, 4, extern "system" fn(This, *mut *mut c_void) -> i32);
    let close = method!(shell, 5, extern "system" fn(This, *mut c_void));
    assert_eq!(acquire(shell, null_mut()), E_INVALIDARG);
    assert_eq!(title::stay_on(null_mut()).0, E_INVALIDARG);
    close(shell, null_mut());
    title::release_display(0);
    let photo = object(20, &display::CAPTURE_OBJECT);
    let take = method!(photo, 5, extern "system" fn(This, *const c_void, *mut c_void) -> i32);
    assert_eq!(take(photo, null(), null_mut()), E_INVALIDARG);
}

#[test]
#[ignore = "requires LARP_DATA_DIR set to a new photo-fixture folder under TEMP"]
fn an_offline_photo_request_returns_the_written_sdr_file() {
    use crate::render::{pictures, screen::Shot};
    use std::time::{Duration, Instant};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
    let dir = std::env::temp_dir().join("photo-fixture");
    assert_eq!(larp_core::Config::load().unwrap().data_dir, dir);
    assert!(!dir.exists());
    let photo = object(20, &display::CAPTURE_OBJECT);
    let take = method!(photo, 5, extern "system" fn(This, *const c_void, *mut c_void) -> i32);
    let producer = std::thread::spawn(|| {
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(send) = pictures::claim_photo() {
                let frame = Shot { size: [1, 1], format: DXGI_FORMAT_R8G8B8A8_UNORM, pitch: 4, rows: vec![1, 2, 3, 255], white: 0.0 };
                assert!(send.send(frame).is_ok());
                break;
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    let mut output = [u16::MAX; 128];
    assert_eq!(take(photo, null(), output[1..].as_mut_ptr().cast()), 0);
    producer.join().unwrap();
    assert_eq!((output[0], output[126], output[127]), (u16::MAX, 1, u16::MAX));
    let name = output[1..126].iter().flat_map(|word| word.to_ne_bytes()).collect::<Vec<_>>();
    let id = CStr::from_bytes_until_nul(&name).unwrap().to_str().unwrap();
    assert!(id.starts_with("photo-") && id.bytes().all(|c| c == b'-' || c.is_ascii_alphanumeric()));
    let file = dir.join("screenshots").join(format!("{id}.png"));
    let png = std::fs::read(&file).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let len = u32::from_be_bytes(png[33..37].try_into().unwrap()) as usize;
    let mut out = [0; 16];
    let (rows, code) = zlib_rs::decompress_slice(&mut out, &png[41..41 + len], Default::default());
    assert_eq!(code, zlib_rs::ReturnCode::Ok);
    assert_eq!(rows, [0, 1, 2, 3]);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir.join("screenshots")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn a_provider_runs_through_the_service_on_a_direct_queue() {
    use xasync::ProviderData;
    type Provider = extern "system" fn(u32, *const ProviderData) -> i32;
    type Begin = extern "system" fn(This, *mut Block, *mut c_void, *const c_void, *const u8, Option<Provider>) -> i32;
    type Get = extern "system" fn(This, *mut Block, *const c_void, usize, *mut c_void, *mut usize) -> i32;
    struct Probe {
        service: This,
        block: *mut Block,
        events: Vec<u32>,
    }
    extern "system" fn provide(op: u32, data: *const ProviderData) -> i32 {
        // SAFETY: the manual queue runs on this test's thread. The context outlives cleanup.
        let data = unsafe { &*data };
        // SAFETY: the probe belongs to this synchronous dispatch.
        let this = unsafe { (*data.context.cast::<Probe>()).service };
        // SAFETY: no concurrent dispatch. End the borrow before reentrant service calls.
        unsafe { &mut *data.context.cast::<Probe>() }.events.push(op);
        match op {
            0 => {
                // SAFETY: the test's context is live and exclusive at Begin.
                unsafe { (*data.context.cast::<Probe>()).block = data.block };
                let schedule = method!(this, 9, extern "system" fn(This, *mut Block, u32) -> i32);
                return schedule(this, data.block, 0);
            }
            1 => {
                let complete = method!(this, 10, extern "system" fn(This, *mut Block, i32, usize));
                complete(this, data.block, 0, 1);
                return xasync::E_PENDING;
            }
            // SAFETY: the test passes one writable byte for GetResult.
            2 => unsafe { data.buffer.cast::<u8>().write(42) },
            _ => {}
        }
        0
    }

    let this = object(21, &xasync::OBJECT);
    let begin = method!(this, 7, Begin);
    let get = method!(this, 11, Get);
    let mut queue = null();
    assert_eq!(tasks::create_queue(0, 0, &mut queue), S_OK);
    let block = tasks::tests::block(queue, null_mut(), None);
    let mut probe = Probe { service: this, block: null_mut(), events: Vec::new() };
    let identity = (&raw const probe).cast();
    assert_eq!(begin(this, block, (&raw mut probe).cast(), identity, null(), Some(provide)), 0);
    assert_ne!(probe.block, block);
    assert_eq!(tasks::status(block, false).0, xasync::E_PENDING);
    assert!(tasks::next_of_queue(queue, 0, 0));
    let mut size = 0;
    assert_eq!((tasks::size(block, &mut size), size), (S_OK, 1));
    let mut byte = 0u8;
    let out = (&raw mut byte).cast();
    assert_eq!(get(this, block, null(), 1, out, null_mut()), E_INVALIDARG);
    assert_eq!(get(this, block, identity, 0, out, null_mut()), E_NOT_SUFFICIENT_BUFFER);
    assert_eq!(get(this, block, identity, 1, out, null_mut()), 0);
    assert_eq!((byte, &probe.events[..]), (42, &[0, 1, 2, 4][..]));
    probe.events.clear();
    assert_eq!(begin(this, block, (&raw mut probe).cast(), identity, null(), Some(provide)), 0);
    tasks::cancel(block);
    assert_eq!(tasks::status(block, true).0, xasync::E_ABORT);
    assert_eq!(tasks::answered(block, Ok(tasks::Outcome::of(36u64))), S_OK);
    assert!(tasks::next_of_queue(queue, 0, 0));
    assert_eq!(probe.events, [0, 3, 4]);
    assert_eq!(tasks::outcome::<u64>(block), Ok(36));
    tasks::close_queue(queue);
    // SAFETY: both calls are finished, with no outstanding callbacks.
    unsafe { drop(Box::from_raw(block)) };
}

#[test]
fn a_service_queue_keeps_direct_save_results_private_and_delivers_once() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use xasync::Queue;
    static DONE: AtomicUsize = AtomicUsize::new(0);
    extern "system" fn done(_: *mut Block) {
        DONE.fetch_add(1, SeqCst);
    }
    let this = object(21, &xasync::OBJECT);
    let create = method!(this, 12, extern "system" fn(This, u32, u32, *mut *const Queue) -> i32);
    let dispatch = method!(this, 16, extern "system" fn(This, *const Queue, u32, u32) -> bool);
    let status = method!(this, 3, extern "system" fn(This, *mut Block, u8) -> i32);
    let cancel = method!(this, 5, extern "system" fn(This, *mut Block));
    let complete = method!(this, 10, extern "system" fn(This, *mut Block, i32, usize));
    let schedule = method!(this, 9, extern "system" fn(This, *mut Block, u32) -> i32);
    let mut queue = null();
    assert_eq!(create(this, 0, 0, &mut queue), 0);
    let block = tasks::tests::block(queue, null_mut(), Some(done));
    let write = tasks::begin(block).unwrap();
    assert!(write.take());
    cancel(this, block);
    complete(this, block, xasync::E_ABORT, 0);
    assert_eq!(schedule(this, block, 0), E_INVALIDARG);
    assert_eq!(status(this, block, 0), xasync::E_PENDING);
    write.finish(Ok(tasks::Outcome::of(73u32)));
    assert_eq!(status(this, block, 1), 0);
    assert_eq!(DONE.load(SeqCst), 0);
    assert!(dispatch(this, queue, 1, 0));
    let mut value = 0u32;
    assert_eq!(xasync::result(block, null(), &mut value), E_INVALIDARG);
    assert_eq!(value, 0);
    assert_eq!(tasks::outcome::<u32>(block), Ok(73));
    assert_eq!(user::add_async(0, block), S_OK);
    assert!(tasks::next_of_queue(queue, 1, 0));
    assert_eq!(user::added(block, &mut 0), S_OK);
    assert!(!dispatch(this, queue, 1, 0));
    assert_eq!(DONE.load(SeqCst), 2);
    tasks::close_queue(queue);
    // SAFETY: both completion callbacks returned and the results have been taken.
    unsafe { drop(Box::from_raw(block)) };
}

#[test]
fn both_save_interfaces_use_the_direct_store_and_the_same_ordered_snapshots() {
    use std::sync::Arc;
    use saves::{PartInfo, Slot, SlotInfo, Store, Update};
    type Handle = *mut Arc<Update>;
    type Info = extern "system" fn(*const SlotInfo, *mut c_void) -> bool;
    type Part = extern "system" fn(*const PartInfo, *mut c_void) -> bool;
    type Open = extern "system" fn(This, *const c_void, *const c_char, bool, *mut Block) -> i32;
    type Read = extern "system" fn(This, *const Slot, *const *const c_char, *mut u32, usize, *mut u8) -> i32;
    type Lookup = extern "system" fn(This, *const Store, *const c_char, *mut c_void, Option<Info>) -> i32;
    type List = extern "system" fn(This, *const Slot, *const c_char, *mut c_void, Option<Part>) -> i32;
    extern "system" fn slot_seen(_: *const SlotInfo, context: *mut c_void) -> bool {
        // SAFETY: an exclusive counter for the synchronous enumeration.
        unsafe { *context.cast::<u32>() += 1 };
        true
    }
    extern "system" fn part_seen(_: *const PartInfo, context: *mut c_void) -> bool {
        // SAFETY: as for slot_seen.
        unsafe { *context.cast::<u32>() += 1 };
        true
    }
    const NO_ROOM: i32 = 0x8083_0007u32 as i32;
    const NOT_FOUND: i32 = 0x8083_0008u32 as i32;
    let root = game().saves.join(format!("{:016X}", user::ID));
    assert!(root.starts_with(std::env::temp_dir()));
    for index in [22, 23] {
        let service = object(index, &xgamesave::OBJECT);
        let start = method!(service, 4, Open);
        let opened = method!(service, 5, extern "system" fn(This, *mut Block, *mut *mut Store) -> i32);
        let close = method!(service, 6, extern "system" fn(This, *mut Store));
        let quota = method!(service, 8, extern "system" fn(This, *const Store, *mut Block) -> i32);
        let remaining = method!(service, 9, extern "system" fn(This, *mut Block, *mut i64) -> i32);
        let remove = method!(service, 11, extern "system" fn(This, *const Store, *const c_char, *mut Block) -> i32);
        let removed = method!(service, 12, extern "system" fn(This, *mut Block) -> i32);
        let lookup = method!(service, 13, Lookup);
        let slots = method!(service, 14, extern "system" fn(This, *const Store, *mut c_void, Option<Info>) -> i32);
        let create = method!(service, 16, extern "system" fn(This, *const Store, *const c_char, *mut *mut Slot) -> i32);
        let close_slot = method!(service, 17, extern "system" fn(This, *mut Slot));
        let list = method!(service, 19, List);
        let read = method!(service, 20, Read);
        let fetch = method!(service, 21, extern "system" fn(This, *const Slot, *const *const c_char, u32, *mut Block) -> i32);
        let result = method!(service, 22, extern "system" fn(This, *mut Block, usize, *mut u8, *mut u32) -> i32);
        let update = method!(service, 23, extern "system" fn(This, *const Slot, *const c_char, *mut Handle) -> i32);
        let close_update = method!(service, 24, extern "system" fn(This, Handle));
        let write = method!(service, 25, extern "system" fn(This, Handle, *const c_char, *const u8, usize) -> i32);
        let delete = method!(service, 26, extern "system" fn(This, Handle, *const c_char) -> i32);
        let submit = method!(service, 28, extern "system" fn(This, *const Arc<Update>, *mut Block) -> i32);
        let submitted = method!(service, 29, extern "system" fn(This, *mut Block) -> i32);

        let config = std::ffi::CString::new(format!("save_api_{index}")).unwrap();
        let folder = root.join(config.to_str().unwrap());
        assert!(!folder.exists());
        let block = tasks::tests::block(null(), null_mut(), None);
        let mut store = null_mut();
        assert_eq!(start(service, null(), config.as_ptr(), false, block), 0);
        assert_eq!(removed(service, block), E_INVALIDARG);
        assert_eq!(submitted(service, block), E_INVALIDARG);
        assert_eq!(opened(service, block, null_mut()), E_NOT_SUFFICIENT_BUFFER);
        assert_eq!(opened(service, block, &mut store), 0);
        assert!(folder.is_dir());
        let mut left = 0i64;
        assert_eq!(quota(service, store, block), 0);
        assert_eq!(remaining(service, block, null_mut()), E_NOT_SUFFICIENT_BUFFER);
        assert_eq!(result(service, block, 0, null_mut(), &mut 0), E_INVALIDARG);
        assert_eq!(opened(service, block, null_mut()), E_INVALIDARG);
        assert_eq!(remaining(service, block, &mut left), 0);
        assert!(left > 0);
        let (name, keep, gone) = (c"test/save_1".as_ptr(), c"keep".as_ptr(), c"gone".as_ptr());
        let (mut slot, mut change) = (null_mut(), null_mut());
        assert_eq!(create(service, store, c"../bad".as_ptr(), &mut slot), 0x8083_0001u32 as i32);
        assert_eq!(create(service, store, name, null_mut()), E_INVALIDARG);
        assert_eq!(create(service, store, name, &mut slot), 0);
        assert_eq!(update(service, slot, null(), null_mut()), E_INVALIDARG);
        assert_eq!(update(service, slot, c"Test".as_ptr(), &mut change), 0);
        assert_eq!(delete(service, change, c"".as_ptr()), E_INVALIDARG);
        assert_eq!(delete(service, null_mut(), keep), E_INVALIDARG);
        assert_eq!(write(service, change, keep, b"abc".as_ptr(), 3), 0);
        assert_eq!(saves::write_part(change, gone, b"x".as_ptr(), 1), S_OK);
        assert_eq!(submit(service, change, block), 0);
        assert_eq!(delete(service, change, gone), 0);
        assert_eq!(tasks::status(block, true), S_OK);
        assert_eq!(submitted(service, block), 0);

        let mut seen = 0u32;
        let context = (&raw mut seen).cast();
        assert_eq!(slots(service, store, context, Some(slot_seen)), 0);
        assert_eq!(lookup(service, store, name, context, Some(slot_seen)), 0);
        assert_eq!(seen, 2);
        seen = 0;
        assert_eq!(list(service, slot, c"g".as_ptr(), context, Some(part_seen)), 0);
        assert_eq!(seen, 1, "the first submitted snapshot still contains gone");
        assert_eq!(saves::write_async(change, block), S_OK);
        close_update(service, change);
        assert_eq!(tasks::status(block, true), S_OK);
        assert_eq!(submitted(service, block), 0);
        seen = 0;
        assert_eq!(list(service, slot, null(), context, Some(part_seen)), 0);
        assert_eq!(seen, 1);

        let mut bytes = [0xa5; 34];
        let out = bytes[1..].as_mut_ptr();
        let mut count = 7;
        assert_eq!(read(service, slot, null(), &mut count, 31, out), NO_ROOM);
        assert_eq!((count, bytes), (7, [0xa5; 34]));
        assert_eq!(read(service, slot, null(), &mut count, 32, out), 0);
        assert_eq!(count, 1);
        assert_eq!(&bytes[25..], b"keep\0abc\xa5");
        assert_eq!(&bytes[13..17], &[0; 4]);
        assert_eq!(usize::from_le_bytes(bytes[1..9].try_into().unwrap()), out as usize + 24);
        assert_eq!(usize::from_le_bytes(bytes[17..25].try_into().unwrap()), out as usize + 29);
        let expected = bytes;
        assert_eq!(fetch(service, slot, &keep, 1, block), 0);
        bytes.fill(0xa5);
        let out = bytes[1..].as_mut_ptr();
        assert_eq!(result(service, block, 32, out, null_mut()), E_INVALIDARG);
        assert_eq!(result(service, block, 31, out, &mut count), NO_ROOM);
        assert_eq!(bytes, [0xa5; 34]);
        assert_eq!(result(service, block, 32, out, &mut count), 0);
        assert_eq!(bytes, expected);
        assert_eq!(result(service, block, 32, out, &mut count), xasync::E_ILLEGAL_METHOD_CALL);
        assert_eq!(fetch(service, slot, &gone, 1, block), 0);
        assert_eq!(result(service, block, 32, out, &mut count), NOT_FOUND);
        assert_eq!(submit(service, null(), block), 0);
        assert_eq!(submitted(service, block), E_INVALIDARG);
        assert_eq!(update(service, slot, null(), &mut change), 0);
        assert_eq!(delete(service, change, keep), 0);
        assert_eq!(submit(service, change, block), 0);
        close_update(service, change);
        assert_eq!(tasks::status(block, true), S_OK);
        count = 5;
        assert_eq!(read(service, slot, null(), &mut count, 0, null_mut()), NO_ROOM);
        assert_eq!(count, 5);
        assert_eq!(read(service, slot, null(), &mut count, 0, bytes.as_mut_ptr()), 0);
        assert_eq!(count, 0);
        assert_eq!(fetch(service, slot, null(), 0, block), 0);
        count = 5;
        assert_eq!(result(service, block, 0, null_mut(), &mut count), 0);
        assert_eq!(count, 0);
        close_slot(service, slot);
        assert_eq!(remove(service, store, name, block), 0);
        assert_eq!(removed(service, block), 0);
        seen = 0;
        assert_eq!(slots(service, store, context, Some(slot_seen)), 0);
        assert_eq!(seen, 0);
        close(service, store);
        // SAFETY: no callback and all operations finished before release.
        unsafe { drop(Box::from_raw(block)) };
        std::fs::remove_dir(folder).unwrap();
    }
}
