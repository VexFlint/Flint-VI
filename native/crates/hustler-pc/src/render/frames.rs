// VODKA Continued, 2026-12-28. Adapt the Normal HDR startup refresh from skuzadev, somacoder and hodenbaer (1c0235c5).
// VODKA Continued, 2026-12-28. Keep the F9 readings and the frame history on the same clock.
// VODKA Continued, 2026-12-27. Native performance advisor (main f71bf6b6).
// VODKA Continued, 2026-12-26. Isolate tests sharing the renderer device and counters.
//! The engine's frames as the rest of the program counts them: which one it is at, how many a second the player wants at the most, whether the world
//! is drawn yet, and how fast they are shown.
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::{WaitOnAddress, WakeByAddressAll};

use super::slow::Slow;

/// Films, menus and the pictures while the game loads have a few hundred draws; the world has thousands.
const WORLD: u64 = 1000;
/// How often the log hears of the rate, and of all that was played so far.
const SAID: Duration = Duration::from_secs(5);
const PLAYED: Duration = Duration::from_secs(60);

/// Nought: as many as the engine likes.
static MOST: AtomicU32 = AtomicU32::new(0);
static BEGUN: AtomicU64 = AtomicU64::new(0);
static IN_THE_WORLD: AtomicBool = AtomicBool::new(false);

/// At most so many frames a second from here on; none: as many as the engine likes.
pub fn limit(most: Option<u32>) {
    MOST.store(most.unwrap_or(0), Relaxed);
}

pub(super) fn most() -> Option<u32> {
    Some(MOST.load(Relaxed)).filter(|&n| n > 0)
}

/// Whether pictures are shown in even steps where the game cannot keep its rate ([`super::framepace`]).
pub fn evenly(on: bool) {
    super::framepace::set(on);
}

/// How many refreshes of the screen each picture waits for.
static REFRESHES: AtomicU32 = AtomicU32::new(0);

/// From the next picture on each waits for so many refreshes of the screen; 0: for none.
pub fn wait_refreshes(refreshes: u32) {
    // (Windows takes no more.)
    REFRESHES.store(refreshes.min(4), Relaxed);
}

pub(super) fn refreshes() -> u32 {
    REFRESHES.load(Relaxed)
}

/// The number of the frame the engine is at.
pub fn now() -> u64 {
    BEGUN.load(Relaxed)
}

/// The world has been drawn: the game is past its menus.
pub fn world_drawn() -> bool {
    IN_THE_WORLD.load(Relaxed)
}

/// A frame begins: its number.
pub(super) fn begins(_: Duration) -> u64 {
    BEGUN.fetch_add(1, Relaxed) + 1
}

/// All draws since the start, and whether the last frame had the world in it.
static DRAWN: AtomicU64 = AtomicU64::new(0);
static WITH_THE_WORLD: AtomicBool = AtomicBool::new(false);

// Normal's HDR workaround requires two continuous seconds of world draws.
// Keep this distinct from the persistent world flag used by input and capture.
#[derive(Default)]
struct WorldTimer {
    since: AtomicU64,
    epoch: std::sync::OnceLock<Instant>,
}

impl WorldTimer {
    fn frame(&self, draws: u64) {
        let in_world = draws >= 500;
        if in_world != (self.since.load(Relaxed) != 0) {
            let stamp = if in_world {
                self.epoch.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
            } else { 0 };
            self.since.store(stamp, std::sync::atomic::Ordering::Release);
        }
    }

    fn elapsed(&self) -> Option<Duration> {
        let start = self.since.load(std::sync::atomic::Ordering::Acquire).checked_sub(1)?;
        Some(self.epoch.get()?.elapsed().saturating_sub(Duration::from_millis(start)))
    }
}

static HDR_WORLD: WorldTimer = WorldTimer { since: AtomicU64::new(0), epoch: std::sync::OnceLock::new() };

pub(crate) fn hdr_world_ready() -> bool {
    HDR_WORLD.elapsed().is_some_and(|age| age >= Duration::from_secs(2))
}

/// A frame is over; `draws`: all since the start.
pub(super) fn ends(draws: u64) {
    let frame_draws = draws.saturating_sub(DRAWN.swap(draws, Relaxed));
    HDR_WORLD.frame(frame_draws);
    let world = frame_draws >= WORLD;
    WITH_THE_WORLD.store(world, Relaxed);
    if world {
        IN_THE_WORLD.store(true, Relaxed);
    }
}

/// How many the window has shown.
pub(crate) fn so_far() -> u64 {
    SHOWN.all.load(Relaxed)
}

/// Sleeps until it has shown more than `shown`, for `time` at the most; how many then (none: no more than that).
pub(super) fn next(shown: u64, time: Duration) -> Option<u64> {
    let until = Instant::now() + time;
    loop {
        let now = so_far();
        if now != shown {
            return Some(now);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        // (In whole milliseconds, and none would be no wait at all.)
        let left = (left.as_micros().div_ceil(1000)).min(1000) as u32;
        // SAFETY: the word, and what it was, for as long as the call takes. (It comes back at once if that is not what is there any more.)
        let _ = unsafe { WaitOnAddress(SHOWN.all.as_ptr().cast(), (&raw const shown).cast(), 8, Some(left)) };
    }
}

/// How long one takes lately (nought: nobody knows yet).
pub(super) fn usual() -> Duration {
    SHOWN.usual()
}

/// It shows another one.
pub(super) fn shown(each: u32, source: Option<super::framegen::Generator>) {
    static RATE: Mutex<Option<Rate>> = Mutex::new(None);
    static PLAY: Mutex<Play> = Mutex::new(Play::NONE);
    let (now, drawn) = (Instant::now(), DRAWN.load(Relaxed));
    let (past, slow, took, usual) = {
        let mut rate = RATE.lock().unwrap_or_else(PoisonError::into_inner);
        let rate = rate.get_or_insert_with(|| Rate::from(now, Duration::ZERO, drawn));
        let (took, usual) = (now.saturating_duration_since(rate.last), SHOWN.usual());
        SHOWN.present(took, each, source);
        if world_drawn() {
            crate::engine::jobs::frame(took);
        }
        rate.slow.frame(so_far(), took, usual);
        if now != rate.since {
            rate.extra += each.saturating_sub(1);
        }
        let past = rate.one(now, drawn);
        let slow = if past.is_some() { rate.slow.told() } else { Vec::new() };
        (past, slow, took, usual)
    };
    if WITH_THE_WORLD.load(Relaxed)
        && let Some(line) = PLAY.lock().unwrap_or_else(PoisonError::into_inner).one(took, usual)
    {
        tracing::info!("{line}");
    }
    if let Some(past) = past {
        let memory = super::card::memory();
        tracing::info!("{past}{}", memory.map_or(String::new(), |memory| format!("; {}", super::card::memory_line(memory))));
        slow.iter().for_each(|long| tracing::info!("{long}"));
        let mut times: Vec<_> = SHOWN.back().take(past.frames as usize).map(ms).collect();
        crate::session::figures(&mut times, past.gone, past.draws, memory);
    }
}

fn ms(microseconds: u32) -> f32 {
    microseconds as f32 / 1000.0
}

/// The frames the window has shown: how many, and how long the last of them took (microseconds), each in the place its number leaves over.
struct Shown {
    all: AtomicU64,
    // VODKA Continued, 2026-12-28. Failed presents and resize separate
    // generation windows without discarding the frame graph or pacing data.
    first: AtomicU64,
    took: [AtomicU64; 1 << 14],
}

static SHOWN: Shown = Shown::new();

pub(super) fn missed() {
    SHOWN.end_run();
}

impl Shown {
    const fn new() -> Self {
        Self { all: AtomicU64::new(0), first: AtomicU64::new(0), took: [const { AtomicU64::new(0) }; 1 << 14] }
    }

    fn end_run(&self) {
        self.first.store(self.all.load(Relaxed), std::sync::atomic::Ordering::Release);
    }

    /// One more. (One thread shows them.)
    fn present(&self, took: Duration, each: u32, source: Option<super::framegen::Generator>) {
        use super::framegen::Generator::*;
        // One atomic sample keeps timing, actual presents and provider together.
        // The lower 32 bits remain the full microsecond reading for pacing.
        // Key the window by accepted extras, independently of the number
        // actually presented on an individual reset or priming frame.
        let (id, extras) = match source {
            Some(Dlss(n)) => (1u64, n),
            Some(Fsr) => (2, 1),
            Some(Xess(n)) => (3, n),
            None => (0, 0),
        };
        let provider = id | (u64::from(extras.min(0x3fff)) << 2);
        let n = self.all.load(Relaxed);
        let us = u32::try_from(took.as_micros()).unwrap_or(u32::MAX);
        let sample = (provider << 48) | (u64::from(each.clamp(1, 65535)) << 32) | u64::from(us);
        self.took[n as usize % self.took.len()].store(sample, Relaxed);
        self.all.store(n + 1, std::sync::atomic::Ordering::Release);
        // SAFETY: only the address counts.
        unsafe { WakeByAddressAll(self.all.as_ptr().cast()) };
    }

    #[cfg(test)]
    fn one(&self, took: Duration) {
        self.present(took, 1, None);
    }

    /// The one in the middle of the last ninety, by how long they took: a few long ones do not change that.
    fn usual(&self) -> Duration {
        let mut last = [0; 90];
        let n = self.back().zip(&mut last).map(|(took, to)| *to = took).count();
        if n < last.len() / 3 {
            return Duration::ZERO;
        }
        Duration::from_micros(u64::from(*last[..n].select_nth_unstable(n / 2).1))
    }

    /// How long they took, from the last one back. (The first is left out: nobody knows how long it took. So is the one whose place the next gets.)
    fn back(&self) -> impl Iterator<Item = u32> {
        self.samples(self.all.load(std::sync::atomic::Ordering::Acquire)).map(|n| n as u32)
    }

    fn samples(&self, all: u64) -> impl Iterator<Item = u64> {
        (all.saturating_sub(self.took.len() as u64 - 1).max(1)..all).rev().map(|n| self.took[n as usize % self.took.len()].load(Relaxed))
    }

    fn last_minute(&self) -> Vec<f32> {
        self.hud().0
    }

    fn hud(&self) -> (Vec<f32>, Option<(f32, &'static str)>, usize) {
        let mut times = Vec::new();
        let (mut elapsed, mut recent) = (0u64, 0.0f32);
        let (mut total, mut base) = (0u64, 0usize);
        let mut provider = 0;
        let mut same_run = true;
        let all = self.all.load(std::sync::atomic::Ordering::Acquire);
        let current = all.saturating_sub(self.first.load(std::sync::atomic::Ordering::Acquire));
        for sample in self.samples(all) {
            if elapsed >= 60_000_000 { break; }
            let micros = sample as u32;
            let time = ms(micros);
            let source = sample >> 48;
            if times.is_empty() { provider = source; }
            same_run &= source == provider;
            // Both rates use just the latest continuous run, up to a second.
            // A reset can show one frame while keeping the same provider.
            if same_run && recent < 1000.0 && (base as u64) < current {
                total += (sample >> 32) & 0xffff;
                base += 1;
                recent += time;
            }
            elapsed += u64::from(micros);
            times.push(time);
        }
        times.reverse();
        let name = match provider & 3 { 1 => Some("DLSS"), 2 => Some("FSR"), 3 => Some("XeSS"), _ => None };
        (times, name.filter(|_| base != 0).map(|name| (total as f32 / base as f32, name)), base)
    }
}

/// Game frame times, displayed frames per game frame and the number of
/// trailing times covered by that rate. The graph retains the full history.
pub(crate) fn hud() -> (Vec<f32>, Option<(f32, &'static str)>, usize) {
    SHOWN.hud()
}

/// How long the frames of the last minute took, in milliseconds, the oldest first. (Of very many the last.)
pub fn last_minute() -> Vec<f32> {
    SHOWN.last_minute()
}

/// All frames with the world in them since the start, by how long they took. (The slowest hundredth and thousandth are what play feels like; of some
/// seconds alone they say nothing.)
struct Play {
    /// So many of each tenth of a millisecond, the last with all that took longer.
    times: [u32; Play::TIMES],
    frames: u32,
    all: Duration,
    longest: Duration,
    /// More than twice the usual.
    long: u32,
    said: Duration,
}

impl Play {
    const TIMES: usize = 1001;
    const NONE: Play = Play { times: [0; Play::TIMES], frames: 0, all: Duration::ZERO, longest: Duration::ZERO, long: 0, said: Duration::ZERO };

    /// Another one. What there is to say, once a minute.
    fn one(&mut self, took: Duration, usual: Duration) -> Option<String> {
        self.times[(took.as_micros() as usize / 100).min(Self::TIMES - 1)] += 1;
        self.frames += 1;
        self.all += took;
        self.longest = self.longest.max(took);
        self.long += u32::from(!usual.is_zero() && took > 2 * usual);
        if self.all < self.said + PLAYED {
            return None;
        }
        self.said = self.all;
        Some(self.to_string())
    }

    /// So many of a thousand took no longer than this (milliseconds).
    fn within(&self, thousandths: u64) -> f64 {
        let enough = (u64::from(self.frames) * thousandths).div_ceil(1000);
        let mut sum = 0;
        let at = self.times.iter().position(|&n| {
            sum += u64::from(n);
            sum >= enough
        });
        at.map_or(0.0, |at| (at + 1) as f64 / 10.0)
    }
}

impl std::fmt::Display for Play {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [half, hundredth, thousandth] = [500, 990, 999].map(|n| self.within(n)).map(|ms| format!("{ms:.1} ms ({:.0} fps)", 1000.0 / ms.max(0.1)));
        write!(
            f,
            "played so far: {:.1} minutes, {} frames: half of them within {half}, the slowest hundredth beyond {hundredth}, the slowest thousandth beyond {thousandth}; \
             {} took more than twice the usual, the longest {:.0} ms",
            self.all.as_secs_f64() / 60.0,
            self.frames,
            self.long,
            self.longest.as_secs_f64() * 1000.0
        )
    }
}

/// How fast frames come.
struct Rate {
    since: Instant,
    last: Instant,
    /// The draws there had been when it began.
    drawn: u64,
    frames: u32,
    extra: u32,
    longest: Duration,
    /// How long one took in the time before (nought: nobody knows), and how many have taken more than twice that since: what a player feels.
    usual: Duration,
    long: u32,
    slow: Slow,
}

/// Some seconds of frames.
struct Past {
    frames: u32,
    extra: u32,
    gone: Duration,
    longest: Duration,
    long: u32,
    draws: u64,
}

impl std::fmt::Display for Past {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (each, longest) = (self.gone.as_secs_f64() / f64::from(self.frames), self.longest.as_secs_f64());
        write!(f, "{:.1} fps, {:.1} ms a frame, the longest {:.1} ms", 1.0 / each, each * 1000.0, longest * 1000.0)?;
        if self.extra != 0 {
            let fps = f64::from(self.frames + self.extra) / self.gone.as_secs_f64();
            write!(f, ", {fps:.1} fps shown ({} generated)", self.extra)?;
        }
        if self.long > 0 { write!(f, ", {} long", self.long) } else { Ok(()) }
    }
}

impl Rate {
    fn from(now: Instant, usual: Duration, drawn: u64) -> Rate {
        Rate { since: now, last: now, drawn, frames: 0, extra: 0, longest: Duration::ZERO, usual, long: 0, slow: Slow::default() }
    }

    /// Another frame, with so many draws since the start; what the last seconds were like, if it is time to say so.
    fn one(&mut self, now: Instant, drawn: u64) -> Option<Past> {
        let took = now.saturating_duration_since(self.last);
        // (The one it begins with took no time that anybody knows of.)
        self.frames += u32::from(now != self.since);
        self.last = now;
        self.longest = self.longest.max(took);
        self.long += u32::from(!self.usual.is_zero() && took > 2 * self.usual);
        let gone = now.saturating_duration_since(self.since);
        if gone < SAID || self.frames == 0 {
            return None;
        }
        let past = Past { frames: self.frames, extra: self.extra, gone, longest: self.longest, long: self.long, draws: drawn.saturating_sub(self.drawn) };
        *self = Rate { slow: std::mem::take(&mut self.slow), ..Rate::from(now, gone / past.frames, drawn) };
        Some(past)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f9_switching_providers_restarts_both_rates_but_keeps_graph_history() {
        use super::super::framegen::Generator::*;
        let history = Shown::new();
        for _ in 0..51 { history.present(Duration::from_millis(10), 1, None); }
        for _ in 0..10 { history.present(Duration::from_millis(50), 4, Some(Dlss(3))); }
        let (times, generated, count) = history.hud();
        assert_eq!((times.len(), count, generated), (60, 10, Some((4.0, "DLSS"))));
        let window = &times[times.len() - count..];
        assert_eq!(1000.0 * count as f32 * generated.unwrap().0 / window.iter().sum::<f32>(), 80.0);
        history.present(Duration::from_millis(16), 1, None);
        let (times, generated, count) = history.hud();
        assert_eq!((times.len(), count, generated), (61, 1, None));
    }

    #[test]
    fn f9_never_blends_rates_across_a_multiplier_change_or_missed_present() {
        use super::super::framegen::Generator::*;
        for (before, after, name) in [(Dlss(5), Dlss(1), "DLSS"), (Xess(3), Xess(1), "XeSS")] {
            let history = Shown::new();
            let show = |source, each| history.present(Duration::from_millis(16), each, Some(source));
            history.one(Duration::ZERO);
            for _ in 0..10 { show(before, 4); }
            show(after, 2);
            assert_eq!(history.hud().1, Some((2.0, name)));
            show(after, 1);
            assert_eq!(history.hud().1, Some((1.5, name)));
            history.end_run();
            let (graph, shown, n) = history.hud();
            assert_eq!((graph.len(), shown, n), (12, None, 0));
            show(after, 2);
            let (graph, shown, n) = history.hud();
            assert_eq!((graph.len(), shown, n), (13, Some((2.0, name)), 1));
        }
    }

    #[test]
    fn f9_counts_each_displayed_frame_in_the_engine_window() {
        use super::super::framegen::Generator::*;
        let history = Shown::new();
        let push = |count, source| history.present(Duration::from_micros(16667), count, source);
        push(1, None);
        for _ in 0..60 { push(2, Some(Fsr)); }
        for _ in 0..30 {
            push(2, Some(Fsr));
            push(1, Some(Fsr));
        }
        let (times, reading, recent) = history.hud();
        assert_eq!(recent, 60);
        assert_eq!(reading, Some((1.5, "FSR")));
        assert!((reading.unwrap().0 * 1000.0 / times[119] - 90.0).abs() < 0.01);
        assert!(times.iter().all(|&ms| ms == 16.667));
        push(2, Some(Fsr));
        assert_eq!(history.hud().1, Some((1.5, "FSR")));
        push(4, Some(Xess(3)));
        push(1, Some(Xess(3)));
        assert_eq!(history.hud().1, Some((2.5, "XeSS")));
        push(6, Some(Dlss(5)));
        assert_eq!(history.hud().1, Some((6.0, "DLSS")));
        push(1, None);
        assert_eq!(history.hud().1, None);
        push(1, Some(Fsr));
        assert_eq!(history.hud().1, Some((1.0, "FSR")));
    }

    #[test]
    fn the_rate_is_said_every_few_seconds_with_the_longest_frame() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut rate = Rate::from(start, Duration::ZERO, 700);
        // (Each frame has five draws.)
        let mut drawn = 700;
        let mut one = |rate: &mut Rate, now| {
            drawn += 5;
            rate.one(now, drawn).map(|past| (past.to_string(), past.frames, past.draws))
        };
        assert_eq!(one(&mut rate, start), None);
        // Twenty a second, one of them late. (Nobody knows yet what is usual.)
        let said: Vec<_> = (1..=97).map(|i| i * 50).chain([4990, 5000, 5050]).filter_map(|ms| one(&mut rate, at(ms))).collect();
        assert_eq!(said, [("19.8 fps, 50.5 ms a frame, the longest 140.0 ms".to_owned(), 99, 500)]);
        // The next count begins where that one ended, and knows what is usual.
        assert_eq!((rate.since, rate.frames, rate.usual), (at(5000), 1, Duration::from_millis(5000) / 99));
        let said: Vec<_> = [5140, 5200, 5310].into_iter().chain((7..=100).map(|i| 5010 + i * 50)).filter_map(|ms| one(&mut rate, at(ms))).collect();
        assert_eq!(said, [("19.6 fps, 51.1 ms a frame, the longest 110.0 ms, 1 long".to_owned(), 98, 490)]);
        assert_eq!(one(&mut rate, at(17000)), Some(("0.1 fps, 6990.0 ms a frame, the longest 6990.0 ms, 1 long".to_owned(), 1, 5)));
    }

    #[test]
    fn shown_rate_counts_generated_pictures_without_advancing_the_engine_clock() {
        let start = Instant::now();
        let mut rate = Rate::from(start, Duration::ZERO, 0);
        rate.extra = 2;
        let past = rate.one(start + Duration::from_secs(5), 0).unwrap();
        assert_eq!((past.frames, past.extra, rate.extra), (1, 2, 0));
        assert!(past.to_string().contains("0.6 fps shown (2 generated)"));
    }

    #[test]
    fn all_that_was_played_is_said_once_a_minute() {
        let mut play = Play::NONE;
        let mut some = |n: u32, ms: f64| (0..n).filter_map(|_| play.one(Duration::from_secs_f64(ms / 1000.0), Duration::from_millis(16))).collect::<Vec<_>>();
        // 960 of a thousand take 16 ms, 35 take 25, four 40 and one 150: 16.6 seconds of them.
        let mut thousand = || [some(960, 16.02), some(35, 25.02), some(4, 40.02), some(1, 150.0)].concat();
        assert_eq!([(); 3].map(|()| thousand().len()), [0; 3]);
        let said = thousand();
        assert_eq!(said.len(), 1, "{said:?}");
        let want = "played so far: 1.0 minutes, 3650 frames: half of them within 16.1 ms (62 fps), the slowest hundredth beyond 25.1 ms (40 fps), \
                    the slowest thousandth beyond 150.0 ms (7 fps); 15 took more than twice the usual, the longest 150 ms";
        // (How many frames a minute has is in the numbers above.)
        assert_eq!(said[0].split(" frames").nth(1).map(|t| t.split(';').next().unwrap()), Some(": half of them within 16.1 ms (62 fps), the slowest hundredth beyond 25.1 ms (40 fps), the slowest thousandth beyond 40.1 ms (25 fps)"), "{want}");
        assert!([(); 3].map(|()| thousand().len()) == [0; 3] && thousand().len() == 1);
        assert_eq!((play.within(1000), play.within(990), play.long), (100.1, 25.1, 8 * 5));
    }

    #[test]
    fn the_last_minute_is_kept_frame_by_frame() {
        let shown = Shown::new();
        let one = |ms| shown.one(Duration::from_millis(ms));
        assert!(shown.last_minute().is_empty());
        one(9000);
        assert!(shown.last_minute().is_empty(), "nobody knows how long the first took");
        [16, 17, 300].into_iter().for_each(one);
        assert_eq!(shown.last_minute(), [16.0, 17.0, 300.0]);
        // Seconds long each: no more of them than a minute has.
        (0..100).for_each(|_| one(7000));
        assert_eq!(shown.last_minute(), [7000.0; 9]);
        // Very fast ones: the last there is room for.
        (0..40_000).for_each(|i| one(1 + i / 39_999));
        let fast = shown.last_minute();
        assert_eq!((fast.len(), fast[0], fast[fast.len() - 1]), ((1 << 14) - 1, 1.0, 2.0));
    }

    #[test]
    fn what_is_usual_a_few_long_ones_do_not_change() {
        let shown = Shown::new();
        let some = |n, ms| (0..n).for_each(|_| shown.one(Duration::from_millis(ms)));
        some(30, 16);
        assert_eq!(shown.usual(), Duration::ZERO, "too few");
        some(1, 16);
        assert_eq!(shown.usual(), Duration::from_millis(16));
        some(20, 300);
        some(60, 17);
        assert_eq!(shown.usual(), Duration::from_millis(17));
        // It follows when they get longer for good.
        some(44, 40);
        assert_eq!(shown.usual(), Duration::from_millis(17));
        some(2, 40);
        assert_eq!(shown.usual(), Duration::from_millis(40));
    }

    #[test]
    fn who_waits_for_the_next_wakes_when_it_is_shown_or_late() {
        let _card_test = crate::d3d::tests::one_at_a_time();
        let shown = so_far();
        let began = Instant::now();
        assert_eq!(next(shown, Duration::from_millis(30)), None);
        assert!(began.elapsed() >= Duration::from_millis(30));
        let waits = std::thread::spawn(move || next(shown, Duration::from_secs(20)));
        std::thread::sleep(Duration::from_millis(20));
        SHOWN.one(Duration::from_millis(16));
        assert_eq!(waits.join().unwrap(), Some(shown + 1));
        assert_eq!(next(shown, Duration::ZERO), Some(shown + 1));
    }

    #[test]
    fn hdr_world_timer_resets_on_a_light_frame() {
        let timer = WorldTimer::default();
        assert_eq!(timer.elapsed(), None);
        timer.epoch.set(Instant::now() - Duration::from_secs(3)).unwrap();
        timer.since.store(1, Relaxed);
        timer.frame(500);
        assert!(timer.elapsed().unwrap() >= Duration::from_secs(2));
        timer.frame(499);
        assert_eq!(timer.elapsed(), None);
        timer.frame(1500);
        assert!(timer.since.load(Relaxed) > 1);
    }

    #[test]
    fn the_world_is_a_frame_of_many_draws() {
        let _card_test = crate::d3d::tests::one_at_a_time();
        for draws in [300, 900, 1899] {
            ends(draws);
            assert!(!world_drawn());
        }
        ends(2899);
        ends(2900);
        assert!(world_drawn());
        limit(Some(75));
        assert_eq!(most(), Some(75));
        limit(None);
        assert_eq!(most(), None);
    }
}
