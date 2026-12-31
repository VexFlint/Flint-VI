// VODKA Continued, 2026-12-28. Beer by Foxhound via larp-more-better v0.8.1.
// Adapted from crates/larp-gpu/src/rrraw for Native. See native/NOTICE.md.
// Lone SR fallback by Sanjxz, https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/30de2d7bd496e9162cd894ff878fd63fa9dbac42
// SPDX-License-Identifier: GPL-3.0-or-later
//! A recorded RR evaluation, a submitted list, its fence and an actual
//! display are four different events. The largest output wins a frame.
//! Normal's Beer state judges three presents behind, allowing late fences.
use super::*;
use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};

const LAG: u64 = 3;
const LATE: u64 = 32;
const FAILING: u32 = 300;
const UNFILTERED: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Held,
    Menu,
    Unfiltered,
    Flawed,
    Served,
}

pub(super) struct Picture {
    frame: Frame,
    size: [u32; 2],
    stamp: Option<ID3D12Resource>,
    matched: AtomicBool,
    ticket: Arc<Ticket>,
}

impl Picture {
    pub fn complete(&self) {
        let Some(result) = &self.stamp else { return };
        let read = D3D12_RANGE { Begin: 0, End: 4 };
        let mut data = std::ptr::null_mut();
        // SAFETY: called after the list's own queue fence. The distance pass
        // wrote exactly one mismatch dword on its first group.
        unsafe {
            if result.Map(0, Some(&read), Some(&mut data)).is_ok() {
                let ok = !data.is_null() && data.cast::<u32>().read_unaligned() == 0;
                result.Unmap(0, Some(&D3D12_RANGE::default()));
                self.matched.store(ok, Release);
            }
        }
    }

    fn area(&self) -> u64 {
        u64::from(self.size[0]) * u64::from(self.size[1])
    }
}

#[derive(Default)]
struct Shown {
    number: u64,
    menu: bool,
    opaque: Vec<Arc<Ticket>>,
    picture: Option<Arc<Picture>>,
}

impl Shown {
    fn consider(&mut self, picture: &Arc<Picture>) {
        if self.picture.as_ref().is_none_or(|old| old.area() <= picture.area()) {
            self.picture = Some(picture.clone());
        }
    }

    fn outcome(&self) -> Option<Outcome> {
        if self.menu {
            return Some(Outcome::Menu);
        }
        let Some(picture) = &self.picture else {
            return Some(Outcome::Held);
        };
        if self.opaque.iter().all(|ticket| ticket.ran() == Some(false)) {
            return Some(Outcome::Held);
        }
        if !self.opaque.iter().any(|ticket| ticket.ran() == Some(true)) || picture.ticket.ran() != Some(true) {
            return None;
        }
        Some(if picture.stamp.is_none() {
            Outcome::Unfiltered
        } else if picture.matched.load(Acquire) {
            Outcome::Served
        } else {
            Outcome::Flawed
        })
    }
}

#[derive(Default)]
struct History {
    generation: u64,
    number: u64,
    queued: Shown,
    shown: VecDeque<Shown>,
    cleaned: bool,
    unfiltered: u32,
    failing: u32,
}

static HISTORY: Mutex<Option<History>> = Mutex::new(None);

fn history<T>(run: impl FnOnce(&mut History) -> T) -> T {
    let mut locked = HISTORY.lock().unwrap_or_else(PoisonError::into_inner);
    let history = locked.get_or_insert_with(History::default);
    let generation = GENERATION.load(Acquire);
    if history.generation != generation {
        *history = History {
            generation,
            ..Default::default()
        };
    }
    run(history)
}

impl History {
    fn judge(&mut self, outcome: Outcome) -> Option<&'static str> {
        self.unfiltered = if outcome == Outcome::Unfiltered {
            self.unfiltered + 1
        } else {
            0
        };
        self.failing = if matches!(outcome, Outcome::Unfiltered | Outcome::Flawed) {
            self.failing + 1
        } else {
            0
        };
        self.cleaned |= outcome == Outcome::Served;
        if self.cleaned && self.unfiltered >= UNFILTERED {
            Some("Ray Reconstruction did not run for ten consecutive reflection frames.")
        } else if self.failing >= FAILING {
            Some("Raw reflection inputs remained incomplete for too many frames.")
        } else {
            None
        }
    }

    fn show(&mut self, ok: bool, menu: bool) -> Option<&'static str> {
        let mut current = std::mem::take(&mut self.queued);
        if !ok {
            return None;
        }
        self.number += 1;
        current.number = self.number;
        current.menu = menu;
        self.shown.push_back(current);
        while let Some(front) = self.shown.front() {
            let age = self.number - front.number;
            if age < LAG {
                break;
            }
            let outcome = match front.outcome() {
                Some(outcome) => outcome,
                None if age < LATE => break,
                None => Outcome::Held,
            };
            self.shown.pop_front();
            if let Some(why) = self.judge(outcome) {
                return Some(why);
            }
        }
        None
    }
}

impl Flight {
    pub fn picture(&mut self, frame: Frame, request: rr::Request, guide: Option<&rr::raw::Guide>) {
        let stamp = guide
            .filter(|g| g.frame == frame && g.evaluated.load(Acquire))
            .map(|g| g.mismatch.clone());
        self.picture = Some(Arc::new(Picture {
            frame,
            size: request.output,
            stamp,
            matched: AtomicBool::new(false),
            ticket: self.ticket.clone(),
        }));
    }

    pub fn submitted(&self, queue: usize) {
        self.ticket.submitted(queue);
        if self.opaque.is_empty() && self.picture.is_none() {
            return;
        }
        history(|state| {
            for (frame, ticket) in &self.opaque {
                if frame.current() {
                    state.queued.opaque.push(ticket.clone());
                }
            }
            if let Some(picture) = &self.picture
                && queue == 0
                && picture.frame.current()
            {
                state.queued.consider(picture);
            }
        });
    }
}

pub(in crate::render) fn presented(ok: bool) {
    if ok {
        crate::settings::raw_presented();
    }
    if crate::settings::raw_running() {
        let failure = history(|state| state.show(ok, !crate::render::frames::world_drawn()));
        if let Some(reason) = failure {
            crate::settings::stand_down_raw(reason);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_largest_output_wins_even_with_a_smaller_render_size() {
        let frame = Frame::now(1);
        let mut shown = Shown::default();
        let picture = |size, output| {
            let mut work = Flight::default();
            let request = rr::Request { size, output, reset: false, jitter: [0.0; 2] };
            work.picture(frame, request, None);
            work.picture.unwrap()
        };
        let first = picture([1920, 1080], [3840, 2160]);
        let last = picture([1280, 720], [3840, 2160]);
        let smaller = picture([2560, 1440], [2560, 1440]);
        for view in [&first, &last, &smaller] {
            shown.consider(view);
        }
        assert!(Arc::ptr_eq(shown.picture.as_ref().unwrap(), &last));
    }

    #[test]
    fn lone_sr_has_no_raw_success_and_gaps_break_a_failure_run() {
        let mut history = History::default();
        assert_eq!(history.judge(Outcome::Unfiltered), None);
        assert!(!history.cleaned);
        assert_eq!(history.judge(Outcome::Served), None);
        for gap in [Outcome::Held, Outcome::Menu] {
            for _ in 0..9 {
                assert_eq!(history.judge(Outcome::Unfiltered), None);
            }
            assert_eq!(history.judge(gap), None);
        }
        for _ in 0..9 {
            assert_eq!(history.judge(Outcome::Unfiltered), None);
        }
        assert!(history.judge(Outcome::Unfiltered).is_some());
    }

    #[test]
    fn discarded_or_unfenced_lists_never_prove_a_clean_present() {
        let mut history = History::default();
        assert_eq!(history.show(false, false), None);
        assert!(history.shown.is_empty());
        let ticket = Arc::new(Ticket::default());
        let picture = Picture {
            ticket: ticket.clone(),
            frame: Frame::now(2),
            size: [32, 32],
            stamp: None,
            matched: AtomicBool::new(false),
        };
        let shown = Shown {
            number: 2,
            opaque: vec![ticket.clone()],
            picture: Some(Arc::new(picture)),
            menu: false,
        };
        ticket.submitted(0);
        assert_eq!(shown.outcome(), None);
        ticket.0.store(COMPLETE, Release);
        assert_eq!(shown.outcome(), Some(Outcome::Unfiltered));
        ticket.0.store(EMPTY, Release);
        assert_eq!(shown.outcome(), Some(Outcome::Held));
        assert!(!ticket.precedes(&ticket, false));
        assert!(!ticket.precedes(&Ticket::default(), false));
    }
}
