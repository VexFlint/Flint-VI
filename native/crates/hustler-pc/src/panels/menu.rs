// VODKA Continued, 2026-12-28. Refresh Render scale in Advanced on provider fallback (ce75e9b6).
// VODKA Continued, 2026-12-28. Restore editable graphics controls when raw reflection recovery finishes.
// VODKA Continued, 2026-12-28. Adapt skuzadev's Series S DLAA guard (bc10254c) to Native's checked render pools.
// VODKA Continued, 2026-12-28. Keep Native image quality preferences editable and report the last recorded upscaling pass.
// VODKA Continued, 2026-12-28. Make Sinkleberg's Reflex Frame Warp (#452) switchable in Native F10.
// VODKA Continued, 2026-12-28. Report Sinkleberg's FSR and XeSS generators (#440) alongside DLSS-G in F10.
// VODKA Continued, 2026-12-28. Share HDR calibration from skuzadev, somacoder and hodenbaer (1c0235c5).
// VODKA Continued, 2026-12-27. Share Normal's F10 catalog, controls and layout with Native.
// VODKA Continued, 2026-12-27. Match Normal's shared View binding and split click (8cb94504, 9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' touchpad controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Preview native menu and overlay appearance changes.
// VODKA Continued, 2026-12-27. Clear only the failed overlay save on a successful retry.
// VODKA Continued, 2026-12-26. Keep the selected multiplier separate from DLSS-G output.
// VODKA Continued, 2026-12-26. Report unavailable NVIDIA settings in the Picture menu.
//! The player's settings on a panel: where the choice stands, what a key does to it, and how it looks. What comes of a change is not done here:
//! every key is answered with what is to be done ([`Act`]).
use std::time::{Duration, Instant};

use super::{catalog::{Id, Kind}, controls};
mod view;

/// Metadata follows a row through conditional regrouping. Choice indices stay in file order.
#[derive(Default, Clone, Debug, PartialEq)]
pub(super) struct Style {
    pub(super) headings: Vec<(&'static str, Option<&'static str>, bool)>,
    pub(super) control: Option<Id>,
    pub(super) kind: Option<Kind>,
    pub(super) order: Vec<usize>,
    pub(super) default: Option<usize>,
    /// Requested and effective upscaler when the menu was built.
    pub(super) provider: Option<(u32, u32)>,
    pub(super) native_mode: Option<bool>,
    pub(super) started: Option<usize>,
    /// An on/off switch can be presented in a different order from its file.
    pub(super) on: Option<usize>,
}

fn step(what: Do, at: usize, last: usize, switch: bool) -> Option<usize> {
    let next = match what {
        Do::Left => at.saturating_sub(1),
        Do::Right => (at + 1).min(last),
        Do::Enter if switch => usize::from(at == 0),
        _ => return None,
    };
    (next != at).then_some(next)
}

impl Style {
    fn index(&self, at: usize) -> usize {
        let choice = if at == 0 && !self.order.contains(&0) { self.default.unwrap_or(0) } else { at };
        self.order.iter().position(|&i| i == choice).unwrap_or_default()
    }
}

impl Item {
    fn inactive(&self) -> bool {
        self.style.control.is_some() && !hustler_input::mnk::enabled()
    }

    pub(super) fn new(key: &'static str, label: &'static str, about: &str, when: Option<&'static str>, is: Is) -> Self {
        Self { key, label, about: about.into(), when, is, style: Style::default() }
    }
}

use crate::render::framegen::MenuState;

/// A value stands for so long before it counts: whoever goes through many of them means the last one.
const RESTS: Duration = Duration::from_millis(400);

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Is {
    /// One of several, and which. The first is what it is if the player says nothing.
    One { of: Vec<String>, at: usize },
    /// A file value between two choices. The first turn selects its lower or upper neighbour.
    Custom { of: Vec<String>, value: String, next: usize },
    /// A key, or a button of the mouse.
    Key(String),
    Control { id: Id, at: usize },
    Pad { seat: Option<usize>, button: usize, value: String, hint: &'static str },
    /// It does something when it is told to.
    Does,
    /// An environment variable says it.
    Fixed { value: String, by: &'static str },
    /// A status row, without actions or a save path.
    Unavailable(&'static str),
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Item {
    pub(super) style: Style,
    pub(super) key: &'static str,
    pub(super) label: &'static str,
    pub(super) about: String,
    /// What there is to say of when a change counts; nothing: at once.
    pub(super) when: Option<&'static str>,
    pub(super) is: Is,
}

/// One of the menu's pages.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Leaf {
    pub(super) name: &'static str,
    pub(super) items: Vec<Item>,
}

/// What the player wants of the menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Do {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Reset,
    Back,
    LeafBefore,
    LeafAfter,
}

/// What comes of it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Act {
    Camera,
    /// A setting gets another value: which one of [`Is::One`].
    Set { key: &'static str, to: usize },
    /// A control gets a key; none: it has none any more.
    Bind { key: &'static str, to: Option<u8> },
    Pad { key: &'static str, seat: Option<usize>, button: usize, at: usize },
    /// An [`Is::Does`] was told to.
    Told(&'static str),
    Reset(&'static str, Id),
    /// The next key is for a control, whatever it is; or not any more.
    Listen(bool),
    Close,
}

const ESCAPE: u8 = 0x1b;
const DELETE: u8 = 0x2e;

enum Notice {
    Good,
    Warning,
    Failed(&'static str),
}

struct Capture {
    key: &'static str,
    seat: Option<usize>,
    button: usize,
    deadline: Instant,
    ignored: Option<u16>,
}

pub(super) struct Menu {
    visual: view::Visual,
    armed: bool,
    unconfirmed: Option<usize>,
    leaves: Vec<Leaf>,
    leaf: usize,
    /// Each tab keeps its own selected item. Scroll is measured in the shared view.
    places: Vec<usize>,
    /// The item the player is at has got another value, and nobody knows of it yet: since when.
    changed: Option<Instant>,
    listening: bool,
    capture: Option<Capture>,
    /// What there is to say of the last change, and whether it went wrong.
    said: Option<(String, Notice)>,
    hdr_peak: u32,
    warp: Option<&'static str>,
    generation: Option<MenuState>,
    next_generation: Option<Instant>,
}

impl Menu {
    pub(super) fn new(leaves: Vec<Leaf>) -> Menu {
        let places = vec![0; leaves.len()];
        Menu { visual: Default::default(), armed: false, unconfirmed: None, leaves, leaf: 0, places, changed: None, listening: false, capture: None, said: None, hdr_peak: 0, warp: None, generation: None, next_generation: None }
    }

    /// The settings as they are by now. The player stays where they are.
    pub(super) fn renew(&mut self, leaves: Vec<Leaf>) {
        self.places.resize(leaves.len(), 0);
        self.visual.invalidate();
        // Conditional rows above the selection may disappear as a result of a save.
        for ((old, new), place) in self.leaves.iter().zip(&leaves).zip(&mut self.places) {
            if let Some(item) = old.items.get(*place)
                && let Some(index) = new.items.iter().position(|i| i.key == item.key)
            {
                *place = index;
            }
        }
        self.visual.reveal = true;
        self.unconfirmed = None;
        self.armed = false;
        self.leaves = leaves;
        self.leaf = self.leaf.min(self.leaves.len().saturating_sub(1));
        for (leaf, place) in self.leaves.iter().zip(&mut self.places) {
            *place = (*place).min(leaf.items.len().saturating_sub(1));
        }
        self.changed = None;
    }

    /// A connected pad can switch from short to full reports. Rebuild the
    /// controller page on that transition, never over a pending choice.
    pub(super) fn connection_changed(&self, key: &str, status: impl FnOnce() -> Option<&'static str>) -> bool {
        if self.changed.is_some() || self.unconfirmed.is_some() || self.listens() || self.capturing() {
            return false;
        }
        let Some(row) = self.leaves.get(self.leaf).and_then(|leaf| leaf.items.iter().find(|i| i.key == key)) else {
            return false;
        };
        let shown = match row.is {
            Is::Unavailable(reason) => Some(reason),
            _ => None,
        };
        status() != shown
    }

    /// A provider may fall back after a failed dispatch. Re-evaluate conditional
    /// graphics rows without losing a pending change or disarming a capture.
    pub(super) fn backend_changed(&self, read: impl FnOnce(u32) -> u32) -> bool {
        if self.changed.is_some() || self.unconfirmed.is_some() || self.listens() || self.capturing()
            || self.armed || self.dragging() {
            return false;
        }
        let Some(leaf) = self.leaves.get(self.leaf) else { return false };
        self.leaves.iter().flat_map(|page| &page.items).find_map(|row| row.style.provider)
            .is_some_and(|(asked, previous)| previous != read(asked))
            || leaf.items.iter().find_map(|row| row.style.native_mode)
                .is_some_and(|previous| previous != crate::render::dlss::native_available())
            || leaf.items.iter().any(|row| {
                matches!(row.key, "upscaler" | "ray_reconstruction")
                    && matches!(row.is, Is::Fixed { by: "", .. })
                    && crate::settings::held_for_raw(row.key).is_none()
            })
    }

    /// Refresh just the facts. Rebuilding the menu here would discard a pending edit.
    pub(super) fn refresh_generation(&mut self, now: Instant, read: impl FnOnce() -> Option<MenuState>) -> bool {
        if !self.item().is_some_and(|i| matches!(i.key, "frame_generation" | "frame_generator") && !matches!(i.is, Is::Unavailable(_))) {
            self.next_generation = None;
            return self.generation.take().is_some();
        }
        if self.next_generation.is_some_and(|next| now < next) {
            return false;
        }
        self.next_generation = Some(now + Duration::from_millis(250));
        let Some(snapshot) = read() else { return false };
        let state = Some(snapshot);
        if state == self.generation {
            return false;
        }
        self.generation = state;
        true
    }

    pub(super) fn refresh_warp(&mut self, read: impl FnOnce() -> Option<&'static str>) -> bool {
        let selected = self.item().is_some_and(|i| matches!(i.key, "frame_warp" | "frame_warp_reach"));
        let status = if selected { read() } else { None };
        std::mem::replace(&mut self.warp, status) != status
    }

    pub(super) fn refresh_hdr(&mut self, peak: u32) -> bool {
        std::mem::replace(&mut self.hdr_peak, peak) != peak
    }

    /// How it went with a change.
    pub(super) fn went(&mut self, key: &'static str, how: Result<(), String>) {
        let label = self.leaves.iter().flat_map(|leaf| &leaf.items).find(|item| item.key == key).map_or("", |item| item.label);
        let here = self.item().filter(|item| item.key == key).map(|item| item.when.unwrap_or_default());
        self.said = match (how, here) {
            (Err(why), _) => Some((format!("{label}: {why}"), Notice::Failed(key))),
            (Ok(()), Some(when)) => Some((format!("Kept. {when}").trim_end().to_owned(), Notice::Good)),
            // (The player has gone on already.)
            (Ok(()), None) => return,
        };
    }

    /// The shortcut works on any row. A successful retry clears its own
    /// warning only. A temporary mode change need not have written anything.
    pub(super) fn cycled(&mut self, result: Result<(), String>) {
        match result {
            Err(why) => self.went("perf_overlay", Err(why)),
            Ok(()) if matches!(self.said, Some((_, Notice::Failed("perf_overlay")))) => self.said = None,
            Ok(()) => {}
        }
    }

    /// Something is wrong that the player should know of.
    pub(super) fn tells(&mut self, wrong: String) {
        self.said = Some((wrong, Notice::Warning));
    }

    /// The next key is for a control.
    pub(super) fn listens(&self) -> bool {
        self.listening
    }

    pub(super) fn camera_shortcut(&mut self, key: u8, again: bool, configured: u8, acts: &mut Vec<Act>) -> bool {
        if again || configured == 0 || key != configured || self.listens() || self.capturing() {
            return false;
        }
        self.armed = false;
        self.said = None;
        acts.extend(self.settle());
        acts.push(Act::Camera);
        true
    }

    pub(super) fn suspend(&mut self, acts: &mut Vec<Act>) {
        self.visual.invalidate();
        self.armed = false;
        let listening = std::mem::take(&mut self.listening);
        if listening {
            acts.push(Act::Listen(false));
        }
        if self.capture.take().is_some() || listening {
            self.said = Some(("Rebind cancelled.".into(), Notice::Good));
        }
        acts.extend(self.settle());
    }

    pub(super) fn resetting(&mut self) -> Option<Act> {
        self.changed = None;
        self.cancel_preview();
        let item = self.item()?;
        if item.inactive() { return None; }
        let key = item.key;
        match item.is {
            Is::Pad { seat, button, .. } => Some(Act::Pad { key, seat, button, at: button }),
            Is::Control { id, .. } => Some(Act::Reset(key, id)),
            Is::Key(_) => Some(Act::Reset(key, item.style.control?)),
            Is::One { .. } | Is::Custom { .. } => Some(Act::Set { key, to: if key == "WalkScale" { 20 } else { 0 } }),
            _ => None,
        }
    }

    pub(super) fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    /// Ignore the confirming press and anything already down when it lifts.
    /// The next button counts, including B. Escape and timeout never save.
    pub(super) fn capture(&mut self, held: u16, cancel: bool, now: Instant) -> Option<Act> {
        let c = self.capture.as_mut()?;
        if cancel || now >= c.deadline {
            self.capture = None;
            self.said = Some(("Rebind cancelled.".into(), Notice::Good));
            return None;
        }
        let Some(ignored) = &mut c.ignored else {
            if held & 1 == 0 {
                c.ignored = Some(held);
            }
            return None;
        };
        *ignored &= held;
        let fresh = held & !*ignored;
        if fresh == 0 {
            return None;
        }
        let capture = self.capture.take()?;
        Some(Act::Pad {
            key: capture.key, seat: capture.seat, button: capture.button, at: fresh.trailing_zeros() as usize,
        })
    }

    fn item(&mut self) -> Option<&mut Item> {
        let at = *self.places.get(self.leaf)?;
        self.leaves.get_mut(self.leaf)?.items.get_mut(at)
    }

    /// Drawing can preview a choice while an arrow is held. Only settle writes it.
    pub(super) fn preview(&mut self) -> Option<(&'static str, Option<usize>)> {
        self.changed?;
        let item = self.item()?;
        if let Is::One { at, .. } = item.is { Some((item.key, at.checked_sub(1))) } else { None }
    }

    /// The value that nobody knows of yet, if it has stood long enough.
    pub(super) fn due(&mut self, now: Instant) -> Option<Act> {
        if self.dragging() { return None; }
        self.changed.filter(|&since| now.saturating_duration_since(since) >= RESTS)?;
        self.settle()
    }

    /// ... or at once.
    pub(super) fn settle(&mut self) -> Option<Act> {
        self.cancel_preview();
        self.changed.take()?;
        let item = self.item()?;
        match item.is {
            Is::One { at, .. } | Is::Control { at, .. } => Some(Act::Set { key: item.key, to: at }),
            _ => None,
        }
    }

    fn cancel_preview(&mut self) {
        if let Some(before) = self.unconfirmed.take()
            && let Some(Item { is: Is::One { at, .. }, .. }) = self.item()
        {
            *at = before;
        }
    }

    pub(super) fn act(&mut self, what: Do, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        if !matches!(what, Do::Left | Do::Right | Do::Enter | Do::Reset) {
            acts.extend(self.settle());
        }
        self.said = None;
        self.visual.reveal = true;
        self.visual.hover = None;
        self.armed &= what == Do::Enter;
        match what {
            Do::Up | Do::Down => self.go(what == Do::Down),
            Do::LeafBefore | Do::LeafAfter => {
                let n = self.leaves.len().max(1);
                self.leaf = (self.leaf + if what == Do::LeafAfter { 1 } else { n - 1 }) % n;
            }
            Do::Reset => acts.extend(self.resetting()),
            Do::Back => acts.push(Act::Close),
            Do::Left | Do::Right | Do::Enter => acts.extend(self.turn(what, now)),
        }
        acts
    }

    fn go(&mut self, down: bool) {
        let (Some(leaf), Some(at)) = (self.leaves.get(self.leaf), self.places.get_mut(self.leaf)) else { return };
        let n = leaf.items.len().max(1);
        *at = (*at + if down { 1 } else { n - 1 }) % n;
    }

    /// Something is done to the item the player is at.
    fn turn(&mut self, what: Do, now: Instant) -> Option<Act> {
        if what == Do::Enter && self.unconfirmed.take().is_some() {
            self.changed = Some(now);
            return self.settle();
        }
        let armed = self.armed;
        let item = self.item()?;
        if item.inactive() { return None; }
        let key = item.key;
        match &mut item.is {
            Is::Custom { of, next, .. } => {
                // For an off-grid reach, the temporary step has no default
                // neighbour. Only arrows towards an actual preset can edit it.
                if key == "frame_warp_reach" {
                    match what {
                        Do::Left if *next > 1 => {}
                        Do::Right if *next < of.len() => {}
                        _ => return None,
                    }
                }
                let at = if what == Do::Left { next.saturating_sub(1) } else { *next }.min(of.len().saturating_sub(1));
                item.is = Is::One { of: std::mem::take(of), at };
                self.changed = Some(now);
                None
            }
            Is::Control { id, at } => {
                let switch = matches!(controls::control(*id, Some(*at), false), larp_overlay::settings::Control::Switch(_));
                let last = controls::count(*id).saturating_sub(1);
                let next = step(what, *at, last, switch)?;
                *at = next;
                self.changed = Some(now);
                None
            }
            Is::One { of, at } => {
                let before = *at;
                if item.style.order.is_empty() {
                    // Native-only rows retain their own order.
                    let n = of.len().max(1);
                    *at = (*at + if what == Do::Left { n - 1 } else { 1 }) % n;
                } else {
                    let index = item.style.index(*at);
                    let switch = item.style.kind == Some(Kind::Switch);
                    // A title value may not be one of the steps. Either arrow
                    // starts at the first entry until the player picks a value.
                    let next = if *at == 0 && item.style.default.is_none()
                        && !item.style.order.contains(&0) && matches!(what, Do::Left | Do::Right) {
                        0
                    } else {
                        step(what, index, item.style.order.len() - 1, switch)?
                    };
                    *at = item.style.order[next];
                }
                let new = *at;
                let default = item.style.default;
                if key == "upscaler" {
                    let saved = *self.unconfirmed.get_or_insert(before);
                    if new == saved || (saved == 0 && default == Some(new)) {
                        self.cancel_preview();
                    }
                } else {
                    self.changed = Some(now);
                }
                None
            }
            Is::Pad { seat, button, .. } if what == Do::Enter => {
                self.capture = Some(Capture {
                    key, seat: *seat, button: *button, deadline: now + Duration::from_secs(5), ignored: None,
                });
                None
            }
            Is::Key(_) if what == Do::Enter => {
                self.listening = true;
                Some(Act::Listen(true))
            }
            Is::Does if what == Do::Enter && matches!(key, "ResetDefaults" | "reset_pad") && !armed => {
                self.armed = true;
                None
            }
            Is::Does if what == Do::Enter => Some(Act::Told(key)),
            Is::Fixed { by: "", .. } => None,
            Is::Fixed { by, .. } => {
                let said = format!("{by} in the environment says it; it is not changed here.");
                self.said = Some((said, Notice::Warning));
                None
            }
            Is::Pad { .. } | Is::Key(_) | Is::Does | Is::Unavailable(_) => None,
        }
    }

    /// The key that was waited for: a key's or a mouse button's number.
    pub(super) fn heard(&mut self, vk: u8) -> Vec<Act> {
        self.listening = false;
        let mut acts = vec![Act::Listen(false)];
        match (self.item().map(|item| item.key), vk) {
            (_, ESCAPE) => self.said = Some(("It stays as it was.".into(), Notice::Good)),
            (Some(key), DELETE) => acts.push(Act::Bind { key, to: None }),
            (Some(key), vk) => acts.push(Act::Bind { key, to: Some(vk) }),
            (None, _) => {}
        }
        acts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &'static str, is: Is) -> Item {
        Item { style: Style::default(), key, label: key, about: format!("about {key}"), when: None, is }
    }

    fn selected_value(menu: &mut Menu) -> String {
        use larp_overlay::settings::{Row, Control};
        let view = menu.build(None);
        let Row::Setting(row) = &view.rows[view.selected] else { panic!() };
        match &row.control {
            Control::Stepper { value, .. } | Control::Slider { value, .. } => value.clone(),
            _ => panic!(),
        }
    }

    fn one(key: &'static str, n: usize) -> Item {
        item(key, Is::One { of: (0..n).map(|i| format!("{key}{i}")).collect(), at: 0 })
    }

    fn menu() -> Menu {
        let keys = vec![item("Jump", Is::Key("Space".into())), item("back", Is::Does), item("set", Is::Fixed { value: "on".into(), by: "LARP_SET" })];
        let many: Vec<Item> = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p"].into_iter().map(|k| one(k, 3)).collect();
        Menu::new(vec![Leaf { name: "Picture", items: many }, Leaf { name: "Keys", items: keys }])
    }

    #[test]
    fn edge_rows_follow_full_reports_without_discarding_a_pending_edit() {
        let t = Instant::now();
        let key = "controller_edge_left_fn";
        let page = |row| vec![Leaf { name: "Controller", items: vec![row] }];
        let mut m = Menu::new(page(item(key, Is::Unavailable("No Edge report"))));
        assert!(!m.connection_changed(key, || Some("No Edge report")));
        assert!(m.act(Do::Right, t).is_empty());
        assert_eq!(m.settle(), None);
        assert!(m.connection_changed(key, || None));
        m.renew(page(one(key, 18)));
        assert!(!m.connection_changed(key, || None));
        m.act(Do::Right, t);
        assert!(!m.connection_changed(key, || Some("No Edge report")));
        assert_eq!(m.due(t + RESTS), Some(Act::Set { key, to: 1 }));
        assert!(m.connection_changed(key, || Some("No Edge report")));
        assert!(!menu().connection_changed(key, || panic!("unrelated page")));
    }

    #[test]
    fn warp_status_tracks_both_rows_and_preserves_save_errors() {
        for key in ["frame_warp", "frame_warp_reach"] {
            let mut menu = Menu::new(vec![Leaf { name: "Graphics", items: vec![one(key, 2), one("gamma", 2)] }]);
            assert!(menu.refresh_warp(|| Some("Ready")));
            assert!(!menu.refresh_warp(|| Some("Ready")));
            assert_eq!(menu.build(None).status.unwrap().text, "Ready");
            menu.went(key, Ok(()));
            assert!(menu.refresh_warp(|| Some("Missing runtime")));
            assert_eq!(menu.build(None).status.unwrap().text, "Missing runtime");
            menu.went(key, Err("read only".into()));
            assert!(menu.refresh_warp(|| Some("Failed")));
            assert!(menu.build(None).status.unwrap().text.contains("read only"));
            menu.places[0] = 1;
            assert!(menu.refresh_warp(|| panic!("unrelated row")));
            assert!(menu.warp.is_none());
        }
    }

    #[test]
    fn calibration_status_tracks_the_output_and_yields_to_save_errors() {
        let key = "hdr_peak_brightness";
        let mut menu = Menu::new(vec![Leaf { name: "Display", items: vec![one(key, 3)] }]);
        let notice = |m: &mut Menu| m.build(None).info.notice.unwrap_or_default();
        assert!(notice(&mut menu).contains("HDR10 is inactive"));
        assert!(menu.refresh_hdr(950));
        assert!(!menu.refresh_hdr(950));
        assert!(notice(&mut menu).contains("950 nits"));
        menu.went(key, Ok(()));
        assert!(notice(&mut menu).contains("950 nits"));
        assert!(menu.build(None).status.unwrap().text.contains("Kept."));
        assert!(menu.refresh_hdr(0));
        assert!(notice(&mut menu).contains("HDR10 is inactive"));
        menu.went(key, Err("read only".into()));
        assert!(menu.build(None).status.unwrap().text.contains("read only"));
        assert!(notice(&mut menu).is_empty());
    }

    #[test]
    fn both_generation_rows_follow_completed_presents_even_while_editing() {
        use crate::render::streamline::Generation;
        for key in ["frame_generation", "frame_generator"] {
            let mut menu = Menu::new(vec![Leaf { name: "Graphics", items: vec![one(key, 4)] }]);
            let mut now = Instant::now();
            for (name, limit, accepted, shown, text) in [("FSR", 2, 2, 1, "1×"), ("XeSS", 4, 3, 2, "2×"), ("DLSS-G", 6, 5, 0, "--")] {
                let frames = Generation { limit, accepted, shown };
                let state = MenuState { presenting: name, frames, ..Default::default() };
                assert!(menu.refresh_generation(now, || Some(state)));
                let facts = menu.build(None).info.facts;
                assert!(facts.contains(&(format!("{name} max"), format!("{limit}×"))));
                assert!(facts.contains(&("Accepted".into(), format!("{accepted}×"))));
                assert!(facts.contains(&("Last shown".into(), text.into())));
                now += Duration::from_millis(250);
                assert!(!menu.refresh_generation(now, || None));
                assert_eq!(facts, menu.build(None).info.facts);
                now += Duration::from_millis(250);
            }
            assert!(menu.refresh_generation(now, || Some(MenuState::default())));
            assert!(!menu.build(None).info.facts.iter().any(|(k, _)| k == "Last shown"));
        }
    }

    #[test]
    fn generation_refresh_preserves_a_pending_choice_and_save_errors() {
        let now = Instant::now();
        let choices = ["default", "off", "2x", "3x", "4x"].map(String::from).to_vec();
        let row = item("frame_generation", Is::One { of: choices, at: 3 });
        let mut menu = Menu::new(vec![Leaf { name: "Picture", items: vec![row, one("other", 2)] }]);
        let has = |m: &mut Menu, label: &str, value: &str| m.build(None).info.facts.iter()
            .any(|(k, v)| k == label && v == value);
        use crate::render::streamline::Generation;
        let sample = |frames| MenuState { frames, ..MenuState::default() };
        let low = Generation { limit: 2, accepted: 2, shown: 1 };
        assert!(menu.refresh_generation(now, || Some(sample(low))));
        assert!(has(&mut menu, "Driver max", "2×") && has(&mut menu, "Accepted", "2×") && has(&mut menu, "Last shown", "1×"));
        assert!(menu.act(Do::Right, now).is_empty());
        assert!(!menu.refresh_generation(now, || panic!("polled too soon")));
        let later = now + Duration::from_millis(250);
        assert!(menu.refresh_generation(later, || Some(sample(Generation { limit: 4, ..low }))));
        assert!(has(&mut menu, "Driver max", "4×") && has(&mut menu, "Accepted", "2×"));
        assert_eq!(menu.due(now + RESTS), Some(Act::Set { key: "frame_generation", to: 4 }));
        menu.went("frame_generation", Ok(()));
        assert_eq!(menu.build(None).status.unwrap().text, "Kept.");
        menu.went("frame_generation", Err("read only".into()));
        assert!(menu.build(None).status.unwrap().text.contains("read only"));
        menu.act(Do::Down, later);
        menu.refresh_generation(later, || panic!("unrelated row"));
        assert!(!has(&mut menu, "Driver max", "4×"));
    }

    #[test]
    fn unavailable_settings_have_no_change_prompt_or_save_action() {
        let now = Instant::now();
        let status = item("Frame generation", Is::Unavailable("Unsupported"));
        let mut menu = Menu::new(vec![Leaf { name: "Picture", items: vec![status, one("Scale", 3)] }]);
        let view = menu.build(None);
        assert_eq!(view.info.notice.as_deref(), Some("Unsupported"));
        assert!(!view.info.reset);
        for action in [Do::Left, Do::Right, Do::Enter] {
            assert!(menu.act(action, now).is_empty());
            assert_eq!(menu.due(now + RESTS), None);
        }
        assert!(menu.act(Do::Down, now).is_empty());
        assert!(menu.act(Do::Right, now).is_empty());
        assert_eq!(menu.due(now + RESTS), Some(Act::Set { key: "Scale", to: 1 }));
    }

    #[test]
    fn a_custom_value_can_be_changed_in_either_direction() {
        for (turn, to) in [(Do::Left, 1), (Do::Right, 2)] {
            let mut m = menu();
            let of = vec!["default".into(), "30%".into(), "40%".into()];
            m.item().unwrap().is = Is::Custom { of, value: "35%".into(), next: 2 };
            assert_eq!(selected_value(&mut m), "35%");
            m.act(turn, Instant::now());
            assert_eq!(m.settle(), Some(Act::Set { key: "a", to }));
        }
    }

    #[test]
    fn a_value_counts_once_it_stands_or_the_player_goes_on() {
        let (mut m, t) = (menu(), Instant::now());
        let later = |ms| t + Duration::from_millis(ms);
        assert_eq!(m.act(Do::Right, t), []);
        assert_eq!(m.act(Do::Right, later(200)), []);
        assert!(m.changed.is_some() && selected_value(&mut m) == "a2");
        assert_eq!(m.due(later(400)), None, "not that long since the last key");
        assert_eq!(m.due(later(700)), Some(Act::Set { key: "a", to: 2 }));
        assert_eq!((m.due(later(9000)), m.changed.is_some()), (None, false));
        // Round and round; and whoever goes on has made up their mind.
        assert_eq!(m.act(Do::Right, later(1000)), []);
        assert_eq!(m.act(Do::Left, later(1100)), []);
        assert_eq!(m.act(Do::Down, later(1200)), [Act::Set { key: "a", to: 2 }]);
        assert_eq!(m.act(Do::Left, later(1300)), []);
        assert_eq!(m.act(Do::Back, later(1400)), [Act::Set { key: "b", to: 2 }, Act::Close]);
        assert_eq!(m.act(Do::LeafAfter, later(1500)), []);
    }

    /// Keys and mouse have nothing on their page when they are switched off (`LARP_MNK=0`): a page with a text of no letters, which ended the game.
    #[test]
    fn a_page_with_nothing_on_it_is_drawn() {
        let mut m = Menu::new(vec![Leaf { name: "Picture", items: vec![one("a", 2)] }, Leaf { name: "Keys and mouse", items: Vec::new() }]);
        assert_eq!(m.act(Do::LeafAfter, Instant::now()), []);
        let view = m.build(None);
        assert!(view.rows.is_empty());
        assert!(view.draw(&larp_overlay::Theme::parse(""), 1.0).width > 0);
    }

    #[test]
    fn the_page_moves_along_with_the_player() {
        let (mut m, t) = (menu(), Instant::now());
        assert_eq!(m.build(None).selected, 0);
        for _ in 0..15 { m.act(Do::Down, t); }
        let v = m.build(None);
        assert_eq!(v.selected, 15);
        assert!(v.scroll > 0.0);
        m.act(Do::Down, t);
        let v = m.build(None);
        assert_eq!((v.selected, v.scroll), (0, 0.0));
        m.act(Do::Up, t);
        assert_eq!(m.build(None).selected, 15);
        // Fewer of them: nobody stands beside the page.
        let mut fewer = menu().leaves;
        fewer[0].items.truncate(3);
        m.renew(fewer);
        assert_eq!(m.item().unwrap().key, "c");
        m.renew(Vec::new());
        assert!(m.item().is_none() && m.act(Do::Down, t).is_empty() && m.act(Do::Right, t).is_empty());
        assert!(m.leaves.is_empty());
    }

    #[test]
    fn suspended_capture_and_armed_reset_do_not_survive_a_focus_change() {
        let row = item("Map", Is::Pad { seat: None, button: 15, value: "Varies by seat".into(), hint: "Capture help" });
        let mut m = Menu::new(vec![Leaf { name: "Controller", items: vec![row] }]);
        let t = Instant::now();
        assert!(m.build(None).info.facts.contains(&("Binding".into(), "Varies by seat".into())));
        let mut acts = Vec::new();
        m.act(Do::Enter, t);
        assert!(m.capturing());
        m.suspend(&mut acts);
        assert!(!m.capturing());
        assert_eq!(m.capture(8, false, t), None);
        assert!(acts.is_empty());
        m.armed = true;
        m.listening = true;
        m.suspend(&mut acts);
        assert!(!m.listens() && !m.armed);
        assert_eq!(acts, [Act::Listen(false)]);
        assert_eq!(m.act(Do::Reset, t), [Act::Pad { key: "Map", seat: None, button: 15, at: 15 }]);
    }

    #[test]
    fn environment_fixed_rows_still_report_the_output() {
        for key in ["frame_generation", "frame_generator"] {
            let row = item(key, Is::Fixed { value: "Fixed".into(), by: "OVERRIDE" });
            let mut m = Menu::new(vec![Leaf { name: "Graphics", items: vec![row] }]);
            let frames = crate::render::streamline::Generation { limit: 6, accepted: 5, shown: 4 };
            let state = MenuState { frames, presenting: "DLSS-G", ..Default::default() };
            assert!(m.refresh_generation(Instant::now(), || Some(state)));
            let info = m.build(None).info;
            assert!(info.about.contains("OVERRIDE"));
            for (name, value) in [("DLSS-G max", "6×"), ("Accepted", "5×"), ("Last shown", "4×")] {
                assert!(info.facts.contains(&(name.into(), value.into())));
            }
        }
    }

    #[test]
    fn pad_capture_waits_for_confirm_and_ignores_holds_then_accepts_cancel_button() {
        let row = item("Jump", Is::Pad { seat: Some(0), button: 2, value: "Square".into(), hint: "Capture help" });
        let mut m = Menu::new(vec![Leaf { name: "Controller", items: vec![row] }]);
        let t = Instant::now();
        let bind = |at| Act::Pad { key: "Jump", seat: Some(0), button: 2, at };
        assert_eq!(m.resetting(), Some(bind(2)));
        assert!(m.act(Do::Enter, t).is_empty());
        let hint = "Capture help";
        assert!(m.build(None).info.about == hint);
        for held in [1, 5, 4, 4] {
            assert_eq!(m.capture(held, false, t), None);
            assert!(m.capturing());
        }
        assert_eq!(m.capture(6, false, t), Some(bind(1)));
        assert!(m.build(None).info.about != hint);
        assert!(!m.capturing());
        for (cancel, time) in [(true, t), (false, t + Duration::from_secs(5))] {
            m.act(Do::Enter, t);
            assert_eq!(m.capture(0, false, t), None);
            assert_eq!(m.capture(1, cancel, time), None);
            assert!(!m.capturing());
        }
    }

    #[test]
    fn camera_shortcut_finishes_the_pending_edit_once_and_respects_capture() {
        let mut menu = Menu::new(vec![Leaf { name: "Display", items: vec![one("first_person", 4)] }]);
        let mut acts = Vec::new();
        let f7 = 0x76;
        menu.act(Do::Right, Instant::now());
        assert!(!menu.camera_shortcut(f7, true, f7, &mut acts));
        assert!(!menu.camera_shortcut(f7, false, 0, &mut acts));
        assert!(!menu.camera_shortcut(0x77, false, f7, &mut acts));
        menu.listening = true;
        assert!(!menu.camera_shortcut(f7, false, f7, &mut acts));
        menu.listening = false;
        assert!(menu.camera_shortcut(f7, false, f7, &mut acts));
        assert_eq!(acts, [Act::Set { key: "first_person", to: 1 }, Act::Camera]);
    }

    #[test]
    fn a_control_gets_the_next_key() {
        let (mut m, t) = (menu(), Instant::now());
        m.act(Do::LeafAfter, t);
        assert_eq!(m.act(Do::Right, t), [], "only Enter begins that");
        assert_eq!(m.act(Do::Enter, t), [Act::Listen(true)]);
        assert!(m.listens() && m.build(None).status.unwrap().text.contains("Press a key"));
        assert_eq!(m.heard(b'E'), [Act::Listen(false), Act::Bind { key: "Jump", to: Some(b'E') }]);
        assert!(!m.listens());
        m.act(Do::Enter, t);
        assert_eq!(m.heard(DELETE), [Act::Listen(false), Act::Bind { key: "Jump", to: None }]);
        m.act(Do::Enter, t);
        assert_eq!(m.heard(ESCAPE), [Act::Listen(false)]);
        m.act(Do::Down, t);
        assert_eq!(m.act(Do::Enter, t), [Act::Told("back")]);
        // What the environment says stays.
        m.act(Do::Down, t);
        assert_eq!(m.act(Do::Right, t), []);
        assert!(m.changed.is_none() && m.build(None).info.about.contains("LARP_SET"));
        // The one that does something is told by Enter alone, and the last page is followed by the first.
        m.act(Do::Up, t);
        assert_eq!(m.act(Do::Left, t), []);
        m.act(Do::LeafAfter, t);
        assert_eq!(m.item().unwrap().key, "a");
    }

    #[test]
    fn preview_does_not_commit_a_held_setting_or_lose_default() {
        let mut m = Menu::new(vec![Leaf { name: "Picture", items: vec![one("panel_position", 7)] }]);
        let now = Instant::now();
        assert!(m.preview().is_none());
        assert!(m.act(Do::Left, now).is_empty());
        assert_eq!(m.preview(), Some(("panel_position", Some(5))));
        assert!(m.act(Do::Right, now).is_empty());
        assert_eq!(m.preview(), Some(("panel_position", None)));
        assert_eq!(m.due(now + RESTS), Some(Act::Set { key: "panel_position", to: 0 }));
        assert!(m.preview().is_none());
    }

    #[test]
    fn overlay_retry_clears_its_warning_even_on_another_row() {
        let rows = || vec![Leaf { name: "Picture", items: vec![one("scale", 3), one("perf_overlay", 4)] }];
        let mut m = Menu::new(rows());
        m.cycled(Err("read only".into()));
        assert_eq!(m.build(None).status.unwrap().text, "perf_overlay: read only");
        m.renew(rows());
        m.cycled(Ok(()));
        assert!(m.said.is_none());
        m.went("scale", Err("disk full".into()));
        m.cycled(Ok(()));
        assert_eq!(m.build(None).status.unwrap().text, "scale: disk full");
        m.act(Do::Down, Instant::now());
        m.went("perf_overlay", Err("writer busy".into()));
        m.cycled(Ok(()));
        assert!(m.said.is_none());
    }

    #[test]
    fn what_went_wrong_is_said_until_the_next_key() {
        let (mut m, t) = (menu(), Instant::now());
        m.leaves[0].items[0].when = Some("from the next start on");
        assert!(m.build(None).info.facts.iter().any(|(_, v)| v == "from the next start on"));
        m.went("a", Err("the disk is full".into()));
        let status = m.build(None).status.unwrap();
        assert_eq!(status.text, "a: the disk is full");
        assert!(status.problem);
        m.act(Do::Down, t);
        assert!(m.build(None).status.is_none());
        // It went well: that is said where the player is, not of what they have left.
        m.went("a", Ok(()));
        assert!(m.said.is_none());
        m.went("b", Ok(()));
        assert_eq!(m.build(None).status.unwrap().text, "Kept.");
        m.act(Do::Up, t);
        m.went("a", Ok(()));
        assert_eq!(m.build(None).status.unwrap().text, "Kept. from the next start on");
    }
}
