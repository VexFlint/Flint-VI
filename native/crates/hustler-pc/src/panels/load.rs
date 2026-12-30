// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's shared F9 panel and advice (a0c9b4d9, 0f4c4eb4).
// VODKA Continued, 2026-12-27. Native performance advisor (main f71bf6b6).
//! What the game costs the PC: how busy its processor and its graphics card are, and the memory of both.
use std::time::{Duration, Instant};

use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};

use super::figures::Figures;
use crate::render;

/// Time on all processors together: with this program, with nothing, and all there was.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Spent {
    game: u64,
    idle: u64,
    all: u64,
}

impl Spent {
    fn now() -> Option<Spent> {
        let time = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 7];
        let [born, gone, kernel, user, idle, all_kernel, all_user] = &mut t;
        // SAFETY: plain questions about this process and the system, with room for the answers.
        let known = unsafe { GetProcessTimes(GetCurrentProcess(), born, gone, kernel, user) != 0 && GetSystemTimes(idle, all_kernel, all_user) != 0 };
        // (The kernel's time has the idle time in it.)
        known.then(|| Spent { game: time(t[2]) + time(t[3]), idle: time(t[4]), all: time(t[5]) + time(t[6]) })
    }

    /// How busy the processor was since `before`, in percent: with the game, with everything.
    fn since(self, before: Spent) -> Option<[f32; 2]> {
        let all = self.all.checked_sub(before.all).filter(|&all| all > 0)? as f32;
        let part = |n: u64| (100.0 * n as f32 / all).clamp(0.0, 100.0);
        Some([part(self.game.saturating_sub(before.game)), 100.0 - part(self.idle.saturating_sub(before.idle))])
    }
}

pub(super) fn vram() -> Option<larp_overlay::Vram> {
    Some(super::figures::vram(render::card::hud_memory()?, render::card::hud_pools()))
}

// VODKA Continued, 2026-12-28. Match Normal's decimal MB per title frame.
// Let the renderer keep its cumulative counters, including across log lines.
#[derive(Default)]
struct Copies {
    previous: Option<(Instant, u64, u64)>,
    mb: Option<f32>,
}

impl Copies {
    fn sample(&mut self, now: Instant, read: impl FnOnce() -> Option<(u64, u64)>) -> Option<f32> {
        if self.previous.is_some_and(|(at, ..)| now.saturating_duration_since(at) < Load::OVER) {
            return self.mb;
        }
        let next = read().map(|(frames, bytes)| (now, frames, bytes));
        self.mb = self.previous.zip(next).and_then(|((_, start, first), (_, end, last))| {
            let frames = end.checked_sub(start).filter(|&n| n != 0)?;
            let copied = last.checked_sub(first)?;
            Some((copied as f64 / 1e6 / frames as f64) as f32)
        });
        self.previous = next;
        self.mb
    }
}

/// What was last asked for, and what came of it.
#[derive(Default)]
pub(super) struct Load {
    copies: Copies,
    spent: Option<(Instant, Spent)>,
    processor: Option<[f32; 2]>,
    threads: Vec<Thread>,
    busiest: Option<f32>,
}

/// A thread of the game: its number, when it began (Windows gives a number again), and its time on a processor, in 100 ns.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Thread {
    id: u32,
    begun: u64,
    ticks: u64,
}

/// The threads of program `me` in what Windows says of all programs (`SYSTEM_PROCESS_INFORMATION`, as in `larp-gpu`, `overlay/perf.rs`).
fn threads_of(mut all: &[u8], me: u32) -> Vec<Thread> {
    const HEAD: usize = 0x100;
    const EACH: usize = 0x50;
    let four = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let eight = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
    while all.len() >= HEAD {
        let next = four(all, 0) as usize;
        let end = if next == 0 { all.len() } else { next };
        if !(HEAD..=all.len()).contains(&end) {
            break;
        }
        if eight(all, 0x50) == u64::from(me) {
            let thread = |t: &[u8]| Thread { id: eight(t, 0x30) as u32, begun: eight(t, 16), ticks: eight(t, 0).saturating_add(eight(t, 8)) };
            return all[HEAD..end].chunks_exact(EACH).take(four(all, 4) as usize).map(thread).filter(|t| t.id != 0).collect();
        }
        all = &all[end..];
    }
    Vec::new()
}

fn next_room(current: usize, required: u32) -> Option<usize> {
    const LIMIT: usize = 32 << 20;
    let next = current.saturating_mul(2).max((required as usize).saturating_add(64 << 10)).min(LIMIT);
    (next > current && next >= required as usize).then_some(next)
}

fn threads() -> Vec<Thread> {
    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        fn NtQuerySystemInformation(class: u32, info: *mut std::ffi::c_void, len: u32, had: *mut u32) -> i32;
    }
    const OF_PROGRAMS: u32 = 5;
    const TOO_SHORT: i32 = 0xc000_0004_u32 as i32;
    let mut room = vec![0u8; 512 << 10];
    for _ in 0..4 {
        let mut had = 0;
        // SAFETY: a question, with room for as much of an answer as is said.
        let said = unsafe { NtQuerySystemInformation(OF_PROGRAMS, room.as_mut_ptr().cast(), room.len() as u32, &mut had) };
        match said {
            0.. => return threads_of(&room[..(had as usize).min(room.len())], std::process::id()),
            TOO_SHORT => {
                let Some(next) = next_room(room.len(), had) else { break };
                room.resize(next, 0);
            }
            _ => break,
        }
    }
    Vec::new()
}

/// How busy the busiest thread that was there both times was, in percent of one processor.
fn busiest(before: &[Thread], now: &[Thread], over: Duration) -> Option<f32> {
    let spent = |t: &Thread| t.ticks.checked_sub(before.iter().find(|b| (b.id, b.begun) == (t.id, t.begun))?.ticks);
    let most = now.iter().filter_map(spent).max()?;
    Some((most as f64 / 100_000.0 / over.as_secs_f64()).clamp(0.0, 100.0) as f32)
}

impl Load {
    /// Shorter than this the counts of time say little.
    const OVER: Duration = Duration::from_millis(900);

    /// A later Full sample must not include an interval spent in Simple.
    pub(super) fn compact(&mut self) {
        self.spent = None;
        self.processor = None;
        self.busiest = None;
        self.threads.clear();
        self.copies = Copies::default();
    }

    /// Puts it all into the figures.
    pub(super) fn fill(&mut self, figures: &mut Figures, now: Instant) {
        match self.spent {
            Some((since, before)) if now.saturating_duration_since(since) >= Self::OVER => {
                if let Some(spent) = Spent::now() {
                    self.processor = spent.since(before);
                    self.spent = Some((now, spent));
                    let threads = threads();
                    self.busiest = busiest(&self.threads, &threads, now.saturating_duration_since(since));
                    self.threads = threads;
                }
            }
            None => {
                self.spent = Spent::now().map(|spent| (now, spent));
                self.threads = threads();
            }
            _ => {}
        }
        figures.processor = self.processor;
        figures.thread = self.busiest;
        figures.memory = Some(memory());
        figures.card = render::card_busy();
        figures.card_memory = vram();
        figures.copied_mb = self.copies.sample(now, || {
            Some((render::frames::so_far(), render::card::copied_bytes()?))
        });
        figures.shared = render::shared_memory_used();
        figures.pipelines = render::programs::hud_counts();
    }
}

/// The same available commit headroom as main. Free physical RAM alone
/// says nothing about how much Windows can still commit.
pub(super) fn sample(fps: f32, need_busy: bool) -> super::advisor::Sample {
    // SAFETY: the structure is initialized and sized before the system fills it.
    let commit = unsafe {
        let mut all: MEMORYSTATUSEX = std::mem::zeroed();
        all.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut all) != 0).then_some(all.ullAvailPageFile)
    };
    let local = render::card_memory_used();
    super::advisor::Sample {
        fps, commit, local,
        shared: render::shared_memory_used(),
        short: local.is_some_and(render::memory_short),
        cap: render::frame_cap(),
        busy: need_busy.then(render::card_busy).flatten(),
        waiting: render::pipelines_waiting(),
        world: render::frames::world_drawn(),
    }
}

/// `PROCESS_MEMORY_COUNTERS_EX2`, newer than the bindings: the longer form also says what of the game's own memory is in the PC's memory now.
#[repr(C)]
#[derive(Default)]
struct Longer {
    counters: PROCESS_MEMORY_COUNTERS_EX,
    here: usize,
    shared: u64,
}

// VODKA Continued, 2026-12-28. Use the same private working set and short
// PagefileUsage fallback as Normal (larp-gpu, host::private_resident).
fn private_resident(mut ask: impl FnMut(&mut Longer) -> bool) -> u64 {
    let mut game = Longer::default();
    game.counters.cb = size_of::<Longer>() as u32;
    if ask(&mut game) && game.here != 0 {
        return game.here as u64;
    }
    game = Longer::default();
    game.counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    if ask(&mut game) { game.counters.PagefileUsage as u64 } else { 0 }
}

fn memory() -> [u64; 3] {
    // SAFETY: the process query writes only the requested prefix of Longer.
    // The system query has its own sized structure and can fail independently.
    unsafe {
        let own = windows::Win32::Foundation::HANDLE(GetCurrentProcess());
        let resident = private_resident(|game| {
            K32GetProcessMemoryInfo(own, (&raw mut *game).cast::<PROCESS_MEMORY_COUNTERS>(), game.counters.cb).as_bool()
        });
        let mut all: MEMORYSTATUSEX = std::mem::zeroed();
        all.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut all) != 0 {
            [resident, all.ullAvailPhys, all.ullTotalPhys]
        } else {
            [resident, 0, 0]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_ram_retries_a_short_request_on_an_empty_or_rejected_long_report() {
        for (filled, here, short, expected) in [(true, 7, false, 7), (true, 0, true, 24), (false, 9, true, 24), (false, 9, false, 0)] {
            let mut attempts = 0;
            let resident = private_resident(|game| {
                attempts += 1;
                if attempts == 1 {
                    assert_eq!(game.counters.cb as usize, size_of::<Longer>());
                    game.here = here;
                    game.counters.PrivateUsage = 19;
                    game.counters.PagefileUsage = 21;
                    return filled;
                }
                assert_eq!(game.counters.cb as usize, size_of::<PROCESS_MEMORY_COUNTERS>());
                assert_eq!((game.here, game.counters.PagefileUsage), (0, 0));
                game.counters.PagefileUsage = 24;
                short
            });
            assert_eq!(resident, expected);
            assert_eq!(attempts, if filled && here != 0 { 1 } else { 2 });
        }
    }

    #[test]
    fn a_large_thread_snapshot_stops_at_the_limit() {
        assert_eq!(next_room(512 << 10, 0), Some(1 << 20));
        assert_eq!(next_room(17 << 20, 18 << 20), Some(32 << 20));
        assert_eq!(next_room(17 << 20, 33 << 20), None);
        assert_eq!(next_room(32 << 20, 32 << 20), None);
        assert_eq!(next_room(32 << 20, u32::MAX), None);
    }

    #[test]
    fn copies_per_game_frame_skip_missing_stalled_and_hidden_intervals() {
        let start = Instant::now();
        let at = |second| start + Duration::from_secs(second);
        let mut load = Load::default();
        assert_eq!(load.copies.sample(start, || Some((30, 5_000_000))), None);
        assert_eq!(load.copies.sample(at(1), || Some((60, 20_000_000))), Some(0.5));
        assert_eq!(load.copies.sample(at(1) + Duration::from_millis(500), || panic!("too early")), Some(0.5));
        assert_eq!(load.copies.sample(at(2), || Some((60, 20_000_000))), None);
        assert_eq!(load.copies.sample(at(3), || Some((90, 20_000_000))), Some(0.0));
        assert_eq!(load.copies.sample(at(4), || Some((100, 0))), None);
        assert_eq!(load.copies.sample(at(5), || None), None);
        assert_eq!(load.copies.sample(at(6), || Some((140, 20_000_000))), None);
        assert_eq!(load.copies.sample(at(7), || Some((150, 50_000_000))), Some(3.0));
        load.compact();
        assert_eq!(load.copies.sample(at(12), || Some((300, 100_000_000))), None);
    }

    #[test]
    fn a_processor_is_busy_with_what_is_not_idle() {
        let before = Spent { game: 100, idle: 1000, all: 5000 };
        let now = Spent { game: 1100, idle: 3500, all: 10_000 };
        assert_eq!(now.since(before), Some([20.0, 50.0]));
        assert_eq!(before.since(before), None);
        // (Idle time is counted by itself, and may be a little more than all.)
        assert_eq!(Spent { game: 100, idle: 7000, all: 10_000 }.since(before), Some([0.0, 0.0]));
    }

    #[test]
    fn this_program_has_memory_and_takes_time() {
        let [game, free, all] = memory();
        assert!(free <= all);
        assert!(game > 1 << 20 && all > game, "{game} {all}");
        let (mut load, mut figures, t) = (Load::default(), Figures::default(), Instant::now());
        load.fill(&mut figures, t);
        assert_eq!(figures.processor, None);
        let before = Spent::now().unwrap();
        while Spent::now().unwrap() == before {
            std::hint::spin_loop();
        }
        load.fill(&mut figures, t + Duration::from_secs(1));
        let [game, all] = figures.processor.unwrap();
        assert!((0.0..=100.0).contains(&game) && (0.0..=100.0).contains(&all), "{game} {all}");
        let one = figures.thread.unwrap();
        assert!((0.0..=100.0).contains(&one), "{one}");
        assert!(!threads().is_empty());
    }

    #[test]
    fn the_busiest_thread_is_one_that_was_there_before() {
        let t = |id, begun, ticks| Thread { id, begun, ticks };
        let before = [t(1, 5, 1_000_000), t(2, 5, 0), t(3, 5, 9_000_000)];
        // The first worked half a second of one. The second's number went to another, and one is new.
        let now = [t(1, 5, 6_000_000), t(2, 7, 9_000_000), t(4, 8, 9_000_000)];
        assert_eq!(busiest(&before, &now, Duration::from_secs(1)), Some(50.0));
        assert_eq!(busiest(&before, &[], Duration::from_secs(1)), None);
        assert_eq!(busiest(&[], &now, Duration::from_secs(1)), None);
        // What Windows says is not believed beyond its end.
        assert!(threads_of(&[0; 0x40], 1).is_empty());
        let mut all = vec![0u8; 0x150];
        (all[4], all[0x50], all[0x130], all[0x100]) = (9, 77, 3, 40);
        assert_eq!(threads_of(&all, 77), [t(3, 0, 40)]);
        assert!(threads_of(&all, 78).is_empty());
        all[..4].copy_from_slice(&0x9000u32.to_le_bytes());
        assert!(threads_of(&all, 77).is_empty());
    }
}
