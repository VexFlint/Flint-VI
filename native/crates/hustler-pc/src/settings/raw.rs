// VODKA Continued, 2026-12-28. Native ownership and reset of Beer raw reflections.
// Recovery follows larp-more-better via skuzadev, ba99c9c4 (GPL-3.0-or-later).
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/ba99c9c4ba671e2109edc50dba30d6b21823e895
//! One decision per launch. Never remove the title's filters without an
//! available replacement, or release DLSS before the filters have run again.

use super::{Opt, Target};
use crate::engine::reflections;
use crate::render::dlss;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::sync::atomic::{AtomicBool, Ordering::{Acquire, Release}};

#[path = "../../../../../crates/larp-hle/src/beer/title.rs"]
mod title;

static REQUEST: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static HELD: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<State> = Mutex::new(State::new());

const OVERDUE: u64 = 300;
const REPORT_LAG: u64 = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Off,
    Active,
    Requested,
    Raised,
    Restoring,
    Stopped,
}

#[derive(Clone, Copy)]
pub(crate) enum Receipt {
    Trace(u64),
    Filter(u64),
}

struct State {
    phase: Phase,
    reason: Option<&'static str>,
    waited: u64,
    presents: u64,
    resets: u64,
    reset_at: Option<u64>,
    era: u64,
    stock_at: Option<u64>,
    traced: bool,
    filtered: bool,
    overdue: bool,
}

impl State {
    const fn new() -> Self {
        Self {
            phase: Phase::Off, reason: None, waited: 0, presents: 0, resets: 0,
            reset_at: None, era: 0, stock_at: None, traced: false, filtered: false, overdue: false,
        }
    }

    fn stop(&mut self, why: &'static str) {
        if self.phase == Phase::Active {
            self.phase = Phase::Requested;
            self.reason = Some(why);
        }
    }

    fn begin(&mut self) -> bool {
        if self.phase == Phase::Restoring {
            self.reset_at.get_or_insert(self.presents);
        }
        matches!(self.phase, Phase::Requested | Phase::Raised) && !self.overdue
    }

    fn raised(&mut self) {
        if self.phase == Phase::Requested {
            self.phase = Phase::Raised;
        }
    }

    fn reset(&mut self) -> bool {
        // A reset already under way when a pass failed cannot end it.
        let turn = self.phase == Phase::Raised;
        if turn || self.phase == Phase::Restoring {
            self.phase = Phase::Restoring;
            self.resets += 1;
            self.reset_at = None;
            self.traced = false;
            self.discard_stock();
        }
        turn
    }

    fn discard_stock(&mut self) {
        self.stock_at = None;
        self.filtered = false;
    }

    fn receipt(&self, filter: bool) -> Option<Receipt> {
        if self.phase != Phase::Restoring || self.overdue {
            return None;
        }
        let since = if filter { self.stock_at } else { self.reset_at }?;
        if self.presents - since < REPORT_LAG {
            return None;
        }
        Some(if filter { Receipt::Filter(self.era) } else { Receipt::Trace(self.resets) })
    }

    fn completed(&mut self, receipt: Receipt) {
        match receipt {
            Receipt::Trace(reset) => self.traced |= reset == self.resets,
            Receipt::Filter(era) => self.filtered |= self.stock_at.is_some() && era == self.era,
        }
    }

    fn present(&mut self, stock: bool) -> bool {
        if self.overdue || !matches!(self.phase, Phase::Requested | Phase::Raised | Phase::Restoring) {
            return false;
        }
        self.presents += 1;
        if !stock || self.reset_at.is_none() {
            self.discard_stock();
        } else if self.stock_at.is_none() {
            self.era += 1;
            self.stock_at = Some(self.presents);
        }
        if self.filtered {
            self.phase = Phase::Stopped;
            return true;
        }
        // Only completed reflection traces count after reset. A menu can
        // present indefinitely without giving the stock filters any work.
        if self.reset_at.is_none() || self.traced {
            self.waited += 1;
            self.overdue = self.waited >= OVERDUE;
        }
        self.traced = false;
        false
    }
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn profile(opts: &mut [Opt], value: Option<bool>) {
    if let Some(o) = opts.iter_mut().find(|o| o.def.target == Target::RawReflections) {
        o.profile = value.map(usize::from);
    }
}

pub(super) fn enabled(opts: &[Opt]) -> bool {
    opts.iter().find(|o| o.def.target == Target::RawReflections).and_then(Opt::value) == Some(1.0)
}

pub(super) fn load(opts: &[Opt]) {
    REQUEST.store(enabled(opts), Release);
}

pub(crate) fn requested() -> bool {
    REQUEST.load(Acquire)
}

pub(crate) fn armed() -> bool {
    title::armed()
}

pub(crate) fn running() -> bool {
    ACTIVE.load(Acquire)
}

pub(super) fn held(target: Target) -> bool {
    matches!(target, Target::Upscaler | Target::RayReconstruction) && HELD.load(Acquire)
}

pub(super) fn hold_reason(opts: &[Opt]) -> &'static str {
    if state().overdue {
        return "Raw reflections failed and could not be switched off. Restart the game to change this.";
    }
    let raw = opts.iter().find(|o| o.def.target == Target::RawReflections);
    let pinned = raw.is_some_and(|o| o.env == Some(1.0));
    let saved = raw.is_some_and(|o| o.pick.or(o.profile).is_some_and(|i| o.def.choices[i].value == 1.0));
    match (pinned, saved) {
        (true, true) => "Remove LARP_RR_RAW, turn off Raw reflections and restart to change this.",
        (true, false) => "Remove LARP_RR_RAW and restart to change this.",
        (false, true) => "Stays on while Raw reflections run. Turn off Raw reflections and restart to change this.",
        (false, false) => "Stays on until you restart the game. Raw reflections are off from the next start.",
    }
}

pub(crate) fn notice() -> Option<&'static str> {
    let state = state();
    Some(match state.phase {
        Phase::Off => return state.reason,
        Phase::Active => "Active. DLSS and Ray Reconstruction stay on while they run.",
        Phase::Stopped => "Stopped for this run. The game's own filters are back.",
        _ if state.overdue => "The game's own filters did not come back. Restart the game.",
        _ => "A part of them failed. Switching to the game's own filters.",
    })
}

/// # Safety
/// The supported image has been verified, the reset hook installed and no
/// title thread is running. A fatal rollback error must abort startup.
pub(crate) unsafe fn install(base: usize, prepare: impl FnOnce() -> Result<(), &'static str>) -> Result<(), String> {
    if !requested() {
        return Ok(());
    }
    let refused = if !dlss::raw_ready() {
        Some("Not active. Needs DLSS with Ray Reconstruction and a working frame reset at startup.")
    } else if let Err(reason) = prepare() {
        Some(reason)
    } else {
        // SAFETY: see above. Reflections owns the three quality table rows.
        let result = unsafe { reflections::arm_raw(|full| title::install(base, full)) }?;
        match result {
            Ok(()) => None,
            Err("site_mismatch") => Some("The game's reflection settings differ. The game keeps filtering reflections."),
            Err(_) => Some("Could not install raw reflections. The game's own filters are intact."),
        }
    };
    if let Some(reason) = refused {
        state().reason = Some(reason);
        tracing::warn!(reason, "raw reflections unavailable");
    } else {
        state().phase = Phase::Active;
        HELD.store(true, Release);
        ACTIVE.store(true, Release);
    }
    Ok(())
}

pub(crate) fn stand_down(why: &'static str) {
    if running() {
        state().stop(why);
    }
}

pub(crate) fn frame_begins() -> bool {
    HELD.load(Acquire) && state().begin()
}

pub(crate) fn reset_requested() {
    state().raised();
}

pub(crate) fn frame_reset() {
    if HELD.load(Acquire) {
        let mut state = state();
        if state.reset() {
            title::turn_stock();
            ACTIVE.store(false, Release);
        }
    }
}

pub(crate) fn watching() -> bool {
    HELD.load(Acquire) && !running()
}

pub(crate) fn receipt(filter: bool) -> Option<Receipt> {
    if !watching() {
        return None;
    }
    let mut state = state();
    if !title::is_stock() {
        state.discard_stock();
    }
    state.receipt(filter)
}

/// The dispatch ran on the device. Recheck stock samples at present before
/// releasing either setting, even if the fence has already completed.
pub(crate) fn completed(receipt: Receipt) {
    let mut state = state();
    if !title::is_stock() {
        state.discard_stock();
    }
    state.completed(receipt);
}

pub(crate) fn presented() {
    if HELD.load(Acquire) {
        let mut state = state();
        if state.present(title::is_stock()) {
            HELD.store(false, Release);
            tracing::warn!("raw reflections stopped for this run. The game's own filters are back");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn restoring() -> State {
        let mut state = State { phase: Phase::Active, ..State::new() };
        state.stop("failed");
        assert!(!state.reset());
        // The picture budget prevented the first request from being written.
        assert!(state.begin());
        assert!(!state.reset());
        assert_eq!(state.phase, Phase::Requested);
        assert!(state.begin());
        state.raised();
        assert!(state.reset());
        assert!(!state.begin());
        state
    }

    fn stock_window(state: &mut State) -> Receipt {
        for _ in 0..=REPORT_LAG {
            assert!(state.receipt(true).is_none());
            assert!(!state.present(true));
        }
        state.receipt(true).unwrap()
    }

    #[test]
    fn a_new_reset_or_lost_samples_invalidates_the_filter_receipt() {
        let mut state = restoring();
        let old = stock_window(&mut state);
        let trace = state.receipt(false).unwrap();
        assert!(!state.reset());
        state.begin();
        let next = stock_window(&mut state);
        state.completed(trace);
        state.completed(old);
        assert!(!state.present(true));
        assert_eq!(state.waited, 0);
        assert!(!state.present(false));
        let current = stock_window(&mut state);
        state.completed(next);
        assert!(!state.present(true));
        state.completed(current);
        assert!(!state.present(false));
        let last = stock_window(&mut state);
        state.completed(last);
        assert!(state.present(true));
        assert_eq!(state.phase, Phase::Stopped);
        assert!(!state.present(true));
    }

    #[test]
    fn only_presents_with_completed_traces_can_time_out_after_reset() {
        let mut state = restoring();
        for _ in 0..2 * OVERDUE {
            assert!(!state.present(false));
        }
        assert!(!state.overdue);
        let filter = stock_window(&mut state);
        let trace = state.receipt(false).unwrap();
        for _ in 1..OVERDUE {
            state.completed(trace);
            state.completed(trace);
            assert!(!state.present(true));
        }
        assert!(!state.overdue);
        state.completed(trace);
        assert!(!state.present(true));
        assert!(state.overdue);
        state.completed(filter);
        assert!(!state.present(true));
    }

    #[test]
    fn a_second_failure_cannot_extend_the_initial_reset_deadline() {
        let mut state = State { phase: Phase::Active, ..State::new() };
        state.stop("first");
        assert!(state.begin());
        for _ in 0..OVERDUE {
            state.stop("next");
            state.present(false);
        }
        assert_eq!(state.reason, Some("first"));
        assert!(state.overdue);
        assert!(!state.begin());
    }
}
