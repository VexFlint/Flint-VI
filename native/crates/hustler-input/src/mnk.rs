// VODKA Continued, 2026-12-29. Adapt skuzadev's workout and drill controls (8ee72dbf).
// VODKA Continued, 2026-12-29. Check retained keys and labels after table changes (skuzadev, 6fd911a4).
// VODKA Continued, 2026-12-29. Clear delayed menu clicks on deactivation and count double presses (27988e9d).
// VODKA Continued, 2026-12-29. Adapt hombx's controller auto-center preference (f6206398).
// VODKA Continued, 2026-12-29. Adapt somacoder's saved F8 camera cycle (89790f56).
// VODKA Continued, 2026-12-28. Match skuzadev's binding reset and prompt overrides (47fa12ac).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Port Catts1's optional keyboard walk via CAT (e5f57700).
// VODKA Continued, 2026-12-27. Adapt Ibn-batutta's right-stick handoff from Normal (d136bc78).
// VODKA Continued, 2026-12-27. Port dsh38 and skuzadev's optional pilot controls (9aee8837, ec6b44f7).
// VODKA Continued, 2026-12-27. Adapt dsh38 and skuzadev's dedicated yaw (9aee8837, ec6b44f7).
// VODKA Continued, 2026-12-27. Adapt dsh38 and skuzadev's drone inputs (9aee8837, ec6b44f7).
// VODKA Continued, 2026-12-27. Port skuzadev's vehicle wheel triggers (9339e184).
// VODKA Continued, 2026-12-27. Adapt ash's keyboard gas ramp via skuzadev (bcf39640).
// VODKA Continued, 2026-12-27. Port the Nitro hold and driving key hints
// from ClemEsBot1 (52887e01, dc9110ec). Reserve the key across input paths.
// VODKA Continued, 2026-12-27. Preserve inferred layout on F10 edits.
// Adapted from rdj415 via skuzadev (2e2d12bf).
// VODKA Continued, 2026-12-27. Match desktop key names, pitch edits and unsigned virtual keys.
// Adapted from rdj415 via skuzadev (ed4f9fb6), skuzadev (ec6b44f7) and Kal0s-design (43a62742).
// VODKA Continued, 2026-12-27. Keep the save failure test on the writer's staging path.
// VODKA Continued, 2026-12-27. Protect the shared desktop file at startup.
// VODKA Continued, 2026-12-27. Native performance advisor (main f71bf6b6).
// VODKA Continued, 2026-12-27. Route the active settings menu key.
// VODKA Continued, 2026-12-27. Reserve live shortcuts in keyboard and flight input.
// VODKA Continued, 2026-12-27. Port the desktop controller-only switch (main 91e3fde5).
//! Mouse and keyboard as a pad, from `bindings.ini` (`LARP_MNK_BINDINGS`,
//! the file's path; unset or a file that does not read: off). Ported from
//! Darner's `mnk.rs` (v2026.12.04.01): keys and mouse buttons press the
//! pad's buttons, triggers and left stick as the file binds them; the
//! mouse's motion is the right stick (the cursor kept at the window's
//! centre and hidden while the game window has the focus); each wheel notch
//! is a short press of `WheelUp` or `WheelDown`.
//!
//! Keys and buttons are the frame's (`keys`), which has none while a panel of
//! ours has the input; the mouse's look rests meanwhile.

use std::collections::VecDeque;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use larp_core::text::read as text_of;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use crate::keys::{self, Keys};
use crate::menumouse::UiMode;
use crate::native_actions::{PadLayout, StickContext, TriggerContext};
use crate::pad::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER, RIGHT_STICK, UP, VIEW, X, Y,
};
use crate::vehicle::{AutoCenterMode, Seat};

/// `F5` toggles Force On-Foot Mode live (disables vehicle/aircraft overrides).
static FORCE_ON_FOOT_MODE: AtomicBool = AtomicBool::new(false);
/// `F6` toggles manual cursor unlock so the player can free the mouse anytime.
static USER_UNLOCKED: AtomicBool = AtomicBool::new(false);
/// True while a panel is listening for the next key or Mouse1..Mouse5 click.
static REBIND_CAPTURING: AtomicBool = AtomicBool::new(false);
/// Captures a Mouse1..Mouse5 click (VK 1, 2, 4, 5, 6) during `REBIND_CAPTURING`.
static REBIND_MOUSE_VK: AtomicU8 = AtomicU8::new(0);
/// Monotonic revision incremented on every live edit to `bindings.ini`.
static CONFIG_REV: AtomicU64 = AtomicU64::new(1);

static PANEL_KEY: AtomicU8 = AtomicU8::new(0x78);
static MENU_KEY: AtomicU8 = AtomicU8::new(0x79);
static FIRST_PERSON_KEY: AtomicU8 = AtomicU8::new(0x76);

pub fn menu_key() -> u8 {
    MENU_KEY.load(Acquire)
}

pub fn panel_key() -> u8 {
    PANEL_KEY.load(Acquire)
}

pub fn first_person_key() -> u8 {
    FIRST_PERSON_KEY.load(Acquire)
}

// Until Windows delivers the first keydown, asynchronous polling must
// respect an armed alert. From then on that press keeps its original owner.
pub struct AlertKey {
    ready: AtomicBool,
    owner: AtomicU8,
}

pub static ALERT_KEY: AlertKey = AlertKey::new();

impl AlertKey {
    const FREE: u8 = 0;
    const GAME: u8 = 1;
    const ADVISOR: u8 = 2;

    const fn new() -> Self {
        Self { ready: AtomicBool::new(false), owner: AtomicU8::new(Self::FREE) }
    }

    pub fn arm(&self, ready: bool) {
        self.ready.store(ready, Release);
    }

    pub fn press(&self) -> bool {
        let ready = self.ready.load(Acquire);
        self.owner.store(if ready { Self::ADVISOR } else { Self::GAME }, Release);
        ready
    }

    pub fn release(&self) -> bool {
        self.owner.swap(Self::FREE, std::sync::atomic::Ordering::AcqRel) == Self::ADVISOR
    }

    pub fn reserved(&self) -> bool {
        match self.owner.load(Acquire) {
            Self::GAME => false,
            Self::ADVISOR => true,
            _ => self.ready.load(Acquire),
        }
    }
}

#[test]
fn f11_keeps_its_owner_through_arming_dismissal_and_release() {
    let key = AlertKey::new();
    assert!(!key.press());
    key.arm(true);
    assert!(!key.reserved());
    key.arm(false);
    assert!(!key.reserved() && !key.release());
    key.arm(true);
    assert!(key.reserved() && key.press());
    key.arm(false);
    assert!(key.reserved() && key.release());
    assert!(!key.reserved());
}

pub fn set_menu_key(vk: u8) {
    set_shortcut(&MENU_KEY, vk);
}

pub fn set_panel_key(vk: u8) {
    set_shortcut(&PANEL_KEY, vk);
}

pub fn set_first_person_key(vk: u8) {
    set_shortcut(&FIRST_PERSON_KEY, vk);
}

// Adapted from skuzadev's flight reservation refresh in VODKA Continued (274bf1a8).
// A shortcut edit must not start mouse input, rewrite bindings or race a file reload.
fn set_shortcut(key: &AtomicU8, vk: u8) {
    let old = key.swap(vk, std::sync::atomic::Ordering::AcqRel);
    if old == vk {
        return;
    }
    keys::forget([old, vk].into_iter().collect());
    let Some(Some(live)) = STORE.get() else { return };
    let _writer = live.raw_text.lock().unwrap_or_else(|e| e.into_inner());
    let mut snapshot = live.bindings.lock().unwrap_or_else(|e| e.into_inner());
    let next = Arc::make_mut(&mut snapshot);
    next.resolve_flight();
    next.nitro = resolve_nitro(next);
    CONFIG_REV.fetch_add(1, Release);
}

fn occupied_except_horn(b: &Bindings, key: u8) -> bool {
    b.buttons.iter().any(|&(vk, _)| vk == key)
        || b.axes[..b.active_axis_count()].iter().any(|axis| axis.contains(&key))
        || (b.native_actions.aircraft_bumper_yaw && b.aircraft_fire == key)
        || b.sprint.contains(&key)
        || b.focus.contains(&key)
        || [
            b.walk_key, b.nitro_key, b.handbrake, b.aircraft_yaw_left, b.aircraft_yaw_right, b.aircraft_gear, b.right_stick_mouse,
            b.native_actions.headlights, b.native_actions.quick_throw, b.native_actions.switch_shoulder,
            b.native_actions.dive, b.native_actions.vehicle_aim,
        ].contains(&key)
}

/// Refuse a new live shortcut that would hide an existing game control.
/// Files with a pre-existing conflict keep both values. The shortcut wins.
pub fn check_shortcut(vk: u8) -> Result<(), String> {
    if vk == 0 {
        return Ok(());
    }
    let Some(b) = load_bindings().filter(|b| b.enabled) else { return Ok(()) };
    if vk == b.horn || occupied_except_horn(&b, vk) {
        return Err(format!("{} is bound in Keys and mouse. Change that binding first.", vk_name(vk)));
    }
    Ok(())
}

pub fn capturing_rebind() -> bool {
    REBIND_CAPTURING.load(Acquire)
}

pub fn set_capturing_rebind(on: bool) {
    REBIND_CAPTURING.store(on, Release);
    REBIND_MOUSE_VK.store(0, Relaxed);
}

pub fn take_rebind_mouse_vk() -> Option<u8> {
    match REBIND_MOUSE_VK.swap(0, Acquire) {
        0 => None,
        vk => Some(vk),
    }
}

/// Whether `vk` names a mouse button (`Mouse1`..`Mouse5` are the virtual
/// keys 1, 2, 4, 5 and 6).
pub(crate) fn is_mouse_button(vk: u8) -> bool {
    matches!(vk, 1 | 2 | 4..=6)
}

/// A mouse button's message: its virtual key and whether it went down. The
/// second press of a double click has a message of its own.
fn button_message(message: u32, wparam: usize) -> Option<(u8, bool)> {
    Some(match message {
        wm::WM_LBUTTONDOWN | wm::WM_LBUTTONDBLCLK => (1u8, true),
        wm::WM_LBUTTONUP => (1u8, false),
        wm::WM_RBUTTONDOWN | wm::WM_RBUTTONDBLCLK => (2, true),
        wm::WM_RBUTTONUP => (2, false),
        wm::WM_MBUTTONDOWN | wm::WM_MBUTTONDBLCLK => (4, true),
        wm::WM_MBUTTONUP => (4, false),
        // The high word of `wparam`: XBUTTON1 is Mouse4, XBUTTON2 Mouse5.
        wm::WM_XBUTTONDOWN | wm::WM_XBUTTONDBLCLK | wm::WM_XBUTTONUP => {
            let which = ((wparam >> 16) & 0xffff) as u16;
            (if which == 2 { 6 } else { 5 }, message != wm::WM_XBUTTONUP)
        }
        _ => return None,
    })
}

// This branch consumes the window message before note_button. Keep the
// click out of gameplay even if the panel closes while it is still down.
fn rebind_button(message: u32, wparam: usize, swallowed: &AtomicU32, captured: &AtomicU8) -> bool {
    let Some((vk, true)) = button_message(message, wparam) else {
        return false;
    };
    swallowed.fetch_or(1 << vk, Relaxed);
    captured.store(vk, Release);
    true
}

/// A mouse message from the window's loop: a press the next frame has to show.
fn note_button(message: u32, wparam: usize) {
    match button_message(message, wparam) {
        Some((vk, true)) if !crate::held_out() => keys::press(vk),
        Some((vk, false)) => {
            SWALLOWED.fetch_and(!(1 << vk), Relaxed);
        }
        _ => {}
    }
}

const BUTTONS: &[(&str, u32)] = &[
    ("A", A),
    ("B", B),
    ("X", X),
    ("Y", Y),
    ("LB", LEFT_SHOULDER),
    ("RB", RIGHT_SHOULDER),
    ("LS", LEFT_STICK),
    ("RS", RIGHT_STICK),
    ("Menu", MENU),
    ("View", VIEW),
    ("DpadUp", UP),
    ("DpadDown", DOWN),
    ("DpadLeft", LEFT),
    ("DpadRight", RIGHT),
];
/// Triggers, movement, look, aircraft pitch and roll.
const AXES: [&str; 14] = [
    "LT", "RT", "MoveLeft", "MoveRight", "MoveDown", "MoveUp", "LookLeft", "LookRight", "LookDown", "LookUp",
    "AircraftPitchForward", "AircraftPitchBack", "AircraftRollLeft", "AircraftRollRight",
];

/// The wheel as two pseudo virtual keys (0x0E and 0x0F are unassigned).
const WHEEL_UP: u8 = 0x0E;
const WHEEL_DOWN: u8 = 0x0F;
/// One notch, as `WM_MOUSEWHEEL` counts.
const WHEEL_DELTA: i32 = 120;
/// A notch presses its key this long, then lets go this long.
const WHEEL_PULSE_MS: u64 = 70;
const WHEEL_GAP_MS: u64 = 40;
/// Notches waiting, at most.
const WHEEL_QUEUE_MAX: usize = 16;

/// Wheel deltas as presses: each whole notch one short press, one after
/// another.
#[derive(Default)]
struct Wheel {
    /// Delta short of a whole notch.
    rest: i32,
    queue: VecDeque<u8>,
    /// The key being pressed, and until when (ms).
    now: Option<(u8, u64)>,
    /// No new press before this (ms).
    free_at: u64,
}

impl Wheel {
    /// A delta (positive: up); a turn the other way drops what was left.
    fn scroll(&mut self, delta: i32) {
        if delta != 0 && self.rest != 0 && (delta < 0) != (self.rest < 0) {
            self.rest = 0;
        }
        self.rest = self.rest.saturating_add(delta);
        let key = if self.rest > 0 { WHEEL_UP } else { WHEEL_DOWN };
        let n = (self.rest / WHEEL_DELTA).unsigned_abs() as usize;
        self.rest %= WHEEL_DELTA;
        for _ in 0..n {
            if self.queue.len() < WHEEL_QUEUE_MAX {
                self.queue.push_back(key);
            }
        }
    }

    /// The pseudo key pressed at `ms`, if any.
    fn poll(&mut self, ms: u64) -> Option<u8> {
        if let Some((key, until)) = self.now {
            if ms < until {
                return Some(key);
            }
            self.now = None;
            // However long the frame was, one has to show it let go.
            self.free_at = (until + WHEEL_GAP_MS).max(ms + 1);
        }
        if ms >= self.free_at
            && let Some(key) = self.queue.pop_front()
        {
            self.now = Some((key, ms + WHEEL_PULSE_MS));
            return Some(key);
        }
        None
    }
}

fn wheel() -> MutexGuard<'static, Wheel> {
    static WHEEL: OnceLock<Mutex<Wheel>> = OnceLock::new();
    WHEEL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// A `WM_MOUSEWHEEL` delta from the window procedure: counted while the window
/// has the focus and no panel of ours the input.
fn wheel_scroll(hwnd: HWND, delta: i32) {
    // SAFETY: a plain Win32 query.
    if !crate::held_out() && unsafe { wm::GetForegroundWindow() } == hwnd {
        wheel().scroll(delta);
        crate::native_actions::note_wheel(delta);
    }
}

/// Whether the frame's input has mouse button `vk` (`1..=6`) down for the world:
/// not on the title's menus, and not by a click that was a menu's or only
/// brought the window to the front.
pub(crate) fn mouse_button_held(vk: u8) -> bool {
    is_mouse_button(vk)
        && crate::mouselook::ui_mode() == UiMode::None
        && ignored_buttons() & (1 << vk) == 0
        && keys::held().has(vk)
}

pub(crate) fn force_on_foot_mode() -> bool {
    FORCE_ON_FOOT_MODE.load(Relaxed)
}

pub(crate) fn user_unlocked() -> bool {
    USER_UNLOCKED.load(Relaxed)
}

/// The native look's settings (`crate::mouselook`): `NativeAim` (1, or 0
/// for the right stick only), `AimSensitivity` (radians per mouse count,
/// unset: 0.0015), `InvertY` (0 or 1) and `MenuMouse` (1, or 0 for the
/// pad's way on menus and the map).
#[derive(Clone, Copy, Debug)]
pub(crate) struct AimSettings {
    pub native: bool,
    pub sensitivity: Option<f32>,
    pub invert_y: bool,
    pub menus: bool,
}

impl Default for AimSettings {
    fn default() -> Self {
        Self { native: true, sensitivity: None, invert_y: false, menus: true }
    }
}

/// On-screen button prompt style (`Prompts` in `bindings.ini`, read at startup).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PromptMode {
    /// Keyboard key caps while `bindings.ini` is active, stock Xbox icons otherwise.
    #[default]
    Auto,
    /// Force PC keyboard & mouse key caps matching `bindings.ini`.
    Keys,
    /// Keep stock Xbox icons.
    Xbox,
    /// PlayStation DualSense / DualShock symbols.
    PlayStation,
}

impl PromptMode {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Keys, Self::Xbox, Self::PlayStation];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Keys => "keys",
            Self::Xbox => "xbox",
            Self::PlayStation => "playstation",
        }
    }

    pub fn from_env() -> Option<Self> {
        Self::parse_env(&std::env::var("LARP_PROMPTS").ok()?)
    }

    pub(crate) fn parse_env(s: &str) -> Option<Self> {
        let value = s.trim();
        if ["0", "off", "none"].iter().any(|alias| value.eq_ignore_ascii_case(alias)) {
            Some(Self::Xbox)
        } else {
            Self::parse(value)
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "keys" | "keycaps" | "keyboard" | "kb" => Self::Keys,
            "xbox" => Self::Xbox,
            "playstation" | "ps" | "dualsense" => Self::PlayStation,
            _ => return None,
        })
    }
}

/// Vehicle controls settings (`crate::vehicle`), from `bindings.ini`:
/// `KeyboardDriving` (default 1) and `VehicleAutoCenter` (`auto` / `off` / `on`, default `auto`).
/// `GasRiseMs` (default 0, off) eases the keyboard gas from 0 to full over that many
/// milliseconds while the key is held. `GasFallMs` (default 250, 0 snaps) eases it back down.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VehicleSettings {
    pub keyboard_driving: bool,
    pub auto_center: AutoCenterMode,
    pub gas_rise_ms: u16,
    pub gas_fall_ms: u16,
}

/// Longest gas ramp `bindings.ini` may ask for.
const GAS_RAMP_MAX_MS: u16 = 5000;

impl Default for VehicleSettings {
    fn default() -> Self {
        Self { keyboard_driving: true, auto_center: AutoCenterMode::Auto, gas_rise_ms: 0, gas_fall_ms: 250 }
    }
}

/// Surgical native RAGE action bridge settings (`crate::native_actions`), from `bindings.ini`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeActionSettings {
    pub enabled: bool,
    pub wheel_weapon_switch: bool,
    // Per-frame pilot overrides. The saved wheel setting applies to both directions.
    pub reserve_wheel_up: bool,
    pub reserve_wheel_down: bool,
    pub headlights: u8,
    pub quick_throw: u8,
    pub switch_shoulder: u8,
    pub dive: u8,
    pub vehicle_aim: u8,
    pub aircraft_yaw: [u8; 2],
    pub aircraft_bumper_yaw: bool,
}

impl NativeActionSettings {
    fn reserve_nitro(mut self, vk: u8) -> Self {
        self.headlights = without_reserved(self.headlights, vk);
        self.quick_throw = without_reserved(self.quick_throw, vk);
        self.switch_shoulder = without_reserved(self.switch_shoulder, vk);
        self.dive = without_reserved(self.dive, vk);
        self.vehicle_aim = without_reserved(self.vehicle_aim, vk);
        self.reserve_wheel_up = vk == WHEEL_UP;
        self.reserve_wheel_down = vk == WHEEL_DOWN;
        self
    }
}

impl Default for NativeActionSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            wheel_weapon_switch: true,
            reserve_wheel_up: false,
            reserve_wheel_down: false,
            headlights: b'H',
            quick_throw: b'G',
            switch_shoulder: b'X',
            dive: 0x11, // Ctrl
            vehicle_aim: 2, // Mouse2
            aircraft_yaw: [0; 2],
            aircraft_bumper_yaw: false,
        }
    }
}

/// Metadata for each live-rebindable control, for a panel that shows them.
#[derive(Clone, Copy)]
pub struct ControlMeta {
    pub key: &'static str,
    pub aliases: &'static [&'static str],
    pub label: &'static str,
    pub about: &'static str,
    pub default_text: &'static str,
}

pub const CONTROLS: &[ControlMeta] = &[
    ControlMeta { key: "MoveUp", aliases: &[], label: "Move / Gas (LS Up)", about: "Move forward on foot, accelerate in vehicles when KeyboardDriving=1.", default_text: "W" },
    ControlMeta { key: "MoveDown", aliases: &[], label: "Back / Brake (LS Down)", about: "Move backward on foot, brake/reverse in vehicles when KeyboardDriving=1.", default_text: "S" },
    ControlMeta { key: "MoveLeft", aliases: &[], label: "Strafe / Steer Left", about: "Left stick left.", default_text: "A" },
    ControlMeta { key: "MoveRight", aliases: &[], label: "Strafe / Steer Right", about: "Left stick right.", default_text: "D" },
    ControlMeta { key: "Sprint", aliases: &[], label: "Auto-Sprint (Optional)", about: "Optional dedicated sprint key while moving (uses SprintMode: tap/holda/click/hold). Default none since A = Shift, Enter.", default_text: "none" },
    ControlMeta { key: "RT", aliases: &[], label: "Shoot / Right Trigger", about: "Hold O for half RT. Add Alt (RightStickMouse) outside paired prompts or in vehicles. Top-row 9/0 lower/raise. Release O to reset. Free keys only.", default_text: "Mouse1" },
    ControlMeta { key: "LT", aliases: &[], label: "Aim / Left Trigger", about: "Hold U for half LT. Add Alt (RightStickMouse) outside paired prompts or in vehicles. Top-row 7/8 lower/raise. Release U to reset. Free keys only.", default_text: "Mouse2" },
    ControlMeta { key: "A", aliases: &[], label: "Sprint / Confirm (A)", about: "Xbox A button: sprint/run, swim faster, confirm in menus (Shift + Enter by default).", default_text: "Shift, Enter" },
    ControlMeta { key: "B", aliases: &[], label: "Reload / Cancel (B)", about: "Xbox B button (reload, cancel/back).", default_text: "R, Backspace" },
    ControlMeta { key: "X", aliases: &[], label: "Jump / Melee (X)", about: "Xbox X button (jump, climb, boat jump, Auto Drive, Camera 1/2/3 on Hold Down, drive-by weapon switch).", default_text: "Space, X" },
    ControlMeta { key: "Y", aliases: &[], label: "Enter / Exit Vehicle (Y)", about: "Xbox Y button.", default_text: "F" },
    ControlMeta { key: "LB", aliases: &[], label: "Weapon Wheel / Loadout (LB)", about: "Xbox Left Bumper.", default_text: "Tab" },
    ControlMeta { key: "RB", aliases: &[], label: "Cover / Car Fire (RB)", about: "Xbox Right Bumper.", default_text: "Q, Mouse5" },
    ControlMeta { key: "LS", aliases: &[], label: "Crouch / Gear (LS)", about: "Crouch on foot. Driving uses Shift/Ctrl to lean. In flight dedicated pitch keys take priority.", default_text: "Ctrl" },
    ControlMeta { key: "RS", aliases: &[], label: "Look Behind (RS)", about: "Xbox Right Stick click.", default_text: "C, Mouse3" },
    ControlMeta { key: "Focus", aliases: &[], label: "Focus / Special (LS+RS)", about: "1-button LS + RS press simultaneously.", default_text: "CapsLock, Mouse4" },
    ControlMeta { key: "Menu", aliases: &[], label: "Pause / Menu (Start)", about: "Open pause menu.", default_text: "Esc" },
    ControlMeta { key: "View", aliases: &[], label: "Map / View", about: "Sends the View button to open the map. For Quick Navigation, hold D-Pad Down and press Space to cycle cameras.", default_text: "V" },
    ControlMeta { key: "DpadUp", aliases: &[], label: "D-Pad Up (Phone)", about: "D-Pad Up / Cellphone.", default_text: "Up" },
    ControlMeta { key: "DpadDown", aliases: &[], label: "D-Pad Down", about: "Hold for Quick Navigation. Press Space while holding to cycle cameras.", default_text: "Down" },
    ControlMeta { key: "DpadLeft", aliases: &[], label: "D-Pad Left", about: "D-Pad Left / Vehicle Menu.", default_text: "Left" },
    ControlMeta { key: "DpadRight", aliases: &[], label: "D-Pad Right / Interact", about: "D-Pad Right / Context Interact / Partner Menu.", default_text: "E, Right" },
    ControlMeta { key: "Horn", aliases: &[], label: "Horn", about: "Sound the horn while driving. Ctrl and Shift are reserved for leaning by default.", default_text: "N" },
    ControlMeta { key: "Nitro", aliases: &[], label: "Nitro (hold LS)", about: "Hold for nitro in equipped cars. Tap to honk. Requires keyboard driving.", default_text: "none" },
    ControlMeta { key: "Handbrake", aliases: &[], label: "Driving Handbrake (A)", about: "Land-vehicle handbrake when KeyboardDriving=1 (boats keep Space=X to jump).", default_text: "Space" },
    ControlMeta { key: "AircraftYawLeft", aliases: &["aircraft_yaw_left", "YawLeft"], label: "Aircraft Yaw Left (X)", about: "Yaw left in aircraft when KeyboardDriving=1 (Space fires RB when Q is yaw).", default_text: "Q" },
    ControlMeta { key: "AircraftYawRight", aliases: &["aircraft_yaw_right", "YawRight"], label: "Aircraft Yaw Right (B)", about: "Yaw right in aircraft when KeyboardDriving=1 (default E; Delete disables).", default_text: "E" },
    ControlMeta { key: "AircraftPitchForward", aliases: &["AircraftPitchDown"], label: "Aircraft Pitch Forward", about: "Lower the nose. Bind both pitch directions to use forward/back for throttle.", default_text: "Shift" },
    ControlMeta { key: "AircraftPitchBack", aliases: &["AircraftPitchUp"], label: "Aircraft Pitch Back", about: "Raise the nose. Clear either pitch direction to restore forward/back for pitch.", default_text: "Ctrl" },
    ControlMeta { key: "AircraftRollLeft", aliases: &[], label: "Aircraft Roll Left", about: "With Aircraft bumper yaw on, bind both roll directions to bank with separate keys.", default_text: "none" },
    ControlMeta { key: "AircraftRollRight", aliases: &[], label: "Aircraft Roll Right", about: "With Aircraft bumper yaw on, bind both roll directions to bank with separate keys.", default_text: "none" },
    ControlMeta { key: "AircraftFire", aliases: &[], label: "Aircraft Fire Override", about: "With Aircraft bumper yaw on, replace the pilot fire key. Clear to restore normal fire.", default_text: "none" },
    ControlMeta { key: "AircraftGear", aliases: &["aircraft_gear", "LandingGear"], label: "Aircraft Landing Gear (LS)", about: "Toggle landing gear while piloting. This key takes priority over Quick Throw.", default_text: "G" },
    ControlMeta { key: "Headlights", aliases: &["headlights"], label: "Vehicle Headlights (Native)", about: "Native PC headlights toggle in cars without ducking (requires NativeActions=1).", default_text: "H" },
    ControlMeta { key: "QuickThrow", aliases: &["quick_throw"], label: "Quick Throw / Detonate", about: "Native PC quick-throw while aiming and detonate explosives (requires NativeActions=1).", default_text: "G" },
    ControlMeta { key: "SwitchShoulder", aliases: &["switch_shoulder"], label: "Switch Shoulder (Aiming)", about: "Native PC camera shoulder swap while aiming on foot without jumping (requires NativeActions=1).", default_text: "X" },
    ControlMeta { key: "Dive", aliases: &["dive"], label: "Swim Dive (Native)", about: "Native PC underwater dive key while swimming (requires NativeActions=1).", default_text: "Ctrl" },
    ControlMeta { key: "VehicleAim", aliases: &["vehicle_aim"], label: "Vehicle Drive-By Aim", about: "Native PC car/boat drive-by aim without braking or opening Weapon Wheel (requires NativeActions=1).", default_text: "Mouse2" },
    ControlMeta { key: "Walk", aliases: &[], label: "Walk", about: "Hold to move slowly on foot. With the default Alt mouse stick, binding Left Alt here leaves Right Alt for the stick.", default_text: "none" },
    ControlMeta { key: "RightStickMouse", aliases: &["right_stick_mouse"], label: "Mouse -> Right Stick", about: "Hold under NativeAim=1 for a steady 360-degree Right Stick with mouse (hotwiring/lockpicking/fishing).", default_text: "Alt" },
    ControlMeta { key: "LookUp", aliases: &[], label: "Right Stick Up (Minigame)", about: "Keyboard Right Stick up fallback. Hold the mouse right-stick modifier (default Alt) for full WASD in vehicles.", default_text: "I" },
    ControlMeta { key: "LookDown", aliases: &[], label: "Right Stick Down (Minigame)", about: "Keyboard Right Stick down fallback (hotwiring/lockpicking).", default_text: "K" },
    ControlMeta { key: "LookLeft", aliases: &[], label: "Right Stick Left (Minigame)", about: "Keyboard Right Stick left fallback (hotwiring/lockpicking).", default_text: "J" },
    ControlMeta { key: "LookRight", aliases: &[], label: "Right Stick Right (Minigame)", about: "Keyboard Right Stick right fallback (hotwiring/lockpicking).", default_text: "L" },
];

// Native look's default when a live edit removes AimSensitivity.
const DEFAULT_AIM_SENSITIVITY: f32 = 0.0015;

const DEFAULT_BINDINGS_INI: &str = "\
# Save to reload bindings while playing, or use Settings -> Keys and mouse.
# Restart to change Enabled, NativeAim, MenuMouse or prompt icons.
# Live hotkeys: F5 = on-foot mode, F6 = cursor lock, F8 = auto-center, [/] = AimSensitivity
Sensitivity = 0.135
NativeAim = 1
AimSensitivity = 0.0015
InvertY = 0
MenuMouse = 1
Prompts = auto
# Set to 0 when your on-foot bindings already match the game controller layout.
AutoPadLayout = 1
KeyboardDriving = 1
VehicleAutoCenter = auto
# Keyboard gas ramp: milliseconds for W to reach full throttle (0 = off, full gas at once).
# 700 is a good starting point.
GasRiseMs = 0
# Milliseconds for the gas to ease back to zero after release (0 = at once).
GasFallMs = 250
NativeActions = 1
AircraftBumperYaw = 0
AircraftTenkeyless = 0
WheelWeaponSwitch = 1
Headlights = H
QuickThrow = G
SwitchShoulder = X
Dive = Ctrl
VehicleAim = Mouse2
Horn = N
Nitro = none
Handbrake = Space
AircraftYawLeft = Q
AircraftYawRight = E
AircraftPitchForward = Shift
AircraftPitchBack = Ctrl
AircraftGear = G
Focus = CapsLock, Mouse4
RightStickMouse = Alt
MoveUp = W
MoveDown = S
MoveLeft = A
MoveRight = D
Sprint = none
SprintMode = tap
RT = Mouse1
LT = Mouse2
A = Shift, Enter
B = R, Backspace
X = Space, X
Y = F
LB = Tab
RB = Q, Mouse5
LS = Ctrl
RS = C, Mouse3
Menu = Esc
View = V
DpadUp = Up
DpadDown = Down
DpadLeft = Left
DpadRight = E, Right
LookUp = I
LookDown = K
LookLeft = J
LookRight = L
";

/// The native look's settings; `None` while mouse and keyboard is off.
pub(crate) fn aim_settings() -> Option<AimSettings> {
    load_bindings().map(|b| b.aim)
}

/// With no mouse motion, Auto and On both leave centering to the game.
pub(crate) fn vehicle_settings() -> Option<VehicleSettings> {
    if let Some(b) = load_bindings() {
        return Some(b.vehicle);
    }
    static OFF: OnceLock<bool> = OnceLock::new();
    let off = *OFF.get_or_init(|| {
        if controller_only()
            && let Ok(value) = std::env::var("VODKA_NATIVE_CONTROLLER_CENTER")
            && let Some(mode) = AutoCenterMode::parse(&value)
        {
            return mode == AutoCenterMode::Off;
        }
        controller_bindings().is_some_and(|b| b.vehicle.auto_center == AutoCenterMode::Off)
    });
    off.then_some(VehicleSettings {
        keyboard_driving: false,
        auto_center: AutoCenterMode::Off,
        ..VehicleSettings::default()
    })
}

/// Surgical native-action bridge settings; `None` while mouse and keyboard is off.
pub(crate) fn native_action_settings() -> Option<NativeActionSettings> {
    load_bindings().map(|b| b.native_actions)
}

/// Do not also fire a native action on the key reserved by the driving pad.
pub(crate) fn frame_action_settings(seat: Seat, held: impl Fn(u8) -> bool) -> Option<NativeActionSettings> {
    let b = load_bindings()?;
    let cfg = b.native_actions;
    if b.nitro == 0 || !cfg.enabled || !matches!(seat, Seat::Driver | Seat::BoatDriver)
        || !crate::vehicle::keyboard_driving() || force_on_foot_mode() || crate::mouselook::radial_wheel_active()
        || manual_stick_held(&b, user_unlocked(), &held)
        || crate::native_actions::right_stick_context(|| seat) == StickContext::Minigame
        || b.buttons.iter().any(|&(vk, bit)| bit == DOWN && held(vk))
    {
        return Some(cfg);
    }
    Some(cfg.reserve_nitro(b.nitro))
}

/// The native slots are fed independently from the virtual pad. Apply the
/// same pilot overrides there so G cannot toggle gear and QuickThrow together.
pub(crate) fn pilot_native_actions(
    cfg: NativeActionSettings, seat: Seat, held: impl Fn(u8) -> bool,
) -> NativeActionSettings {
    let Some(b) = load_bindings() else { return cfg };
    let manual = manual_stick_held(&b, user_unlocked(), &held);
    let seat = control_seat(
        seat, crate::vehicle::keyboard_driving(), force_on_foot_mode() || manual,
        crate::native_actions::right_stick_context(|| seat),
    );
    if !seat.is_aircraft() {
        return cfg;
    }
    let overlay = b.tenkeyless_flight.is_some() && (crate::mouselook::radial_wheel_active()
        || b.buttons.iter().any(|&(vk, bit)| bit == DOWN && held(vk)));
    let flight = b.flight_layout(seat, overlay);
    let mut cfg = flight.native(cfg);
    if seat == Seat::AircraftPilot && cfg.enabled {
        cfg.aircraft_yaw = flight.native_yaw(&b, held);
    }
    cfg
}

fn flag(input: &str) -> Option<bool> {
    match input.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

fn is_unbound(input: &str) -> bool {
    matches!(input.trim().to_ascii_lowercase().as_str(), "" | "none" | "unbound" | "off")
}

#[derive(Clone)]
struct Bindings {
    enabled: bool,
    buttons: Vec<(u8, u32)>,
    /// Directly reachable digital buttons and triggers, before layout routing.
    bound_pad: u32,
    axes: [Vec<u8>; AXES.len()],
    sensitivity: f32,
    /// Optional auto-sprint keys, independent of the direct A binding.
    sprint: Vec<u8>,
    sprint_mode: SprintMode,
    aim: AimSettings,
    vehicle: VehicleSettings,
    native_actions: NativeActionSettings,
    prompts: PromptMode,
    /// Follow the game's on-foot button layout unless the user mapped it directly.
    auto_pad_layout: bool,
    /// 1-button Focus / Special (`LS + RS` simultaneously; default CapsLock).
    focus: Vec<u8>,
    /// Land-vehicle handbrake key (`Seat::Driver` -> `A`; default Space; yields to `X`
    /// on boats for boat-to-boat jump and in Cinematic Camera for Auto Drive).
    handbrake: u8,
    /// Buttons needing filtered keys when no driving action claims them.
    land_literals: Vec<u8>,
    boat_literals: Vec<u8>,
    horn: u8,
    /// Saved choice and the part usable after reserving shortcuts and overlays.
    nitro_key: u8,
    nitro: u8,
    /// Aircraft yaw keys (default Q / E), with X / B as the pad fallback.
    aircraft_yaw_left: u8,
    aircraft_yaw_right: u8,
    aircraft_gear: u8,
    aircraft_fire: u8,
    aircraft_tenkeyless: bool,
    tenkeyless_flight: Option<Box<FlightControls>>,
    flight: FlightControls,
    drone_flight: Option<Box<FlightControls>>,
    /// Modifier held under `NativeAim = 1` to steer the analog Right Stick with the mouse
    /// (carjacking / lockpicking / fishing; default Alt).
    right_stick_mouse: u8,
    /// Compare the original modifier for layout detection, even if Walk takes one side.
    right_stick_mouse_key: u8,
    /// LT/RT holds and their top-row decrease/increase keys. Zero means unavailable.
    light_triggers: [u8; 2],
    trigger_trim: [[u8; 2]; 2],
    /// Keep the saved key visible even when the mouse stick needs it.
    walk_key: u8,
    walk: u8,
    walk_scale: f32,
}

const STOCK_YAW: [u8; 2] = *b"QE";
const STOCK_PITCH: [u8; 2] = [0x10, 0x11]; // Shift, Ctrl
const STOCK_GEAR: u8 = b'G';

impl Bindings {
    fn resolve_flight(&mut self) {
        let yaw = [self.aircraft_yaw_left, self.aircraft_yaw_right];
        let pitch = [self.axes[10].as_slice(), self.axes[11].as_slice()];
        self.flight = FlightControls::resolve(self, FlightLayout::Pilot);
        // Reuse the pilot layout when it already has the stock flight keys.
        // Both layouts honor shared movement, shortcuts and conflicts.
        let stock = [&STOCK_PITCH[..1], &STOCK_PITCH[1..]];
        self.drone_flight = (self.native_actions.aircraft_bumper_yaw
            || yaw != STOCK_YAW || pitch != stock || self.aircraft_gear != STOCK_GEAR)
            .then(|| Box::new(FlightControls::resolve(self, FlightLayout::Drone)));
        self.tenkeyless_flight = None;
        if self.native_actions.aircraft_bumper_yaw && self.aircraft_tenkeyless {
            let alternate = FlightControls::resolve(self, FlightLayout::Tenkeyless);
            if !alternate.pitch[0].is_empty() && !alternate.roll[0].is_empty() {
                self.tenkeyless_flight = Some(Box::new(alternate));
            } else {
                tracing::warn!("AircraftTenkeyless needs four compatible keyboard look directions, using regular flight keys");
            }
        }
    }

    fn flight_for(&self, seat: Seat) -> &FlightControls {
        self.flight_layout(seat, false)
    }

    fn flight_layout(&self, seat: Seat, overlay: bool) -> &FlightControls {
        if seat == Seat::DronePilot {
            return self.drone_flight.as_deref().unwrap_or(&self.flight);
        }
        if !overlay && let Some(flight) = &self.tenkeyless_flight {
            return flight;
        }
        &self.flight
    }
}

/// Resolve collisions once per bindings revision. Keep the original lists for
/// a panel, including alternates that may become available after another edit.
#[derive(Clone, Default)]
struct FlightControls {
    yaw: [u8; 2],
    pitch: [Vec<u8>; 2],
    roll: [Vec<u8>; 2],
    fire: u8,
    gear: u8,
    consumed: Vec<u8>,
    fire_fallback: u8,
    caps: larp_game::prompts::KeyCapLayout,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlightLayout {
    Drone,
    Pilot,
    Tenkeyless,
}

impl FlightControls {
    fn resolve(b: &Bindings, layout: FlightLayout) -> Self {
        let drone = layout == FlightLayout::Drone;
        let tenkeyless = layout == FlightLayout::Tenkeyless;
        let extras = !drone && b.native_actions.aircraft_bumper_yaw;
        let yaw = if drone { STOCK_YAW } else { [b.aircraft_yaw_left, b.aircraft_yaw_right] };
        let gear = if drone { STOCK_GEAR } else { b.aircraft_gear };
        let fire = if extras { b.aircraft_fire } else { 0 };
        let overlaps = |a, b| key_sides(a).iter().any(|side| key_sides(b).contains(side));
        let occupied = |vk, include_look| {
            // Program shortcuts and the sensitivity brackets run before gameplay sampling
            // or change modes. They cannot supply a reliable flight control.
            if keys::is_the_programs(vk) || matches!(vk, 0xDB | 0xDD) {
                return true;
            }
            yaw.into_iter().chain([b.right_stick_mouse])
                .chain(b.axes[..if include_look { 10 } else { 6 }].iter().flatten().copied())
                .chain(b.focus.iter().copied())
                .any(|other| overlaps(vk, other))
        };
        let axis_occupied = |vk| occupied(vk, !tenkeyless)
            || tenkeyless && (is_mouse_button(vk) || matches!(vk, WHEEL_UP | WHEEL_DOWN));
        // LookUp/Down and LookLeft/Right supply the alternate axes by direction.
        let (pitch, roll): ([&[u8]; 2], [&[u8]; 2]) = if drone {
            ([&STOCK_PITCH[..1], &STOCK_PITCH[1..]], [&[], &[]])
        } else if tenkeyless {
            ([&b.axes[9], &b.axes[8]], [&b.axes[6], &b.axes[7]])
        } else if extras {
            ([&b.axes[10], &b.axes[11]], [&b.axes[12], &b.axes[13]])
        } else {
            ([&b.axes[10], &b.axes[11]], [&[], &[]])
        };
        // Don't take a custom exit, camera or other button for landing gear.
        let mut flight = Self::default();
        // An explicit fire key can replace X/RB on the aircraft, but never
        // take exit, camera, throttle, look, pitch, roll or landing gear.
        if fire != 0 && !occupied(fire, true)
            && !overlaps(fire, gear)
            && !b.axes[10..].iter().flatten().any(|&vk| overlaps(vk, fire))
            && !b.buttons.iter().any(|&(vk, bit)| bit != X && bit != RIGHT_SHOULDER && overlaps(vk, fire))
        {
            flight.fire = fire;
        }
        if !occupied(gear, true)
            && !b.buttons.iter().any(|&(key, bit)| bit != LEFT_STICK && overlaps(key, gear))
        {
            flight.gear = gear;
        }
        for (direction, keys) in flight.pitch.iter_mut().enumerate() {
            for &vk in pitch[direction] {
                // Stock Shift/A and Ctrl/LS yield only the side used for pitch.
                let conflicts = b.buttons.iter().any(|&(key, bit)| {
                    overlaps(vk, key) && !(bit == A && overlaps(vk, 0x10))
                        && !(bit == LEFT_STICK && overlaps(vk, 0x11) && flight.gear != 0)
                });
                if !conflicts && !axis_occupied(vk) && !overlaps(vk, flight.gear)
                    && !pitch[1 - direction].iter().any(|&other| overlaps(vk, other))
                    && !(tenkeyless && roll.iter().copied().flatten().any(|&other| overlaps(vk, other)))
                {
                    keys.push(vk);
                }
            }
        }
        if flight.pitch.iter().any(Vec::is_empty) {
            // A missing or unusable direction keeps the original stick and triggers.
            flight.pitch = Default::default();
        } else {
            for &vk in b.axes[4..6].iter().chain(&flight.pitch).flatten() {
                flight.consumed.extend(key_sides(vk));
            }
        }
        if flight.gear != 0 {
            flight.consumed.extend(key_sides(flight.gear));
        }
        // Apply legacy pitch, throttle and gear exclusions before claiming the
        // shared steering keys for separate roll. A/D can then still supply yaw.
        flight.yaw = yaw.map(|vk| flight.remaining(vk));
        for (direction, keys) in flight.roll.iter_mut().enumerate() {
            for &vk in roll[direction] {
                if !axis_occupied(vk) && !overlaps(vk, flight.gear) && !overlaps(vk, flight.fire)
                    && !pitch.iter().copied().flatten().any(|&other| overlaps(vk, other))
                    && !roll[1 - direction].iter().any(|&other| overlaps(vk, other))
                    && !b.buttons.iter().any(|&(other, _)| overlaps(vk, other))
                {
                    keys.push(vk);
                }
            }
        }
        if flight.roll.iter().any(Vec::is_empty) {
            flight.roll = Default::default();
        } else {
            // Consume the old steering axis only in the pilot seat. Its
            // A/D keys may now supply yaw without simultaneously banking.
            for &vk in b.axes[2..4].iter().chain(&flight.roll).flatten() {
                flight.consumed.extend(key_sides(vk));
            }
        }
        // Resolve the existing pilot-only Space fallback once, so its
        // prompt and its button use the same decision.
        let yaw_stole_rb = b.buttons.iter().any(|&(vk, bit)| {
            bit == RIGHT_SHOULDER && vk != 0 && yaw.contains(&vk)
        });
        let space_is_only_x = b.buttons.contains(&(0x20, X))
            && !b.buttons.iter().any(|&(vk, bit)| vk == 0x20 && bit != X);
        if matches!(flight.fire, 0 | 0x20) && yaw_stole_rb && space_is_only_x && !yaw.contains(&0x20) {
            if flight.fire == 0 {
                flight.fire_fallback = 0x20;
            }
            // The stock X and RB caps already carry Space and Q. Swap them
            // only when those exact primary keys trade places in flight.
            let first = |bit| b.buttons.iter().find(|&&(_, button)| button == bit).map(|&(vk, _)| vk);
            if first(X) == Some(0x20) && first(RIGHT_SHOULDER) == Some(yaw[0])
                && flight.remaining(0x20) != 0 && flight.remaining(yaw[0]) != 0
            {
                flight.caps = larp_game::prompts::KeyCapLayout::foot(|source| match source {
                    7 => 11, 11 => 7, other => other,
                });
            }
        }
        flight
    }

    /// Remove only claimed physical keys, e.g. RShift still works for a
    /// generic Shift action when only LShift is used for pitch.
    fn remaining(&self, vk: u8) -> u8 {
        let [l, r] = key_sides(vk);
        match (self.consumed.contains(&l), self.consumed.contains(&r)) {
            (true, true) => 0,
            (true, false) => r,
            (false, true) => l,
            (false, false) => vk,
        }
    }

    // Wheel presses live on the virtual pad's own pulse timer. Keep those
    // layouts on that path, including a wheel-bound Quick Navigation key.
    fn native_yaw(&self, b: &Bindings, held: impl Fn(u8) -> bool) -> [u8; 2] {
        let wheel = |vk| matches!(vk, WHEEL_UP | WHEEL_DOWN);
        if self.yaw.into_iter().any(wheel) || b.buttons.iter().any(|&(vk, bit)| {
            if bit != DOWN { return false; }
            let key = self.remaining(vk);
            key != 0 && (wheel(key) || held(key))
        }) {
            return [0; 2];
        }
        self.yaw
    }

    fn native(&self, mut cfg: NativeActionSettings) -> NativeActionSettings {
        let remaining = |vk| if self.fire != 0 && vk == self.fire { 0 } else { self.remaining(vk) };
        cfg.quick_throw = remaining(cfg.quick_throw);
        cfg.headlights = remaining(cfg.headlights);
        cfg.switch_shoulder = remaining(cfg.switch_shoulder);
        cfg.dive = remaining(cfg.dive);
        cfg.reserve_wheel_up = remaining(WHEEL_UP) == 0;
        cfg.reserve_wheel_down = remaining(WHEEL_DOWN) == 0;
        cfg
    }
}

fn key(name: &str) -> Option<u8> {
    let name = name.trim().to_ascii_uppercase();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.as_bytes()[0]);
    }
    if let Some(hex) = name.strip_prefix("0X") {
        // The launcher rejects signs, even though from_str_radix accepts a leading plus.
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return u8::from_str_radix(hex, 16).ok().filter(|v| *v > 0 && *v < 255);
    }
    Some(match name.as_str() {
        "MOUSE1" | "LMB" | "LEFTMOUSE" => 1,
        "MOUSE2" | "RMB" | "RIGHTMOUSE" => 2,
        "MOUSE3" | "MMB" => 4,
        "MOUSE4" | "MB4" | "XBUTTON1" => 5,
        "MOUSE5" | "MB5" | "XBUTTON2" => 6,
        "WHEELUP" => WHEEL_UP,
        "WHEELDOWN" => WHEEL_DOWN,
        "BACKSPACE" | "BKSP" | "BACK" => 8,
        "TAB" => 9,
        "ENTER" | "RETURN" => 13,
        "SHIFT" => 16,
        "LSHIFT" | "LEFT_SHIFT" | "LEFTSHIFT" => 0xA0,
        "RSHIFT" | "RIGHT_SHIFT" | "RIGHTSHIFT" => 0xA1,
        "CTRL" | "CONTROL" => 17,
        "LCTRL" | "LCONTROL" | "LEFT_CTRL" | "LEFTCTRL" => 0xA2,
        "RCTRL" | "RCONTROL" | "RIGHT_CTRL" | "RIGHTCTRL" => 0xA3,
        "ALT" | "MENU" => 18,
        "LALT" | "LMENU" | "LEFT_ALT" | "LEFTALT" => 0xA4,
        "RALT" | "RMENU" | "RIGHT_ALT" | "RIGHTALT" => 0xA5,
        "CAPSLOCK" | "CAPS" => 0x14,
        "ESC" | "ESCAPE" => 27,
        "SPACE" | "SPACEBAR" => 32,
        "PAGEUP" | "PGUP" => 0x21,
        "PAGEDOWN" | "PGDN" => 0x22,
        "END" => 0x23,
        "HOME" => 0x24,
        "LEFT" | "ARROW_LEFT" => 37,
        "UP" | "ARROW_UP" => 38,
        "RIGHT" | "ARROW_RIGHT" => 39,
        "DOWN" | "ARROW_DOWN" => 40,
        "INSERT" | "INS" => 0x2D,
        "DELETE" | "DEL" => 0x2E,
        "NUM0" | "NUMPAD0" => 0x60,
        "NUM1" | "NUMPAD1" => 0x61,
        "NUM2" | "NUMPAD2" => 0x62,
        "NUM3" | "NUMPAD3" => 0x63,
        "NUM4" | "NUMPAD4" => 0x64,
        "NUM5" | "NUMPAD5" => 0x65,
        "NUM6" | "NUMPAD6" => 0x66,
        "NUM7" | "NUMPAD7" => 0x67,
        "NUM8" | "NUMPAD8" => 0x68,
        "NUM9" | "NUMPAD9" => 0x69,
        "F1" => 0x70,
        "F2" => 0x71,
        "F3" => 0x72,
        "F4" => 0x73,
        "F5" => 0x74,
        "F6" => 0x75,
        "F7" => 0x76,
        "F8" => 0x77,
        "F9" => 0x78,
        "F10" => 0x79,
        "F11" => 0x7A,
        "F12" => 0x7B,
        "SEMICOLON" => 0xBA,
        "EQUALS" | "PLUS" => 0xBB,
        "COMMA" => 0xBC,
        "MINUS" => 0xBD,
        "PERIOD" | "DOT" => 0xBE,
        "SLASH" => 0xBF,
        "GRAVE" | "TILDE" => 0xC0,
        "LBRACKET" => 0xDB,
        "BACKSLASH" => 0xDC,
        "RBRACKET" => 0xDD,
        "QUOTE" | "APOSTROPHE" => 0xDE,
        _ => return None,
    })
}

pub fn vk_name(vk: u8) -> String {
    if vk.is_ascii_uppercase() || vk.is_ascii_digit() {
        return (vk as char).to_string();
    }
    match vk {
        1 => "Mouse1".to_owned(),
        2 => "Mouse2".to_owned(),
        4 => "Mouse3".to_owned(),
        5 => "Mouse4".to_owned(),
        6 => "Mouse5".to_owned(),
        WHEEL_UP => "WheelUp".to_owned(),
        WHEEL_DOWN => "WheelDown".to_owned(),
        8 => "Backspace".to_owned(),
        9 => "Tab".to_owned(),
        13 => "Enter".to_owned(),
        16 => "Shift".to_owned(),
        0xA0 => "LShift".to_owned(),
        0xA1 => "RShift".to_owned(),
        17 => "Ctrl".to_owned(),
        0xA2 => "LCtrl".to_owned(),
        0xA3 => "RCtrl".to_owned(),
        18 => "Alt".to_owned(),
        0xA4 => "LAlt".to_owned(),
        0xA5 => "RAlt".to_owned(),
        0x14 => "CapsLock".to_owned(),
        27 => "Esc".to_owned(),
        32 => "Space".to_owned(),
        0x21 => "PageUp".to_owned(),
        0x22 => "PageDown".to_owned(),
        0x23 => "End".to_owned(),
        0x24 => "Home".to_owned(),
        37 => "Left".to_owned(),
        38 => "Up".to_owned(),
        39 => "Right".to_owned(),
        40 => "Down".to_owned(),
        0x2D => "Insert".to_owned(),
        0x2E => "Delete".to_owned(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        0xBA => "Semicolon".to_owned(),
        0xBB => "Equals".to_owned(),
        0xBC => "Comma".to_owned(),
        0xBD => "Minus".to_owned(),
        0xBE => "Period".to_owned(),
        0xBF => "Slash".to_owned(),
        0xC0 => "Grave".to_owned(),
        0xDB => "LBracket".to_owned(),
        0xDC => "Backslash".to_owned(),
        0xDD => "RBracket".to_owned(),
        0xDE => "Quote".to_owned(),
        _ => format!("0x{vk:02X}"),
    }
}

fn axis_index(name: &str) -> Option<usize> {
    AXES.iter().position(|key| key.eq_ignore_ascii_case(name)).or_else(|| {
        let control = CONTROLS.iter().find(|m| m.aliases.iter().any(|alias| alias.eq_ignore_ascii_case(name)))?;
        AXES.iter().position(|&key| key == control.key)
    })
}

fn upsert_ini_key(text: &str, key_name: &str, aliases: &[&str], value: &str) -> String {
    let matches_target = |k: &str| {
        k.eq_ignore_ascii_case(key_name) || aliases.iter().any(|a| k.eq_ignore_ascii_case(a))
    };
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out_lines: Vec<String> = Vec::new();
    let mut replaced = false;
    for raw_line in text.trim_start_matches('\u{FEFF}').lines() {
        let code = raw_line.split('#').next().unwrap_or("").trim();
        if !code.is_empty()
            && let Some((lhs, _)) = code.split_once('=')
            && matches_target(lhs.trim())
        {
            if !replaced {
                out_lines.push(format!("{key_name} = {value}"));
                replaced = true;
            }
            continue;
        }
        out_lines.push(raw_line.to_owned());
    }
    if !replaced {
        out_lines.push(format!("{key_name} = {value}"));
        // F10 shows both defaults for files predating pitch controls. Keep
        // the other displayed key when writing the first explicit direction.
        if let Some(direction @ (10 | 11)) = axis_index(key_name) {
            let other = if direction == 10 { 11 } else { 10 };
            let counterpart = AXES[other];
            if !out_lines.iter().any(|line| {
                line.split_once('=').is_some_and(|(lhs, _)| axis_index(lhs.trim()) == Some(other))
            }) && let Some(meta) = CONTROLS.iter().find(|m| m.key == counterpart) {
                out_lines.push(format!("{counterpart} = {}", meta.default_text));
            }
        }
    }
    let mut joined = out_lines.join(eol);
    joined.push_str(eol);
    joined
}

fn staging_path(path: &Path) -> PathBuf {
    // A different editor may already own the usual .ini.new sibling.
    path.with_extension(format!("ini.{}.new", std::process::id()))
}

/// Puts `text` in the file's place. After a power cut there is what was there before, or this, and nothing in between.
fn replace_bindings(path: &Path, text: &str, expected: Option<&str>) -> std::io::Result<()> {
    if expected.is_none() {
        folder_of(path)?;
    }
    let tmp = staging_path(path);
    let mut file = std::fs::File::create_new(&tmp)?;
    let result = (|| {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        // The desktop can save while the game stages the new contents.
        if let Some(before) = expected && text_of(path)? != before {
            return Err(std::io::Error::other("Bindings changed on disk. Retry the edit."));
        }
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
fn save_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    replace_bindings(path, text, None)
}

/// The first file. One that is there after all (it could not be seen for a moment) stays as it is, and that is an error.
fn save_first(path: &Path, text: &str) -> std::io::Result<()> {
    folder_of(path)?;
    let mut file = std::fs::File::create_new(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

fn folder_of(path: &Path) -> std::io::Result<()> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => std::fs::create_dir_all(parent),
        _ => Ok(()),
    }
}

/// Keeps what stands in the file beside it, under a name nothing has yet. Nothing is kept if it says no more than a new one.
fn keep_old(path: &Path, old: &str) -> std::io::Result<()> {
    if old == DEFAULT_BINDINGS_INI {
        return Ok(());
    }
    let names = std::iter::once("ini.old".to_owned()).chain((2..100).map(|n| format!("ini.old{n}")));
    for name in names {
        match save_first(&path.with_extension(name), old) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            done => return done,
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// What the file says, all of it understood.
#[cfg(test)]
fn parse(file: &str) -> Result<Bindings, String> {
    parse_bindings(file, false)
}

fn parse_bindings(file: &str, live: bool) -> Result<Bindings, String> {
    let (b, wrong) = understood(file, live)?;
    wrong.into_iter().next().map_or(Ok(b), Err)
}

/// What a file says as far as it can be understood, and the lines that cannot be, or not as a whole. `live`: it takes the place of another while the game
/// runs, and has to be a whole one.
fn understood(file: &str, live: bool) -> Result<(Bindings, Vec<String>), String> {
    let Decoded { mut b, has_actions, explicit_layout, wrong } = decode_bindings(file);
    if has_actions && !explicit_layout {
        // Old custom files may already encode the player's preset. Compare
        // effective keys after legacy defaults, independently of INI order,
        // key aliases and unrelated preferences such as mouse sensitivity.
        static STOCK: OnceLock<Bindings> = OnceLock::new();
        let stock = STOCK.get_or_init(|| decode_bindings(DEFAULT_BINDINGS_INI).b);
        b.auto_pad_layout = b.same_keys(stock);
    }
    if live && !b.enabled {
        return Err("disabling keyboard input requires a restart".to_owned());
    }
    if has_actions || !b.enabled {
        return Ok((b, wrong));
    }
    if live {
        return Err("no action assignments yet".to_owned());
    }
    tracing::warn!("bindings.ini has no actions, using default keys for this session");
    Ok((decode_bindings(&with_default_keys(file)).b, wrong))
}

// Resolve the shared modifier before deriving vehicle and flight bindings.
// Shortcut changes must see the same available keys as a fresh load.
fn resolve_walk(b: &mut Bindings) {
    b.right_stick_mouse = b.right_stick_mouse_key;
    if b.walk_key == 0 {
        return;
    }
    let stick = without_reserved(b.right_stick_mouse_key, b.walk_key);
    if b.right_stick_mouse_key != 0 && stick == 0 {
        tracing::warn!("bindings.ini: Walk shares its key with RightStickMouse and stays off");
        return;
    }
    b.right_stick_mouse = stick;
    b.walk = b.walk_key;
}

impl Bindings {
    fn active_axis_count(&self) -> usize {
        if self.native_actions.aircraft_bumper_yaw { AXES.len() } else { 12 }
    }

    fn same_keys(&self, stock: &Self) -> bool {
        let single = |b: &Self| [
            b.horn, b.handbrake, b.aircraft_yaw_left, b.aircraft_yaw_right, b.aircraft_gear,
            b.right_stick_mouse_key, b.native_actions.headlights, b.native_actions.quick_throw,
            b.native_actions.switch_shoulder, b.native_actions.dive, b.native_actions.vehicle_aim,
        ];
        fn unique(keys: impl Iterator<Item = u8>) -> impl Iterator<Item = u8> {
            let mut seen = [false; 256];
            keys.filter(move |&vk| !std::mem::replace(&mut seen[usize::from(vk)], true))
        }
        fn buttons(b: &Bindings, bit: u32) -> impl Iterator<Item = u8> + '_ {
            b.buttons.iter().filter_map(move |&(vk, mask)| (bit == mask).then_some(vk))
        }
        single(self) == single(stock)
            && unique(self.focus.iter().copied()).eq(stock.focus.iter().copied())
            && unique(self.sprint.iter().copied()).eq(stock.sprint.iter().copied())
            && (!self.native_actions.aircraft_bumper_yaw || self.aircraft_fire == stock.aircraft_fire)
            && self.axes[..self.active_axis_count()].iter().zip(&stock.axes).all(|(keys, default)| {
                unique(keys.iter().copied()).eq(default.iter().copied())
            })
            && BUTTONS.iter().all(|&(_, bit)| unique(buttons(self, bit)).eq(buttons(stock, bit)))
    }
}

// Only seed a file that declares no actions at all. A partial mapping or an
// explicit unbind is a real layout. Existing preferences take precedence.
fn with_default_keys(file: &str) -> String {
    format!("{DEFAULT_BINDINGS_INI}\n{}", file.trim_start_matches('\u{FEFF}'))
}

// Older launchers could save several keys for an action with only one slot.
// Validate every token so a partial write cannot replace a good live map.
fn primary_key(input: &str) -> Option<u8> {
    if is_unbound(input) {
        return Some(0);
    }
    let mut parts = input.split(',');
    let first = key(parts.next()?)?;
    parts.all(|part| key(part).is_some()).then_some(first)
}

struct Decoded {
    b: Bindings,
    /// It gives keys to actions.
    has_actions: bool,
    /// It says whether keys go by the pad's layout.
    explicit_layout: bool,
    /// The lines that are not understood, or not as a whole. One of them does not take the others along.
    wrong: Vec<String>,
}

fn decode_bindings(file: &str) -> Decoded {
    let mut has_actions = false;
    let mut explicit_layout = false;
    let mut wrong = Vec::new();
    let mut b = Bindings {
        enabled: true,
        buttons: Vec::new(),
        bound_pad: 0,
        axes: Default::default(),
        sensitivity: 0.045,
        sprint: Vec::new(),
        sprint_mode: SprintMode::default(),
        aim: AimSettings::default(),
        vehicle: VehicleSettings::default(),
        native_actions: NativeActionSettings::default(),
        prompts: PromptMode::default(),
        auto_pad_layout: true,
        focus: vec![0x14],
        handbrake: 0x20,
        land_literals: Vec::new(),
        boat_literals: Vec::new(),
        horn: b'N',
        nitro_key: 0,
        nitro: 0,
        aircraft_yaw_left: STOCK_YAW[0],
        aircraft_yaw_right: STOCK_YAW[1],
        aircraft_gear: STOCK_GEAR,
        aircraft_fire: 0,
        aircraft_tenkeyless: false,
        tenkeyless_flight: None,
        flight: FlightControls::default(),
        drone_flight: None,
        right_stick_mouse_key: 0x12,
        right_stick_mouse: 0,
        light_triggers: [0; 2],
        trigger_trim: [[0; 2]; 2],
        walk_key: 0,
        walk: 0,
        walk_scale: 0.3,
    };
    let mut focus_explicit = false;
    let mut horn_explicit = false;
    let mut pitch_explicit = false;
    for (i, line) in file.trim_start_matches('\u{FEFF}').lines().enumerate() {
        let mut read = || -> Result<(), String> {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() || (line.starts_with('[') && line.ends_with(']')) {
                return Ok(());
            }
            let err = || format!("line {}: {}", i + 1, line);
            let (out, input) = line.split_once('=').ok_or_else(err)?;
            let out = out.trim();
            if out.eq_ignore_ascii_case("Enabled") {
                b.enabled = flag(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("Sensitivity") {
                b.sensitivity =
                    input.trim().parse::<f32>().ok().filter(|s| s.is_finite() && *s > 0.0).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("AimSensitivity") || out.eq_ignore_ascii_case("MouseSensitivity") {
                b.aim.sensitivity = Some(
                    input.trim().parse::<f32>().ok().filter(|s| s.is_finite() && *s > 0.0).ok_or_else(err)?,
                );
                return Ok(());
            }
            if out.eq_ignore_ascii_case("NativeAim") {
                b.aim.native = flag(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("MenuMouse") {
                b.aim.menus = flag(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("SprintMode") {
                b.sprint_mode = SprintMode::parse(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("InvertY") {
                b.aim.invert_y = flag(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("Prompts") {
                b.prompts = PromptMode::parse(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("AutoPadLayout") || out.eq_ignore_ascii_case("auto_pad_layout") {
                b.auto_pad_layout = flag(input).ok_or_else(err)?;
                explicit_layout = true;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("KeyboardDriving") || out.eq_ignore_ascii_case("keyboard_driving") {
                b.vehicle.keyboard_driving = flag(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("VehicleAutoCenter") || out.eq_ignore_ascii_case("vehicle_auto_center") {
                b.vehicle.auto_center = AutoCenterMode::parse(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("GasRiseMs") || out.eq_ignore_ascii_case("gas_rise_ms") {
                b.vehicle.gas_rise_ms =
                    input.trim().parse::<u16>().ok().filter(|ms| *ms <= GAS_RAMP_MAX_MS).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("GasFallMs") || out.eq_ignore_ascii_case("gas_fall_ms") {
                b.vehicle.gas_fall_ms =
                    input.trim().parse::<u16>().ok().filter(|ms| *ms <= GAS_RAMP_MAX_MS).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("NativeActions") || out.eq_ignore_ascii_case("native_actions") {
                b.native_actions.enabled = flag(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("AircraftBumperYaw") {
                b.native_actions.aircraft_bumper_yaw = flag(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("AircraftTenkeyless") {
                b.aircraft_tenkeyless = flag(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("WheelWeaponSwitch") || out.eq_ignore_ascii_case("wheel_weapon_switch") {
                b.native_actions.wheel_weapon_switch = flag(input).ok_or_else(err)?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("WalkScale") || out.eq_ignore_ascii_case("walk_scale") {
                // A fraction, or a percentage with `%`. Never reject the whole
                // file over this optional setting: clamp or keep the default.
                let text = input.trim();
                let (number, percent) = match text.strip_suffix('%') {
                    Some(number) => (number.trim_end(), true),
                    None => (text, false),
                };
                match number.parse::<f32>().ok().filter(|s| s.is_finite()) {
                    Some(value) => {
                        let value = if percent { value / 100.0 } else { value };
                        if !(0.1..=1.0).contains(&value) {
                            tracing::warn!(line = i + 1, "bindings.ini: WalkScale is kept between 0.1 and 1.0 (10% and 100%)");
                        }
                        b.walk_scale = value.clamp(0.1, 1.0);
                    }
                    None => tracing::warn!(line = i + 1, "bindings.ini: ignoring an unreadable WalkScale"),
                }
                return Ok(());
            }
            if out.eq_ignore_ascii_case("Walk") {
                // A modifier, not an action: a file with only Walk still gets the
                // default keys. An unreadable key leaves Walk off.
                match primary_key(input) {
                    Some(vk) => b.walk_key = vk,
                    None => tracing::warn!(line = i + 1, "bindings.ini: ignoring an unreadable Walk key"),
                }
                return Ok(());
            }
            let mut single = || {
                has_actions = true;
                let value = primary_key(input).ok_or_else(err)?;
                if input.contains(',') {
                    tracing::warn!(action = out, "bindings.ini: using the first key for a single-key action");
                }
                Ok::<u8, String>(value)
            };
            if out.eq_ignore_ascii_case("Headlights") {
                b.native_actions.headlights = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("QuickThrow") || out.eq_ignore_ascii_case("quick_throw") {
                b.native_actions.quick_throw = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("SwitchShoulder") || out.eq_ignore_ascii_case("switch_shoulder") {
                b.native_actions.switch_shoulder = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("Dive") || out.eq_ignore_ascii_case("dive") {
                b.native_actions.dive = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("VehicleAim") || out.eq_ignore_ascii_case("vehicle_aim") {
                b.native_actions.vehicle_aim = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("Focus") {
                has_actions = true;
                if !focus_explicit {
                    b.focus.clear();
                    focus_explicit = true;
                }
                let (keys, all) = keys_of(input);
                b.focus.extend(keys);
                return if all { Ok(()) } else { Err(err()) };
            }
            if out.eq_ignore_ascii_case("Nitro") {
                b.nitro_key = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("Horn") {
                b.horn = single()?;
                horn_explicit = true;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("Handbrake") {
                b.handbrake = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("AircraftYawLeft")
                || out.eq_ignore_ascii_case("aircraft_yaw_left")
                || out.eq_ignore_ascii_case("YawLeft")
            {
                b.aircraft_yaw_left = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("AircraftYawRight")
                || out.eq_ignore_ascii_case("aircraft_yaw_right")
                || out.eq_ignore_ascii_case("YawRight")
            {
                b.aircraft_yaw_right = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("AircraftFire") {
                b.aircraft_fire = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("AircraftGear")
                || out.eq_ignore_ascii_case("aircraft_gear")
                || out.eq_ignore_ascii_case("LandingGear")
            {
                b.aircraft_gear = single()?;
                return Ok(());
            }
            if out.eq_ignore_ascii_case("RightStickMouse") || out.eq_ignore_ascii_case("right_stick_mouse") {
                b.right_stick_mouse_key = single()?;
                return Ok(());
            }
            let target_is_sprint = out.eq_ignore_ascii_case("Sprint");
            let target_btn = BUTTONS.iter().find(|(name, _)| name.eq_ignore_ascii_case(out)).map(|(_, bit)| *bit);
            let target_axis = axis_index(out);
            if !target_is_sprint && target_btn.is_none() && target_axis.is_none() {
                tracing::warn!(line = i + 1, key = out, "bindings.ini: ignoring unknown key");
                return Ok(());
            }
            has_actions = true;
            let (keys, all) = keys_of(input);
            if target_is_sprint {
                b.sprint.extend(keys);
            } else if let Some(bit) = target_btn {
                b.buttons.extend(keys.into_iter().map(|k| (k, bit)));
            } else if let Some(index) = target_axis {
                pitch_explicit |= (10..12).contains(&index);
                b.axes[index].extend(keys);
            }
            if all { Ok(()) } else { Err(err()) }
        };
        if let Err(line) = read() {
            wrong.push(line);
        }
    }
    // Legacy files get both defaults. A partial custom pair must not silently
    // claim a second key or make it impossible to pitch in one direction.
    if !pitch_explicit {
        b.axes[10].push(0x10);
        b.axes[11].push(0x11);
    }
    b.bound_pad = b.buttons.iter().fold(0, |mask, &(_, bit)| mask | bit)
        | if b.axes[0].is_empty() { 0 } else { LT }
        | if b.axes[1].is_empty() { 0 } else { RT };
    resolve_walk(&mut b);
    b.resolve_flight();
    b.nitro = resolve_nitro(&b);
    // Older files do not declare Horn. Never take N from another action
    // (especially Y, which exits the vehicle). Honour an explicit choice.
    if !horn_explicit && occupied_except_horn(&b, b'N') {
        b.horn = 0;
    }
    // Leave explicitly disabled triggers and custom bindings alone.
    let light_key = |axis: usize, key| {
        if b.axes[axis].is_empty() || key == b.horn || occupied_except_horn(&b, key) { 0 } else { key }
    };
    let light_triggers = [light_key(0, b'U'), light_key(1, b'O')];
    b.trigger_trim = [
        [light_key(0, b'7'), light_key(0, b'8')],
        [light_key(1, b'9'), light_key(1, b'0')],
    ];
    b.light_triggers = light_triggers;
    // Lean, horn and nitro consume keys on both seats. Boats keep the land
    // handbrake key (normally Space for X). Only substitute a filtered
    // cap on a boat if the usual first key really is taken there.
    for (bit, source) in [(A, 6), (B, 5), (X, 7)] {
        let first = b.buttons.iter().find(|&&(_, button)| button == bit).map(|&(vk, _)| vk);
        let has_literal = literal_keys(&b, bit).next().is_some();
        let taken_on_both = first.is_some_and(|vk| lean_key(vk) || vk == b.horn || vk == b.nitro);
        if has_literal && taken_on_both {
            b.boat_literals.push(source);
        }
        if bit == A {
            if has_literal && (b.handbrake != 0 || taken_on_both) {
                b.land_literals.push(source);
            }
        } else if b.buttons.iter().any(|&(vk, button)| button == bit && reserved_land_key(&b, vk)) {
            b.land_literals.push(source);
        }
    }
    Decoded { b, has_actions, explicit_layout, wrong }
}

/// The keys of a list, and whether that is all of them: others are not understood.
fn keys_of(input: &str) -> (Vec<u8>, bool) {
    if is_unbound(input) {
        return (Vec::new(), true);
    }
    let keys: Vec<Option<u8>> = input.split(',').map(key).collect();
    let all = !keys.contains(&None);
    (keys.into_iter().flatten().collect(), all)
}

struct LiveStore {
    started: (PromptMode, AutoCenterMode),
    path: PathBuf,
    shared: bool,
    // Serialize writers separately. Frames refreshing their snapshot never wait on file I/O.
    raw_text: Mutex<String>,
    bindings: Mutex<Arc<Bindings>>,
    /// What there is to say of the file: that it could not be read, or which of its lines are not understood.
    wrong: Mutex<Vec<String>>,
    /// Nobody could read the file yet: the text above is not what it says.
    unread: AtomicBool,
}

/// Resolves an existing `bindings.ini` (env override -> package root -> exe dir ->
/// `%LOCALAPPDATA%\larp`), or picks where to auto-create one when none exists.
fn resolve_bindings_path(
    env_path: Option<PathBuf>,
    exe_dir: Option<&Path>,
    local_app_data: Option<&Path>,
) -> (PathBuf, bool) {
    if let Some(p) = env_path
        && !p.as_os_str().is_empty()
    {
        let exists = p.is_file();
        return (p, exists);
    }
    let in_bin_dir = exe_dir
        .and_then(|d| d.file_name())
        .is_some_and(|n| n.eq_ignore_ascii_case("bin"));
    let parent_root = if in_bin_dir { exe_dir.and_then(|d| d.parent()) } else { None };
    let mut candidates: Vec<PathBuf> = Vec::with_capacity(4);
    if let Some(root) = parent_root {
        candidates.push(root.join("bindings.ini"));
    }
    if let Some(dir) = exe_dir {
        candidates.push(dir.join("bindings.ini"));
    }
    if let Some(lad) = local_app_data {
        candidates.push(lad.join("larp").join("bindings.ini"));
    }
    for cand in &candidates {
        if cand.is_file() {
            return (cand.clone(), true);
        }
    }
    // None exist yet: prefer package root if `flint-vi-native.exe` lives in `bin\` beside
    // `options.ini` or `series-x.cmd`, else beside `flint-vi-native.exe`, else `%LOCALAPPDATA%\larp`.
    if let Some(root) = parent_root
        && (root.join("options.ini").is_file() || root.join("series-x.cmd").is_file())
    {
        return (root.join("bindings.ini"), false);
    }
    if let Some(dir) = exe_dir {
        return (dir.join("bindings.ini"), false);
    }
    if let Some(lad) = local_app_data {
        return (lad.join("larp").join("bindings.ini"), false);
    }
    (PathBuf::from("bindings.ini"), false)
}

fn fallback_base() -> Option<PathBuf> {
    std::env::var_os("LARP_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
}

fn configured_path() -> (PathBuf, bool) {
    let env_path = std::env::var_os("LARP_MNK_BINDINGS").map(PathBuf::from);
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    resolve_bindings_path(env_path, exe_dir.as_deref(), fallback_base().as_deref())
}

fn saved_controller_bindings(text: &str) -> Option<Bindings> {
    // Ignore unrelated bad lines, but never guess whether keyboard input was disabled.
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let line = line.split('#').next()?.trim();
        let (key, value) = line.split_once('=').unwrap_or((line, ""));
        if key.trim().eq_ignore_ascii_case("Enabled") {
            flag(value)?;
        }
    }
    understood(text, false).ok().map(|(b, _)| b)
}

fn controller_bindings() -> Option<&'static Bindings> {
    static SAVED: OnceLock<Option<Bindings>> = OnceLock::new();
    SAVED.get_or_init(|| {
        let (path, exists) = configured_path();
        if !exists {
            return None;
        }
        saved_controller_bindings(&text_of(&path).ok()?)
    }).as_ref()
}

fn controller_prompts(b: &Bindings) -> PromptMode {
    match b.prompts {
        PromptMode::Keys => PromptMode::Auto,
        other => other,
    }
}

/// A launch choice. The legacy bindings switch alone still permits the fixed keyboard mapping.
pub(crate) fn controller_only() -> bool {
    static ONLY: OnceLock<bool> = OnceLock::new();
    *ONLY.get_or_init(|| std::env::var("VODKA_NATIVE_CONTROLLER_ONLY").as_deref() == Ok("1"))
}

static STORE: OnceLock<Option<LiveStore>> = OnceLock::new();

fn store() -> Option<&'static LiveStore> {
    STORE
        .get_or_init(|| {
            if controller_only() || std::env::var("LARP_MNK")
                .ok()
                .and_then(|v| flag(&v))
                == Some(false)
            {
                tracing::info!("mouse and keyboard: off for this launch");
                return None;
            }
            let (mut path, exists) = configured_path();
            let mut trouble = Vec::new();
            // A shared file could disappear between launch and input setup.
            // Wait for an external save instead of seeding it or a fallback.
            let shared = std::env::var("VODKA_NATIVE_SHARED_BINDINGS").as_deref() == Ok("1");
            let begun = begin(&mut path, exists || shared);
            let unread = AtomicBool::new(begun.is_err());
            let raw_text = match begun {
                Ok(text) => text,
                Err(e) => {
                    // (It is looked at again all the time. Until then nothing is written to it.)
                    tracing::warn!(file = %path.display(), "mouse and keyboard: bindings.ini cannot be read, the usual keys are used until it can be: {e}");
                    trouble.push(format!("bindings.ini cannot be read ({e}): these are the usual keys."));
                    DEFAULT_BINDINGS_INI.to_owned()
                }
            };
            let (b, wrong) = understood(&raw_text, false).unwrap_or_else(|_| (decode_bindings(DEFAULT_BINDINGS_INI).b, Vec::new()));
            if !b.enabled {
                tracing::info!(file = %path.display(), "mouse and keyboard: off (Enabled = 0 in bindings.ini)");
                return None;
            }
            tracing::info!(
                file = %path.display(),
                buttons = b.buttons.len(),
                sensitivity = b.sensitivity,
                sprint = ?b.sprint_mode,
                "mouse and keyboard: on, as bindings.ini binds them"
            );
            trouble.extend(not_understood(&wrong));
            watch_bindings();
            Some(LiveStore {
                started: (b.prompts, b.vehicle.auto_center), path, shared,
                raw_text: Mutex::new(raw_text), bindings: Mutex::new(Arc::new(b)), wrong: Mutex::new(trouble), unread,
            })
        })
        .as_ref()
}

/// The text of the player's file; if there is none, a new one is made, so that keyboard and mouse work without one. An error: nobody knows what is in
/// the one there is.
fn begin(path: &mut PathBuf, exists: bool) -> std::io::Result<String> {
    // (Somebody may just be looking into it, or writing it.)
    let read = |path: &Path| {
        let mut tries = 0;
        loop {
            match text_of(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound && tries < 10 => std::thread::sleep(Duration::from_millis(50)),
                done => return done,
            }
            tries += 1;
        }
    };
    if exists {
        return read(path);
    }
    let elsewhere = fallback_base().map(|base| base.join("larp").join("bindings.ini"));
    let mut why = None;
    for place in std::iter::once(path.clone()).chain(elsewhere) {
        match save_first(&place, DEFAULT_BINDINGS_INI) {
            Ok(()) => {
                tracing::info!(file = %place.display(), "mouse and keyboard: created default bindings.ini");
                *path = place;
                return Ok(DEFAULT_BINDINGS_INI.to_owned());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                *path = place;
                return read(path);
            }
            Err(e) => why = why.or(Some(e)),
        }
    }
    let why = why.map_or_else(String::new, |e| e.to_string());
    tracing::warn!(file = %path.display(), "mouse and keyboard: could not create bindings.ini ({why}); using built-in defaults in memory");
    Ok(DEFAULT_BINDINGS_INI.to_owned())
}

/// The lines that are not understood, as they are told to the player.
fn not_understood(wrong: &[String]) -> Vec<String> {
    for line in wrong {
        tracing::warn!("bindings.ini: not understood, and left out: {line}");
    }
    wrong.iter().map(|line| format!("bindings.ini, {line}: not understood, and left out.")).collect()
}

/// What there is to say of the player's file, if there is something wrong with it.
pub fn trouble() -> Vec<String> {
    store().map_or_else(Vec::new, |live| live.wrong.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

/// Thread-local cached bindings snapshot (never locks `store()` for a frame
/// unless the file or in-game controls changed).
fn load_bindings() -> Option<Arc<Bindings>> {
    let live = store()?;
    thread_local! {
        static CACHE: std::cell::RefCell<Option<(u64, Arc<Bindings>)>> = const { std::cell::RefCell::new(None) };
    }
    let rev = CONFIG_REV.load(Acquire);
    CACHE.with(|cell| {
        if let Some((cached_rev, ref b)) = *cell.borrow()
            && cached_rev == rev
        {
            return Some(Arc::clone(b));
        }
        let guard = live.bindings.lock().unwrap_or_else(|e| e.into_inner());
        let b = Arc::clone(&guard);
        let cur_rev = CONFIG_REV.load(Acquire);
        drop(guard);
        *cell.borrow_mut() = Some((cur_rev, Arc::clone(&b)));
        Some(b)
    })
}

impl LiveStore {
    /// What a text says that is on disk now and has not counted yet; an error if it had better not. `raw`: what counts.
    fn new_text(&self, raw: &str, disk: &str) -> Result<(Bindings, Vec<String>), String> {
        // (The first that is read of it is taken as it is, as at the start.)
        let first = self.unread.load(Acquire);
        let known = decode_bindings(if first { disk } else { raw }).wrong;
        allowed(understood(disk, !first)?, &known)
    }

    // Called with the writer lock held. Release the new revision only after the
    // snapshot and the settings read directly by native hooks are ready.
    fn publish(&self, raw: &mut String, text: String, b: Bindings, wrong: &[String]) {
        *raw = text;
        self.unread.store(false, Release);
        *self.wrong.lock().unwrap_or_else(|e| e.into_inner()) = not_understood(wrong);
        let mut snapshot = self.bindings.lock().unwrap_or_else(|e| e.into_inner());
        if b.aim.sensitivity != snapshot.aim.sensitivity {
            crate::mouselook::set_sensitivity(b.aim.sensitivity.unwrap_or(DEFAULT_AIM_SENSITIVITY));
        }
        crate::mouselook::set_invert_y(b.aim.invert_y);
        crate::vehicle::set_keyboard_driving(b.vehicle.keyboard_driving);
        crate::vehicle::set_auto_center_mode(b.vehicle.auto_center);
        *snapshot = Arc::new(b);
        CONFIG_REV.fetch_add(1, Release);
    }
}

// A missing file interrupts the sequence. Two equal reads debounce editor saves
// without relying on timestamp granularity or file length.
#[derive(Default)]
struct BindingWatch {
    revision: u64,
    previous: Option<String>,
    pending: bool,
}

impl BindingWatch {
    fn observe(&mut self, revision: u64, text: Option<String>) -> Option<&str> {
        // A quick external undo can match the previous poll even though an
        // in-game save changed the live settings in between.
        if revision != self.revision || text != self.previous {
            self.revision = revision;
            self.pending = text.is_some();
            self.previous = text;
            return None;
        }
        if std::mem::take(&mut self.pending) {
            self.previous.as_deref()
        } else {
            None
        }
    }
}

/// Set where a test edits the file itself, and no other reader may come between.
#[cfg(test)]
const UNWATCHED: &str = "HUSTLER_TEST_BINDINGS_UNWATCHED";

fn watch_bindings() {
    #[cfg(test)]
    if std::env::var_os(UNWATCHED).is_some() {
        return;
    }
    let worker = std::thread::Builder::new().name("input: bindings".into()).spawn(move || {
        let Some(live) = store() else { return };
        let path = &live.path;
        let mut watch = BindingWatch::default();
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let revision = CONFIG_REV.load(Acquire);
            let Some(text) = watch.observe(revision, text_of(path).ok()) else {
                continue;
            };
            let mut raw = live.raw_text.lock().unwrap_or_else(|e| e.into_inner());
            // If an in-game save raced this read, the next disk sample wins.
            if CONFIG_REV.load(Acquire) != revision || text == raw.as_str() && !live.unread.load(Acquire) {
                continue;
            }
            // (Lines that were wrong before do not keep the rest of what somebody changed from counting.)
            match live.new_text(&raw, text) {
                Ok((b, wrong)) => {
                    live.publish(&mut raw, text.to_owned(), b, &wrong);
                    tracing::info!(file = %path.display(), "reloaded keyboard and mouse bindings");
                }
                Err(error) => {
                    tracing::warn!(%error, "keeping previous keyboard and mouse bindings");
                    let says = format!("bindings.ini, {error}: not understood. What it said before still counts.");
                    *live.wrong.lock().unwrap_or_else(|e| e.into_inner()) = vec![says];
                }
            }
        }
    });
    if let Err(error) = worker {
        tracing::warn!(%error, "could not watch keyboard and mouse bindings");
    }
}

/// What a changed file says, if it is wrong in nothing that it was right in before (`known`: the lines nobody understood then).
fn allowed(new: (Bindings, Vec<String>), known: &[String]) -> Result<(Bindings, Vec<String>), String> {
    // (By what stands in the line: its number may be another one now.)
    let says = |line: &str| line.split_once(": ").map_or(line, |(_, says)| says).to_owned();
    let known: Vec<String> = known.iter().map(|line| says(line)).collect();
    match new.1.iter().find(|line| !known.contains(&says(line))) {
        Some(line) => Err(line.clone()),
        None => Ok(new),
    }
}

/// Puts another text in the file's place: what `make` makes of what counts now and what is on disk. No new bindings count if it cannot be saved.
fn change(make: impl FnOnce(&LiveStore, &str, &str) -> Result<String, String>) -> Result<PathBuf, String> {
    let live = store().ok_or("bindings.ini not active")?;
    let mut raw = live.raw_text.lock().unwrap_or_else(|e| e.into_inner());
    let disk = match text_of(&live.path) {
        Ok(text) => text,
        Err(e) if !live.shared && e.kind() == std::io::ErrorKind::NotFound => raw.clone(),
        Err(e) => return Err(e.to_string()),
    };
    let text = make(live, &raw, &disk)?;
    let (bindings, wrong) = understood(&text, true)?;
    replace_bindings(&live.path, &text, live.shared.then_some(disk.as_str())).map_err(|e| e.to_string())?;
    live.publish(&mut raw, text, bindings, &wrong);
    Ok(live.path.clone())
}

/// A panel's edit of the latest that was saved, even if nobody has looked at that yet. What is wrong in it that was not wrong before may be half a
/// file: an edit must not make a whole one of it.
fn save_edit(edit: impl FnOnce(&str) -> Result<String, String>) -> Result<PathBuf, String> {
    change(|live, raw, disk| {
        // Only expand the unchanged settings-only file that was loaded at boot.
        // An external editor may currently be writing a different, incomplete map.
        let whole = if disk == raw && !decode_bindings(raw).has_actions { with_default_keys(disk) } else { disk.to_owned() };
        live.new_text(raw, &whole)?;
        edit(&whole)
    })
}

fn mutate_key(key_name: &str, aliases: &[&str], value: &str) -> Result<PathBuf, String> {
    save_edit(|text| Ok(upsert_ini_key(text, key_name, aliases, value)))
}

pub fn enabled() -> bool {
    store().is_some()
}

/// Icon and vehicle settings from the first binding load, before any live edits.
pub fn started_with() -> Option<(PromptMode, AutoCenterMode)> {
    store().map(|live| live.started)
}

pub fn prompt_mode() -> PromptMode {
    if let Some(b) = load_bindings() {
        return b.prompts;
    }
    // Controller-only play still uses the saved icon preference. Never create a binding file here.
    controller_bindings().map_or(PromptMode::Auto, controller_prompts)
}

pub fn set_prompt_mode(mode: PromptMode) -> Result<PathBuf, String> {
    if PromptMode::from_env().is_some() {
        return Err("LARP_PROMPTS fixes the icon style for this launch.".into());
    }
    mutate_key("Prompts", &[], mode.as_str())
}

/// Maps `bindings.ini` bindings to `PadControl` (first choice first) for
/// `larp_game::prompts::use_bound_keys`. Right-stick directions are omitted
/// so camera-look prompts keep the stick/mouse picture.
pub fn bound_keys() -> Vec<(larp_core::pad::PadControl, Vec<u8>)> {
    let Some(b) = load_bindings() else {
        return Vec::new();
    };
    // The title caches these labels at startup. Skip any binding already
    // shadowed by an active shortcut, keeping usable alternates in order.
    let mut driving = driving_keys_of(&b);
    let mut foot = bound_keys_of(&b);
    for (_, list) in driving.iter_mut().chain(&mut foot) {
        list.retain(|&vk| !keys::shortcut(vk));
    }
    larp_game::prompts::use_driving_keys(driving);
    foot
}

fn on_foot_layout(b: &Bindings, layout: PadLayout) -> PadLayout {
    // Even a valid permutation can move a deliberate unbind onto a required
    // button. Preserve literal controls instead of losing that button.
    const PRIMARY: u32 = A | B | X | LEFT_STICK;
    if !b.auto_pad_layout || route_bits(layout, b.bound_pad) & PRIMARY != PRIMARY {
        return PadLayout::default();
    }
    layout
}

// Invert the snapshot selected for this poll, including any held-key deferral.
fn foot_caps(layout: PadLayout) -> larp_game::prompts::KeyCapLayout {
    use larp_game::prompts::KeyCapLayout;
    if layout == PadLayout::default() {
        return KeyCapLayout::default();
    }
    KeyCapLayout::foot(|source| layout.source(source))
}

fn driving_caps(b: &Bindings, seat: Seat, layout: PadLayout) -> larp_game::prompts::KeyCapLayout {
    // Boats free the handbrake binding. If it becomes the first usable fire
    // key, reuse its prebuilt cap at the actual fire destination.
    let boat_fire = seat == Seat::BoatDriver && b.handbrake != 0
        && driving_fire_keys(b, 0).next() == Some(b.handbrake);
    // The inverse considers these only after reserving all action destinations.
    let literal = if seat == Seat::Driver { &b.land_literals } else { &b.boat_literals };
    larp_game::prompts::KeyCapLayout::driving_with_literals(|source| match source {
        6 if boat_fire => Some(layout.source(11)),
        11 if boat_fire => None,
        // Raw stick bindings are not routed through the dedicated Horn action.
        10 if b.horn == 0 && b.nitro == 0 => Some(10),
        6 if seat == Seat::BoatDriver || without_reserved(b.handbrake, b.nitro) == 0 => None,
        _ => Some(layout.source(source)),
    }, literal)
}

// A saved key can belong to a mode switch before the driving pad sees it.
// Resolve both sides after reading the whole map, without rewriting old files.
fn resolve_nitro(b: &Bindings) -> u8 {
    let vk = b.nitro_key;
    if vk == 0 || keys::is_the_programs(vk) || matches!(vk, 0xDB | 0xDD) {
        return 0;
    }
    let mut free = without_reserved(vk, b.right_stick_mouse);
    for &(key, bit) in &b.buttons {
        if bit == DOWN {
            free = without_reserved(free, key);
        }
    }
    free
}

// A side-specific hold leaves the opposite side of a generic modifier available.
fn without_reserved(vk: u8, reserved: u8) -> u8 {
    if reserved == 0 {
        return vk;
    }
    let [left, right] = key_sides(vk);
    let taken = key_sides(reserved);
    match (taken.contains(&left), taken.contains(&right)) {
        (true, true) => 0,
        (true, false) => right,
        (false, true) => left,
        (false, false) => vk,
    }
}

fn lean_key(vk: u8) -> bool {
    matches!(vk, 0x10 | 0x11 | 0xA0..=0xA3)
}

// Mouse RT fires while driving. Keyboard RT accelerates instead, with
// ordinary bumper bindings also available for fire.
fn driving_fire_keys(b: &Bindings, handbrake: u8) -> impl Iterator<Item = u8> + '_ {
    b.axes[1].iter().copied().filter(|&vk| is_mouse_button(vk))
        .chain(b.buttons.iter().filter_map(|&(vk, bit)| (bit == RIGHT_SHOULDER).then_some(vk)))
        .filter(move |&vk| vk != 0 && vk != b.horn && vk != b.nitro && vk != handbrake && !lean_key(vk))
}

fn reserved_land_key(b: &Bindings, vk: u8) -> bool {
    vk == b.handbrake || vk == b.horn || vk == b.nitro || lean_key(vk)
}

fn literal_keys(b: &Bindings, bit: u32) -> impl Iterator<Item = u8> + '_ {
    b.buttons.iter().filter_map(move |&(vk, button)| {
        (button == bit && vk != 0 && !reserved_land_key(b, vk)
            && !matches!(vk, WHEEL_UP | WHEEL_DOWN)).then_some(vk)
    })
}

fn driving_keys_of(b: &Bindings) -> Vec<(larp_core::pad::PadControl, Vec<u8>)> {
    use larp_core::pad::PadControl as C;
    let key = |vk| if vk == 0 { Vec::new() } else { vec![vk] };
    // One hint covers both actions. Prefer the dedicated hold key.
    let mut horn = key(b.nitro);
    horn.extend(key(without_reserved(b.horn, b.nitro)));
    if horn.is_empty() {
        horn.extend(b.buttons.iter().filter_map(|&(vk, button)| {
            (button == LEFT_STICK && !lean_key(vk)).then_some(vk)
        }));
    }
    let mut fire = Vec::new();
    for vk in driving_fire_keys(b, b.handbrake) {
        if !fire.contains(&vk) {
            fire.push(vk);
        }
    }
    let literal = |bit| literal_keys(b, bit).collect();
    let axis = |i: usize| b.axes[i].iter().map(|&vk| without_reserved(vk, b.nitro)).filter(|&vk| vk != 0).collect();
    vec![
        (C::LeftStick, horn),
        (C::A, key(without_reserved(b.handbrake, b.nitro))),
        (larp_game::prompts::LITERAL_A_SLOT, literal(A)),
        (C::X, literal(X)),
        (C::B, literal(B)),
        (C::LeftTrigger, axis(4)),
        (C::RightTrigger, axis(5)),
        (C::RightShoulder, fire),
    ]
}

fn bound_keys_of(b: &Bindings) -> Vec<(larp_core::pad::PadControl, Vec<u8>)> {
    use larp_core::pad::PadControl as C;
    let dedup = |iter: Vec<u8>| -> Vec<u8> {
        let mut out = Vec::new();
        for vk in iter {
            if vk != 0 && vk != WHEEL_UP && vk != WHEEL_DOWN && !out.contains(&vk) {
                out.push(vk);
            }
        }
        out
    };
    let btn = |bit: u32| -> Vec<u8> {
        dedup(
            b.buttons
                .iter()
                .filter(|&&(_, bt)| bt == bit)
                .map(|&(vk, _)| vk)
                .collect(),
        )
    };
    let axis = |idx: usize| -> Vec<u8> { dedup(b.axes[idx].clone()) };
    // The same cap names menu Confirm and on-foot A. Only direct A keys
    // work in menus, so keep movement-only sprint keys as label fallbacks.
    let mut a_keys = btn(A);
    if !b.sprint.is_empty() && matches!(b.sprint_mode, SprintMode::TapA | SprintMode::HoldA) {
        a_keys.extend_from_slice(&b.sprint);
        a_keys = dedup(a_keys);
    }
    vec![
        (C::Menu, btn(MENU)),
        (C::View, btn(VIEW)),
        (C::A, a_keys),
        (C::B, btn(B)),
        (C::X, btn(X)),
        (C::Y, btn(Y)),
        (C::Up, btn(UP)),
        (C::Down, btn(DOWN)),
        (C::Left, btn(LEFT)),
        (C::Right, btn(RIGHT)),
        (C::LeftShoulder, btn(LEFT_SHOULDER)),
        (C::RightShoulder, btn(RIGHT_SHOULDER)),
        (C::LeftStick, btn(LEFT_STICK)),
        (C::RightStick, btn(RIGHT_STICK)),
        (C::LeftTrigger, axis(0)),
        (C::RightTrigger, axis(1)),
        (C::LeftStickLeft, axis(2)),
        (C::LeftStickRight, axis(3)),
        (C::LeftStickDown, axis(4)),
        (C::LeftStickUp, axis(5)),
    ]
}

pub fn bindings_path() -> Option<PathBuf> {
    store().map(|live| live.path.clone())
}

pub fn aim_sensitivity() -> f32 {
    load_bindings()
        .and_then(|b| b.aim.sensitivity)
        .unwrap_or_else(crate::mouselook::sensitivity)
}

pub fn set_aim_sensitivity(rad: f32) -> Result<PathBuf, String> {
    let clamped = if rad.is_finite() { rad } else { DEFAULT_AIM_SENSITIVITY }.clamp(0.00005, 0.05);
    mutate_key("AimSensitivity", &["MouseSensitivity"], &clamped.to_string())
}

fn step_aim_sensitivity(factor: f32) -> Result<PathBuf, String> {
    // Read and scale under the same writer lock as a panel's edits. Only publish the
    // new sensitivity to the camera after the atomic file write succeeds.
    save_edit(|text| {
        let current = understood(text, true)?.0.aim.sensitivity.unwrap_or(DEFAULT_AIM_SENSITIVITY);
        let next = (current.clamp(0.00005, 0.05) * factor).clamp(0.00005, 0.05);
        Ok(upsert_ini_key(text, "AimSensitivity", &["MouseSensitivity"], &next.to_string()))
    })
}

/// Fraction of keyboard movement sent while Walk is held.
pub fn walk_scale() -> f32 {
    load_bindings().map_or(0.3, |b| b.walk_scale)
}

pub fn set_walk_scale(percent: u8) -> Result<PathBuf, String> {
    if !(10..=100).contains(&percent) {
        return Err("Walk speed must be between 10% and 100%.".to_owned());
    }
    mutate_key("WalkScale", &["walk_scale"], &format!("{percent}%"))
}

pub fn stick_sensitivity() -> f32 {
    load_bindings().map_or(0.135, |b| b.sensitivity)
}

pub fn set_stick_sensitivity(sens: f32) -> Result<PathBuf, String> {
    let clamped = if sens.is_finite() { sens } else { 0.135 }.clamp(0.02, 0.50);
    mutate_key("Sensitivity", &[], &format!("{clamped:.3}"))
}

pub fn invert_y() -> bool {
    load_bindings().is_some_and(|b| b.aim.invert_y)
}

pub fn set_invert_y(on: bool) -> Result<PathBuf, String> {
    mutate_key("InvertY", &[], if on { "1" } else { "0" })
}

pub fn sprint_mode() -> SprintMode {
    load_bindings().map_or_else(SprintMode::default, |b| b.sprint_mode)
}

pub fn set_sprint_mode(mode: SprintMode) -> Result<PathBuf, String> {
    mutate_key("SprintMode", &[], mode.as_str())
}

/// Milliseconds the held keyboard gas takes to reach full throttle (`GasRiseMs`, 0 = off).
pub fn gas_rise_ms() -> u16 {
    load_bindings().map_or(0, |b| b.vehicle.gas_rise_ms)
}

pub fn set_gas_rise_ms(ms: u16) -> Result<PathBuf, String> {
    mutate_key("GasRiseMs", &["gas_rise_ms"], &ms.min(GAS_RAMP_MAX_MS).to_string())
}

pub fn keyboard_driving_setting() -> bool {
    load_bindings().is_some_and(|b| b.vehicle.keyboard_driving)
}

pub fn set_keyboard_driving(on: bool) -> Result<PathBuf, String> {
    mutate_key("KeyboardDriving", &["keyboard_driving"], if on { "1" } else { "0" })
}

pub fn vehicle_auto_center_mode() -> AutoCenterMode {
    vehicle_settings().map_or_else(AutoCenterMode::default, |v| v.auto_center)
}

pub fn set_vehicle_auto_center_mode(mode: AutoCenterMode) -> Result<PathBuf, String> {
    edit_vehicle_auto_center(|_| mode)
}

fn edit_vehicle_auto_center(
    update: impl FnOnce(AutoCenterMode) -> AutoCenterMode,
) -> Result<PathBuf, String> {
    save_edit(|text| {
        let current = understood(text, true)?.0.vehicle.auto_center;
        Ok(upsert_ini_key(
            text,
            "VehicleAutoCenter",
            &["vehicle_auto_center"],
            update(current).as_str(),
        ))
    })
}

pub fn native_actions_enabled() -> bool {
    load_bindings().is_some_and(|b| b.native_actions.enabled)
}

pub fn set_native_actions_enabled(on: bool) -> Result<PathBuf, String> {
    mutate_key("NativeActions", &["native_actions"], if on { "1" } else { "0" })
}

pub fn aircraft_bumper_yaw_enabled() -> bool {
    load_bindings().is_some_and(|b| b.native_actions.aircraft_bumper_yaw)
}

/// Flight action rows must follow the same fallback as the physical pad.
pub fn aircraft_pad_layout() -> (bool, bool) {
    let yaw = native_actions_enabled() && aircraft_bumper_yaw_enabled() && crate::native_actions::aircraft_yaw_bound();
    (yaw, yaw && crate::native_actions::aircraft_fire_ready())
}

pub fn set_aircraft_bumper_yaw_enabled(on: bool) -> Result<PathBuf, String> {
    edit_binding("AircraftBumperYaw", &[], if on { "1" } else { "0" })
}

pub fn aircraft_tenkeyless_enabled() -> bool {
    load_bindings().is_some_and(|b| b.aircraft_tenkeyless)
}

pub fn set_aircraft_tenkeyless_enabled(on: bool) -> Result<PathBuf, String> {
    mutate_key("AircraftTenkeyless", &[], if on { "1" } else { "0" })
}

pub fn wheel_weapon_switch_enabled() -> bool {
    load_bindings().is_some_and(|b| b.native_actions.wheel_weapon_switch)
}

pub fn set_wheel_weapon_switch_enabled(on: bool) -> Result<PathBuf, String> {
    mutate_key("WheelWeaponSwitch", &["wheel_weapon_switch"], if on { "1" } else { "0" })
}

pub fn auto_pad_layout_enabled() -> bool {
    load_bindings().is_some_and(|b| b.auto_pad_layout)
}

pub fn set_auto_pad_layout(on: bool) -> Result<PathBuf, String> {
    mutate_key("AutoPadLayout", &["auto_pad_layout"], if on { "1" } else { "0" })
}

pub fn format_binding(control_key: &str) -> String {
    let Some(b) = load_bindings() else {
        return "(off)".to_owned();
    };
    let label = |vk| if keys::shortcut(vk) { format!("{} (shortcut)", vk_name(vk)) } else { vk_name(vk) };
    let fmt_list = |vks: &[u8]| -> String {
        if vks.is_empty() {
            "(unbound)".to_owned()
        } else {
            vks.iter().copied().map(label).collect::<Vec<_>>().join(", ")
        }
    };
    let fmt_one = |vk: u8| -> String {
        if vk == 0 { "(unbound)".to_owned() } else { label(vk) }
    };
    if control_key.eq_ignore_ascii_case("Sprint") {
        return fmt_list(&b.sprint);
    }
    if control_key.eq_ignore_ascii_case("Focus") {
        return fmt_list(&b.focus);
    }
    if control_key.eq_ignore_ascii_case("Nitro") {
        if b.nitro == 0 && b.nitro_key != 0 {
            return format!("{} (in use)", vk_name(b.nitro_key));
        }
        return fmt_one(b.nitro);
    }
    if control_key.eq_ignore_ascii_case("Horn") {
        return fmt_one(b.horn);
    }
    if control_key.eq_ignore_ascii_case("Handbrake") {
        return fmt_one(b.handbrake);
    }
    if control_key.eq_ignore_ascii_case("AircraftYawLeft") {
        return fmt_one(b.aircraft_yaw_left);
    }
    if control_key.eq_ignore_ascii_case("AircraftYawRight") {
        return fmt_one(b.aircraft_yaw_right);
    }
    if control_key.eq_ignore_ascii_case("AircraftFire") {
        return fmt_one(b.aircraft_fire);
    }
    if control_key.eq_ignore_ascii_case("AircraftGear") {
        return fmt_one(b.aircraft_gear);
    }
    if control_key.eq_ignore_ascii_case("Headlights") {
        return fmt_one(b.native_actions.headlights);
    }
    if control_key.eq_ignore_ascii_case("QuickThrow") {
        return fmt_one(b.native_actions.quick_throw);
    }
    if control_key.eq_ignore_ascii_case("SwitchShoulder") {
        return fmt_one(b.native_actions.switch_shoulder);
    }
    if control_key.eq_ignore_ascii_case("Dive") {
        return fmt_one(b.native_actions.dive);
    }
    if control_key.eq_ignore_ascii_case("VehicleAim") {
        return fmt_one(b.native_actions.vehicle_aim);
    }
    if control_key.eq_ignore_ascii_case("Walk") {
        if b.walk == 0 && b.walk_key != 0 {
            return format!("{} (in use)", vk_name(b.walk_key));
        }
        return fmt_one(b.walk);
    }
    if control_key.eq_ignore_ascii_case("RightStickMouse") {
        return fmt_one(b.right_stick_mouse);
    }
    if let Some((_, bit)) = BUTTONS.iter().find(|(n, _)| n.eq_ignore_ascii_case(control_key)) {
        let vks: Vec<u8> = b.buttons.iter().filter(|&&(_, bt)| bt == *bit).map(|&(vk, _)| vk).collect();
        return fmt_list(&vks);
    }
    if let Some(idx) = axis_index(control_key) {
        return fmt_list(&b.axes[idx]);
    }
    "(unknown)".to_owned()
}

/// Gives an action another key, or none. The program's own keys are refused.
pub fn set_binding(control_key: &str, vk: Option<u8>) -> Result<PathBuf, String> {
    if let Some(vk) = vk.filter(|&vk| keys::is_the_programs(vk)) {
        return Err(format!("{} is already used by a shortcut.", vk_name(vk)));
    }
    let (control_key, aliases) = CONTROLS
        .iter()
        .find(|m| m.key.eq_ignore_ascii_case(control_key) || m.aliases.iter().any(|a| a.eq_ignore_ascii_case(control_key)))
        .map_or((control_key, &[][..]), |m| (m.key, m.aliases));
    let val = vk.map_or_else(|| "none".to_owned(), vk_name);
    edit_binding(control_key, aliases, &val)
}

/// Map the logical mouse button to its physical switch even with Windows left-handed mode.
pub fn os_button_down(vk: u8) -> bool {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging as wm};
    // SAFETY: read-only queries of the physical button and system settings.
    unsafe {
        let physical = if matches!(vk, 1 | 2) && wm::GetSystemMetrics(wm::SM_SWAPBUTTON) != 0 { 3 - vk } else { vk };
        GetAsyncKeyState(i32::from(physical)) < 0
    }
}

/// Restore the entire binding, including multi-key defaults, through the normal validation path.
pub fn reset_binding(meta: &ControlMeta) -> Result<PathBuf, String> {
    edit_binding(meta.key, meta.aliases, meta.default_text)
}

fn edit_binding(control_key: &str, aliases: &[&str], val: &str) -> Result<PathBuf, String> {
    save_edit(|text| {
        // Older files infer layout from the entire map. Keep the mode of the
        // latest validated file, even if the watcher has not seen it yet.
        let before = understood(text, true)?.0;
        let auto = before.auto_pad_layout;
        let edited = upsert_ini_key(text, control_key, aliases, val);
        let after = understood(&edited, true)?.0;
        if after.walk_key != 0 && after.walk == 0 && (control_key == "Walk" || before.walk != 0) {
            return Err("Walk and Mouse -> Right Stick need separate keys or opposite sides of a modifier.".to_owned());
        }
        if after.nitro_key != 0 && after.nitro == 0 && (control_key == "Nitro" || before.nitro != 0) {
            return Err(format!("{} is reserved. Choose a different key for Nitro.", vk_name(after.nitro_key)));
        }
        if after.auto_pad_layout != auto {
            return Ok(upsert_ini_key(&edited, "AutoPadLayout", &[], if auto { "1" } else { "0" }));
        }
        Ok(edited)
    })
}

/// Everything as in the beginning. What the file said before stays beside it.
pub fn reset_defaults() -> Result<PathBuf, String> {
    change(|live, raw, disk| {
        // The environment only selects the icons for this session. Keep the
        // latest saved choice even if the watcher has not reloaded it yet.
        let reset = if PromptMode::from_env().is_some() {
            // Startup accepts files with bad lines or just preferences. An
            // external edit must be complete before reset can replace it.
            let saved = if disk == raw {
                understood(raw, false)?.0.prompts
            } else {
                parse_bindings(disk, true)?.prompts
            };
            upsert_ini_key(DEFAULT_BINDINGS_INI, "Prompts", &[], saved.as_str())
        } else {
            DEFAULT_BINDINGS_INI.to_owned()
        };
        keep_old(&live.path, disk).map_err(|e| format!("what bindings.ini says now cannot be kept: {e}"))?;
        Ok(reset)
    })
}

/// The cursor is hidden: mouse and keyboard on, no panel of ours open, not unlocked
/// via F6, and the cursor held at the window's centre for the look.
fn hides_cursor() -> bool {
    enabled()
        && !crate::held_out()
        && !USER_UNLOCKED.load(Relaxed)
        && (crate::mouselook::captured() || mouse().centered)
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum TriggerMode {
    #[default]
    Off,
    // Workouts use immediate clicks but still allow explicit light holds and trim.
    Digital,
    Scripted,
    // RightStickMouse already routes vehicle controls as on foot. Keep the
    // actual seat here so changing seats starts a fresh pair of holds.
    Manual(Seat),
}

impl TriggerMode {
    fn select(available: bool, seat: Seat, context: TriggerContext, manual: bool) -> Self {
        if !available {
            Self::Off
        } else if seat == Seat::None && context == TriggerContext::Drill {
            Self::Scripted
        } else if seat == Seat::None && context == TriggerContext::Digital {
            Self::Digital
        } else if manual {
            Self::Manual(seat)
        } else {
            Self::Off
        }
    }

    fn paired(self) -> bool {
        matches!(self, Self::Digital | Self::Scripted)
    }

    /// None releases this side. Some(0) holds its exact pressure.
    fn trim(self, b: &Bindings, held: impl Fn(u8) -> bool) -> [Option<i8>; 2] {
        let ctrl_shortcut = held(0x11)
            && !(matches!(b.right_stick_mouse, 0x11 | 0xA2 | 0xA3) && held(b.right_stick_mouse));
        if self == Self::Off || ctrl_shortcut || held(0x09) || held(0x0D) {
            return [None; 2];
        }
        let down = |vk| vk != 0 && held(vk);
        [0, 1].map(|i| {
            down(b.light_triggers[i]).then(|| {
                let [lower, higher] = b.trigger_trim[i];
                i8::from(down(higher)) - i8::from(down(lower))
            })
        })
    }
}

/// Keep both ramps and momentary pressures with the mouse so losing focus
/// or closing capture discards them along with mouse movement.
#[derive(Default)]
struct AnalogTriggers {
    mode: TriggerMode,
    level: [f32; 2],
    pressure: [Option<f32>; 2],
    last: Option<Instant>,
    held_over: [bool; 2],
}

impl AnalogTriggers {
    fn step(&mut self, now: Instant, mode: TriggerMode, held: [bool; 2], trim: [Option<i8>; 2]) {
        if self.mode != mode {
            self.mode = mode;
            self.pressure = [None; 2];
            self.level = [0.0; 2];
            self.last = None;
        }
        if !mode.paired() {
            // A trigger still down when the minigame finishes must be released
            // before it can become a full digital press in the world.
            for (over, down) in self.held_over.iter_mut().zip(held) {
                *over &= down;
            }
            if mode == TriggerMode::Off {
                return;
            }
        } else {
            self.held_over = held;
        }
        let dt = self.last.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.1));
        for i in 0..2 {
            // As in larpcity/larp #1579, a complete sweep takes 800 ms.
            // Always start at half, even if a trim key is already down.
            self.pressure[i] = trim[i].map(|dir| match self.pressure[i] {
                None => 0.5,
                Some(p) => (p + f32::from(dir) * dt / 0.8).clamp(0.0, 1.0),
            });
            if self.pressure[i].is_some() {
                // Never build up a hidden mouse squeeze behind a hold.
                self.level[i] = 0.0;
            } else if mode == TriggerMode::Scripted {
                let rate = if held[i] { 0.8 } else { -0.6 };
                self.level[i] = (self.level[i] + rate * dt).clamp(0.0, 1.0);
            }
        }
    }

    fn finish(&self, mut pad: PadState, retain_taps: bool) -> Sample {
        for (i, trigger) in [&mut pad.left_trigger, &mut pad.right_trigger].into_iter().enumerate() {
            if self.mode == TriggerMode::Scripted {
                *trigger = self.pressure[i].unwrap_or(self.level[i]);
            } else if let Some(p) = self.pressure[i] {
                // Digital clicks take priority over explicit light holds.
                *trigger = trigger.max(p);
            }
        }
        // Where keys set a pressure, presses are not counted one by one.
        Sample { pad, retain_taps: retain_taps && self.mode == TriggerMode::Off, gas_trigger: None, aircraft_wheel: None }
    }
}

// Defer a rescan as a whole if it would move a continuous press. Mixing
// individual old and new routes can collide and has no unique prompt inverse.
#[derive(Default)]
struct HeldLayout {
    seat: Option<Seat>,
    layout: PadLayout,
    down: Keys,
}

impl HeldLayout {
    fn select(
        &mut self, b: &Bindings, seat: Seat, next: PadLayout, keys: Keys, held: impl Fn(u8) -> bool,
    ) -> PadLayout {
        let mut down = keys.without(keys::MOUSE);
        for vk in keys::MOUSE.iter().chain([WHEEL_UP, WHEEL_DOWN]).filter(|&vk| held(vk)) {
            down.insert(vk);
        }
        let previous = std::mem::replace(&mut self.down, down);
        let same_seat = self.seat.replace(seat) == Some(seat);
        if same_seat && self.layout != next {
            let continuous = |vk| key_sides(vk).into_iter().any(|side| previous.has(side) && down.has(side));
            let moved = |source| self.layout.source(source) != next.source(source);
            let axis = |i: usize, source| moved(source) && b.axes[i].iter().copied().any(continuous);
            let button = b.buttons.iter().any(|&(vk, bit)| {
                (seat == Seat::None || matches!(bit, Y | RIGHT_SHOULDER)) && continuous(vk)
                    && PAD_SOURCES.iter().position(|&mask| mask == bit).is_some_and(|i| moved(i as u8))
            });
            let other = if seat == Seat::None {
                axis(0, 9) || axis(1, 12) || (moved(6) && b.sprint.iter().copied().any(continuous))
            } else {
                axis(4, 9) || axis(5, 12) || axis(0, 9)
                    || (moved(10) && (continuous(b.horn) || (b.nitro != 0 && continuous(b.nitro))))
                    || (seat == Seat::Driver && moved(6) && continuous(b.handbrake))
                    || b.axes[1].iter().any(|&vk| continuous(vk) && moved(if is_mouse_button(vk) { 11 } else { 12 }))
            };
            if button || other {
                return self.layout;
            }
        }
        self.layout = next;
        next
    }
}

/// Attack and release for keyboard gas, scoped to one seat and trigger destination.
#[derive(Default)]
struct GasRamp {
    route: Option<(Seat, u8)>,
    level: f32,
    last: Option<Instant>,
}

impl GasRamp {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn select(&mut self, seat: Seat, destination: u8, enabled: bool) {
        let route = (enabled && matches!(destination, 9 | 12)).then_some((seat, destination));
        if self.route != route {
            self.reset();
            self.route = route;
        }
    }

    /// The trigger to send for a keyboard gas `target` (0 or 1). With `rise_ms == 0` the target
    /// passes through unchanged, as before.
    fn step(&mut self, now: Instant, target: f32, rise_ms: u16, fall_ms: u16) -> f32 {
        if rise_ms == 0 {
            self.reset();
            return target;
        }
        let dt = self.last.replace(now).map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32().min(0.1));
        let target = target.clamp(0.0, 1.0);
        if target > self.level {
            self.level = (self.level + dt * 1000.0 / f32::from(rise_ms)).min(target);
        } else if fall_ms == 0 {
            self.level = target;
        } else {
            self.level = (self.level - dt * 1000.0 / f32::from(fall_ms)).max(target);
        }
        self.level
    }
}

#[derive(Default)]
struct Mouse {
    window: usize,
    routing: HeldLayout,
    gas: GasRamp,
    triggers: AnalogTriggers,
    velocity: [f32; 2],
    stick: [f32; 2],
    /// Positional 360-degree virtual stick for Weapon Wheel (`Tab`), `Alt`
    /// (`RightStickMouse`), and locked-camera minigames (hotwiring/lockpicking):
    /// stays rock-steady at its exact angle when the mouse stops moving.
    pos_stick: [f32; 2],
    /// 0 = inactive, 1 = radial wheel, 2 = Alt right-stick, 3 = locked-camera minigame.
    pos_mode: u8,
    /// The arrow over the weapon wheel, which picks in mode 1.
    wheel_pointer: crate::wheelpointer::WheelPointer,
    last: Option<Instant>,
    last_motion: Option<Instant>,
    centered: bool,
}

fn mouse() -> MutexGuard<'static, Mouse> {
    static STATE: OnceLock<Mutex<Mouse>> = OnceLock::new();
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The cursor's displacement from the client area's centre, and the cursor
/// put back there; `None` without the focus, or with the cursor outside
/// the client area before the look has it.
fn recenter(hwnd: HWND, centered: bool) -> Option<[i32; 2]> {
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: plain Win32 queries on a window of this process.
    unsafe {
        if wm::GetClientRect(hwnd, &mut rect) == 0 || rect.right <= 0 || rect.bottom <= 0 {
            return None;
        }
        let mut top_left = POINT { x: 0, y: 0 };
        let mut bottom_right = POINT { x: rect.right, y: rect.bottom };
        if windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut top_left) == 0
            || windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut bottom_right) == 0
            || wm::GetCursorPos(&mut cursor) == 0
            || wm::GetForegroundWindow() != hwnd
        {
            return None;
        }
        // Not pulled from the title bar or outside before the look has it.
        if !centered
            && (cursor.x < top_left.x || cursor.x >= bottom_right.x || cursor.y < top_left.y || cursor.y >= bottom_right.y)
        {
            return None;
        }
        let center = POINT {
            x: top_left.x + (bottom_right.x - top_left.x) / 2,
            y: top_left.y + (bottom_right.y - top_left.y) / 2,
        };
        let delta = [cursor.x - center.x, cursor.y - center.y];
        if delta != [0, 0] && wm::SetCursorPos(center.x, center.y) == 0 {
            return None;
        }
        Some(delta)
    }
}

impl Mouse {
    fn sync_window(&mut self, window: usize, lost: bool) {
        // Focus can leave and return to the same HWND between frames.
        if lost || self.window != window {
            *self = Self { window, ..Default::default() };
        }
    }

    // F6 releases the cursor each frame, but driving continues.
    fn release_cursor(&mut self) {
        *self = Self {
            window: self.window,
            routing: std::mem::take(&mut self.routing),
            gas: std::mem::take(&mut self.gas),
            ..Default::default()
        };
    }

    fn finish_sample(&self, pad: PadState, retain_taps: bool) -> Sample {
        let mut sample = self.triggers.finish(pad, retain_taps);
        if self.gas.level > 0.0 {
            sample.gas_trigger = self.gas.route.map(|(_, destination)| destination);
        }
        sample
    }

    // Even one count on the wheel can mask both axes in with_keys.
    // Clear the held angle and filtered tail so neither returns on release.
    fn yield_to_stick(&mut self, active: bool, manual: bool) {
        if active && !manual {
            self.stick = [0.0; 2];
            self.pos_stick = [0.0; 2];
            self.velocity = [0.0; 2];
            self.last_motion = None;
        }
    }

    fn update_look(&mut self, delta: [i32; 2], now: Instant, elapsed: Duration, sensitivity: f32) {
        if delta != [0, 0] {
            self.last_motion = Some(now);
            crate::vehicle::note_mouse_motion();
        }
        if self.last_motion.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(40)) {
            self.velocity = [0.0; 2];
            self.stick = [0.0; 2];
            return;
        }
        let seconds = elapsed.as_secs_f32().max(0.001);
        let weight = 1.0 - (-seconds / 0.020).exp();
        // Velocity filtered before it is limited: clamping bursts first
        // loses motion at low frame rates.
        for (v, d) in self.velocity.iter_mut().zip([delta[0] as f32, -(delta[1] as f32)]) {
            let target = d * sensitivity * 0.008 / seconds;
            *v += weight * (target - *v);
        }
        let length = self.velocity[0].hypot(self.velocity[1]);
        if length <= 0.001 {
            self.stick = [0.0; 2];
        } else {
            // Small movements past the controller's dead zone, direction kept.
            let gain = (0.24 + 0.76 * length.min(1.0)) / length;
            self.stick = self.velocity.map(|v| v * gain);
        }
    }

    /// Positional 360-degree virtual thumbstick: integrates mouse counts inside the
    /// unit circle and holds exact angle & deflection steady when the mouse stops.
    fn update_positional_stick(&mut self, delta: [i32; 2], sensitivity: f32) {
        let scale = sensitivity * 0.06;
        let mut x = self.pos_stick[0] + (delta[0] as f32) * scale;
        let mut y = self.pos_stick[1] - (delta[1] as f32) * scale;
        let r = x.hypot(y);
        if r > 1.0 {
            x /= r;
            y /= r;
        }
        self.pos_stick = [x, y];
        self.stick = [x, y];
    }
}

fn normalize_unit_circle(x: f32, y: f32) -> (f32, f32) {
    let len = x.hypot(y);
    if len > 1.0 { (x / len, y / len) } else { (x, y) }
}

const LT: u32 = 1 << 14;
const RT: u32 = 1 << 15;

// Source order in the title's 0x3000..0x300f controller inputs.
const PAD_SOURCES: [u32; 16] = [
    UP, RIGHT, DOWN, LEFT, Y, B, A, X, LEFT_SHOULDER, LT, LEFT_STICK,
    RIGHT_SHOULDER, RT, RIGHT_STICK, VIEW, MENU,
];

#[derive(Clone, Copy, Default)]
struct GameplayControls {
    layout: PadLayout,
    shoulder_bound: bool,
    aircraft_native_yaw: bool,
    blocked_triggers: [bool; 2],
    sprint_tap_release: bool,
}

// Read from the original mask, so swaps and cycles cannot cascade.
fn route_bits(layout: PadLayout, pressed: u32) -> u32 {
    if pressed == 0 || layout == PadLayout::default() {
        return pressed;
    }
    let mut routed = 0;
    for (source, bit) in PAD_SOURCES.into_iter().enumerate() {
        if pressed & bit != 0 {
            routed |= PAD_SOURCES[usize::from(layout.source(source as u8))];
        }
    }
    routed
}

impl GameplayControls {
    fn route(self, buttons: u32, left_trigger: f32, right_trigger: f32) -> (u32, f32, f32) {
        let pressed = buttons
            | if left_trigger > 0.0 { LT } else { 0 }
            | if right_trigger > 0.0 { RT } else { 0 };
        let routed = route_bits(self.layout, pressed);
        (
            routed & !(LT | RT),
            f32::from(u8::from(routed & LT != 0)),
            f32::from(u8::from(routed & RT != 0)),
        )
    }
}

/// Evaluates the virtual gamepad state for the current seat, UI mode, and held keys.
#[allow(clippy::too_many_arguments)]
fn eval_pad_at(
    b: &Bindings,
    held: impl Fn(u8) -> bool,
    keys: Keys,
    seat: Seat,
    cinematic: bool,
    radial_wheel: bool,
    ui: UiMode,
    ui_pad: PadState,
    sprint_buttons: u32,
    mouse_stick: [f32; 2],
    gameplay_controls: GameplayControls,
    ramp: &mut GasRamp,
    now: Instant,
) -> PadState {
    let in_world = ui == UiMode::None;
    // Flight axes and gear remain available during Quick Navigation. Only
    // yaw and the Space override yield to the overlay.
    let flying = in_world && seat.is_aircraft();
    let regular = b.flight_layout(seat, true);
    // Holding D-Pad Down opens the title's Quick Navigation / Camera overlay
    // (`CINEMATIC [Esc]`, `MARKERS [Tab][Q]`, `CAMERA 1/2/3 [Space]`); yield
    // Space handbrake and aircraft yaw/shoot overrides so overlay buttons work
    // natively in cars and aircraft while keeping W/S/A/D driving intact.
    let quick_nav_held = in_world
        && b.buttons
            .iter()
            .any(|&(vk, bit)| bit == DOWN && {
                let key = if flying { regular.remaining(vk) } else { vk };
                key != 0 && held(key)
            });
    let flight = b.flight_layout(seat, radial_wheel || quick_nav_held);
    let flight_key = |vk| if flying { flight.remaining(vk) } else { vk };
    let driving = in_world && matches!(seat, Seat::Driver | Seat::BoatDriver);
    // The wheel shows literal button caps. Give it Space, Shift and Ctrl
    // while keeping steering, throttle and brake available.
    let driving_buttons = driving && !radial_wheel;
    // The title uses a sustained stick click, even with NativeActions off.
    // Give the overlay its normal keys and keep the other modifier side free.
    let nitro = if driving_buttons && !quick_nav_held { b.nitro } else { 0 };
    let boosting = nitro != 0 && held(nitro);
    let held = |vk| {
        let key = if boosting { without_reserved(vk, nitro) } else { vk };
        key != 0 && held(key)
    };
    let other_held = |vk| held(flight_key(vk));
    let driving_shortcuts = driving_buttons && !cinematic && !quick_nav_held;
    ramp.select(seat, gameplay_controls.layout.source(12), driving_shortcuts && b.vehicle.gas_rise_ms != 0);
    let horn_active = driving_shortcuts && b.horn != 0;
    let handbrake_active = driving_shortcuts && seat == Seat::Driver && b.handbrake != 0;
    let piloting = flying && !quick_nav_held;
    let [yaw_left_vk, yaw_right_vk] = if piloting { flight.yaw } else { [0; 2] };
    let shoot_fallback_vk = if piloting {
        if flight.fire != 0 { flight.fire } else { flight.fire_fallback }
    } else {
        0
    };
    // While aiming on foot with `NativeActions = 1`, suppress the `SwitchShoulder` key
    // (default `X`) from pressing Xbox pad buttons (e.g. `X = Space, X`) so it only fires
    // native `INPUT_SWITCH_SHOULDER` without jumping/rolling/reloading.
    let aiming_on_foot = in_world
        && seat == Seat::None
        && !radial_wheel
        && !quick_nav_held
        && b.axes[0].iter().copied().any(&held);
    let suppress_shoulder_vk = if aiming_on_foot
        && b.native_actions.enabled
        && gameplay_controls.shoulder_bound
    {
        b.native_actions.switch_shoulder
    } else {
        0
    };

    // A direct binding on the auto-sprint key would fill every gap between
    // taps. Keep independent A keys, including the other modifier side.
    let button_held = |vk, bit| {
        if bit == A && gameplay_controls.sprint_tap_release {
            return key_sides(vk).into_iter().any(|side| {
                held(side) && !b.sprint.iter().any(|&key| key_sides(key).contains(&side))
            });
        }
        other_held(vk)
    };
    let mut buttons = b
        .buttons
        .iter()
        .filter(|&&(vk, bit)| {
            !(driving_buttons && lean_key(vk))
                && !(horn_active && vk == b.horn)
                && !(handbrake_active && vk == b.handbrake)
                && !(yaw_left_vk != 0 && vk == yaw_left_vk)
                && !(yaw_right_vk != 0 && vk == yaw_right_vk)
                && !(shoot_fallback_vk != 0 && vk == shoot_fallback_vk)
                && !(suppress_shoulder_vk != 0 && vk == suppress_shoulder_vk)
                && button_held(vk, bit)
        })
        .fold(0, |v, &(_, bit)| v | bit);

    // Only purpose-specific vehicle actions follow the active layout. An
    // additional manual LS (e.g. nitro on Num2) remains a literal pad click.
    let mut vehicle_actions = 0;
    let driving_key = |vk| {
        (horn_active && vk == b.horn) || (handbrake_active && vk == b.handbrake) || (boosting && vk == nitro)
    };
    if boosting || (horn_active && held(b.horn)) {
        vehicle_actions |= LEFT_STICK;
    }
    if handbrake_active && held(b.handbrake) {
        vehicle_actions |= A;
    }
    // Keep yaw reserved above. Only skip the synthetic X/B, never the
    // player's own explicit phone buttons or a drone's stock controls.
    if !gameplay_controls.aircraft_native_yaw || seat != Seat::AircraftPilot {
        if yaw_left_vk != 0 && held(yaw_left_vk) {
            buttons |= X;
        }
        if yaw_right_vk != 0 && held(yaw_right_vk) {
            buttons |= B;
        }
    }
    // Replace keyboard fire once after combining the keys. Controller
    // and UI buttons are still independent at this point.
    if piloting && flight.fire != 0 {
        buttons &= !RIGHT_SHOULDER;
    }
    if shoot_fallback_vk != 0 && other_held(shoot_fallback_vk) {
        buttons |= RIGHT_SHOULDER;
    }
    let axis_any = |vks: &[u8], skip_vk: &[u8]| -> f32 {
        u8::from(vks.iter().copied().any(|vk| !skip_vk.contains(&vk) && other_held(vk))) as f32
    };
    let yaw_skip = [yaw_left_vk, yaw_right_vk];
    let trigger = |i: usize| {
        if gameplay_controls.blocked_triggers[i] {
            0.0
        } else {
            axis_any(&b.axes[i], if piloting { &yaw_skip } else { &[] })
        }
    };
    let lt_base = trigger(0);
    let rt_base = trigger(1);
    let axis = |vks: &[u8]| f32::from(u8::from(vks.iter().copied().any(&held)));
    let roll_override = flying && !flight.roll[0].is_empty();
    let move_left = if roll_override { axis(&flight.roll[0]) } else { axis_any(&b.axes[2], &[]) };
    let move_right = if roll_override { axis(&flight.roll[1]) } else { axis_any(&b.axes[3], &[]) };
    let move_down = axis(&b.axes[4]);
    let move_up = axis(&b.axes[5]);
    let look_left = axis_any(&b.axes[6], &[]);
    let look_right = axis_any(&b.axes[7], &[]);
    let look_down = axis_any(&b.axes[8], &[]);
    let look_up = axis_any(&b.axes[9], &[]);

    // A synthesized A sprint follows the active layout. The optional L3 modes
    // explicitly request a controller stick click and are kept as configured.
    let mut left_trigger = lt_base;
    let mut right_trigger = rt_base;
    if in_world && seat == Seat::None && !radial_wheel && !quick_nav_held {
        (buttons, left_trigger, right_trigger) =
            gameplay_controls.route(buttons | (sprint_buttons & A), lt_base, rt_base);
        buttons |= sprint_buttons & !A;
    } else {
        buttons |= sprint_buttons;
    }
    let mut left_y = move_up - move_down;

    if flying {
        if !flight.pitch[0].is_empty() {
            right_trigger = right_trigger.max(move_up);
            left_trigger = left_trigger.max(move_down);
            left_y = axis(&flight.pitch[0]) - axis(&flight.pitch[1]);
        }
        if flight.gear != 0 && held(flight.gear) {
            buttons |= LEFT_STICK;
        }
    }

    if driving {
        // W / S are gas / brake, Shift / Ctrl lean (left stick Y).
        // Speed prompts and radial categories read literal LT/RT. Keep W/S
        // available without sending a mouse click as vehicle fire.
        if cinematic || radial_wheel {
            buttons |= vehicle_actions;
            left_trigger = left_trigger.max(move_down);
            right_trigger = right_trigger.max(move_up);
        } else {
            let aim = b.native_actions.vehicle_aim;
            let vehicle_held = |vk| !driving_key(vk) && held(vk);
            let brake = b.axes[0].iter().copied().any(|vk| {
                !is_mouse_button(vk) && !(b.native_actions.enabled && vk == aim) && vehicle_held(vk)
            });
            let gas = b.axes[1].iter().copied().any(|vk| !is_mouse_button(vk) && vehicle_held(vk));
            let firing = b.axes[1].iter().copied().any(|vk| is_mouse_button(vk) && vehicle_held(vk));
            if firing {
                vehicle_actions |= RIGHT_SHOULDER;
            }
            // Keep explicit pad keys during Quick Navigation.
            if driving_shortcuts {
                vehicle_actions |= buttons & (Y | RIGHT_SHOULDER);
                buttons &= !(Y | RIGHT_SHOULDER);
            }
            // Split keyboard gas before routing collapses inputs into a digital mask.
            // Mouse fire, other actions sharing a trigger and literal UI input stay independent.
            let mut digital = f32::from(u8::from(gas)).max(move_up);
            let mut pressure = 0.0;
            if ramp.route.is_some() {
                let mouse = |vk| is_mouse_button(vk) || matches!(vk, WHEEL_UP | WHEEL_DOWN);
                let mouse_gas = b.axes[5].iter().copied().any(|vk| mouse(vk) && held(vk))
                    || b.axes[1].iter().copied().any(|vk| matches!(vk, WHEEL_UP | WHEEL_DOWN) && vehicle_held(vk));
                // A simultaneous mouse press must not interrupt a held keyboard ramp.
                let keyboard = if mouse_gas {
                    b.axes[5].iter().copied().any(|vk| !mouse(vk) && held(vk))
                        || b.axes[1].iter().copied().any(|vk| !mouse(vk) && vehicle_held(vk))
                } else {
                    digital > 0.0
                };
                pressure = ramp.step(
                    now, f32::from(u8::from(keyboard)), b.vehicle.gas_rise_ms, b.vehicle.gas_fall_ms,
                );
                digital = f32::from(u8::from(mouse_gas));
            }
            let (mapped, mut lt, mut rt) = gameplay_controls.route(
                vehicle_actions,
                f32::from(u8::from(brake)).max(move_down),
                digital,
            );
            match ramp.route {
                Some((_, 9)) => lt = lt.max(pressure),
                Some((_, 12)) => rt = rt.max(pressure),
                _ => {}
            }
            buttons |= mapped;
            left_trigger = lt;
            right_trigger = rt;
        }
        // A side-specific horn or handbrake consumes just that side. A
        // generic Shift/Ctrl binding consumes both physical keys.
        let lean_held = |generic, left, right| {
            driving_buttons && !driving_key(generic)
                && [left, right].into_iter().any(|vk| !driving_key(vk) && key_held(keys, vk))
        };
        let lean_fwd = u8::from(lean_held(0x10, 0xA0, 0xA1)) as f32;
        let lean_back = u8::from(lean_held(0x11, 0xA2, 0xA3)) as f32;
        let lean = lean_fwd - lean_back;
        // In Cinematic / scripted vehicle cameras, let W/S also drive left_y when
        // Shift/Ctrl are not held so scripted vehicle minigames keep W/S on Left Stick.
        left_y = if cinematic && lean == 0.0 {
            move_up - move_down
        } else {
            lean
        };
    }

    // UI input and explicit physical chords bypass gameplay remapping.
    buttons |= ui_pad.buttons;
    left_trigger = left_trigger.max(ui_pad.left_trigger);
    right_trigger = right_trigger.max(ui_pad.right_trigger);
    if in_world && b.focus.iter().copied().any(other_held) {
        buttons |= LEFT_STICK | RIGHT_STICK;
    }
    let (left_x, left_y) = normalize_unit_circle(move_right - move_left, left_y);
    let (look_x, look_y) = normalize_unit_circle(look_right - look_left, look_up - look_down);
    PadState {
        buttons,
        left_trigger,
        right_trigger,
        left_x,
        left_y,
        // Keyboard look keys override the mouse while held; normalized to unit circle.
        right_x: if look_x != 0.0 || look_y != 0.0 { look_x } else { mouse_stick[0] },
        right_y: if look_x != 0.0 || look_y != 0.0 { look_y } else { mouse_stick[1] },
    }
}

fn positional_mode(wheel: bool, manual: bool, locked: bool, radio: bool) -> u8 {
    if wheel && !radio {
        1
    } else if manual {
        2
    } else if locked && !radio {
        3
    } else {
        0
    }
}

fn manual_stick_held(b: &Bindings, unlocked: bool, held: impl Fn(u8) -> bool) -> bool {
    !unlocked && b.right_stick_mouse != 0 && held(b.right_stick_mouse) && !held(0x0D) && !held(0x09)
}

fn control_seat(actual: Seat, keyboard_driving: bool, force_foot: bool, context: StickContext) -> Seat {
    if keyboard_driving && !force_foot && context != StickContext::Minigame {
        actual
    } else {
        Seat::None
    }
}

#[derive(Default)]
pub(super) struct Sample {
    pub pad: PadState,
    /// Every press counts, not only the last.
    pub retain_taps: bool,
    pub(super) gas_trigger: Option<u8>,
    /// Physical pilot remap is active, with the weapon wheel open or closed.
    pub(super) aircraft_wheel: Option<bool>,
}

impl Sample {
    pub(super) fn merge(self, physical: PadState) -> PadState {
        let mut merged = crate::pad::with_keys(physical, &self.pad);
        // Only ramped gas shares pressure with the controller. Scripted and
        // manual light holds still need their exact keyboard pressure.
        match self.gas_trigger {
            Some(9) => merged.left_trigger = merged.left_trigger.max(physical.left_trigger),
            Some(12) => merged.right_trigger = merged.right_trigger.max(physical.right_trigger),
            _ => {}
        }
        merged
    }
}

/// The pad mouse and keyboard make in this frame; `None` while off. `keys` is
/// what the frame is given, `physical` the mouse's buttons down now (a bit per
/// virtual key), `window` the title's, `None` while it is not in front or a
/// panel of ours has the input, `lost` whether it lost the focus meanwhile.
/// The game's right stick can reclaim both axes unless RightStickMouse is held.
pub(super) fn sample(
    window: Option<HWND>, lost: bool, mut keys: Keys, physical: u32, right_stick_active: bool,
) -> Option<Sample> {
    let b = load_bindings()?;
    let b = b.as_ref();
    let mut m = mouse();
    let Some(hwnd) = window else {
        crate::mouselook::set_captured(std::ptr::null_mut(), false);
        crate::mouselook::set_right_stick_override(false);
        crate::mouselook::set_stick_routed(false);
        crate::menumouse::cancel();
        m.wheel_pointer.close(std::ptr::null_mut());
        *m = Mouse::default();
        *wheel() = Wheel::default();
        crate::native_actions::clear_wheel();
        return Some(Sample::default());
    };
    m.sync_window(hwnd as usize, lost);
    // On the title's menus and map the mouse is theirs (`menumouse`): its
    // buttons and wheel are not the bindings'. Back in the world, a button
    // still held from a menu's click does nothing until let go.
    let ui = crate::mouselook::ui_mode();
    let was_ui = UI_WAS_ON.swap(ui != UiMode::None, Relaxed);
    if ui != UiMode::None && !was_ui {
        keys::forget(keys::MOUSE);
        *wheel() = Wheel::default();
        crate::native_actions::clear_wheel();
    } else if ui == UiMode::None && was_ui {
        SWALLOWED.store(physical, Relaxed);
        keys::forget(keys::MOUSE);
        keys = keys.without(keys::MOUSE);
    }
    // A focus click let go where the window missed its button-up.
    FOCUS_CLICK.fetch_and(physical, Relaxed);
    SWALLOWED.fetch_and(physical, Relaxed);
    let swallowed = ignored_buttons() & physical;
    let ui_pad = crate::menumouse::pad(ui, physical);
    let now = Instant::now();
    static START: OnceLock<Instant> = OnceLock::new();
    let ms = now.duration_since(*START.get_or_init(|| now)).as_millis() as u64;
    let wheel_key = wheel().poll(ms);
    let held = |vk: u8| match vk {
        _ if ui != UiMode::None && (is_mouse_button(vk) || vk == WHEEL_UP || vk == WHEEL_DOWN) => false,
        WHEEL_UP | WHEEL_DOWN => wheel_key == Some(vk),
        _ if is_mouse_button(vk) => swallowed & (1 << vk) == 0 && keys.has(vk),
        _ => key_held(keys, vk),
    };

    // Hold `RightStickMouse` (default Alt) under `NativeAim = 1` to temporarily
    // pause 1:1 camera look and steer the 360-degree Right Stick with the mouse
    // (carjacking, lockpicking, fishing; ignores Alt+Enter / Alt+Tab).
    let unlocked = USER_UNLOCKED.load(Relaxed);
    let rs_mouse_held = ui == UiMode::None && manual_stick_held(b, unlocked, held);

    // The title's look takes the mouse 1:1 in the world; on its menus (or when
    // unlocked with F6) the cursor is free. On the weapon wheel (`Tab`) the arrow
    // shows and picks (`wheelpointer`). While holding `RightStickMouse` (`Alt`),
    // or during a locked-camera minigame
    // (hotwiring / lockpicking / fishing), the mouse drives a positional 360°
    // virtual right stick that holds its exact angle steady when you stop moving.
    let in_world = ui == UiMode::None && crate::mouselook::menu_or_paused().is_none();
    let native_eligible = crate::mouselook::installed() && in_world && !unlocked;
    crate::mouselook::set_captured(hwnd, native_eligible);
    let radial_wheel = crate::mouselook::radial_wheel_active();
    let rs_mouse = native_eligible && rs_mouse_held;
    crate::mouselook::set_right_stick_override(rs_mouse);
    let true_cinematic = crate::vehicle::is_true_cinematic_camera_active();
    let actual_seat = if in_world { crate::vehicle::seat() } else { Seat::None };
    let context = crate::native_actions::right_stick_context(|| actual_seat);
    let aiming = b.axes[0].iter().copied().any(&held);
    let camera_locked = in_world && !unlocked && !radial_wheel
        && (context == StickContext::Minigame
            || (actual_seat == Seat::None && !aiming && !true_cinematic
                && (context == StickContext::Inferred
                    || (context == StickContext::Idle && native_eligible
                        && crate::mouselook::camera_locked_for_minigame()))));
    let pos_mode = positional_mode(
        radial_wheel && (native_eligible || (!crate::mouselook::installed() && !unlocked && ui == UiMode::None)),
        rs_mouse || (!crate::mouselook::installed() && !unlocked && rs_mouse_held),
        camera_locked,
        context == StickContext::Radio,
    );
    let positional_stick = pos_mode != 0;
    crate::mouselook::set_stick_routed(native_eligible && positional_stick);
    let native = native_eligible && !positional_stick;
    let elapsed = m.last.map_or(Duration::from_millis(8), |last| now.duration_since(last));
    if pos_mode != 1 {
        m.wheel_pointer.close(hwnd);
    }
    if native {
        m.velocity = [0.0; 2];
        m.stick = [0.0; 2];
        m.pos_stick = [0.0; 2];
        m.pos_mode = 0;
        m.centered = false;
        m.last = Some(now);
    } else if pos_mode == 1 {
        // The arrow shows over the wheel and picks the box it is at.
        let _ = crate::mouselook::take_stick_delta();
        let keys = crate::pad::last_input() == Some(crate::pad::LastInput::KeyboardMouse);
        m.pos_mode = pos_mode;
        m.pos_stick = m.wheel_pointer.poll(hwnd, keys, right_stick_active);
        m.stick = m.pos_stick;
        m.centered = false;
        m.last = Some(now);
    } else if positional_stick {
        if m.pos_mode != pos_mode {
            m.pos_stick = [0.0; 2];
            m.stick = [0.0; 2];
            m.pos_mode = pos_mode;
            if crate::mouselook::installed() {
                let _ = crate::mouselook::take_stick_delta();
            }
        }
        let delta = if crate::mouselook::installed() {
            crate::mouselook::take_stick_delta()
        } else if elapsed >= Duration::from_millis(8) {
            let displacement = recenter(hwnd, m.centered);
            let d = if m.centered { displacement.unwrap_or_default() } else { [0, 0] };
            m.centered = displacement.is_some();
            m.last = Some(now);
            d
        } else {
            [0, 0]
        };
        m.update_positional_stick(delta, b.sensitivity);
    } else if unlocked || (crate::mouselook::installed() && !crate::mouselook::captured()) {
        // A menu or F6 unlock: the cursor is the title's and the player's, not the look's.
        m.release_cursor();
    } else if elapsed >= Duration::from_millis(8) {
        m.pos_stick = [0.0; 2];
        m.pos_mode = 0;
        let displacement = recenter(hwnd, m.centered);
        let delta = if m.centered { displacement.unwrap_or_default() } else { [0, 0] };
        m.centered = displacement.is_some();
        m.update_look(delta, now, elapsed, b.sensitivity);
        m.last = Some(now);
    }

    // A stalled camera or an unknown stick mapping cannot establish that
    // driving ended. Only a known minigame or an explicit override takes WASD.
    let any_cinematic = crate::vehicle::is_cinematic_camera_active();
    let minigame_override = rs_mouse_held || context == StickContext::Minigame;
    let seat = control_seat(
        actual_seat, crate::vehicle::keyboard_driving(), force_on_foot_mode() || rs_mouse_held, context,
    );
    let driving = matches!(seat, Seat::Driver | Seat::BoatDriver);
    let cinematic = driving && any_cinematic;
    let (sprint_buttons, sprint_tap_release) =
        lock_sprint().sample(b, held, ui == UiMode::None && !driving && !seat.is_aircraft(), now);

    let quick_nav = b.buttons.iter().any(|&(vk, bit)| bit == DOWN && vk != 0 && held(vk));
    let gameplay = in_world && !radial_wheel && !quick_nav
        && (actual_seat == Seat::None || rs_mouse_held) && crate::vehicle::in_world();
    let foot_gameplay = gameplay && actual_seat == Seat::None;
    let triggers = if foot_gameplay { crate::native_actions::trigger_context() } else { TriggerContext::Idle };
    let mode = TriggerMode::select(
        gameplay && !unlocked && context != StickContext::Radio,
        actual_seat,
        triggers,
        rs_mouse_held,
    );
    m.triggers.step(now, mode, [aiming, b.axes[1].iter().copied().any(&held)], mode.trim(b, held));
    // Both workouts and drills expect literal LT/RT even on a remapped layout.
    let on_foot = foot_gameplay && !any_cinematic && !minigame_override && !mode.paired();
    let mut gameplay_controls = GameplayControls::default();
    gameplay_controls.aircraft_native_yaw = seat == Seat::AircraftPilot && b.native_actions.enabled
        && crate::native_actions::aircraft_yaw_bound()
        && b.flight_layout(seat, radial_wheel || quick_nav).native_yaw(b, held) != [0; 2];
    // Menus, quick navigation, F5 and physical pads retain their own icons.
    let route_driving = in_world && driving && !radial_wheel && !quick_nav && !any_cinematic;
    let selected = if (on_foot && b.auto_pad_layout) || route_driving {
        let detected = crate::native_actions::pad_layout(seat);
        let next = if on_foot { on_foot_layout(b, detected) } else { detected };
        m.routing.select(b, seat, next, keys, held)
    } else {
        m.routing = HeldLayout::default();
        PadLayout::default()
    };
    let caps = if on_foot {
        gameplay_controls.layout = selected;
        gameplay_controls.shoulder_bound = crate::native_actions::shoulder_bound();
        gameplay_controls.sprint_tap_release = sprint_tap_release && !unlocked && !positional_stick;
        foot_caps(selected)
    } else if route_driving {
        gameplay_controls.layout = selected;
        driving_caps(b, seat, gameplay_controls.layout)
    } else if in_world && seat.is_aircraft() && !quick_nav && !radial_wheel {
        b.flight_for(seat).caps
    } else {
        larp_game::prompts::KeyCapLayout::default()
    };
    caps.show();
    if gameplay && !mode.paired() {
        gameplay_controls.blocked_triggers = m.triggers.held_over;
    }
    let walk_held = b.walk != 0 && held(b.walk);
    m.yield_to_stick(right_stick_active, rs_mouse_held);
    let mut pad = eval_pad_at(
        b,
        held,
        keys,
        seat,
        cinematic,
        radial_wheel,
        ui,
        ui_pad,
        sprint_buttons,
        m.stick,
        gameplay_controls,
        &mut m.gas,
        now,
    );
    walk_stick(&mut pad, b, foot_gameplay, context, rs_mouse_held, walk_held);
    let mut sample = m.finish_sample(pad, on_foot && !unlocked);
    // Physical flight works independently of the keyboard driving preference.
    // A missing hook or yaw direction leaves the entire controller alone.
    if b.native_actions.aircraft_bumper_yaw && b.native_actions.enabled && actual_seat == Seat::AircraftPilot
        && !quick_nav && !any_cinematic && (radial_wheel || context != StickContext::Minigame)
        && crate::native_actions::aircraft_yaw_bound()
    {
        sample.aircraft_wheel = Some(radial_wheel);
    }
    Some(sample)
}

/// Slow walk: while `Walk` is held in on-foot gameplay, push the left stick
/// only part way (`WalkScale`). Vehicles, aircraft, menus, minigames, the
/// radio and the mouse right-stick hold keep the full stick.
fn walk_stick(
    pad: &mut PadState, b: &Bindings, foot_gameplay: bool, context: StickContext, rs_mouse_held: bool,
    walk_held: bool,
) {
    if walk_held
        && foot_gameplay
        && !rs_mouse_held
        && !matches!(context, StickContext::Minigame | StickContext::Radio)
    {
        pad.left_x *= b.walk_scale;
        pad.left_y *= b.walk_scale;
    }
}

/// A frame has Shift, Ctrl and Alt by side only (`0xA0`..=`0xA5`).
/// Each generic modifier (`0x10`..=`0x12`) matches either physical key.
fn key_sides(vk: u8) -> [u8; 2] {
    match vk {
        0x10 => [0xA0, 0xA1],
        0x11 => [0xA2, 0xA3],
        0x12 => [0xA4, 0xA5],
        _ => [vk, vk],
    }
}

pub(crate) fn key_held(keys: Keys, vk: u8) -> bool {
    key_sides(vk).into_iter().any(|side| keys.has(side))
}

/// A sprint click starts this long after the player starts moving (the
/// stick already pushed when the game sees it in), and holds this long.
const SPRINT_DELAY: Duration = Duration::from_millis(60);
const SPRINT_CLICK: Duration = Duration::from_millis(120);
/// `tap`: A pressed this long, then let go this long, over and over.
const SPRINT_TAP_ON: Duration = Duration::from_millis(70);
const SPRINT_TAP_OFF: Duration = Duration::from_millis(90);

/// How the optional dedicated `Sprint` key behaves while moving (`SprintMode` in bindings.ini).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SprintMode {
    /// A tapped over and over while moving (GTA Standard layout full sprint).
    #[default]
    TapA,
    /// A held while moving (GTA Standard layout jog / Hold-to-Sprint).
    HoldA,
    /// Left stick clicked once as the player starts moving (Standard FPS preset; crouches on default layout).
    Click,
    /// Left stick held in while moving (Standard FPS preset).
    HoldLs,
}

impl SprintMode {
    pub const ALL: [Self; 4] = [Self::TapA, Self::HoldA, Self::Click, Self::HoldLs];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::HoldLs => "hold",
            Self::TapA => "tap",
            Self::HoldA => "holda",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "click" => Self::Click,
            "hold" | "holdls" => Self::HoldLs,
            "tap" | "tapa" => Self::TapA,
            "holda" => Self::HoldA,
            _ => return None,
        })
    }
}

/// Sprint as the pad does it, while the player moves with a sprint key held
/// (never standing still, where the stick's click is another action).
#[derive(Default)]
struct Sprint {
    /// Since when sprint has been wanted.
    since: Option<Instant>,
}

impl Sprint {
    /// A zero mask can mean either no sprint or the release between two taps.
    fn sample(&mut self, b: &Bindings, held: impl Fn(u8) -> bool, enabled: bool, now: Instant) -> (u32, bool) {
        let wanted = enabled
            && b.sprint.iter().copied().any(&held)
            && b.axes[2..6].iter().any(|vks| vks.iter().copied().any(&held));
        let buttons = self.step(wanted, now, b.sprint_mode);
        (buttons, wanted && b.sprint_mode == SprintMode::TapA && buttons == 0)
    }

    /// The pad buttons sprint presses now.
    fn step(&mut self, wanted: bool, now: Instant, mode: SprintMode) -> u32 {
        if !wanted {
            self.since = None;
            return 0;
        }
        let since = *self.since.get_or_insert(now);
        let t = now.duration_since(since);
        match mode {
            SprintMode::Click => {
                if t >= SPRINT_DELAY && t < SPRINT_DELAY + SPRINT_CLICK {
                    LEFT_STICK
                } else {
                    0
                }
            }
            SprintMode::HoldLs => LEFT_STICK,
            SprintMode::HoldA => A,
            SprintMode::TapA => {
                let period = (SPRINT_TAP_ON + SPRINT_TAP_OFF).as_micros();
                if t.as_micros() % period < SPRINT_TAP_ON.as_micros() { A } else { 0 }
            }
        }
    }
}

fn lock_sprint() -> MutexGuard<'static, Sprint> {
    static SPRINT: OnceLock<Mutex<Sprint>> = OnceLock::new();
    SPRINT.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The mouse was the menus' in the last frame.
static UI_WAS_ON: AtomicBool = AtomicBool::new(false);
/// Mouse buttons held since a menu let the mouse go: ignored until let go.
static SWALLOWED: AtomicU32 = AtomicU32::new(0);
/// Mask the activating button before focus changes. A frame can see it down
/// before the window receives its button-down.
static ACTIVATING: AtomicU32 = AtomicU32::new(0);
/// The buttons whose press brought the window to the front, a bit per
/// virtual key: ignored until their button-up message.
static FOCUS_CLICK: AtomicU32 = AtomicU32::new(0);

/// The mouse buttons the bindings ignore now, a bit per virtual key.
fn ignored_buttons() -> u32 {
    SWALLOWED.load(Relaxed) | ACTIVATING.load(Acquire) | FOCUS_CLICK.load(Relaxed)
}

/// Whether this message belongs to a click that only brought the window to
/// the front: neither the title's menus (where a click is A) nor the
/// bindings see it, so tabbing back in with the mouse presses nothing. The
/// window still gets the message. Only a click in the client area counts
/// (`WM_MOUSEACTIVATE`'s hit test): one on the frame of a framed window
/// goes to the frame, and the next click inside is a click.
fn focus_click(message: u32, wparam: usize, lparam: isize) -> bool {
    match message {
        wm::WM_MOUSEACTIVATE => {
            let down = ((lparam >> 16) & 0xffff) as u32;
            let mask = if (lparam & 0xffff) as u32 != wm::HTCLIENT {
                0
            } else if matches!(down, wm::WM_XBUTTONDOWN | wm::WM_XBUTTONDBLCLK) {
                // Only the subsequent button message tells us which X button.
                (1 << 5) | (1 << 6)
            } else if let Some((vk, true)) = button_message(down, 0) {
                1 << vk
            } else {
                0
            };
            ACTIVATING.store(mask, Release);
            false
        }
        wm::WM_KILLFOCUS => {
            ACTIVATING.store(0, Relaxed);
            FOCUS_CLICK.store(0, Relaxed);
            false
        }
        _ => match button_message(message, wparam) {
            Some((vk, true)) => {
                let activating = ACTIVATING.load(Relaxed) & (1 << vk) != 0;
                if activating {
                    FOCUS_CLICK.fetch_or(1 << vk, Relaxed);
                }
                ACTIVATING.store(0, Release);
                activating
            }
            Some((vk, false)) => {
                ACTIVATING.fetch_and(!(1 << vk), Relaxed);
                FOCUS_CLICK.fetch_and(!(1 << vk), Relaxed) & (1 << vk) != 0
            }
            _ => false,
        },
    }
}

/// The window's messages: mouse buttons and the wheel noted, and the cursor
/// hidden over the client area while the look holds it. Every message but a
/// hidden cursor's goes on to the window.
pub(crate) fn window_message(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> Option<isize> {
    if message == wm::WM_KILLFOCUS || (message == wm::WM_ACTIVATEAPP && wparam == 0) {
        crate::menumouse::cancel();
    }
    if !enabled() {
        return None;
    }
    if focus_click(message, wparam, lparam) {
        return None;
    }
    // Capture Mouse1..Mouse5 clicks while a panel is listening for a rebind.
    if REBIND_CAPTURING.load(Acquire) && rebind_button(message, wparam, &SWALLOWED, &REBIND_MOUSE_VK) {
        return Some(0);
    }
    crate::mouselook::window_message(hwnd, message, lparam);
    if !crate::held_out()
        && (message == wm::WM_MOUSEWHEEL || matches!(button_message(message, wparam), Some((_, true))))
    {
        crate::pad::note_input(crate::pad::LastInput::KeyboardMouse);
    }
    // The title's menus and map: the cursor shows and is theirs.
    let ui = crate::mouselook::ui_mode();
    if ui != UiMode::None {
        match message {
            wm::WM_SETCURSOR if (lparam & 0xFFFF) as u32 == wm::HTCLIENT => {
                // SAFETY: plain Win32 calls on the window's thread; a system cursor.
                unsafe { wm::SetCursor(wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_ARROW)) };
                return Some(1);
            }
            _ => {
                crate::menumouse::window_message(ui, hwnd, message, wparam, lparam);
            }
        }
        return None;
    }
    match message {
        wm::WM_KEYDOWN => {
            let is_repeat = (lparam & (1 << 30)) != 0;
            if !is_repeat && !crate::held_out() {
                match wparam {
                    0x74 /* VK_F5 */ => {
                        let next = !FORCE_ON_FOOT_MODE.fetch_xor(true, std::sync::atomic::Ordering::SeqCst);
                        tracing::info!(active = next, "mouse and keyboard: force on-foot mode toggled (F5)");
                    }
                    0x75 /* VK_F6 */ => {
                        let unlocked = !USER_UNLOCKED.fetch_xor(true, std::sync::atomic::Ordering::SeqCst);
                        if unlocked {
                            crate::mouselook::set_captured(hwnd, false);
                            // Show the arrow immediately without waiting for the next WM_SETCURSOR.
                            // SAFETY: plain Win32 call on the window's thread; a system cursor.
                            unsafe { wm::SetCursor(wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_ARROW)) };
                        }
                        tracing::info!(unlocked, "mouse and keyboard: cursor lock toggled (F6)");
                    }
                    0x77 /* VK_F8 */ if crate::vehicle::auto_center_hook_active() && !crate::vehicle::fastermp_takes_f8() => {
                        match edit_vehicle_auto_center(AutoCenterMode::cycled) {
                            Ok(_) => tracing::info!(
                                mode = vehicle_auto_center_mode().as_str(),
                                "vehicle controls: camera auto-center cycled (F8)"
                            ),
                            Err(error) => tracing::warn!(
                                %error,
                                "mouse and keyboard: could not save VehicleAutoCenter"
                            ),
                        }
                    }
                    0xDB | 0xDD if crate::mouselook::captured() => {
                        let factor = if wparam == 0xDB { 1.0 / 1.15 } else { 1.15 };
                        match step_aim_sensitivity(factor) {
                            Ok(_) => tracing::info!(aim_sensitivity = aim_sensitivity(), "mouse and keyboard: AimSensitivity adjusted"),
                            Err(error) => tracing::warn!(%error, "mouse and keyboard: could not save AimSensitivity"),
                        }
                    }
                    _ => {}
                }
            }
        }
        wm::WM_MOUSEWHEEL => {
            wheel_scroll(hwnd, i32::from((wparam >> 16) as u16 as i16));
        }
        wm::WM_KILLFOCUS => {
            crate::mouselook::clear_motion();
            crate::native_actions::clear_wheel();
        }
        wm::WM_SETCURSOR if (lparam & 0xFFFF) as u32 == wm::HTCLIENT && crate::wheelpointer::shown() => {
            // SAFETY: a plain Win32 call on the window's thread; a system cursor.
            unsafe { wm::SetCursor(wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_ARROW)) };
            return Some(1);
        }
        wm::WM_SETCURSOR if (lparam & 0xFFFF) as u32 == wm::HTCLIENT && hides_cursor() => {
            // SAFETY: a plain Win32 call on the window's thread.
            unsafe { wm::SetCursor(std::ptr::null_mut()) };
            return Some(1);
        }
        _ => note_button(message, wparam),
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn old_single_key_lists_keep_the_rest_of_the_map_active() {
        let file = "Headlights = H, J\nHandbrake = Space, Tab\nA = Enter, Shift\nMoveUp = W\nFocus = Z, X";
        for live in [false, true] {
            let b = parse_bindings(file, live).unwrap();
            assert_eq!(b.native_actions.headlights, b'H');
            assert_eq!(b.handbrake, 0x20);
            assert_eq!(b.focus, [b'Z', b'X']);
            assert_eq!(b.buttons.len(), 2);
            assert_eq!(b.axes[5], [b'W']);
            assert!(parse_bindings("Headlights = H, ", live).is_err());
            assert!(parse_bindings("Headlights = H, invalid", live).is_err());
        }
        assert_eq!(parse("Handbrake = none").unwrap().handbrake, 0);
    }

    #[test]
    fn a_line_that_is_not_understood_does_not_take_the_others_along() {
        let file = "MoveUp = W\nHorn = Qx\nA = Enter, Foo, Shift\nSensitivity = 0,2\nwhatever\nLS = C # comment\nInvertY = 1\n";
        for live in [false, true] {
            let (b, wrong) = understood(file, live).unwrap();
            assert_eq!(wrong, ["line 2: Horn = Qx", "line 3: A = Enter, Foo, Shift", "line 4: Sensitivity = 0,2", "line 5: whatever"]);
            // What is wrong is as if nothing had been said; the keys of a list count one by one.
            assert_eq!((b.horn, b.sensitivity, b.aim.invert_y), (b'N', 0.045, true));
            assert_eq!(b.buttons, [(13, A), (16, A), (b'C', LEFT_STICK)]);
            assert_eq!(b.axes[5], [b'W']);
        }
        // Somebody edits it: what was wrong before may stay so, on whatever line it stands now.
        let known = understood(file, true).unwrap().1;
        let of = |text: &str| understood(text, true).and_then(|new| allowed(new, &known)).map(|(_, wrong)| wrong.len());
        assert_eq!(of(&format!("# mine\n{file}")), Ok(4));
        assert_eq!(of(&file.replace("Horn = Qx", "Horn = Q")), Ok(3));
        assert_eq!(of(&file.replace("LS = C ", "LS = Cc ")), Err("line 6: LS = Cc".into()));
    }

    #[test]
    fn a_file_is_read_however_it_was_written_down() {
        let folder = std::env::temp_dir().join(format!("hustler-bindings-{}", std::process::id()));
        let path = folder.join("bindings.ini");
        save_first(&path, "MoveUp = W\n").unwrap();
        // One that is there stays as it is.
        assert_eq!(save_first(&path, "over it").unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(text_of(&path).unwrap(), "MoveUp = W\n");
        let says = "# für mich\nMoveUp = Z\n";
        let wide = |of: fn(u16) -> [u8; 2]| "\u{FEFF}".encode_utf16().chain(says.encode_utf16()).flat_map(of).collect::<Vec<u8>>();
        let old = says.chars().map(|c| c as u8).collect::<Vec<u8>>();
        for bytes in [says.as_bytes().to_vec(), wide(u16::to_le_bytes), wide(u16::to_be_bytes), old] {
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(text_of(&path).unwrap(), says);
        }
        // What is there goes beside it, each under a name of its own; one that says nothing new does not.
        let backup = || keep_old(&path, &text_of(&path).unwrap()).unwrap();
        backup();
        save_atomic(&path, "MoveUp = S\n").unwrap();
        backup();
        save_atomic(&path, DEFAULT_BINDINGS_INI).unwrap();
        backup();
        let mut names: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["bindings.ini", "bindings.ini.old", "bindings.ini.old2"]);
        assert_eq!([".old", ".old2"].map(|n| text_of(&folder.join(format!("bindings.ini{n}"))).unwrap()), [says, "MoveUp = S\n"]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn settings_only_recovers_at_startup_but_never_replaces_a_live_map() {
        for file in ["", "# comment", "OtherMod = 1", "\u{feff}NativeAim = 0"] {
            let b = parse(file).unwrap();
            assert_eq!(b.axes[5], [b'W']);
            assert!(b.buttons.iter().any(|&(k, _)| k == 13));
            assert!(parse_bindings(file, true).is_err());
        }
        assert!(!parse("NativeAim = 0").unwrap().aim.native);
        assert!(!parse("Enabled = 0").unwrap().enabled);
        for file in ["A = none", "Focus = off", "Headlights = H"] {
            assert!(parse(file).unwrap().buttons.is_empty());
        }
    }

    #[test]
    fn auto_pad_layout_is_a_live_setting_not_an_action_binding() {
        assert!(parse(DEFAULT_BINDINGS_INI).unwrap().auto_pad_layout);
        let b = parse("auto_pad_layout = off").unwrap();
        assert!(!b.auto_pad_layout);
        assert_eq!(b.axes[5], [b'W']);
        assert!(parse_bindings("AutoPadLayout = 0", true).is_err());
        assert!(parse_bindings("A = Space\nAutoPadLayout = maybe", true).is_err());
        let text = "A = Space\nAutoPadLayout = 0\nAUTO_PAD_LAYOUT = Yes # restore";
        assert!(parse_bindings(text, true).unwrap().auto_pad_layout);
    }

    #[test]
    fn legacy_pitch_edit_keeps_on_foot_actions_and_prompts() {
        let this = concat!(module_path!(), "::legacy_pitch_edit_keeps_on_foot_actions_and_prompts");
        let Some(path) = alone_with_bindings(this, false) else { return };
        let old = DEFAULT_BINDINGS_INI.replace("AutoPadLayout = 1\n", "").replace("Mouse5", "MB5");
        assert!(parse(&old).unwrap().auto_pad_layout);
        save_atomic(&path, &old).unwrap();
        set_binding("AircraftPitchForward", Some(0x68)).unwrap();

        let b = load_bindings().unwrap();
        assert_eq!(b.flight.pitch[0], [0x68]);
        let standard = PadLayout::with_routes(&[(6, 10), (10, 5), (7, 6), (5, 7)]);
        let layout = on_foot_layout(&b, standard);
        for (vk, expected) in [(0xa0, LEFT_STICK), (0x20, A)] {
            let keys = ks(&[vk]);
            let pad = eval_pad(
                &b, |vk| key_held(keys, vk), keys, Seat::None, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls { layout, ..Default::default() },
            );
            assert_eq!(pad.buttons, expected);
        }
        assert_eq!(foot_caps(layout).foot_label(10), Some(6));
        assert_eq!(foot_caps(layout).foot_label(6), Some(7));
        assert!(parse(&text_of(&path).unwrap()).unwrap().auto_pad_layout);
    }

    #[test]
    fn restoring_last_custom_key_keeps_literal_routing_from_disk() {
        let this = concat!(module_path!(), "::restoring_last_custom_key_keeps_literal_routing_from_disk");
        let Some(path) = alone_with_bindings(this, false) else { return };
        // The external edit is newer than the live cache. Use its mode.
        assert!(auto_pad_layout_enabled());
        let old = DEFAULT_BINDINGS_INI.replace("AutoPadLayout = 1\n", "").replace("Horn = N", "Horn = M");
        save_atomic(&path, &old).unwrap();
        set_binding("Horn", Some(b'N')).unwrap();
        assert_eq!(load_bindings().unwrap().horn, b'N');
        assert!(!auto_pad_layout_enabled());
        assert!(!parse(&text_of(&path).unwrap()).unwrap().auto_pad_layout);

        for (setting, auto) in [("", false), ("auto_pad_layout = 1 # keep\r\n", true)] {
            save_atomic(&path, &format!("{setting}MoveUp = W\r\n")).unwrap();
            set_binding("MoveUp", Some(b'Z')).unwrap();
            assert_eq!(auto_pad_layout_enabled(), auto);
            assert_eq!(text_of(&path).unwrap(), format!("{setting}MoveUp = Z\r\n"));
        }
        let invalid = "MoveUp = bogus\n";
        save_atomic(&path, invalid).unwrap();
        assert!(set_binding("MoveUp", Some(b'W')).is_err());
        assert_eq!(text_of(&path).unwrap(), invalid);
        assert_eq!(load_bindings().unwrap().axes[5], [b'Z']);
    }

    #[test]
    fn legacy_auto_layout_compares_keys_after_backfill_and_respects_explicit_choices() {
        let legacy = DEFAULT_BINDINGS_INI.lines()
            .filter(|line| !["AutoPadLayout", "Horn", "AircraftPitch", "AircraftGear"]
                .iter().any(|name| line.starts_with(name)))
            .collect::<Vec<_>>().join("\n");
        let stock = legacy.replace("Shift, Enter", "0x10, Return").replace("Ctrl", "Control")
            .replace("MoveUp = W", "MoveUp = 0x57").replace("0.135", "0.2");
        assert!(parse(&stock).unwrap().auto_pad_layout);
        assert!(!parse(&format!("{stock}\nAutoPadLayout = 0")).unwrap().auto_pad_layout);
        for custom in [
            legacy.replace("B = R, Backspace", "B = C, Backspace"),
            legacy.replace("LS = Ctrl", "LS = none"),
            legacy.replace("MoveUp = W", "MoveUp = Z"),
            legacy.replace("SwitchShoulder = X", "SwitchShoulder = Z"),
            "A = Space\nB = Ctrl\nLS = Shift\nX = R".to_owned(),
        ] {
            assert!(!parse(&custom).unwrap().auto_pad_layout, "{custom}");
            assert!(!parse(&format!("{custom}\nAutoPadLayout = 0")).unwrap().auto_pad_layout);
            assert!(parse(&format!("{custom}\nauto_pad_layout = 1")).unwrap().auto_pad_layout);
        }
    }

    #[test]
    fn only_stable_valid_external_edits_can_replace_bindings() {
        let mut watch = BindingWatch::default();
        let original = "MoveUp = W\n";
        let edited = "MoveUp = Z\n";
        assert_eq!(watch.observe(1, Some(original.into())), None);
        assert_eq!(watch.observe(1, Some(edited.into())), None);
        assert_eq!(watch.observe(1, None), None);
        assert_eq!(watch.observe(1, Some(edited.into())), None);
        assert_eq!(watch.observe(1, Some(edited.into())), Some(edited));
        assert_eq!(watch.observe(1, Some(edited.into())), None);
        assert_eq!(watch.observe(2, Some(edited.into())), None);
        assert_eq!(watch.observe(2, Some(edited.into())), Some(edited));
        for invalid in ["", "# saving", "Unknown = X", "MoveUp = bogus", "AimSensitivity = NaN", "Enabled = 0"] {
            assert!(parse_bindings(invalid, true).is_err(), "{invalid}");
        }
        let recovered = parse_bindings("Unknown = X\nMoveUp = Z\nAimSensitivity = 0.0012\n", true).unwrap();
        assert_eq!(recovered.axes[5], vec![b'Z']);
        assert_eq!(recovered.aim.sensitivity, Some(0.0012));
    }

    /// Has `test` run alone with a `bindings.ini` of its own that is not there yet: its path there, and nothing anywhere else.
    pub(crate) fn alone_with_bindings(test: &str, watched: bool) -> Option<PathBuf> {
        let (_, name) = test.rsplit_once("::").unwrap();
        let ini = std::env::temp_dir().join(format!("hustler-{name}-{}.ini", std::process::id()));
        let mut variables: Vec<(&str, &dyn AsRef<std::ffi::OsStr>)> = vec![
            ("LARP_MNK", &"1"),
            ("LARP_MNK_BINDINGS", &ini),
            ("VODKA_NATIVE_CONTROLLER_ONLY", &"0"),
            ("VODKA_NATIVE_SHARED_BINDINGS", &"0"),
        ];
        if !watched {
            variables.push((UNWATCHED, &"1"));
        }
        if crate::alone(test, &variables) {
            let ini = PathBuf::from(std::env::var_os("LARP_MNK_BINDINGS").unwrap());
            assert!(ini.starts_with(std::env::temp_dir()));
            assert_eq!(bindings_path().as_ref(), Some(&ini));
            return Some(ini);
        }
        std::fs::remove_file(ini).unwrap();
        None
    }

    #[test]
    fn every_binding_resets_to_its_displayed_keys_without_resetting_other_rows() {
        let this = concat!(module_path!(), "::every_binding_resets_to_its_displayed_keys_without_resetting_other_rows");
        let Some(path) = alone_with_bindings(this, false) else { return };
        set_panel_key(0);
        set_first_person_key(0);
        set_invert_y(true).unwrap();
        for meta in CONTROLS {
            let default = if meta.default_text == "none" { "(unbound)" } else { meta.default_text };
            set_binding(meta.key, Some(b'Z')).unwrap();
            assert_eq!(format_binding(meta.key), "Z", "editing {}", meta.key);
            reset_binding(meta).unwrap();
            assert_eq!(format_binding(meta.key), default, "resetting {}", meta.key);
            let reloaded = parse(&text_of(&path).unwrap()).unwrap();
            assert!(reloaded.aim.invert_y, "resetting {} changed invert Y", meta.key);
        }
    }

    #[test]
    fn pinned_prompts_survive_reset_with_the_latest_saved_style() {
        let this = concat!(module_path!(), "::pinned_prompts_survive_reset_with_the_latest_saved_style");
        let ini = std::env::temp_dir().join(format!("hustler-prompt-{}.ini", std::process::id()));
        if !crate::alone(this, &[
            ("LARP_MNK", &"1"), ("LARP_PROMPTS", &" OFF "), ("LARP_MNK_BINDINGS", &ini),
            ("VODKA_NATIVE_CONTROLLER_ONLY", &"0"), (UNWATCHED, &"1"),
        ]) {
            return;
        }
        let path = PathBuf::from(std::env::var_os("LARP_MNK_BINDINGS").unwrap());
        assert!(path.starts_with(std::env::temp_dir()));
        let first = "MoveUp = Z
Prompts = keys
Horn = Qx
";
        save_first(&path, first).unwrap();
        assert_eq!(started_with().unwrap().0, PromptMode::Keys);
        assert_eq!(PromptMode::from_env(), Some(PromptMode::Xbox));
        assert!(!crate::pad_look_playstation());
        assert!(set_prompt_mode(PromptMode::Auto).is_err());
        assert_eq!(text_of(&path).unwrap(), first);
        assert_eq!(format_binding("MoveUp"), "Z");
        assert_eq!(trouble().len(), 1);
        reset_defaults().unwrap();
        assert_eq!(prompt_mode(), PromptMode::Keys);
        assert_eq!(format_binding("MoveUp"), "W");
        assert!(trouble().is_empty());
        assert_eq!(text_of(&path.with_extension("ini.old")).unwrap(), first);
        std::fs::remove_file(path.with_extension("ini.old")).unwrap();

        let action = CONTROLS.iter().find(|m| m.key == "A").unwrap();
        set_binding(action.key, Some(b'Z')).unwrap();
        assert_eq!(format_binding(action.key), "Z");
        reset_binding(action).unwrap();
        assert_eq!(format_binding(action.key), action.default_text);
        set_binding("MoveUp", Some(b'Z')).unwrap();
        let latest = upsert_ini_key(&text_of(&path).unwrap(), "Prompts", &[], "playstation");
        for partial in ["Prompts = playst", "MoveUp = W\nPrompts = playst"] {
            save_atomic(&path, partial).unwrap();
            assert!(reset_defaults().is_err());
            assert_eq!(text_of(&path).unwrap(), partial);
            assert_eq!(prompt_mode(), PromptMode::Keys);
            assert_eq!(format_binding("MoveUp"), "Z");
            assert!(!path.with_extension("ini.old").exists());
        }
        save_atomic(&path, &latest).unwrap();
        reset_defaults().unwrap();
        assert_eq!(format_binding("MoveUp"), "W");
        assert_eq!(prompt_mode(), PromptMode::PlayStation);
        assert_eq!(parse(&text_of(&path).unwrap()).unwrap().prompts, PromptMode::PlayStation);
        assert_eq!(started_with().unwrap().0, PromptMode::Keys);
        assert_eq!(text_of(&path.with_extension("ini.old")).unwrap(), latest);
        std::fs::remove_file(path.with_extension("ini.old")).unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn live_shortcuts_keep_the_file_and_refresh_flight_keys() {
        let this = concat!(module_path!(), "::live_shortcuts_keep_the_file_and_refresh_flight_keys");
        let Some(path) = alone_with_bindings(this, false) else { return };
        set_panel_key(0);
        set_first_person_key(0);
        set_binding("AircraftPitchForward", Some(0x78)).unwrap();
        set_binding("AircraftPitchBack", Some(0x62)).unwrap();
        set_binding("Horn", Some(0x76)).unwrap();
        assert!(check_shortcut(0x78).is_err() && check_shortcut(0x76).is_err());
        assert!(check_shortcut(0).is_ok());
        let before = std::fs::read(&path).unwrap();
        let pitch = || load_bindings().unwrap().flight.pitch[0].clone();
        assert_eq!(pitch(), [0x78]);
        set_panel_key(0x78);
        assert!(pitch().is_empty());
        assert!(set_binding("Horn", Some(0x78)).is_err());
        assert!(format_binding("AircraftPitchForward").contains("shortcut"));
        set_panel_key(0x74);
        assert!(keys::shortcut(0x74) && !keys::shortcut(0x78));
        set_panel_key(0x70);
        assert!(!keys::shortcut(0x74));
        assert_eq!(pitch(), [0x78]);
        assert!(set_binding("Horn", Some(0x70)).is_err());
        set_menu_key(0x71);
        assert!(keys::shortcut(0x71) && !keys::shortcut(0x79));
        assert!(set_binding("Horn", Some(0x71)).is_err());
        set_menu_key(0x79);
        assert!(!keys::shortcut(0x71) && keys::shortcut(0x79));
        assert_eq!(std::fs::read(path).unwrap(), before);
    }

    /// Nobody can read the player's file when the game starts: it is played with the usual keys, nothing is written to it, and it counts as soon as it
    /// can be read. Then one of its lines is wrong: the others count, and can be changed.
    #[test]
    fn a_file_out_of_reach_is_not_written_over() {
        use std::os::windows::fs::OpenOptionsExt as _;
        const MINE: &str = "MoveUp = Z\nHorn = Qx\nLS = C\n";
        let this = concat!(module_path!(), "::a_file_out_of_reach_is_not_written_over");
        let ini = std::env::temp_dir().join(format!("hustler-reach-{}.ini", std::process::id()));
        if !crate::alone(this, &[("LARP_MNK", &"1"), ("LARP_MNK_BINDINGS", &ini)]) {
            for file in [ini.clone(), ini.with_extension("ini.old")] {
                std::fs::remove_file(file).unwrap();
            }
            return;
        }
        let ini = PathBuf::from(std::env::var_os("LARP_MNK_BINDINGS").unwrap());
        assert!(ini.starts_with(std::env::temp_dir()));
        std::fs::write(&ini, MINE).unwrap();
        let held = std::fs::File::options().read(true).share_mode(0).open(&ini).unwrap();
        let forward = || load_bindings().unwrap().axes[5].clone();
        assert!(enabled());
        assert_eq!((forward(), trouble().len()), (vec![b'W'], 1));
        assert!(set_invert_y(true).is_err() && reset_defaults().is_err());
        drop(held);
        let start = Instant::now();
        while forward() != [b'Z'] {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), MINE);
        assert_eq!(trouble(), ["bindings.ini, line 2: Horn = Qx: not understood, and left out."]);
        set_binding("LS", Some(b'V')).unwrap();
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), MINE.replace("LS = C", "LS = V"));
        assert!(step_aim_sensitivity(1.15).is_ok() && trouble().len() == 1);
        set_binding("Horn", Some(b'Q')).unwrap();
        assert_eq!((trouble().len(), load_bindings().unwrap().horn), (0, b'Q'));
        let mine = std::fs::read_to_string(&ini).unwrap();
        // The program's own keys are for nothing else, and what was there stays.
        for vk in 0x74..=0x79 {
            let why = set_binding("Horn", Some(vk)).unwrap_err();
            assert!(why.starts_with(&vk_name(vk)) && why.contains("shortcut"), "{why}");
        }
        assert_eq!((load_bindings().unwrap().horn, std::fs::read_to_string(&ini).unwrap()), (b'Q', mine.clone()));
        for vk in [0x73, 0x7A] {
            set_binding("Horn", Some(vk)).unwrap();
            assert_eq!(load_bindings().unwrap().horn, vk);
        }
        let mine = std::fs::read_to_string(&ini).unwrap();
        reset_defaults().unwrap();
        assert_eq!((forward(), std::fs::read_to_string(ini.with_extension("ini.old")).unwrap()), (vec![b'W'], mine));
    }

    #[test]
    fn shared_bindings_recover_without_recreating_the_desktop_file() {
        let this = concat!(module_path!(), "::shared_bindings_recover_without_recreating_the_desktop_file");
        let ini = std::env::temp_dir().join(format!("hustler-shared-{}.ini", std::process::id()));
        if !crate::alone(this, &[
            ("LARP_MNK", &"1"), ("LARP_MNK_BINDINGS", &ini), ("VODKA_NATIVE_SHARED_BINDINGS", &"1"),
        ]) {
            return;
        }
        let path = PathBuf::from(std::env::var_os("LARP_MNK_BINDINGS").unwrap());
        assert!(path.starts_with(std::env::temp_dir()));
        assert_eq!(bindings_path().as_ref(), Some(&path));
        assert!(set_binding("MoveUp", Some(b'Q')).is_err());
        assert!(!path.exists());
        let original = "MoveUp = Z\nA = Enter, Mouse4\n";
        std::fs::File::create_new(&path).unwrap().write_all(original.as_bytes()).unwrap();
        let start = Instant::now();
        while format_binding("MoveUp") != "Z" {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(50));
        }
        let pad = |vks: &[u8]| flight_pad(&load_bindings().unwrap(), vks, Seat::None, UiMode::None);
        assert_eq!((pad(b"Z").left_y, pad(b"W").left_y), (1.0, 0.0));
        assert_eq!((pad(&[13]).buttons, pad(&[5]).buttons), (A, A));
        assert_eq!(text_of(&path).unwrap(), original);
        let sibling = path.with_extension("ini.new");
        std::fs::File::create_new(&sibling).unwrap().write_all(b"other file").unwrap();
        assert_eq!(set_binding("MoveUp", Some(b'P')).unwrap(), path);
        assert_eq!(text_of(&sibling).unwrap(), "other file");
        std::fs::remove_file(sibling).unwrap();
        assert_eq!((pad(b"P").left_y, pad(b"Z").left_y), (1.0, 0.0));
        let edited = text_of(&path).unwrap();
        assert!(edited.contains("MoveUp = P"));
        reset_defaults().unwrap();
        let backup = path.with_extension("ini.old");
        assert_eq!(text_of(&backup).unwrap(), edited);
        std::fs::remove_file(backup).unwrap();
        // Simulate an external edit and then deletion after the read in change().
        assert!(change(|_, _, _| {
            std::fs::write(&path, original).unwrap();
            Ok("MoveUp = Q\n".into())
        }).is_err());
        assert_eq!(text_of(&path).unwrap(), original);
        let staged = staging_path(&path);
        assert!(!staged.exists());
        std::fs::File::create_new(&staged).unwrap().write_all(b"untouched").unwrap();
        assert!(set_binding("MoveUp", Some(b'Q')).is_err());
        assert_eq!(text_of(&staged).unwrap(), "untouched");
        std::fs::remove_file(&staged).unwrap();
        assert!(change(|_, _, _| {
            std::fs::remove_file(&path).unwrap();
            Ok("MoveUp = Q\n".into())
        }).is_err());
        assert!(!path.exists() && !staged.exists());
        assert!(set_binding("MoveUp", Some(b'Q')).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn watch_external_saves() {
        let Some(path) = alone_with_bindings(concat!(module_path!(), "::watch_external_saves"), true) else { return };
        save_atomic(&path, "MoveUp = W\n").unwrap();
        let forward = || load_bindings().unwrap().axes[5].clone();
        assert_eq!(forward(), vec![b'W']);
        std::fs::write(&path, "MoveUp = bogus\n").unwrap();
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(forward(), vec![b'W']);
        let initial = crate::mouselook::sensitivity();
        assert!(set_aim_sensitivity(0.0014).is_err());
        assert_eq!(crate::mouselook::sensitivity(), initial);
        save_atomic(&path, "MoveUp = Z\nAimSensitivity = 0.0012\nAutoPadLayout = 0\n").unwrap();
        let start = Instant::now();
        while forward() != vec![b'Z'] {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(aim_sensitivity(), 0.0012);
        assert_eq!(crate::mouselook::sensitivity(), 0.0012);
        // A live F10 rebind must preserve the layout choice on disk and in the poll cache.
        assert!(!auto_pad_layout_enabled());
        set_binding("A", Some(0x20)).unwrap();
        assert!(!auto_pad_layout_enabled());
        assert!(std::fs::read_to_string(&path).unwrap().contains("AutoPadLayout = 0"));
        // Merge the latest external edit and collapse aliases into a single assignment.
        save_atomic(&path, "MoveUp = S\nauto_pad_layout = 0\nAutoPadLayout = off\n").unwrap();
        set_auto_pad_layout(true).unwrap();
        assert!(auto_pad_layout_enabled());
        assert_eq!(forward(), vec![b'S']);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "MoveUp = S\nAutoPadLayout = 1\n");
        set_auto_pad_layout(false).unwrap();
        assert!(!auto_pad_layout_enabled());
        std::fs::write(&path, "MoveUp = S\n").unwrap();
        set_aim_sensitivity(0.0014).unwrap();
        assert_eq!(forward(), vec![b'S']);
        assert!(!auto_pad_layout_enabled(), "legacy custom keys stay literal after a sensitivity edit");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("MoveUp = S"));
        assert!(!saved.contains("AutoPadLayout"));
        // Block the atomic save and check that neither the live hook nor the
        // thread-local cache sees the failed edit.
        let temp = staging_path(&path);
        std::fs::create_dir(&temp).unwrap();
        assert!(set_auto_pad_layout(true).is_err());
        assert!(!auto_pad_layout_enabled());
        let result = set_aim_sensitivity(0.002);
        let step = step_aim_sensitivity(1.15);
        std::fs::remove_dir(temp).unwrap();
        assert!(result.is_err());
        assert!(step.is_err());
        assert_eq!(aim_sensitivity(), 0.0014);
        assert_eq!(crate::mouselook::sensitivity(), 0.0014);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
    }

    fn ks(vks: &[u8]) -> Keys {
        vks.iter().copied().collect()
    }

    #[test]
    fn bracket_steps_round_trip_at_low_sensitivity() {
        // The live store and sensitivity are process-wide. Use a fresh store
        // and a private bindings.ini for the actual hotkey/save/reload path.
        let this = concat!(module_path!(), "::bracket_steps_round_trip_at_low_sensitivity");
        if let Some(ini) = alone_with_bindings(this, false) {
            let check = |expected: f32| {
                assert_eq!(aim_sensitivity(), expected);
                assert_eq!(crate::mouselook::sensitivity(), expected);
                let text = std::fs::read_to_string(&ini).unwrap();
                assert_eq!(parse(&text).unwrap().aim.sensitivity, Some(expected));
                assert!(text.contains("MoveUp = S"));
                assert_eq!(load_bindings().unwrap().axes[5], [b'S']);
            };
            set_aim_sensitivity(0.0014).unwrap();
            // The editor saved a new value and a binding before the watcher ran.
            save_atomic(&ini, "MoveUp = S\nMouseSensitivity = 0.0001\n").unwrap();
            assert_eq!(aim_sensitivity(), 0.0014);
            let mut expected = 0.0001f32;
            for factor in [1.15, 1.0 / 1.15] {
                expected *= factor;
                assert_eq!(step_aim_sensitivity(factor).unwrap(), ini);
                check(expected);
            }
            for (limit, factor) in [(0.00005, 1.0 / 1.15), (0.05, 1.15)] {
                set_aim_sensitivity(limit).unwrap();
                step_aim_sensitivity(factor).unwrap();
                check(limit);
            }

            // An editor removed the setting before the watcher ran. Use the
            // same default as the live reload, not the previous camera value.
            save_atomic(&ini, "MoveUp = S\n").unwrap();
            step_aim_sensitivity(1.15).unwrap();
            check(DEFAULT_AIM_SENSITIVITY * 1.15);

            // An incomplete save must not be repaired by replacing the bad key.
            set_aim_sensitivity(0.0014).unwrap();
            let revision = CONFIG_REV.load(Acquire);
            for invalid in ["MoveUp = Z\nAimSensitivity = NaN\n", "AimSensitivity = 0.002\n"] {
                save_atomic(&ini, invalid).unwrap();
                assert!(step_aim_sensitivity(1.15).is_err());
                assert_eq!(std::fs::read_to_string(&ini).unwrap(), invalid);
                assert_eq!(CONFIG_REV.load(Acquire), revision);
                assert_eq!(aim_sensitivity(), 0.0014);
                assert_eq!(crate::mouselook::sensitivity(), 0.0014);
            }
        }
    }

    fn stock_bindings() -> Bindings {
        parse(
            "NativeAim = 1\n\
             MoveUp = W\nMoveDown = S\nMoveLeft = A\nMoveRight = D\n\
             Sprint = none\nSprintMode = tap\n\
             RT = Mouse1\nLT = Mouse2\n\
             A = Shift, Enter\nB = R, Backspace\nX = Space, X\nY = F\n\
             LB = Tab\nRB = Q\nLS = Ctrl\nRS = C, Mouse3\n\
             DpadDown = Down\nDpadRight = E, Right\n\
             Focus = CapsLock, Mouse4\n",
        )
        .expect("stock bindings parse")
    }

    #[test]
    fn right_stick_reclaims_a_held_mouse_angle() {
        let mut mouse = Mouse::default();
        mouse.update_positional_stick([1, -1], 0.135);
        let angle = mouse.stick;
        assert!(angle.iter().all(|v| *v != 0.0));

        let drift = PadState { right_x: -0.25, right_y: 0.25, left_x: 1.0, buttons: RIGHT_STICK, ..PadState::REST };
        mouse.yield_to_stick(drift.right_stick_active(), false);
        assert_eq!(mouse.stick, angle);
        for (x, y) in [(-1.0, 0.1), (0.02, 0.251)] {
            let pad = PadState { right_x: x, right_y: y, ..drift };
            mouse.yield_to_stick(pad.right_stick_active(), true);
            assert_eq!(mouse.stick, angle);
            mouse.yield_to_stick(pad.right_stick_active(), false);
            let keys = PadState { right_x: mouse.stick[0], right_y: mouse.stick[1], ..PadState::REST };
            assert_eq!(mouse.finish_sample(keys, false).merge(pad), pad);
            mouse.update_positional_stick([0, 0], 0.135);
            assert_eq!(mouse.stick, [0.0; 2]);
            mouse.update_positional_stick([1, -1], 0.135);
            assert_eq!(mouse.stick, angle);
        }
    }

    #[test]
    fn right_stick_clears_filtered_look_without_blocking_fresh_motion() {
        let now = Instant::now();
        let tick = Duration::from_millis(8);
        let mut mouse = Mouse::default();
        mouse.update_look([2, 1], now, tick, 0.135);
        let angle = mouse.stick;
        assert_ne!(angle, [0.0; 2]);
        mouse.yield_to_stick(true, false);
        assert_eq!(mouse.stick, [0.0; 2]);
        mouse.update_look([0, 0], now + tick, tick, 0.135);
        assert_eq!(mouse.stick, [0.0; 2]);
        mouse.update_look([2, 1], now + tick * 2, tick, 0.135);
        assert_eq!(mouse.stick, angle);
    }

    #[test]
    fn radio_skips_automatic_stick_routes_but_keeps_manual_control() {
        for wheel in [false, true] {
            assert_eq!(positional_mode(wheel, false, true, true), 0);
            assert_eq!(positional_mode(wheel, true, false, true), 2);
        }
        assert_eq!(positional_mode(true, false, false, false), 1);
        assert_eq!(positional_mode(false, false, true, false), 3);
    }

    #[test]
    fn scripted_triggers_ramp_independently_and_limit_hitches() {
        let mut analog = AnalogTriggers::default();
        let at = Instant::now();
        let mut step = |ms, held| {
            analog.step(at + Duration::from_millis(ms), TriggerMode::Scripted, held, [None; 2]);
            analog.level
        };
        assert_eq!(step(0, [true, true]), [0.0; 2]);
        let [lt, rt] = step(100, [true, true]);
        assert!((lt - 0.08).abs() < 1e-6 && lt == rt);
        let [lt, rt] = step(1100, [true, false]);
        assert!((lt - 0.16).abs() < 1e-6 && (rt - 0.02).abs() < 1e-6);
        for n in 12..25 {
            step(n * 100, [true, false]);
        }
        assert_eq!(step(2500, [true, false]), [1.0, 0.0]);
    }

    fn trigger_sample(
        mouse: &mut Mouse,
        b: &Bindings,
        now: Instant,
        scripted: bool,
        vks: &[u8],
    ) -> [f32; 2] {
        let pad = pressure_sample(mouse, b, now, Seat::None, scripted, true, vks).pad;
        [pad.left_trigger, pad.right_trigger]
    }

    fn pressure_sample(
        mouse: &mut Mouse,
        b: &Bindings,
        now: Instant,
        actual_seat: Seat,
        paired: bool,
        available: bool,
        vks: &[u8],
    ) -> Sample {
        let context = if paired { TriggerContext::Drill } else { TriggerContext::Idle };
        sample_triggers(mouse, b, now, actual_seat, context, available, vks)
    }

    fn sample_triggers(
        mouse: &mut Mouse,
        b: &Bindings,
        now: Instant,
        actual_seat: Seat,
        context: TriggerContext,
        available: bool,
        vks: &[u8],
    ) -> Sample {
        let keys = ks(vks);
        let held = |vk| key_held(keys, vk);
        let manual = manual_stick_held(b, false, held);
        let seat = control_seat(actual_seat, true, manual, StickContext::Idle);
        let mode = TriggerMode::select(available, actual_seat, context, manual);
        let down = [0, 1].map(|i| b.axes[i].iter().copied().any(&held));
        mouse.triggers.step(now, mode, down, mode.trim(b, held));
        let mut controls = GameplayControls::default();
        if !mode.paired() {
            controls.blocked_triggers = mouse.triggers.held_over;
        }
        let pad = eval_pad(
            b, held, keys, seat, false, false, UiMode::None, PadState::default(), 0, [0.0; 2], controls,
        );
        // Exercise the final retention guard even if the caller would enable it.
        mouse.triggers.finish(pad, true)
    }

    #[test]
    fn workout_clicks_press_and_release_independently_without_a_ramp_or_retained_taps() {
        let b = parse(DEFAULT_BINDINGS_INI).unwrap();
        let mut mouse = Mouse::default();
        let at = Instant::now();
        let mut press = |ms, keys: &[u8]| {
            let sample = sample_triggers(
                &mut mouse, &b, at + Duration::from_millis(ms), Seat::None, TriggerContext::Digital, true, keys,
            );
            assert!(!sample.retain_taps);
            [sample.pad.left_trigger, sample.pad.right_trigger]
        };
        assert_eq!(press(0, &[1]), [0.0, 1.0]);
        assert_eq!(press(1, &[1, 2]), [1.0; 2]);
        assert_eq!(press(2, &[2]), [1.0, 0.0]);
        assert_eq!(press(3, &[1]), [0.0, 1.0]);
        assert_eq!(press(4, &[]), [0.0; 2]);
        assert_eq!(press(5, b"UO"), [0.5; 2]);
        assert_eq!(press(105, &[b'U', b'O', b'8', 1]), [0.625, 1.0]);
        assert_eq!(press(106, &[]), [0.0; 2]);
        assert_eq!(press(107, &[1]), [0.0, 1.0]);
        // Carrying a held mouse button out of a workout must not fire in the world.
        let mut world = |ms, keys: &[u8]| {
            trigger_sample(&mut mouse, &b, at + Duration::from_millis(ms), false, keys)
        };
        assert_eq!(world(108, &[1, 2]), [1.0, 0.0]);
        assert_eq!(world(109, &[]), [0.0; 2]);
        assert_eq!(world(110, &[1]), [0.0, 1.0]);
    }

    #[test]
    fn workout_pressure_resets_on_focus_loss_and_yields_to_vehicle_controls() {
        let b = stock_bindings();
        let mut mouse = Mouse::default();
        let lost = std::cell::Cell::new(false);
        let at = Instant::now();
        let mut press = |ms, seat, keys: &[u8]| {
            mouse.sync_window(1, lost.take());
            let sample = sample_triggers(
                &mut mouse, &b, at + Duration::from_millis(ms), seat, TriggerContext::Digital, true, keys,
            );
            [sample.pad.left_trigger, sample.pad.right_trigger]
        };
        assert_eq!(press(0, Seat::None, b"UO"), [0.5; 2]);
        assert_eq!(press(100, Seat::None, b"UO89"), [0.625, 0.375]);
        lost.set(true);
        assert_eq!(press(101, Seat::None, b"UO"), [0.5; 2]);
        assert_eq!(press(201, Seat::None, b"UO89"), [0.625, 0.375]);
        assert_eq!(press(202, Seat::Driver, b"UOW"), [0.0, 1.0]);
        assert_eq!(press(203, Seat::None, b"UO"), [0.5; 2]);
    }

    #[test]
    fn light_triggers_hold_independently_and_never_charge_behind_the_keys() {
        let mut mouse = Mouse::default();
        let b = parse(DEFAULT_BINDINGS_INI).unwrap();
        let at = Instant::now();
        let mut press = |ms, vks: &[u8]| {
            trigger_sample(&mut mouse, &b, at + Duration::from_millis(ms), true, vks)
        };
        assert_eq!(press(0, b"U"), [0.5, 0.0]);
        assert_eq!(press(8, b"UO"), [0.5; 2]);
        assert_eq!(press(60000, b"UO"), [0.5; 2]);
        assert_eq!(press(60008, b"O"), [0.0, 0.5]);
        assert_eq!(press(60016, &[]), [0.0; 2]);
        for n in 1..=20 {
            let [lt, rt] = press(60016 + n * 100, &[b'U', 2, 1]);
            assert_eq!(lt, 0.5);
            assert!((rt - (n as f32 * 0.08).min(1.0)).abs() < 1e-6);
        }
        assert_eq!(press(62116, &[1]), [0.0, 1.0]);
        assert_eq!(press(62216, b"O"), [0.0, 0.5]);
        assert_eq!(press(62316, &[]), [0.0; 2]);
    }

    #[test]
    fn trigger_trim_sustains_clamps_and_restarts_each_hold_at_half() {
        let mut mouse = Mouse::default();
        let b = parse(DEFAULT_BINDINGS_INI).unwrap();
        let at = Instant::now();
        let mut press = |ms, vks: &[u8]| {
            trigger_sample(&mut mouse, &b, at + Duration::from_millis(ms), true, vks)
        };
        assert_eq!(press(0, b"7890"), [0.0; 2]);
        assert_eq!(press(100, b"UO80"), [0.5; 2]);
        assert_eq!(press(200, b"UO89"), [0.625, 0.375]);
        assert_eq!(press(300, b"UO7890"), [0.625, 0.375]);
        assert_eq!(press(400, b"UO"), [0.625, 0.375]);
        assert_eq!(press(60000, b"UO89"), [0.75, 0.25]);
        assert_eq!(press(60100, b"O89"), [0.0, 0.125]);
        assert_eq!(press(60200, b"UO79"), [0.5, 0.0]);
        assert_eq!(press(60300, b"UO79"), [0.375, 0.0]);
        assert_eq!(press(60400, b"U70"), [0.25, 0.0]);
        assert_eq!(press(60500, b"UO70"), [0.125, 0.5]);
        for n in 1..=5 {
            assert_eq!(press(60500 + n * 100, b"UO70"), [0.0, (0.5 + n as f32 * 0.125).min(1.0)]);
        }
        assert_eq!(press(61100, b"UO"), [0.0, 1.0]);
        assert_eq!(press(61200, b"UO89"), [0.125, 0.875]);
        assert_eq!(press(61300, b"89"), [0.0; 2]);
    }

    #[test]
    fn manual_rpm_is_explicit_and_yields_to_clicks_after_driving() {
        let b = stock_bindings();
        for seat in [Seat::Driver, Seat::BoatDriver, Seat::AircraftPilot, Seat::DronePilot, Seat::Passenger] {
            let mut mouse = Mouse::default();
            let at = Instant::now();
            let mut press = |ms, vks: &[u8]| {
                // Even a stale pair signal must not automate a vehicle seat.
                let sample = pressure_sample(&mut mouse, &b, at + Duration::from_millis(ms), seat, true, true, vks);
                [sample.pad.left_trigger, sample.pad.right_trigger]
            };
            assert_eq!(press(0, b"UO80"), [0.0; 2]);
            if matches!(seat, Seat::Driver | Seat::BoatDriver) {
                assert_eq!(press(10, b"WUO"), [0.0, 1.0]);
                assert_eq!(press(20, b"SUO"), [1.0, 0.0]);
            }
            assert_eq!(press(100, &[0xA4, b'W', b'O']), [0.0, 0.5]);
            assert_eq!(press(200, &[0xA4, b'S', b'O', b'9']), [0.0, 0.375]);
            assert_eq!(press(300, &[0xA4, b'U', b'O', b'0']), [0.5, 0.5]);
            assert_eq!(press(400, &[0xA4, b'U', b'O', b'7', b'0']), [0.375, 0.625]);
            assert_eq!(press(500, &[0xA4, b'U', b'O', b'8', 1]), [0.5, 1.0]);
            assert_eq!(press(600, &[0xA4, b'U', b'O', 2]), [1.0, 0.625]);
            assert_eq!(press(700, b"UO"), [0.0; 2]);
            assert_eq!(press(800, &[0xA4, b'U']), [0.5, 0.0]);
        }
    }

    #[test]
    fn pressure_resets_between_routes_seats_and_blocked_contexts() {
        let b = stock_bindings();
        let mut mouse = Mouse::default();
        let at = Instant::now();
        let mut press = |ms, seat, paired, available| {
            let keys = &[0xA4, b'U', b'O', b'8', b'9'];
            let sample = pressure_sample(&mut mouse, &b, at + Duration::from_millis(ms), seat, paired, available, keys);
            [sample.pad.left_trigger, sample.pad.right_trigger]
        };
        assert_eq!(press(0, Seat::None, false, true), [0.5; 2]);
        assert_eq!(press(100, Seat::None, false, true), [0.625, 0.375]);
        assert_eq!(press(200, Seat::None, true, true), [0.5; 2]);
        assert_eq!(press(300, Seat::None, true, true), [0.625, 0.375]);
        assert_eq!(press(400, Seat::None, false, true), [0.5; 2]);
        assert_eq!(press(500, Seat::None, false, true), [0.625, 0.375]);
        assert_eq!(press(600, Seat::Driver, false, true), [0.5; 2]);
        assert_eq!(press(700, Seat::Driver, false, true), [0.625, 0.375]);
        assert_eq!(press(800, Seat::Passenger, false, true), [0.5; 2]);
        assert_eq!(press(900, Seat::Passenger, false, false), [0.0; 2]);
        assert_eq!(press(1000, Seat::None, true, false), [0.0; 2]);
        assert_eq!(press(1100, Seat::Passenger, false, true), [0.5; 2]);
    }

    #[test]
    fn adjusted_pressure_ends_with_its_keys_and_counts_no_presses() {
        let b = stock_bindings();
        let at = Instant::now();
        for (seat, paired) in [(Seat::None, true), (Seat::None, false), (Seat::Driver, false)] {
            let mut mouse = Mouse::default();
            let mut press = |ms, keys: &[u8]| {
                let s = pressure_sample(&mut mouse, &b, at + Duration::from_millis(ms), seat, paired, true, keys);
                assert_eq!(s.retain_taps, keys.is_empty() && !paired);
                [s.pad.left_trigger, s.pad.right_trigger]
            };
            assert_eq!(press(0, &[0xA4, b'U', b'O']), [0.5; 2]);
            assert_eq!(press(100, &[0xA4, b'U', b'O', b'8', b'0']), [0.625; 2]);
            assert_eq!(press(200, &[]), [0.0; 2]);
        }
    }

    #[test]
    fn light_triggers_leave_no_press_on_exit_or_focus_reset() {
        let mut mouse = Mouse::default();
        let b = stock_bindings();
        let at = Instant::now();
        assert_eq!(trigger_sample(&mut mouse, &b, at, true, &[b'U', b'O', 1]), [0.5; 2]);
        assert_eq!(trigger_sample(&mut mouse, &b, at, false, &[b'U', b'O', 1]), [0.0; 2]);
        assert_eq!(trigger_sample(&mut mouse, &b, at, false, b"UO"), [0.0; 2]);
        assert_eq!(trigger_sample(&mut mouse, &b, at, false, &[1]), [0.0, 1.0]);
        assert_eq!(trigger_sample(&mut mouse, &b, at, true, b"UO"), [0.5; 2]);
        // sample resets Mouse on focus loss, settings and window changes.
        mouse = Mouse::default();
        assert_eq!(trigger_sample(&mut mouse, &b, at, true, &[]), [0.0; 2]);
        assert_eq!(trigger_sample(&mut mouse, &b, at, false, &[2]), [1.0, 0.0]);
    }

    #[test]
    fn manual_light_triggers_require_the_stick_modifier_and_preserve_clicks() {
        let mut mouse = Mouse::default();
        let b = stock_bindings();
        let mut press = |vks: &[u8]| trigger_sample(&mut mouse, &b, Instant::now(), false, vks);
        assert_eq!(press(b"UO"), [0.0; 2]);
        assert_eq!(press(&[0xA4, b'U', b'O']), [0.5; 2]);
        assert_eq!(press(&[0xA5, b'O']), [0.0, 0.5]);
        assert_eq!(press(&[0xA4, b'U', 1]), [0.5, 1.0]);
        assert_eq!(press(&[0xA4, b'O', 1]), [0.0, 1.0]);
        assert_eq!(press(&[0xA4, 1, 2]), [1.0; 2]);
        assert_eq!(press(&[0xA4, 9, b'U']), [0.0; 2]);
        assert_eq!(press(&[0xA4, 13, b'O']), [0.0; 2]);
        assert_eq!(press(b"UO"), [0.0; 2]);
        let custom = parse("LT = Mouse2\nRT = Mouse1\nRightStickMouse = P").unwrap();
        assert_eq!(trigger_sample(&mut mouse, &custom, Instant::now(), false, b"PUO"), [0.5; 2]);
    }

    #[test]
    fn walk_key_and_scale_parse() {
        // Walk alone is not an action, so the default keys are still seeded.
        let b = parse("Walk = LAlt\nWalkScale = 0.5").unwrap();
        assert_eq!((b.walk, b.walk_scale), (0xA4, 0.5));
        assert_eq!(b.axes[5], [b'W']);
        let scale = |value: &str| parse(&format!("MoveUp = W\nWalkScale = {value}")).unwrap().walk_scale;
        assert_eq!(scale("40%"), 0.4);
        assert_eq!(scale("1.5"), 1.0);
        assert_eq!(scale("150%"), 1.0);
        assert_eq!(scale("0"), 0.1);
        assert_eq!(scale("-1"), 0.1);
        assert_eq!(scale("fast"), 0.3);
        assert_eq!(scale("NaN"), 0.3);
        assert_eq!(scale("inf%"), 0.3);
        assert_eq!(parse("MoveUp = W\nWalk = nonsense").unwrap().walk, 0);
        let stock = stock_bindings();
        assert_eq!((stock.walk, stock.walk_scale), (0, 0.3));
    }

    #[test]
    fn walk_hex_keys_preserve_live_layout_and_trigger_controls() {
        let legacy = DEFAULT_BINDINGS_INI.replace("AutoPadLayout = 1\n", "");
        let load = |key: &str| parse_bindings(&format!("{legacy}\nWalk = {key}"), true).unwrap();
        let b = load("0xA4");
        assert!(b.auto_pad_layout);
        assert_eq!((b.walk, b.right_stick_mouse), (0xA4, 0xA5));
        let mut mouse = Mouse::default();
        let mut press = |keys: &[u8]| trigger_sample(&mut mouse, &b, Instant::now(), false, keys);
        assert_eq!(press(&[0xA4, b'O']), [0.0; 2]);
        assert_eq!(press(&[0xA5, b'O']), [0.0, 0.5]);

        let invalid = load("0x+A4");
        assert_eq!((invalid.walk, invalid.right_stick_mouse), (0, 0x12));
        assert_eq!(load("0x39").trigger_trim[1], [0, b'0']);
    }

    #[test]
    fn walk_takes_one_side_of_a_shared_stick_modifier() {
        // The stock RightStickMouse is the generic Alt.
        let pair = |file: &str| {
            let b = parse(file).unwrap();
            (b.walk, b.right_stick_mouse)
        };
        assert_eq!(pair("MoveUp = W\nWalk = LAlt"), (0xA4, 0xA5));
        assert_eq!(pair("MoveUp = W\nWalk = RAlt"), (0xA5, 0xA4));
        assert_eq!(pair("MoveUp = W\nWalk = LAlt\nRightStickMouse = RAlt"), (0xA4, 0xA5));
        assert_eq!(pair("MoveUp = W\nWalk = Alt"), (0, 0x12));
        assert_eq!(pair("MoveUp = W\nWalk = P\nRightStickMouse = P"), (0, b'P'));
        // The light triggers yield their keys to Walk.
        assert_eq!(parse("MoveUp = W\nRT = Mouse1\nWalk = O").unwrap().light_triggers[1], 0);
    }

    #[test]
    fn walk_scales_the_left_stick_only_in_plain_foot_gameplay() {
        let mut b = stock_bindings();
        b.walk = 0xA4;
        b.walk_scale = 0.5;
        let full = PadState { left_x: 0.6, left_y: 0.8, ..PadState::default() };
        let stick = |foot, context, rs_mouse, held| {
            let mut pad = full;
            walk_stick(&mut pad, &b, foot, context, rs_mouse, held);
            (pad.left_x, pad.left_y)
        };
        assert_eq!(stick(true, StickContext::Idle, false, true), (0.3, 0.4));
        assert_eq!(stick(true, StickContext::Inferred, false, true), (0.3, 0.4));
        assert_eq!(stick(true, StickContext::Idle, false, false), (0.6, 0.8));
        assert_eq!(stick(false, StickContext::Idle, false, true), (0.6, 0.8));
        assert_eq!(stick(true, StickContext::Minigame, false, true), (0.6, 0.8));
        assert_eq!(stick(true, StickContext::Radio, false, true), (0.6, 0.8));
        assert_eq!(stick(true, StickContext::Idle, true, true), (0.6, 0.8));
    }

    #[test]
    fn walk_reserves_the_same_keys_before_and_after_shortcut_refresh() {
        for (side, vk, other) in [("LAlt", 0xA4, 0xA5), ("RAlt", 0xA5, 0xA4)] {
            let file = format!("MoveUp = W\nRightStickMouse = Alt\nWalk = {side}\nNitro = {side}\nAircraftGear = {side}");
            let mut b = parse_bindings(&file, true).unwrap();
            let loaded = (b.nitro, b.flight.gear, b.right_stick_mouse);
            // The same two updates as a change of panel shortcut.
            b.resolve_flight();
            b.nitro = resolve_nitro(&b);
            assert_eq!(loaded, (b.nitro, b.flight.gear, b.right_stick_mouse));
            assert_eq!(loaded, (vk, vk, other));
            let fresh = parse(&file).unwrap();
            assert_eq!((fresh.nitro, fresh.flight.gear, fresh.right_stick_mouse), loaded);
        }
    }

    #[test]
    fn walk_live_edits_keep_the_layout_and_reject_lost_bindings() {
        let this = concat!(module_path!(), "::walk_live_edits_keep_the_layout_and_reject_lost_bindings");
        let Some(path) = alone_with_bindings(this, false) else { return };
        let saved = DEFAULT_BINDINGS_INI.replace("AutoPadLayout = 1\n", "");
        save_atomic(&path, &format!("{saved}\nwalk_scale = 0.375\n# keep\n")).unwrap();
        set_binding("Walk", Some(0xA4)).unwrap();
        assert_eq!(walk_scale(), 0.375);
        assert_eq!(format_binding("Walk"), "LAlt");
        assert_eq!(format_binding("RightStickMouse"), "RAlt");
        assert!(auto_pad_layout_enabled());
        assert!(check_shortcut(0xA4).is_err());

        let before = std::fs::read(&path).unwrap();
        assert!(set_binding("RightStickMouse", Some(0xA4)).is_err());
        assert!(set_binding("Walk", Some(0x12)).is_err());
        assert!(set_binding("Walk", Some(0x74)).is_err());
        assert!(set_walk_scale(9).is_err() && set_walk_scale(101).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);

        set_walk_scale(35).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep") && text.contains("RightStickMouse = Alt"));
        assert!(text.contains("WalkScale = 35%") && !text.contains("walk_scale"));
        let restart = parse(&text).unwrap();
        assert_eq!((restart.walk, restart.right_stick_mouse, restart.walk_scale), (0xA4, 0xA5, 0.35));
        set_binding("Walk", None).unwrap();
        assert_eq!(format_binding("Walk"), "(unbound)");
        assert_eq!(format_binding("RightStickMouse"), "Alt");
        assert_eq!(walk_scale(), 0.35);
    }

    #[test]
    fn pressure_respects_generic_and_sided_ctrl_stick_modifiers() {
        for (binding, key) in [("Ctrl", 0xA2), ("Ctrl", 0xA3), ("LCtrl", 0xA2), ("RCtrl", 0xA3)] {
            let b = parse(&format!("LT = Mouse2\nRT = Mouse1\nRightStickMouse = {binding}")).unwrap();
            let mut mouse = Mouse::default();
            for seat in [Seat::None, Seat::Driver] {
                let mut press = |vk| {
                    pressure_sample(&mut mouse, &b, Instant::now(), seat, false, true, &[vk, b'O']).pad.right_trigger
                };
                assert_eq!(press(key), 0.5);
                if binding != "Ctrl" {
                    assert_eq!(press(key ^ 1), 0.0);
                }
            }
        }
    }

    #[test]
    fn shortcuts_block_pressure_without_changing_manual_stick_semantics() {
        let b = stock_bindings();
        let at = Instant::now();
        for paired in [false, true] {
            for shortcut in [0xA2, 0xA3, 0x09, 0x0D] {
                let mut mouse = Mouse::default();
                let mut press = |ms, vks: &[u8]| {
                    trigger_sample(&mut mouse, &b, at + Duration::from_millis(ms), paired, vks)
                };
                assert_eq!(press(0, &[0xA4, b'U', b'O']), [0.5; 2]);
                assert_eq!(press(100, &[0xA4, b'U', b'O', b'8', b'9']), [0.625, 0.375]);
                assert_eq!(press(200, &[0xA4, shortcut, b'U', b'O', b'8', b'9']), [0.0; 2]);
                assert_eq!(press(300, &[0xA4, b'U', b'O']), [0.5; 2]);
            }
        }
        let disabled = parse("LT = Mouse2\nRT = Mouse1\nRightStickMouse = none").unwrap();
        let mut mouse = Mouse::default();
        assert_eq!(trigger_sample(&mut mouse, &disabled, at, false, &[0xA4, b'U', b'O']), [0.0; 2]);
        assert_eq!(trigger_sample(&mut mouse, &disabled, at, true, b"UO"), [0.5; 2]);
    }

    #[test]
    fn trigger_trim_yields_per_direction_and_ignores_numpad_keys() {
        let b = parse("LT = Mouse2\nRT = Mouse1\nA = 7\nHorn = 0\nRightStickMouse = P").unwrap();
        let mut mouse = Mouse::default();
        let at = Instant::now();
        let mut press = |ms, vks: &[u8]| {
            pressure_sample(&mut mouse, &b, at + Duration::from_millis(ms), Seat::None, false, true, vks).pad
        };
        let _ = press(0, b"PUO");
        let p = press(100, b"PUO70");
        assert_eq!((p.left_trigger, p.right_trigger, p.buttons), (0.5, 0.5, A));
        let p = press(200, b"PUO89");
        assert_eq!((p.left_trigger, p.right_trigger), (0.625, 0.375));
        let p = press(300, &[b'P', b'U', b'O', 0x68, 0x69]);
        assert_eq!((p.left_trigger, p.right_trigger), (0.625, 0.375));

        let b = parse("LT = Mouse2\nRT = Mouse1\nMoveLeft = 8\nQuickThrow = 9\nFocus = 7\nAircraftGear = 0").unwrap();
        assert_eq!(b.trigger_trim, [[0; 2]; 2]);
        let b = parse("LT = none\nRT = Mouse1\nRightStickMouse = 9").unwrap();
        assert_eq!(b.trigger_trim, [[0, 0], [0, b'0']]);
        let b = parse("LT = Mouse2\nRT = none\nSprint = 8").unwrap();
        assert_eq!(b.trigger_trim, [[b'7', 0], [0, 0]]);
    }

    #[test]
    fn light_triggers_yield_to_bindings_and_disabled_axes_per_side() {
        for assignment in [
            "A = Enter, U", "LookLeft = U", "Sprint = U", "Focus = U", "Horn = U",
            "RightStickMouse = U", "AircraftPitchBack = U", "QuickThrow = U", "RT = U",
        ] {
            let b = parse(&format!("LT = Mouse2\nRT = Mouse1\n{assignment}")).unwrap();
            assert_eq!(b.light_triggers, [0, b'O'], "{assignment}");
        }
        let b = parse("LT = Mouse2\nRT = Mouse1\nX = O").unwrap();
        assert_eq!(b.light_triggers, [b'U', 0]);
        assert_eq!(parse("LT = none\nRT = Mouse1").unwrap().light_triggers, [0, b'O']);
        assert_eq!(parse("LT = Mouse2\nRT = none").unwrap().light_triggers, [b'U', 0]);
    }

    #[test]
    fn leaving_the_drill_suppresses_only_a_trigger_held_across_the_transition() {
        let mut analog = AnalogTriggers::default();
        let at = Instant::now();
        let b = stock_bindings();
        analog.step(at, TriggerMode::Scripted, [false, true], [None; 2]);
        let mut press = |held: [bool; 2]| {
            analog.step(at, TriggerMode::Off, held, [None; 2]);
            let foot = GameplayControls { blocked_triggers: analog.held_over, ..Default::default() };
            let pad = eval_pad(
                &b, |vk| (vk == 2 && held[0]) || (vk == 1 && held[1]), Keys::default(), Seat::None, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], foot,
            );
            (pad.left_trigger, pad.right_trigger)
        };
        assert_eq!(press([true, true]), (1.0, 0.0));
        assert_eq!(press([false, false]), (0.0, 0.0));
        assert_eq!(press([false, true]), (0.0, 1.0));
    }

    #[test]
    fn a_release_the_window_missed_does_not_hold_the_button() {
        let bindings = stock_bindings();
        let mut latch = keys::Latch::NEW;
        latch.press(2, 0);
        latch.press(1, 0);
        let mut triggers = |down: &[u8], now, real_lt| {
            let held = latch.frame(ks(down), now, keys::ALL);
            let pad = eval_pad(
                &bindings, |vk| held.has(vk), held.without(keys::MOUSE), Seat::None, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
            );
            let host = PadState { left_trigger: real_lt, ..PadState::default() };
            let pad = crate::pad::with_keys(host, &pad);
            (pad.left_trigger, pad.right_trigger)
        };
        assert_eq!(triggers(&[1, 2], 1, 0.25), (1.0, 1.0));
        // No WM_RBUTTONUP. LT follows the physical pad again while Mouse1 holds RT.
        assert_eq!(triggers(&[1], 2, 0.25), (0.25, 1.0));
        assert_eq!(triggers(&[1], 1500, 0.0), (0.0, 1.0));
        assert_eq!(triggers(&[], 1501, 0.0), (0.0, 0.0));
    }

    #[test]
    fn a_click_from_before_the_focus_went_is_forgotten_and_one_after_it_counts() {
        let mut latch = keys::Latch::NEW;
        let mut mouse = Mouse::default();
        let b = stock_bindings();
        let at = Instant::now();
        let mut frame = |latch: &mut keys::Latch, lost, ms: u32, down: &[u8]| {
            mouse.sync_window(1, lost);
            let held: Vec<_> = latch.frame(ks(down), ms, keys::ALL).iter().collect();
            let time = at + Duration::from_millis(ms.into());
            let s = pressure_sample(&mut mouse, &b, time, Seat::None, false, true, &held);
            let physical_pad = PadState { left_trigger: 0.25, ..PadState::default() };
            crate::pad::with_keys(physical_pad, &s.pad).left_trigger
        };
        // Release outside the window and return to the same HWND before the next frame.
        latch.press(2, 0);
        latch.forget(ks(&[2]));
        assert_eq!(frame(&mut latch, true, 8, &[]), 0.25);
        // With uninterrupted focus the same click is shown once.
        latch.press(2, 16);
        assert_eq!(frame(&mut latch, false, 24, &[]), 1.0);
        assert_eq!(frame(&mut latch, false, 32, &[]), 0.25);
        // A fresh click on return counts even in the frame that hears of the loss.
        latch.forget(ks(&[2]));
        latch.press(2, 34);
        assert_eq!(frame(&mut latch, true, 40, &[]), 1.0);
        assert_eq!(frame(&mut latch, false, 48, &[]), 0.25);
    }

    #[test]
    fn a_lost_focus_ends_scripted_pressure() {
        let mut mouse = Mouse::default();
        let b = stock_bindings();
        let at = Instant::now();
        let mut frame = |lost, ms, keys: &[u8]| {
            mouse.sync_window(1, lost);
            let now = at + Duration::from_millis(ms);
            let s = pressure_sample(&mut mouse, &b, now, Seat::None, true, true, keys);
            let host = PadState { left_trigger: 0.25, ..PadState::default() };
            crate::pad::with_keys(host, &s.pad).left_trigger
        };
        for ms in (0..1300).step_by(100) {
            frame(false, ms, &[2]);
        }
        assert_eq!(frame(false, 1300, &[2]), 1.0);
        // No frame without the focus, no WM_RBUTTONUP, same foreground window.
        assert_eq!(frame(true, 1308, &[]), 0.25);
        assert!((frame(false, 1408, &[2]) - 0.08).abs() < 1e-6);
    }

    #[test]
    fn scripted_mouse_release_decays_and_hands_back_each_trigger() {
        use larp_core::pad::PadControl;
        for (lt, binding) in [(2, "Mouse2"), (5, "Mouse4")] {
            let b = parse(&format!(
                "NativeAim = 1\nNativeActions = 1\nKeyboardDriving = 1\nLT = {binding}\nRT = Mouse1"
            )).unwrap();
            assert!(bound_keys_of(&b).contains(&(PadControl::LeftTrigger, vec![lt])));
            let mut mouse = Mouse::default();
            let at = Instant::now();
            let mut frame = |ms, keys: &[u8], scripted| {
                let now = at + Duration::from_millis(ms);
                let s = pressure_sample(&mut mouse, &b, now, Seat::None, scripted, true, keys);
                let host = PadState { left_trigger: 0.25, ..PadState::default() };
                let pad = crate::pad::with_keys(host, &s.pad);
                (pad.left_trigger, pad.right_trigger)
            };
            let both = [lt, 1];
            for ms in (0..1300).step_by(100) {
                frame(ms, &both, true);
            }
            assert_eq!(frame(1300, &both, true), (1.0, 1.0));
            let (left, right) = frame(1400, &[1], true);
            assert!((left - 0.94).abs() < 1e-6);
            assert_eq!(right, 1.0);
            for ms in (1500..3000).step_by(100) {
                frame(ms, &[1], true);
            }
            assert_eq!(frame(3000, &[1], true), (0.25, 1.0));
            // The drill ends while RT is held. Only a new press may fire.
            assert_eq!(frame(3008, &[1], false), (0.25, 0.0));
            assert_eq!(frame(3016, &[], false), (0.25, 0.0));
            assert_eq!(frame(3024, &[1], false), (0.25, 1.0));
        }
    }

    #[test]
    fn vehicle_controls_survive_camera_changes_and_resume_after_override() {
        let bindings = stock_bindings();
        for driver in [Seat::Driver, Seat::BoatDriver] {
            for (key, expected) in [(b'W', (0.0, 1.0)), (b'S', (1.0, 0.0))] {
                for context in [
                    StickContext::Idle,
                    StickContext::Inferred,
                    StickContext::Radio,
                    StickContext::Minigame,
                    StickContext::Idle,
                ] {
                    let seat = control_seat(driver, true, false, context);
                    let pad = eval_pad(
                        &bindings, |vk| vk == key, Keys::default(), seat, false, false,
                        UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
                    );
                    let triggers = if context == StickContext::Minigame { (0.0, 0.0) } else { expected };
                    assert_eq!((pad.left_trigger, pad.right_trigger), triggers);
                }
            }
            assert_eq!(control_seat(driver, false, false, StickContext::Idle), Seat::None);
            assert_eq!(control_seat(driver, true, true, StickContext::Idle), Seat::None);
        }
    }

    #[test]
    fn sprint_prompt_prefers_the_key_that_confirms_in_menus() {
        let a_keys = |b: &Bindings| {
            bound_keys_of(b)
                .into_iter()
                .find(|(control, _)| *control == larp_core::pad::PadControl::A)
                .unwrap()
                .1
        };
        for (mode, fallback) in [("tap", true), ("holda", true), ("click", false), ("hold", false)] {
            let bindings = |a| {
                parse(&format!("MoveUp = W\nSprint = LShift\nSprintMode = {mode}\nA = {a}\n")).unwrap()
            };
            let b = bindings("Enter");
            let keys = a_keys(&b);
            assert_eq!(keys, if fallback { vec![13, 0xA0] } else { vec![13] });
            assert_eq!(a_keys(&bindings("none")), if fallback { vec![0xA0] } else { vec![] });
            assert_eq!(a_keys(&bindings("K, LShift, Enter")), vec![b'K', 0xA0, 13]);

            let menu = |pressed: Keys| {
                let held = |vk| key_held(pressed, vk);
                let (buttons, _) = Sprint::default().sample(&b, held, false, Instant::now());
                eval_pad(
                    &b, held, pressed, Seat::None, false, false, UiMode::Menu,
                    PadState::default(), buttons, [0.0; 2], GameplayControls::default(),
                ).buttons
            };
            assert_eq!(menu(ks(&[keys[0]])), A);
            assert_eq!(menu(Keys::default()), 0);
            assert_eq!(menu(ks(&[b'W', 0xA0])), 0);
        }
    }

    #[test]
    fn sprint_taps_release_a_shared_key_before_layout_routing() {
        let b = parse("MoveUp = W\nSprint = Shift\nSprintMode = tap\nA = Shift, Enter\nX = Shift\n").unwrap();
        let mut sprint = Sprint::default();
        let start = Instant::now();
        let mut press = |ms, keys: Keys, layout| {
            let held = |vk| key_held(keys, vk);
            let (buttons, sprint_tap_release) =
                sprint.sample(&b, held, true, start + Duration::from_millis(ms));
            eval_pad(
                &b, held, keys, Seat::None, false, false, UiMode::None, PadState::default(),
                buttons, [0.0; 2], GameplayControls { layout, sprint_tap_release, ..Default::default() },
            ).buttons
        };
        let stock = PadLayout::default();
        let alternate = PadLayout::with_routes(&[(6, 10)]);
        let moving = ks(&[b'W', 0xA0]);
        assert_eq!(press(0, moving, stock), A | X);
        assert_eq!(press(70, moving, stock), X);
        assert_eq!(press(80, ks(&[b'W', 0xA0, 13]), stock), A | X);
        assert_eq!(press(159, moving, alternate), X);
        assert_eq!(press(160, moving, alternate), LEFT_STICK | X);
        assert_eq!(press(230, ks(&[0xA0]), stock), A | X);
        assert_eq!(press(240, moving, stock), A | X);
    }

    #[test]
    fn sprint_taps_respect_modifier_sides_and_independent_a_keys() {
        let start = Instant::now();
        let gap = |a: &str, sprint_key: &str, keys: Keys| {
            let b = parse(&format!("MoveUp = W\nSprint = {sprint_key}\nSprintMode = tap\nA = {a}\n")).unwrap();
            let held = |vk| key_held(keys, vk);
            let mut sprint = Sprint::default();
            sprint.sample(&b, held, true, start);
            let (buttons, sprint_tap_release) = sprint.sample(&b, held, true, start + SPRINT_TAP_ON);
            eval_pad(
                &b, held, keys, Seat::None, false, false, UiMode::None, PadState::default(),
                buttons, [0.0; 2], GameplayControls { sprint_tap_release, ..Default::default() },
            ).buttons
        };
        let left = ks(&[b'W', 0xA0]);
        assert_eq!(gap("Shift", "LShift", left), 0);
        assert_eq!(gap("LShift", "Shift", left), 0);
        assert_eq!(gap("Shift", "LShift", ks(&[b'W', 0xA0, 0xA1])), A);
        assert_eq!(gap("Shift, Enter", "none", left), A);
        assert_eq!(gap("Shift, Enter", "K", ks(&[b'W', 0xA0, b'K'])), A);
    }

    #[test]
    fn sprint_only_releases_a_during_enabled_tap_intervals() {
        let start = Instant::now();
        let mut b = parse("MoveUp = W\nSprint = Shift\nA = Shift, Enter\n").unwrap();
        let keys = ks(&[b'W', 0xA0]);
        let held = |vk| key_held(keys, vk);
        for (mode, expected) in [
            ("tap", (0, true)),
            ("holda", (A, false)),
            ("click", (LEFT_STICK, false)),
            ("hold", (LEFT_STICK, false)),
        ] {
            let mut sprint = Sprint::default();
            b.sprint_mode = SprintMode::parse(mode).unwrap();
            sprint.sample(&b, held, true, start);
            assert_eq!(sprint.sample(&b, held, true, start + SPRINT_TAP_ON), expected);
            assert_eq!(sprint.sample(&b, held, false, start + SPRINT_TAP_ON), (0, false));
        }
    }

    #[test]
    fn npc_dialogue_keys_press_exactly_the_displayed_button_across_layouts() {
        use larp_core::pad::PadControl as C;
        let standard = PadLayout::with_routes(&[(6, 10), (10, 5), (5, 7), (7, 6)]);
        let classic = PadLayout::default();
        let custom = PadLayout::with_routes(&[(6, 7), (7, 5), (5, 4), (4, 6)]);
        let rebound = parse("AutoPadLayout = 1\nA = H\nX = K\nB = Space\nY = J\nLS = Z").unwrap();
        for (name, b, detected, expected) in [
            ("Standard", parse(DEFAULT_BINDINGS_INI).unwrap(), standard, [0x20, b'R', 0x11, b'F']),
            ("Classic", parse(DEFAULT_BINDINGS_INI).unwrap(), classic, [0x10, 0x20, b'R', b'F']),
            ("Custom", rebound, custom, [b'J', b'H', b'K', 0x20]),
        ] {
            let layout = on_foot_layout(&b, detected);
            let caps = foot_caps(layout);
            let bound = bound_keys_of(&b);
            let displayed = [6, 7, 5, 4].map(|button| {
                let source = caps.foot_label(button).unwrap_or(button);
                let control = match source {
                    6 => C::A, 7 => C::X, 5 => C::B, 4 => C::Y, 10 => C::LeftStick,
                    _ => panic!("unexpected dialogue source {source}"),
                };
                bound.iter().find(|(c, _)| *c == control).unwrap().1[0]
            });
            assert_eq!(displayed, expected, "{name}");
            assert_eq!(displayed.iter().filter(|&&vk| vk == 0x20).count(), 1, "{name}");
            for (vk, button) in displayed.into_iter().zip([A, X, B, Y]) {
                let keys = ks(&[key_sides(vk)[0]]);
                let pad = eval_pad(
                    &b, |vk| key_held(keys, vk), keys, Seat::None, false, false, UiMode::None,
                    PadState::default(), 0, [0.0; 2], GameplayControls { layout, ..Default::default() },
                );
                assert_eq!(pad.buttons, button, "{name} key {vk}");
            }
        }
    }

    #[test]
    fn view_sends_the_literal_button_with_default_and_custom_bindings() {
        for (b, key) in [(parse(DEFAULT_BINDINGS_INI).unwrap(), b'V'), (parse("View = M").unwrap(), b'M')] {
            let press = |vk| eval_pad(
                &b, |k| k == vk, ks(&[vk]), Seat::None, false, false, UiMode::None,
                PadState::default(), 0, [0.0; 2], GameplayControls::default(),
            ).buttons;
            assert_eq!(press(key), VIEW);
            if key != b'V' {
                assert_eq!(press(b'V'), 0);
            }
        }
    }

    #[test]
    fn custom_on_foot_buttons_and_labels_can_bypass_the_detected_layout() {
        let detected = PadLayout::with_routes(&[(6, 10), (10, 5), (5, 7), (7, 6)]);
        let keys = "LS = Shift\nA = Space, Enter\nB = Ctrl, Backspace\nX = R, X\n";
        for (setting, auto) in [("", false), ("AutoPadLayout = 1", true), ("AutoPadLayout = 0", false)] {
            let b = parse(&format!("{keys}{setting}")).unwrap();
            let layout = on_foot_layout(&b, detected);
            let caps = foot_caps(layout);
            let controls = GameplayControls { layout, ..Default::default() };
            let press = |vk, ui, radial| {
                let keys = ks(&[vk]);
                eval_pad(
                    &b, |vk| key_held(keys, vk), keys, Seat::None, false, radial,
                    ui, PadState::default(), 0, [0.0; 2], controls,
                ).buttons
            };
            for (vk, literal, routed) in [
                (0x20, A, LEFT_STICK), (0xa0, LEFT_STICK, B), (0xa2, B, X), (b'R', X, A),
            ] {
                assert_eq!(press(vk, UiMode::None, false), if auto { routed } else { literal }, "{setting}");
                assert_eq!(press(vk, UiMode::Menu, false), literal);
                assert_eq!(press(vk, UiMode::None, true), literal);
            }
            if auto {
                assert_eq!(caps.foot_label(10), Some(6));
                assert_eq!(caps.foot_label(6), Some(7));
            } else {
                assert_eq!(caps, larp_game::prompts::KeyCapLayout::default());
            }
        }
    }

    #[test]
    fn an_unbound_reload_key_cannot_steal_the_last_jump_button() {
        let b = parse("AutoPadLayout = 1\nA = Shift\nB = none\nX = Space\nLS = Ctrl").unwrap();
        let standard = PadLayout::with_routes(&[(6, 10), (10, 5), (7, 6), (5, 7)]);
        let layout = on_foot_layout(&b, standard);
        assert_eq!(layout, PadLayout::default());
        assert_eq!(foot_caps(layout), larp_game::prompts::KeyCapLayout::default());
        assert_eq!(route_bits(layout, X), X);
    }

    #[test]
    fn rescans_keep_held_keys_and_prompts_on_one_layout_until_release() {
        let b = parse(DEFAULT_BINDINGS_INI).unwrap();
        let classic = PadLayout::default();
        let standard = PadLayout::with_routes(&[(6, 10), (10, 5), (7, 6), (5, 7)]);
        for (vk, from, to) in [(b'R', 5, 7), (0xa2, 10, 5), (0xa0, 6, 10), (0x20, 7, 6)] {
            let mut state = HeldLayout::default();
            let mut sample = |next, down: &[u8]| {
                let keys = ks(down);
                let held = |vk| key_held(keys, vk);
                let layout = state.select(&b, Seat::None, on_foot_layout(&b, next), keys, held);
                let caps = foot_caps(layout);
                let pad = eval_pad(
                    &b, held, keys, Seat::None, false, false, UiMode::None, PadState::default(),
                    0, [0.0; 2], GameplayControls { layout, ..Default::default() },
                );
                (pad.buttons, caps.foot_label(to))
            };
            let routed = (PAD_SOURCES[usize::from(to)], Some(from));
            let literal = (PAD_SOURCES[usize::from(from)], None);
            assert_eq!(sample(standard, &[vk, b'W']), routed);
            for _ in 0..60 {
                assert_eq!(sample(classic, &[vk, b'W']), routed);
            }
            assert_eq!(sample(classic, b"W"), (0, None));
            assert_eq!(sample(classic, &[vk]), literal);
            assert_eq!(sample(standard, &[vk]), literal);
            assert_eq!(sample(standard, &[]), (0, Some(from)));
            assert_eq!(sample(standard, &[vk]), routed);
        }
    }

    #[test]
    fn rescans_distinguish_modifier_sides_sprint_gaps_and_vehicle_contexts() {
        let b = parse(&DEFAULT_BINDINGS_INI.replace("Sprint = none", "Sprint = Z")).unwrap();
        let classic = PadLayout::default();
        let standard = PadLayout::with_routes(&[(6, 10), (10, 5), (7, 6), (5, 7)]);
        let mut state = HeldLayout::default();
        let mut select = |seat, layout, vks: &[u8]| {
            let keys = ks(vks);
            state.select(&b, seat, layout, keys, |vk| key_held(keys, vk))
        };
        assert_eq!(select(Seat::None, classic, &[0xa0]), classic);
        assert_eq!(select(Seat::None, standard, &[0xa1]), standard);
        assert_eq!(select(Seat::None, standard, b"WZ"), standard);
        assert_eq!(select(Seat::None, classic, b"WZ"), standard, "sprint between taps");
        assert_eq!(select(Seat::None, classic, b"W"), classic);
        let driving = PadLayout::with_routes(&[(6, 7)]);
        assert_eq!(select(Seat::None, standard, b" "), standard);
        assert_eq!(select(Seat::Driver, driving, b" "), driving);
        assert_eq!(select(Seat::Driver, classic, b" "), driving);
        assert_eq!(select(Seat::Driver, classic, b"W"), classic);
    }

    pub(crate) fn assert_foot_keys_and_caps(layout: PadLayout) {
        let b = stock_bindings();
        let controls = GameplayControls { layout, ..Default::default() };
        let caps = foot_caps(layout);
        for (vk, from) in [(0xa0, 6), (0x20, 7), (b'R', 5), (0xa2, 10)] {
            let keys = ks(&[vk]);
            let pad = eval_pad(
                &b, |key| key_held(keys, key), keys, Seat::None, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], controls,
            );
            let to = layout.source(from);
            assert_eq!(pad.buttons, PAD_SOURCES[usize::from(to)]);
            // Classic uses the original labels without an override.
            assert_eq!(caps.foot_label(to), (layout != PadLayout::default()).then_some(from));
        }
    }

    #[test]
    fn on_foot_keys_follow_the_active_pad_layout() {
        let b = stock_bindings();
        let alternate = GameplayControls {
            layout: PadLayout::with_routes(&[(6, 10), (5, 7), (7, 6), (10, 5), (9, 8)]),
            ..Default::default()
        };
        let press = |vk, gameplay_controls| {
            let keys = ks(&[vk]);
            eval_pad(
                &b, |vk| key_held(keys, vk), keys, Seat::None, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], gameplay_controls,
            )
        };
        assert_eq!(press(b'R', alternate).buttons, X);
        assert_eq!(press(0xa2, alternate).buttons, B);
        assert_eq!(press(0xa0, alternate).buttons, LEFT_STICK);
        assert_eq!(press(0x20, alternate).buttons, A);
        let aim = press(2, alternate);
        assert_eq!(aim.buttons, LEFT_SHOULDER);
        assert_eq!(aim.left_trigger, 0.0);
        assert_eq!(press(0x14, alternate).buttons, LEFT_STICK | RIGHT_STICK);

        let stock = GameplayControls::default();
        assert_eq!(press(b'R', stock).buttons, B);
        assert_eq!(press(0xa2, stock).buttons, LEFT_STICK);
        assert_eq!(press(2, stock).left_trigger, 1.0);
        assert_eq!(press(b'X', stock).buttons, X);
    }

    #[test]
    fn layout_routes_custom_actions_once_and_leaves_menu_and_quick_nav_literal() {
        let b = parse("A = K, Enter\nX = J\nLS = C\nB = L\nRT = Mouse1\nDpadDown = Down\n").unwrap();
        let controls = GameplayControls {
            layout: PadLayout::with_routes(&[(6, 10), (10, 5), (5, 7), (7, 6), (12, 11)]),
            ..Default::default()
        };
        let press = |keys: &[u8], ui, radial| {
            eval_pad(&b, |key| keys.contains(&key), Keys::default(), Seat::None, false, radial,
                ui, PadState::default(), 0, [0.0; 2], controls)
        };
        assert_eq!(press(&[b'K', b'C', 1], UiMode::None, false).buttons, LEFT_STICK | B | RIGHT_SHOULDER);
        assert_eq!(press(b"JL", UiMode::None, false).buttons, A | X);
        assert_eq!(press(&[b'J', 40], UiMode::None, false).buttons, DOWN | X);
        assert_eq!(press(&[13], UiMode::None, true).buttons, A);
        assert_eq!(press(&[13], UiMode::Menu, false).buttons, A);
        assert_eq!(press(b"K", UiMode::None, false).buttons, LEFT_STICK);
        assert_eq!(press(&[], UiMode::None, false).buttons, 0);
        assert_eq!(press(b"K", UiMode::None, false).buttons, LEFT_STICK);
    }

    #[test]
    fn keyboard_labels_and_input_agree_for_swapped_triggers_and_bumpers() {
        let layout = PadLayout::with_routes(&[(12, 11), (11, 12), (9, 8)]);
        let controls = GameplayControls { layout, ..Default::default() };
        let caps = larp_game::prompts::KeyCapLayout::foot(|source| layout.source(source));
        assert_eq!(controls.route(0, 0.0, 1.0), (RIGHT_SHOULDER, 0.0, 0.0));
        assert_eq!(caps.foot_label(11), Some(12));
        assert_eq!(controls.route(RIGHT_SHOULDER, 0.0, 0.0), (0, 0.0, 1.0));
        assert_eq!(caps.foot_label(12), Some(11));
        assert_eq!(controls.route(0, 1.0, 0.0), (LEFT_SHOULDER, 0.0, 0.0));
        assert_eq!(caps.foot_label(8), Some(9));
    }

    #[test]
    fn keyboard_gas_settings_round_trip_without_changing_release() {
        let this = concat!(module_path!(), "::keyboard_gas_settings_round_trip_without_changing_release");
        let Some(path) = alone_with_bindings(this, true) else { return };
        let ini = "MoveUp = W\ngas_rise_ms = 301\ngas_fall_ms = 97 # custom\n";
        save_atomic(&path, ini).unwrap();
        let start = Instant::now();
        while gas_rise_ms() != 301 {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(vehicle_settings().unwrap().gas_fall_ms, 97);
        for ms in [700, 0, 5000] {
            set_gas_rise_ms(ms).unwrap();
            assert_eq!(gas_rise_ms(), ms);
            let saved = text_of(&path).unwrap();
            assert!(saved.contains("gas_fall_ms = 97 # custom"));
            assert!(!saved.contains("gas_rise_ms"));
            assert_eq!(parse(&saved).unwrap().vehicle.gas_rise_ms, ms);
        }
        for key in ["GasRiseMs", "gas_fall_ms"] {
            for value in ["-1", "5001", "fast"] {
                assert!(parse(&format!("{key} = {value}")).is_err());
            }
        }
        reset_defaults().unwrap();
        let settings = vehicle_settings().unwrap();
        assert_eq!((settings.gas_rise_ms, settings.gas_fall_ms), (0, 250));
    }

    #[test]
    fn keyboard_gas_shares_only_the_routed_trigger_and_resets_after_focus_loss() {
        let b = parse("MoveUp = W, Mouse4\nMoveDown = S\nRT = Mouse1, G\nGasRiseMs = 500").unwrap();
        let start = Instant::now();
        for (seat, layout, left) in [
            (Seat::Driver, PadLayout::default(), false),
            (Seat::BoatDriver, PadLayout::with_routes(&[(12, 9), (9, 12)]), true),
        ] {
            let mut mouse = Mouse::default();
            let mut drive = |ms, down: &[u8], pressure, lost| {
                mouse.sync_window(1, lost);
                mouse.release_cursor();
                let typed = eval_pad_at(
                    &b, |vk| down.contains(&vk), ks(down), seat, false, false, UiMode::None,
                    PadState::default(), 0, mouse.stick, GameplayControls { layout, ..Default::default() },
                    &mut mouse.gas, start + Duration::from_millis(ms),
                );
                let pad = mouse.finish_sample(typed, false).merge(PadState {
                    left_trigger: pressure, right_trigger: pressure, ..PadState::default()
                });
                if left { [pad.left_trigger, pad.right_trigger] } else { [pad.right_trigger, pad.left_trigger] }
            };
            assert_eq!(drive(0, b"W", 0.0, false), [0.0; 2]);
            assert_eq!(drive(100, b"WS", 0.8, false), [0.8, 1.0]);
            assert_eq!(drive(200, &[5, b'W'], 0.0, false)[0], 1.0);
            assert!((drive(300, b"G", 0.0, false)[0] - 0.6).abs() < 0.001);
            assert!((drive(400, b"", 0.0, false)[0] - 0.2).abs() < 0.001);
            assert_eq!(drive(410, b"W", 0.0, true)[0], 0.0);
        }
        let manual = Sample { pad: PadState { right_trigger: 0.5, ..Default::default() }, ..Default::default() };
        assert_eq!(manual.merge(PadState { right_trigger: 1.0, ..Default::default() }).right_trigger, 0.5);
    }

    #[test]
    fn gas_ramp_resets_on_route_or_context_changes_and_limits_stalls() {
        let b = parse("GasRiseMs = 500\nGasFallMs = 0\nMoveUp = W").unwrap();
        let mut ramp = GasRamp::default();
        let start = Instant::now();
        let mut drive = |ms, seat, wheel, layout, down| {
            eval_pad_at(
                &b, |vk| down && vk == b'W', Keys::default(), seat, false, wheel, UiMode::None,
                PadState::default(), 0, [0.0; 2], GameplayControls { layout, ..Default::default() },
                &mut ramp, start + Duration::from_millis(ms),
            )
        };
        let standard = PadLayout::default();
        let digital = PadLayout::with_routes(&[(12, 7)]);
        assert_eq!(drive(0, Seat::Driver, false, standard, true).right_trigger, 0.0);
        assert!((drive(900, Seat::Driver, false, standard, true).right_trigger - 0.2).abs() < 0.001);
        assert_eq!(drive(901, Seat::Driver, false, standard, false).right_trigger, 0.0);
        assert_eq!(drive(910, Seat::Driver, false, digital, true).buttons, X);
        assert_eq!(drive(920, Seat::Driver, false, standard, true).right_trigger, 0.0);
        assert!(drive(950, Seat::Driver, false, standard, true).right_trigger > 0.0);
        assert_eq!(drive(960, Seat::BoatDriver, false, standard, true).right_trigger, 0.0);
        assert_eq!(drive(970, Seat::BoatDriver, true, standard, true).right_trigger, 1.0);
        assert_eq!(drive(980, Seat::BoatDriver, false, standard, true).right_trigger, 0.0);
    }

    #[test]
    fn nitro_holds_the_stick_without_leaning_or_firing() {
        use larp_core::pad::PadControl as C;

        let b = parse("NativeActions = 0\nNitro = LShift\nA = Shift, Enter\nMoveLeft = A\nHorn = N").unwrap();
        let drive = |keys: &[u8]| flight_pad(&b, keys, Seat::Driver, UiMode::None);
        let boost = drive(&[0xA0, b'A']);
        assert_eq!((boost.buttons, boost.left_x, boost.left_y), (LEFT_STICK, -1.0, 0.0));
        assert_eq!(drive(&[0xA1]).left_y, 1.0);
        assert_eq!(drive(&[0xA0, 0xA1]).left_y, 1.0);
        assert_eq!(drive(b"N").buttons, LEFT_STICK);
        assert_eq!(drive(&[]).buttons, 0);
        assert_eq!(flight_pad(&b, &[0xA0], Seat::None, UiMode::None).buttons, A);
        assert_eq!(flight_pad(&b, &[0xA0], Seat::BoatDriver, UiMode::None).buttons, LEFT_STICK);
        assert!(driving_keys_of(&b).contains(&(C::LeftStick, vec![0xA0, b'N'])));

        let b = parse("Nitro = Q\nRB = Q, Mouse5\nX = Q, K\nMoveUp = Q\nFocus = Q").unwrap();
        let boost = flight_pad(&b, b"Q", Seat::Driver, UiMode::None);
        assert_eq!((boost.buttons, boost.right_trigger), (LEFT_STICK, 0.0));
        let caps = driving_keys_of(&b);
        assert!(caps.contains(&(C::RightShoulder, vec![6])));
        assert!(caps.contains(&(C::X, vec![b'K'])));
        assert!(caps.contains(&(C::RightTrigger, vec![])));
        assert_eq!(flight_pad(&b, b"Q", Seat::Driver, UiMode::Menu).buttons, RIGHT_SHOULDER | X);
    }

    #[test]
    fn nitro_respects_layout_changes_and_yields_to_overlays() {
        let b = parse("Horn = none\nNitro = M\nRB = M\nDpadDown = Down\n").unwrap();
        let swap = PadLayout::with_routes(&[(10, 6), (6, 10)]);
        let pad = |vks: &[u8], cinematic, radial, layout| {
            let keys = ks(vks);
            eval_pad(
                &b, |vk| key_held(keys, vk), keys, Seat::Driver, cinematic, radial,
                UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls { layout, ..Default::default() },
            ).buttons
        };
        let normal = PadLayout::default();
        assert_eq!(pad(b"M", false, false, swap), A);
        assert_eq!(driving_caps(&b, Seat::Driver, swap).driving_label(6), Some(10));
        assert_eq!(pad(b"M", true, false, normal), LEFT_STICK);
        assert_eq!(pad(b"M", false, true, normal), RIGHT_SHOULDER);
        assert_eq!(pad(&[b'M', 0x28], false, false, normal), DOWN | RIGHT_SHOULDER);

        let b = parse("Horn = none\nNitro = M").unwrap();
        let mut route = HeldLayout::default();
        let mut poll = |vks: &[u8], layout| {
            let keys = ks(vks);
            route.select(&b, Seat::Driver, layout, keys, |vk| key_held(keys, vk))
        };
        assert_eq!(poll(b"M", normal), normal);
        assert_eq!(poll(b"M", swap), normal);
        assert_eq!(poll(b"", swap), swap);
    }

    #[test]
    fn nitro_reserves_shared_controls_only_on_the_driving_pad() {
        let b = parse("Nitro = Space\nHandbrake = Space\nX = Space\n").unwrap();
        assert_eq!(flight_pad(&b, &[0x20], Seat::Driver, UiMode::None).buttons, LEFT_STICK);
        assert_eq!(flight_pad(&b, &[0x20], Seat::Passenger, UiMode::None).buttons, X);
        assert_eq!(flight_pad(&b, &[0x20], Seat::None, UiMode::None).buttons, X);
        let b = parse("Nitro = Mouse1\nRT = Mouse1").unwrap();
        let drive = flight_pad(&b, &[1], Seat::Driver, UiMode::None);
        assert_eq!((drive.buttons, drive.right_trigger), (LEFT_STICK, 0.0));
        assert_eq!(flight_pad(&b, &[1], Seat::None, UiMode::None).right_trigger, 1.0);
        let cfg = NativeActionSettings::default();
        assert_eq!(cfg.reserve_nitro(b'H').headlights, 0);
        assert_eq!(cfg.reserve_nitro(2).vehicle_aim, 0);
        assert_eq!(cfg.reserve_nitro(0xA2).dive, 0xA3);
        assert_eq!(cfg.reserve_nitro(0x11).dive, 0);
        assert!(cfg.reserve_nitro(WHEEL_DOWN).reserve_wheel_down);
        assert!(!cfg.reserve_nitro(WHEEL_DOWN).reserve_wheel_up);
    }

    #[test]
    fn unavailable_nitro_keys_keep_navigation_and_the_horn_hint() {
        use larp_core::pad::PadControl as C;

        for name in ["Down", "LAlt", "RAlt", "LBracket", "RBracket", "F5"] {
            let b = parse(&format!("Nitro = {name}\nDpadDown = Down\nHorn = N")).unwrap();
            assert_eq!(b.nitro, 0, "{name}");
            assert!(driving_keys_of(&b).contains(&(C::LeftStick, vec![b'N'])));
            assert_eq!(flight_pad(&b, b"N", Seat::Driver, UiMode::None).buttons, LEFT_STICK);
            let buttons = flight_pad(&b, &[key(name).unwrap()], Seat::Driver, UiMode::None).buttons;
            assert_eq!(buttons, if name == "Down" { DOWN } else { 0 });
        }

        for (reserved, free) in [("LShift", 0xA1), ("RShift", 0xA0)] {
            let b = parse(&format!("Nitro = Shift\nDpadDown = {reserved}\nHorn = N")).unwrap();
            assert!(driving_keys_of(&b).contains(&(C::LeftStick, vec![free, b'N'])));
            assert_eq!(flight_pad(&b, &[free], Seat::Driver, UiMode::None).buttons, LEFT_STICK);
            let b = parse(&format!("Nitro = Shift\nRightStickMouse = {reserved}")).unwrap();
            assert_eq!(b.nitro, free);
            assert_eq!(flight_pad(&b, &[free], Seat::BoatDriver, UiMode::None).buttons, LEFT_STICK);
        }
    }

    #[test]
    fn nitro_rebind_saves_and_clears_a_dedicated_key() {
        let this = concat!(module_path!(), "::nitro_rebind_saves_and_clears_a_dedicated_key");
        let Some(path) = alone_with_bindings(this, false) else { return };
        let meta = CONTROLS.iter().find(|c| c.key == "Nitro").unwrap();
        assert_eq!(meta.default_text, "none");
        assert_eq!(format_binding("Nitro"), "(unbound)");
        assert!(parse_bindings("Nitro = LShift, BadKey", true).is_err());
        let press = |b: &Bindings| flight_pad(b, b"M", Seat::Driver, UiMode::None).buttons;
        set_binding("Nitro", Some(b'M')).unwrap();
        assert_eq!(format_binding("Nitro"), "M");
        let before = text_of(&path).unwrap();
        for vk in [0x28, 0xA4, 0xA5, 0xDB, 0xDD, 0x74] {
            assert!(set_binding("Nitro", Some(vk)).is_err());
            assert_eq!(text_of(&path).unwrap(), before);
        }
        assert!(set_binding("DpadDown", Some(b'M')).is_err());
        assert!(set_binding("RightStickMouse", Some(b'M')).is_err());
        assert_eq!(text_of(&path).unwrap(), before);
        assert!(check_shortcut(b'M').is_err());
        assert_eq!(press(&load_bindings().unwrap()), LEFT_STICK);
        assert_eq!(press(&parse(&text_of(&path).unwrap()).unwrap()), LEFT_STICK);
        set_binding("Nitro", None).unwrap();
        assert_eq!(press(&load_bindings().unwrap()), 0);
        assert!(check_shortcut(b'M').is_ok());
        assert!(text_of(&path).unwrap().contains("Nitro = none"));

        let old = "Nitro = LAlt\r\nHorn = N\r\n";
        save_atomic(&path, old).unwrap();
        set_binding("Horn", Some(b'N')).unwrap();
        assert_eq!(format_binding("Nitro"), "LAlt (in use)");
        assert_eq!(text_of(&path).unwrap(), old);
        set_binding("RightStickMouse", Some(0xA5)).unwrap();
        assert_eq!(format_binding("Nitro"), "LAlt");
        assert_eq!(flight_pad(&load_bindings().unwrap(), &[0xA4], Seat::Driver, UiMode::None).buttons, LEFT_STICK);
    }

    #[test]
    fn driving_actions_follow_the_layout_without_stealing_manual_stick_clicks() {
        let b = parse("Horn = H\nHandbrake = J\nLS = Num2\nMoveUp = W\nMoveDown = S\nRT = Mouse1\n").unwrap();
        let controls = GameplayControls {
            layout: PadLayout::with_routes(&[(10, 6), (6, 10), (12, 7), (11, 12)]),
            ..Default::default()
        };
        let caps = driving_caps(&b, Seat::Driver, controls.layout);
        assert_eq!(caps.driving_label(6), Some(10)); // A shows H (horn)
        assert_eq!(caps.driving_label(10), Some(6)); // L3 shows J (handbrake)
        assert_eq!(caps.driving_label(7), Some(12)); // X shows W (gas)
        assert_eq!(caps.driving_label(12), Some(11)); // RT shows Mouse1
        assert_eq!(caps.driving_label(11), None);
        let drive = |keys: &[u8]| {
            eval_pad(&b, |key| keys.contains(&key), Keys::default(), Seat::Driver, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], controls)
        };
        assert_eq!(drive(b"H").buttons, A);
        assert_eq!(drive(b"J").buttons, LEFT_STICK);
        assert_eq!(drive(&[0x62]).buttons, LEFT_STICK);
        let pad = drive(&[b'W', 1]);
        assert_eq!((pad.buttons, pad.right_trigger), (X, 1.0));
        assert_eq!(drive(b"S").left_trigger, 1.0);
    }

    #[test]
    fn driving_partner_prompts_send_distinct_dpad_right_chords() {
        use larp_core::pad::PadControl as C;
        let b = parse(DEFAULT_BINDINGS_INI).unwrap();
        let normal = bound_keys_of(&b);
        let driving = driving_keys_of(&b);
        for (seat, a_key, x_key) in [(Seat::Driver, 0x20, b'X'), (Seat::Passenger, 0x10, 0x20)] {
            let caps = if seat == Seat::Driver {
                driving_caps(&b, seat, PadLayout::default())
            } else {
                larp_game::prompts::KeyCapLayout::default()
            };
            let prompt = |source, control| {
                let keys = if caps.driving_label(source) == Some(source) { &driving } else { &normal };
                keys.iter().find(|(c, _)| *c == control).unwrap().1[0]
            };
            let right = prompt(1, C::Right);
            assert_eq!(right, b'E');
            for (source, control, expected, button) in [
                (6, C::A, a_key, A), (7, C::X, x_key, X), (5, C::B, b'R', B),
            ] {
                let shown = prompt(source, control);
                assert_eq!(shown, expected, "{seat:?}");
                let press = |vks: &[u8]| {
                    let keys = ks(vks);
                    eval_pad(
                        &b, |vk| key_held(keys, vk), keys, seat, false, false,
                        UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
                    ).buttons
                };
                assert_eq!(press(&[right, key_sides(shown)[0]]), RIGHT | button, "{seat:?}");
                assert_eq!(press(&[right]), RIGHT);
            }
        }
    }

    #[test]
    fn each_notch_of_the_wheel_is_a_press_with_a_release_after_it() {
        let shown = |wheel: &mut Wheel, step: u64, count| {
            let mut shown: Vec<_> = (0..count).map(|i| wheel.poll(1000 + i * step)).collect();
            shown.dedup();
            shown
        };
        for step in [2, 7, 16, 33, 100, 300] {
            let mut wheel = Wheel::default();
            wheel.scroll(2 * WHEEL_DELTA);
            wheel.scroll(-WHEEL_DELTA / 2);
            wheel.scroll(-WHEEL_DELTA / 2);
            let presses = [Some(WHEEL_UP), None, Some(WHEEL_UP), None, Some(WHEEL_DOWN), None];
            assert_eq!(shown(&mut wheel, step, 200), presses, "frames of {step} ms");
        }
        // Less than a notch is kept until the wheel turns back.
        let mut wheel = Wheel::default();
        wheel.scroll(WHEEL_DELTA - 1);
        wheel.scroll(-1);
        wheel.scroll(1 - WHEEL_DELTA);
        assert_eq!(shown(&mut wheel, 16, 200), [Some(WHEEL_DOWN), None]);
        // A turn too long for the game to follow ends soon after the hand does.
        wheel.scroll(100 * WHEEL_DELTA);
        assert_eq!(wheel.queue.len(), WHEEL_QUEUE_MAX);
    }

    #[test]
    fn driving_radial_wheel_uses_literal_buttons_without_lean_or_fire() {
        use larp_core::pad::PadControl as C;
        let b = parse(DEFAULT_BINDINGS_INI).unwrap();
        let normal = bound_keys_of(&b);
        let sample = |seat, wheel, ui, held: &[u8]| {
            let keys = ks(held);
            eval_pad(
                &b, |vk| key_held(keys, vk), keys, seat, false, wheel, ui,
                PadState::default(), 0, [0.0; 2], GameplayControls::default(),
            )
        };
        for seat in [Seat::Driver, Seat::BoatDriver] {
            for (control, button) in [(C::X, X), (C::B, B), (C::A, A), (C::LeftStick, LEFT_STICK)] {
                let shown = normal.iter().find(|(c, _)| *c == control).unwrap().1[0];
                let vk = key_sides(shown)[0];
                let wheel = sample(seat, true, UiMode::None, &[vk, b'W']);
                assert_eq!((wheel.buttons, wheel.left_y, wheel.right_trigger), (button, 0.0, 1.0));
                assert_eq!(sample(seat, false, UiMode::Menu, &[vk]).buttons, button);
            }
            for (held, lt, rt) in [
                (&[b'N', 1][..], 0.0, 1.0),
                (&[2][..], 1.0, 0.0),
                (&[1, 2][..], 1.0, 1.0),
                (&[b'S', 1][..], 1.0, 1.0),
                (&[b'W', 2][..], 1.0, 1.0),
                (&[][..], 0.0, 0.0),
            ] {
                let wheel = sample(seat, true, UiMode::None, held);
                assert_eq!((wheel.buttons, wheel.left_trigger, wheel.right_trigger), (0, lt, rt));
            }
            let aim = sample(seat, false, UiMode::None, &[2]);
            assert_eq!((aim.buttons, aim.left_trigger, aim.right_trigger), (0, 0.0, 0.0));
            let driving = sample(seat, false, UiMode::None, &[b'N', 1, 0xA0, 0x20]);
            let space = if seat == Seat::Driver { A } else { X };
            assert_eq!(driving.buttons, LEFT_STICK | RIGHT_SHOULDER | space);
            assert_eq!(driving.left_y, 1.0);
        }
    }

    #[test]
    fn vehicle_radial_triggers_follow_bindings_without_native_actions() {
        let b = parse("NativeActions = 0\nGasRiseMs = 700\nMoveUp = W\nLT = Mouse4\nRT = Mouse5").unwrap();
        for seat in [Seat::Driver, Seat::BoatDriver] {
            for (down, lt, rt) in [
                (&[1, 2][..], 0.0, 0.0),
                (&[5][..], 1.0, 0.0),
                (&[6][..], 0.0, 1.0),
                (&[5, b'W'][..], 1.0, 1.0),
            ] {
                let keys = ks(down);
                let pad = eval_pad(
                    &b, |vk| key_held(keys, vk), keys, seat, false, true, UiMode::None,
                    PadState::default(), 0, [0.0; 2], GameplayControls::default(),
                );
                assert_eq!((pad.buttons, pad.left_trigger, pad.right_trigger), (0, lt, rt));
            }
        }
    }

    #[test]
    fn motorcycle_x_prompt_holds_through_throttle_and_releases_independently() {
        use larp_core::pad::PadControl as C;
        // Motorcycles use the land driver seat. The hold ring doesn't
        // change the button, and W must keep driving throughout the hold.
        for (text, expected) in [
            (DEFAULT_BINDINGS_INI, b'X'),
            ("MoveUp = W\nHandbrake = J\nX = J, K", b'K'),
            ("MoveUp = W\nHandbrake = J\nHorn = Space\nX = Space, K", b'K'),
            ("MoveUp = W\nHandbrake = none\nX = LCtrl, Shift, WheelUp, P", b'P'),
        ] {
            let b = parse(text).unwrap();
            let caps = driving_caps(&b, Seat::Driver, PadLayout::default());
            assert_eq!(caps.driving_label(7), Some(7));
            let keys = driving_keys_of(&b);
            let shown = keys.iter().find(|(control, _)| *control == C::X).unwrap().1[0];
            assert_eq!(shown, expected);
            for held in [false, true, true, true, false] {
                let mut keys = ks(b"W");
                if held {
                    keys.insert(shown);
                }
                let pad = eval_pad(
                    &b, |vk| key_held(keys, vk), keys, Seat::Driver, false, false,
                    UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
                );
                assert_eq!(pad.buttons, if held { X } else { 0 });
                assert_eq!((pad.right_trigger, pad.left_trigger, pad.left_y), (1.0, 0.0, 0.0));
            }
        }
    }

    #[test]
    fn motorcycle_space_tracks_the_riding_layout_and_force_on_foot_override() {
        let b = parse(DEFAULT_BINDINGS_INI).unwrap();
        let classic = PadLayout::default();
        let moved = PadLayout::with_routes(&[(6, 7)]);
        for (layout, force_foot, button) in [(classic, false, A), (moved, false, X), (classic, true, X)] {
            let seat = control_seat(Seat::Driver, true, force_foot, StickContext::Idle);
            let keys = ks(&[b'W', 0x20]);
            let pad = eval_pad(
                &b, |vk| key_held(keys, vk), keys, seat, false, false, UiMode::None,
                PadState::default(), 0, [0.0; 2], GameplayControls { layout, ..Default::default() },
            );
            assert_eq!(pad.buttons, button);
            if force_foot {
                assert_eq!((pad.right_trigger, pad.left_y), (0.0, 1.0));
            } else {
                assert_eq!(pad.right_trigger, 1.0);
                let caps = driving_caps(&b, seat, layout);
                assert_eq!(caps.driving_label(layout.source(6)), Some(6));
            }
        }
    }

    #[test]
    fn moving_the_handbrake_frees_a_for_its_literal_key() {
        use larp_core::pad::{PadControl as C, VK_RETURN};
        use larp_game::prompts::LITERAL_A_SLOT;
        let b = parse(DEFAULT_BINDINGS_INI).unwrap();
        let layout = PadLayout::with_routes(&[(6, 7)]);
        let drive = |b: &Bindings, seat, ui, vk| {
            let keys = ks(&[vk]);
            eval_pad(
                b, |key| key_held(keys, key), keys, seat, false, false, ui, PadState::default(),
                0, [0.0; 2], GameplayControls { layout, ..Default::default() },
            )
        };
        let keys = driving_keys_of(&b);
        assert!(keys.contains(&(C::A, vec![0x20])));
        assert!(keys.contains(&(LITERAL_A_SLOT, vec![VK_RETURN])));
        let caps = driving_caps(&b, Seat::Driver, layout);
        assert_eq!(caps.driving_label(7), Some(6));
        assert_eq!(caps.driving_label(6), Some(6));
        assert_eq!(caps, larp_game::prompts::KeyCapLayout::driving_with_literals(
            |from| Some(layout.source(from)), &[6],
        ));
        assert_eq!(drive(&b, Seat::Driver, UiMode::None, 0x20).buttons, X);
        assert_eq!(drive(&b, Seat::Driver, UiMode::None, VK_RETURN).buttons, A);
        let shift = drive(&b, Seat::Driver, UiMode::None, 0xA0);
        assert_eq!((shift.buttons, shift.left_y), (0, 1.0));

        let normal = bound_keys_of(&b);
        assert!(normal.contains(&(C::A, vec![0x10, VK_RETURN])));
        for (seat, ui) in [(Seat::Passenger, UiMode::None), (Seat::Driver, UiMode::Menu)] {
            assert_eq!(drive(&b, seat, ui, 0xA0).buttons, A);
            assert_eq!(drive(&b, seat, ui, 0x20).buttons, X);
        }
        assert_eq!(driving_caps(&b, Seat::BoatDriver, layout).driving_label(6), Some(6));
        assert_eq!(drive(&b, Seat::BoatDriver, UiMode::None, 0x20).buttons, X);

        let b = parse("Handbrake = J\nHorn = H\nSprint = P\nA = Shift, J, H, Ctrl, WheelDown, K, L").unwrap();
        assert!(driving_keys_of(&b).contains(&(LITERAL_A_SLOT, vec![b'K', b'L'])));
        assert_eq!(driving_caps(&b, Seat::Driver, layout), caps);
        assert_eq!(drive(&b, Seat::Driver, UiMode::None, b'K').buttons, A);
        assert_eq!(drive(&b, Seat::Driver, UiMode::None, b'J').buttons, X);
        for action in [4, 10, 9, 11, 12] {
            let claimed = PadLayout::with_routes(&[(6, 7), (action, 6)]);
            assert_eq!(driving_caps(&b, Seat::Driver, claimed).driving_label(6), Some(action));
        }
        let ambiguous = PadLayout::with_routes(&[(6, 7), (10, 6), (12, 6)]);
        assert_eq!(driving_caps(&b, Seat::Driver, ambiguous).driving_label(6), None);
        for text in ["Handbrake = none\nA = Enter", "A = none", "A = Ctrl, Space, WheelUp"] {
            let b = parse(text).unwrap();
            assert_eq!(driving_caps(&b, Seat::Driver, layout).driving_label(6), None);
        }
    }

    #[test]
    fn literal_driving_prompts_skip_lean_and_horn_even_without_a_handbrake() {
        use larp_core::pad::{PadControl as C, VK_RETURN};
        for (seat, text) in [
            (Seat::BoatDriver, DEFAULT_BINDINGS_INI),
            (Seat::Driver, "Handbrake = none\nA = Shift, Enter\nX = Space, X"),
        ] {
            let b = parse(text).unwrap();
            let caps = driving_caps(&b, seat, PadLayout::default());
            assert_eq!(caps.driving_label(6), Some(6));
            assert_eq!(caps.driving_label(7), None); // Space remains usable
            let keys = driving_keys_of(&b);
            let shown = keys.iter().find(|(c, _)| *c == larp_game::prompts::LITERAL_A_SLOT).unwrap().1[0];
            assert_eq!(shown, VK_RETURN);
            for (vk, buttons, lean) in [(0xA0, 0, 1.0), (shown, A, 0.0), (0x20, X, 0.0)] {
                let pad = flight_pad(&b, &[vk], seat, UiMode::None);
                assert_eq!((pad.buttons, pad.left_y), (buttons, lean));
            }
            assert_eq!(flight_pad(&b, &[], seat, UiMode::None), PadState::default());
        }
        let b = parse("Horn = H\nB = H, R\nX = Ctrl, K").unwrap();
        let keys = driving_keys_of(&b);
        assert!(keys.contains(&(C::B, vec![b'R'])));
        assert!(keys.contains(&(C::X, vec![b'K'])));
        for seat in [Seat::Driver, Seat::BoatDriver] {
            let caps = driving_caps(&b, seat, PadLayout::default());
            assert_eq!(caps.driving_label(5), Some(5));
            assert_eq!(caps.driving_label(7), Some(7));
            assert_eq!(flight_pad(&b, b"HRK", seat, UiMode::None).buttons, LEFT_STICK | B | X);
        }
    }

    #[test]
    fn land_handbrake_fallbacks_respect_custom_bindings_and_explicit_routes() {
        use larp_core::pad::PadControl as C;
        let b = parse("Handbrake = J\nHorn = H\nX = J, Shift, H, WheelUp, K, L\nB = J, R\n").unwrap();
        let keys = driving_keys_of(&b);
        assert!(keys.contains(&(C::X, vec![b'K', b'L'])));
        assert!(keys.contains(&(C::B, vec![b'R'])));
        let caps = driving_caps(&b, Seat::Driver, PadLayout::default());
        assert_eq!(caps.driving_label(7), Some(7));
        assert_eq!(caps.driving_label(5), Some(5));
        let boat = driving_caps(&b, Seat::BoatDriver, PadLayout::default());
        assert_eq!(boat.driving_label(7), None);
        assert_eq!(boat.driving_label(5), None);
        for action in [6, 10, 4, 11, 9, 12] {
            let layout = PadLayout::with_routes(&[(action, 7)]);
            assert_eq!(driving_caps(&b, Seat::Driver, layout).driving_label(7), Some(action));
        }
        for text in ["X = none", "X = Space", "X = Space, Ctrl, WheelUp"] {
            let b = parse(text).unwrap();
            assert!(driving_keys_of(&b).contains(&(C::X, Vec::new())));
        }
        for text in ["X = none", "X = Space, X\nHandbrake = none", "X = Space, X\nHandbrake = J"] {
            let b = parse(text).unwrap();
            assert_eq!(driving_caps(&b, Seat::Driver, PadLayout::default()).driving_label(7), None);
        }
    }

    #[test]
    fn driving_caps_are_sourced_from_the_players_bindings() {
        use larp_core::pad::PadControl as C;
        let b = parse("Horn = none\nLS = Ctrl, Num2\nHandbrake = Z\nMoveUp = I\nMoveDown = K\nRT = P, Mouse5\n").unwrap();
        let caps = driving_keys_of(&b);
        let keys = |control| caps.iter().find(|(c, _)| *c == control).unwrap().1.clone();
        assert_eq!(keys(C::LeftStick), [0x62]);
        assert_eq!(keys(C::A), [b'Z']);
        assert_eq!(keys(C::LeftTrigger), [b'K']);
        assert_eq!(keys(C::RightTrigger), [b'I']);
        assert_eq!(keys(C::RightShoulder), [6]);

        let bumper = |text| {
            let b = parse(text).unwrap();
            let pad = eval_pad(
                &b, |vk| vk == b'Q', Keys::default(), Seat::Driver, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
            );
            assert_eq!(pad.buttons, RIGHT_SHOULDER);
            driving_keys_of(&b).into_iter().find(|(c, _)| *c == C::RightShoulder).unwrap().1
        };
        assert_eq!(bumper("RT = P\nRB = Q\nMoveUp = W"), [b'Q']);
        assert_eq!(bumper("RT = Mouse5\nRB = Q, Mouse5, Ctrl"), [6, b'Q']);
    }

    #[test]
    fn boat_fire_can_use_the_land_handbrake_key_and_its_cap() {
        use larp_core::pad::PadControl as C;
        let b = parse("RT = P\nRB = Space\nHandbrake = Space\n").unwrap();
        let drive = |seat, layout| {
            let pad = eval_pad(
                &b, |vk| vk == 0x20, Keys::default(), seat, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls { layout, ..Default::default() },
            );
            (pad.buttons, driving_caps(&b, seat, layout))
        };
        assert!(driving_keys_of(&b).contains(&(C::A, vec![0x20])));
        let (buttons, caps) = drive(Seat::Driver, PadLayout::default());
        assert_eq!(buttons, A);
        assert_eq!(caps.driving_label(6), Some(6));
        let (buttons, caps) = drive(Seat::BoatDriver, PadLayout::default());
        assert_eq!(buttons, RIGHT_SHOULDER);
        assert_eq!(caps.driving_label(11), Some(6));
        assert_eq!(caps.driving_label(6), None);
        let (buttons, caps) = drive(Seat::BoatDriver, PadLayout::with_routes(&[(11, 7)]));
        assert_eq!(buttons, X);
        assert_eq!(caps.driving_label(7), Some(6));
        assert_eq!(caps.driving_label(11), None);

        let b = parse("RT = Mouse1\nRB = Space\nHandbrake = Space\n").unwrap();
        let caps = driving_caps(&b, Seat::BoatDriver, PadLayout::default());
        assert_eq!(caps.driving_label(11), Some(11)); // mouse still takes priority
    }

    #[test]
    fn remapped_mouse_aim_and_fire_are_separate_from_vehicle_throttle() {
        let b = parse(
            "MoveUp = W\nMoveDown = S\nLT = Mouse4, K\nRT = Mouse5\nVehicleAim = Mouse4\n",
        ).expect("custom vehicle bindings parse");
        let drive = |held_keys: &[u8], seat| {
            eval_pad(
                &b, |vk| held_keys.contains(&vk), Keys::default(), seat, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
            )
        };
        for seat in [Seat::Driver, Seat::BoatDriver] {
            let aim = drive(&[5, b'W'], seat);
            assert_eq!((aim.buttons, aim.left_trigger, aim.right_trigger), (0, 0.0, 1.0));
            let fire = drive(&[6, b'S'], seat);
            assert_eq!((fire.buttons, fire.left_trigger, fire.right_trigger), (RIGHT_SHOULDER, 1.0, 0.0));
            assert_eq!(drive(&[1], seat).buttons, 0);
            assert_eq!(drive(b"K", seat).left_trigger, 1.0);
        }
    }

    #[test]
    fn parse_supports_extended_keys_and_vehicle_options() {
        let b = parse(
            "KeyboardDriving = 0\n\
             VehicleAutoCenter = off\n\
             Focus = CapsLock, Mouse4\n\
             Handbrake = none\n\
             AircraftYawLeft = Mouse4\n\
             AircraftYawRight = Mouse5\n\
             RightStickMouse = LAlt\n",
        )
        .expect("extended bindings parse");
        assert!(!b.vehicle.keyboard_driving);
        assert_eq!(b.vehicle.auto_center, AutoCenterMode::Off);
        assert_eq!(b.focus, vec![0x14, 5]);
        assert_eq!(b.handbrake, 0);
        assert_eq!(b.aircraft_yaw_left, 5);
        assert_eq!(b.aircraft_yaw_right, 6);
        assert_eq!(b.right_stick_mouse, 0xA4);
    }

    #[test]
    fn driving_separates_horn_and_lean_and_keeps_non_modifier_ls() {
        let press = |b: &Bindings, vk| {
            let keys = ks(&[vk]);
            eval_pad(
                b, |key| key_held(keys, key), keys, Seat::Driver, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
            )
        };
        for ctrl in [0xA2, 0xA3] {
            let pad = press(&stock_bindings(), ctrl);
            assert_eq!(pad.buttons, 0);
            assert_eq!(pad.left_y, -1.0);
        }
        let custom = parse("LS = Shift\nA = Shift\n").unwrap();
        assert_eq!(press(&custom, 0xA0).buttons, 0);
        let stock = stock_bindings();
        let horn = press(&stock, b'N');
        assert_eq!(horn.buttons, LEFT_STICK);
        assert_eq!(horn.left_y, 0.0);
        assert_eq!(press(&parse("Horn = none").unwrap(), b'N').buttons, 0);
        assert_eq!(press(&parse("Horn = P").unwrap(), b'P').buttons, LEFT_STICK);
        let foot = |vk| {
            let keys = ks(&[vk]);
            eval_pad(
                &stock, |key| key_held(keys, key), keys, Seat::None, false, false,
                UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
            )
        };
        assert_eq!(foot(b'N').buttons, 0);
        assert_eq!(foot(0xA2).buttons, LEFT_STICK);
        assert_eq!(press(&custom, 0xA2).buttons, 0);
        for text in ["Y = N", "Y = 0x4E"] {
            let legacy = parse(text).unwrap();
            assert_eq!(legacy.horn, 0);
            assert_eq!(press(&legacy, b'N').buttons, Y);
        }
        assert_eq!(parse("MoveUp = N").unwrap().horn, 0);
        assert_eq!(parse("Headlights = N").unwrap().horn, 0);
        assert_eq!(parse("Y = N\nHorn = N").unwrap().horn, b'N');
        let sides = parse("Horn = LCtrl\nHandbrake = LShift").unwrap();
        for (vk, button, lean) in [(0xA2, LEFT_STICK, 0.0), (0xA3, 0, -1.0), (0xA0, A, 0.0), (0xA1, 0, 1.0)] {
            let pad = press(&sides, vk);
            assert_eq!((pad.buttons, pad.left_y), (button, lean));
        }
        let generic = parse("Horn = Ctrl\nHandbrake = Shift").unwrap();
        for vk in [0xA0, 0xA1, 0xA2, 0xA3] {
            assert_eq!(press(&generic, vk).left_y, 0.0);
        }
        let numpad = parse("LS = Num2\n").unwrap();
        assert_eq!(press(&numpad, 0x62).buttons, LEFT_STICK);
    }

    #[test]
    fn driving_remaps_gas_brake_lean_handbrake_and_cinematic_auto_drive() {
        let b = stock_bindings();
        let keys = ks(&[b'W', 0xA0, 0x20]);
        let held = |vk: u8| key_held(keys, vk);
        let pad = eval_pad(&b, held, keys, Seat::Driver, false, false, UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default());
        assert_eq!(pad.right_trigger, 1.0);
        assert_eq!(pad.left_trigger, 0.0);
        assert_eq!(pad.left_y, 1.0);
        assert_eq!(pad.buttons, A, "Space sends A handbrake and suppresses X");

        // Driving with Shift alone (A = Shift, Enter) leans forward without pressing A handbrake.
        let lean_only = eval_pad(
            &b,
            |vk| key_held(ks(&[0xA0]), vk),
            ks(&[0xA0]),
            Seat::Driver,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls::default(),
        );
        assert_eq!(lean_only.left_y, 1.0);
        assert_eq!(lean_only.buttons, 0, "Shift leans while driving without triggering A handbrake");

        // Normal driving: LMB fires RB, RMB does not brake or press LB.
        let lmb = eval_pad(
            &b, |vk| vk == 1, Keys::default(), Seat::Driver, false, false,
            UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
        );
        assert_eq!(lmb.buttons, RIGHT_SHOULDER);
        assert_eq!(lmb.right_trigger, 0.0);
        let rmb = eval_pad(
            &b, |vk| vk == 2, Keys::default(), Seat::Driver, false, false,
            UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
        );
        assert_eq!(rmb.buttons, 0);
        assert_eq!(rmb.left_trigger, 0.0);

        // Radial wheel suppresses LMB -> RB.
        let wheel = eval_pad(
            &b, |vk| vk == 1, Keys::default(), Seat::Driver, false, true,
            UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
        );
        assert_eq!((wheel.buttons, wheel.right_trigger), (0, 1.0));

        // Cinematic Camera: Space yields back to X (Auto Drive), LMB/RMB stay RT/LT.
        let cin = eval_pad(
            &b,
            |vk| vk == 0x20 || vk == 1 || vk == 2,
            ks(&[0x20]),
            Seat::Driver,
            true,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls::default(),
        );
        assert_eq!(cin.buttons, X);
        assert_eq!((cin.left_trigger, cin.right_trigger), (1.0, 1.0));

        // Hold D-Pad Down (Quick Nav / Camera overlay) in a car yields Space -> X
        // (`CAMERA 1 / 2 / 3 [Space]`) while keeping W accelerating.
        let qnav_keys = ks(&[b'W', 40, 0x20]);
        let qnav = eval_pad(
            &b,
            |vk| key_held(qnav_keys, vk),
            qnav_keys,
            Seat::Driver,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls::default(),
        );
        assert_eq!(qnav.right_trigger, 1.0);
        assert_eq!(qnav.buttons, DOWN | X, "Hold Down + Space sends X for CAMERA 1/2/3, not A handbrake");

        // Literal X key in a car always sends Xbox X without triggering Handbrake.
        let lit_x = eval_pad(
            &b,
            |vk| vk == b'X',
            ks(b"X"),
            Seat::Driver,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls::default(),
        );
        assert_eq!(lit_x.buttons, X);
    }

    #[test]
    fn a_rebind_click_stays_suppressed_when_f10_closes_before_release() {
        let swallowed = AtomicU32::new(0);
        let captured = AtomicU8::new(0);
        for (down, up, param, vk) in [
            (wm::WM_LBUTTONDOWN, wm::WM_LBUTTONUP, 0, 1),
            (wm::WM_RBUTTONDOWN, wm::WM_RBUTTONUP, 0, 2),
            (wm::WM_MBUTTONDOWN, wm::WM_MBUTTONUP, 0, 4),
            (wm::WM_XBUTTONDOWN, wm::WM_XBUTTONUP, 1 << 16, 5),
            (wm::WM_XBUTTONDOWN, wm::WM_XBUTTONUP, 2 << 16, 6),
        ] {
            assert!(rebind_button(down, param, &swallowed, &captured));
            assert_eq!(captured.swap(0, Acquire), vk);
            assert_eq!(swallowed.load(Relaxed), 1 << vk);
            // Up must reach normal release handling, not be re-captured.
            assert!(!rebind_button(up, param, &swallowed, &captured));
            assert_eq!(captured.load(Acquire), 0);
            swallowed.fetch_and(0, Relaxed);
        }
    }

    #[test]
    fn a_click_that_brings_the_window_to_the_front_presses_nothing() {
        // `WM_MOUSEACTIVATE`'s lParam: the hit test, then the mouse message.
        let activate = |hit: u32, mouse: u32| ((mouse as isize) << 16) | hit as isize;
        let client = activate(wm::HTCLIENT, wm::WM_LBUTTONDOWN);
        ACTIVATING.store(0, Relaxed);
        FOCUS_CLICK.store(0, Relaxed);
        // The activating click: its down and its up are not seen.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, client));
        assert_ne!(ignored_buttons() & (1 << 1), 0);
        assert!(focus_click(wm::WM_LBUTTONDOWN, 0, 0));
        assert_eq!(FOCUS_CLICK.load(Relaxed), 1 << 1);
        assert!(focus_click(wm::WM_LBUTTONUP, 0, 0));
        assert_eq!(FOCUS_CLICK.load(Relaxed), 0);
        // The next click, in the window already in front, is a click.
        assert!(!focus_click(wm::WM_LBUTTONDOWN, 0, 0));
        assert!(!focus_click(wm::WM_LBUTTONUP, 0, 0));
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, activate(wm::HTCLIENT, wm::WM_XBUTTONDBLCLK)));
        assert!(focus_click(wm::WM_XBUTTONDBLCLK, 2 << 16, 0));
        assert!(focus_click(wm::WM_XBUTTONUP, 2 << 16, 0));
        // Mouse5 (XBUTTON2) activating, then the focus lost before its up:
        // nothing stays ignored, and no later click is taken for it.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, activate(wm::HTCLIENT, wm::WM_XBUTTONDOWN)));
        assert!(focus_click(wm::WM_XBUTTONDOWN, 2 << 16, 0));
        assert_eq!(FOCUS_CLICK.load(Relaxed), 1 << 6);
        assert!(!focus_click(wm::WM_KILLFOCUS, 0, 0));
        assert_eq!(FOCUS_CLICK.load(Relaxed), 0);
        assert!(!focus_click(wm::WM_RBUTTONDOWN, 0, 0));
        // A focus lost between the activation and its click: no click is eaten.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, client));
        assert!(!focus_click(wm::WM_KILLFOCUS, 0, 0));
        assert!(!focus_click(wm::WM_LBUTTONDOWN, 0, 0));
        assert!(!focus_click(wm::WM_LBUTTONUP, 0, 0));
        // A framed window activated from its title bar: that click is the
        // frame's (`WM_NCLBUTTONDOWN`), and the first click inside is a click.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, activate(wm::HTCAPTION, wm::WM_NCLBUTTONDOWN)));
        assert!(!focus_click(wm::WM_NCLBUTTONDOWN, 0, 0));
        assert!(!focus_click(wm::WM_LBUTTONDOWN, 0, 0));
        assert!(!focus_click(wm::WM_LBUTTONUP, 0, 0));
        assert_eq!(FOCUS_CLICK.load(Relaxed), 0);
        // Activation with no client button down must not eat the next click.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, activate(wm::HTCLIENT, wm::WM_MOUSEMOVE)));
        assert!(!focus_click(wm::WM_LBUTTONDOWN, 0, 0));
        // Native bindings ignore an activating button too.
        assert!(!focus_click(wm::WM_MOUSEACTIVATE, 0, activate(wm::HTCLIENT, wm::WM_RBUTTONDOWN)));
        assert!(focus_click(wm::WM_RBUTTONDOWN, 0, 0));
        assert_ne!(ignored_buttons() & (1 << 2), 0);
        assert!(focus_click(wm::WM_RBUTTONUP, 0, 0));
        assert_eq!(ignored_buttons() & (1 << 2), 0);
    }

    #[test]
    fn boat_driver_keeps_space_as_x_jump_with_ws_throttle() {
        let b = stock_bindings();
        let keys = ks(&[b'W', 0x20]);
        let held = |vk: u8| key_held(keys, vk);
        let pad = eval_pad(
            &b, held, keys, Seat::BoatDriver, false, false,
            UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
        );
        assert_eq!(pad.right_trigger, 1.0);
        assert_eq!(pad.buttons, X, "Boats keep Space as X for boat-to-boat jump");
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_pad(
        b: &Bindings,
        held: impl Fn(u8) -> bool,
        keys: Keys,
        seat: Seat,
        cinematic: bool,
        radial_wheel: bool,
        ui: UiMode,
        ui_pad: PadState,
        sprint_buttons: u32,
        mouse_stick: [f32; 2],
        gameplay_controls: GameplayControls,
    ) -> PadState {
        eval_pad_at(
            b, held, keys, seat, cinematic, radial_wheel, ui, ui_pad, sprint_buttons, mouse_stick,
            gameplay_controls, &mut GasRamp::default(), Instant::now(),
        )
    }

    fn flight_pad(b: &Bindings, vks: &[u8], seat: Seat, ui: UiMode) -> PadState {
        let keys = ks(vks);
        eval_pad(
            b, |vk| key_held(keys, vk), keys, seat, false, false, ui, PadState::default(),
            0, [0.0; 2], GameplayControls::default(),
        )
    }

    #[test]
    fn desktop_key_names_drive_buttons_and_prompts() {
        use larp_core::pad::PadControl;

        for (alias, label, vk) in [("mb4", "Mouse4", 5), ("MB5", "Mouse5", 6), ("Bksp", "Backspace", 8)] {
            let b = parse_bindings(&format!("B = {alias}, R\nHorn = {alias}"), true).unwrap();
            assert_eq!(vk_name(vk), label);
            assert!(bound_keys_of(&b).contains(&(PadControl::B, vec![vk, b'R'])));
            assert_eq!(flight_pad(&b, &[vk], Seat::None, UiMode::Menu).buttons, B);
            assert_eq!(flight_pad(&b, &[vk], Seat::Driver, UiMode::None).buttons, LEFT_STICK);
        }
    }

    #[test]
    fn malformed_virtual_keys_cannot_claim_an_action() {
        for name in ["MB6", "0x+41", "0X+1", "0x", "0x00", "0xff", "0x100", "0xＡ"] {
            assert_eq!(key(name), None, "{name}");
            assert!(parse_bindings(&format!("B = {name}"), true).is_err());
        }
        assert_eq!(key(" 0X4a "), Some(b'J'));
    }

    #[test]
    fn legacy_pitch_names_preserve_custom_axes_and_explicit_unbinds() {
        let b = parse_bindings("MoveUp = W\nAircraftPitchDown = Num8\naircraftpitchup = Num2", true).unwrap();
        let fly = |vk| flight_pad(&b, &[vk], Seat::AircraftPilot, UiMode::None);
        assert_eq!((fly(0x68).left_y, fly(0x62).left_y), (1.0, -1.0));
        assert_eq!((fly(0xA0).left_y, fly(0xA2).left_y, fly(b'W').right_trigger), (0.0, 0.0, 1.0));

        let partial = "MoveUp = W\r\nAircraftPitchUp = none\r\n";
        let saved = upsert_ini_key(partial, "AircraftPitchForward", &[], "Num8");
        assert_eq!(saved, format!("{partial}AircraftPitchForward = Num8\r\n"));
        let b = parse_bindings(&saved, true).unwrap();
        let fallback = flight_pad(&b, b"W", Seat::AircraftPilot, UiMode::None);
        assert_eq!((fallback.left_y, fallback.right_trigger), (1.0, 0.0));
    }

    #[test]
    fn live_edit_replaces_pitch_aliases_without_losing_other_keys() {
        let this = concat!(module_path!(), "::live_edit_replaces_pitch_aliases_without_losing_other_keys");
        let Some(path) = alone_with_bindings(this, true) else { return };
        let ini = "# keep\r\nAircraftPitchDown = Num8\r\nAircraftPitchForward = Num9\r\nAircraftPitchUp = Num2\r\nB = MB5\r\n";
        save_atomic(&path, ini).unwrap();
        let start = Instant::now();
        while format_binding("AircraftPitchForward") != "Num8, Num9" {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(format_binding("B"), "Mouse5");
        assert_eq!(format_binding("AircraftPitchDown"), "Num8, Num9");
        assert_eq!(text_of(&path).unwrap(), ini);
        set_binding("AircraftPitchForward", Some(0x67)).unwrap();
        assert_eq!(text_of(&path).unwrap(), "# keep\r\nAircraftPitchForward = Num7\r\nAircraftPitchUp = Num2\r\nB = MB5\r\n");
        assert_eq!(load_bindings().unwrap().flight.pitch, [vec![0x67], vec![0x62]]);
        set_binding("aircraftPitchUp", None).unwrap();
        let saved = text_of(&path).unwrap();
        assert!(!saved.contains("AircraftPitchUp"));
        assert!(saved.contains("AircraftPitchBack = none"));
        assert_eq!(format_binding("AircraftPitchBack"), "(unbound)");
        assert!(parse(&saved).unwrap().axes[11].is_empty());
    }

    #[test]
    fn aircraft_defaults_and_old_files_separate_throttle_pitch_and_gear() {
        for b in [parse(DEFAULT_BINDINGS_INI).unwrap(), stock_bindings()] {
            let fly = |vks| flight_pad(&b, vks, Seat::AircraftPilot, UiMode::None);
            let takeoff = fly(&[b'W', 0xA2]);
            assert_eq!((takeoff.right_trigger, takeoff.left_y, takeoff.buttons), (1.0, -1.0, 0));
            let descent = fly(&[b'S', 0xA1]);
            assert_eq!((descent.left_trigger, descent.left_y, descent.buttons), (1.0, 1.0, 0));
            assert_eq!(fly(b"W").left_y, 0.0);
            assert_eq!(fly(b"D").left_x, 1.0);
            assert_eq!(fly(&[1]).right_trigger, 1.0);
            assert_eq!(fly(&[2]).left_trigger, 1.0);
            assert_eq!(fly(b"G").buttons, LEFT_STICK);
            assert_eq!(fly(&[13]).buttons, A);
            let overlay = fly(&[40, b'W', 0xA0, b'G', b'Q', 0x20]);
            assert_eq!((overlay.right_trigger, overlay.left_y), (1.0, 1.0));
            assert_eq!(overlay.buttons, DOWN | LEFT_STICK | RIGHT_SHOULDER | X);
            let native = b.flight.native(b.native_actions);
            assert_eq!((native.quick_throw, native.dive), (0, 0));
            assert_eq!((b.native_actions.quick_throw, b.native_actions.dive), (b'G', 0x11));
        }
    }

    #[test]
    fn aircraft_bumper_yaw_is_off_unless_explicitly_enabled() {
        assert!(!parse(DEFAULT_BINDINGS_INI).unwrap().native_actions.aircraft_bumper_yaw);
        let old = parse("AircraftYawRight = D\n").unwrap();
        assert!(!old.native_actions.aircraft_bumper_yaw);
        let enabled = parse("AircraftBumperYaw = 1\nAircraftYawRight = D\n").unwrap();
        assert!(enabled.native_actions.aircraft_bumper_yaw);
        assert_eq!(enabled.aircraft_yaw_right, old.aircraft_yaw_right);
        assert!(parse("AircraftBumperYaw = invalid\n").is_err());
    }

    fn classic_aircraft_ini() -> String {
        let file = DEFAULT_BINDINGS_INI.replace("AircraftBumperYaw = 0", "AircraftBumperYaw = 1")
            .replace("AircraftYawLeft = Q", "AircraftYawLeft = A")
            .replace("AircraftYawRight = E", "AircraftYawRight = D")
            .replace("AircraftPitchForward = Shift", "AircraftPitchForward = Num8")
            .replace("AircraftPitchBack = Ctrl", "AircraftPitchBack = Num5");
        format!("{file}AircraftRollLeft = Num4\nAircraftRollRight = Num6\nAircraftFire = Space\n")
    }

    #[test]
    fn aircraft_tenkeyless_reads_custom_look_keys_and_falls_back_on_conflicts() {
        let ini = classic_aircraft_ini().replace("AircraftTenkeyless = 0", "AircraftTenkeyless = 1");
        let custom = parse(&ini.replace("LookLeft = J", "LookLeft = P")).unwrap();
        assert_eq!(flight_pad(&custom, b"P", Seat::AircraftPilot, UiMode::None).left_x, -1.0);
        for (from, to) in [
            ("LookLeft = J", "LookLeft = I"),
            ("LookLeft = J", "LookLeft = A"),
            ("LookLeft = J", "LookLeft = none"),
            ("LookUp = I", "LookUp = Mouse1"),
        ] {
            let b = parse(&ini.replace(from, to)).unwrap();
            assert!(b.aircraft_tenkeyless && b.tenkeyless_flight.is_none(), "{to}");
            assert_eq!(flight_pad(&b, &[0x64], Seat::AircraftPilot, UiMode::None).left_x, -1.0);
        }
    }


    #[test]
    fn classic_aircraft_axes_fire_and_gear_are_independent() {
        let b = parse(&classic_aircraft_ini()).unwrap();
        let fly = |vks| flight_pad(&b, vks, Seat::AircraftPilot, UiMode::None);
        let state = |p: PadState| (p.left_x, p.left_y, p.left_trigger, p.right_trigger, p.buttons);
        for (vks, expected) in [
            (&b"W"[..], (0.0, 0.0, 0.0, 1.0, 0)),
            (&b"S"[..], (0.0, 0.0, 1.0, 0.0, 0)),
            (&b"A"[..], (0.0, 0.0, 0.0, 0.0, X)),
            (&b"D"[..], (0.0, 0.0, 0.0, 0.0, B)),
            (&[0x64][..], (-1.0, 0.0, 0.0, 0.0, 0)),
            (&[0x66][..], (1.0, 0.0, 0.0, 0.0, 0)),
            (&[0x68][..], (0.0, 1.0, 0.0, 0.0, 0)),
            (&[0x65][..], (0.0, -1.0, 0.0, 0.0, 0)),
            (&[0x20][..], (0.0, 0.0, 0.0, 0.0, RIGHT_SHOULDER)),
            (&b"G"[..], (0.0, 0.0, 0.0, 0.0, LEFT_STICK)),
            (&b"Q"[..], (0.0, 0.0, 0.0, 0.0, 0)),
            (&[0x64, 0x66, 0x68, 0x65][..], (0.0, 0.0, 0.0, 0.0, 0)),
        ] {
            assert_eq!(state(fly(vks)), expected, "{vks:?}");
        }
        let combined = fly(&[b'W', b'A', 0x66, 0x68, 0x20]);
        assert!(combined.left_x > 0.7 && combined.left_y > 0.7);
        assert_eq!((combined.right_trigger, combined.buttons), (1.0, X | RIGHT_SHOULDER));
        assert_eq!(fly(&[]).buttons, 0);
    }

    #[test]
    fn alternate_layout_yields_to_overlays_and_preserves_drone_controls() {
        let file = classic_aircraft_ini().replace("AircraftTenkeyless = 0", "AircraftTenkeyless = 1");
        let b = parse(&file).unwrap();
        let pilot = Seat::AircraftPilot;
        let sample = |keys: &[u8], wheel| {
            let state = ks(keys);
            eval_pad(&b, |vk| key_held(state, vk), state, pilot, false, wheel,
                UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default())
        };
        let flying = sample(b"WI", false);
        assert_eq!((flying.right_trigger, flying.left_y, flying.right_y), (1.0, 1.0, 0.0));
        assert_eq!(sample(b"J", false).left_x, -1.0);
        for pad in [sample(&[b'I', 0x28], false), sample(b"I", true)] {
            assert_eq!((pad.left_y, pad.right_y), (0.0, 1.0));
        }
        assert_eq!(b.flight_for(pilot).native_yaw(&b, |_| false), *b"AD");
        let stock = parse(DEFAULT_BINDINGS_INI).unwrap();
        for vks in [b"QA".as_slice(), b"I", b"J", b"G", b" ", &[0x64], &[0xA0]] {
            let drone = |layout| flight_pad(layout, vks, Seat::DronePilot, UiMode::None);
            assert_eq!(drone(&b), drone(&stock));
        }
    }

    #[test]
    fn dormant_flight_edits_preserve_legacy_defaults_and_unrelated_keys() {
        let old = DEFAULT_BINDINGS_INI.replace("AutoPadLayout = 1\n", "")
            .replace("AircraftPitchForward = Shift\nAircraftPitchBack = Ctrl\n", "");
        let custom = format!("{old}AircraftRollLeft = Num4\nAircraftRollRight = Num6\nAircraftFire = H\n");
        let off = parse(&custom).unwrap();
        assert!(off.auto_pad_layout);
        assert_eq!(off.flight.pitch, [vec![0x10], vec![0x11]]);
        assert!(off.flight.roll[0].is_empty());
        assert_eq!(off.flight.native(off.native_actions).headlights, b'H');
        let on = parse(&custom.replace("AircraftBumperYaw = 0", "AircraftBumperYaw = 1")).unwrap();
        assert_eq!(on.flight.native(on.native_actions).headlights, 0);
        assert_eq!(flight_pad(&on, b"H", Seat::AircraftPilot, UiMode::None).buttons, RIGHT_SHOULDER);
        assert_eq!(flight_pad(&on, b"H", Seat::Driver, UiMode::None), flight_pad(&off, b"H", Seat::Driver, UiMode::None));
        assert!(parse("MoveUp = W\nAircraftTenkeyless = wrong").is_err());
    }

    #[test]
    fn pilot_layout_changes_round_trip_and_keep_the_original_layout_choice() {
        let this = concat!(module_path!(), "::pilot_layout_changes_round_trip_and_keep_the_original_layout_choice");
        let Some(path) = alone_with_bindings(this, false) else { return };
        let old = DEFAULT_BINDINGS_INI.replace("AutoPadLayout = 1\n", "");
        save_atomic(&path, &format!("{old}# retain this\nAircraftFire = Space\n")).unwrap();
        set_aircraft_bumper_yaw_enabled(true).unwrap();
        assert!(auto_pad_layout_enabled());
        set_aircraft_tenkeyless_enabled(true).unwrap();
        for (key, vk) in [("AircraftRollLeft", 0x64), ("AircraftRollRight", 0x66), ("AircraftFire", b'H')] {
            set_binding(key, Some(vk)).unwrap();
            assert_eq!(format_binding(key), vk_name(vk));
        }
        let loaded = parse(&text_of(&path).unwrap()).unwrap();
        assert!(loaded.aircraft_tenkeyless && loaded.tenkeyless_flight.is_some());
        assert_eq!(loaded.flight.fire, b'H');
        set_aircraft_bumper_yaw_enabled(false).unwrap();
        assert!(aircraft_tenkeyless_enabled() && !aircraft_bumper_yaw_enabled());
        let saved = text_of(&path).unwrap();
        assert!(saved.contains("# retain this") && saved.contains("AircraftRollLeft = Num4"));
        assert!(parse(&saved).unwrap().tenkeyless_flight.is_none());
        set_binding("AircraftFire", None).unwrap();
        assert_eq!(format_binding("AircraftFire"), "(unbound)");
    }

    #[test]
    fn dedicated_yaw_keeps_phone_buttons_and_pad_fallback() {
        let b = parse_bindings("AircraftYawLeft = U\nAircraftYawRight = I\nB = Backspace", true).unwrap();
        assert_eq!(b.flight.native_yaw(&b, |_| false), [b'U', b'I']);
        let press = |vks: &[u8], seat, ready| {
            let keys = ks(vks);
            let controls = GameplayControls { aircraft_native_yaw: ready, ..Default::default() };
            eval_pad(&b, |vk| key_held(keys, vk), keys, seat, false, false, UiMode::None,
                PadState::default(), 0, [0.0; 2], controls).buttons & (X | B)
        };
        for (key, bit) in [(b'U', X), (b'I', B)] {
            assert_eq!(press(&[key], Seat::AircraftPilot, false), bit);
            assert_eq!(press(&[key], Seat::AircraftPilot, true), 0);
            assert_eq!(press(&[key, 8], Seat::AircraftPilot, true), B);
            assert_eq!(press(&[], Seat::AircraftPilot, true), 0);
        }
        assert_eq!(press(b"QE", Seat::DronePilot, true), X | B);
    }

    #[test]
    fn yaw_keys_yield_to_navigation_flight_axes_and_wheel_pulses() {
        let keys = |text, vk| {
            let b = parse_bindings(text, true).unwrap();
            b.flight.native_yaw(&b, |key| key == vk)
        };
        assert_eq!(keys("DpadDown = J", b'J'), [0; 2]);
        assert_eq!(keys("DpadDown = J", 0), [b'Q', b'E']);
        assert_eq!(keys("MoveUp = W\nAircraftYawLeft = W", 0), [0, b'E']);
        assert_eq!(keys("AircraftYawRight = WheelDown", 0), [0; 2]);
        assert_eq!(keys("DpadDown = WheelUp", 0), [0; 2]);
    }

    #[test]
    fn drone_races_keep_stock_flight_keys_and_prompts_after_aircraft_edits() {
        let this = concat!(module_path!(), "::drone_races_keep_stock_flight_keys_and_prompts_after_aircraft_edits");
        let Some(path) = alone_with_bindings(this, false) else { return };
        let stock = load_bindings().unwrap();
        assert!(stock.drone_flight.is_none());
        for (action, vk) in [
            ("AircraftYawLeft", b'U'), ("AircraftYawRight", b'O'), ("AircraftGear", b'P'),
            ("AircraftPitchForward", 0x68), ("AircraftPitchBack", 0x62),
        ] {
            set_binding(action, Some(vk)).unwrap();
        }
        let b = load_bindings().unwrap();
        let before = text_of(&path).unwrap();
        let drone = Seat::DronePilot;
        let pilot = Seat::AircraftPilot;
        for keys in [
            &b"WD"[..], b"SA", b"Q", b"E", b"U", b"O", b"G", b"P", b" ",
            &[0xA0], &[0xA2], &[0x68], &[0x62], &[0x28, b'Q', 0x20],
        ] {
            assert_eq!(
                flight_pad(&b, keys, drone, UiMode::None), flight_pad(&stock, keys, pilot, UiMode::None),
                "{keys:?}",
            );
        }
        assert_eq!(b.flight_for(drone).caps.foot_label(7), Some(11));
        assert_eq!(b.flight_for(drone).caps.foot_label(11), Some(7));
        assert_eq!(b.flight_for(pilot).caps, larp_game::prompts::KeyCapLayout::default());
        assert_eq!(flight_pad(&b, b"U", pilot, UiMode::None).buttons, X);
        assert_eq!(flight_pad(&b, b"P", pilot, UiMode::None).buttons, LEFT_STICK);
        assert_eq!(flight_pad(&b, &[0x68], pilot, UiMode::None).left_y, 1.0);
        let native = |seat| b.flight_for(seat).native(b.native_actions);
        assert_eq!(native(drone).quick_throw, 0);
        assert_eq!(native(pilot).quick_throw, b'G');
        assert_eq!(text_of(&path).unwrap(), before);
        assert_eq!(parse(&before).unwrap().flight.gear, b'P');
    }

    #[test]
    fn drone_flight_keeps_shared_keys_and_respects_conflicts() {
        let b = parse("MoveUp = T\nY = G\nAircraftGear = P\nAircraftYawLeft = U").unwrap();
        let drone = Seat::DronePilot;
        assert_eq!(flight_pad(&b, b"T", drone, UiMode::None).right_trigger, 1.0);
        assert_eq!(flight_pad(&b, b"G", drone, UiMode::None).buttons, Y);
        assert_eq!(b.flight_for(drone).gear, 0);
        assert_eq!(b.flight_for(Seat::AircraftPilot).gear, b'P');
        assert_eq!(flight_pad(&b, b"T", drone, UiMode::Menu).right_trigger, 0.0);
        for (driving, forced, context) in [
            (false, false, StickContext::Idle), (true, true, StickContext::Idle),
            (true, false, StickContext::Minigame),
        ] {
            assert_eq!(control_seat(drone, driving, forced, context), Seat::None);
        }
    }

    #[test]
    fn aircraft_follows_rebound_keys_and_only_consumes_active_sides() {
        let b = parse(
            "MoveUp = I, Z\nMoveDown = K\nLookUp = I\nLookDown = K\nA = Shift, Enter\nLS = Ctrl, Num5\n\
             AircraftPitchForward = LShift, Num8\nAircraftPitchBack = Num2\nLandingGear = P\nQuickThrow = P",
        ).unwrap();
        let fly = |vks| flight_pad(&b, vks, Seat::AircraftPilot, UiMode::None);
        let up = fly(&[b'I', 0x62]);
        assert_eq!((up.right_trigger, up.left_y, up.right_y), (1.0, -1.0, 0.0));
        let down = fly(&[b'K', 0x68]);
        assert_eq!((down.left_trigger, down.left_y, down.right_y), (1.0, 1.0, 0.0));
        assert_eq!(fly(b"Z").right_trigger, 1.0);
        assert_eq!(fly(b"W").right_trigger, 0.0);
        assert_eq!(fly(&[0xA0]).buttons, 0);
        assert_eq!(fly(&[0xA1]).buttons, A);
        assert_eq!(fly(&[0xA0, 0xA1]).buttons, A);
        assert_eq!(fly(&[0x65]).buttons, LEFT_STICK);
        assert_eq!(fly(b"P").buttons, LEFT_STICK);
        assert_eq!(fly(b"G").buttons, 0);
        assert_eq!(b.flight.native(b.native_actions).quick_throw, 0);
        let changed = parse("aircraft_gear = P\nMoveUp = Z\nQuickThrow = G").unwrap();
        assert_eq!(changed.flight.native(changed.native_actions).quick_throw, b'G');
        let unbound = parse("AircraftGear = none\nLS = Ctrl\nMoveUp = W").unwrap();
        assert_eq!(unbound.flight.gear, 0);
        assert_eq!(flight_pad(&unbound, &[0xA2], Seat::AircraftPilot, UiMode::None).buttons, LEFT_STICK);
    }

    #[test]
    fn aircraft_invalid_pitch_pairs_keep_stick_and_do_not_steal_keys() {
        for config in [
            "AircraftPitchForward = Num8",
            "AircraftPitchBack = none",
            "AircraftPitchForward = W\nAircraftPitchBack = S",
            "AircraftPitchForward = Q\nAircraftPitchBack = E",
            "AircraftPitchForward = I\nAircraftPitchBack = K",
            "AircraftPitchForward = Shift\nAircraftPitchBack = LShift",
            "AircraftPitchForward = Num8\nAircraftPitchBack = Num8",
            "AircraftPitchForward = Num8\nAircraftPitchBack = G",
            "AircraftPitchForward = Mouse1\nAircraftPitchBack = Mouse2",
            "Y = Shift", "Y = G\nLS = Ctrl",
        ] {
            let b = parse(&format!(
                "MoveUp = W\nMoveDown = S\nLookUp = I\nLookDown = K\nRT = Mouse1\nLT = Mouse2\n{config}"
            )).unwrap();
            let pad = flight_pad(&b, b"W", Seat::AircraftPilot, UiMode::None);
            assert_eq!((pad.right_trigger, pad.left_y), (0.0, 1.0), "{config}");
        }
        let b = parse("Y = G\nLS = Ctrl").unwrap();
        assert_eq!(flight_pad(&b, b"G", Seat::AircraftPilot, UiMode::None).buttons, Y);
        assert_eq!(flight_pad(&b, &[0xA2], Seat::AircraftPilot, UiMode::None).buttons, LEFT_STICK);
    }

    #[test]
    fn aircraft_first_live_edit_preserves_the_other_pitch_direction() {
        let legacy = "MoveUp = W\r\nMoveDown = S\r\n# AircraftPitchBack = P\r\nLandingGear = P\r\n";
        let edited = upsert_ini_key(legacy, "AircraftPitchForward", &[], "Num8");
        let parsed = parse_bindings(&edited, true).unwrap();
        assert_eq!(parsed.flight.pitch, [vec![0x68], vec![0x11]]);
        let cleared = upsert_ini_key(&edited, "AircraftPitchBack", &[], "none");
        let saved = upsert_ini_key(&cleared, "AircraftPitchForward", &[], "LShift");
        assert!(parse_bindings(&saved, true).unwrap().axes[11].is_empty());
        let gear = CONTROLS.iter().find(|m| m.key == "AircraftGear").unwrap();
        let saved = upsert_ini_key(&saved, gear.key, gear.aliases, "G");
        assert!(!saved.contains("LandingGear = P"));
        assert_eq!(parse_bindings(&saved, true).unwrap().flight.gear, b'G');
    }

    #[test]
    fn aircraft_requires_reachable_pitch_and_gear_keys() {
        for key in ["F5", "F6", "F7", "F8", "F9", "F10", "LBracket", "RBracket"] {
            for (fwd, back) in [(key, "Num2"), ("Num8", key)] {
                let b = parse(&format!(
                    "MoveUp = W\nAircraftPitchForward = {fwd}\nAircraftPitchBack = {back}",
                )).unwrap();
                let pad = flight_pad(&b, b"W", Seat::AircraftPilot, UiMode::None);
                assert_eq!((pad.right_trigger, pad.left_y), (0.0, 1.0), "{fwd}, {back}");
            }
            let b = parse(&format!("LS = Ctrl\nAircraftGear = {key}")).unwrap();
            assert_eq!(b.flight.gear, 0, "{key}");
            assert!(b.flight.pitch[0].is_empty(), "{key}");
        }
        let b = parse("AircraftPitchForward = F9, Num8\nAircraftPitchBack = Num2").unwrap();
        assert_eq!(b.flight.pitch, [vec![0x68], vec![0x62]]);
    }

    #[test]
    fn flight_reserves_only_assigned_wheel_directions() {
        for (key, up, down) in [("WheelUp", true, false), ("WheelDown", false, true)] {
            let b = parse(&format!("MoveUp = W\nAircraftGear = {key}")).unwrap();
            let cfg = b.flight.native(b.native_actions);
            assert!(cfg.wheel_weapon_switch);
            assert_eq!((cfg.reserve_wheel_up, cfg.reserve_wheel_down), (up, down));
            assert!(!b.native_actions.reserve_wheel_up && !b.native_actions.reserve_wheel_down);
        }
    }

    #[test]
    fn aircraft_overrides_are_pilot_only() {
        let b = stock_bindings();
        let pilot = Seat::AircraftPilot;
        for seat in [
            Seat::Passenger, Seat::None, control_seat(pilot, false, false, StickContext::Idle),
            control_seat(pilot, true, true, StickContext::Idle),
            control_seat(pilot, true, false, StickContext::Minigame),
        ] {
            let pad = flight_pad(&b, &[b'W', 0xA0, 0xA2, b'G'], seat, UiMode::None);
            assert_eq!((pad.right_trigger, pad.left_y, pad.buttons), (0.0, 1.0, A | LEFT_STICK));
        }
        let menu = flight_pad(&b, b"WG", pilot, UiMode::Menu);
        assert_eq!((menu.right_trigger, menu.left_y, menu.buttons), (0.0, 1.0, 0));
        for seat in [Seat::Driver, Seat::BoatDriver] {
            let car = flight_pad(&b, &[b'W', 0xA2, b'G'], seat, UiMode::None);
            assert_eq!((car.right_trigger, car.left_y, car.buttons), (1.0, -1.0, 0));
        }
    }

    #[test]
    fn pilot_yaw_and_fire_prompts_match_the_keys_during_throttle() {
        use larp_core::pad::PadControl as C;
        let b = parse(DEFAULT_BINDINGS_INI).unwrap();
        let normal = bound_keys_of(&b);
        let key = |control| normal.iter().find(|(c, _)| *c == control).unwrap().1[0];
        assert_eq!(b.flight.caps.foot_label(7), Some(11));
        assert_eq!(b.flight.caps.foot_label(11), Some(7));
        let (yaw, fire) = (key(C::RightShoulder), key(C::X));
        assert_eq!((yaw, fire), (b'Q', 0x20));
        let fly = |vks: &[u8]| flight_pad(&b, vks, Seat::AircraftPilot, UiMode::None);
        for (vk, button) in [(yaw, X), (fire, RIGHT_SHOULDER)] {
            for _ in 0..2 {
                let pad = fly(&[b'W', 0xA2, vk]);
                assert_eq!((pad.buttons, pad.left_y, pad.right_trigger), (button, -1.0, 1.0));
            }
            assert_eq!(fly(b"W").buttons, 0);
            assert_eq!(fly(&[]), PadState::default());
        }
        for alternate in [0, 1] {
            let text = format!("{DEFAULT_BINDINGS_INI}AircraftBumperYaw = 1\nAircraftTenkeyless = {alternate}\nAircraftFire = Space\n");
            let pilot = parse(&text).unwrap();
            let layout = pilot.flight_for(Seat::AircraftPilot);
            assert_eq!(layout.fire, fire);
            assert_eq!(layout.caps, b.flight.caps, "explicit Space must match the fallback prompts");
            for (vk, button) in [(yaw, X), (fire, RIGHT_SHOULDER)] {
                let pad = flight_pad(&pilot, &[b'W', vk], Seat::AircraftPilot, UiMode::None);
                assert_eq!((pad.buttons, pad.right_trigger), (button, 1.0));
            }
            let other = parse(&text.replace("AircraftFire = Space", "AircraftFire = H")).unwrap();
            assert_eq!(other.flight_for(Seat::AircraftPilot).caps, larp_game::prompts::KeyCapLayout::default());
        }
        for text in ["X = J, Space\nRB = Q", "X = Space\nRB = P", "X = Space\nRB = Q\nY = Space"] {
            let custom = parse(text).unwrap();
            assert_eq!(custom.flight.caps, larp_game::prompts::KeyCapLayout::default());
        }
    }

    #[test]
    fn aircraft_pilot_maps_q_e_to_x_b_yaw_and_space_to_shoot_and_focus() {
        let b = stock_bindings();
        let q = eval_pad(
            &b, |vk| vk == b'Q', ks(b"Q"), Seat::AircraftPilot, false, false,
            UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
        );
        assert_eq!(q.buttons, X);
        let e = eval_pad(
            &b, |vk| vk == b'E', ks(b"E"), Seat::AircraftPilot, false, false,
            UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
        );
        assert_eq!(e.buttons, B);
        let right = eval_pad(
            &b, |vk| vk == 39, ks(&[39]), Seat::AircraftPilot, false, false,
            UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
        );
        assert_eq!(right.buttons, RIGHT);
        let space = eval_pad(
            &b, |vk| vk == 0x20, ks(&[0x20]), Seat::AircraftPilot, false, false,
            UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
        );
        assert_eq!(space.buttons, RIGHT_SHOULDER);
        let focus = eval_pad(
            &b, |vk| vk == 0x14, ks(&[0x14]), Seat::None, false, false,
            UiMode::None, PadState::default(), 0, [0.0; 2], GameplayControls::default(),
        );
        assert_eq!(focus.buttons, LEFT_STICK | RIGHT_STICK);

        // Hold D-Pad Down in aircraft yields Space -> X (CAMERA 1/2/3) and Q -> RB (MARKERS).
        let air_qnav = eval_pad(
            &b,
            |vk| vk == 40 || vk == 0x20 || vk == b'Q',
            ks(&[40, 0x20, b'Q']),
            Seat::AircraftPilot,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls::default(),
        );
        assert_eq!(air_qnav.buttons, DOWN | X | RIGHT_SHOULDER);
    }

    #[test]
    fn controller_camera_rejects_an_unreadable_enabled_switch() {
        for bad in ["Enabled", "Enabled=maybe", "ENABLED= # unknown"] {
            let text = format!("\u{FEFF}{bad}\nVehicleAutoCenter=off\n");
            assert!(saved_controller_bindings(&text).is_none());
        }
    }

    #[test]
    fn controller_camera_uses_off_without_turning_on_keyboard_driving() {
        let this = concat!(module_path!(), "::controller_camera_uses_off_without_turning_on_keyboard_driving");
        let path = std::env::temp_dir().join(format!("pad-center-{}.ini", std::process::id()));
        for (only, desktop) in [("0", ""), ("1", ""), ("1", "on"), ("1", "auto"), ("1", "off")] {
            if !crate::alone(this, &[
                ("VODKA_NATIVE_CONTROLLER_ONLY", &only),
                ("VODKA_NATIVE_CONTROLLER_CENTER", &desktop),
                ("LARP_MNK", &"1"),
                ("LARP_MNK_BINDINGS", &path),
            ]) {
                continue;
            }
            let path = PathBuf::from(std::env::var_os("LARP_MNK_BINDINGS").unwrap());
            assert!(path.starts_with(std::env::temp_dir()));
            let desktop = std::env::var("VODKA_NATIVE_CONTROLLER_CENTER").unwrap();
            let file = if desktop == "off" {
                "Enabled=1\nVehicleAutoCenter=on\n"
            } else {
                "Enabled=0\nKeyboardDriving=1\nnoise\nPrompts=xbox\nvehicle_auto_center=never\n"
            };
            std::fs::write(&path, file).unwrap();
            assert!(!enabled());
            let cfg = vehicle_settings();
            let expected = matches!(desktop.as_str(), "" | "off").then_some(AutoCenterMode::Off);
            assert_eq!(cfg.map(|v| v.auto_center), expected);
            assert!(cfg.is_none_or(|v| !v.keyboard_driving));
            assert_eq!(vehicle_auto_center_mode(), expected.unwrap_or_default());
            if desktop.is_empty() {
                assert_eq!(prompt_mode(), PromptMode::Xbox);
            }
            assert_eq!(std::fs::read_to_string(&path).unwrap(), file);
            std::fs::remove_file(path).unwrap();
            return;
        }
    }

    #[test]
    fn controller_prompts_are_independent_of_keyboard_input() {
        for (style, expected) in [
            ("xbox", PromptMode::Xbox),
            ("playstation", PromptMode::PlayStation),
            ("auto", PromptMode::Auto),
            ("keys", PromptMode::Auto),
        ] {
            let b = parse(&format!("Enabled = 0\nPrompts = {style}")).unwrap();
            assert_eq!(controller_prompts(&b), expected);
            assert!(!b.enabled);
        }
    }

    #[test]
    fn vk_name_round_trips_and_default_bindings_and_upsert_work() {
        for vk in [
            1u8, 2, 4, 5, 6, 8, 9, 13, 16, 17, 18, 0x14, 27, 32, 37, 38, 39, 40,
            b'A', b'Z', b'0', b'9', 0x60, 0x69, 0x70, 0x7B, 0xA0, 0xA5, 0xDB, 0xDD,
        ] {
            let name = vk_name(vk);
            assert_eq!(key(&name), Some(vk), "round-trip failed for {vk:#x} ({name})");
        }
        let parsed = parse(DEFAULT_BINDINGS_INI).expect("DEFAULT_BINDINGS_INI must parse");
        assert!(parsed.vehicle.keyboard_driving);
        assert_eq!(parsed.vehicle.auto_center, AutoCenterMode::Auto);
        assert_eq!(parsed.sprint_mode, SprintMode::TapA);
        assert!(parsed.sprint.is_empty());
        assert_eq!(parsed.focus, vec![0x14, 5]);
        assert_eq!(parsed.aircraft_yaw_left, b'Q');
        assert_eq!(parsed.aircraft_yaw_right, b'E');

        let updated = upsert_ini_key("# keep comment\nYawLeft = Q\nInvertY = 0\n", "AircraftYawLeft", &["YawLeft"], "Z");
        assert!(updated.contains("# keep comment"));
        assert!(updated.contains("AircraftYawLeft = Z"));
        assert!(!updated.contains("YawLeft = Q"));
        let cleared = parse("X = none\nRT = unbound\n").expect("unbound buttons/axes parse");
        assert!(!cleared.buttons.iter().any(|&(_, bit)| bit == X));
        assert!(cleared.axes[1].is_empty());

        use larp_core::pad::PadControl as C;
        let bound = bound_keys_of(&parsed);
        let keys_of = |c: C| bound.iter().find(|(k, _)| *k == c).map(|(_, v)| v.clone()).unwrap_or_default();
        assert_eq!(keys_of(C::A), vec![16, 13], "A prompts show Shift first, then Enter");
        assert_eq!(keys_of(C::X), vec![32, b'X']);
        assert_eq!(keys_of(C::Y), vec![b'F']);
        assert_eq!(keys_of(C::RightTrigger), vec![1]);
        assert_eq!(keys_of(C::LeftTrigger), vec![2]);
        assert_eq!(keys_of(C::LeftStickUp), vec![b'W']);
        assert_eq!(keys_of(C::Right), vec![b'E', 39]);
        assert!(keys_of(C::RightStickUp).is_empty());

        // Legacy v2026.12.05 bindings.ini (Enabled, MouseSensitivity, unknown keys, [section]) parses cleanly.
        let legacy = parse(
            "[Controls]\n\
             Enabled = on\n\
             MouseSensitivity = 0.0020\n\
             InvertY = off\n\
             VehicleAutoCenter = on\n\
             MenuMouse = on\n\
             Prompts = auto\n\
             UnknownLegacyKey = 123\n\
             A = Shift, Enter\n\
             LookUp = I\n",
        )
        .expect("legacy v2026.12.05 bindings.ini parses");
        assert!(legacy.enabled);
        assert_eq!(legacy.aim.sensitivity, Some(0.0020));
        assert_eq!(legacy.vehicle.auto_center, AutoCenterMode::On);
        assert_eq!(legacy.axes[9], vec![b'I']);

        let disabled = parse("Enabled = off\nA = Shift\n").expect("Enabled=off parses");
        assert!(!disabled.enabled);

        // Fallback path resolution checks package root, exe dir, and auto-create target.
        let tmp = std::env::temp_dir().join(format!("larp-mnk-resolve-{}", std::process::id()));
        let bin = tmp.join("bin");
        let lad = tmp.join("lad");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(tmp.join("options.ini"), "frame_rate = 60\n").unwrap();
        // No bindings.ini anywhere -> chooses package root beside options.ini to auto-create.
        assert_eq!(
            resolve_bindings_path(None, Some(&bin), Some(&lad)),
            (tmp.join("bindings.ini"), false)
        );
        // Dropping bindings.ini beside bin\larp.exe (old v2026.12.05 habit) is found automatically.
        std::fs::write(bin.join("bindings.ini"), "A = Shift\n").unwrap();
        assert_eq!(
            resolve_bindings_path(None, Some(&bin), Some(&lad)),
            (bin.join("bindings.ini"), true)
        );
        // Package root bindings.ini takes precedence over bin\bindings.ini.
        std::fs::write(tmp.join("bindings.ini"), "A = Shift\n").unwrap();
        assert_eq!(
            resolve_bindings_path(None, Some(&bin), Some(&lad)),
            (tmp.join("bindings.ini"), true)
        );
        // Default bindings include IJKL right-stick minigame fallback without polluting R-stick prompts.
        assert_eq!(parsed.axes[6], vec![b'J']);
        assert_eq!(parsed.axes[7], vec![b'L']);
        assert_eq!(parsed.axes[8], vec![b'K']);
        assert_eq!(parsed.axes[9], vec![b'I']);

        // Positional 360-degree virtual stick holds exact angle steady when mouse stops,
        // clamps radially to the unit circle, and slides smoothly around the perimeter.
        let mut ms = Mouse::default();
        ms.update_positional_stick([200, 0], 0.135);
        assert!((ms.stick[0] - 1.0).abs() < 1e-5 && ms.stick[1].abs() < 1e-5);
        // Zero mouse movement must keep the exact held position (never snap back to 0).
        ms.update_positional_stick([0, 0], 0.135);
        assert!((ms.stick[0] - 1.0).abs() < 1e-5 && ms.stick[1].abs() < 1e-5);
        // Moving diagonally up-left pulls cleanly inside/along the unit circle.
        ms.update_positional_stick([-100, -100], 0.135);
        assert!(ms.stick[0].hypot(ms.stick[1]) <= 1.0 + 1e-5);
        assert!(ms.stick[1] > 0.0);

        // Diagonal WASD left stick normalizes cleanly to unit circle (radius 1.0, not sqrt(2)).
        let diag = eval_pad(
            &parsed,
            |vk| vk == b'W' || vk == b'D',
            ks(b"WD"),
            Seat::None,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls::default(),
        );
        assert!((diag.left_x.hypot(diag.left_y) - 1.0).abs() < 1e-4);

        // Scripted/cinematic vehicle camera keeps W/S on left_y when Shift/Ctrl are not held.
        let cin_ws = eval_pad(
            &parsed,
            |vk| vk == b'W',
            ks(b"W"),
            Seat::Driver,
            true,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls::default(),
        );
        assert_eq!(cin_ws.right_trigger, 1.0);
        assert_eq!(cin_ws.left_y, 1.0);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn switch_shoulder_suppresses_x_only_while_aiming_on_foot_and_native_actions_parse() {
        let b = parse(DEFAULT_BINDINGS_INI).expect("default bindings parse");
        assert!(b.native_actions.enabled);
        assert!(b.native_actions.wheel_weapon_switch);
        assert_eq!(b.native_actions.headlights, b'H');
        assert_eq!(b.native_actions.quick_throw, b'G');
        assert_eq!(b.native_actions.switch_shoulder, b'X');
        assert_eq!(b.native_actions.dive, 0x11);
        assert_eq!(b.native_actions.vehicle_aim, 2);

        // Aiming on foot (Mouse2 + X): X is suppressed from Xbox X so only native shoulder swap fires.
        let aim_x = eval_pad(
            &b,
            |vk| vk == 2 || vk == b'X',
            ks(b"X"),
            Seat::None,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls { shoulder_bound: true, ..Default::default() },
        );
        assert_eq!(aim_x.left_trigger, 1.0);
        assert_eq!(aim_x.buttons & X, 0, "X must not send Xbox X while aiming on foot");

        // Aiming on foot (Mouse2 + Space): Space still sends Xbox X (combat roll / jump).
        let aim_space = eval_pad(
            &b,
            |vk| vk == 2 || vk == 0x20,
            ks(&[0x20]),
            Seat::None,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls::default(),
        );
        assert_eq!(aim_space.buttons & X, X);

        // Walking without aiming (X alone): X still sends Xbox X normally.
        let walk_x = eval_pad(
            &b,
            |vk| vk == b'X',
            ks(b"X"),
            Seat::None,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls::default(),
        );
        assert_eq!(walk_x.buttons & X, X);

        // When NativeActions = 0, aiming + X keeps Xbox X untouched.
        let off = parse("NativeActions = 0\nWheelWeaponSwitch = 0\nLT = Mouse2\nX = Space, X\n")
            .expect("native actions off parses");
        assert!(!off.native_actions.enabled);
        assert!(!off.native_actions.wheel_weapon_switch);
        let off_aim_x = eval_pad(
            &off,
            |vk| vk == 2 || vk == b'X',
            ks(b"X"),
            Seat::None,
            false,
            false,
            UiMode::None,
            PadState::default(),
            0,
            [0.0; 2],
            GameplayControls::default(),
        );
        assert_eq!(off_aim_x.buttons & X, X);
    }
}
