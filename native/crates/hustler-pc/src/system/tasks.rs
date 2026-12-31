// VODKA Continued, 2026-12-29. Share Normal's task queues and async providers.
//! Direct entry points and game-save results ("Tasks" in docs/PC_SYSTEM.md).
use std::any::Any;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, MutexGuard};

use windows::Win32::Foundation::{E_INVALIDARG, S_OK};
use windows::Win32::System::Threading::{PTP_CALLBACK_INSTANCE, TrySubmitThreadpoolCallback};
use windows::core::HRESULT;

use super::services::abi as xgameruntime;
mod placement {
    pub(super) fn title_thread() {
        super::super::threads::near_nothing_is_nothing();
    }
}

// Normal also uses the status-only host helper and re-exports error codes for other modules.
#[allow(dead_code, unused_imports)]
#[path = "../../../../../crates/larp-hle/src/modules/xasync.rs"]
pub(super) mod xasync;
pub(super) use xasync::AsyncBlock as Block;
use xasync::{Queue, direct};
const _: () = assert!(size_of::<Block>() == 0x38);

pub(super) fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn on_the_pool(work: Box<dyn FnOnce() + Send>) {
    extern "system" fn begin(_: PTP_CALLBACK_INSTANCE, work: *mut c_void) {
        // SAFETY: the box given away below; Windows calls this once for it.
        let work = unsafe { Box::from_raw(work.cast::<Box<dyn FnOnce() + Send>>()) };
        work();
    }
    let work = Box::into_raw(Box::new(work));
    // SAFETY: a function of ours and what it takes over.
    if unsafe { TrySubmitThreadpoolCallback(Some(begin), Some(work.cast()), None) }.is_err() {
        // SAFETY: Windows has not taken it.
        let work = unsafe { Box::from_raw(work) };
        work();
    }
}

pub(super) extern "system" fn create_queue(work: u32, done: u32, out: *mut *const Queue) -> HRESULT {
    HRESULT(xasync::XTaskQueueCreate(work, done, out))
}

pub(super) extern "system" fn close_queue(queue: *const Queue) {
    xasync::XTaskQueueCloseHandle(queue)
}

pub(super) extern "system" fn next_of_queue(queue: *const Queue, port: u32, timeout: u32) -> bool {
    xasync::XTaskQueueDispatch(queue, port, timeout)
}

pub(super) extern "system" fn end_queue(
    queue: *const Queue,
    wait: bool,
    context: *mut c_void,
    then: Option<extern "system" fn(*mut c_void)>,
) -> HRESULT {
    HRESULT(direct::end_queue(queue, wait, context, then))
}

/// What came out, for whoever asks for it, and its size as the game is told.
pub(super) struct Outcome {
    kept: Option<Box<dyn Any + Send>>,
    size: usize,
}

impl Outcome {
    pub fn nothing() -> Outcome {
        Outcome { kept: None, size: 0 }
    }

    pub fn of<T: Send + 'static>(value: T) -> Outcome {
        Outcome::sized(value, size_of::<T>())
    }

    pub fn sized<T: Send + 'static>(value: T, size: usize) -> Outcome {
        Outcome { kept: Some(Box::new(value)), size }
    }
}

pub(super) struct Call(direct::Pending);

pub(super) fn begin(block: *mut Block) -> Result<Arc<Call>, HRESULT> {
    direct::begin(block).map(|call| Arc::new(Call(call))).map_err(HRESULT)
}

impl Call {
    pub fn take(&self) -> bool {
        self.0.take()
    }

    pub fn finish(&self, outcome: Result<Outcome, HRESULT>) {
        match outcome {
            Ok(Outcome { kept, size }) => self.0.finish(S_OK.0, size, kept),
            Err(hr) => self.0.finish(hr.0, 0, None),
        }
    }
}

#[cfg(test)]
pub(super) fn answered(block: *mut Block, outcome: Result<Outcome, HRESULT>) -> HRESULT {
    answer_with(block, || outcome)
}

/// Reserve the queue and claim the block before touching save data.
pub(super) fn answer_with(block: *mut Block, work: impl FnOnce() -> Result<Outcome, HRESULT>) -> HRESULT {
    match begin(block) {
        Ok(call) => {
            if call.take() {
                call.finish(work());
            }
            S_OK
        }
        Err(e) => e,
    }
}

/// Check the result type and caller's capacity together with the single take.
pub(super) fn result_in<T: 'static>(block: *mut Block, capacity: usize) -> Result<T, HRESULT> {
    direct::outcome(block, capacity).map_err(HRESULT)
}

#[cfg(test)]
pub(super) fn outcome<T: 'static>(block: *mut Block) -> Result<T, HRESULT> {
    result_in(block, usize::MAX)
}

pub(super) extern "system" fn status(block: *mut Block, wait: bool) -> HRESULT {
    HRESULT(xasync::XAsyncGetStatus(block, wait))
}

pub(super) extern "system" fn size(block: *mut Block, out: *mut usize) -> HRESULT {
    HRESULT(xasync::XAsyncGetResultSize(block, out))
}

pub(super) extern "system" fn cancel(block: *mut Block) {
    xasync::XAsyncCancel(block)
}

/// Has the game's own function run where the block's queue runs its work; its answer is the block's.
pub(super) extern "system" fn run(block: *mut Block, work: Option<extern "system" fn(*mut Block) -> HRESULT>) -> HRESULT {
    let Some(work) = work else { return E_INVALIDARG };
    HRESULT(direct::run(block, move |at| work(at).0))
}

#[cfg(test)]
#[path = "ui_async.rs"]
mod ui_tests;

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::time::Duration;
    use windows::Win32::Foundation::{E_ABORT, E_ILLEGAL_METHOD_CALL};
    const E_PENDING: HRESULT = HRESULT(xasync::E_PENDING);

    /// A block as the game makes one.
    pub fn block(queue: *const Queue, context: *mut c_void, done: Option<extern "system" fn(*mut Block)>) -> *mut Block {
        Box::into_raw(Box::new(Block { queue, context, callback: done, internal: [0; 4] }))
    }

    /// As the game does it: the block goes in its own callback, after a word to whoever is named in it.
    pub extern "system" fn count_and_free(at: *mut Block) {
        // SAFETY: a block of `block`'s, freed here and nowhere else.
        let mut block = unsafe { Box::from_raw(at) };
        assert_ne!(xasync::XAsyncGetStatus(&mut *block, false), xasync::E_PENDING);
        // SAFETY: the test's own counter, which outlives its blocks.
        unsafe { &*block.context.cast::<AtomicUsize>() }.fetch_add(1, SeqCst);
    }

    fn queue(work: u32, done: u32) -> *const Queue {
        let mut queue = std::ptr::null();
        assert_eq!(create_queue(work, done, &mut queue), S_OK);
        queue
    }

    fn until(what: impl Fn() -> bool) {
        for _ in 0..5000 {
            if what() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("it never came");
    }

    fn free(block: *mut Block) {
        // SAFETY: a block of `block`'s that has its answer and no callback.
        drop(unsafe { Box::from_raw(block) });
    }

    extern "system" fn seven(_: *mut Block) -> HRESULT {
        std::thread::sleep(Duration::from_millis(20));
        HRESULT(7)
    }
    extern "system" fn refused(_: *mut Block) -> HRESULT {
        HRESULT(-7)
    }
    extern "system" fn never(_: *mut Block) -> HRESULT {
        panic!("this work was called off")
    }

    #[test]
    fn work_is_done_on_the_pool_and_waited_for() {
        let one = block(std::ptr::null(), std::ptr::null_mut(), None);
        // A block nobody began anything for has nothing to wait for.
        assert_eq!(status(one, true), S_OK);
        assert_eq!(run(one, Some(seven)), S_OK);
        assert_eq!(status(one, false), E_PENDING);
        assert_eq!(run(one, Some(seven)), E_ILLEGAL_METHOD_CALL);
        assert_eq!(status(one, true), S_OK);
        // The same block again, and work that fails.
        assert_eq!(run(one, Some(refused)), S_OK);
        assert_eq!(status(one, true), HRESULT(-7));
        let mut bytes = 9;
        assert_eq!(size(one, &mut bytes), HRESULT(-7));
        assert_eq!(bytes, 9);
        free(one);
        assert_eq!(status(std::ptr::null_mut(), true), E_INVALIDARG);
    }

    #[test]
    fn a_queue_that_is_asked_runs_nothing_by_itself() {
        let queue = queue(0, 0);
        let told = AtomicUsize::new(0);
        let one = block(queue, (&raw const told).cast_mut().cast(), Some(count_and_free));
        assert_eq!(run(one, Some(refused)), S_OK);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(status(one, false), E_PENDING);
        assert!(!next_of_queue(queue, 1, 0));
        assert!(next_of_queue(queue, 0, 0));
        assert_eq!((status(one, false), told.load(SeqCst)), (HRESULT(-7), 0));
        assert!(next_of_queue(queue, 1, 10));
        assert_eq!(told.load(SeqCst), 1);
        assert!(!next_of_queue(queue, 1, 1));
        assert!(!next_of_queue(queue, 2, 0));
        assert_eq!(end_queue(queue, true, std::ptr::null_mut(), None), S_OK);
        close_queue(queue);
    }

    #[test]
    fn in_order_means_one_after_another() {
        static SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        extern "system" fn note(at: *mut Block) {
            // SAFETY: a block of this test's, whose context is a number.
            SEEN.lock().unwrap().push(unsafe { Box::from_raw(at) }.context as usize);
        }
        let queue = queue(3, 2);
        for n in 0..200 {
            assert_eq!(answered(block(queue, n as *mut c_void, Some(note)), Ok(Outcome::nothing())), S_OK);
        }
        // The end waits for all of them.
        assert_eq!(end_queue(queue, true, std::ptr::null_mut(), None), S_OK);
        assert_eq!(*SEEN.lock().unwrap(), (0..200).collect::<Vec<_>>());
        close_queue(queue);
    }

    #[test]
    fn what_is_called_off_never_touches_its_block_again() {
        let queue = queue(0, 1);
        let one = block(queue, std::ptr::null_mut(), None);
        assert_eq!(run(one, Some(never)), S_OK);
        cancel(one);
        assert_eq!(status(one, true), E_ABORT);
        // SAFETY: the test's own block; other bytes stand where it was when its job is asked for.
        unsafe { one.cast::<u8>().write_bytes(0xAB, size_of::<Block>()) };
        assert!(next_of_queue(queue, 0, 0));
        // SAFETY: as above; read as bytes.
        assert!(unsafe { std::slice::from_raw_parts(one.cast::<u8>(), size_of::<Block>()) }.iter().all(|&b| b == 0xAB));
        cancel(one); // Nothing is known of it.
        // SAFETY: allocated as a block, and a block has nothing to drop.
        drop(unsafe { Box::from_raw(one.cast::<std::mem::MaybeUninit<Block>>()) });

        // Work that has begun ends in its own time.
        static STARTED: AtomicUsize = AtomicUsize::new(0);
        extern "system" fn started(_: *mut Block) -> HRESULT {
            STARTED.store(1, SeqCst);
            while STARTED.load(SeqCst) == 1 {
                std::thread::yield_now();
            }
            S_OK
        }
        let two = block(std::ptr::null(), std::ptr::null_mut(), None);
        assert_eq!(run(two, Some(started)), S_OK);
        until(|| STARTED.load(SeqCst) != 0);
        cancel(two);
        let working = status(two, false);
        STARTED.store(2, SeqCst);
        assert_eq!(working, E_PENDING);
        assert_eq!(status(two, true), S_OK);
        free(two);
        close_queue(queue);
    }

    #[test]
    fn the_end_of_a_queue_calls_its_work_off_and_still_tells() {
        let told = AtomicUsize::new(0);
        let context = (&raw const told).cast_mut().cast();
        // As the game ends one whose callbacks it asks for: end it, ask until there is none, close it.
        let asked = queue(0, 0);
        assert_eq!(run(block(asked, context, Some(count_and_free)), Some(never)), S_OK);
        assert_eq!(end_queue(asked, false, std::ptr::null_mut(), None), S_OK);
        assert_eq!(told.load(SeqCst), 1, "an ended queue does not wait to be asked");
        while next_of_queue(asked, 1, 0) {}
        // Later still: work is refused through the block, whose callback comes.
        assert_eq!(run(block(asked, context, Some(count_and_free)), Some(never)), S_OK);
        assert_eq!(told.load(SeqCst), 2);
        close_queue(asked);
        // And one of the pool's: when the end returns, everybody has been told.
        let pool = queue(1, 1);
        for _ in 0..8 {
            assert_eq!(run(block(pool, context, Some(count_and_free)), Some(seven)), S_OK);
        }
        assert_eq!(end_queue(pool, true, std::ptr::null_mut(), None), S_OK);
        assert_eq!(told.load(SeqCst), 10);
        close_queue(pool);
    }

    #[test]
    fn a_size_observed_before_reuse_cannot_consume_the_larger_replacement() {
        let at = block(std::ptr::null(), std::ptr::null_mut(), None);
        assert_eq!(answered(at, Ok(Outcome::sized(vec![1u8], 32))), S_OK);
        let mut first_size = 0;
        assert_eq!(size(at, &mut first_size), S_OK);
        let address = at as usize;
        std::thread::spawn(move || {
            let at = address as *mut Block;
            assert_eq!(result_in::<Vec<u8>>(at, 32), Ok(vec![1]));
            assert_eq!(answered(at, Ok(Outcome::sized(vec![2u8, 3], 33))), S_OK);
        }).join().unwrap();
        assert_eq!(result_in::<u64>(at, 0), Err(E_INVALIDARG));
        assert_eq!(result_in::<Vec<u8>>(at, first_size), Err(HRESULT(xasync::E_NOT_SUFFICIENT_BUFFER)));
        assert_eq!(result_in::<Vec<u8>>(at, 33), Ok(vec![2, 3]));
        free(at);
    }

    #[test]
    fn an_outcome_is_there_once_and_only_as_what_it_is() {
        let one = block(std::ptr::null(), std::ptr::null_mut(), None);
        assert_eq!(answered(one, Ok(Outcome::of(0x55_u64))), S_OK);
        let mut bytes = 0;
        assert_eq!((size(one, &mut bytes), bytes), (S_OK, 8));
        assert_eq!(outcome::<u64>(one), Ok(0x55));
        assert_eq!(outcome::<u64>(one), Err(E_ILLEGAL_METHOD_CALL));
        assert_eq!(answered(one, Ok(Outcome::sized(String::from("text"), 5))), S_OK);
        assert_eq!((size(one, &mut bytes), bytes), (S_OK, 5));
        assert_eq!(outcome::<u64>(one), Err(E_INVALIDARG));
        assert_eq!(outcome::<String>(one).as_deref(), Ok("text"));
        // An outcome nobody asked for does not keep the block's address from being used again.
        assert_eq!(answered(one, Ok(Outcome::of(1_u32))), S_OK);
        assert_eq!(answered(one, Err(E_ABORT)), S_OK);
        assert_eq!(outcome::<u32>(one), Err(E_ABORT));
        free(one);
    }

    #[test]
    fn a_serialized_callback_can_end_a_composite_using_the_same_port() {
        use std::sync::mpsc::{Sender, channel};
        use std::ptr::{null, null_mut};
        type Probe = (usize, Sender<(i32, bool)>);
        extern "system" fn queued(context: *mut c_void, canceled: bool) {
            // SAFETY: both callbacks run on this port and borrow the probe until termination.
            let probe = unsafe { &*context.cast::<Probe>() };
            probe.1.send((1, canceled)).unwrap();
        }
        extern "system" fn first(context: *mut c_void, _: bool) {
            // SAFETY: the probe and composite are kept alive by the test.
            let probe = unsafe { &*context.cast::<Probe>() };
            let other = probe.0 as *const Queue;
            let submitted = xasync::XTaskQueueSubmitDelayedCallback(other, 0, 0, context, Some(queued));
            let ended = end_queue(other, true, null_mut(), None);
            probe.1.send((submitted, ended == S_OK)).unwrap();
        }
        let source = queue(2, 0);
        let (mut port, mut other) = (null(), null());
        assert_eq!(xasync::XTaskQueueGetPort(source, 0, &mut port), 0);
        assert_eq!(xasync::XTaskQueueCreateComposite(port, port, &mut other), 0);
        let (send, recv) = channel();
        let probe: Probe = (other as usize, send);
        assert_eq!(xasync::XTaskQueueSubmitDelayedCallback(source, 0, 0, (&raw const probe).cast_mut().cast(), Some(first)), 0);
        assert_eq!(recv.recv_timeout(Duration::from_secs(5)), Ok((0, true)));
        assert_eq!(recv.recv_timeout(Duration::from_secs(5)), Ok((1, true)));
        for queue in [source, other] {
            assert_eq!(end_queue(queue, true, null_mut(), None), S_OK);
            close_queue(queue);
        }
    }

    #[test]
    fn a_direct_worker_cannot_wait_for_its_own_result() {
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        extern "system" fn wait(at: *mut Block) -> HRESULT {
            SEEN.store(at as usize, SeqCst);
            status(at, true)
        }
        let q = queue(3, 3);
        let at = block(q, std::ptr::null_mut(), None);
        assert_eq!(run(at, Some(wait)), S_OK);
        assert_ne!(SEEN.load(SeqCst), at as usize);
        assert_eq!(status(at, false), E_ILLEGAL_METHOD_CALL);
        close_queue(q);
        free(at);
    }

    #[test]
    fn canceled_manual_work_completes_behind_an_active_serialized_callback() {
        use std::ptr::null_mut;
        use std::sync::atomic::AtomicBool;
        static STARTED: AtomicBool = AtomicBool::new(false);
        static RELEASE: AtomicBool = AtomicBool::new(false);
        static ORDER: Mutex<Vec<u8>> = Mutex::new(Vec::new());
        extern "system" fn first(_: *mut Block) {
            STARTED.store(true, SeqCst);
            while !RELEASE.load(SeqCst) {
                std::thread::yield_now();
            }
            lock(&ORDER).push(1);
        }
        extern "system" fn second(_: *mut Block) {
            lock(&ORDER).push(2);
        }
        let q = queue(0, 2);
        let a = block(q, null_mut(), Some(first));
        let b = block(q, null_mut(), Some(second));
        assert_eq!(answered(a, Ok(Outcome::nothing())), S_OK);
        until(|| STARTED.load(SeqCst));
        assert_eq!(run(b, Some(never)), S_OK);
        assert_eq!(end_queue(q, false, null_mut(), None), S_OK);
        RELEASE.store(true, SeqCst);
        assert_eq!(end_queue(q, true, null_mut(), None), S_OK);
        assert_eq!(status(b, false), E_ABORT);
        assert_eq!(*lock(&ORDER), [1, 2]);
        close_queue(q);
        free(a);
        free(b);
    }

    #[test]
    fn a_callback_may_end_its_own_queue() {
        static ENDED: AtomicUsize = AtomicUsize::new(0);
        extern "system" fn end_it(at: *mut Block) {
            // SAFETY: a block of this test's.
            let block = unsafe { Box::from_raw(at) };
            assert_eq!(end_queue(block.queue, true, std::ptr::null_mut(), None), S_OK);
            ENDED.store(1, SeqCst);
        }
        let queue = queue(1, 1);
        assert_eq!(answered(block(queue, std::ptr::null_mut(), Some(end_it)), Ok(Outcome::nothing())), S_OK);
        until(|| ENDED.load(SeqCst) == 1);
        assert_eq!(end_queue(queue, true, std::ptr::null_mut(), None), S_OK);
        close_queue(queue);
    }
}
