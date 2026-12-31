// VODKA Continued, 2026-12-27. Report partial or missing DRED history without guessing a pass.
//! What is known of a card that stopped answering: why, and with `LARP_D3D12_DRED=1` the address it could not read, what lies there, and what
//! it was at. (`LARP_D3D12_DRED=faults`: the address alone, which costs next to nothing.)
//!
//! The runtime then keeps the kinds of the commands of each list and how many of them the card has finished, but not whose they are. So each
//! piece of our work has a marker in front of it, and what the markers stand for is kept here: the n-th marker in what the runtime kept of a
//! list is the n-th name of ours.
//! Hardware mode keeps DRED's history without adding per-command markers.
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::recorder::Open;

/// So many names are told of a list that stopped, from the last one before the commands the card was at.
const NAMES: usize = 40;

/// The names of the markers of each list, by the list's address, from when it was recorded last.
static LISTS: Mutex<BTreeMap<usize, Vec<String>>> = Mutex::new(BTreeMap::new());

fn lists() -> MutexGuard<'static, BTreeMap<usize, Vec<String>>> {
    LISTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the runtime keeps the commands. (`super::card` switches it on, before there is a device.)
pub(super) fn breadcrumbs() -> bool {
    kept().breadcrumbs()
}

/// Full diagnostics additionally name commands and retain each list's marker table.
pub(crate) fn on() -> bool {
    kept().markers()
}

/// Whether it keeps what it can say of an address the card could not read.
pub(crate) fn watched() -> bool {
    kept() != Record::Off
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Record {
    Off,
    Faults,
    Hardware,
    Full,
}

impl Record {
    fn breadcrumbs(self) -> bool {
        matches!(self, Self::Hardware | Self::Full)
    }

    fn markers(self) -> bool {
        self == Self::Full
    }
}

fn record(value: Option<&str>) -> Record {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("" | "0" | "off") => Record::Off,
        Some("faults") => Record::Faults,
        Some("hw") => Record::Hardware,
        Some(_) => Record::Full,
    }
}

fn kept() -> Record {
    static KEPT: OnceLock<Record> = OnceLock::new();
    *KEPT.get_or_init(|| record(std::env::var("LARP_D3D12_DRED").ok().as_deref()))
}

/// What follows in the list is this.
pub(super) fn mark(open: &mut Open, name: String) {
    // (A text nobody reads, as the runtime wants one: two letters of 16 bits, the second its end.)
    const TEXT: [u16; 2] = [b'.' as u16, 0];
    // SAFETY: a list that is being recorded; the text is copied.
    unsafe { open.list.SetMarker(0, Some(TEXT.as_ptr().cast()), 4) };
    open.crumbs.push(name);
}

/// The list is about to run.
pub(super) fn sent(open: &mut Open) {
    if on() {
        lists().insert(open.list.as_raw() as usize, std::mem::take(&mut open.crumbs));
    }
}

/// Who can say what lies at one of the card's addresses.
type Where = Box<dyn Fn(u64) -> Option<String> + Send + Sync>;
static WHERE: OnceLock<Where> = OnceLock::new();

/// `says` is asked what lies at the address a card could not read.
pub(crate) fn ask(says: Where) {
    let _ = WHERE.set(says);
}

/// All that is known of a device that is gone, for the end of a message.
pub(crate) fn told(device: &ID3D12Device) -> String {
    let mut text = String::new();
    // SAFETY: a plain query.
    if let Err(why) = unsafe { device.GetDeviceRemovedReason() } {
        let _ = write!(text, "; the card's device is gone: {why}");
    }
    if watched() {
        text += &fault(device);
    }
    if breadcrumbs() {
        text += &lists_of(device);
    }
    text
}

/// The address the card could not read, what is there now, and what was there and went lately.
fn fault(device: &ID3D12Device) -> String {
    let Ok(kept) = device.cast::<ID3D12DeviceRemovedExtendedData>() else { return "; the runtime keeps nothing".into() };
    // SAFETY: what the runtime kept is there as long as the device; the nodes are walked as they are linked, their names end with a nought.
    unsafe {
        let found = match kept.GetPageFaultAllocationOutput() {
            Ok(found) if found.PageFaultVA != 0 => found,
            Ok(_) => return "; no address it could not read".into(),
            Err(e) => return format!("; nothing of an address it could not read ({e})"),
        };
        let mut text = format!("; it could not read {:#x}", found.PageFaultVA);
        if let Some(what) = WHERE.get().and_then(|says| says(found.PageFaultVA)) {
            let _ = write!(text, ": {what}");
        }
        for (what, mut node) in [("there now", found.pHeadExistingAllocationNode), ("gone lately", found.pHeadRecentFreedAllocationNode)] {
            let mut all = Vec::new();
            while let Some(n) = node.as_ref()
                && all.len() < 12
            {
                let name = if n.ObjectNameW.is_null() { "without a name".into() } else { n.ObjectNameW.to_string().unwrap_or_default() };
                all.push(format!("{name} (kind {})", n.AllocationType.0));
                node = n.pNext;
            }
            let _ = write!(text, "; {what}: {}", if all.is_empty() { "nothing".into() } else { all.join(", ") });
        }
        text
    }
}

/// What the runtime kept of our lists the card did not finish.
fn lists_of(device: &ID3D12Device) -> String {
    let kept = match device.cast::<ID3D12DeviceRemovedExtendedData>() {
        Ok(kept) => kept,
        Err(e) => return format!("; DRED breadcrumbs unavailable ({e})"),
    };
    // SAFETY: the device owns the linked nodes, their counters and the retained command histories throughout the query.
    unsafe {
        match kept.GetAutoBreadcrumbsOutput() {
            Ok(crumbs) => progress(crumbs.pHeadAutoBreadcrumbNode, &lists()),
            Err(e) => format!("; DRED breadcrumb query failed ({e})"),
        }
    }
}

/// # Safety
/// The chain, non-null counters and histories must be live DRED output from the same device.
unsafe fn progress(mut node: *const D3D12_AUTO_BREADCRUMB_NODE, lists: &BTreeMap<usize, Vec<String>>) -> String {
    if node.is_null() {
        return "; DRED returned no command lists".into();
    }

    let mut text = String::new();
    let (mut complete, mut zero, mut unknown, mut partial) = (0, 0, 0, 0);
    let (mut waiting, mut over, mut midway) = (0, 0, 0);
    // SAFETY: nodes and their non-null counters belong to the chain above.
    while let Some(n) = unsafe { node.as_ref() } {
        node = n.pNext;
        let count = n.BreadcrumbCount as usize;
        // SAFETY: a single counter in the node, if present.
        let Some(&done) = (unsafe { n.pLastBreadcrumbValue.as_ref() }) else {
            unknown += 1;
            continue;
        };
        let done = done as usize;
        let names = n.pCommandList.as_ref().and_then(|l| lists.get(&(l.as_raw() as usize)));
        if done > count {
            unknown += 1;
        } else if done == count {
            complete += 1;
            over += usize::from(names.is_some());
        } else if done == 0 {
            zero += 1;
            waiting += usize::from(names.is_some());
        } else {
            partial += 1;
            midway += usize::from(names.is_some());
            let _ = write!(text, "; DRED list: {done} of {count} commands completed");
            // DRED retains only the last 65,536 operations. A wrapped history cannot be matched to our markers from the start.
            if count > 65_536 {
                text += ", history wrapped";
            } else if n.pCommandHistory.is_null() {
                text += ", no command history";
            } else {
                // SAFETY: the history has not wrapped, and done is strictly within its count.
                let history = unsafe { std::slice::from_raw_parts(n.pCommandHistory, count) };
                let _ = write!(text, ", {}", at(history, names.map_or(&[], Vec::as_slice), done));
            }
        }
    }
    // Hardware breadcrumbs have no marker table to identify our own lists.
    if midway + waiting + over != 0 {
        let _ = write!(text, "; of the PC renderer's lists {midway} stopped midway, {waiting} had not begun, {over} were over");
    }
    let _ = write!(text, "; DRED lists: {partial} partial, {complete} complete, {zero} without progress, {unknown} with unknown progress");
    text
}

/// The work around the next recorded operation. Progress alone cannot identify the cause of a fault.
fn at(history: &[D3D12_AUTO_BREADCRUMB_OP], names: &[String], done: usize) -> String {
    let barrier = |op: &D3D12_AUTO_BREADCRUMB_OP| *op == D3D12_AUTO_BREADCRUMB_OP_RESOURCEBARRIER || *op == D3D12_AUTO_BREADCRUMB_OP_BARRIER;
    let marker = |op: &&D3D12_AUTO_BREADCRUMB_OP| **op == D3D12_AUTO_BREADCRUMB_OP_SETMARKER;
    // A list can have been recorded again since this history was captured. Reject inconsistent marker tables.
    let marked = history[..=done].iter().filter(marker).count();
    if marked == 0 || marked + history[done + 1..].iter().filter(marker).count() != names.len() {
        return format!("next recorded op {} (no matching marker)", history[done].0);
    }
    let from = history[..done].iter().rposition(barrier).map_or(0, |b| b + 1);
    let to = history[done..].iter().position(barrier).map_or(history.len(), |b| (done + b).max(done + 1));
    // The marker in front of the first of them stands for it, wherever it is.
    let first = history[..from].iter().filter(marker).count().saturating_sub(1);
    let here = marked - 1;
    let last = history[..to].iter().filter(marker).count();
    let mut text = format!("commands {from}..{to} between barriers, next recorded op {} of \"{}\"; there:", history[done].0, names[here]);
    for (i, name) in names.iter().enumerate().take(last).skip(first.max(here.saturating_sub(NAMES / 2))).take(NAMES) {
        let _ = write!(text, " [{i}{} {name}]", if i == here { " HERE" } else { "" });
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_diagnostics_are_distinct_from_named_markers() {
        for (value, faults, history, markers) in [
            (None, false, false, false),
            (Some(" 0 "), false, false, false),
            (Some(""), false, false, false),
            (Some("OFF"), false, false, false),
            (Some("faults"), true, false, false),
            (Some(" HW "), true, true, false),
            (Some("1"), true, true, true),
            (Some("full"), true, true, true),
        ] {
            let mode = record(value);
            assert_eq!((mode != Record::Off, mode.breadcrumbs(), mode.markers()), (faults, history, markers), "{value:?}");
        }
    }

    #[test]
    fn the_name_of_the_command_the_card_was_at_is_found() {
        const M: D3D12_AUTO_BREADCRUMB_OP = D3D12_AUTO_BREADCRUMB_OP_SETMARKER;
        const D: D3D12_AUTO_BREADCRUMB_OP = D3D12_AUTO_BREADCRUMB_OP_DISPATCH;
        const B: D3D12_AUTO_BREADCRUMB_OP = D3D12_AUTO_BREADCRUMB_OP_BARRIER;
        let names: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        let history = [M, D, B, M, D, M, D, D, B, M, D];
        // At the second dispatch of "c", which "b" may still run beside; the markers' own places count as what they stand for.
        for done in [6, 7] {
            let says = at(&history, &names, done);
            assert!(says.contains("commands 3..8") && says.contains("of \"c\"") && says.contains("[1 b] [2 HERE c]") && !says.contains(" d]"), "{says}");
        }
        assert!(at(&history, &names, 10).contains("[3 HERE d]"));
        // A barrier between a marker and its command: the name is still told.
        assert!(at(&[M, B, D, D], &names[..1], 2).contains("[0 HERE a]"));
    }

    #[test]
    fn a_later_marker_cannot_name_an_earlier_operation() {
        let dispatch = D3D12_AUTO_BREADCRUMB_OP_DISPATCH;
        let ops = [dispatch, D3D12_AUTO_BREADCRUMB_OP_BARRIER, D3D12_AUTO_BREADCRUMB_OP_SETMARKER, dispatch];
        let names = ["later".to_string()];
        assert!(!at(&ops, &names, 1).contains("later"));
        assert!(at(&ops, &names, 3).contains("[0 HERE later]"));
        assert!(!at(&ops, &["old".into(), "extra".into()], 3).contains("old"));
        assert!(at(&ops, &[], 3).contains("no matching marker"));
    }

    #[test]
    fn full_diagnostics_keep_progress_even_without_names_or_history() {
        let ops = [D3D12_AUTO_BREADCRUMB_OP_DISPATCH; 2];
        let lists = BTreeMap::new();
        let mut node = D3D12_AUTO_BREADCRUMB_NODE {
            BreadcrumbCount: 2,
            pCommandHistory: ops.as_ptr(),
            pLastBreadcrumbValue: &1,
            ..Default::default()
        };
        // SAFETY: all nodes, counters and the two-command history are live for each call.
        unsafe {
            assert!(progress(std::ptr::null(), &lists).contains("no command lists"));
            let first = progress(&node, &lists);
            assert!(first.contains("1 of 2") && first.contains("no matching marker"), "{first}");
            node.pCommandHistory = std::ptr::null();
            assert!(progress(&node, &lists).contains("no command history"));
            let zero = D3D12_AUTO_BREADCRUMB_NODE { pLastBreadcrumbValue: &0, pNext: &node, ..node.clone() };
            let complete = D3D12_AUTO_BREADCRUMB_NODE { pLastBreadcrumbValue: &2, pNext: &zero, ..node.clone() };
            let missing = D3D12_AUTO_BREADCRUMB_NODE { pLastBreadcrumbValue: std::ptr::null(), pNext: &complete, ..node.clone() };
            let overrun = D3D12_AUTO_BREADCRUMB_NODE { pLastBreadcrumbValue: &3, pNext: &missing, ..node.clone() };
            let report = progress(&overrun, &lists);
            assert!(!report.contains("PC renderer's lists"), "{report}");
            assert!(report.contains("1 partial, 1 complete, 1 without progress, 2 with unknown progress"), "{report}");
            node.BreadcrumbCount = 65_537;
            assert!(progress(&node, &lists).contains("history wrapped"));
        }
    }
}
