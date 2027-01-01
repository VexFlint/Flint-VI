// VODKA Continued, 2026-12-28. Use the shared panel theme and drawing during Native startup.
// VODKA Continued, 2026-12-28. Report live cache activity on the shared shader card.
// VODKA Continued, 2026-12-28. Use ClemEsBot1's shared progress and alert layout (6ada08ad).
// VODKA Continued, 2026-12-28. Show Normal's Render scale when Native falls back to TAAU (ce75e9b6).
// VODKA Continued, 2026-12-28. Explain when the game uses Sync interval (ce75e9b6).
// VODKA Continued, 2026-12-28. Pass the desktop profile's frame generation choices to Native.
// VODKA Continued, 2026-12-28. Match Normal's Reflex and Anti-Lag 2 controls and live feedback in Native F10.
// VODKA Continued, 2026-12-28. Adapt skuzadev's Series S DLAA guard (bc10254c) to Native's checked render pools.
// VODKA Continued, 2026-12-28. Keep Native image quality preferences editable and report the last recorded upscaling pass.
// VODKA Continued, 2026-12-28. Verify Sinkleberg's Native sharpening (#454) with FSR and XeSS.
// VODKA Continued, 2026-12-28. Make Sinkleberg's Reflex Frame Warp (#452) switchable in Native F10.
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-28. Report Sinkleberg's FSR and XeSS generators (#440) alongside DLSS-G in F10.
// VODKA Continued, 2026-12-28. Share HDR calibration from skuzadev, somacoder and hodenbaer (1c0235c5).
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's independent overlay opacity settings (#455, 156414a5).
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's shared F9 panel and advice (a0c9b4d9, 0f4c4eb4).
// VODKA Continued, 2026-12-28. Address Sinkleberg's #340 report on F9 and multiplier overrides.
// VODKA Continued, 2026-12-27. Match Normal's shared View binding and split click (8cb94504, 9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' touchpad controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Share processed and pending pipeline counts with the progress bar.
// VODKA Continued, 2026-12-27. Port the performance advisor and F11 from main (f71bf6b6).
// VODKA Continued, 2026-12-27. Preview native menu and overlay appearance changes.
// VODKA Continued, 2026-12-27. Cycle the saved overlay on the panel thread.
// VODKA Continued, 2026-12-27. Route the active settings menu key.
// VODKA Continued, 2026-12-27. Route overlay and first-person keys from native settings.
// VODKA Continued, 2026-12-26. Refresh frame generation status while its setting is selected.
// VODKA Continued, 2026-12-26. Report unavailable NVIDIA settings in the Picture menu.
//! Panels of ours over the picture (`docs/PC_RENDER.md`, "Panels"): how the game runs (F9 by default) and the player's settings (F10 by default).
//!
//! A thread of its own has them. It hears the keys from the window, reads the pads while the menu is open, does what the player wants, and paints a
//! panel anew when something on it has changed. The renderer asks with every picture what lies over it: a look at one number as long as nothing does.
mod advisor;
#[path = "../../../../../crates/larp-hle/src/settings/menu/catalog.rs"]
mod catalog;
mod catalog_source;
mod controller;
mod controls;
mod figures;
#[path = "../../../../../crates/larp-gpu/src/overlay/fit.rs"]
#[allow(dead_code)]
mod fit;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PanelPosition {
    #[default]
    TopLeft, TopRight, BottomLeft, BottomRight, TopCenter, BottomCenter,
}

fn pane(picture: larp_overlay::Picture, at: [u32; 2]) -> Pane {
    let size = [picture.width, picture.height];
    let texels = picture.pixels.into_iter().zip(picture.alpha)
        .map(|([r, g, b], a)| u32::from_le_bytes([b, g, r, a])).collect();
    Pane { at, size, texels }
}

#[path = "../../../../../crates/larp-hle/src/settings/menu/pointer.rs"]
pub(crate) mod pointer;
mod load;
mod menu;
mod paint;
pub(crate) mod pause;
mod progress;
pub(crate) mod waiting;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::*};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use hustler_input::{mnk, pad};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK_EX, MapVirtualKeyW};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP};

use crate::{render, settings};
use figures::Figures;
use load::Load;
use menu::{Act, Do, Is, Item, Leaf, Menu};

/// A panel as it lies over a picture.
pub(crate) struct Pane {
    /// Its upper left corner in the picture.
    pub(crate) at: [u32; 2],
    pub(crate) size: [u32; 2],
    /// Row by row: blue in the lowest byte, green, red, and how much it covers. The colours are multiplied by that.
    pub(crate) texels: Vec<u32>,
}

/// The menu is open.
static OPEN: AtomicBool = AtomicBool::new(false);
/// How much there is of the figures: none, how fast the game runs, all.
static FIGURES: AtomicU8 = AtomicU8::new(0);
static ALERTS: AtomicU8 = AtomicU8::new(1);
/// The size of the pictures the panels lie over: width, height.
static PICTURE: AtomicU64 = AtomicU64::new(0);
/// Something lies over them.
static ANY: AtomicBool = AtomicBool::new(false);
static PANES: Mutex<Vec<Arc<Pane>>> = Mutex::new(Vec::new());
static THREAD: OnceLock<Sender<Event>> = OnceLock::new();

/// What the thread hears of.
enum Event {
    Suspend,
    Alert,
    Restyle,
    /// Process every hotkey press in order, including during a pending menu edit.
    Cycle,
    /// The menu was opened or closed, there are more or fewer figures, or the picture has another size.
    Changed,
    /// A key went down while the menu is open; again and again as long as it is held.
    Key { vk: u8, again: bool, shift: bool },
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn tell(event: Event) {
    if let Some(thread) = THREAD.get() {
        let _ = thread.send(event);
    }
}

pub(crate) fn toggle() {
    if THREAD.get().is_some() {
        OPEN.fetch_xor(true, Relaxed);
        tell(Event::Changed);
    }
}

/// Opens the menu; one that is open stays so.
pub(crate) fn show() {
    if THREAD.get().is_some() && !OPEN.swap(true, Relaxed) {
        tell(Event::Changed);
    }
}

pub(crate) fn suspend() {
    pointer::cancel();
    tell(Event::Suspend);
}

/// Begins the thread that has the panels. Without it there are none, and the game runs as well.
pub fn install() {
    let (say, heard) = channel();
    match std::thread::Builder::new().name("pc-panels".into()).spawn(move || Panels::default().run(&heard)) {
        Ok(_) => _ = THREAD.set(say),
        Err(e) => tracing::warn!("panels: there are none: {e}"),
    }
    // Settings are loaded before the worker starts.
    if FIGURES.load(Relaxed) != 0 {
        tell(Event::Changed);
    }
}

/// Wake the worker even if a scene script changed an otherwise static menu.
pub(crate) fn restyle() {
    tell(Event::Restyle);
}

pub(crate) fn set_alerts(mode: u8) {
    if ALERTS.swap(mode, Relaxed) != mode {
        tell(Event::Changed);
    }
}

pub(crate) fn full_overlay() -> bool {
    FIGURES.load(Relaxed) == 2
}

pub(crate) fn set_overlay(mode: u8) {
    if FIGURES.swap(mode, Relaxed) != mode {
        render::framewarp::reset_timing();
        tell(Event::Changed);
    }
}

/// The menu is open: pads, keys and the mouse are its own.
pub fn open() -> bool {
    OPEN.load(Relaxed)
}

/// What lies over a picture of this size.
pub(crate) fn over(size: [u32; 2]) -> Vec<Arc<Pane>> {
    let picture = u64::from(size[0]) << 32 | u64::from(size[1]);
    if PICTURE.load(Relaxed) != picture {
        PICTURE.store(picture, Relaxed);
        tell(Event::Changed);
    }
    if ANY.load(Acquire) { lock(&PANES).clone() } else { Vec::new() }
}

/// Whom a message for the game's window is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum For {
    /// The game and Windows.
    Windows,
    /// It belongs to a panel, and nothing comes of it.
    Nobody,
    /// More or fewer figures.
    Figures,
    /// The menu opens or closes.
    Opening,
    /// A key that went down for the menu.
    Menu,
}

/// ... with the menu `open` or not.
fn meant(message: u32, wparam: usize, lparam: isize, open: bool) -> For {
    route(message, wparam, lparam, open, mnk::menu_key(), mnk::panel_key(), open && mnk::capturing_rebind())
}

fn route(message: u32, wparam: usize, lparam: isize, open: bool, menu: u8, panel: u8, capturing: bool) -> For {
    const ALT: isize = 1 << 29;
    const F4: usize = 0x73;
    const PRINT_SCREEN: usize = 0x2c;
    // Page Up and Page Down turn pages in the open menu. Let rebind capture
    // explain a reserved key instead of accidentally changing the overlay.
    let figures = panel != 0 && wparam == usize::from(panel) && !(open && (capturing || matches!(panel, 0x21 | 0x22)));
    match (wparam, message) {
        (0x09, WM_SYSKEYDOWN | WM_SYSKEYUP | WM_KEYDOWN | WM_KEYUP) if lparam & ALT != 0 => For::Windows,
        (F4, WM_SYSKEYDOWN) if lparam & ALT != 0 => For::Windows,
        (_, WM_KEYUP | WM_SYSKEYUP) if wparam == usize::from(menu) => For::Nobody,
        (_, WM_KEYDOWN | WM_SYSKEYDOWN) if wparam == usize::from(menu) => For::Opening,
        // Windows may deliver Print Screen only on release. Handle it once even when both arrive.
        (PRINT_SCREEN, WM_KEYDOWN | WM_SYSKEYDOWN) if panel as usize == PRINT_SCREEN => For::Nobody,
        (PRINT_SCREEN, WM_KEYUP | WM_SYSKEYUP) if panel as usize == PRINT_SCREEN => {
            if open && capturing { For::Menu } else { For::Figures }
        }
        (_, WM_KEYUP | WM_SYSKEYUP) if figures => For::Nobody,
        (_, WM_KEYDOWN | WM_SYSKEYDOWN) if figures => For::Figures,
        (_, WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR) if open => For::Nobody,
        (_, WM_KEYDOWN | WM_SYSKEYDOWN) if open => For::Menu,
        _ => For::Windows,
    }
}

/// A message for the game's window. True: it was for a panel, and Windows has nothing more to do with it.
pub(crate) fn message(message: u32, wparam: usize, lparam: isize) -> bool {
    const STILL_DOWN: isize = 1 << 30;
    if THREAD.get().is_none() {
        return false;
    }
    let again = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN) && lparam & STILL_DOWN != 0;
    if wparam == 0x7a && matches!(message, WM_KEYUP | WM_SYSKEYUP) && mnk::ALERT_KEY.release() {
        return true;
    }
    match meant(message, wparam, lparam, open()) {
        // The overlay shortcut, menu and rebind capture all get first refusal.
        For::Windows if wparam == 0x7a && matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN) => {
            if again {
                return mnk::ALERT_KEY.reserved();
            }
            if !mnk::ALERT_KEY.press() {
                return false;
            }
            tell(Event::Alert);
        }
        For::Windows => return false,
        For::Figures if !again => tell(Event::Cycle),
        For::Opening if !again => toggle(),
        For::Menu => {
            // Read Shift with this message, before it can be released.
            // SAFETY: key state for the current window message queue.
            let shift = wparam == 0x09 && unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) } < 0;
            tell(Event::Key { vk: which(wparam, lparam), again, shift });
        }
        For::Nobody | For::Figures | For::Opening => {}
    }
    true
}

/// The key that went down: of those there are two of, which one.
fn which(wparam: usize, lparam: isize) -> u8 {
    const EXTENDED: isize = 1 << 24;
    const SHIFT: usize = 0x10;
    const CONTROL: usize = 0x11;
    const ALT: usize = 0x12;
    let right = lparam & EXTENDED != 0;
    match wparam {
        // SAFETY: a plain question.
        SHIFT => match unsafe { MapVirtualKeyW((lparam >> 16 & 0xff) as u32, MAPVK_VSC_TO_VK_EX) } {
            0xa1 => 0xa1,
            _ => 0xa0,
        },
        CONTROL => 0xa2 + u8::from(right),
        ALT => 0xa4 + u8::from(right),
        other => other as u8,
    }
}

/// What a key wants of the menu. (Held down, only the ones that go somewhere do it again.)
fn wanted(vk: u8, again: bool, shift: bool) -> Option<Do> {
    let what = match vk {
        0x26 => Do::Up,
        0x28 => Do::Down,
        0x25 => Do::Left,
        0x27 => Do::Right,
        0x0d => Do::Enter,
        0x1b => Do::Back,
        0x21 => Do::LeafBefore,
        0x09 if shift => Do::LeafBefore,
        0x22 | 0x09 => Do::LeafAfter,
        _ => return None,
    };
    (!again || matches!(what, Do::Up | Do::Down | Do::Left | Do::Right)).then_some(what)
}

/// The pads as the menu uses them: what goes down counts, and a direction that is held counts again and again.
#[derive(Default)]
struct Pads {
    held: Option<u32>,
    again: Option<(u32, Instant)>,
}

impl Pads {
    const DIRECTIONS: u32 = pad::UP | pad::DOWN | pad::LEFT | pad::RIGHT;
    const FIRST: Duration = Duration::from_millis(350);
    const EVERY: Duration = Duration::from_millis(90);

    /// The buttons that are pressed; the left stick is the four of the cross as well.
    fn buttons(now: &pad::PadState) -> u32 {
        let far = |v: f32, less: u32, more: u32| match v {
            ..=-0.6 => less,
            0.6.. => more,
            _ => 0,
        };
        now.buttons | far(now.left_y, pad::DOWN, pad::UP) | far(now.left_x, pad::LEFT, pad::RIGHT)
    }

    fn read(&mut self, buttons: u32, now: Instant) -> Option<Do> {
        // (What is held while the menu opens was meant for the game.)
        let before = self.held.replace(buttons).unwrap_or(buttons);
        let new = buttons & !before;
        let mut what = new;
        if new & Self::DIRECTIONS != 0 {
            self.again = Some((new & Self::DIRECTIONS, now + Self::FIRST));
        } else if let Some((which, at)) = self.again {
            if buttons & which == 0 {
                self.again = None;
            } else if now >= at {
                self.again = Some((which, now + Self::EVERY));
                what |= which;
            }
        }
        let all = [
            (pad::UP, Do::Up),
            (pad::DOWN, Do::Down),
            (pad::LEFT, Do::Left),
            (pad::RIGHT, Do::Right),
            (pad::A, Do::Enter),
            (pad::X, Do::Reset),
            (pad::B, Do::Back),
            (pad::LEFT_SHOULDER, Do::LeafBefore),
            (pad::RIGHT_SHOULDER, Do::LeafAfter),
        ];
        all.iter().find(|(button, _)| what & button != 0).map(|&(_, what)| what)
    }
}

/// All settings as the menu shows them.
fn leaves() -> Vec<Leaf> {
    use larp_game::settings::Page;
    let all = settings::shown();
    let mut options = all.iter().filter(|o| o.def.page != Page::Controller).map(item).collect::<Vec<_>>();
    let status = hustler_input::edge::unavailable();
    let touch = hustler_input::touchpad::unavailable();
    // Build the labels and capture help from the same live report status
    // as the touch rows. The last frame can predate a reconnect.
    let mut controls = controller::leaf(touch.is_none() && hustler_input::touchpad::split_requested());
    for option in all.iter().filter(|o| o.def.page == Page::Controller) {
        let mut row = item(option);
        use larp_game::settings::{Target, TouchOption};
        if let Target::Touch(key) = option.def.target {
            if let Some(reason) = touch {
                row.is = Is::Unavailable(reason);
                row.about = "Connect a DualSense or DualShock 4 with HID enabled and full reports. Saved gestures stay intact.".into();
            } else if !hustler_input::touchpad::map_ready() {
                if key == TouchOption::TouchInvert {
                    row.is = Is::Unavailable("No map hook");
                }
                if matches!(key, TouchOption::Touchpad | TouchOption::TouchSpeed | TouchOption::TouchInvert) {
                    row.about = "Map gestures unavailable this launch. Swipes still work. Check NativeAim and MenuMouse or use controller-only mode.".into();
                }
            } else if key == TouchOption::Touchpad && !hustler_input::touchpad::zoom_ready() {
                row.about = "One finger moves the map. Pinch zoom unavailable this launch. Swipes work outside the map.".into();
            }
        } else if matches!(option.def.target, Target::EdgeButton(_)) && let Some(reason) = status {
            row.is = Is::Unavailable(reason);
            row.about = "Connect a DualSense Edge with native HID input enabled. Full reports unlock these choices. Saved assignments stay intact.".into();
        }
        options.push(row);
    }
    let follow = controls.items.last().is_some_and(|i| i.key == "follow_pad").then(|| controls.items.pop().unwrap());
    arrange(options, controls.items, follow, touch.is_none())
}

/// Resolve Normal's stable identities before filtering, so a hidden row cannot
/// be appended a second time as a Native-specific setting.
fn arrange(options: Vec<Item>, pads: Vec<Item>, follow: Option<Item>, playstation: bool) -> Vec<Leaf> {
    arrange_with(options, pads, follow, playstation, render::dlss::menu_backend)
}

fn arrange_with(options: Vec<Item>, pads: Vec<Item>, follow: Option<Item>, playstation: bool, backend: impl FnOnce(u32) -> u32) -> Vec<Leaf> {
    use catalog::{Item as Entry, Tab};
    let selection = |key: &str| {
        let row = options.iter().find(|i| i.key == key)?;
        let def = larp_game::settings::SETTINGS.iter().find(|d| d.key == key)?;
        let index = match &row.is {
            Is::One { at, .. } => at.checked_sub(1).or_else(|| row.style.default?.checked_sub(1)),
            Is::Fixed { value, .. } if key == "upscaler_sharpening" => return value.parse().ok(),
            Is::Fixed { value, .. } => def.choice_index(value),
            Is::Custom { value, .. } => return value.parse().ok(),
            _ => None,
        };
        Some(index.and_then(|i| def.choices.get(i))?.value)
    };
    let provider = selection("upscaler").map(|id| (id as u32, backend(id as u32)));
    let value = |key: &str| {
        if key == "upscaler" && let Some((4, id)) = provider { return Some(f64::from(id)); }
        selection(key)
    };
    let mut assigned = std::collections::HashSet::new();
    let mut filtering_levels = None;
    let mut follow = follow;
    let mut pages = Vec::new();
    for &tab in Tab::shown() {
        let mut items = Vec::new();
        let mut headings = Vec::new();
        if tab == Tab::DualSense && !playstation {
            headings.push((catalog::FOR_PLAYSTATION, None, false));
        }
        for group in catalog::groups(tab) {
            let mut entries = Vec::new();
            for &entry in group.items {
                entries.push(match entry {
                    Entry::Option(key) => {
                        assigned.insert(key);
                        // Keep the requested provider's options editable even when it failed.
                        let visible = |k: &str| {
                            if key == "scaling_mode" && k == "upscaler" && let Some((_, id)) = provider {
                                return f64::from(id);
                            }
                            value(k).unwrap_or_default()
                        };
                        if !catalog::usable(key) || !catalog::relevant(key, &visible) {
                            continue;
                        }
                        let words = catalog::words(key);
                        let mut row = if let Some(found) = options.iter().find(|i| i.key == key) {
                            found.clone()
                        } else if key == "resolution" {
                            let size = PICTURE.load(Relaxed);
                            let value = if size >> 32 == 0 || size as u32 == 0 {
                                "Game".into()
                            } else {
                                format!("{}×{}", size >> 32, size as u32)
                            };
                            Item::new(key, words.label, words.about, None, Is::Fixed { value, by: "" })
                        } else {
                            let reason = match key {
                                "raw_reflections" => "Raw passes unavailable",
                                "reflex" => "NVIDIA Reflex unavailable",
                                "anti_lag" | "anti_lag_2" => "AMD Anti-Lag unavailable",
                                _ if key.starts_with("neural_rendering") => "Neural rendering unavailable",
                                _ if key.starts_with("ray_reconstruction") => "Ray Reconstruction unavailable",
                                "ray_regeneration" => crate::render::rr::amd::missing().unwrap_or("Ray Regeneration unavailable"),
                                _ => "Unavailable in Native",
                            };
                            let about = if key == "raw_reflections" {
                                "The raw reflection passes are unavailable. The game keeps filtering reflections."
                            } else { words.about };
                            Item::new(key, words.label, about, None, Is::Unavailable(reason))
                        };
                        // Normal has a 16x switch on Picture. Keep the additional
                        // Native levels in Advanced. Both edit the same setting,
                        // and a successful save rebuilds both from its file value.
                        if key == "anisotropic_filtering"
                            && matches!(row.is, Is::One { .. } | Is::Custom { .. })
                            && let Some(def) = larp_game::settings::SETTINGS.iter().find(|d| d.key == key)
                            && let (Some(off), Some(on)) = (def.choice_index("off"), def.choice_index("16x"))
                        {
                            filtering_levels = Some(row.clone());
                            row.style.kind = Some(catalog::Kind::Switch);
                            row.style.order = vec![off + 1, on + 1];
                            row.style.on = Some(on + 1);
                            if let Is::Custom { of, .. } = &mut row.is {
                                row.is = Is::One { of: std::mem::take(of), at: off + 1 };
                            }
                        }
                        // Keep the current shortcut reachable even if the file
                        // already assigns it to another action. Skip new conflicts.
                        if matches!(key, "panel_key" | "menu_key" | "first_person_key")
                            && let Some(def) = larp_game::settings::SETTINGS.iter().find(|d| d.key == key) {
                            let current = value(key);
                            let other = match key {
                                "panel_key" => value("menu_key"),
                                "menu_key" => value("panel_key"),
                                _ => None,
                            };
                            row.style.order.retain(|&i| {
                                let vk = def.choices[i - 1].value;
                                current == Some(vk) || vk == 0.0 ||
                                    (Some(vk) != other && mnk::check_shortcut(vk as u8).is_ok())
                            });
                        }
                        if key == "upscaler" { row.style.provider = provider; }
                        if key == "upscaler_mode" {
                            mode_choices(&mut row, render::dlss::native_available());
                        }
                        row.label = words.label;
                        if !matches!(row.is, Is::Unavailable(_)) && !key.starts_with("controller_touchpad")
                            && key != "frame_generator" {
                            row.about = if key == "upscaler_sharpener" {
                                "RCAS, CAS and NIS work with DLSS, FSR and XeSS. Set Sharpness to Off to disable the filter."
                            } else if key == "frame_rate" {
                                "Defaults to 60 FPS. Auto stays just below the display's refresh rate. Sync uses Sync interval in Advanced."
                            } else if key == "sync_interval" {
                                "Refreshes per frame. Set Frame rate limit to Sync in Display to use this setting. V-Sync is separate."
                            } else if key == "taa" {
                                "Smooths jagged edges. 0 turns TAA off. By default, DLSS, FSR and XeSS temporarily keep TAA on for jitter without changing your saved 0."
                            } else if key == "frame_warp" {
                                "Experimental. Shifts each frame to your latest aim. Needs an RTX GPU. Works with upscaling off, too. Use DLSS frame generation or turn frame generation off."
                            } else {
                                words.about
                            }.into();
                        }
                        row
                    }
                    Entry::Control(id) => controls::item(id),
                    // Only in a renderer with path tracing ([`Tab::shown`]).
                    Entry::Tracing(_) => continue,
                    Entry::Pad(index) => {
                        let at = if index == catalog::RESET_BUTTONS { catalog::PAD_ACTIONS.len() } else { index as usize };
                        let Some(mut row) = pads.get(at).cloned() else { continue };
                        let words = catalog::pad_words(index);
                        row.label = words.label;
                        if !matches!(row.is, Is::Unavailable(_)) {
                            row.about = words.about.into();
                        }
                        row
                    }
                });
            }
            if !group.title.is_empty() && (group.major || !entries.is_empty()) {
                headings.push((group.title, group.note, group.major));
            }
            if let Some(first) = entries.first_mut() {
                first.style.headings = std::mem::take(&mut headings);
            }
            items.extend(entries);
        }
        match tab {
            Tab::Controls if mnk::enabled() => items.push(controls::walk()),
            Tab::Controller => items.extend(follow.take()),
            _ => {}
        }
        pages.push(Leaf { name: tab.name(), items });
    }
    let mut extras = options.into_iter().filter(|i| !assigned.contains(i.key)).chain(filtering_levels);
    if let Some(mut first) = extras.next() {
        first.style.headings.push(("Native", None, false));
        let advanced = &mut pages.last_mut().unwrap().items;
        advanced.push(first);
        advanced.extend(extras);
    }
    pages
}

/// Removing a choice from the navigation order must not renumber the file
/// indices. Show the actual fallback and keep the saved value for next time.
fn mode_choices(row: &mut Item, available: bool) {
    row.style.native_mode = Some(available);
    if available { return; }
    let Some(def) = larp_game::settings::SETTINGS.iter().find(|d| d.key == row.key) else { return };
    let (Some(native), Some(quality)) = (def.choice_index("native"), def.choice_index("quality")) else { return };
    let (native, quality) = (native + 1, quality + 1);
    row.style.order.retain(|&index| index != native);
    if row.style.default == Some(native) { row.style.default = Some(quality); }
    match &mut row.is {
        Is::One { at, .. } if *at == native => *at = quality,
        Is::Fixed { value, .. } if value.eq_ignore_ascii_case("native") => *value = "Quality".into(),
        _ => {}
    }
}

fn item(o: &settings::Shown) -> Item {
    let mut row = native_item(o);
    row.style.started = o.started.map(|i| i + 1);
    let Some(def) = catalog_source::definitions().find(|d| d.key == o.def.key) else { return row };
    row.style.kind = Some(match catalog::kind(def) {
        catalog::Kind::Switch if o.def.choices.len() > 2 => catalog::Kind::Stepper,
        kind => kind,
    });
    row.style.default = o.def.choice_index(&o.usual).map(|i| i + 1);
    if row.style.kind == Some(catalog::Kind::Switch) {
        row.style.on = o.def.choices.iter().position(|v| v.value != 0.0).map(|i| i + 1);
    }
    let mut order = catalog::order(def).into_iter().filter_map(|i| {
        let c = &def.choices[i];
        o.def.choices.iter().position(|other| other.text.eq_ignore_ascii_case(c.text))
            .or_else(|| o.def.choices.iter().position(|other| (other.value - c.value).abs() < 1e-6))
            .map(|i| i + 1)
    }).collect::<Vec<_>>();
    // Preserve extra choices offered by this host, including renderer-specific options.
    let mut seen = std::collections::HashSet::new();
    order.retain(|i| seen.insert(*i));
    order.extend((1..=o.def.choices.len()).filter(|i| !seen.contains(i)));
    if o.def.key == "frame_rate" {
        order = (1..=o.def.choices.len()).collect();
    } else if o.def.choices.len() > def.choices.len() && o.def.key != "upscaler" {
        order.sort_by(|&a, &b| o.def.choices[a - 1].value.total_cmp(&o.def.choices[b - 1].value));
    }
    if matches!(o.def.key, "controller_light_bar_color" | "controller_light_bar_jason" | "controller_light_bar_lucia") {
        order.insert(0, 0);
    }
    row.style.order = order;
    row
}

fn native_item(o: &settings::Shown) -> Item {
    use larp_game::settings::When;
    let when = match o.def.when {
        When::Now => None,
        When::Reset => Some("Now, the picture resets once"),
        When::Start(_) => Some("Next start"),
    };
    let is = match &o.fixed {
        Some((value, by)) => Is::Fixed { value: value.clone(), by },
        None => {
            let usual = if !catalog_source::definitions().any(|def| def.key == o.def.key) {
                if o.usual.is_empty() { "default".into() } else { format!("default ({})", o.usual) }
            } else if o.usual.is_empty() {
                "Game".into()
            } else {
                catalog::capital(&o.usual)
            };
            let mut of: Vec<_> = std::iter::once(usual).chain(o.def.choices.iter().map(|c| catalog::choice(o.def.key, c.text).into_owned())).collect();
            let at = if let Some((value, next)) = &o.custom && o.def.target != larp_game::settings::Target::TextureBias {
                return Item { style: Default::default(), key: o.def.key, label: o.def.label, about: o.def.about.into(), when, is: Is::Custom { of, value: value.clone(), next: next + 1 } };
            } else if let Some((custom, _)) = &o.custom {
                of.push(custom.clone());
                of.len() - 1
            } else {
                o.pick.map_or(0, |pick| pick + 1)
            };
            Is::One { of, at }
        }
    };
    Item { style: Default::default(), key: o.def.key, label: o.def.label, about: o.def.about.into(), when, is }
}

fn theme() -> &'static larp_overlay::Theme {
    static THEME: OnceLock<larp_overlay::Theme> = OnceLock::new();
    THEME.get_or_init(|| larp_overlay::Theme::parse(&std::env::var("LARP_OVERLAY_THEME").unwrap_or_default()))
}

/// What the thread has.
#[derive(Default)]
struct Panels {
    menu: Option<Menu>,
    pads: Pads,
    /// The figures: how much of them is painted, and when they are painted anew.
    figures: u8,
    style: settings::Appearance,
    advisor: advisor::Advisor,
    progress: progress::Progress,
    view: advisor::View,
    load: Option<Load>,
    next: Option<Instant>,
    /// F10, F9, performance alert and shader progress.
    painted: [Option<Arc<Pane>>; 4],
    /// The size of the picture they were painted for.
    picture: [u32; 2],
}

impl Panels {
    /// How often the pads are read while the menu is open.
    const PADS: Duration = Duration::from_millis(12);
    /// How often there are new figures.
    const FIGURES: Duration = Duration::from_millis(250);

    fn run(mut self, heard: &Receiver<Event>) {
        let hidden = progress::hidden(
            crate::start::desktop::keys().is_some_and(|keys| keys.hide_pipeline_banner()),
            &std::env::var("LARP_HIDE_PIPELINE_BANNER").unwrap_or_default(),
            &std::env::var("LARP_PIPELINE_BANNER").unwrap_or_default(),
        );
        self.progress.start(hidden, render::shader_progress);
        loop {
            let event = if self.menu.is_some() {
                heard.recv_timeout(Self::PADS)
            } else if let Some(next) = self.next.into_iter().chain(self.advisor.deadline()).chain(self.progress.next).min() {
                heard.recv_timeout(next.saturating_duration_since(Instant::now()))
            } else {
                heard.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            let event = match event {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            self.turn(event, Instant::now());
        }
    }

    fn turn(&mut self, event: Option<Event>, now: Instant) {
        let packed = PICTURE.load(Relaxed);
        let picture = [(packed >> 32) as u32, packed as u32];
        let another = std::mem::replace(&mut self.picture, picture) != picture;
        let had_menu = self.menu.is_some();
        let mut menu_changed = another;
        if matches!(event, Some(Event::Cycle)) {
            // Refreshing the menu discards its pending edit. Finish it first,
            // including a pending overlay selection that this press advances.
            if let Some(menu) = &mut self.menu
                && let Some(act) = menu.settle()
            {
                done(menu, act);
            }
            let result = settings::cycle_overlay();
            if let Err(why) = &result {
                tracing::warn!("panels: perf_overlay: {why}");
            }
            if let Some(menu) = &mut self.menu {
                menu.renew(leaves());
                menu.cycled(result);
                menu_changed = true;
            }
        }
        if open() && self.menu.is_none() {
            let mut menu = Menu::new(leaves());
            if let Some(first) = settings::trouble().or_else(|| mnk::trouble().into_iter().next()) {
                menu.tells(first);
            }
            pointer::set_open(true);
            self.menu = Some(menu);
            self.pads = Pads::default();
            menu_changed = true;
        }
        if let Some(menu) = &mut self.menu {
            let mut acts = Vec::new();
            if !open() {
                // (The key that closes it ends what was begun.)
                acts.extend(menu.settle());
                acts.push(Act::Close);
            }
            if menu.connection_changed("controller_edge_left_fn", hustler_input::edge::unavailable)
                || menu.connection_changed("controller_touchpad", hustler_input::touchpad::unavailable)
                || menu.backend_changed(render::dlss::menu_backend)
            {
                menu.renew(leaves());
                menu_changed = true;
            }
            if matches!(event, Some(Event::Suspend)) || pointer::foreground().is_none() {
                // A neutral reading while in the background is not a release.
                // Seed the edge detector again with the next foreground sample.
                if matches!(event, Some(Event::Suspend)) || self.pads.held.is_some() || menu.listens() || menu.capturing() {
                    self.pads = Pads::default();
                    pointer::cancel();
                    menu.suspend(&mut acts);
                    menu_changed = true;
                }
            } else if open() {
                let pad = hustler_input::menu_pad();
                let nav = if let Some(pad) = &pad {
                    self.pads.read(Pads::buttons(pad), now)
                } else {
                    self.pads = Pads::default();
                    None
                };
                let cancel = matches!(event, Some(Event::Key { vk: 0x1b, again: false, .. }));
                match event {
                    _ if menu.capturing() => {}
                    Some(Event::Key { vk: 0x2e, again: false, .. }) if !menu.listens() => {
                        acts.extend(menu.resetting());
                    }
                    Some(Event::Key { vk, again, .. }) if menu.listens() => {
                        if !again {
                            acts.extend(menu.heard(vk));
                        }
                    }
                    Some(Event::Key { vk, again, shift }) => {
                        if menu.camera_shortcut(vk, again, mnk::first_person_key(), &mut acts) {
                            menu_changed = true;
                        } else if let Some(what) = wanted(vk, again, shift) {
                            acts.extend(menu.act(what, now));
                            menu_changed = true;
                        }
                    }
                    _ => {}
                }
                if menu.listens() {
                    acts.extend(mnk::take_rebind_mouse_vk().map(|vk| menu.heard(vk)).unwrap_or_default());
                }
                if let Some(what) = nav && !menu.capturing() {
                    // (No button of a pad can be a key.)
                    let what = if menu.listens() { menu.heard(0x1b) } else { menu.act(what, now) };
                    acts.extend(what);
                    menu_changed = true;
                }
                if menu.capturing() {
                    self.pads.again = None;
                    let held = pad.as_ref().map_or(0, hustler_input::remap::held);
                    acts.extend(menu.capture(held, cancel || !open(), now));
                    menu_changed |= !menu.capturing();
                }
                if open() && !menu_changed && !menu.capturing() && !menu.listens() && acts.is_empty() && nav.is_none() {
                    menu_changed |= menu.pointer(pointer::take(), now, &mut acts);
                } else {
                    pointer::cancel();
                }
            }
            acts.extend(menu.due(now));
            menu_changed |= !acts.is_empty();
            let closes = acts.contains(&Act::Close);
            for act in acts {
                done(menu, act);
            }
            if closes {
                mnk::set_capturing_rebind(false);
                OPEN.store(false, Relaxed);
                pointer::set_open(false);
                self.menu = None;
            } else {
                menu_changed |= menu.refresh_generation(now, render::framegen::generation);
                menu_changed |= menu.refresh_hdr(render::hdr::active_peak());
                menu_changed |= menu.refresh_warp(render::framewarp::menu_status);
                menu_changed |= menu.sample(now);
            }
        }
        let figures = FIGURES.load(Relaxed);
        let mode = advisor::Mode::from_setting(ALERTS.load(Relaxed));
        let old = self.view;
        if matches!(event, Some(Event::Alert)) {
            self.advisor.press(old);
        }
        let menu = self.menu.is_some();
        self.advisor.update(now, mode, menu || figures != 0, render::frames::so_far(), |fps, need_busy| {
            let compact_only = !menu && figures == 1 && mode != advisor::Mode::Always;
            load::sample(fps, need_busy && !compact_only)
        });
        self.view = self.advisor.view(mode, mnk::menu_key(), mnk::panel_key() == 0x7a);
        menu_changed |= menu && old != self.view;
        let before = self.style;
        if menu_changed || another || matches!(event, Some(Event::Restyle)) || figures != self.figures {
            self.style = settings::appearance(self.menu.as_mut().and_then(Menu::preview));
        }
        let opacity_changed = before.opacity != self.style.opacity;
        menu_changed |= self.menu.is_some() && (opacity_changed
            || before.menu_opacity != self.style.menu_opacity || before.menu != self.style.menu);
        let progress_changed = if picture.contains(&0) {
            self.progress.next = None;
            false
        } else {
            self.progress.tick(now, render::shader_progress)
        };
        let notice_changed = another || opacity_changed || menu != had_menu || before.position != self.style.position
            || old.banner_changed(self.view) || (!menu && progress_changed);
        let move_panel = notice_changed || menu_changed || before.position != self.style.position
            || before.scale != self.style.scale || before.panel_opacity != self.style.panel_opacity;
        let figures_due = figures > 0 && (another || move_panel || figures != self.figures || self.next.is_none_or(|next| now >= next));
        if !menu_changed && !figures_due && !notice_changed && figures == self.figures {
            return;
        }
        self.figures = figures;
        if picture.contains(&0) {
            mnk::ALERT_KEY.arm(false);
            return;
        }
        if menu_changed {
            let opacity = (self.style.menu_opacity.unwrap_or(self.style.opacity) * 100.0).round() as u32;
            let theme = theme().for_opacity(opacity);
            let generating = render::framegen::last_output().is_some_and(|g| g.frames.shown > 1);
            let limiter = self.view.with_generation(generating).menu_limiter();
            self.painted[0] = self.menu.as_mut().and_then(|menu| menu.draw(picture, self.style, &theme, limiter));
        }
        // Normal reserves space only for top anchors. A tall bottom panel
        // can reach the notices, so fit it after their bounds are known.
        let bottom = self.bottom_panel();
        if bottom && notice_changed {
            self.notices(fit::Room::default());
        }
        let previous = self.room();
        if figures == 0 {
            (self.painted[1], self.next, self.load) = (None, None, None);
        } else if figures_due {
            self.next = Some(now + Self::FIGURES);
            let all = figures == 2;
            let load = self.load.get_or_insert_with(Load::default);
            let (times, presented, count) = render::frames::hud();
            let mut numbers = Figures::of_interval(&times, count);
            numbers.shown = presented;
            numbers.sizes = render::dlss::dispatch_sizes();
            if all {
                numbers.warp = render::framewarp::status();
                load.fill(&mut numbers, now);
            } else {
                load.compact();
            }
            self.painted[1] = {
                let mut view = numbers.view(all, None);
                view.limiter = self.view.panel_limiter(&view);
                self.hud(&view)
            };
        }
        let room = self.room();
        if !bottom && (notice_changed || previous != room) {
            self.notices(room);
        }
        mnk::ALERT_KEY.arm(self.takes_alert_key());
        // Normal draws the corner first, then progress, the alert and finally F10.
        let panes: Vec<_> = [1, 3, 2, 0].into_iter().filter_map(|i| self.painted[i].clone()).collect();
        let any = !panes.is_empty();
        *lock(&PANES) = panes;
        ANY.store(any, Release);
    }

    /// F9 owns its chosen corner. Only a collision with F10 hides it.
    fn bottom_panel(&self) -> bool {
        matches!(self.style.position, 2 | 3 | 5)
    }

    fn hud_fit(&self, view: &larp_overlay::PerfView) -> Option<figures::Fit> {
        let fit = |top| figures::fit(self.picture, top, view.size(), self.style.scale, self.style.position);
        let covers = |f: &figures::Fit, p: &Pane| (0..2).all(|i| f.at[i] < p.at[i] + p.size[i] && p.at[i] < f.at[i] + f.size[i]);
        let mut fitted = fit(0)?;
        if self.bottom_panel() {
            let notices = self.painted[2..].iter().flatten();
            if notices.clone().any(|p| covers(&fitted, p)) {
                let top = notices.map(|p| p.at[1] + p.size[1]).max()?;
                fitted = fit(top)?;
            }
        }
        if self.painted[0].as_deref().is_some_and(|menu| covers(&fitted, menu)) {
            return None;
        }
        Some(fitted)
    }

    fn hud(&self, view: &larp_overlay::PerfView) -> Option<Arc<Pane>> {
        let theme = theme();
        let fitted = self.hud_fit(view)?;
        let opacity = (self.style.panel_opacity.unwrap_or(self.style.opacity) * 100.0).round() as u32;
        let picture = view.draw_native(&theme.for_opacity(opacity), fitted.scale, opacity);
        Some(Arc::new(Pane { at: fitted.at, size: [picture.width, picture.height], texels: figures::texels(&picture) }))
    }

    fn room(&self) -> fit::Room {
        let mut room = fit::Room::default();
        if let Some(panel) = &self.painted[1] {
            use PanelPosition::*;
            let position = match self.style.position {
                1 => TopRight,
                2 => BottomLeft,
                3 => BottomRight,
                4 => TopCenter,
                5 => BottomCenter,
                _ => TopLeft,
            };
            let [x, y] = panel.at;
            room.reserve(position, fit::Fit { x, y, scale: 1.0, most: 0.0 }, panel.size[0], panel.size[1]);
        }
        room
    }

    fn notices(&mut self, mut room: fit::Room) {
        if self.menu.is_some() {
            self.painted[2] = None;
            self.painted[3] = None;
            return;
        }
        let opacity = (self.style.opacity * 100.0).round() as u32;
        let theme = theme().for_opacity(opacity);
        let draw = |room, view: larp_overlay::Notice| {
            let f = fit::notice(self.picture.into(), room, &view)?;
            let picture = view.draw_with_opacity(&theme, f.scale, f.most, opacity);
            Some(Arc::new(pane(picture, [f.x, f.y])))
        };
        let progress = self.progress.notice().and_then(|view| draw(room, view));
        if let Some(p) = &progress {
            room.top_bottom = p.at[1] + p.size[1];
        }
        self.painted[2] = self.view.notice(progress.is_some()).and_then(|view| draw(room, view));
        self.painted[3] = progress;
    }

    fn takes_alert_key(&self) -> bool {
        self.menu.is_none() && self.view.takes_key() && (self.painted[2].is_some() || self.view.always())
    }
}

/// Does what the player wanted, and lets the menu say how it went.
fn done(menu: &mut Menu, act: Act) {
    let (key, went) = match act {
        Act::Camera => {
            settings::change_first_person();
            menu.renew(leaves());
            return;
        }
        Act::Close => return,
        Act::Listen(on) => return mnk::set_capturing_rebind(on),
        Act::Set { key, to } if controls::has(key) => (key, controls::set(key, to)),
        Act::Set { key, to } => (key, settings::choose(key, to.checked_sub(1))),
        Act::Bind { key, to } => (key, controls::bind(key, to)),
        Act::Pad { key, seat, button, at } => (key, settings::controller::bind(seat, button, at)),
        Act::Told(key @ ("reset_pad" | "follow_pad")) => (key, settings::controller::reset(key == "follow_pad")),
        Act::Told(key) => (key, controls::told(key)),
        Act::Reset(key, id) => (key, controls::reset(id)),
    };
    if let Err(why) = &went {
        tracing::warn!("panels: {key}: {why}");
    }
    menu.renew(leaves());
    menu.went(key, went);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_and_menu_capture_get_f11_before_the_advisor() {
        for msg in [WM_KEYDOWN, WM_SYSKEYDOWN] {
            assert_eq!(route(msg, 0x7a, 0, false, 0x79, 0x7a, false), For::Figures);
            assert_eq!(route(msg, 0x7a, 0, true, 0x79, 0x7a, true), For::Menu);
            assert_eq!(route(msg, 0x7a, 0, true, 0x79, 0x78, false), For::Menu);
            assert_eq!(route(msg, 0x7a, 0, false, 0x79, 0x78, false), For::Windows);
        }
    }

    #[test]
    fn f9_uses_the_native_header_in_the_same_raster_and_keeps_the_menu_clear() {
        let style = settings::Appearance { opacity: 0.6, ..Default::default() };
        let mut panels = Panels { picture: [1920, 1080], style, ..Default::default() };
        let theme = larp_overlay::Theme::parse(&std::env::var("LARP_OVERLAY_THEME").unwrap_or_default()).for_opacity(60);
        for full in [false, true] {
            let view = Figures::of_frames(&[20.0; 120]).view(full, None);
            let f = figures::fit(panels.picture, 0, view.size(), 1.0, 0).unwrap();
            let raster = panels.hud(&view).unwrap();
            let normal = view.draw_with_opacity(&theme, f.scale, 60);
            assert_eq!(raster.at, f.at);
            assert_eq!(raster.size, [normal.width, normal.height]);
            assert_eq!(raster.texels, figures::texels(&view.draw_native(&theme, f.scale, 60)));
            let other = figures::texels(&normal);
            assert_ne!(raster.texels, other);
            let below = raster.size[0] as usize * (64.0 * f.scale).ceil() as usize;
            assert_eq!(raster.texels[below..], other[below..]);
            panels.painted[0] = Some(raster);
            assert!(panels.hud(&view).is_none());
            panels.painted[0] = None;
            assert!(panels.hud(&view).is_some());
        }
    }

    #[test]
    fn opacity_overrides_affect_only_their_own_background() {
        let view = Figures::of_frames(&[20.0; 120]).view(false, None);
        let mut panels = Panels { picture: [1920, 1080], ..Default::default() };
        let menu = |panels: &Panels| {
            let mut menu = Menu::new(leaves());
            let opacity = (panels.style.menu_opacity.unwrap_or(panels.style.opacity) * 100.0).round() as u32;
            let picture = menu.draw(panels.picture, panels.style, &theme().for_opacity(opacity), None).unwrap();
            picture.texels.clone()
        };
        panels.style.opacity = 0.6;
        let shared = panels.hud(&view).unwrap();
        let original = menu(&panels);
        panels.style.menu_opacity = Some(0.4);
        let lighter = menu(&panels);
        assert_ne!(original, lighter);
        assert_eq!(panels.hud(&view).unwrap().texels, shared.texels);
        panels.style.panel_opacity = Some(1.0);
        let opaque = panels.hud(&view).unwrap();
        assert!(opaque.texels != shared.texels);
        assert_eq!(menu(&panels), lighter);
        assert!(panels.progress.tick(Instant::now(), || (0, 20, Default::default())));
        panels.notices(panels.room());
        let notice = panels.painted[3].as_ref().unwrap();
        let [w, h] = notice.size;
        assert_eq!(notice.texels.len(), (w * h) as usize);
        assert!(notice.texels.iter().any(|pixel| pixel >> 24 == 153));
        panels.style.opacity = 1.0;
        panels.style.panel_opacity = None;
        assert_eq!(panels.hud(&view).unwrap().texels, opaque.texels);
        panels.style.menu_opacity = None;
        assert_ne!(menu(&panels), lighter);
        assert_ne!(menu(&panels), original);
    }

    fn busy_panels() -> Panels {
        let style = settings::Appearance { position: 4, opacity: 0.6, ..Default::default() };
        let mut panels = Panels { picture: [1920, 1080], style, ..Default::default() };
        let start = Instant::now();
        assert!(panels.progress.tick(start, || (0, 25, Default::default())));
        for i in 0..=8 {
            let now = start + Duration::from_secs(i);
            panels.advisor.update(now, advisor::Mode::Auto, false, i * 30, |fps, _| advisor::Sample {
                fps, commit: Some(64 << 20), world: true, ..Default::default()
            });
        }
        panels.view = panels.advisor.view(advisor::Mode::Auto, 0x79, false);
        panels
    }

    #[test]
    fn the_corner_stays_put_and_progress_takes_the_first_notice_slot() {
        let mut panels = busy_panels();
        let view = Figures::of_frames(&[20.0; 120]).view(false, None);
        let corner = panels.hud(&view).unwrap();
        panels.painted[1] = Some(corner.clone());
        panels.notices(panels.room());
        let progress = panels.painted[3].as_ref().unwrap();
        let warning = panels.painted[2].as_ref().unwrap();
        assert!(corner.at[1] + corner.size[1] < progress.at[1]);
        assert!(progress.at[1] + progress.size[1] < warning.at[1]);
        assert_eq!(panels.hud(&view).unwrap().at, corner.at);
        assert!(panels.takes_alert_key());

        panels.menu = Some(Menu::new(leaves()));
        panels.notices(panels.room());
        assert!(panels.painted[2..].iter().all(Option::is_none));
        assert!(!panels.takes_alert_key());
        panels.menu = None;
        panels.notices(panels.room());
        assert!(panels.painted[2..].iter().all(Option::is_some));
        assert!(panels.takes_alert_key());
    }

    #[test]
    fn a_tall_bottom_panel_only_shrinks_when_it_would_cover_a_notice() {
        let mut panels = busy_panels();
        panels.picture = [1280, 720];
        panels.style.scale = 2.5;
        let mut stats = Figures::of_frames(&[20.0; 720]);
        stats.card = Some(96.0);
        stats.card_memory = Some(figures::vram([7 << 30, 8 << 30, 10 << 30], None));
        stats.memory = Some([2 << 30, 5 << 30, 16 << 30]);
        stats.processor = Some([21.5, 35.0]);
        stats.thread = Some(86.0);
        stats.sizes = Some(([960, 540], [1280, 720]));
        stats.pipelines = [200, 3, 22];
        let view = stats.view(true, None);
        for position in [5, 2, 3] {
            panels.style.position = position;
            let large = panels.hud(&view).unwrap();
            panels.notices(panels.room());
            let reduced = panels.hud(&view).unwrap();
            for notice in panels.painted[2..].iter().flatten() {
                assert!(notice.at[1] + notice.size[1] <= reduced.at[1]);
            }
            assert!(reduced.size[1] < large.size[1]);
            assert_eq!(large.at[1] + large.size[1], reduced.at[1] + reduced.size[1]);
            panels.menu = Some(Menu::new(leaves()));
            panels.notices(panels.room());
            assert_eq!(panels.hud(&view).unwrap().size, large.size);
            panels.menu = None;
        }
    }

    #[test]
    fn f11_only_dismisses_a_visible_auto_warning_and_leaves_progress_alone() {
        let mut panels = busy_panels();
        panels.picture = [1, 1];
        panels.notices(panels.room());
        assert!(panels.painted[2..].iter().all(Option::is_none));
        assert!(!panels.takes_alert_key());
        panels.picture = [1280, 720];
        panels.view = panels.advisor.view(advisor::Mode::Auto, 0x79, true);
        panels.notices(panels.room());
        assert!(panels.painted[2].is_some());
        assert!(!panels.takes_alert_key());
        panels.view = panels.advisor.view(advisor::Mode::Auto, 0x79, false);
        panels.notices(panels.room());
        assert!(panels.takes_alert_key());
        panels.advisor.press(panels.view);
        panels.view = panels.advisor.view(advisor::Mode::Auto, 0x79, false);
        panels.notices(panels.room());
        assert!(panels.painted[2].is_none());
        assert!(panels.painted[3].is_some());
        assert!(!panels.takes_alert_key());
    }

    #[test]
    fn menu_key_routes_releases_and_keeps_alt_f4_available() {
        for menu in [0x70u8, 0x71, 0x72, 0x73, 0x79] {
            for open in [false, true] {
                for down in [WM_KEYDOWN, WM_SYSKEYDOWN] {
                    assert_eq!(route(down, menu.into(), 0, open, menu, 0x78, false), For::Opening);
                }
                for up in [WM_KEYUP, WM_SYSKEYUP] {
                    assert_eq!(route(up, menu.into(), 1 << 30, open, menu, 0x78, false), For::Nobody);
                }
                assert_eq!(route(WM_SYSKEYDOWN, 0x73, 1 << 29, open, menu, 0x78, false), For::Windows);
            }
            if menu != 0x79 {
                assert_eq!(route(WM_SYSKEYDOWN, 0x79, 0, false, menu, 0x78, false), For::Windows);
            }
        }
    }

    #[test]
    fn overlay_key_respects_windows_navigation_capture_and_off() {
        let route = |message, key, flags, open, panel, capture| super::route(message, key, flags, open, 0x79, panel, capture);
        let route_key = |key, open, capture| route(WM_KEYDOWN, key as usize, 0, open, key, capture);
        for vk in [0x21, 0x22, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x91] {
            assert_eq!(route_key(vk, false, false), For::Figures);
            assert_eq!(route_key(vk, true, true), For::Menu);
        }
        for vk in [0x21, 0x22] {
            assert_eq!(route_key(vk, true, false), For::Menu);
        }
        assert_eq!(route(WM_SYSKEYDOWN, 0x73, 1 << 29, true, 0x73, false), For::Windows);
        assert_eq!(route(WM_KEYDOWN, 0x78, 0, false, 0, false), For::Windows);
        assert_eq!(route(WM_KEYDOWN, 0x78, 0, false, 0x70, false), For::Windows);
        assert_eq!(route(WM_SYSKEYDOWN, 0x79, 0, false, 0, false), For::Opening);
        assert_eq!(route(WM_CHAR, 0x70, 0, false, 0x70, false), For::Windows);
        assert_eq!(route_key(0x2c, false, false), For::Nobody);
        // Rebind must still be listening at release, even when there was a down.
        for (down, up) in [(WM_KEYDOWN, WM_KEYUP), (WM_SYSKEYDOWN, WM_SYSKEYUP)] {
            assert_eq!(route(down, 0x2c, 0, true, 0x2c, true), For::Nobody);
            assert_eq!(route(up, 0x2c, 1 << 30, true, 0x2c, true), For::Menu);
        }
        assert_eq!(route(WM_KEYUP, 0x2c, 1 << 30, false, 0x2c, false), For::Figures);
    }

    #[test]
    fn colour_filter_offers_normal_and_native_steps_in_order() {
        let key = "color_filter";
        let def = larp_game::settings::SETTINGS.iter().find(|s| s.key == key).unwrap();
        let shown = settings::Shown { def, usual: "0%".into(), pick: None, started: None, custom: None, fixed: None };
        let mut menu = Menu::new(vec![Leaf { name: "Picture", items: vec![item(&shown)] }]);
        for percent in [10, 20, 25, 30, 40, 50, 60, 70, 75, 80, 90, 100] {
            assert!(menu.act(Do::Right, Instant::now()).is_empty());
            let Some(Act::Set { to, .. }) = menu.settle() else { panic!("expected {percent}%") };
            let choice = &def.choices[to - 1];
            assert_eq!(choice.text, format!("{percent}%"));
            assert_eq!(choice.value, f64::from(percent));
        }
        assert_eq!(menu.act(Do::Reset, Instant::now()), [Act::Set { key, to: 0 }]);
    }

    #[test]
    fn a_custom_texture_bias_shows_its_value_and_can_turn_back_to_default() {
        let def = larp_game::settings::SETTINGS.iter().find(|s| s.key == "texture_bias").unwrap();
        let shown = settings::Shown { def, usual: "off".into(), pick: None, started: None, custom: Some(("-0.35".into(), 0)), fixed: None };
        let bias = item(&shown);
        let Is::One { of, at } = &bias.is else { panic!("the file's offset is editable") };
        assert_eq!(of[*at], "-0.35");
        assert_eq!(of[0], "default (off)");
        let mut menu = Menu::new(vec![Leaf { name: "Picture", items: vec![bias] }]);
        assert!(menu.act(Do::Right, Instant::now()).is_empty());
        assert_eq!(menu.settle(), Some(Act::Set { key: "texture_bias", to: 0 }));
    }

    #[test]
    fn keys_go_to_the_menu_only_while_it_is_open() {
        assert_eq!((wanted(0x26, true, false), wanted(0x0d, false, false), wanted(0x0d, true, false), wanted(b'W', false, false)), (Some(Do::Up), Some(Do::Enter), None, None));
        const RIGHT: isize = 1 << 24;
        assert_eq!([which(0x11, 0), which(0x11, RIGHT), which(0x12, RIGHT), which(b'Q'.into(), RIGHT)], [0xa2, 0xa3, 0xa5, b'Q']);
        // (The left and the right one have places of their own on every keyboard.)
        assert_eq!([which(0x10, 0x2a << 16), which(0x10, 0x36 << 16)], [0xa0, 0xa1]);
        // Alt+F4 ends the game with the menu open too; F4 alone, and Alt with another key, are the menu's.
        const ALT: isize = 1 << 29;
        let to = |message, wparam, lparam| meant(message, wparam, lparam, true);
        assert_eq!(to(WM_SYSKEYDOWN, 0x73, ALT), For::Windows);
        assert_eq!(to(WM_SYSKEYDOWN, 0x73, ALT | 1 << 30), For::Windows);
        assert_eq!(to(WM_KEYDOWN, 0x73, 0), For::Menu);
        assert_eq!(to(WM_SYSKEYDOWN, b'Q'.into(), ALT), For::Menu);
        assert_eq!((to(WM_SYSCHAR, b'q'.into(), ALT), to(WM_KEYUP, b'Q'.into(), 0)), (For::Nobody, For::Nobody));
        assert_eq!((to(WM_SYSKEYDOWN, 0x79, 0), to(WM_KEYDOWN, 0x78, 0), to(WM_KEYUP, 0x78, 0)), (For::Opening, For::Figures, For::Nobody));
        assert_eq!([(WM_KEYDOWN, 0x57), (WM_KEYUP, 0x57), (WM_SYSKEYDOWN, 0x73)].map(|(m, vk)| meant(m, vk, 0, false)), [For::Windows; 3]);
        // Without the thread nobody would close it again.
        assert!(!message(WM_KEYDOWN, 0x79, 0) && !open());
    }

    #[test]
    fn overlay_and_capture_keep_priority_over_the_camera_shortcut() {
        let f7 = 0x76;
        assert_eq!(route(WM_KEYDOWN, f7, 0, true, 0x79, 0x78, false), For::Menu);
        assert_eq!(route(WM_KEYDOWN, f7, 0, true, 0x79, f7 as u8, false), For::Figures);
        assert_eq!(route(WM_KEYDOWN, f7, 0, true, 0x79, f7 as u8, true), For::Menu);
        assert_eq!(route(WM_KEYDOWN, f7, 0, false, 0x79, 0x78, false), For::Windows);
    }

    #[test]
    fn tab_modifiers_and_face_button_reset() {
        assert_eq!(wanted(0x09, false, false), Some(Do::LeafAfter));
        assert_eq!(wanted(0x09, false, true), Some(Do::LeafBefore));
        assert_eq!(wanted(0x09, true, false), None);
        assert_eq!(route(WM_SYSKEYDOWN, 0x09, 1 << 29, true, 0x79, 0x78, false), For::Windows);
        let mut pads = Pads::default();
        let time = Instant::now();
        assert_eq!(pads.read(pad::X, time), None);
        assert_eq!(pads.read(0, time), None);
        assert_eq!(pads.read(pad::X, time), Some(Do::Reset));
        assert_eq!(pads.read(pad::X, time), None);
    }

    #[test]
    fn a_pad_goes_through_the_menu() {
        let (mut pads, t) = (Pads::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(pads.read(pad::A | pad::DOWN, at(0)), None, "held since before the menu");
        assert_eq!(pads.read(pad::A, at(10)), None);
        assert_eq!(pads.read(pad::DOWN, at(20)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN, at(300)), None);
        assert_eq!(pads.read(pad::DOWN, at(371)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN, at(400)), None);
        assert_eq!(pads.read(pad::DOWN, at(465)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN | pad::B, at(470)), Some(Do::Back));
        assert_eq!(pads.read(0, at(480)), None);
        assert_eq!(pads.read(0, at(900)), None);
        let stick = |left_x, left_y| Pads::buttons(&pad::PadState { left_x, left_y, buttons: pad::X, ..Default::default() });
        assert_eq!([stick(0.0, 0.9), stick(-0.7, 0.3), stick(0.5, -0.5)], [pad::X | pad::UP, pad::X | pad::LEFT, pad::X]);
    }
}
