// VODKA Continued, 2026-12-28. Adapt the opt-in audio scheduling from skuzadev (db5079b1).
//! The threads that decode.
//!
//! The engine's mixer must never wait for a decoder, so the decoding happens on two or three threads of our own, at the priority of the mixer's
//! own thread: what they do is due within a few of its steps (5 ms each). They take orders from one list, the most urgent kind first: a block of
//! reverb is asked for in the very next step, a voice has some steps' worth of samples in hand, a stream tens of milliseconds.
//!
//! An order only says where to look. What there is to do is found there, under that place's own lock: an order too many does no harm, and no
//! voice ever waits for another one's decoding. The threads run as long as the program does.
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use windows::Win32::Foundation::{FARPROC, FreeLibrary, HANDLE, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::core::{Error, PCSTR, s, w};

use crate::{Sound, lock, timing};

/// Where a thread is to look: the reverb stream, the voice, the Opus stream of that number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    Block(usize),
    Voice(usize),
    Packet(usize),
}

/// How soon somebody must look there.
#[derive(Clone, Copy, PartialEq)]
pub enum Haste {
    /// There is time until a thread comes by, or until there are enough orders to be worth waking one: that takes the engine's thread longer
    /// than all the rest of an order.
    Later,
    /// One thread must be awake.
    Soon,
    /// It is due in the mixer's next step: another thread, if one has nothing to do, for the one that is awake may be held up.
    Now,
}

enum Queue {
    Plain(VecDeque<usize>),
    Timed(VecDeque<(usize, Instant)>),
}

impl Queue {
    fn new(timed: bool) -> Self {
        if timed {
            Self::Timed(VecDeque::with_capacity(crate::xma::VOICES))
        } else {
            Self::Plain(VecDeque::with_capacity(crate::xma::VOICES))
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Plain(queue) => queue.len(),
            Self::Timed(queue) => queue.len(),
        }
    }

    fn push(&mut self, at: usize) -> Option<Instant> {
        match self {
            Self::Plain(queue) => {
                queue.push_back(at);
                None
            }
            Self::Timed(queue) => {
                let sent = Instant::now();
                queue.push_back((at, sent));
                Some(sent)
            }
        }
    }

    fn pop(&mut self, job: fn(usize) -> Job) -> Option<(Job, Option<Instant>)> {
        match self {
            Self::Plain(queue) => queue.pop_front().map(|at| (job(at), None)),
            Self::Timed(queue) => queue.pop_front().map(|(at, sent)| (job(at), Some(sent))),
        }
    }
}

struct Orders {
    blocks: Queue,
    voices: VecDeque<usize>,
    packets: Queue,
    /// How many threads are at work, and how many have nothing to do.
    awake: usize,
    resting: usize,
}

/// As many voices as may wait for each thread that is awake before another is woken.
const MANY: usize = 12;

impl Orders {
    fn next(&mut self) -> Option<(Job, Option<Instant>)> {
        self.blocks.pop(Job::Block)
            .or_else(|| self.voices.pop_front().map(|at| (Job::Voice(at), None)))
            .or_else(|| self.packets.pop(Job::Packet))
    }
}

pub struct Crew {
    orders: Mutex<Orders>,
    more: Condvar,
    begun: AtomicBool,
}

impl Crew {
    pub fn new() -> Crew {
        Self::with_timing(timing::timing_enabled() && timing::reporter_available())
    }

    fn with_timing(timed: bool) -> Crew {
        let orders = Orders {
            blocks: Queue::new(timed),
            voices: VecDeque::with_capacity(crate::xma::VOICES),
            packets: Queue::new(timed),
            awake: 0,
            resting: 0,
        };
        Crew { orders: Mutex::new(orders), more: Condvar::new(), begun: AtomicBool::new(false) }
    }

    /// Leaves an order.
    pub fn send(&self, job: Job, haste: Haste) {
        let mut orders = lock(&self.orders);
        let sent = match job {
            Job::Block(at) => orders.blocks.push(at),
            Job::Voice(at) => {
                orders.voices.push_back(at);
                None
            }
            Job::Packet(at) => orders.packets.push(at),
        };
        self.wake(orders, haste);
        if let Some(sent) = sent {
            timing::submitted(sent);
        }
    }

    /// An order that was left before can wait no longer.
    pub fn hurry(&self) {
        self.wake(lock(&self.orders), Haste::Soon);
    }

    fn wake(&self, orders: MutexGuard<Orders>, haste: Haste) {
        let waiting = orders.blocks.len() + orders.voices.len() + orders.packets.len();
        let due = haste == Haste::Now || haste == Haste::Soon && orders.awake == 0;
        let wake = orders.resting > 0 && (due || waiting > MANY * orders.awake.max(1));
        drop(orders);
        if wake {
            self.more.notify_one();
        }
    }

    fn wait(&self) -> (Job, Option<Instant>) {
        let mut orders = lock(&self.orders);
        loop {
            if let Some(job) = orders.next() {
                return job;
            }
            (orders.awake, orders.resting) = (orders.awake - 1, orders.resting + 1);
            orders = self.more.wait(orders).unwrap_or_else(PoisonError::into_inner);
            (orders.awake, orders.resting) = (orders.awake + 1, orders.resting - 1);
        }
    }

    #[cfg(test)]
    pub fn idle(&self) -> bool {
        let orders = lock(&self.orders);
        orders.awake == 0 && orders.resting == worker_count()
    }

    /// The next order, if there is one: for the tests, which do the threads' work themselves.
    #[cfg(test)]
    pub fn take(&self) -> Option<Job> {
        lock(&self.orders).next().map(|(job, _)| job)
    }
}

fn worker_count() -> usize {
    let processors = std::thread::available_parallelism().map_or(4, |n| n.get());
    if processors >= 8 { 3 } else { 2 }
}

// Keep AVRT optional even on systems where the library or one of its exports is missing.
struct Avrt(HMODULE);

impl Drop for Avrt {
    fn drop(&mut self) {
        // SAFETY: this worker owns one successful LoadLibraryExW reference.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

type Proc = unsafe extern "system" fn() -> isize;
type Set = unsafe extern "system" fn(*const u16, *mut u32) -> HANDLE;
type Revert = unsafe extern "system" fn(HANDLE) -> i32;

fn exports(mut find: impl FnMut(PCSTR) -> FARPROC) -> Option<(Proc, Proc)> {
    Some((find(s!("AvSetMmThreadCharacteristicsW"))?, find(s!("AvRevertMmThreadCharacteristics"))?))
}

/// A successful Pro Audio registration belongs to the calling thread.
pub struct ProAudio {
    task: HANDLE,
    revert: Revert,
    _thread: std::marker::PhantomData<*mut ()>,
}

impl ProAudio {
    /// Both decoder workers and time-critical game threads honor the installed sound setting.
    pub fn requested() -> bool {
        super::SOUND.get().is_some_and(|sound| sound.mmcss)
    }

    pub fn for_game_thread() -> Option<Self> {
        register(Self::requested(), Self::start)
    }

    fn functions() -> windows::core::Result<(Set, Revert)> {
        static FUNCTIONS: std::sync::OnceLock<(Set, Revert)> = std::sync::OnceLock::new();
        if let Some(&pair) = FUNCTIONS.get() {
            return Ok(pair);
        }
        // SAFETY: the terminated library name is resolved only in the system directory.
        let library = Avrt(unsafe { LoadLibraryExW(w!("avrt.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)? });
        // SAFETY: the library remains loaded and both names are terminated.
        let (set, revert) = exports(|name| unsafe { GetProcAddress(library.0, name) }).ok_or_else(Error::from_thread)?;
        // SAFETY: the two system exports have these respective AVRT signatures.
        let pair = unsafe {
            (std::mem::transmute::<Proc, Set>(set), std::mem::transmute::<Proc, Revert>(revert))
        };
        if FUNCTIONS.set(pair).is_ok() {
            // Keep one system module reference for the process. A thread-local guard must never
            // unload a DLL while Windows is detaching the thread. Concurrent loads drop their extra references.
            std::mem::forget(library);
        }
        Ok(pair)
    }

    fn start() -> windows::core::Result<Self> {
        let (set, revert) = Self::functions()?;
        let mut index = 0;
        // SAFETY: the task name is terminated and the index remains writable for this call.
        let task = unsafe { set(w!("Pro Audio").as_ptr(), &mut index) };
        if task.is_invalid() {
            return Err(Error::from_thread());
        }
        Ok(Self { task, revert, _thread: std::marker::PhantomData })
    }
}

impl Drop for ProAudio {
    fn drop(&mut self) {
        // SAFETY: only the thread that registered the task can own and release this guard.
        let _ = unsafe { (self.revert)(self.task) };
    }
}

fn register<T>(requested: bool, start: impl FnOnce() -> windows::core::Result<T>) -> Option<T> {
    if !requested {
        return None;
    }
    match start() {
        Ok(task) => {
            tracing::info!("sound: Pro Audio scheduling active for this thread");
            Some(task)
        }
        Err(e) => {
            tracing::warn!("sound: Pro Audio registration failed, keeping the thread priority: {e}");
            None
        }
    }
}

fn schedule_decoder<T>(
    priority_off: bool,
    mmcss: bool,
    raise: impl FnOnce() -> windows::core::Result<()>,
    start: impl FnOnce() -> windows::core::Result<T>,
) -> Option<T> {
    if priority_off {
        return None;
    }
    if let Err(e) = raise() {
        tracing::warn!("sound: a decoding thread keeps the usual priority: {e}");
    }
    register(mmcss, start)
}

impl Sound {
    /// Begins the threads, the first time it is called.
    pub fn begin(&'static self) {
        if self.crew.begun.swap(true, Relaxed) {
            return;
        }
        let count = worker_count();
        for n in 1..=count {
            if let Err(e) = std::thread::Builder::new().name(format!("hustler sound {n}")).spawn(move || self.run(n)) {
                tracing::error!("sound: thread {n} of {count} did not begin: {e}");
            }
        }
        tracing::info!(workers = count, priority_requested = !self.decoder_priority_off, "sound: decoding threads");
    }

    fn run(&self, worker: usize) {
        if let Some(enter) = self.decoder_thread {
            enter();
        }
        let _task = schedule_decoder(
            self.decoder_priority_off,
            self.mmcss,
            // SAFETY: a decoder only raises its own priority.
            || unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) },
            ProAudio::start,
        );
        let mut opus = timing::Window::default();
        let mut reverb = timing::Window::default();
        lock(&self.crew.orders).awake += 1;
        loop {
            let (job, sent) = self.crew.wait();
            let Some(sent) = sent else {
                self.work(job);
                continue;
            };
            let start = Instant::now();
            self.work(job);
            match job {
                Job::Packet(_) => opus.finish("apu", worker, sent, start),
                Job::Block(_) => reverb.finish("dsp", worker, sent, start),
                Job::Voice(_) => {}
            }
        }
    }

    /// Does what there is to do where `job` says.
    pub fn work(&self, job: Job) {
        let done = catch_unwind(AssertUnwindSafe(|| match job {
            Job::Block(at) => self.compute_block(at),
            Job::Voice(at) => self.decode_voice(at),
            Job::Packet(at) => self.decode_packet(at),
        }));
        if done.is_err() {
            once!(error, "sound: {job:?} was given up after an error of ours");
            // The engine waits for an answer to these two; a voice is looked at again with its next update.
            match job {
                Job::Block(at) => self.give_up_block(at),
                Job::Packet(at) => self.give_up_packet(at),
                Job::Voice(_) => {}
            }
        }
    }
}

/// For the tests with real threads: whether `done` comes true within some seconds.
#[cfg(test)]
pub fn soon(mut done: impl FnMut() -> bool) -> bool {
    let begun = std::time::Instant::now();
    while !done() {
        if begun.elapsed().as_secs() >= 10 {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduling_needs_both_exports_before_registering() {
        unsafe extern "system" fn stub() -> isize {
            0
        }
        for missing in 0..=2 {
            let mut next = 0;
            let pair = exports(|_| {
                let present = next != missing;
                next += 1;
                present.then_some(stub as Proc)
            });
            assert_eq!(pair.is_some(), missing == 2);
        }
    }

    #[test]
    fn scheduling_is_opt_in_and_registration_failure_is_recoverable() {
        assert_eq!(register::<bool>(false, || panic!("not requested")), None);
        assert_eq!(register(true, || Ok(true)), Some(true));
        assert_eq!(register::<bool>(true, || Err(windows::core::Error::empty())), None);
    }

    #[test]
    fn decoder_priority_opt_out_skips_both_windows_requests() {
        for mmcss in [true, false] {
            assert!(schedule_decoder::<()>(true, mmcss, || panic!(), || panic!()).is_none());
        }
        let mut raised = false;
        let result = schedule_decoder::<()>(false, false, || { raised = true; Ok(()) }, || panic!());
        assert!(raised && result.is_none());
        assert_eq!(schedule_decoder(false, true, || Ok(()), || Ok(42)), Some(42));
        assert_eq!(schedule_decoder(false, true, || Err(Error::empty()), || Ok(7)), Some(7));
    }

    #[test]
    fn timing_follows_opus_and_reverb_in_dequeue_order_and_excludes_voices() {
        for timed in [false, true] {
            let crew = Crew::with_timing(timed);
            let mut sent = Vec::new();
            for job in [Job::Packet(1), Job::Voice(7), Job::Block(3), Job::Block(1), Job::Packet(0)] {
                let before = Instant::now();
                crew.send(job, Haste::Soon);
                sent.push((job, before..=Instant::now()));
            }
            for i in [2, 3, 1, 0, 4] {
                let (job, when) = crew.wait();
                assert_eq!(job, sent[i].0);
                if timed && !matches!(job, Job::Voice(_)) {
                    assert!(sent[i].1.contains(&when.unwrap()));
                } else {
                    assert!(when.is_none());
                }
            }
            assert!(crew.take().is_none());
        }
    }

    #[test]
    fn the_most_urgent_kind_comes_first_and_each_kind_in_its_order() {
        let crew = Crew::new();
        for job in [Job::Packet(1), Job::Voice(7), Job::Block(3), Job::Voice(2), Job::Block(1), Job::Packet(0)] {
            crew.send(job, Haste::Soon);
        }
        let order: Vec<Job> = std::iter::from_fn(|| crew.take()).collect();
        assert_eq!(order, [Job::Block(3), Job::Block(1), Job::Voice(7), Job::Voice(2), Job::Packet(1), Job::Packet(0)]);
    }
}
