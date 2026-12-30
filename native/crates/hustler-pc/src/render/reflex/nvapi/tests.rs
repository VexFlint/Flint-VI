// VODKA Continued, 2026-12-28. Adapt skuzadev's Normal Reflex tests (ec055d6b) to Native.
use std::collections::VecDeque;

use super::*;

#[test]
fn cpu_sleep_policy_never_takes_the_sleep_from_generation_or_a_limit() {
    for (value, policy) in
        [("", CpuSleep::Auto), (" AUTO ", CpuSleep::Auto), ("0", CpuSleep::Auto), ("Always", CpuSleep::Always), ("never", CpuSleep::Never)]
    {
        assert_eq!(parse_cpu_sleep(value), policy, "{value}");
    }
    for policy in [CpuSleep::Auto, CpuSleep::Always, CpuSleep::Never] {
        assert!(should_sleep(policy, true, true) && should_sleep(policy, false, true));
    }
    assert!(should_sleep(CpuSleep::Auto, false, false) && !should_sleep(CpuSleep::Auto, true, false));
    assert!(should_sleep(CpuSleep::Always, true, false) && !should_sleep(CpuSleep::Never, false, false));
}

/// A frame that waits for nothing.
const FREE: Load = Load { gpu_wait_us: 0, present_us: 400, paced_us: 0 };

/// The frames until `state` changes with the card `busy`, at most `most`.
fn until(state: &mut CpuBound, load: Load, busy: u64, most: u32) -> Option<(u32, Change)> {
    (1..=most).find_map(|n| state.frame(load, Some(busy), false).map(|to| (n, to)))
}

/// A state that went without the sleep just now.
fn begun() -> CpuBound {
    let mut s = CpuBound::new();
    assert_eq!(until(&mut s, FREE, 50, 40), Some((CALM_FRAMES, Change::Begins)));
    s
}

/// Full reports up to frame `newest`, each `active` of 25,000 us, as a
/// frame sent in pieces: the card's first and last work are far apart.
fn reports(newest: u64, active: u32) -> [FrameReport; REPORTS] {
    std::array::from_fn(|i| {
        let frame = newest + 1 + i as u64 - REPORTS as u64;
        let gpu_end = 1_000_000 + frame * 25_000;
        FrameReport {
            frame,
            gpu_start: gpu_end - 24_500,
            gpu_end,
            gpu_active_us: active,
            gpu_frame_us: 25_000,
            ..FrameReport::ZERO
        }
    })
}

#[test]
fn latency_results_match_the_header_byte_for_byte() {
    assert_eq!(size_of::<LatencyResults>(), 8 + 64 * 240 + 32);
    assert_eq!(version::<LatencyResults>(), 1 << 16 | 15_400);
    // The busy fields of the newest report, by their place in memory.
    let mut results = LatencyResults { version: 0, reports: [FrameReport::ZERO; REPORTS], reserved: [0; 32] };
    results.reports[63].gpu_active_us = 0x1234_5678;
    results.reports[63].gpu_frame_us = 0x0BAD_CAFE;
    // SAFETY: inside the structure, at fields of this type.
    let word = |at: usize| unsafe { (&raw const results).cast::<u8>().add(at).cast::<u32>().read() };
    assert_eq!(word(8 + 63 * 240 + 112), 0x1234_5678);
    assert_eq!(word(8 + 63 * 240 + 116), 0x0BAD_CAFE);
}

#[test]
fn auto_line_distinguishes_unavailable_timings_from_zero_percent() {
    let share = |sum, usable| DriverShare { sum, usable }.to_string();
    assert_eq!(share(0, 0), "unavailable");
    assert_eq!(share(0, 1), "0%");
    assert_eq!(share(111, 2), "55%");
    assert_eq!(share(400, 4), "100%");
}

#[test]
fn busy_share_is_active_time_whatever_the_span_of_a_split_frame() {
    // 98 % of the frame lies between the first and the last piece.
    assert_eq!(gpu_busy(&reports(200, 8_750), 0, 203, 203), Ok(Reading { busy: 35, newest: 200, behind: 3 }));
    assert_eq!(gpu_busy(&reports(200, 24_250), 0, 200, 200), Ok(Reading { busy: 97, newest: 200, behind: 0 }));
    // Overlapping frames never give more than a whole card.
    assert_eq!(gpu_busy(&reports(200, 40_000), 0, 200, 200).map(|r| r.busy), Ok(100));
    // Only the newest reports count, each by its length.
    let mut mixed = reports(200, 25_000);
    for (r, frame) in mixed[REPORTS - SHARE_FRAMES..].iter_mut().zip([10_000, 10_000, 10_000, 70_000].into_iter().cycle()) {
        (r.gpu_active_us, r.gpu_frame_us) = (5_000, frame);
    }
    assert_eq!(gpu_busy(&mixed, 0, 200, 200).map(|r| r.busy), Ok(20));
}

fn rtss(counter: usize) -> FrameReport {
    FrameReport { frame: 0x5254_5353_0000_0000 | counter as u64, ..FrameReport::ZERO }
}

fn interleaved(newest: u64, active: u32) -> [FrameReport; REPORTS] {
    let own = reports(newest, active);
    let mut mixed = [FrameReport::ZERO; REPORTS];
    for (i, pair) in mixed.chunks_exact_mut(2).rev().enumerate() {
        pair[0] = rtss(REPORTS / 2 - i);
        pair[1] = own[REPORTS - 1 - i];
        pair[1].gpu_frame_us = 1;
    }
    mixed
}

#[test]
fn interleaved_markers_measure_only_our_gpu_intervals() {
    let mut mixed = interleaved(200, 5_000);
    assert_eq!(gpu_busy(&mixed, 0, 203, 203), Ok(Reading { busy: 20, newest: 200, behind: 3 }));
    // With just four reports the oldest end anchors the other three.
    mixed[REPORTS - 7].gpu_active_us = 25_000;
    mixed[REPORTS - 1].gpu_active_us = 20_000;
    mixed[REPORTS - 1].gpu_frame_us = 0;
    assert_eq!(gpu_busy(&mixed, 196, 200, 200).map(|r| r.busy), Ok(40));
}

#[test]
fn gpu_work_split_between_game_and_overlay_counts_toward_the_same_interval() {
    let mut mixed = interleaved(200, 5_000);
    for pair in mixed.chunks_exact_mut(2) {
        pair[0].gpu_end = pair[1].gpu_end - 5_000;
        pair[0].gpu_start = pair[0].gpu_end - 18_000;
        pair[0].gpu_active_us = 18_000;
    }
    // Three complete intervals, each 23 ms busy of 25 ms. The overlay
    // work before the first game end belongs to the previous interval.
    assert_eq!(gpu_busy(&mixed, 196, 200, 200).map(|r| r.busy), Ok(92));
}

#[test]
fn overlay_reports_repeating_game_ends_do_not_count_twice() {
    let mut mixed = interleaved(200, 5_000);
    for pair in mixed.chunks_exact_mut(2) {
        pair[0] = FrameReport { frame: pair[0].frame, ..pair[1] };
    }
    assert_eq!(gpu_busy(&mixed, 0, 200, 200).map(|r| r.busy), Ok(20));
}

#[test]
fn issued_frames_waiting_for_present_are_neither_finished_nor_foreign() {
    let mut pending = reports(202, 5_000);
    for r in &mut pending {
        r.gpu_frame_us = 12_500;
    }
    // Keep the clean driver spans. Mistaking pending numbers for an
    // overlay would switch to 25 ms end deltas and report 20% instead.
    assert_eq!(gpu_busy(&pending, 0, 200, 202), Ok(Reading { busy: 40, newest: 200, behind: 0 }));
    assert_eq!(gpu_busy(&pending, 197, 200, 202), Err(Unread::Few));

    // Even with an overlay, work credited to an in-flight number
    // cannot count toward the share of the frames already presented.
    pending[REPORTS - 1] = rtss(1);
    pending[REPORTS - 2].gpu_end = pending[REPORTS - 3].gpu_end - 1;
    pending[REPORTS - 2].gpu_start = pending[REPORTS - 2].gpu_end - 5_000;
    assert_eq!(gpu_busy(&pending, 196, 200, 202).map(|r| r.busy), Ok(20));
}

#[test]
fn overlay_work_outside_the_measured_span_or_without_times_is_ignored() {
    let mut mixed = interleaved(200, 5_000);
    let anchor = mixed[REPORTS - 7].gpu_end;
    let last = mixed[REPORTS - 1].gpu_end;
    for end in [anchor - 1, anchor, last + 1] {
        mixed[REPORTS - 2] = FrameReport {
            gpu_end: end,
            gpu_start: end - 20_000,
            gpu_active_us: 20_000,
            ..rtss(32)
        };
        assert_eq!(gpu_busy(&mixed, 196, 200, 200).map(|r| r.busy), Ok(20));
    }
    mixed[REPORTS - 2].gpu_end = last - 1;
    mixed[REPORTS - 2].gpu_start = 0;
    assert_eq!(gpu_busy(&mixed, 196, 200, 200).map(|r| r.busy), Ok(20));
}

#[test]
fn the_share_goes_back_only_as_far_as_good_reports_do() {
    // The newest four full, the others at a fifth.
    let mut jitter = reports(200, 5_000);
    for r in &mut jitter[REPORTS - WINDOW..] {
        r.gpu_active_us = 25_000;
    }
    let busy = |reports: &[FrameReport; REPORTS], since| gpu_busy(reports, since, 200, 200).map(|r| r.busy);
    assert_eq!(busy(&jitter, 0), Ok(40));
    // Frames from before the mode was given do not count.
    assert_eq!(busy(&jitter, 196), Ok(100));
    assert_eq!(busy(&jitter, 192), Ok(60));
    // Nor anything from a bad report back.
    let spoils: [fn(&mut FrameReport); 3] = [|r| r.gpu_start = 0, |r| r.gpu_frame_us = 0, |r| r.frame = 197];
    for spoil in spoils {
        let mut bad = jitter;
        spoil(&mut bad[REPORTS - WINDOW - 1]);
        assert_eq!(busy(&bad, 0), Ok(100));
    }
}

#[test]
fn reports_that_say_nothing_sure_give_no_busy_share() {
    let good = reports(200, 5_000);
    assert_eq!(gpu_busy(&[FrameReport::ZERO; REPORTS], 0, 200, 200), Err(Unread::Few));
    assert!(gpu_busy(&good, 0, 200 + STALE, 200 + STALE).is_ok());
    assert_eq!(gpu_busy(&good, 0, 201 + STALE, 201 + STALE), Err(Unread::Stale(STALE + 1)));
    // Frames from before the mode was turned on again.
    assert_eq!(gpu_busy(&good, 197, 201, 201), Err(Unread::Few));
    assert!(gpu_busy(&good, 196, 201, 201).is_ok());
    let spoils: [fn(&mut FrameReport); 5] = [
        // An end alone is no time on the card.
        |r| r.gpu_start = 0,
        |r| r.gpu_active_us = 0,
        |r| r.gpu_frame_us = 0,
        |r| r.gpu_end = r.gpu_start,
        |r| (r.gpu_active_us, r.gpu_start, r.gpu_end) = (0, 0, 0),
    ];
    for spoil in spoils {
        for at in REPORTS - WINDOW..REPORTS {
            let mut bad = good;
            spoil(&mut bad[at]);
            assert_eq!(gpu_busy(&bad, 0, 200, 200), Err(Unread::Untimed));
        }
    }
}

#[test]
fn an_unknown_card_keeps_or_returns_the_sleep() {
    let mut s = CpuBound::new();
    assert!((0..2000).all(|_| s.frame(FREE, None, false).is_none()));
    assert_eq!(s.kept[Keeps::Unread as usize], 2000);
    assert_eq!(begun().frame(FREE, None, false), Some(Change::Ends(Keeps::Unread)));
}

#[test]
fn reports_are_read_at_every_fourth_frame_and_at_once_after_a_reset() {
    let mut w = Watch::new();
    let due: Vec<bool> = (0..9).map(|_| w.due()).collect();
    assert_eq!(due, [true, false, false, false, true, false, false, false, true]);
    w.reading = Ok(Reading { busy: 10, newest: 70, behind: 1 });
    w.reset(3, 77);
    assert!(w.due());
    assert_eq!((w.generation, w.reading, w.since), (3, Err(Unread::Not), 77));
}

#[test]
fn only_our_reports_must_be_in_order() {
    let good = reports(200, 5_000);
    let window = |frames: [u64; WINDOW], presented| {
        let mut reports = good;
        for (r, frame) in reports[REPORTS - WINDOW..].iter_mut().zip(frames) {
            r.frame = frame;
        }
        gpu_busy(&reports, 0, presented, presented)
    };
    // A frame that was never presented leaves its number out.
    assert!(window([195, 197, 198, 200], 201).is_ok());
    for frames in [[200, 199, 198, 197], [197, 199, 198, 200], [197, 198, 198, 200], [200; 4], [201, 198, 199, 200]] {
        assert_eq!(window(frames, 201), Err(Unread::Disordered), "{frames:?}");
    }
    // No particular overlay signature is needed. Here the last
    // presented number is also the last number issued.
    assert_eq!(window([197, 198, 199, 200], 199).unwrap().newest, 199);
    assert_eq!(window([197, 198, 199, u64::MAX], 200).unwrap().newest, 199);
    assert_eq!(gpu_busy(&good, 0, 100, 100), Err(Unread::Foreign));
    assert_eq!(window([199, rtss(1).frame, 198, 200], 200), Err(Unread::Disordered));
    assert_eq!(window([198, rtss(1).frame, 198, 200], 200), Err(Unread::Disordered));
}

#[test]
fn foreign_tail_leaves_the_newest_game_report_and_its_age_intact() {
    let mut mixed = reports(200, 5_000);
    for (i, r) in mixed[REPORTS - WINDOW..].iter_mut().enumerate() {
        *r = rtss(i + 1);
    }
    assert_eq!(gpu_busy(&mixed, 0, 200, 200), Ok(Reading { busy: 20, newest: 196, behind: 4 }));
    assert_eq!(gpu_busy(&mixed, 0, 197 + STALE, 197 + STALE), Err(Unread::Stale(STALE + 1)));
    assert_eq!(gpu_busy(&mixed, 193, 200, 200), Err(Unread::Foreign));
    assert_eq!(gpu_busy(&std::array::from_fn(rtss), 0, 200, 200), Err(Unread::Foreign));
}

#[test]
fn foreign_markers_cannot_hide_missing_or_reversed_game_times() {
    let mut mixed = reports(200, 5_000);
    mixed[REPORTS - 1] = rtss(1);
    let spoils: [fn(&mut FrameReport); 3] = [|r| r.gpu_active_us = 0, |r| r.gpu_end = 0, |r| r.gpu_start = 0];
    for spoil in spoils {
        for at in REPORTS - 1 - WINDOW..REPORTS - 1 {
            let mut bad = mixed;
            spoil(&mut bad[at]);
            assert_eq!(gpu_busy(&bad, 0, 200, 200), Err(Unread::Foreign));
        }
    }
    for back in [0, 1] {
        let mut bad = mixed;
        bad[REPORTS - 3].gpu_end = bad[REPORTS - 2].gpu_end + back;
        assert_eq!(gpu_busy(&bad, 0, 200, 200), Err(Unread::Foreign));
    }
}

thread_local! {
    /// What [`told`] answers: the newest report's frame, and each
    /// frame's active microseconds of 25,000.
    static TELLS: std::cell::Cell<(u64, u32)> = const { std::cell::Cell::new((0, 0)) };
    /// The modes [`told`] was given, low latency and boost, and the
    /// status it answers them with.
    static MODES: std::cell::RefCell<Vec<(u8, u8)>> = const { std::cell::RefCell::new(Vec::new()) };
    static MODE_STATUS: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

/// A driver whose reports are [`TELLS`].
fn told() -> Api {
    unsafe extern "C" fn mode(_: *mut c_void, mode: *mut SleepMode) -> i32 {
        // SAFETY: the caller's structure.
        let mode = unsafe { &*mode };
        assert_eq!((mode.version, mode.use_markers, mode.minimum_interval_us), (0x1_002C, 1, 0));
        MODES.with_borrow_mut(|modes| modes.push((mode.low_latency, mode.boost)));
        MODE_STATUS.get()
    }
    unsafe extern "C" fn sleep(_: *mut c_void) -> i32 {
        0
    }
    unsafe extern "C" fn marker(_: *mut c_void, _: *mut Marker) -> i32 {
        0
    }
    unsafe extern "C" fn latency(_: *mut c_void, results: *mut LatencyResults) -> i32 {
        let (newest, active) = TELLS.get();
        // SAFETY: the caller's structure.
        unsafe { (*results).reports = reports(newest, active) };
        0
    }
    Api { device: 0, set_sleep_mode: mode, sleep, marker, latency: Some(latency) }
}

/// Presents frame `n` of `stamp`'s generation, with a driver whose
/// newest report is `newest`, at a fifth of the card's time.
fn present(w: &mut Watch, stamp: Stamp, n: u64, newest: u64) -> Option<Change> {
    TELLS.set((newest, 5_000));
    w.frame(&told(), FREE, false, || Stamp { presented: n, ..stamp })
}

/// A watch in a stretch without the sleep, at its frame 232.
fn without_sleep(stamp: Stamp) -> Watch {
    let mut w = Watch::new();
    let begins: Vec<u64> = (201..=232).filter(|&n| present(&mut w, stamp, n, n - 1).is_some()).collect();
    assert_eq!(begins, [232]);
    assert!(w.bound.without.is_some());
    w
}

const FIRST: Stamp = Stamp { generation: 1, since: 0, presented: 0 };

#[test]
fn with_an_overlay_auto_pauses_sleep_only_while_game_times_are_usable() {
    unsafe extern "C" fn latency(_: *mut c_void, results: *mut LatencyResults) -> i32 {
        let (newest, active) = TELLS.get();
        // SAFETY: the caller's structure.
        unsafe { (*results).reports = interleaved(newest, active) };
        0
    }
    let api = Api { latency: Some(latency), ..told() };
    let mut watch = Watch::new();
    let mut frame = |presented, active| {
        TELLS.set((presented - 1, active));
        watch.frame(&api, FREE, false, || Stamp { presented, ..FIRST })
    };
    let last = 200 + u64::from(CALM_FRAMES);
    assert!((201..last).all(|n| frame(n, 5_000).is_none()));
    assert_eq!(frame(last, 5_000), Some(Change::Begins));
    assert_eq!(frame(last + 1, 0), Some(Change::Ends(Keeps::Unread)));
    assert_eq!(watch.reading, Err(Unread::Foreign));
}

#[test]
fn a_mode_given_again_between_two_presents_starts_the_watch_anew() {
    // Off and on, or another boost: both only show in the generation.
    let mut w = without_sleep(FIRST);
    let again = Stamp { generation: 3, since: 233, presented: 0 };
    // The driver's reports still end with a frame from before.
    assert_eq!(present(&mut w, again, 234, 233), None);
    assert_eq!((w.generation, w.since, w.reading), (3, 233, Err(Unread::Few)));
    assert!(w.bound.without.is_none() && w.bound.calm == 0);
    // Only a whole window of frames from after counts.
    for n in 235..=238 {
        assert_eq!(present(&mut w, again, n, n - 1), None);
    }
    assert_eq!((w.reading, w.bound.calm), (Ok(Reading { busy: 20, newest: 237, behind: 1 }), 1));
    // A mode given with the same numbers is a generation of its own.
    assert_eq!(present(&mut w, Stamp { generation: 4, ..again }, 239, 238), None);
    assert_eq!((w.generation, w.bound.calm), (4, 1));
}

#[test]
fn a_reading_under_way_while_the_mode_changes_is_dropped() {
    let mut w = without_sleep(FIRST);
    TELLS.set((232, 5_000));
    // The first frame at which the reports are read again.
    assert_eq!(w.next, 0);
    let asked = std::cell::Cell::new(0);
    let change = w.frame(&told(), FREE, false, || {
        asked.set(asked.get() + 1);
        if asked.get() == 1 {
            Stamp { presented: 233, ..FIRST }
        } else {
            Stamp { generation: 3, since: 234, presented: 233 }
        }
    });
    assert_eq!((change, asked.get()), (None, 2));
    assert_eq!((w.generation, w.since, w.reading), (3, 234, Err(Unread::Not)));
    assert!(w.bound.without.is_none() && w.bound.calm == 0 && w.due());
}

#[test]
fn a_cached_reading_ages_at_every_frame_between_two_calls() {
    let mut w = without_sleep(FIRST);
    // The driver answers with the same frame from here on. The stretch
    // outlasts that only up to the limit, also between two calls.
    let newest = w.seen;
    let ends: Vec<_> = (233..=300).filter_map(|n| present(&mut w, FIRST, n, newest).map(|to| (n, to))).collect();
    assert_eq!(ends, [(newest + STALE + 1, Change::Ends(Keeps::Unread))]);
    // One call, then frame numbers that run ahead before the next.
    let mut w = Watch::new();
    present(&mut w, FIRST, 201, 200);
    assert_eq!((w.reading.map(|r| r.behind), w.bound.calm), (Ok(1), 1));
    present(&mut w, FIRST, 201 + STALE, 200);
    assert_eq!((w.next, w.reading, w.bound.calm), (2, Err(Unread::Stale(STALE + 1)), 0));
}

#[test]
fn reports_that_do_not_go_on_never_begin_a_stretch() {
    let mut w = Watch::new();
    for n in 201..=400 {
        assert_eq!(present(&mut w, FIRST, n, 200), None, "{n}");
        assert!(w.bound.calm <= WINDOW as u32, "{n}");
    }
    // Nor do reports that go back.
    let mut w = Watch::new();
    for n in 201..=300 {
        assert_eq!(present(&mut w, FIRST, n, 400 - n), None, "{n}");
    }
    // The first call counts, the second finds the same frame.
    let mut w = Watch::new();
    for n in 201..=205 {
        present(&mut w, FIRST, n, 200);
    }
    assert_eq!((w.reading, w.bound.calm), (Err(Unread::Frozen(200)), 0));
    // With new reports it begins after the usual count.
    let begins: Vec<u64> = (206..=250).filter(|&n| present(&mut w, FIRST, n, n - 1).is_some()).collect();
    assert_eq!(begins, [208 + u64::from(CALM_FRAMES)]);
}

#[test]
fn a_driver_without_reports_or_that_refuses_them_gives_no_reading() {
    unsafe extern "C" fn mode(_: *mut c_void, _: *mut SleepMode) -> i32 {
        0
    }
    unsafe extern "C" fn sleep(_: *mut c_void) -> i32 {
        0
    }
    unsafe extern "C" fn marker(_: *mut c_void, _: *mut Marker) -> i32 {
        0
    }
    unsafe extern "C" fn refuses(_: *mut c_void, results: *mut LatencyResults) -> i32 {
        // SAFETY: the caller's structure. Filled, and still refused.
        unsafe { (*results).reports = reports(200, 5_000) };
        -9
    }
    unsafe extern "C" fn empty(_: *mut c_void, results: *mut LatencyResults) -> i32 {
        // SAFETY: the caller's structure.
        i32::from(unsafe { (*results).version } != 0x1_3C28)
    }
    let mut api = Api { device: 0, set_sleep_mode: mode, sleep, marker, latency: None };
    let mut w = Watch::new();
    w.read(&api, 200);
    assert_eq!((w.reading, w.readings), (Err(Unread::NoFunction), 0));
    api.latency = Some(refuses);
    w.read(&api, 200);
    assert_eq!(w.reading, Err(Unread::Refused(-9)));
    // What the refused call left is not taken for the next one's.
    api.latency = Some(empty);
    w.read(&api, 200);
    assert_eq!(w.reading, Err(Unread::Few));
    assert_eq!((w.readings, w.usable), (2, 0));
}

#[test]
fn cpu_bound_frames_drop_the_sleep_and_a_busy_card_returns_it() {
    let mut s = begun();
    // Between the two thresholds it stays as it is.
    assert_eq!(until(&mut s, FREE, 92, 1000), None);
    assert_eq!(until(&mut s, FREE, 96, 1000), Some((BUSY_FRAMES, Change::Ends(Keeps::GpuBusy))));
    assert_eq!(until(&mut s, FREE, 92, 1000), None);
    // A GPU-bound frame under the driver's sleep: nothing waits for it.
    assert_eq!(until(&mut CpuBound::new(), FREE, 97, 2000), None);
}

#[test]
fn one_waiting_frame_returns_the_sleep_at_once_and_restarts_the_count() {
    for (waited, why) in [
        (Load { gpu_wait_us: 2_000, ..FREE }, Keeps::GpuWait),
        (Load { paced_us: 2_000, ..FREE }, Keeps::Cap),
    ] {
        let mut s = begun();
        assert_eq!(s.frame(waited, Some(50), false), Some(Change::Ends(why)));
        // A wait every few frames never lets it go again.
        for _ in 0..200 {
            assert_eq!(until(&mut s, FREE, 50, CALM_FRAMES - 1), None);
            assert_eq!(s.frame(waited, Some(50), false), None);
        }
    }
}

#[test]
fn the_frame_cap_ends_a_stretch_without_a_longer_wait_for_the_next() {
    // The menu at its cap, as a run logged it.
    let capped = Load { paced_us: 2_270, ..FREE };
    let mut s = CpuBound::new();
    for _ in 0..20 {
        assert_eq!(until(&mut s, FREE, 25, 40), Some((CALM_FRAMES, Change::Begins)));
        assert_eq!(s.frame(capped, Some(25), false), Some(Change::Ends(Keeps::Cap)));
        assert_eq!(s.need, CALM_FRAMES);
    }
    // At the cap with a busy card, the card is the reason.
    let mut s = begun();
    assert_eq!(s.frame(capped, Some(97), false), Some(Change::Ends(Keeps::GpuBusy)));
    assert_eq!(s.need, 2 * CALM_FRAMES);
    // A wait for the card costs the next stretch too.
    let mut s = begun();
    assert!(s.frame(Load { gpu_wait_us: 2_000, ..FREE }, Some(25), false).is_some());
    assert_eq!(s.need, 2 * CALM_FRAMES);
}

#[test]
fn presents_held_by_the_screen_keep_the_sleep() {
    let blocked = Load { present_us: 6_000, ..FREE };
    assert_eq!(until(&mut CpuBound::new(), blocked, 50, 1000), None);
    assert_eq!(until(&mut begun(), blocked, 50, 10).map(|r| r.1), Some(Change::Ends(Keeps::Present)));
}

#[test]
fn generation_or_a_limit_returns_the_sleep_without_a_penalty() {
    let mut s = CpuBound::new();
    assert!((0..1000).all(|_| s.frame(FREE, Some(40), true).is_none()));
    assert_eq!(until(&mut s, FREE, 40, 40), Some((CALM_FRAMES, Change::Begins)));
    assert_eq!(s.frame(FREE, Some(40), true), Some(Change::Ends(Keeps::Pacing)));
    assert_eq!(s.need, CALM_FRAMES);
}

#[test]
fn a_scene_at_the_edge_of_both_limits_switches_ever_less() {
    // Idle under the sleep, busy without it: the worst case.
    let mut s = CpuBound::new();
    let mut switches = 0;
    for _ in 0..10_000 {
        let busy = if s.without.is_some() { 97 } else { 70 };
        switches += u32::from(s.frame(FREE, Some(busy), false).is_some());
    }
    assert_eq!(s.need, CALM_MOST);
    assert!(switches < 160, "{switches}");
    // A long stretch clears it.
    assert!(until(&mut s, FREE, 50, 2 * CALM_MOST).is_some() || s.without.is_some());
    until(&mut s, FREE, 50, SHORT_STRETCH + 1);
    assert_eq!(s.need, CALM_FRAMES);
}

#[test]
fn a_busy_card_has_to_last_but_a_wait_does_not() {
    let mut s = begun();
    // Busy readings with one between them that is not.
    for _ in 0..50 {
        assert_eq!(until(&mut s, FREE, 99, BUSY_FRAMES - 1), None);
        assert_eq!(until(&mut s, FREE, 95, 1), None);
    }
    assert_eq!(s.need, CALM_FRAMES);
    assert_eq!(until(&mut s, FREE, 99, BUSY_FRAMES), Some((BUSY_FRAMES, Change::Ends(Keeps::GpuBusy))));
    // Any wait, a pacer or no reading ends it at the first frame, also
    // while the card is not known to stay busy.
    let blocked = Load { present_us: 20_000, ..FREE };
    for (load, busy, held, why) in [
        (Load { gpu_wait_us: 2_000, ..FREE }, Some(99), false, Keeps::GpuBusy),
        (Load { gpu_wait_us: 2_000, ..FREE }, Some(80), false, Keeps::GpuWait),
        (blocked, Some(99), false, Keeps::GpuBusy),
        (blocked, Some(80), false, Keeps::Present),
        (Load { paced_us: 2_000, ..FREE }, Some(80), false, Keeps::Cap),
        (FREE, Some(99), true, Keeps::Pacing),
        (FREE, None, false, Keeps::Unread),
    ] {
        assert_eq!(begun().frame(load, busy, held), Some(Change::Ends(why)));
    }
}

#[test]
fn a_longer_wait_eases_unless_the_card_stays_busy() {
    let most = || CpuBound { need: CALM_MOST, ..CpuBound::new() };
    // The card at its limit, unknown, waited for or capped: no easing.
    let mut s = most();
    assert_eq!(until(&mut s, FREE, 98, 5_000), None);
    assert!((0..5_000).all(|_| s.frame(FREE, None, false).is_none()));
    assert_eq!(until(&mut s, Load { gpu_wait_us: 2_000, ..FREE }, 50, 5_000), None);
    assert_eq!(until(&mut s, Load { paced_us: 2_000, ..FREE }, 50, 5_000), None);
    assert_eq!(s.need, CALM_MOST);
    // Shares that never stay low for long enough: eased all the same.
    let mut s = most();
    let begins = (1..=1_000).find(|n| s.frame(FREE, Some(if n % 40 == 0 { 90 } else { 82 }), false).is_some());
    assert!(begins.is_some_and(|n| n <= 2 * EASE_FRAMES + 2 * 40), "{begins:?}");
}

#[test]
fn a_card_the_sleep_holds_under_its_limit_does_not_switch_back_and_forth() {
    // With the sleep some 90 % and now and then less, without it full.
    let mut s = CpuBound::new();
    let mut changes = Vec::new();
    for n in 0..20_000 {
        let busy = match n % 100 {
            _ if s.without.is_some() => 98,
            0..40 => 86,
            _ => 92,
        };
        changes.extend(s.frame(FREE, Some(busy), false));
    }
    assert_eq!(changes, [Change::Begins, Change::Ends(Keeps::GpuBusy)]);
    assert_eq!(s.need, 2 * CALM_FRAMES);
}

/// [`Watch`] on a driver that reports each frame by itself, as the card
/// and the processor made it.
struct Route {
    w: Watch,
    presented: u64,
}

thread_local! {
    static REPORTED: std::cell::RefCell<VecDeque<FrameReport>> = const { std::cell::RefCell::new(VecDeque::new()) };
}

impl Route {
    fn new() -> Self {
        REPORTED.take();
        Self { w: Watch::new(), presented: 0 }
    }

    /// `frames` more, each with its length and the card's active time in
    /// microseconds by its place. The newest report is of the frame
    /// before the one presented. The changes these frames made, by place.
    fn drive(&mut self, frames: u64, of: impl Fn(u64) -> (u32, u32)) -> Vec<(u64, Change)> {
        unsafe extern "C" fn latency(_: *mut c_void, results: *mut LatencyResults) -> i32 {
            REPORTED.with_borrow(|reported| {
                for (i, r) in reported.iter().enumerate() {
                    // SAFETY: the caller's structure.
                    unsafe { (*results).reports[REPORTS - reported.len() + i] = *r };
                }
            });
            0
        }
        let api = Api { latency: Some(latency), ..told() };
        let mut changes = Vec::new();
        for n in 1..=frames {
            self.presented += 1;
            let presented = self.presented;
            let stamp = || Stamp { generation: 1, since: 0, presented };
            changes.extend(self.w.frame(&api, FREE, false, stamp).map(|change| (n, change)));
            let (gpu_frame_us, gpu_active_us) = of(n);
            let gpu_end = 1_000_000 + presented * 25_000;
            REPORTED.with_borrow_mut(|reported| {
                if reported.len() == REPORTS {
                    reported.pop_front();
                }
                reported.push_back(FrameReport {
                    frame: presented,
                    gpu_start: gpu_end - 24_500,
                    gpu_end,
                    gpu_active_us,
                    gpu_frame_us,
                    ..FrameReport::ZERO
                });
            });
        }
        changes
    }
}

/// Frames of 20 ms the card limits, and of 25 ms at 82 % of its time.
const CARD: (u32, u32) = (20_000, 19_600);
const PROCESSOR: (u32, u32) = (25_000, 20_500);

/// [`PROCESSOR`]'s frames, 6 ms shorter or longer in turn, with four in a
/// row at 99 % of the card every `every` frames.
fn jitter(every: u64) -> impl Fn(u64) -> (u32, u32) {
    move |n| match (n % every, n % 2) {
        (0..4, _) => (20_700, 20_500),
        (_, 0) => (22_000, 18_000),
        _ => (28_000, 22_000),
    }
}

#[test]
fn a_cpu_bound_route_with_short_busy_spikes_stays_without_the_sleep() {
    for every in [40, 90, 171] {
        let mut r = Route::new();
        let begins = r.drive(200, jitter(every));
        assert!(matches!(begins[..], [(n, Change::Begins)] if n <= 100), "{begins:?}");
        // Minutes of it, with a spike seen whole by a call now and then.
        assert_eq!(r.drive(10_000, jitter(every)), []);
        assert_eq!(r.w.bound.need, CALM_FRAMES);
    }
}

#[test]
fn a_burst_of_under_half_a_second_does_not_return_the_sleep() {
    for every in [97, 98, 99, 100] {
        let mut r = Route::new();
        r.drive(200, |_| PROCESSOR);
        // Long enough to fill the share, not to stay there.
        let mut most = 0;
        for _ in 0..40 {
            assert_eq!(r.drive(18, |_| CARD), []);
            most = most.max(r.w.reading.unwrap().busy);
            assert_eq!(r.drive(every - 18, |_| PROCESSOR), []);
        }
        assert!(most >= BUSY_PERCENT[1], "{most}");
    }
}

#[test]
fn a_card_at_its_limit_has_the_sleep_back_within_a_second_and_keeps_it() {
    let mut r = Route::new();
    // From the start: never without it.
    assert_eq!(r.drive(5_000, |_| CARD), []);
    assert!(matches!(r.drive(400, |_| PROCESSOR)[..], [(_, Change::Begins)]));
    let ends = r.drive(5_000, |_| CARD);
    // 50 frames are a second.
    assert!(matches!(ends[..], [(n, Change::Ends(Keeps::GpuBusy))] if (16..=40).contains(&n)), "{ends:?}");
}

#[test]
fn one_long_frame_never_takes_the_sleep_from_a_card_at_its_limit() {
    // 200 ms in which the card did one frame's work, every few seconds.
    for at in 0..4 {
        let hitches = |n: u64| if n % 101 == at { (200_000, 19_600) } else { CARD };
        assert_eq!(Route::new().drive(5_000, hitches), []);
    }
}

#[test]
fn a_route_back_from_the_card_to_the_processor_is_not_held_back() {
    let mut r = Route::new();
    r.drive(400, |_| PROCESSOR);
    // Short stretches, each ended by a busy card: the longest wait.
    for _ in 0..8 {
        r.drive(60, |_| CARD);
        r.drive(CALM_MOST.into(), |_| PROCESSOR);
    }
    r.drive(500, |_| CARD);
    assert!(r.w.bound.without.is_none());
    assert_eq!(r.w.bound.need, CALM_MOST);
    let begins = r.drive(600, jitter(90));
    assert!(matches!(begins[..], [(n, Change::Begins)] if n <= 300), "{begins:?}");
    r.drive(SHORT_STRETCH.into(), jitter(90));
    assert_eq!(r.w.bound.need, CALM_FRAMES);
    // One busy scene of ten seconds costs far less.
    r.drive(500, |_| CARD);
    let begins = r.drive(600, |_| PROCESSOR);
    assert!(matches!(begins[..], [(n, Change::Begins)] if n <= 60), "{begins:?}");
}

#[test]
fn switching_fsr_off_between_presents_keeps_sleep_until_the_pair_retires() {
    let pairs = Pairs::default();
    let tick = || should_sleep(CpuSleep::Never, true, pairs.held(|| false));
    assert!(!tick());
    let show = |fail| -> Result<(), ()> {
        let (_, _guard) = pairs.begin(|| (Some(framegen::Generator::Fsr), framegen::Owner::Plain));
        assert!(std::thread::scope(|s| s.spawn(tick).join().unwrap()));
        if fail { return Err(()); }
        // Another snapshot without a pair cannot release this one.
        let (_, next) = pairs.begin(|| (None, framegen::Owner::Plain));
        assert!(next.is_none() && tick());
        Ok(())
    };
    assert!(show(false).is_ok());
    assert!(!tick());
    assert!(show(true).is_err());
    assert!(!tick());
    assert!(pairs.held(|| true));
}

#[test]
fn a_device_pause_follows_the_mode_the_driver_accepted() {
    let mut state = Session { stamp: FIRST, ..Session::default() };
    let api = told();
    MODES.with_borrow_mut(Vec::clear);
    MODE_STATUS.set(-1);
    assert!(state.pace(&api, true, CpuSleep::Auto, 1, false));
    MODE_STATUS.set(0);
    assert!(!state.pace(&api, true, CpuSleep::Auto, 1, false));
    assert!(!state.pace(&api, true, CpuSleep::Auto, 1, false));
    MODE_STATUS.set(-1);
    assert!(!state.pace(&api, true, CpuSleep::Never, 1, true));
    MODE_STATUS.set(0);
    assert!(state.pace(&api, true, CpuSleep::Never, 1, true));
    assert!(state.pace(&api, true, CpuSleep::Auto, 2, false));
    MODES.with_borrow(|modes| assert_eq!(modes, &[(0, 0), (0, 0), (1, 1), (1, 1)]));
}

#[test]
fn reapplying_a_mode_invalidates_a_late_verdict_without_reusing_frame_ids() {
    let mut state = Session::default();
    state.start();
    let first = state.stamp.generation;
    let api = told();
    assert!(!state.pace(&api, false, CpuSleep::Auto, first, false));
    state.start();
    assert_ne!(state.stamp.generation, first);
    assert!(state.pace(&api, false, CpuSleep::Auto, first, false));
    state.shown(5, 13);
    state.shown(3, 11);
    assert_eq!(state.stamp.presented, 5);
}
