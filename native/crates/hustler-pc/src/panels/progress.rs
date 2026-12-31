// VODKA Continued, 2026-12-28. Adapt skuzadev's startup cache check timer and line (2c71b272).
// VODKA Continued, 2026-12-28. Only show cache reclamation while a physical-memory pass is outstanding.
// VODKA Continued, 2026-12-28. Adapt skuzadev's background worker limits and feedback (3b8f25be, 47fa12ac).
// VODKA Continued, 2026-12-28. Adapt skuzadev's two-sample activity window and text (9ae1b881, 47fa12ac).
// VODKA Continued, 2026-12-28. Use the shared notice panels from ClemEsBot1 (6ada08ad).
// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Native version of the in-game batch rule
// from skuzadev on main (0585b408) and skuza-oss's hide setting (8c65543e).
//! Progress for the live pipeline queue. Pre-play has its own interactive window.
use crate::render::CacheProbe;
use crate::render::pipelines::{Pressure, ShaderWork};
use larp_overlay::Notice;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Batch {
    count: (u64, u64),
    loading: bool,
    detail: bool,
    pressure: Option<Pressure>,
    reclaiming: bool,
}

#[derive(Default)]
pub(super) struct Hidden {
    queue: bool,
    probe: bool,
}

#[derive(Default)]
pub(super) struct Progress {
    hidden: Hidden,
    elapsed: Option<u64>,
    pub(super) next: Option<Instant>,
    // Finished work as of the last observed empty queue.
    baseline: u64,
    finished: u64,
    last: ShaderWork,
    visible: Option<Batch>,
}

pub(super) fn hidden(desktop: bool, hide: &str, mode: &str) -> Hidden {
    let quiet = desktop
        || matches!(
            hide.trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "true" | "yes"
        )
        || matches!(
            mode.trim().to_ascii_lowercase().as_str(),
            "off" | "0"
        );
    Hidden { queue: quiet || mode.trim().eq_ignore_ascii_case("startup"), probe: quiet }
}

impl Progress {
    // Exclude work finished before the panels came online, as main does.
    pub(super) fn start(&mut self, hidden: Hidden, read: impl FnOnce() -> (u64, u64, ShaderWork)) {
        self.hidden = hidden;
        if !self.hidden.queue {
            self.baseline = read().0;
            self.finished = self.baseline;
        }
    }

    // Keep the current and previous interval, including under the batch
    // threshold. Failures advance the meter without reporting a cache hit.
    pub(super) fn tick(&mut self, now: Instant, read: impl FnOnce() -> (u64, u64, ShaderWork)) -> bool {
        self.sample(now, CacheProbe::current(), read)
    }

    fn sample(&mut self, now: Instant, probe: CacheProbe, read: impl FnOnce() -> (u64, u64, ShaderWork)) -> bool {
        if self.hidden.probe || self.next.is_some_and(|at| now < at) {
            return false;
        }
        let late = self.next.is_some_and(|at| now >= at + TICK);
        self.next = Some(now + TICK);
        let previous = self.elapsed;
        self.elapsed = if let CacheProbe::Checking(start) = probe {
            let seconds = now.saturating_duration_since(start).as_secs();
            (seconds != 0).then_some(seconds)
        } else {
            None
        };
        if self.hidden.queue {
            if probe == CacheProbe::Idle {
                self.next = None;
            }
            return previous != self.elapsed;
        }
        // Continue sampling the queue even while the timed line covers it.
        let (finished, waiting, work) = read();
        let reset = finished < self.finished;
        self.finished = finished;
        if waiting == 0 || reset {
            self.baseline = finished;
        }
        if late || reset {
            self.last = ShaderWork::default();
        }
        let loading = work.loading || self.last.loading;
        let building = work.building || self.last.building;
        self.last = if waiting == 0 { ShaderWork::default() } else { work };
        let done = finished - self.baseline;
        let total = done.saturating_add(waiting);
        let batch = (waiting != 0 && total >= 10).then_some(Batch {
            count: (done, total),
            loading,
            detail: loading && building,
            pressure: work.pressure,
            reclaiming: work.pressure.is_some_and(|p| !p.commit) && crate::render::pipelines::reclaiming(),
        });
        let changed = std::mem::replace(&mut self.visible, batch) != batch;
        previous != self.elapsed || (self.elapsed.is_none() && changed)
    }

    // Native counts work processed, including any failures, independently of F11.
    pub(super) fn notice(&self) -> Option<Notice> {
        if let Some(s) = self.elapsed {
            return Some(Notice::Progress {
                headline: "Checking the driver's shader cache".into(),
                detail: Some(format!("{}:{:02}, this can take over a minute", s / 60, s % 60)),
                done: None,
                warning: None,
            });
        }
        let batch = self.visible?;
        Some(Notice::Progress {
            headline: if batch.loading { "Loading shaders from the cache" } else { "Preparing shaders" }.into(),
            detail: batch.detail.then(|| "Preparing shaders".into()),
            done: Some(batch.count),
            warning: batch.pressure.map(|p| {
                if batch.reclaiming && !p.commit {
                    format!("Freeing shader cache memory, {} of {} workers for now", p.slots, p.workers)
                } else {
                    p.warning()
                }
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reclamation_never_claims_to_relieve_commit_pressure() {
        let mut p = Progress::default();
        for (commit, reclaiming, expected) in [
            (false, true, "Freeing shader cache memory, 1 of 6 workers for now"),
            (true, true, "Low on virtual memory, 1 of 6 workers"),
            (false, false, "Low on free RAM, 1 of 6 workers"),
        ] {
            p.visible = Some(Batch {
                count: (5, 10), loading: false, detail: false,
                pressure: Some(Pressure { commit, slots: 1, workers: 6 }), reclaiming,
            });
            assert!(matches!(p.notice(), Some(Notice::Progress { warning: Some(text), .. }) if text == expected));
        }
    }

    #[test]
    fn quiet_launches_do_not_poll_or_schedule_a_timer() {
        assert!(!hidden(false, "", "").queue);
        for (desktop, hide, mode) in [
            (true, "", ""),
            (false, "YES ", ""),
            (false, "1", ""),
            (false, "", "off"),
            (false, "", "0"),
        ] {
            let mut p = Progress::default();
            p.start(hidden(desktop, hide, mode), || panic!("hidden start"));
            assert!(!p.tick(Instant::now(), || panic!("hidden")));
            assert!(p.next.is_none());
        }
    }

    #[test]
    fn startup_only_times_the_actual_probe_and_stops_polling_on_exit() {
        let mut p = Progress::default();
        p.start(hidden(false, "", " STARTUP "), || panic!());
        let now = Instant::now();
        let mut tick = |seconds, probe| {
            let changed = p.sample(now + Duration::from_secs(seconds), probe, || panic!("queue hidden"));
            (changed, p.notice(), p.next.is_some())
        };
        assert_eq!(tick(0, CacheProbe::Pending), (false, None, true));
        assert_eq!(tick(10, CacheProbe::Checking(now + Duration::from_secs(10))), (false, None, true));
        assert_eq!(tick(77, CacheProbe::Checking(now + Duration::from_secs(10))), (true, Some(Notice::Progress {
            headline: "Checking the driver's shader cache".into(),
            detail: Some("1:07, this can take over a minute".into()),
            done: None, warning: None,
        }), true));
        assert_eq!(tick(78, CacheProbe::Idle), (true, None, false));
    }

    #[test]
    fn the_first_picture_can_arrive_late_in_a_probe() {
        let mut p = Progress::default();
        let start = Instant::now();
        let read = || (0, 0, ShaderWork::default());
        let probe = CacheProbe::Checking(start);
        for seconds in [12, 13] {
            assert!(p.sample(start + Duration::from_secs(seconds), probe, read));
            assert!(matches!(p.notice(), Some(Notice::Progress { detail: Some(text), .. })
                if text == format!("0:{seconds}, this can take over a minute")));
        }
    }

    #[test]
    fn brief_checks_never_flash_and_queue_updates_continue_under_long_checks() {
        let mut p = Progress::default();
        let t = Instant::now();
        let read = || (0, 12, ShaderWork::default());
        assert!(p.sample(t, CacheProbe::Checking(t), read));
        assert!(!p.sample(t + TICK * 3, CacheProbe::Idle, read));
        assert!(!p.sample(t + TICK * 4, CacheProbe::Checking(t + TICK * 4), read));
        assert!(!p.sample(t + TICK * 7, CacheProbe::Checking(t + TICK * 4), read));
        assert!(p.sample(t + TICK * 8, CacheProbe::Checking(t + TICK * 4), read));
        assert!(matches!(p.notice(), Some(Notice::Progress { done: None, .. })));
        assert!(!p.sample(t + TICK * 9, CacheProbe::Checking(t + TICK * 4), || (2, 10, ShaderWork::default())));
        assert!(p.sample(t + TICK * 10, CacheProbe::Idle, || (5, 7, ShaderWork::default())));
        assert!(matches!(p.notice(), Some(Notice::Progress { done: Some((5, 12)), .. })));
    }

    #[test]
    fn only_poll_when_due_and_clear_each_drained_batch() {
        let mut p = Progress::default();
        let t = Instant::now();
        p.start(Hidden::default(), || (95, 1, ShaderWork::default()));
        assert!(!p.tick(t, || (95, 1, ShaderWork::default())));
        assert!(!p.tick(t + TICK / 2, || panic!("early")));
        assert!(!p.tick(t + TICK, || (97, 7, ShaderWork::default())));
        assert!(p.tick(t + TICK * 2, || (98, 7, ShaderWork::default())));
        assert_eq!(p.visible.unwrap().count, (3, 10));
        assert!(!p.tick(t + TICK * 3, || (98, 7, ShaderWork::default())));
        assert!(p.tick(t + TICK * 4, || (102, 7, ShaderWork::default())));
        assert_eq!(p.visible.unwrap().count, (7, 14));
        assert!(p.tick(t + TICK * 5, || (109, 0, ShaderWork::default())));
        assert!(!p.tick(t + TICK * 6, || (109, 1, ShaderWork::default())));
        assert!(p.notice().is_none());
    }

    const LOAD: ShaderWork = ShaderWork { loading: true, building: false, pressure: None };
    const BUILD: ShaderWork = ShaderWork { loading: false, building: true, pressure: None };
    const IDLE: ShaderWork = ShaderWork { loading: false, building: false, pressure: None };

    #[test]
    fn worker_limits_refresh_even_when_no_job_has_finished() {
        let mut p = Progress::default();
        let t = Instant::now();
        let limited = |commit| ShaderWork { pressure: Some(Pressure { commit, slots: 2, workers: 6 }), ..LOAD };
        p.start(Hidden::default(), || (10, 12, IDLE));
        assert!(p.tick(t, || (10, 12, limited(true))));
        assert!(matches!(p.notice(), Some(Notice::Progress { warning: Some(text), .. }) if text == "Low on virtual memory, 2 of 6 workers"));
        assert!(p.tick(t + TICK, || (10, 12, limited(false))));
        assert!(matches!(p.notice(), Some(Notice::Progress { warning: Some(text), .. }) if text == "Low on free RAM, 2 of 6 workers"));
        assert!(p.tick(t + TICK * 2, || (10, 12, LOAD)));
        assert!(matches!(p.notice(), Some(Notice::Progress { warning: None, .. })));
        assert!(p.tick(t + TICK * 3, || (22, 0, limited(true))));
        assert!(p.notice().is_none());
    }

    #[test]
    fn activity_changes_the_card_even_if_the_counts_stand_still() {
        let mut p = Progress::default();
        let t = Instant::now();
        p.start(Hidden::default(), || (30, 1, BUILD));
        assert!(!p.tick(t, || (31, 7, LOAD)));
        assert!(p.tick(t + TICK, || (32, 8, BUILD)));
        let mixed = Notice::Progress {
            headline: "Loading shaders from the cache".into(),
            detail: Some("Preparing shaders".into()),
            done: Some((2, 10)),
            warning: None,
        };
        assert_eq!(p.notice(), Some(mixed.clone()));
        assert!(!p.tick(t + TICK * 2, || (32, 8, LOAD)));
        assert_eq!(p.notice(), Some(mixed));
        assert!(p.tick(t + TICK * 3, || (32, 8, IDLE)));
        assert!(matches!(p.notice(), Some(Notice::Progress { headline, detail: None, .. })
            if headline == "Loading shaders from the cache"));
        assert!(p.tick(t + TICK * 4, || (32, 8, IDLE)));
        assert!(matches!(p.notice(), Some(Notice::Progress { headline, detail: None, .. })
            if headline == "Preparing shaders"));
        assert!(!p.tick(t + TICK * 5, || (32, 8, BUILD)));
    }

    #[test]
    fn old_loads_do_not_survive_start_drain_a_late_tick_or_counter_reset() {
        let mut p = Progress::default();
        let t = Instant::now();
        p.start(Hidden::default(), || (44, 0, LOAD));
        assert!(p.tick(t, || (44, 10, IDLE)));
        assert!(!p.visible.unwrap().loading);
        assert!(p.tick(t + TICK, || (45, 9, LOAD)));
        assert!(p.visible.unwrap().loading);
        assert!(p.tick(t + TICK * 3, || (45, 9, IDLE)));
        assert!(!p.visible.unwrap().loading);
        assert!(p.tick(t + TICK * 4, || (54, 0, LOAD)));
        assert!(p.notice().is_none());
        assert!(p.tick(t + TICK * 5, || (54, 10, IDLE)));
        assert!(!p.visible.unwrap().loading);
        assert!(p.tick(t + TICK * 6, || (58, 6, LOAD)));
        assert!(p.tick(t + TICK * 7, || (55, 10, IDLE)));
        assert_eq!(p.visible.unwrap(), Batch { count: (0, 10), loading: false, detail: false, pressure: None, reclaiming: false });
    }

    #[test]
    fn live_batches_use_the_normal_progress_card() {
        let mut p = Progress::default();
        let t = Instant::now();
        assert!(p.tick(t, || (0, 12, ShaderWork::default())));
        assert!(matches!(p.notice(), Some(Notice::Progress { done: Some((0, 12)), .. })));
        assert!(p.tick(t + TICK, || (6, 6, ShaderWork { loading: false, building: true, pressure: None })));
        assert_eq!(p.notice(), Some(Notice::Progress {
            headline: "Preparing shaders".into(), detail: None, done: Some((6, 12)), warning: None,
        }));
    }
}
