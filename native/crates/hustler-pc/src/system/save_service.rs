// VODKA Continued, 2026-12-29. Serve Normal's XGameSave interfaces with Native's save order and slot handles.
//! Only the service entry points take an object before the public arguments.
use std::ffi::{c_char, c_void};
use std::sync::Arc;

use super::abi::{Guid, Interface, Methods, Object, add_ref, missing};
use super::{saves, tasks::Block};
use saves::{PartInfo, Slot, SlotInfo, Store, Update};

#[path = "../../../../../crates/larp-hle/src/modules/xgamesave/objects.rs"]
mod objects;
pub(super) use objects::INTERFACES;
#[cfg(test)]
pub(super) use objects::OBJECT;

type This = *const Object;
type Containers = extern "system" fn(*const SlotInfo, *mut c_void) -> bool;
type Blobs = extern "system" fn(*const PartInfo, *mut c_void) -> bool;

extern "system" fn initialize_async(_: This, user: *const c_void, config: *const c_char, on_demand: bool, block: *mut Block) -> i32 {
    saves::open_async(user as usize, config, on_demand, block).0
}

extern "system" fn initialize_result(_: This, block: *mut Block, out: *mut *mut Store) -> i32 {
    saves::opened(block, out.cast()).0
}

extern "system" fn close_provider(_: This, store: *mut Store) {
    saves::close_store(store)
}

extern "system" fn quota_async(_: This, store: *const Store, block: *mut Block) -> i32 {
    saves::room_async(store, block).0
}

extern "system" fn quota_result(_: This, block: *mut Block, out: *mut i64) -> i32 {
    saves::room(block, out).0
}

extern "system" fn delete_async(_: This, store: *const Store, name: *const c_char, block: *mut Block) -> i32 {
    saves::remove_async(store, name, block).0
}

extern "system" fn delete_result(_: This, block: *mut Block) -> i32 {
    saves::plain_answer(block).0
}

extern "system" fn container_info(_: This, store: *const Store, name: *const c_char, context: *mut c_void, tell: Option<Containers>) -> i32 {
    saves::slot_info(store, name, context, tell).0
}

extern "system" fn enumerate_containers(_: This, store: *const Store, context: *mut c_void, tell: Option<Containers>) -> i32 {
    saves::each_slot(store, context, tell).0
}

extern "system" fn create_container(_: This, store: *const Store, name: *const c_char, out: *mut *mut Slot) -> i32 {
    saves::slot(store, name, out.cast()).0
}

extern "system" fn close_container(_: This, slot: *mut Slot) {
    saves::close_slot(slot)
}

extern "system" fn enumerate_blobs(_: This, slot: *const Slot, prefix: *const c_char, context: *mut c_void, tell: Option<Blobs>) -> i32 {
    saves::each_part(slot, prefix, context, tell).0
}

extern "system" fn read_blobs(_: This, slot: *const Slot, names: *const *const c_char, count: *mut u32, size: usize, out: *mut u8) -> i32 {
    saves::read_parts(slot, names, count, size, out).0
}

extern "system" fn read_async(_: This, slot: *const Slot, names: *const *const c_char, count: u32, block: *mut Block) -> i32 {
    saves::read_async(slot, names, count, block).0
}

extern "system" fn read_result(_: This, block: *mut Block, size: usize, out: *mut u8, count: *mut u32) -> i32 {
    saves::parts_read(block, size, out, count).0
}

extern "system" fn create_update(_: This, slot: *const Slot, display: *const c_char, out: *mut *mut Arc<Update>) -> i32 {
    saves::update(slot, display, out.cast()).0
}

extern "system" fn close_update(_: This, update: *mut Arc<Update>) {
    saves::close_update(update)
}

extern "system" fn write_blob(_: This, update: *mut Arc<Update>, name: *const c_char, data: *const u8, size: usize) -> i32 {
    saves::write_part(update, name, data, size).0
}

extern "system" fn delete_blob(_: This, update: *mut Arc<Update>, name: *const c_char) -> i32 {
    saves::delete_part(update, name).0
}

extern "system" fn submit_async(_: This, update: *const Arc<Update>, block: *mut Block) -> i32 {
    saves::write_async(update, block).0
}

extern "system" fn submit_result(_: This, block: *mut Block) -> i32 {
    saves::plain_answer(block).0
}
