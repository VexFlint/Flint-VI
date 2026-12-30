// VODKA Continued, 2026-12-29. Cross-check direct operations and shared UI workers.
use super::{E_INVALIDARG, Outcome, S_OK, answered, cancel, close_queue, create_queue, next_of_queue, outcome, status, tests::block};
use super::xasync::{AsyncBlock, E_ABORT, E_PENDING, finished, spawn_pending_with};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use windows::Win32::Foundation::E_FAIL;

#[test]
fn cancellation_wins_once_even_if_a_late_dialog_returns_after_reuse() {
    static DONE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    use std::sync::atomic::Ordering::SeqCst;
    extern "system" fn done(_: *mut AsyncBlock) {
        DONE.fetch_add(1, SeqCst);
    }
    let mut queue = null();
    assert_eq!(create_queue(0, 0, &mut queue), S_OK);
    let at = block(queue, null_mut(), Some(done));
    let (send, recv) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let mut worker = None;
    assert_eq!(spawn_pending_with(at, null(), Arc::default(), move || {
        send.send(()).unwrap();
        wait.recv().unwrap();
        Ok(vec![42, 0])
    }, |job| {
        worker = Some(std::thread::spawn(job));
        Ok(())
    }), 0);
    recv.recv().unwrap();
    super::xasync::XAsyncComplete(at, 0, 1);
    assert_eq!(super::xasync::XAsyncSchedule(at, 0), E_INVALIDARG.0);
    assert_eq!(status(at, false).0, E_PENDING);
    assert_eq!(finished(at, null(), 0), E_INVALIDARG.0);
    assert_eq!(spawn_pending_with(at, null(), Arc::default(), || unreachable!(), |_| unreachable!()), E_INVALIDARG.0);
    cancel(at);
    cancel(at);
    assert_eq!(status(at, true).0, E_ABORT);
    assert_eq!(DONE.load(SeqCst), 0);
    assert!(next_of_queue(queue, 1, 0));
    assert_eq!(DONE.load(SeqCst), 1);
    assert_eq!(answered(at, Ok(Outcome::of(78u32))), S_OK);
    release.send(()).unwrap();
    worker.unwrap().join().unwrap();
    assert_eq!(outcome::<u32>(at), Ok(78));
    assert!(next_of_queue(queue, 1, 0));
    assert!(!next_of_queue(queue, 1, 0));
    assert_eq!(DONE.load(SeqCst), 2);
    close_queue(queue);
    // SAFETY: our block after both callbacks and the worker have returned.
    unsafe { drop(Box::from_raw(at)) };
}

#[test]
fn a_canceled_dialog_does_not_start_when_its_thread_is_delayed() {
    let at = block(null(), null_mut(), None);
    let mut deferred = None;
    assert_eq!(spawn_pending_with(at, null(), Arc::default(), || panic!("dialog opened"), |job| {
        deferred = Some(job);
        Ok(())
    }), 0);
    cancel(at);
    assert_eq!(answered(at, Ok(Outcome::of(5u8))), S_OK);
    deferred.unwrap()();
    assert_eq!(outcome::<u8>(at), Ok(5));
    // SAFETY: the deferred worker returned and the result has been taken.
    unsafe { drop(Box::from_raw(at)) };
}

#[test]
fn a_fresh_block_can_replace_an_abandoned_native_result() {
    let at = block(null(), null_mut(), None);
    assert_eq!(answered(at, Ok(Outcome::of(42u32))), S_OK);
    // SAFETY: no work or callback remains. Reinitialize a block at the same address.
    unsafe { (*at).internal = [0; 4] };
    assert_eq!(finished(at, null(), 0), 0);
    assert_eq!(status(at, false), S_OK);
    // SAFETY: our block, no worker or callback.
    unsafe { drop(Box::from_raw(at)) };
}

#[test]
fn failed_worker_launch_completes_unless_cancel_already_released_the_block() {
    let at = block(null(), null_mut(), None);
    for first in [false, true] {
        assert_eq!(spawn_pending_with(at, null(), Arc::default(), || unreachable!(), |_| {
            if first {
                cancel(at);
                assert_eq!(answered(at, Ok(Outcome::of(9u8))), S_OK);
            }
            Err(std::io::ErrorKind::Other.into())
        }), 0);
        if first {
            assert_eq!(outcome::<u8>(at), Ok(9));
        } else {
            assert_eq!(status(at, false), E_FAIL);
        }
    }
    // SAFETY: our block, with no worker or callback.
    unsafe { drop(Box::from_raw(at)) };
}
