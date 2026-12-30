// VODKA Continued, 2026-12-28. Share skuzadev's Bluetooth media transport (fb5e9039, d958b287).
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' touchpad controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
//! PlayStation pads read straight from HID: the PS4's DualShock 4 (both
//! revisions and Sony's wireless adapter) and the PS5's DualSense and
//! DualSense Edge. They are not XInput devices, so without a remapper (Steam
//! Input, DS4Windows) XInput never lists them. Reports can be USB or
//! Bluetooth. A scan thread looks for new pads every [`SCAN`]; each pad has a
//! reader thread that keeps its latest state until the pad goes away, and
//! sends the pad the motor speeds the title last asked for. How the pads read
//! here go together with XInput's is [`crate::joined`]'s.
//!
//! Unset, `LARP_DS_TRIGGERS` defaults to on when a PlayStation controller is
//! detected (forwarding the title's PS5 adaptive-trigger effects, light bar, R2
//! vehicle notch and PS5 rumble curve); set `0` to turn them off.
//!
//! The DualShock 4 reading and the rumble reports (both pads, with the CRC
//! that Bluetooth output reports carry) are ported from
//! FrancescoGelosoEterea/VIscosity, commit d8db7a0 (`gameinput/hid.rs`, by
//! marquezini), GPL-3.0 like this crate. Its report layouts are the ones
//! Linux's `hid-playstation` and `hid-sony` drivers read and write. This
//! reader opens Sony's pads only.

use crate::dualsense;
use larp_game::normal::ControllerOption;
use crate::pad::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER,
    RIGHT_STICK, UP, VIEW, X, Y,
};

const SONY: u16 = 0x054C;
/// The DualShock 4 wireless adapter: a USB device that sends the USB
/// reports of the pad paired with it, and reports while no pad is.
const DONGLE: u16 = 0x0BA0;

/// The pads we read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sony {
    DualShock4,
    DualSense,
}

impl Sony {
    /// The pad with this vendor and product id, `None` for anything else.
    pub(super) fn of(vendor: u16, product: u16) -> Option<Sony> {
        match (vendor, product) {
            // Both revisions, and the wireless adapter.
            (SONY, 0x05C4 | 0x09CC | DONGLE) => Some(Sony::DualShock4),
            // DualSense and DualSense Edge.
            (SONY, 0x0CE6 | 0x0DF2) => Some(Sony::DualSense),
            _ => None,
        }
    }

    /// The calibration feature report: asking for it switches a pad on
    /// Bluetooth from its short reports to the full ones.
    fn full_reports_feature(self) -> u8 {
        match self {
            Sony::DualShock4 => 0x02,
            Sony::DualSense => 0x05,
        }
    }

    /// The feature report with the pad's Bluetooth address at 1..7: the
    /// DualSense's on both transports, the DualShock 4's over USB only.
    fn pairing_feature(self) -> u8 {
        match self {
            Sony::DualShock4 => 0x12,
            Sony::DualSense => 0x09,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Sony::DualShock4 => "DualShock 4",
            Sony::DualSense => "DualSense",
        }
    }
}

/// One DualSense adaptive-trigger effect: the eleven bytes Sony's output
/// report carries (mode, then ten parameters).
pub(super) type Trigger = [u8; 11];

/// The latest effect on each trigger. Zero mode means no active effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Triggers {
    pub left: Trigger,
    pub right: Trigger,
}

/// Real adaptive-trigger & lightbar presets as the title's PlayStation version sets them
/// (its control settings), for the 1.0.2.1 build.
pub(super) mod title_presets {
    use super::{Trigger, encode_multi_position};

    /// 10-zone `Strength` curves (`0` = disabled, `1..=8` = resistance level).
    pub const RIFLE_SHOTGUN_SNIPER: [u8; 10] = [1, 1, 1, 1, 1, 1, 1, 2, 2, 1];
    pub const VEH_BRAKE_HEAVY: [u8; 10] = [0, 0, 0, 2, 3, 5, 5, 3, 2, 2];

    /// Lightbar RGB colors from `<Category>lightEffects</Category>`.
    pub const LIGHTBAR_MAGENTA: [u8; 3] = [0xF3, 0x30, 0xD9];
    pub const LIGHTBAR_RED: [u8; 3] = [0xFF, 0x00, 0x00];
    pub const LIGHTBAR_AMBER: [u8; 3] = [0x94, 0x4F, 0x00];
    pub const LIGHTBAR_WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];

    pub fn resistance(strengths: [u8; 10]) -> Trigger {
        encode_multi_position(0x21, strengths, 0)
    }
}

/// `LARP_DS_TRIGGERS` parsed setting (whitespace-trimmed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TriggerSetting {
    Off,
    Auto,
    ForceOn,
    Test,
    Demo,
}

fn parse_trigger_setting(raw: Option<&str>) -> TriggerSetting {
    let Some(val) = raw.map(str::trim) else {
        return TriggerSetting::Auto;
    };
    if val.is_empty() {
        return TriggerSetting::Auto;
    }
    if val == "0"
        || val.eq_ignore_ascii_case("off")
        || val.eq_ignore_ascii_case("false")
        || val.eq_ignore_ascii_case("no")
    {
        return TriggerSetting::Off;
    }
    match val {
        "1" => TriggerSetting::ForceOn,
        "2" => TriggerSetting::Test,
        "3" => TriggerSetting::Demo,
        _ if val.eq_ignore_ascii_case("on")
            || val.eq_ignore_ascii_case("true")
            || val.eq_ignore_ascii_case("yes") =>
        {
            TriggerSetting::ForceOn
        }
        _ => TriggerSetting::Auto,
    }
}

fn trigger_setting() -> TriggerSetting {
    static SETTING: std::sync::LazyLock<TriggerSetting> = std::sync::LazyLock::new(|| {
        parse_trigger_setting(std::env::var("LARP_DS_TRIGGERS").ok().as_deref())
    });
    *SETTING
}

/// Whether a PlayStation pad is currently connected (initialized from
/// [`present`] at startup and updated dynamically by the HID scan/reader
/// threads when pads connect or disconnect after launch).
static CONNECTED_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Set when the process is exiting so every open pad sends a trigger release
/// (`0x05`) and motor stop `(0, 0)` before termination.
static RELEASING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the startup trigger/notch/rumble hooks should be placed (active
/// immediately if a pad is present or forced on, otherwise in standby until a
/// PlayStation pad connects). `false` when `LARP_DS_TRIGGERS=0`, or in auto
/// mode when `LARP_DUALSENSE=0`.
pub(super) fn hooks_enabled() -> bool {
    if !host::hid_active() {
        return false;
    }
    match trigger_setting() {
        TriggerSetting::Off => false,
        TriggerSetting::ForceOn | TriggerSetting::Test | TriggerSetting::Demo => true,
        TriggerSetting::Auto => mode() != Mode::Off,
    }
}

/// `LARP_DS_TRIGGERS=0`: disable adaptive triggers, title light bar, R2 notch and PS5 rumble curve.
/// `LARP_DS_TRIGGERS=1`: forward the title's DualSense effects & trigger rumble (default when a PlayStation controller is
/// connected, including pads connected after launch).
/// `LARP_DS_TRIGGERS=2`: fixed strong feedback test on both triggers.
/// `LARP_DS_TRIGGERS=3`: the title's PlayStation preset demo (left = brake curve, right = rifle break).
pub(super) fn enabled() -> bool {
    use std::sync::atomic::Ordering;
    if !host::hid_active() {
        return false;
    }
    match trigger_setting() {
        TriggerSetting::Off => false,
        TriggerSetting::ForceOn | TriggerSetting::Test | TriggerSetting::Demo => true,
        TriggerSetting::Auto => mode() != Mode::Off && CONNECTED_NOW.load(Ordering::Acquire),
    }
}

fn sync_active_hooks() {
    let active = enabled();
    larp_loader::vehicle_notch::set_active(active);
    larp_loader::ps5_rumble::set_active(active);
}

pub(super) fn clear_triggers() {
    *HOOKED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Triggers::default();
}

fn clear_effects() {
    clear_triggers();
    *TITLE_LIGHTBAR.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = TitleBar::Never;
}

/// Optional DualSense lightbar override via `LARP_DS_LIGHTBAR`
/// (`#RRGGBB`, `RRGGBB`, `red`, `amber`, `magenta`, `white`).
pub(super) fn configured_lightbar() -> Option<[u8; 3]> {
    static LIGHTBAR: std::sync::LazyLock<Option<[u8; 3]>> = std::sync::LazyLock::new(|| {
        let raw = std::env::var("LARP_DS_LIGHTBAR").ok()?;
        parse_lightbar_color(&raw)
    });
    *LIGHTBAR
}

fn parse_lightbar_color(raw: &str) -> Option<[u8; 3]> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("off") {
        return Some([0, 0, 0]);
    }
    if s.eq_ignore_ascii_case("blue") {
        return Some(LIGHTBAR_DEFAULT);
    }
    if s.eq_ignore_ascii_case("red") {
        return Some(title_presets::LIGHTBAR_RED);
    }
    if s.eq_ignore_ascii_case("amber") || s.eq_ignore_ascii_case("orange") {
        return Some(title_presets::LIGHTBAR_AMBER);
    }
    if s.eq_ignore_ascii_case("magenta") || s.eq_ignore_ascii_case("pink") {
        return Some(title_presets::LIGHTBAR_MAGENTA);
    }
    if s.eq_ignore_ascii_case("white") {
        return Some(title_presets::LIGHTBAR_WHITE);
    }
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

/// A strong vibration on both triggers: full force on every zone. It stays
/// until the process ends, so a pad that takes it is easy to tell from one
/// that does not.
fn test_effect() -> Triggers {
    Triggers {
        left: zone_effect(0x21, 7, 0),
        right: zone_effect(0x21, 7, 0),
    }
}

/// Sends real the title's own PlayStation presets (left = heavy brake curve, right = rifle break).
fn title_demo_effect() -> Triggers {
    Triggers {
        left: title_presets::resistance(title_presets::VEH_BRAKE_HEAVY),
        right: title_presets::resistance(title_presets::RIFLE_SHOTGUN_SNIPER),
    }
}

/// Cleanly disables an adaptive trigger motor (DualSense mode `0x05`).
pub(super) const fn effect_off() -> Trigger {
    [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
}

/// Encodes a 10-zone `Strength` array (`0` = zone inactive, `1..=8` = force)
/// into DualSense's 11-byte multi-position payload (`0x21` Feedback,
/// `0x25` Weapon, or `0x26` Vibration with `frequency_hz` at byte 9).
pub(super) fn encode_multi_position(mode: u8, strengths: [u8; 10], frequency_hz: u8) -> Trigger {
    let mut effect = [0u8; 11];
    let mut mask = 0u16;
    let mut packed = 0u32;
    for (zone, &strength) in strengths.iter().enumerate() {
        if strength == 0 {
            continue;
        }
        mask |= 1u16 << zone;
        let force = u32::from(strength.min(8) - 1);
        packed |= force << (3 * zone);
    }
    if mask == 0 {
        return effect_off();
    }
    effect[0] = mode;
    effect[1] = (mask & 0xFF) as u8;
    effect[2] = ((mask >> 8) & 0x03) as u8;
    effect[3..7].copy_from_slice(&packed.to_le_bytes());
    effect[9] = frequency_hz;
    effect
}

/// Sony's uniform zone-bitmask form across all 10 zones (`force` in `0..=7`).
fn zone_effect(mode: u8, force: u8, frequency: u8) -> Trigger {
    let mut effect = [0u8; 11];
    effect[0] = mode;
    effect[1] = 0xFF; // zones 0..7
    effect[2] = 0x03; // zones 8..9
    let force = u32::from(force.min(7));
    let mut bits = 0u32;
    for zone in 0..10 {
        bits |= force << (3 * zone);
    }
    effect[3..7].copy_from_slice(&bits.to_le_bytes());
    effect[9] = frequency;
    effect
}

static HOOKED: std::sync::Mutex<Triggers> = std::sync::Mutex::new(Triggers {
    left: [0; 11],
    right: [0; 11],
});

fn lock_triggers(slot: &'static std::sync::Mutex<Triggers>) -> Triggers {
    *slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The title's current effects, scaled for the player's seat.
pub(super) fn triggers() -> Triggers {
    if RELEASING.load(std::sync::atomic::Ordering::Acquire)
        || !crate::frame::focused()
        || crate::playstation_aside()
        || !crate::Feedback::current().enabled()
        || !enabled()
    {
        return Triggers::default();
    }
    // Debug sanity modes (`LARP_DS_TRIGGERS=2` test, `3` demo) bypass intensity
    // scaling so hardware checks stay deterministic even when strength is Off.
    match trigger_setting() {
        TriggerSetting::Test => return test_effect(),
        TriggerSetting::Demo => return title_demo_effect(),
        _ => {}
    }
    crate::ps5_trigger::scaled(lock_triggers(&HOOKED))
}

/// Resolves the hardware report triggers from the previous sent state and the
/// newly desired state: if a previously active trigger (`mode != 0 && mode != 0x05`)
/// drops to zero, emit `effect_off()` (`0x05`) so the hardware releases it.
pub(super) fn resolve_trigger_transition(sent: Triggers, wanted: Triggers) -> Triggers {
    let transition = |prev: Trigger, next: Trigger| -> Trigger {
        if next[0] != 0 {
            next
        } else if prev[0] != 0 && prev[0] != 0x05 {
            effect_off()
        } else {
            [0u8; 11]
        }
    };
    Triggers {
        left: transition(sent.left, wanted.left),
        right: transition(sent.right, wanted.right),
    }
}

/// Where the title's `pad` class apply lives in the 1.0.2.1 image, and the
/// vtable slot that holds it (also the base vtable's slot 22).
const APPLY_RVA: usize = 0xc16250;
const APPLY_SLOT_RVA: usize = 0x65f1cf0;
/// Upper bound on the mapped image, for validating pointers the title passes.
const IMAGE_MAX: usize = 0xb06c200;

/// What the title last asked of the light bar (target 4 of its effect objects:
/// type 1 sets the colour from the bytes at +0x10, type 2 puts the default
/// back): its police lights. From lobomfz/VIctory-xmem#273 (`pad_effects.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TitleBar {
    /// Nothing, since a pad connected: the bar keeps the pad's own light.
    Never,
    Lit([u8; 3]),
    Reset,
}

static TITLE_LIGHTBAR: std::sync::Mutex<TitleBar> = std::sync::Mutex::new(TitleBar::Never);

fn title_lightbar() -> TitleBar {
    *TITLE_LIGHTBAR.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn colour_of(option: ControllerOption) -> Option<[u8; 3]> {
    Some(match dualsense::chosen(option)?.round() as u8 {
        1 => [0x00, 0x00, 0xFF],
        2 => title_presets::LIGHTBAR_RED,
        3 => title_presets::LIGHTBAR_AMBER,
        4 => title_presets::LIGHTBAR_MAGENTA,
        5 => [0x00, 0xFF, 0x00],
        6 => [0x80, 0x00, 0xFF],
        7 => title_presets::LIGHTBAR_WHITE,
        _ => return None,
    })
}

/// F10's colour under the title's police lights, then the launcher's or
/// `LARP_DS_LIGHTBAR`'s, then the title's own. `None` leaves the pad's light
/// as it is: with the title's effects turned off nobody asked for a dark bar.
fn pick_bar(title: TitleBar, effects: bool, chosen: Option<[u8; 3]>, configured: Option<[u8; 3]>) -> Option<[u8; 3]> {
    let title = if effects { title } else { TitleBar::Never };
    if let Some(chosen) = chosen {
        return Some(if let TitleBar::Lit(rgb) = title { rgb } else { chosen });
    }
    configured.or(match title {
        TitleBar::Lit(rgb) => Some(rgb),
        TitleBar::Reset => Some(LIGHTBAR_DEFAULT),
        TitleBar::Never => None,
    })
}

/// Resolve the live settings from the last input sample. A player change
/// never requires a game-memory read from the pad thread.
pub(super) fn lightbar() -> Option<[u8; 3]> {
    use crate::vehicle::Character;
    let own = crate::seat::now().character.and_then(|who| colour_of(match who {
        Character::Jason => ControllerOption::JasonLightBar,
        Character::Lucia => ControllerOption::LuciaLightBar,
    }));
    let colour = own.or_else(|| colour_of(ControllerOption::LightBarColor));
    pick_bar(title_lightbar(), dualsense::on(ControllerOption::LightBar), colour, configured_lightbar())
}

/// The colour the PS5 build puts back with a type 2 effect on the light bar.
const LIGHTBAR_DEFAULT: [u8; 3] = [0, 0, 0x40];

/// Points the title's pad apply at [`apply_hook`], which forwards the effects
/// it builds and then runs the original, and installs the PS5 R2 vehicle notch
/// and rumble curve (ported from larpcity/larp #1525/#1380/#1672). Placed unless `LARP_DS_TRIGGERS=0` (or `LARP_DUALSENSE=0`
/// in auto mode), and only when the slot still holds the expected function.
/// Hooks activate automatically when a PlayStation pad is present at startup or
/// connects later, leaving Xbox controllers untouched while none is connected.
///
/// # Safety
/// `base` is where the title's image of `size` bytes is mapped, and none of its code runs yet.
pub(super) unsafe fn install_hook(base: usize, size: usize) {
    use std::sync::atomic::Ordering;

    CONNECTED_NOW.store(present(), Ordering::Release);
    if !hooks_enabled() {
        tracing::debug!("adaptive triggers: disabled (LARP_DS_TRIGGERS=0 or LARP_DUALSENSE=0)");
        return;
    }
    let active = enabled();
    let original = base + APPLY_RVA;
    let ours = apply_hook as *const () as usize;
    ORIGINAL.store(original, Ordering::Release);
    // SAFETY: the slot is in the mapped image's read-only data; the original is known before it is replaced.
    let placed = unsafe { larp_loader::patch(base + APPLY_SLOT_RVA, &original.to_le_bytes(), &ours.to_le_bytes()) };
    if let Err(error) = placed {
        tracing::warn!(%error, "adaptive triggers: none, the pad apply slot is not as expected");
        return;
    }
    if active {
        tracing::info!("adaptive triggers: forwarding the title's DualSense effects");
    } else {
        tracing::info!(
            "adaptive triggers: hooks ready in standby (will activate automatically when a PlayStation pad connects; LARP_DS_TRIGGERS=0 disables)"
        );
    }
    // SAFETY: `base` is the mapped title image (`size` bytes) and title
    // code is not running yet.
    unsafe {
        larp_loader::vehicle_notch::install(base, size, false, active);
        larp_loader::ps5_rumble::install(base, size, active);
    }
}

static ORIGINAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

unsafe extern "system" fn apply_hook(
    pad: *mut std::ffi::c_void,
    list: *const std::ffi::c_void,
) -> u8 {
    use std::sync::atomic::Ordering;
    larp_loader::vehicle_notch::set_pad(pad as usize);
    let original = ORIGINAL.load(Ordering::Acquire);
    if original == 0 {
        return 0;
    }
    // SAFETY: the slot held this function until [`install_hook`] replaced it.
    let apply: unsafe extern "system" fn(*mut std::ffi::c_void, *const std::ffi::c_void) -> u8 =
        unsafe { std::mem::transmute(original) };
    // SAFETY: forwarded from the title's call.
    let result = unsafe { apply(pad, list) };
    if enabled()
        && !RELEASING.load(Ordering::Acquire)
    {
        let base = original - APPLY_RVA;
        // SAFETY: the list is the title's, and `capture` checks every pointer.
        unsafe { capture(base, list) };
    }
    result
}

/// Reads the effect objects the title built and keeps the last one of each
/// trigger. The list is `{ pointer, count }` at `list`.
unsafe fn capture(base: usize, list: *const std::ffi::c_void) {
    // The title sends an effect when it changes, not every frame: a trigger
    // keeps its effect until the title sends another or releases it.
    if list.is_null() {
        return;
    }
    // SAFETY: the title passes this layout.
    let objects =
        unsafe { std::ptr::read_unaligned(list.cast::<*const *const std::ffi::c_void>()) };
    let count = unsafe { std::ptr::read_unaligned((list as *const u8).add(8).cast::<u32>()) };
    if objects.is_null() || count == 0 || count > 64 {
        return;
    }
    let in_image = |address: usize, size: usize| {
        address >= base && address.saturating_add(size) <= base.saturating_add(IMAGE_MAX)
    };
    let feedback = crate::Feedback::current();
    let mut found = lock_triggers(&HOOKED);
    for index in 0..count as usize {
        // SAFETY: checked pointer array.
        let object = unsafe { std::ptr::read_unaligned(objects.add(index)) };
        // The objects are heap allocations; only their vtable and getter
        // have to be in the title image.
        if object.is_null() {
            continue;
        }
        // SAFETY: the object starts with its vtable.
        let vtable = unsafe { std::ptr::read_unaligned(object.cast::<usize>()) };
        if !in_image(vtable, 16) {
            continue;
        }
        // SAFETY: the type getter is the object's second vtable method.
        let getter = unsafe { std::ptr::read_unaligned((vtable as *const usize).add(1)) };
        if !in_image(getter, 1) {
            continue;
        }
        let getter: unsafe extern "system" fn(*const std::ffi::c_void) -> i32 =
            unsafe { std::mem::transmute(getter) };
        // SAFETY: a method of this object's vtable.
        let ty = unsafe { getter(object) };
        // SAFETY: the object has its target at +8 and its values from +0x10.
        let target = unsafe { std::ptr::read_unaligned((object as *const u8).add(8).cast::<u32>()) };
        let values = unsafe { std::ptr::read_unaligned((object as *const u8).add(0x10).cast::<[u8; 16]>()) };
        // Targets: 0 and 1 the rumble motors (they reach the pad as rumble
        // already), 2 L2, 3 R2, 4 the light bar (lobomfz/VIctory-xmem#273).
        if target == 4 {
            let colour = match ty {
                1 => Some(TitleBar::Lit([values[0], values[1], values[2]])),
                2 => Some(TitleBar::Reset),
                _ => None,
            };
            if let Some(colour) = colour {
                *TITLE_LIGHTBAR
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = colour;
            }
            continue;
        }
        let slot = match target {
            2 => &mut found.left,
            3 => &mut found.right,
            _ => continue,
        };
        let Some(bytes) = crate::ps5_trigger::title_effect(ty, &values) else {
            continue;
        };
        *slot = if bytes[0] == 0x05 { [0; 11] } else { bytes };
    }
    keep(feedback, found);
}

/// These are the triggers' effects from now on, unless the player muted
/// them since they were asked for at the strength `feedback`.
pub(super) fn keep(feedback: crate::Feedback, effects: Triggers) {
    let mut hooked = HOOKED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if feedback.allows() {
        *hooked = effects;
    }
}

/// The D-pad hat (low nibble of the first button byte): 0 up, clockwise in
/// eighths, 8 and above centred.
fn hat(value: u8) -> u32 {
    match value & 0xF {
        0 => UP,
        1 => UP | RIGHT,
        2 => RIGHT,
        3 => RIGHT | DOWN,
        4 => DOWN,
        5 => DOWN | LEFT,
        6 => LEFT,
        7 => LEFT | UP,
        _ => 0,
    }
}

/// Face buttons in the first button byte, the rest in the second and third
/// (the PS button and the mute button have no console pad button). Both pads
/// lay the three bytes out alike; the DualShock 4's Share is the
/// DualSense's Create.
const BUTTONS: [(usize, u8, u32); 11] = [
    (0, 0x10, X), // square
    (0, 0x20, A), // cross
    (0, 0x40, B), // circle
    (0, 0x80, Y), // triangle
    (1, 0x01, LEFT_SHOULDER),
    (1, 0x02, RIGHT_SHOULDER),
    (1, 0x10, VIEW), // create
    (1, 0x20, MENU), // options
    (1, 0x40, LEFT_STICK),
    (1, 0x80, RIGHT_STICK),
    (2, 0x02, VIEW), // touchpad click
];

/// Offsets of `(sticks, triggers, buttons)` inside a Sony HID input report.
fn report_offsets(pad: Sony, report_id: u8, bluetooth: bool) -> Option<(usize, usize, usize)> {
    match (pad, report_id, bluetooth) {
        (Sony::DualSense, 0x01, false) => Some((1, 5, 8)),
        (Sony::DualSense, 0x31, true) => Some((2, 6, 9)),
        (Sony::DualSense, 0x01, true) => Some((1, 8, 5)),
        (Sony::DualShock4, 0x01, _) => Some((1, 8, 5)),
        (Sony::DualShock4, 0x11, _) => Some((3, 10, 7)),
        _ => None,
    }
}

/// Raw `(create_or_share_held, touchpad_click_held)` bits for a Sony HID report.
fn raw_clicks(pad: Sony, report: &[u8], bluetooth: bool) -> (bool, bool) {
    let Some(&report_id) = report.first() else {
        return (false, false);
    };
    let Some((_, _, buttons)) = report_offsets(pad, report_id, bluetooth) else {
        return (false, false);
    };
    if report.len() < buttons + 3 {
        return (false, false);
    }
    let bytes = &report[buttons..buttons + 3];
    (bytes[1] & 0x10 != 0, bytes[2] & 0x02 != 0)
}

/// Applies a split-click right-half override (`VIEW` -> `MENU`) while keeping
/// `VIEW` set if Create/Share is held simultaneously.
fn apply_split_click(state: &mut PadState, create_held: bool) {
    if !create_held {
        state.buttons &= !VIEW;
    }
    state.buttons |= MENU;
}

/// Preserve Normal's order. A right-half touchpad click replaces View
/// even when a rear button also adds View, unless Create is held.
pub(super) fn apply_report_buttons(state: &mut PadState, back: Option<u8>, split_create: Option<bool>) {
    if let Some(bits) = back {
        crate::edge::add(state, bits);
    }
    if let Some(create) = split_create {
        apply_split_click(state, create);
    }
}

/// The pad in one input report, `None` for a report of another kind.
/// `bluetooth`: the pad is connected over Bluetooth, where the DualSense's
/// full report is 0x31 (one byte further in) and 0x01 is the short report
/// the pad sends before it was asked for the full one. The DualShock 4's
/// 0x01 is the same report over USB and Bluetooth (buttons before the
/// triggers, as in the DualSense's short one), and its full Bluetooth report
/// 0x11 is that two bytes further in; 0x11 is never a USB report, so it
/// needs no transport.
pub(super) fn parse(pad: Sony, report: &[u8], bluetooth: bool) -> Option<PadState> {
    // Offsets of the sticks (LX LY RX RY), the triggers (L2 R2) and the
    // three button bytes.
    let (sticks, triggers, buttons) = report_offsets(pad, *report.first()?, bluetooth)?;
    if report.len() < sticks + 4 || report.len() < triggers + 2 || report.len() < buttons + 3 {
        return None;
    }
    let bytes = &report[buttons..buttons + 3];
    // 0 to 255 with 128 centred; down is positive on the pad, up here.
    let axis = |v: u8| ((f32::from(v) - 127.5) / 127.5).clamp(-1.0, 1.0);
    Some(PadState {
        buttons: BUTTONS
            .iter()
            .filter(|&&(byte, mask, _)| bytes[byte] & mask != 0)
            .fold(hat(bytes[0]), |all, &(_, _, bit)| all | bit),
        left_trigger: f32::from(report[triggers]) / 255.0,
        right_trigger: f32::from(report[triggers + 1]) / 255.0,
        left_x: axis(report[sticks]),
        left_y: -axis(report[sticks + 1]),
        right_x: axis(report[sticks + 2]),
        right_y: -axis(report[sticks + 3]),
    })
}

/// The Bluetooth address in a pairing feature report (0x09, the address at
/// 1..7 on both transports), `None` when it is too short or all zeros.
fn mac(pairing: &[u8]) -> Option<[u8; 6]> {
    let mac: [u8; 6] = pairing.get(1..7)?.try_into().ok()?;
    (mac != [0; 6]).then_some(mac)
}

/// The Bluetooth address in the serial number Windows gives a Bluetooth HID
/// device (twelve hex digits, the first byte first as the address is
/// written; separators allowed), in the pairing report's order (last byte
/// first), `None` for anything else. A DualShock 4 on Bluetooth has no
/// pairing report to ask, and without the address its USB twin is not
/// recognised: only that is lost when this reads nothing.
fn serial_mac(serial: &str) -> Option<[u8; 6]> {
    let digits: Vec<u8> = serial
        .bytes()
        .filter(|c| !matches!(c, b':' | b'-'))
        .map(|c| char::from(c).to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    if digits.len() != 12 {
        return None;
    }
    let mut mac = [0u8; 6];
    // Last byte first.
    for (byte, pair) in mac.iter_mut().rev().zip(digits.chunks(2)) {
        *byte = pair[0] << 4 | pair[1];
    }
    (mac != [0; 6]).then_some(mac)
}

/// The DualShock 4 adapter's report while no pad is paired with it: bit 2
/// of byte 31 of its 64-byte USB report, which a pad (wired or through the
/// adapter) leaves clear (as Linux's `hid-sony` reads it).
fn dongle_empty(report: &[u8]) -> bool {
    report.len() >= 64 && report[0] == 0x01 && report[31] & 0x04 != 0
}

/// CRC-32 (IEEE) as Sony's Bluetooth output reports carry it.
pub(super) fn crc32(parts: &[&[u8]]) -> u32 {
    let mut crc = !0u32;
    for byte in parts.iter().flat_map(|p| p.iter()) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// The output report that sets the motors (`low` the left, heavy one;
/// `high` the right, light one) and, on a DualSense, the adaptive-trigger
/// effects in `triggers`. Over Bluetooth the report is 78 bytes ending in
/// its CRC (seeded with 0xA2, the HID output header). Windows takes a write
/// as long as the device's longest output report (`length`, 547 bytes for
/// these pads over Bluetooth), so the report is padded with zeros to that
/// after the CRC, which stays at 74.
#[cfg(test)]
pub(super) fn rumble_report(
    pad: Sony,
    bluetooth: bool,
    length: usize,
    low: u16,
    high: u16,
    triggers: Triggers,
) -> Vec<u8> {
    rumble_report_with_lightbar(pad, bluetooth, length, low, high, triggers, None)
}

pub(super) fn rumble_report_with_lightbar(
    pad: Sony,
    bluetooth: bool,
    length: usize,
    low: u16,
    high: u16,
    triggers: Triggers,
    lightbar: Option<[u8; 3]>,
) -> Vec<u8> {
    let motor = |level: u16| match pad {
        // As the PS5 build hands them to `scePadSetVibration`.
        Sony::DualSense => ((u32::from(level) * 0xff01) >> 24) as u8,
        Sony::DualShock4 => (level >> 8) as u8,
    };
    let (low, high) = (motor(low), motor(high));
    let min_usb = if pad == Sony::DualSense && (lightbar.is_some() || triggers.left[0] != 0) {
        48
    } else {
        32
    };
    let mut r = vec![0u8; if bluetooth { 78 } else { length.max(min_usb) }];
    // Where the part both transports share (flags, then the motors) starts.
    let common = match (pad, bluetooth) {
        (Sony::DualSense, false) => {
            r[0] = 0x02;
            1
        }
        (Sony::DualSense, true) => {
            r[0] = 0x31;
            r[1] = 0x00; // sequence 0
            r[2] = 0x10; // the tag Sony's driver sends
            3
        }
        (Sony::DualShock4, false) => {
            r[0] = 0x05;
            1
        }
        (Sony::DualShock4, true) => {
            r[0] = 0x11;
            r[1] = 0xC0; // a HID report, with a CRC
            3
        }
    };
    // DualSense: compatible vibration and haptics select, plus the triggers
    // that carry an effect. DualShock 4: motors, plus RGB light bar when set.
    r[common] = match pad {
        Sony::DualSense => 0x03,
        Sony::DualShock4 => 0x01,
    };
    let motors = match pad {
        Sony::DualSense => common + 2,
        Sony::DualShock4 => common + 3,
    };
    r[motors] = high;
    r[motors + 1] = low;
    match pad {
        Sony::DualSense => {
            // Motor power reduction (common + 36) at none: the PS5's "Strong".
            if r.len() > common + 36 {
                r[common + 1] |= 0x40;
            }
            if triggers.right[0] != 0 {
                r[common] |= 0x04;
                r[common + 10..common + 21].copy_from_slice(&triggers.right);
            }
            if triggers.left[0] != 0 {
                r[common] |= 0x08;
                r[common + 21..common + 32].copy_from_slice(&triggers.left);
            }
            if let Some([red, green, blue]) = lightbar
                && r.len() > common + 46
            {
                // DS_OUTPUT_VALID_FLAG1_LIGHTBAR_CONTROL_ENABLE (0x04)
                r[common + 1] |= 0x04;
                r[common + 38] |= 0x02; // lightbar setup enable
                r[common + 41] = 0x02; // enable LEDs immediately
                r[common + 1] |= 0x10;
                r[common + 43] = player_lights::NORMAL_WITH_LIGHTBAR;
                r[common + 44] = red;
                r[common + 45] = green;
                r[common + 46] = blue;
            }
        }
        Sony::DualShock4 => {
            if let Some([red, green, blue]) = lightbar
                && r.len() > common + 7
            {
                // DS4_OUTPUT_VALID_FLAG0_LED (0x02): RGB at common+5..=common+7
                // (USB bytes 6..=8, Bluetooth bytes 8..=10).
                r[common] |= 0x02;
                r[common + 5] = red;
                r[common + 6] = green;
                r[common + 7] = blue;
            }
        }
    }
    if bluetooth {
        let crc = crc32(&[&[0xA2], &r[..74]]);
        r[74..].copy_from_slice(&crc.to_le_bytes());
        r.resize(length.max(78), 0);
    }
    r
}

/// What one output report tells a pad.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, PartialEq)]
struct Output {
    motors: (u16, u16),
    triggers: Triggers,
    lightbar: Option<[u8; 3]>,
    audio: PadAudio,
    /// The player lights: `None` while they are the normal ones.
    player: Option<u8>,
}

/// What a reader knows of what its pad was told. A report that does not go out
/// may still have arrived, or in part, so the pad is then taken to have begun
/// what the report was to begin, and not to have ended what it was to end; and
/// it is told again until it takes one.
#[cfg(any(windows, test))]
struct Told {
    pad: Output,
    /// The last report, whether or not it went out.
    tried: Output,
    /// When that one failed, and how many have since one went out.
    failed: Option<std::time::Instant>,
    fails: u32,
    /// Whether the pad has confirmed that its speaker is on: by the last
    /// whole report. One that failed to turn it on changes nothing of that;
    /// one that failed to turn it off may have.
    speaker_on: bool,
}

#[cfg(any(windows, test))]
impl Told {
    /// The wait before the same is told again, doubled with each failure up to
    /// 32 times: a write to a pad that does not take it holds up its input.
    const AGAIN: std::time::Duration = std::time::Duration::from_millis(200);

    fn new(pad: Output) -> Told {
        Told { pad, tried: pad, failed: None, fails: 0, speaker_on: false }
    }

    /// Whether `next` is to be sent.
    fn due(&self, next: &Output, now: std::time::Instant) -> bool {
        let wait = Self::AGAIN * (1 << self.fails.saturating_sub(1).min(5));
        *next != self.tried || self.failed.is_some_and(|at| now.saturating_duration_since(at) >= wait)
    }

    /// The report that tells `next`.
    fn report(&self, pad: Sony, bluetooth: bool, len: usize, next: &Output) -> Vec<u8> {
        let triggers = resolve_trigger_transition(self.pad.triggers, next.triggers);
        let mut report =
            rumble_report_with_lightbar(pad, bluetooth, len, next.motors.0, next.motors.1, triggers, next.lightbar);
        set_audio(pad, bluetooth, &mut report, next.audio);
        if let Some(lights) = player_lights_in_report(next.player, self.pad.player, next.lightbar.is_some()) {
            set_player_lights(pad, bluetooth, &mut report, lights);
        }
        report
    }

    /// The report for `next` went out whole, or not.
    fn sent(&mut self, next: Output, went: bool, now: std::time::Instant) {
        self.tried = next;
        self.failed = (!went).then_some(now);
        self.fails = if went { 0 } else { self.fails.saturating_add(1) };
        let on = next.audio.speaker == super::speaker::Audio::Speaker;
        self.speaker_on = on && (went || self.speaker_on);
        if went {
            self.pad = next;
            return;
        }
        let trigger = |before: Trigger, next: Trigger| if matches!(next[0], 0 | 0x05) { before } else { next };
        self.pad = Output {
            motors: next.motors,
            triggers: Triggers {
                left: trigger(self.pad.triggers.left, next.triggers.left),
                right: trigger(self.pad.triggers.right, next.triggers.right),
            },
            lightbar: next.lightbar.or(self.pad.lightbar),
            audio: next.audio.unconfirmed(self.pad.audio),
            player: next.player.or(self.pad.player),
        };
    }
}

/// What a DualSense's audio needs of its reports.
#[derive(Clone, Copy, PartialEq, Eq)]
struct PadAudio {
    speaker: super::speaker::Audio,
    /// The speaker's volume, part of the report only while it plays.
    volume: u8,
    /// The haptics play on the actuators: a report must not switch them off.
    haptics: bool,
    /// The mute button's light; `None` leaves it alone.
    mute_light: Option<bool>,
}

impl PadAudio {
    /// With the speaker's volume as chosen. While the speaker does not play a
    /// change of it is no change of the report.
    #[cfg(any(windows, test))]
    fn new(speaker: super::speaker::Audio, haptics: bool, mute_light: Option<bool>) -> Self {
        let volume = match speaker {
            super::speaker::Audio::Speaker => super::speaker::volume(),
            _ => super::speaker::SPEAKER_VOLUME,
        };
        Self { speaker, volume, haptics, mute_light }
    }

    /// The pad's, `before` being what it was, after a report of this that may
    /// not have arrived: the speaker is given back and the light put out
    /// until a report that does so goes out.
    #[cfg(any(windows, test))]
    fn unconfirmed(self, before: Self) -> Self {
        use super::speaker::Audio;
        Self {
            speaker: if self.speaker == Audio::Speaker { Audio::Speaker } else { before.speaker },
            mute_light: if before.mute_light == Some(true) { before.mute_light } else { self.mute_light },
            ..self
        }
    }
}

/// Puts `audio` into a DualSense's `report`; any other pad's stays as it is.
fn set_audio(pad: Sony, bluetooth: bool, report: &mut [u8], audio: PadAudio) {
    if pad != Sony::DualSense {
        return;
    }
    let shared = if bluetooth { 3 } else { 1 };
    let e = &mut report[shared..];
    super::speaker::set_report(e, audio.speaker, audio.volume);
    if audio.haptics {
        // "Haptics select" clear: set, the pad plays the motor bytes and
        // stops the audio haptics, which carry the motors (haptics::rumble).
        e[0] &= !0x02;
    }
    if audio.speaker == super::speaker::Audio::Speaker && e.len() > 37 {
        // The speaker's preamp, and the bit without which the pad turns its
        // speaker down: the same over both, or the cable is quieter.
        e[1] |= 0x80;
        e[7] |= 0x08;
        e[37] = 0x02;
    }
    if let Some(lit) = audio.mute_light {
        // Linux's DS_OUTPUT_VALID_FLAG1_MIC_MUTE_LED_CONTROL_ENABLE.
        e[1] |= 0x01;
        e[8] = u8::from(lit);
    }
    if bluetooth {
        let crc = crc32(&[&[0xA2], &report[..74]]);
        report[74..78].copy_from_slice(&crc.to_le_bytes());
    }
}

/// Whether the mute button is held, from one input report; `None` from one that
/// does not say, or from a pad without the button.
#[cfg(any(windows, test))]
fn mute_held(pad: Sony, report: &[u8], bluetooth: bool) -> Option<bool> {
    let at = match (pad, report.first()?, bluetooth) {
        (Sony::DualSense, 0x01, false) => 10,
        (Sony::DualSense, 0x31, true) => 11,
        _ => return None,
    };
    report.get(at).map(|buttons| buttons & 0x04 != 0)
}

/// Whether headphones are in the pad's jack, from one input report (the
/// second status byte's bit 0, as Linux's `hid-playstation` reads it); `None`
/// from a report that does not say.
#[cfg(any(windows, test))]
pub(super) fn headphones(pad: Sony, report: &[u8], bluetooth: bool) -> Option<bool> {
    let at = match (pad, report.first()?, bluetooth) {
        (Sony::DualSense, 0x01, false) => 54,
        (Sony::DualSense, 0x31, true) => 55,
        _ => return None,
    };
    report.get(at).map(|status| status & 1 != 0)
}

/// The wanted stars on a DualSense's five player lights (F10's Wanted Stars
/// on Player Lights). The light bar is left alone.
pub(super) mod player_lights {
    use std::time::Duration;

    /// The center light alone: what a report with a light bar colour lights.
    pub const NORMAL_WITH_LIGHTBAR: u8 = 0x04;
    /// No light: a pad that was never sent a light bar colour.
    pub const NORMAL_WITHOUT_LIGHTBAR: u8 = 0x00;
    /// Not known what the pad shows: the first report sets it either way.
    pub const UNKNOWN: u8 = 0xFF;
    const ALL: u8 = 0x1F;
    const BLINK: Duration = Duration::from_millis(500);

    /// One to five stars as the PS5 lights players one to five, symmetric
    /// (Linux's `player_ids` in hid-playstation.c the same): the middle, the
    /// two inner, the middle and both outer, all but the middle, all five.
    const STARS: [u8; 5] = [0x04, 0x0A, 0x15, 0x1B, ALL];

    /// What `stars` show, `since` a moment that stays the same: none lit for no
    /// stars (so one star, the middle light, is not taken for the normal
    /// lights), [`STARS`] for one to five, all five blinking at six.
    pub fn pattern(stars: u8, since: Duration) -> u8 {
        match stars {
            0 => 0,
            1..=5 => STARS[usize::from(stars) - 1],
            _ => if (since.as_millis() / BLINK.as_millis()) % 2 == 0 { ALL } else { 0 },
        }
    }

    /// The lights as they would be without the stars.
    pub fn normal(lightbar_sent: bool) -> u8 {
        if lightbar_sent { NORMAL_WITH_LIGHTBAR } else { NORMAL_WITHOUT_LIGHTBAR }
    }
}

/// The player lights a report should set, `None` for the normal ones.
#[cfg(windows)]
fn wanted_player_lights(since: std::time::Duration) -> Option<u8> {
    if dualsense::chosen(ControllerOption::WantedStars) != Some(1.0) {
        return None;
    }
    Some(player_lights::pattern(crate::seat::now().stars?, since))
}

/// What a report sets the player lights to: the stars while they show; the
/// normal lights while this reader has set them (`sent`), so they go back;
/// else nothing, and the pad keeps what it has.
fn player_lights_in_report(wanted: Option<u8>, sent: Option<u8>, lightbar_sent: bool) -> Option<u8> {
    wanted.or_else(|| sent.map(|_| player_lights::normal(lightbar_sent)))
}

/// Puts the player lights `lights` into a DualSense's `report`, after any other
/// change to it; any other pad's stays as it is.
fn set_player_lights(pad: Sony, bluetooth: bool, report: &mut [u8], lights: u8) {
    let shared = if bluetooth { 3 } else { 1 };
    if pad != Sony::DualSense || report.len() <= shared + 43 || (bluetooth && report.len() < 78) {
        return;
    }
    // Linux's DS_OUTPUT_VALID_FLAG1_PLAYER_INDICATOR_CONTROL_ENABLE.
    report[shared + 1] |= 0x10;
    report[shared + 43] = lights & 0x1F;
    if bluetooth {
        let crc = crc32(&[&[0xA2], &report[..74]]);
        report[74..78].copy_from_slice(&crc.to_le_bytes());
    }
}

/// Builds the shutdown output report sent when the game exits: stops both
/// rumble motors, explicitly releases both DualSense adaptive triggers (`0x05`),
/// and optionally restores the default light bar colour if the title changed it.
pub(super) fn release_report(
    pad: Sony,
    bluetooth: bool,
    length: usize,
    reset_lightbar: bool,
) -> Vec<u8> {
    rumble_report_with_lightbar(
        pad,
        bluetooth,
        length,
        0,
        0,
        Triggers {
            left: effect_off(),
            right: effect_off(),
        },
        reset_lightbar.then_some(LIGHTBAR_DEFAULT),
    )
}

/// Which connection a DualSense that has both is used over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Transport {
    /// The cable while it is in, and Bluetooth otherwise.
    Auto,
    /// Bluetooth, also while the cable charges it.
    Bluetooth,
    /// The cable; over Bluetooth plain rumble and triggers only.
    Usb,
}

impl Transport {
    /// By a choice of the setting's.
    fn of(value: f32) -> Transport {
        match value {
            0.0 => Transport::Auto,
            1.0 => Transport::Bluetooth,
            _ => Transport::Usb,
        }
    }
}

fn parse_link(text: &str) -> Option<Transport> {
    match text.trim().trim_start_matches('\u{feff}').to_ascii_lowercase().as_str() {
        "auto" => Some(Transport::Auto),
        "bluetooth" | "bt" | "wireless" => Some(Transport::Bluetooth),
        "usb" | "cable" | "wired" => Some(Transport::Usb),
        _ => None,
    }
}

/// The connection where the menu does not say: `LARP_DS_LINK`'s (`auto`,
/// `bluetooth` or `usb`), else auto.
pub(super) fn default_link() -> Transport {
    static ASKED: std::sync::OnceLock<Transport> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = std::env::var("LARP_DS_LINK").ok();
        let link = asked.as_deref().and_then(parse_link).unwrap_or(Transport::Auto);
        if let Some(asked) = asked {
            tracing::info!(?link, asked = asked.trim(), "DualSense connection (LARP_DS_LINK: auto, bluetooth, usb)");
        }
        link
    })
}

/// The menu's choice, else [`default_link`].
#[cfg(windows)]
pub(super) fn link() -> Transport {
    dualsense::chosen(ControllerOption::Connection).map_or_else(default_link, Transport::of)
}

pub(super) use host::{
    audio_motors, audio_owner, bluetooth_radio, edge_ready, media_out, media_pad, pads_into, rumble,
    select_output, select_reader, stop_rumble, touch_ready, transfer_output,
};
use host::hid_paths;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Off,
    Auto,
    Both,
    Native,
}

fn parse_dualsense_mode(raw: Option<&str>) -> Mode {
    let Some(val) = raw.map(str::trim) else {
        return Mode::Auto;
    };
    if val == "0"
        || val.eq_ignore_ascii_case("off")
        || val.eq_ignore_ascii_case("false")
        || val.eq_ignore_ascii_case("no")
    {
        return Mode::Off;
    }
    if val == "1" {
        return Mode::Both;
    }
    if val.eq_ignore_ascii_case("native") {
        return Mode::Native;
    }
    Mode::Auto
}

/// `LARP_DUALSENSE`, named before the DualShock 4 was read and kept for
/// both: 0 disables HID, 1 combines it with host pads, native prefers
/// reporting HID pads exclusively. Auto allows HID beside idle host pads
/// and defers to nearby host button and trigger changes.
pub(super) fn mode() -> Mode {
    static MODE: std::sync::LazyLock<Mode> = std::sync::LazyLock::new(|| {
        parse_dualsense_mode(std::env::var("LARP_DUALSENSE").ok().as_deref())
    });
    *MODE
}

/// Whether a PlayStation pad (DualSense, DualSense Edge or DualShock 4) is
/// connected, read from the HID device paths alone, without opening one.
/// None with `LARP_DUALSENSE=0`, which reads no PlayStation pad. It has
/// Windows list every HID device: for the start only, [`connected`] is for
/// whoever asks more often.
pub(super) fn present() -> bool {
    mode() != Mode::Off && hid_paths().iter().any(|path| in_path(&String::from_utf16_lossy(path)).is_some())
}

/// The same at any time, and nobody is asked for it: what the start found,
/// and from the first scan on, whether one of them is open. The prompts begin
/// as PlayStation's when it is (unless `LARP_PROMPTS=xbox`).
pub(super) fn connected() -> bool {
    host::hid_active() && CONNECTED_NOW.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(test)]
pub(super) fn is_connected(there: bool) {
    CONNECTED_NOW.store(there, std::sync::atomic::Ordering::Release);
}

/// The PlayStation pad a HID device path names by its vendor and product
/// id: `vid_054c&pid_0ce6` on USB, `vid&0002054c_pid&0ce6` on Bluetooth.
pub(super) fn in_path(path: &str) -> Option<Sony> {
    let path = path.to_ascii_lowercase();
    let hex = |key: &str| -> Option<u16> {
        let at = path.find(key)? + key.len();
        u16::from_str_radix(path.get(at..at + 4)?, 16).ok()
    };
    let vendor = hex("vid_").or_else(|| hex("vid&0002"))?;
    let product = hex("pid_").or_else(|| hex("pid&"))?;
    Sony::of(vendor, product)
}

mod host {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Condvar, LazyLock, Mutex, PoisonError, RwLock};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
        SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA, SetupDiCreateDeviceInfoList,
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiEnumDeviceInterfaces,
        SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, SetupDiGetDevicePropertyW,
        SetupDiOpenDeviceInterfaceW,
    };
    use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID};
    use crate::endpoint::Container;
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData,
        HidD_GetAttributes, HidD_GetFeature, HidD_GetHidGuid, HidD_GetPreparsedData,
        HidD_GetSerialNumberString, HidP_GetCaps,
    };
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        ReadFile, WriteFile,
    };
    use windows_sys::Win32::System::IO::{
        CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED,
    };
    use windows_sys::Win32::System::Threading::CreateEventW;

    use crate::feedback::Motors;
    use crate::speaker;
    use super::{Output, PadAudio, Told, set_audio};
    use super::{
        CONNECTED_NOW, DONGLE, PadState, RELEASING, Sony, Triggers, apply_report_buttons,
        clear_effects, dongle_empty, effect_off, enabled, lightbar, mac, parse, raw_clicks,
        release_report, rumble_report_with_lightbar, serial_mac,
        sync_active_hooks, triggers,
    };

    /// How often to look for newly connected pads.
    const SCAN: Duration = Duration::from_secs(2);

    /// A pad in full-report mode sends reports all the time (hundreds a
    /// second); this long without one and we ask it whether it is still
    /// there. Over Bluetooth Windows can keep the device after the pad is
    /// switched off or out of range, and a read then waits for ever.
    const QUIET_MS: u32 = 500;

    /// The longest a reader waits for a rumble report to go out before it
    /// gives up on it and reads on.
    const WRITE_MS: u32 = 100;

    struct Pad {
        /// This connection's: a pad that reconnects gets a new one.
        id: u64,
        /// The open HID handle (`HANDLE` as `usize`); valid while listed in [`PADS`].
        handle: usize,
        path: Vec<u16>,
        /// The pad's Bluetooth address, the same over USB and Bluetooth:
        /// one pad seen through both is opened once.
        mac: Option<[u8; 6]>,
        kind: Sony,
        bluetooth: bool,
        /// Container shared by this HID device and its USB audio output.
        container: Option<Container>,
        /// The opposite transport took over. Only the new reader may write.
        retired: Arc<AtomicBool>,
        /// `None` until the first report, and while the pad is silent.
        state: Option<PadState>,
        /// Raw back buttons, only from a full DualSense Edge report.
        back: Option<u8>,
        /// Current touch capability, split click and expiring swipe.
        touch: crate::touchpad::Sample,
        /// The motor speeds (low, high) the title asked for last; the
        /// reader sends them when they change.
        rumble: Motors,
        /// Only an output we actually attempted needs a parting report.
        driven: Option<(usize, Output)>,
        /// Set by the reader once it leaves the read loop to send its final
        /// exit release report, so a retry cancel cannot abort that write.
        releasing: bool,
    }

    /// The open pads, in the order they were found.
    static PADS: Mutex<Vec<Pad>> = Mutex::new(Vec::new());
    /// Notified whenever a pad reader finishes releasing and leaves [`PADS`].
    static RELEASED: Condvar = Condvar::new();

    fn lock() -> std::sync::MutexGuard<'static, Vec<Pad>> {
        PADS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Paths found to be a pad already open over its other transport, with
    /// its address: not opened again on every scan (two feature reports
    /// and a log line each time) while that pad stays open.
    static TWINS: Mutex<Vec<(Vec<u16>, [u8; 6])>> = Mutex::new(Vec::new());

    // SDL may take ownership after the HID reader has already started.
    // Keep listening for handback, but never write to a pad owned by SDL.
    static HID_ACTIVE: AtomicBool = AtomicBool::new(true);
    static OUTPUT: RwLock<bool> = RwLock::new(true);
    static OUTPUT_EPOCH: AtomicU64 = AtomicU64::new(0);

    pub(super) fn hid_active() -> bool {
        HID_ACTIVE.load(Ordering::Acquire)
    }

    pub(in super::super) fn select_reader(hid: bool) {
        if hid_active() == hid {
            return;
        }
        HID_ACTIVE.store(hid, Ordering::Release);
        crate::mapped::select_output(hid);
        crate::touchpad::reports(false);
        crate::touchpad::block();
        {
            let mut pads = lock();
            for pad in pads.iter_mut() {
                pad.rumble = Motors::NONE;
                pad.touch.pulse = None;
                pad.touch.split_create = None;
            }
            SELECTED.store(0, Ordering::Release);
            note_owner(&pads);
        }
        sync_active_hooks();
        clear_effects();
        crate::haptics::wake_player();
    }

    // Only the SDL owner changes the output gate. Drain HID writes before
    // the final release. On handback SDL has already stopped its own motors.
    fn transfer(hid: bool, release: impl FnOnce()) {
        let mut writable = OUTPUT.write().unwrap_or_else(PoisonError::into_inner);
        if *writable != hid {
            *writable = hid;
            if !hid {
                release();
                OUTPUT_EPOCH.fetch_add(1, Ordering::Release);
            }
        }
    }

    fn parting_report(id: u64, kind: Sony, bluetooth: bool, length: usize, last: Output) -> Vec<u8> {
        let reset_bar = last.lightbar.is_some();
        let mut report = release_report(kind, bluetooth, length, reset_bar);
        let parting = PadAudio::new(
            speaker::audio(id, last.audio.speaker, true), false, speaker::mute_light(last.audio.mute_light, false),
        );
        set_audio(kind, bluetooth, &mut report, parting);
        if let Some(lights) = super::player_lights_in_report(None, last.player, reset_bar) {
            super::set_player_lights(kind, bluetooth, &mut report, lights);
        }
        report
    }

    fn release_driven<T>(mut duplicate: impl FnMut(usize) -> Option<T>, mut send: impl FnMut(&T, &[u8]) -> bool) {
        // Never hold the input lock while waiting for device I/O.
        let driven: Vec<_> = lock().iter_mut().filter_map(|pad| {
            let (length, last) = pad.driven.take()?;
            let handle = duplicate(pad.handle)?;
            Some((handle, pad.id, pad.kind, pad.bluetooth, length, last))
        }).collect();
        for (handle, id, kind, bluetooth, length, last) in driven {
            let report = parting_report(id, kind, bluetooth, length, last);
            let _ = send(&handle, &report) || send(&handle, &report);
        }
    }

    pub(in super::super) fn transfer_output(hid: bool) {
        use std::os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle};
        transfer(hid, || {
            // SAFETY: unnamed manual-reset event owned here for the writes.
            let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
            if event.is_null() {
                return;
            }
            release_driven(|raw| {
                // SAFETY: the reader removes its handle under the pad lock
                // before closing it. Keep only the duplicate outside the lock.
                unsafe { BorrowedHandle::borrow_raw(raw as HANDLE) }.try_clone_to_owned().ok()
            }, |pad: &OwnedHandle, report| write_report(pad.as_raw_handle(), event, report));
            // SAFETY: the synchronous waits above have finished.
            unsafe { CloseHandle(event) };
        });
    }

    fn send_if_active<T>(send: impl FnOnce() -> T) -> Option<T> {
        let writable = OUTPUT.read().unwrap_or_else(PoisonError::into_inner);
        writable.then(send)
    }

    // No retry delay while SDL still owns output. Keep the last known state
    // for handoff under the same gate as the write that produced it.
    fn attempt(id: u64, length: usize, told: &mut Told, next: Output, send: impl FnOnce(&Told) -> bool) -> Option<bool> {
        send_if_active(|| {
            if !lock().iter().any(|pad| pad.id == id) {
                return None;
            }
            let went = send(told);
            told.sent(next, went, Instant::now());
            if let Some(pad) = lock().iter_mut().find(|pad| pad.id == id) {
                pad.driven = Some((length, told.pad));
            }
            Some(went)
        }).flatten()
    }

    pub(in super::super) fn edge_ready() -> bool {
        hid_active() && lock().iter().any(|pad| pad.state.is_some() && pad.back.is_some())
    }

    pub(in super::super) fn touch_ready() -> bool {
        hid_active() && lock().iter().any(|pad| pad.state.is_some() && pad.touch.ready)
    }

    fn fill_states_at(pads: &[Pad], now: Instant, out: &mut Vec<(u64, PadState)>, touch: &mut crate::touchpad::Poll) {
        out.clear();
        out.extend(pads.iter().filter_map(|pad| {
            let mut state = pad.state?;
            apply_report_buttons(&mut state, pad.back, pad.touch.split_create);
            let physical = state;
            if pad.touch.apply(&mut state, now, touch.context) && touch.track {
                touch.before.push((pad.id, physical));
            }
            Some((pad.id, state))
        }));
    }

    fn fill_states(pads: &[Pad], out: &mut Vec<(u64, PadState)>, touch: &mut crate::touchpad::Poll) {
        fill_states_at(pads, Instant::now(), out, touch);
    }

    /// Fills `out` with the open pads' latest states and connection ids, oldest
    /// connection first, without the pads that are silent or yet to report;
    /// the first call starts looking for them.
    pub(in super::super) fn pads_into(out: &mut Vec<(u64, PadState)>, touch: &mut crate::touchpad::Poll) {
        static STARTED: LazyLock<()> = LazyLock::new(|| {
            let looking = std::thread::Builder::new().name("input: PlayStation pads".into()).spawn(|| {
                while !RELEASING.load(Ordering::Acquire) {
                    scan();
                    std::thread::sleep(SCAN);
                }
            });
            if let Err(error) = looking {
                tracing::warn!(%error, "PlayStation pads: not looked for");
            }
        });
        LazyLock::force(&STARTED);
        let pads = lock();
        crate::touchpad::reports(hid_active() && pads.iter().any(|pad| pad.touch.ready));
        fill_states(&pads, out, touch)
    }

    /// Asks pad `id` (a connection id from [`pads_into`]) to run its motors at
    /// these speeds; its reader sends them with the next report. A pad that
    /// went away is ignored.
    pub(in super::super) fn rumble(id: u64, request: Motors) {
        if let Some(pad) = lock().iter_mut().find(|pad| pad.id == id) {
            pad.rumble = request;
        }
    }

    /// Stops rumble motors and releases DualSense adaptive triggers (`0x05`) on
    /// every open PlayStation pad before the process exits. Safe
    /// and idempotent when called repeatedly or before the PlayStation HID
    /// backend was ever initialized (does not start the scan thread). Cancels
    /// pending HID reads so each reader writes its release report immediately,
    /// and waits up to 250 ms for the writes to finish.
    pub(in super::super) fn stop_rumble() -> bool {
        RELEASING.store(true, Ordering::Release);
        CONNECTED_NOW.store(false, Ordering::Release);
        sync_active_hooks();
        clear_effects();
        let deadline = Instant::now() + Duration::from_millis(250);
        let mut pads = lock();
        if pads.is_empty() {
            return false;
        }
        let cancel_waiting = |pads: &mut Vec<Pad>| {
            for pad in pads.iter_mut() {
                pad.rumble = Motors::default();
                if !pad.releasing {
                    // SAFETY: `pad.handle` stays open until `read` removes it from `PADS`.
                    unsafe { CancelIoEx(pad.handle as HANDLE, std::ptr::null()) };
                }
            }
        };
        cancel_waiting(&mut pads);
        while !pads.is_empty() {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let step = left.min(Duration::from_millis(50));
            let (guard, wait_result) = RELEASED
                .wait_timeout(pads, step)
                .unwrap_or_else(PoisonError::into_inner);
            pads = guard;
            if wait_result.timed_out() && !pads.is_empty() {
                // Covers a reader that entered `ReadFile` just after the first cancel.
                cancel_waiting(&mut pads);
            }
        }
        true
    }

    /// Removes pad `id` from [`PADS`], updates [`CONNECTED_NOW`], wakes any
    /// waiting [`stop_rumble`] call, and deactivates PS5-only hooks when no
    /// PlayStation pad remains connected.
    pub(super) fn on_pad_disconnected(id: u64) {
        let any_open = {
            let mut pads = lock();
            pads.retain(|pad| pad.id != id);
            note_owner(&pads);
            let any = !pads.is_empty();
            CONNECTED_NOW.store(any, Ordering::Release);
            RELEASED.notify_all();
            any
        };
        if !any_open {
            sync_active_hooks();
            if !enabled() {
                clear_effects();
            }
        }
    }

    #[cfg(test)]
    pub(super) fn insert_test_pad(id: u64, releasing: bool) {
        lock().push(Pad {
            id,
            handle: 0,
            path: Vec::new(),
            mac: None,
            kind: Sony::DualSense,
            bluetooth: false,
            container: None,
            retired: Arc::default(),
            state: None,
            back: None,
            touch: Default::default(),
            rumble: crate::Feedback::current().motors(0x8000, 0x4000),
            driven: None,
            releasing,
        });
        CONNECTED_NOW.store(true, Ordering::Release);
        sync_active_hooks();
    }

    #[cfg(test)]
    #[test]
    fn sdl_takeover_silences_open_hid_reports_until_handback() {
        let test = concat!(module_path!(), "::sdl_takeover_silences_open_hid_reports_until_handback");
        if !crate::alone(test, &[]) {
            return;
        }
        insert_test_pad(803, false);
        {
            let mut pads = lock();
            let pad = pads.last_mut().unwrap();
            pad.state = Some(PadState::REST);
            pad.back = Some(1);
            pad.touch.ready = true;
            pad.touch.pulse = Some((super::UP, Instant::now() + Duration::from_secs(1)));
            pad.touch.split_create = Some(true);
        }
        crate::touchpad::reports(true);
        let before = crate::touchpad::context();
        assert!(edge_ready() && touch_ready());
        let idle = Output {
            motors: (0, 0), triggers: Triggers::default(), lightbar: None,
            audio: PadAudio::new(speaker::Audio::Untouched, false, None), player: None,
        };
        let active = Output { motors: (400, 900), ..idle };
        let mut sent = Told::new(idle);
        assert_eq!(attempt(803, 48, &mut sent, active, |_| true), Some(true));
        select_reader(false);
        let mut releases = Vec::new();
        transfer(false, || release_driven(Some, |_, report| {
            releases.push(report.to_vec());
            releases.len() == 2
        }));
        assert_eq!(releases.len(), 2, "retry the refused stop");
        let release = &releases[1];
        assert_eq!((release[3], release[4]), (0, 0));
        assert_eq!(release[2] & 0x14, 0, "untouched light bar and player lights");
        let lit = Output { lightbar: Some([1, 2, 3]), player: Some(1), ..active };
        assert_eq!(parting_report(803, Sony::DualSense, false, 48, lit)[2] & 0x14, 0x14);
        assert_eq!(&release[11..22], &effect_off());
        assert_eq!(&release[22..33], &effect_off());
        assert!(!edge_ready() && !touch_ready());
        assert!(!super::enabled() && !super::connected());
        assert!(Destination::current().pads(&lock()).is_empty());
        assert_ne!(crate::touchpad::context(), before);
        assert_eq!(send_if_active::<bool>(|| panic!("lights must not interrupt SDL rumble")), None);
        let mut fresh = Told::new(idle);
        select_reader(true);
        assert_eq!(attempt(803, 48, &mut fresh, active, |_| panic!("still SDL")), None);
        assert_eq!(fresh.fails, 0);
        transfer(true, || panic!("handback must not send a second HID stop"));
        assert!(edge_ready() && touch_ready());
        assert!(fresh.due(&active, Instant::now()));
        assert_eq!(attempt(803, 48, &mut fresh, active, |_| true), Some(true));
        assert!(!fresh.due(&active, Instant::now()));
        {
            let pads = lock();
            assert_eq!(pads[0].touch.pulse, None);
            assert_eq!(pads[0].touch.split_create, None);
            assert_eq!(pads[0].rumble.speeds(), (0, 0));
        }
        on_pad_disconnected(803);
        assert_eq!(attempt(803, 48, &mut fresh, idle, |_| panic!("retired reader")), None);
    }

    #[cfg(test)]
    #[test]
    fn fill_states_reuses_capacity_and_skips_silent_pads() {
        let state = PadState {
            buttons: 0x4,
            ..Default::default()
        };
        let pad = |id, state, touch_pulse| Pad {
            id,
            handle: 0,
            path: Vec::new(),
            mac: None,
            kind: Sony::DualSense,
            bluetooth: false,
            container: None,
            retired: Arc::default(),
            state,
            back: None,
            touch: crate::touchpad::Sample { pulse: touch_pulse, ..Default::default() },
            driven: None,
            rumble: Motors::default(),
            releasing: false,
        };
        let t0 = Instant::now();
        let pads = [
            pad(1, Some(state), Some((super::UP, t0 + Duration::from_millis(80)))),
            pad(2, None, Some((super::DOWN, t0 + Duration::from_millis(80)))),
        ];
        let mut out = Vec::with_capacity(2);
        out.push((99, PadState::default()));
        let pointer = out.as_ptr();
        let capacity = out.capacity();

        let mut touch = crate::touchpad::Poll { track: true, ..Default::default() };
        fill_states_at(&pads, t0 + Duration::from_millis(20), &mut out, &mut touch);
        assert_eq!(touch.before, [(1, state)]);
        assert_eq!(
            out,
            [(
                1,
                PadState {
                    buttons: 0x4 | super::UP,
                    ..Default::default()
                }
            )]
        );
        assert_eq!(out.capacity(), capacity);
        assert_eq!(out.as_ptr(), pointer);

        // Once expired, the swipe pulse stops merging automatically even without new HID reports.
        touch.before.clear();
        fill_states_at(&pads, t0 + Duration::from_millis(80), &mut out, &mut touch);
        assert!(touch.before.is_empty());
        assert_eq!(out, [(1, state)]);
    }

    #[cfg(test)]
    #[test]
    fn split_click_override_keeps_create_view_bit_when_both_held() {
        let mut only_touchpad = PadState {
            buttons: super::VIEW,
            ..Default::default()
        };
        apply_report_buttons(&mut only_touchpad, None, Some(false));
        assert_eq!(only_touchpad.buttons, super::MENU);

        let mut with_create = PadState {
            buttons: super::VIEW,
            ..Default::default()
        };
        apply_report_buttons(&mut with_create, None, Some(true));
        assert_eq!(with_create.buttons, super::VIEW | super::MENU);
    }

    /// Windows sizes each report buffer for its top-level HID collection.
    /// The calibration and pairing reports use the same feature buffer; an
    /// output report is written as long as `output`, 0 when the pad
    /// declares none (then it does not rumble).
    struct Reports {
        input: Vec<u8>,
        feature: Vec<u8>,
        output: usize,
    }

    impl Reports {
        fn for_device(handle: HANDLE) -> Option<Self> {
            let mut data = 0;
            // SAFETY: the device is open and the output is writable.
            if !unsafe { HidD_GetPreparsedData(handle, &mut data) } {
                return None;
            }
            let mut caps = HIDP_CAPS::default();
            // SAFETY: `data` was obtained above and is released after its last use.
            let status = unsafe { HidP_GetCaps(data, &mut caps) };
            unsafe { HidD_FreePreparsedData(data) };
            if status != HIDP_STATUS_SUCCESS
                || caps.InputReportByteLength == 0
                || caps.FeatureReportByteLength == 0
            {
                return None;
            }
            Some(Self {
                input: vec![0; usize::from(caps.InputReportByteLength)],
                feature: vec![0; usize::from(caps.FeatureReportByteLength)],
                output: usize::from(caps.OutputReportByteLength),
            })
        }
    }

    /// Feature report `id` into `buffer` (its first byte), `false` when the
    /// pad did not answer. A round trip to the pad, so over Bluetooth it also
    /// tells whether the pad is still there.
    fn feature(handle: HANDLE, id: u8, buffer: &mut [u8]) -> bool {
        buffer.fill(0);
        buffer[0] = id;
        // SAFETY: the buffer is as long as we say.
        unsafe { HidD_GetFeature(handle, buffer.as_mut_ptr().cast(), buffer.len() as u32) }
    }

    /// Asks for the calibration report: it switches a pad on Bluetooth to
    /// full reports (DualSense 0x31, DualShock 4 0x11), again after it
    /// reconnected; over USB it changes nothing. `false` when the pad did
    /// not answer.
    fn full_reports(handle: HANDLE, pad: Sony, buffer: &mut [u8]) -> bool {
        feature(handle, pad.full_reports_feature(), buffer)
    }

    /// The pad's Bluetooth address, `None` when it does not tell: from its
    /// pairing report, or for a DualShock 4 on Bluetooth (no pairing report
    /// there) from the serial number Windows gives the device.
    fn address(handle: HANDLE, pad: Sony, bluetooth: bool, buffer: &mut [u8]) -> Option<[u8; 6]> {
        if pad == Sony::DualShock4 && bluetooth {
            let mut serial = [0u16; 128];
            // SAFETY: the buffer is as long as we say, in bytes.
            let ok = unsafe {
                HidD_GetSerialNumberString(
                    handle,
                    serial.as_mut_ptr().cast(),
                    size_of_val(&serial) as u32,
                )
            };
            let end = serial.iter().position(|&c| c == 0).unwrap_or(serial.len());
            return ok
                .then(|| serial_mac(&String::from_utf16_lossy(&serial[..end])))
                .flatten();
        }
        feature(handle, pad.pairing_feature(), buffer)
            .then(|| mac(buffer))
            .flatten()
    }

    /// Writes one output report, waiting at most [`WRITE_MS`] for it;
    /// `false` when it did not go out (the reader then notices a pad that
    /// went away on its own).
    fn write(handle: HANDLE, event: HANDLE, report: &[u8]) -> bool {
        send_if_active(|| write_report(handle, event, report)).unwrap_or(false)
    }

    fn write_report(handle: HANDLE, event: HANDLE, report: &[u8]) -> bool {
        // SAFETY: plain data; only the event is set.
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = event;
        let mut put = 0;
        // SAFETY: the report and `overlapped` outlive the write: every way
        // out below waits for it to end first.
        let started = unsafe {
            WriteFile(
                handle,
                report.as_ptr(),
                report.len() as u32,
                std::ptr::null_mut(),
                &mut overlapped,
            )
        };
        // SAFETY: plain query.
        if started == 0 && unsafe { GetLastError() } != ERROR_IO_PENDING {
            return false;
        }
        // SAFETY: the write started above.
        if unsafe { GetOverlappedResultEx(handle, &overlapped, &mut put, WRITE_MS, 0) } != 0 {
            return true;
        }
        // SAFETY: cancel the write and wait for it to end, so nothing reads
        // the report once we return.
        unsafe {
            CancelIoEx(handle, &overlapped);
            GetOverlappedResult(handle, &overlapped, &mut put, 1);
        }
        false
    }

    /// The Bluetooth HID service in a device path.
    fn over_bluetooth(path: &str) -> bool {
        path.to_ascii_lowercase().contains("{00001124-")
    }

    /// The open pad that is the one at address `mac`, over either transport.
    fn twin_of(pads: &[Pad], mac: Option<[u8; 6]>) -> Option<usize> {
        pads.iter().position(|pad| mac.is_some() && pad.mac == mac)
    }

    /// Whether a new connection of the pad `open` replaces it: USB does
    /// Bluetooth, or the other way when Bluetooth was asked for.
    fn takes_over(open: &Pad, bluetooth: bool, link: super::Transport) -> bool {
        open.bluetooth != bluetooth && bluetooth == (link == super::Transport::Bluetooth)
    }

    /// The physical device that the one at the interface `path` is a part of,
    /// where Windows says.
    fn container_of(path: &[u16]) -> Option<Container> {
        let path: Vec<u16> = path.iter().copied().chain([0]).collect();
        let mut id = windows::core::GUID::zeroed();
        let mut kind = 0;
        // SAFETY: a terminated path, and queries into structures of ours of the
        // sizes given; the list is destroyed before returning.
        let told = unsafe {
            let set = SetupDiCreateDeviceInfoList(std::ptr::null(), std::ptr::null_mut());
            if set == INVALID_HANDLE_VALUE as isize {
                return None;
            }
            let mut interface =
                SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..std::mem::zeroed() };
            let mut device = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..std::mem::zeroed() };
            // The list is empty until the interface's device is put in it.
            let told = SetupDiOpenDeviceInterfaceW(set, path.as_ptr(), 0, &mut interface) != 0
                && SetupDiEnumDeviceInfo(set, 0, &mut device) != 0
                && SetupDiGetDevicePropertyW(
                    set,
                    &device,
                    &DEVPKEY_Device_ContainerId,
                    &mut kind,
                    (&raw mut id).cast(),
                    size_of_val(&id) as u32,
                    std::ptr::null_mut(),
                    0,
                ) != 0;
            SetupDiDestroyDeviceInfoList(set);
            told
        };
        if told && kind == DEVPROP_TYPE_GUID { Container::new(id.to_u128()) } else { None }
    }

    /// One more than its connection id; 0 for none.
    static MEDIA_PAD: AtomicU64 = AtomicU64::new(0);

    pub(in super::super) fn media_pad() -> Option<u64> {
        MEDIA_PAD.load(Ordering::Acquire).checked_sub(1)
    }

    /// A pad opened a second time, to write its haptics and speaker reports
    /// beside its reader.
    pub(in super::super) struct MediaOut {
        handle: HANDLE,
        event: HANDLE,
        length: usize,
    }

    impl MediaOut {
        /// The bytes of its longest output report.
        pub(in super::super) fn length(&self) -> usize {
            self.length
        }

        /// Sends `report`, as long as Windows wants every one of the pad's.
        pub(in super::super) fn write(&self, report: &[u8]) -> bool {
            let mut whole = report.to_vec();
            whole.resize(self.length.max(report.len()), 0);
            write(self.handle, self.event, &whole)
        }
    }

    impl Drop for MediaOut {
        fn drop(&mut self) {
            // SAFETY: ours, and no write is under way.
            unsafe {
                CloseHandle(self.event);
                CloseHandle(self.handle);
            }
        }
    }

    /// Opens the pad `id` for its haptics and speaker.
    pub(in super::super) fn media_out(id: u64) -> Option<MediaOut> {
        let path = lock().iter().find(|pad| pad.id == id)?.path.clone();
        let (handle, reports, kind, _) = open(&path)?;
        if kind != Sony::DualSense || media_pad() != Some(id) {
            // SAFETY: newly opened. The connection went away during the open.
            unsafe { CloseHandle(handle) };
            return None;
        }
        // SAFETY: an unnamed manual-reset event; no security attributes.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            // SAFETY: just opened.
            unsafe { CloseHandle(handle) };
            return None;
        }
        Some(MediaOut { handle, event, length: reports.output })
    }

    // Auto has one motor destination. Follow the same connection for
    // haptics, the speaker and adaptive triggers, even at zero rumble.
    // Store id + 1 as for MEDIA_PAD. Zero also covers a host pad.
    static SELECTED: AtomicU64 = AtomicU64::new(0);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Destination {
        All,
        Auto(Option<u64>),
    }

    impl Destination {
        fn current() -> Self {
            if !hid_active() {
                Self::Auto(None)
            } else if super::mode() == super::Mode::Auto {
                Self::Auto(SELECTED.load(Ordering::Acquire).checked_sub(1))
            } else {
                Self::All
            }
        }

        fn accepts(self, id: u64) -> bool {
            self == Self::All || self == Self::Auto(Some(id))
        }

        fn pads(self, pads: &[Pad]) -> &[Pad] {
            match self {
                Self::All => pads,
                Self::Auto(None) => &[],
                Self::Auto(Some(id)) => pads.iter().find(|p| p.id == id).map_or(&[], std::slice::from_ref),
            }
        }
    }

    fn selected(targets: &[crate::joined::MotorTarget]) -> Option<u64> {
        match targets {
            [crate::joined::MotorTarget::Hid(id)] => Some(*id),
            _ => None,
        }
    }

    pub(in super::super) fn select_output(mode: super::Mode, targets: &[crate::joined::MotorTarget]) {
        if mode != super::Mode::Auto {
            return;
        }
        let next = selected(targets).map_or(0, |id| id + 1);
        if SELECTED.load(Ordering::Acquire) != next {
            let pads = lock();
            SELECTED.store(next, Ordering::Release);
            note_owner(&pads);
            crate::haptics::wake_player();
        }
    }

    fn media_pad_of(pads: &[Pad], link: super::Transport) -> Option<u64> {
        let mut dualsense = pads.iter().filter(|pad| pad.kind == Sony::DualSense);
        if link == super::Transport::Usb
            || link == super::Transport::Auto && dualsense.clone().any(|p| !p.bluetooth)
        {
            return None;
        }
        dualsense.find(|pad| pad.bluetooth).map(|pad| pad.id)
    }

    /// Only drive an endpoint tied to one live wired DualSense. If Windows
    /// cannot identify it, or two controllers might own it, keep HID rumble.
    fn owner_of(pads: &[Pad], link: super::Transport) -> Option<(u64, Container)> {
        let mut wired = None;
        for pad in pads.iter().filter(|p| p.kind == Sony::DualSense) {
            if pad.bluetooth {
                if link == super::Transport::Bluetooth {
                    return None;
                }
            } else if wired.replace((pad.id, pad.container?)).is_some() {
                return None;
            }
        }
        wired
    }

    // Withdraw routing before releasing the pad lock. Disconnects and
    // transport changes cannot leave the old path active on another pad.
    fn note_owner(pads: &[Pad]) {
        let link = super::link();
        let pads = Destination::current().pads(pads);
        let wireless = media_pad_of(pads, link);
        let wired = owner_of(pads, link);
        speaker::own(wireless.or(wired.map(|p| p.0)), wired.map(|p| p.1));
        let next = wireless.map_or(0, |id| id + 1);
        if MEDIA_PAD.swap(next, Ordering::AcqRel) != next {
            crate::haptics::wake_player();
        }
    }

    /// The current motor request before the USB haptics gain curve.
    pub(in super::super) fn audio_motors(id: u64) -> (u16, u16) {
        lock().iter().find(|pad| pad.id == id).map_or((0, 0), |pad| pad.rumble.speeds())
    }

    /// An id belongs to a single connection, including across reconnects.
    pub(in super::super) fn audio_owner() -> Option<(u64, Container)> {
        let pads = lock();
        owner_of(Destination::current().pads(&pads), super::link())
    }

    #[cfg(test)]
    #[test]
    fn transport_preference_is_live_and_audio_stays_on_a_unique_known_cable() {
        use super::Transport::*;
        let one = Container::new(0x123);
        let pad = |id, bluetooth, container| Pad {
            id,
            handle: 0,
            path: Vec::new(),
            mac: Some([id as u8; 6]),
            kind: Sony::DualSense,
            bluetooth,
            container,
            retired: Arc::default(),
            state: None,
            back: None,
            touch: Default::default(),
            driven: None,
            rumble: Motors::default(),
            releasing: false,
        };
        let wired = || pad(1, false, one);
        let radio = || pad(2, true, None);
        assert_eq!(twin_of(&[wired(), radio()], Some([2; 6])), Some(1));
        assert_eq!(twin_of(&[wired(), radio()], None), None);
        assert!(takes_over(&radio(), false, Auto));
        assert!(takes_over(&radio(), false, Usb));
        assert!(takes_over(&wired(), true, Bluetooth));
        assert!(!takes_over(&wired(), true, Auto));
        assert!(!takes_over(&radio(), false, Bluetooth));
        assert!(!takes_over(&wired(), false, Usb));
        assert_eq!(media_pad_of(&[radio()], Usb), None);
        assert_eq!(media_pad_of(&[radio()], Auto), Some(radio().id));
        assert_eq!(media_pad_of(&[radio(), wired()], Auto), None);
        assert_eq!(media_pad_of(&[wired(), radio()], Bluetooth), Some(radio().id));
        assert_eq!(media_pad_of(&[wired()], Bluetooth), None);
        assert_eq!(owner_of(&[wired(), radio()], Auto), Some((1, one.unwrap())));
        assert_eq!(owner_of(&[wired(), radio()], Bluetooth), None);
        assert_eq!(owner_of(&[radio()], Usb), None);
        assert_eq!(owner_of(&[wired(), pad(3, false, None)], Auto), None);
        assert_eq!(owner_of(&[wired(), pad(4, false, Container::new(0x456))], Auto), None);
        assert_eq!(owner_of(&[pad(3, false, None)], Auto), None);
        use crate::joined::MotorTarget::{Hid, Host};
        let which = |targets: &[crate::joined::MotorTarget]| Destination::Auto(selected(targets));
        let a = which(&[Hid(1)]);
        let b = which(&[Hid(2)]);
        let pair = [wired(), radio()];
        assert_eq!(owner_of(a.pads(&pair), Auto), Some((1, one.unwrap())));
        assert_eq!(media_pad_of(a.pads(&pair), Auto), None);
        assert_eq!(owner_of(b.pads(&pair), Auto), None);
        assert_eq!(media_pad_of(b.pads(&pair), Auto), Some(2));
        assert!(a.accepts(1) && !a.accepts(2) && !b.accepts(1) && b.accepts(2));
        assert_eq!(media_pad_of(b.pads(&[pad(1, true, None), radio()]), Auto), Some(2));
        assert_eq!(owner_of(a.pads(&[wired(), pad(3, false, Container::new(0x456))]), Auto), Some((1, one.unwrap())));
        for inactive in [which(&[Host(0)]), which(&[]), which(&[Hid(9)])] {
            assert!(inactive.pads(&pair).is_empty());
            assert!(!inactive.accepts(1) && !inactive.accepts(2));
        }
        assert_eq!(Destination::All.pads(&pair).len(), 2);
        let mut ds4 = wired();
        ds4.kind = Sony::DualShock4;
        assert_eq!(owner_of(&[ds4], Auto), None);
    }

    /// Opens the pads not open yet, each with a reader thread.
    fn scan() {
        if RELEASING.load(Ordering::Acquire) {
            return;
        }
        let mut paths = hid_paths();
        let first = super::link() == super::Transport::Bluetooth;
        paths.sort_by_key(|path| over_bluetooth(&String::from_utf16_lossy(path)) != first);
        {
            let pads = lock();
            // A twin whose pad went away is opened again: over USB, say,
            // after the Bluetooth link dropped with the cable still in.
            TWINS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|(path, mac)| {
                    // A live change of preference makes the other transport eligible.
                    paths.contains(path) && pads.iter().any(|pad| pad.mac == Some(*mac) && pad.bluetooth == first)
                });
        }
        for path in paths {
            if RELEASING.load(Ordering::Acquire) {
                return;
            }
            // Cheap filter before opening anything: Sony's vendor id is in
            // the path, as `vid_054c` (USB) or `vid&0002054c` (Bluetooth).
            let lower = String::from_utf16_lossy(&path).to_ascii_lowercase();
            if !lower.contains("054c") {
                continue;
            }
            if lock().iter().any(|pad| pad.path == path)
                || TWINS
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .iter()
                    .any(|(twin, _)| *twin == path)
            {
                continue;
            }
            let Some((handle, mut reports, pad, product)) = open(&path) else {
                continue;
            };
            // The Bluetooth HID service in the path; reports longer than USB's
            // 64 bytes are Bluetooth's too.
            let bluetooth = over_bluetooth(&lower) || reports.input.len() > 64;
            let mut link = Link { pad, product, bluetooth, took_over: false };
            let name = pad.name();
            // A paired pad that is switched off can still be listed over
            // Bluetooth, and the DualShock 4 adapter without a pad: it does
            // not answer.
            if !full_reports(handle, pad, &mut reports.feature) {
                tracing::debug!(path = %lower, pad = name, "PlayStation pad listed but not answering");
                // SAFETY: just opened, nothing else has it.
                unsafe { CloseHandle(handle) };
                continue;
            }
            let mac = address(handle, pad, bluetooth, &mut reports.feature);
            let container = if bluetooth || pad != Sony::DualSense { None } else { container_of(&path) };
            let retired = Arc::new(AtomicBool::new(false));
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let raw = handle as usize;
            let id = {
                let mut pads = lock();
                if RELEASING.load(Ordering::Acquire) {
                    None
                } else {
                    let twin = twin_of(&pads, mac);
                    let before = twin.filter(|&at| takes_over(&pads[at], bluetooth, super::link())).map(|at| {
                        let old = pads.remove(at);
                        link.took_over = true;
                        old.retired.store(true, Ordering::Release);
                        // SAFETY: the reader closes its handle only after taking this lock.
                        unsafe { CancelIoEx(old.handle as HANDLE, std::ptr::null()) };
                        old
                    });
                    (twin.is_none() || before.is_some()).then(|| {
                        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                        pads.push(Pad {
                            id,
                            handle: raw,
                            path: path.clone(),
                            mac,
                            kind: pad,
                            bluetooth,
                            container,
                            retired: Arc::clone(&retired),
                            state: before.as_ref().and_then(|old| old.state),
                            back: before.as_ref().and_then(|old| old.back),
                            touch: Default::default(),
                            rumble: before.map_or_else(Motors::default, |old| old.rumble),
                            driven: None,
                            releasing: false,
                        });
                        note_owner(&pads);
                        id
                    })
                }
            };
            let Some(id) = id else {
                if !RELEASING.load(Ordering::Acquire) {
                    tracing::info!(path = %lower, pad = name, bluetooth, "PlayStation pad already open over the other transport");
                    if let Some(mac) = mac {
                        TWINS
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push((path, mac));
                    }
                }
                // SAFETY: just opened, nothing else has it.
                unsafe { CloseHandle(handle) };
                continue;
            };
            tracing::info!(path = %lower, pad = name, bluetooth, "PlayStation pad connected");
            let was_connected = CONNECTED_NOW.swap(true, Ordering::AcqRel);
            sync_active_hooks();
            crate::haptics::on_playstation_connected();
            if !was_connected && enabled() {
                tracing::info!(
                    "PlayStation pad active: DualSense adaptive triggers, light bar, R2 notch, and PS5 rumble curve enabled"
                );
            }
            if let Err(error) = std::thread::Builder::new()
                .name("input: PlayStation pad".into())
                .spawn(move || read(raw as HANDLE, id, link, reports, retired))
            {
                on_pad_disconnected(id);
                // SAFETY: just opened, and no reader has it.
                unsafe { CloseHandle(handle) };
                tracing::warn!(%error, "could not start a PlayStation pad reader");
            }
        }
        // If a paired-but-asleep Bluetooth pad was listed at startup without
        // answering, keep `CONNECTED_NOW` synced to actually open pads so Xbox
        // controllers keep their stock rumble curve while no PS pad is awake.
        let any_open = {
            let pads = lock();
            note_owner(&pads);
            !pads.is_empty()
        };
        if CONNECTED_NOW.swap(any_open, Ordering::AcqRel) != any_open {
            sync_active_hooks();
        }
    }

    /// What a reader needs to know about its pad.
    #[derive(Clone, Copy)]
    struct Link {
        pad: Sony,
        /// The verified Sony product, distinguishing the adapter and the Edge.
        product: u16,
        bluetooth: bool,
        took_over: bool,
    }

    /// Reads reports until the pad goes away, then forgets it. Between
    /// reports it sends the pad the motor speeds the title asked for, when
    /// they changed: here rather than on the title's thread, which a write
    /// to a pad that went quiet would hold up.
    fn read(handle: HANDLE, id: u64, link: Link, mut reports: Reports, retired: Arc<AtomicBool>) {
        let Link {
            pad: kind,
            product,
            bluetooth,
            ..
        } = link;
        // Publish buttons and gestures from the same report together.
        let set = |state: Option<PadState>, back: Option<u8>, touch| {
            lock().iter_mut().find(|pad| pad.id == id).map(|pad| {
                pad.state = state;
                pad.back = back;
                pad.touch = touch;
                pad.rumble
            })
        };
        let mut touchpad = crate::touchpad::Reader::default();
        // SAFETY: unnamed manual-reset events; no security attributes.
        let (event, wrote) = unsafe {
            (
                CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()),
                CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()),
            )
        };
        let mut request = Motors::default();
        // The player lights this reader set: `None` while they are the normal
        // ones. A pad that connects with the stars chosen is set either way,
        // so nothing an earlier run left stays.
        let stars_since = Instant::now();
        let player = (kind == Sony::DualSense
            && super::super::options::chosen(larp_game::settings::ControllerOption::WantedStars) == Some(1.0))
        .then_some(super::player_lights::UNKNOWN);
        let speaker_left = if link.took_over && kind == Sony::DualSense { speaker::Audio::Speaker } else { speaker::Audio::Untouched };
        let mut told = Told::new(Output {
            // A new connection's motors are still.
            motors: (0, 0),
            // A pad keeps the last trigger effect it was sent (a run that
            // ended, or crashed, with one set leaves it stiff); as if one were
            // set, so the first report releases both triggers.
            triggers: Triggers { left: [0xFF; 11], right: [0xFF; 11] },
            lightbar: None,
            // As if the mute light were lit: a run that crashed may have left
            // it. The same for the speaker, by the pad's other connection.
            audio: PadAudio::new(speaker_left, false, speaker::mute_button().then_some(true)),
            player,
        });
        // Held as it connects is no press.
        let mut mute_was_held = true;
        let mut write_failed = false;
        let mut epoch = OUTPUT_EPOCH.load(Ordering::Acquire);
        // Clear any leftover adaptive-trigger resistance from a previous
        // session before the title sets new effects.
        if !retired.load(Ordering::Acquire) {
            release_adaptive_triggers(handle, wrote, kind, bluetooth, reports.output);
        }
        let why = 'pad: loop {
            if retired.load(Ordering::Acquire) {
                break 'pad "other transport took over";
            }
            if RELEASING.load(Ordering::Acquire) {
                break 'pad "exiting";
            }
            if event.is_null() {
                break 'pad "no event";
            }
            let selected = Destination::current().accepts(id);
            let carried = kind == Sony::DualSense && crate::haptics::carrying(id);
            let speeds = if selected { request.speeds() } else { (0, 0) };
            if bluetooth && carried {
                crate::haptics::bluetooth_motors(id, speeds);
            }
            let wanted = match kind {
                Sony::DualSense if carried => (0, 0),
                Sony::DualSense => crate::haptics::usb::motors(speeds, crate::haptics::usb::strength()),
                Sony::DualShock4 => speeds,
            };
            let player = if kind != Sony::DualSense {
                None
            } else {
                super::wanted_player_lights(stars_since.elapsed())
            };
            let muted = speaker::muted() && speaker::owned_by(id);
            let next = Output {
                motors: wanted,
                triggers: if selected { triggers() } else { Triggers::default() },
                // A colour nothing sets any more does not stay.
                lightbar: lightbar().or(told.pad.lightbar.and(Some(super::LIGHTBAR_DEFAULT))),
                audio: PadAudio::new(
                    speaker::audio(id, told.pad.audio.speaker, false),
                    carried,
                    speaker::mute_light(told.pad.audio.mute_light, muted),
                ),
                player,
            };
            let now = OUTPUT_EPOCH.load(Ordering::Acquire);
            if hid_active() && (epoch != now || told.due(&next, Instant::now())) && reports.output > 0 && !wrote.is_null() {
                let went = attempt(id, reports.output, &mut told, next, |last| {
                    epoch = now;
                    write_report(handle, wrote, &last.report(kind, bluetooth, reports.output, &next))
                });
                if went == Some(false) && !write_failed && !RELEASING.load(Ordering::Acquire) {
                    write_failed = true;
                    tracing::info!(
                        pad = kind.name(),
                        bluetooth,
                        "a PlayStation pad output report did not go out; it is sent again until one does"
                    );
                }
            }
            speaker::path_set(id, told.speaker_on);
            if RELEASING.load(Ordering::Acquire) {
                break 'pad "exiting";
            }
            // SAFETY: plain data; only the event is set.
            let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
            overlapped.hEvent = event;
            let mut got = 0;
            // SAFETY: the buffer and `overlapped` outlive the read: every way
            // out below waits for it to end first.
            let started = unsafe {
                ReadFile(
                    handle,
                    reports.input.as_mut_ptr(),
                    reports.input.len() as u32,
                    std::ptr::null_mut(),
                    &mut overlapped,
                )
            };
            // SAFETY: plain query.
            if started == 0 && unsafe { GetLastError() } != ERROR_IO_PENDING {
                break 'pad if RELEASING.load(Ordering::Acquire) {
                    "exiting"
                } else {
                    "read failed"
                };
            }
            loop {
                // SAFETY: the read started above.
                let done =
                    unsafe { GetOverlappedResultEx(handle, &overlapped, &mut got, QUIET_MS, 0) };
                if done != 0 {
                    if got == 0 {
                        break 'pad "read nothing";
                    }
                    break;
                }
                // SAFETY: plain query.
                if unsafe { GetLastError() } != WAIT_TIMEOUT {
                    break 'pad if RELEASING.load(Ordering::Acquire) {
                        "exiting"
                    } else {
                        "read failed"
                    };
                }
                if RELEASING.load(Ordering::Acquire) || retired.load(Ordering::Acquire) {
                    // SAFETY: cancel the read and wait for it to end before leaving.
                    unsafe {
                        CancelIoEx(handle, &overlapped);
                        GetOverlappedResult(handle, &overlapped, &mut got, 1);
                    }
                    break 'pad "exiting";
                }
                // Silent: whatever was held is not held any more, and the
                // pad may be gone without the read failing.
                touchpad.reset();
                set(None, None, Default::default());
                if !full_reports(handle, kind, &mut reports.feature) {
                    // SAFETY: cancel the read and wait for it to end, so
                    // nothing writes into the input buffer once we return.
                    unsafe {
                        CancelIoEx(handle, &overlapped);
                        GetOverlappedResult(handle, &overlapped, &mut got, 1);
                    }
                    break 'pad "not answering";
                }
            }
            let report = &reports.input[..got as usize];
            if let Some(plugged) = super::headphones(kind, report, bluetooth) {
                speaker::headphones(id, plugged);
            }
            if let Some(held) = super::mute_held(kind, report, bluetooth) {
                if held && !mute_was_held && speaker::available() && speaker::owned_by(id) {
                    speaker::mute_pressed();
                }
                mute_was_held = held;
            }
            // The adapter without a pad: nothing held, and no pad listed.
            let mut touch = Default::default();
            let state = if product == DONGLE && dongle_empty(report) {
                touchpad.reset();
                Some(None)
            } else {
                parse(kind, report, bluetooth).map(|state| {
                    let packets = crate::touchpad::parse_report(kind, report, bluetooth);
                    touch = touchpad.report(&packets, raw_clicks(kind, report, bluetooth), Instant::now());
                    Some(state)
                })
            };
            if let Some(state) = state
                && let Some(asked) = set(state, crate::edge::buttons(product, report, bluetooth), touch)
            {
                request = asked;
            }
        };
        if RELEASING.load(Ordering::Acquire) && !retired.load(Ordering::Acquire) {
            if let Some(pad) = lock().iter_mut().find(|pad| pad.id == id) {
                pad.releasing = true;
            }
            if reports.output > 0 && !wrote.is_null() {
                let report = parting_report(id, kind, bluetooth, reports.output, told.pad);
                // Once more if it did not go out: nothing else ends the
                // speaker, the motors and the triggers after this.
                let _ = write(handle, wrote, &report) || write(handle, wrote, &report);
            }
        }
        tracing::info!(
            why,
            pad = kind.name(),
            bluetooth,
            "PlayStation pad disconnected"
        );
        // Release adaptive triggers before closing the HID handle so resistance
        // does not stick until the pad is power-cycled.
        if !retired.load(Ordering::Acquire) {
            release_adaptive_triggers(handle, wrote, kind, bluetooth, reports.output);
        }
        on_pad_disconnected(id);
        // SAFETY: ours, and nothing uses them any more.
        unsafe {
            for event in [event, wrote] {
                if !event.is_null() {
                    CloseHandle(event);
                }
            }
            CloseHandle(handle);
        }
    }

    /// Writes DualSense `effect_off` (mode `0x05`) on both triggers. No-op for
    /// DualShock 4 or when output reports / write event are unavailable.
    fn release_adaptive_triggers(
        handle: HANDLE,
        wrote: HANDLE,
        kind: Sony,
        bluetooth: bool,
        output_len: usize,
    ) {
        if kind != Sony::DualSense || output_len == 0 || wrote.is_null() {
            return;
        }
        let off = Triggers {
            left: effect_off(),
            right: effect_off(),
        };
        let report = rumble_report_with_lightbar(kind, bluetooth, output_len, 0, 0, off, None);
        if !write(handle, wrote, &report) {
            tracing::debug!(
                pad = kind.name(),
                bluetooth,
                "DualSense adaptive-trigger release report did not go out"
            );
        }
    }

    /// Open a known Sony pad and keep its product ID for the report reader.
    fn open(path: &[u16]) -> Option<(HANDLE, Reports, Sony, u16)> {
        let mut name = path.to_vec();
        name.push(0);
        // SAFETY: a terminated path; no security attributes or template.
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut attributes = HIDD_ATTRIBUTES {
            Size: size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        // SAFETY: an open device and room for its attributes.
        let ours = unsafe { HidD_GetAttributes(handle, &mut attributes) }
            .then(|| Sony::of(attributes.VendorID, attributes.ProductID))
            .flatten();
        if let Some(pad) = ours
            && let Some(reports) = Reports::for_device(handle)
        {
            return Some((handle, reports, pad, attributes.ProductID));
        }
        // SAFETY: just opened.
        unsafe { CloseHandle(handle) };
        None
    }

    /// The device paths of the HID devices present, without terminators.
    pub(super) fn hid_paths() -> Vec<Vec<u16>> {
        // SAFETY: writes the HID interface GUID to the supplied buffer.
        let guid = unsafe {
            let mut guid = std::mem::zeroed();
            HidD_GetHidGuid(&mut guid);
            guid
        };
        device_paths(guid)
    }

    /// `GUID_BTHPORT_DEVICE_INTERFACE`.
    const BTHPORT: windows_sys::core::GUID =
        windows_sys::core::GUID::from_u128(0x0850302a_b344_4fda_9be9_90576b8d46f0);

    /// The Bluetooth adapter in use: its device path, and what its driver says
    /// of it (`IOCTL_BTH_GET_LOCAL_INFO`'s `BTH_LOCAL_RADIO_INFO`).
    pub(in super::super) fn bluetooth_radio() -> Option<(String, Vec<u8>)> {
        const GET_LOCAL_INFO: u32 = 0x41_0000;
        device_paths(BTHPORT).into_iter().find_map(|mut path| {
            let name = String::from_utf16_lossy(&path);
            path.push(0);
            // SAFETY: a terminated path; no security attributes or template.
            let handle = unsafe {
                CreateFileW(
                    path.as_ptr(),
                    GENERIC_READ,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if handle == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut info = vec![0u8; 512];
            let mut got = 0;
            // SAFETY: an open device and a buffer as long as we say; closed
            // after its last use.
            let ok = unsafe {
                let ok = windows_sys::Win32::System::IO::DeviceIoControl(
                    handle,
                    GET_LOCAL_INFO,
                    std::ptr::null(),
                    0,
                    info.as_mut_ptr().cast(),
                    info.len() as u32,
                    &mut got,
                    std::ptr::null_mut(),
                );
                CloseHandle(handle);
                ok
            };
            info.truncate(if ok != 0 { got as usize } else { 0 });
            Some((name, info))
        })
    }

    fn device_paths(guid: windows_sys::core::GUID) -> Vec<Vec<u16>> {
        let mut paths = Vec::new();
        // SAFETY: plain queries into buffers we own; the list is destroyed
        // before returning.
        unsafe {
            let set = SetupDiGetClassDevsW(
                &guid,
                std::ptr::null(),
                std::ptr::null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            );
            if set == INVALID_HANDLE_VALUE as isize {
                return paths;
            }
            for index in 0.. {
                let mut interface = SP_DEVICE_INTERFACE_DATA {
                    cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                    ..std::mem::zeroed()
                };
                if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), &guid, index, &mut interface)
                    == 0
                {
                    break;
                }
                let mut size = 0;
                SetupDiGetDeviceInterfaceDetailW(
                    set,
                    &interface,
                    std::ptr::null_mut(),
                    0,
                    &mut size,
                    std::ptr::null_mut(),
                );
                if size == 0 {
                    continue;
                }
                // u64s keep the detail's alignment.
                let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
                let detail = buffer
                    .as_mut_ptr()
                    .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
                (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(
                    set,
                    &interface,
                    detail,
                    size,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ) == 0
                {
                    continue;
                }
                let start = std::ptr::addr_of!((*detail).DevicePath).cast::<u16>();
                let room = (size as usize
                    - std::mem::offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath))
                    / 2;
                let wide = std::slice::from_raw_parts(start, room);
                let end = wide.iter().position(|&c| c == 0).unwrap_or(room);
                paths.push(wide[..end].to_vec());
            }
            SetupDiDestroyDeviceInfoList(set);
        }
        paths
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_playstation_pad_is_found_by_its_device_path() {
        use super::{Sony, in_path};
        let usb = r"\\?\HID#VID_054C&PID_0CE6&MI_03#8&1a2b3c&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let bluetooth = concat!(
            r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&0ce6",
            "#9&2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
        );
        let edge = r"\\?\HID#VID_054C&PID_0DF2#7&aa&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let ds4 = r"\\?\HID#VID_054C&PID_09CC#7&bb&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let xbox = r"\\?\HID#VID_045E&PID_0B13&IG_00#7&cc&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let sony_other = r"\\?\HID#VID_054C&PID_1234#7&dd&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(in_path(usb), Some(Sony::DualSense));
        assert_eq!(in_path(bluetooth), Some(Sony::DualSense));
        assert_eq!(in_path(edge), Some(Sony::DualSense));
        assert_eq!(in_path(ds4), Some(Sony::DualShock4));
        assert_eq!(in_path(xbox), None);
        assert_eq!(in_path(sony_other), None);
        // Sony headphones share the vendor id: not a pad.
        let headphones = r"\\?\hid#{0000111e-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&0d58#a&2&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(in_path(headphones), None);
        assert_eq!(in_path("no ids here"), None);
    }

    use super::*;

    #[test]
    fn the_pairing_report_holds_the_address() {
        let mut pairing = [0u8; 20];
        pairing[0] = 0x09;
        pairing[1..7].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
        assert_eq!(mac(&pairing), Some([1, 2, 3, 4, 5, 6]));
        // a pad that answered with nothing cannot be told apart
        assert_eq!(mac(&[0x09; 1]), None);
        assert_eq!(mac(&[0x09, 0, 0, 0, 0, 0, 0]), None);
    }

    #[test]
    fn a_usb_report_reads_as_a_pad() {
        let mut report = [0u8; 64];
        report[0] = 0x01;
        report[1..5].copy_from_slice(&[0, 255, 128, 128]); // left stick: left, down
        report[5] = 255; // L2
        report[8] = 0x20 | 2; // cross, D-pad right
        report[9] = 0x20 | 0x01; // options, L1
        let pad = parse(Sony::DualSense, &report, false).unwrap();
        assert_eq!(pad.buttons, A | RIGHT | MENU | LEFT_SHOULDER);
        assert_eq!(
            (pad.left_x, pad.left_y, pad.left_trigger),
            (-1.0, -1.0, 1.0)
        );
        assert!(pad.right_x.abs() < 0.01 && pad.right_y.abs() < 0.01);
    }

    #[test]
    fn bluetooth_reports_read_one_byte_further_in() {
        let mut report = [0u8; 78];
        report[0] = 0x31;
        report[2..6].copy_from_slice(&[128, 0, 255, 128]); // left up, right right
        report[7] = 255; // R2
        report[9] = 0x80 | 8; // triangle, D-pad centred
        let pad = parse(Sony::DualSense, &report, true).unwrap();
        assert_eq!(pad.buttons, Y);
        assert_eq!(
            (pad.left_y, pad.right_x, pad.right_trigger),
            (1.0, 1.0, 1.0)
        );
        // the same bytes over USB are not a pad report
        assert_eq!(parse(Sony::DualSense, &report, false), None);
    }

    #[test]
    fn the_short_bluetooth_report_reads_too() {
        let mut report = [0u8; 78];
        report[0] = 0x01;
        report[1..5].copy_from_slice(&[128; 4]);
        report[5] = 0x40 | 4; // circle, D-pad down
        report[7] = 0x02; // touchpad click
        report[8] = 128; // L2 halfway
        let pad = parse(Sony::DualSense, &report, true).unwrap();
        assert_eq!(pad.buttons, B | DOWN | VIEW);
        assert!((pad.left_trigger - 0.5).abs() < 0.01);
    }

    // Ported from VIscosity's hid.rs tests (commit d8db7a0), adapted to
    // this reader: sticks centre at 127.5 here, so 128 reads as nearly 0.

    /// A DualSense USB report: sticks, triggers, counter, three button
    /// bytes, the rest zero.
    fn dualsense_usb(sticks: [u8; 4], triggers: [u8; 2], buttons: [u8; 3]) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[0] = 0x01;
        r[1..5].copy_from_slice(&sticks);
        r[5..7].copy_from_slice(&triggers);
        r[8..11].copy_from_slice(&buttons);
        r
    }

    fn at_rest(v: f32) -> bool {
        v.abs() < 0.01
    }

    #[test]
    fn a_dualsense_on_usb_reads_as_a_console_pad() {
        // Cross, R1, Options, D-pad down-left; left stick fully up and
        // left, right stick at rest, L2 full.
        let r = dualsense_usb([0, 0, 128, 128], [255, 0], [0x20 | 5, 0x02 | 0x20, 0]);
        let pad = parse(Sony::DualSense, &r, false).unwrap();
        assert_eq!(pad.buttons, A | RIGHT_SHOULDER | MENU | DOWN | LEFT);
        assert_eq!((pad.left_x, pad.left_y), (-1.0, 1.0));
        assert!(at_rest(pad.right_x) && at_rest(pad.right_y));
        assert_eq!((pad.left_trigger, pad.right_trigger), (1.0, 0.0));
    }

    #[test]
    fn a_dualsense_on_bluetooth_reads_in_both_report_forms() {
        // The full report: the USB layout one byte later.
        let usb = dualsense_usb([255, 255, 0, 255], [0, 128], [0x80 | 8, 0x40, 0x02]);
        let mut full = vec![0x31, 0x00];
        full.extend(&usb[1..]);
        full.resize(78, 0);
        let pad = parse(Sony::DualSense, &full, true).unwrap();
        assert_eq!(pad, parse(Sony::DualSense, &usb, false).unwrap());
        assert_eq!(pad.buttons, Y | LEFT_STICK | VIEW);
        assert_eq!(
            (pad.left_x, pad.left_y, pad.right_x, pad.right_y),
            (1.0, -1.0, -1.0, -1.0)
        );
        // The short report before the full ones are asked for: buttons
        // before triggers.
        let short = [0x01, 128, 128, 128, 128, 0x10, 0x01, 0, 0, 255];
        let pad = parse(Sony::DualSense, &short, true).unwrap();
        assert_eq!(pad.buttons, X | UP | LEFT_SHOULDER);
        assert_eq!(pad.right_trigger, 1.0);
    }

    #[test]
    fn a_dualshock_4_reads_on_usb_and_bluetooth() {
        let mut usb = vec![0u8; 64];
        usb[0] = 0x01;
        usb[1..5].copy_from_slice(&[128, 128, 255, 0]);
        usb[5] = 0x40 | 2; // circle, D-pad right
        usb[6] = 0x10 | 0x80; // share, R3
        usb[7] = 0x02; // touchpad click
        usb[8] = 0;
        usb[9] = 255;
        let pad = parse(Sony::DualShock4, &usb, false).unwrap();
        assert_eq!(pad.buttons, B | RIGHT | VIEW | RIGHT_STICK);
        assert_eq!(
            (pad.right_x, pad.right_y, pad.right_trigger),
            (1.0, 1.0, 1.0)
        );
        assert!(at_rest(pad.left_x) && at_rest(pad.left_y) && pad.left_trigger == 0.0);
        // The same 0x01 report on Bluetooth, before the full ones: the 10
        // bytes the pad sends then.
        assert_eq!(parse(Sony::DualShock4, &usb[..10], true), Some(pad));
        // The full Bluetooth report: two bytes further in.
        let mut bt = vec![0x11, 0xC0, 0x00];
        bt.extend(&usb[1..]);
        bt.resize(547, 0);
        assert_eq!(parse(Sony::DualShock4, &bt, true), Some(pad));
        // Reports that are not input state, or too short.
        assert_eq!(parse(Sony::DualShock4, &[0x05, 0, 0], false), None);
        assert_eq!(parse(Sony::DualShock4, &usb[..9], false), None);
        assert_eq!(parse(Sony::DualSense, &[], false), None);
        // A DualShock 4 report is not a DualSense's, nor the other way.
        assert_eq!(parse(Sony::DualSense, &bt, true), None);
        assert_eq!(parse(Sony::DualShock4, &[0x31; 78], true), None);
    }

    #[test]
    fn the_adapter_without_a_pad_reads_as_no_pad() {
        let mut report = [0u8; 64];
        report[0] = 0x01;
        assert!(!dongle_empty(&report));
        report[31] = 0x04;
        assert!(dongle_empty(&report));
        // only the 64-byte USB report says so
        assert!(!dongle_empty(&report[..32]));
    }

    #[test]
    fn a_bluetooth_serial_number_holds_the_address_last_byte_first() {
        let pairing = Some([0x56, 0x34, 0x12, 0xEF, 0xCD, 0xAB]);
        assert_eq!(serial_mac("abcdef123456"), pairing);
        assert_eq!(serial_mac("AB:CD:EF:12:34:56"), pairing);
        assert_eq!(serial_mac("ab-cd-ef-12-34-56"), pairing);
        assert_eq!(serial_mac("000000000000"), None);
        assert_eq!(serial_mac("abcdef12345"), None);
        assert_eq!(serial_mac("abcdef1234567"), None);
        assert_eq!(serial_mac("Wireless Controller"), None);
        assert_eq!(serial_mac(""), None);
    }

    #[test]
    fn the_crc_is_ieee_crc_32() {
        assert_eq!(crc32(&[b"1234", b"56789"]), 0xCBF4_3926);
    }

    #[test]
    fn rumble_reports_put_the_motors_where_sony_reads_them() {
        let r = rumble_report(Sony::DualSense, false, 48, 0xFF00, 0x8000, Triggers::default());
        assert_eq!(r.len(), 48);
        assert_eq!(&r[..5], &[0x02, 0x03, 0x40, 0x7F, 0xFE]);
        let r = rumble_report(Sony::DualShock4, false, 32, 0x1000, 0x2000, Triggers::default());
        assert_eq!(r.len(), 32);
        assert_eq!(&r[..6], &[0x05, 0x01, 0x00, 0x00, 0x20, 0x10]);
        // Over Bluetooth the CRC ends the 78-byte report however long the
        // write is.
        for pad in [Sony::DualSense, Sony::DualShock4] {
            for length in [78, 547] {
                let r = rumble_report(pad, true, length, 0xFFFF, 0, Triggers::default());
                assert_eq!(r.len(), length);
                let crc = crc32(&[&[0xA2], &r[..74]]);
                assert_eq!(&r[74..78], &crc.to_le_bytes());
                assert!(r[78..].iter().all(|&b| b == 0));
            }
        }
        let r = rumble_report(Sony::DualSense, true, 547, 0xFFFF, 0, Triggers::default());
        assert_eq!(&r[..7], &[0x31, 0x00, 0x10, 0x03, 0x40, 0x00, 0xFF]);
        let r = rumble_report(Sony::DualShock4, true, 547, 0xFFFF, 0, Triggers::default());
        assert_eq!(&r[..8], &[0x11, 0xC0, 0x00, 0x01, 0x00, 0x00, 0x00, 0xFF]);
    }

    #[test]
    fn only_a_dualsense_report_carries_its_audio() {
        use super::super::speaker::Audio;
        let on = super::PadAudio { speaker: Audio::Speaker, volume: 0x64, haptics: true, mute_light: None };
        let off = Triggers::default();
        let mut usb = rumble_report(Sony::DualSense, false, 48, 0xFFFF, 0x8000, off);
        super::set_audio(Sony::DualSense, false, &mut usb, on);
        // Report id, then the shared part: flags (audio haptics left on),
        // volume at 5, path at 7.
        assert_eq!((usb[0], usb[1], usb[6], usb[8]), (0x02, 0x01 | 0xa0, 0x64, 0x38));
        assert_eq!((usb[2], usb[38]), (0xC0, 0x02));
        // The PS5's motor bytes, at full power.
        assert_eq!((usb[3], usb[4], usb[2] & 0x40, usb[37]), (127, 255, 0x40, 0));
        // The same shared part over Bluetooth, the preamp beside it, and the
        // CRC over what is sent.
        let mut report = rumble_report(Sony::DualSense, true, 547, 0xFFFF, 0x8000, off);
        super::set_audio(Sony::DualSense, true, &mut report, on);
        assert_eq!((report[0], report[3], report[8], report[10]), (0x31, 0xa1, 0x64, 0x38));
        assert_eq!((report[4], report[40], report.len()), (0xC0, 0x02, 547));
        assert_eq!(report[74..78], crc32(&[&[0xA2], &report[..74]]).to_le_bytes());
        // Nothing playing: as it was.
        let plain = rumble_report(Sony::DualSense, true, 547, 1, 1, off);
        let mut report = plain.clone();
        super::set_audio(Sony::DualSense, true, &mut report, super::PadAudio { speaker: Audio::Untouched, volume: 0x64, haptics: false, mute_light: None });
        assert_eq!(report, plain);
        for bluetooth in [false, true] {
            let plain = rumble_report(Sony::DualShock4, bluetooth, 78, 1, 1, off);
            let mut report = plain.clone();
            super::set_audio(Sony::DualShock4, bluetooth, &mut report, on);
            assert_eq!(report, plain);
        }
    }

    #[test]
    fn dualsense_reports_carry_trigger_effects() {
        let triggers = Triggers {
            right: [0x06, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
            left: [0x03, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        };
        let r = rumble_report(Sony::DualSense, false, 48, 0, 0, triggers);
        assert_eq!(r[1], 0x03 | 0x04 | 0x08);
        assert_eq!(&r[11..22], &triggers.right);
        assert_eq!(&r[22..33], &triggers.left);

        // Bluetooth moves the shared part three bytes in, so the effects do
        // too.
        let r = rumble_report(Sony::DualSense, true, 547, 0, 0, triggers);
        assert_eq!(r[3], 0x03 | 0x04 | 0x08);
        assert_eq!(&r[13..24], &triggers.right);
        assert_eq!(&r[24..35], &triggers.left);

        // The DualShock 4 has no adaptive triggers; only the motors.
        let r = rumble_report(Sony::DualShock4, false, 32, 0, 0, triggers);
        assert_eq!(r[1], 0x01);
        assert!(r[2..].iter().all(|&b| b == 0));
    }

    #[test]
    fn title_presets_encode_multi_position_and_lightbar() {
        let pistol = title_presets::resistance([1, 1, 1, 1, 1, 1, 1, 1, 2, 1]);
        assert_eq!(pistol[0], 0x21);
        assert_eq!(&pistol[1..3], &[0xFF, 0x03]);
        // Zone 8 has strength 2 (encoded 1), others have strength 1 (encoded 0).
        let packed = u32::from_le_bytes(pistol[3..7].try_into().unwrap());
        assert_eq!((packed >> (3 * 8)) & 0x7, 1);
        assert_eq!((packed >> (3 * 7)) & 0x7, 0);

        let brake = title_presets::resistance(title_presets::VEH_BRAKE_HEAVY);
        assert_eq!(brake[0], 0x21);
        // Zones 0..=2 disabled (0), zones 3..=9 enabled -> 0b11_1111_1000 = 0x03F8.
        assert_eq!(&brake[1..3], &[0xF8, 0x03]);

        let usb = rumble_report_with_lightbar(
            Sony::DualSense,
            false,
            48,
            0,
            0,
            Triggers::default(),
            Some(title_presets::LIGHTBAR_MAGENTA),
        );
        assert_eq!(usb[2] & 0x04, 0x04);
        assert_eq!(&usb[45..48], &[0xF3, 0x30, 0xD9]);

        let bt = rumble_report_with_lightbar(
            Sony::DualSense,
            true,
            547,
            0,
            0,
            Triggers::default(),
            Some(title_presets::LIGHTBAR_RED),
        );
        assert_eq!(bt[4] & 0x04, 0x04);
        assert_eq!(&bt[47..50], &[0xFF, 0x00, 0x00]);
    }

    #[test]
    fn dualshock4_lightbar_report_sets_rgb_over_usb_and_bluetooth_and_resets_on_exit() {
        // USB report 0x05: flags at [1] (0x01 rumble | 0x02 LED = 0x03), RGB at [6..9].
        let usb = rumble_report_with_lightbar(
            Sony::DualShock4,
            false,
            32,
            0x8000,
            0x4000,
            Triggers::default(),
            Some(title_presets::LIGHTBAR_MAGENTA),
        );
        assert_eq!(usb[0], 0x05);
        assert_eq!(usb[1], 0x03);
        assert_eq!((usb[4], usb[5]), (0x40, 0x80));
        assert_eq!(&usb[6..9], &title_presets::LIGHTBAR_MAGENTA);

        // Bluetooth report 0x11: flags at [3] (0x03), RGB at [8..11], valid CRC-32 at [74..78].
        let bt = rumble_report_with_lightbar(
            Sony::DualShock4,
            true,
            547,
            0x2000,
            0x1000,
            Triggers::default(),
            Some(title_presets::LIGHTBAR_RED),
        );
        assert_eq!(bt[0], 0x11);
        assert_eq!(bt[1], 0xC0);
        assert_eq!(bt[3], 0x03);
        assert_eq!((bt[6], bt[7]), (0x10, 0x20));
        assert_eq!(&bt[8..11], &title_presets::LIGHTBAR_RED);
        let crc = crc32(&[&[0xA2], &bt[..74]]);
        assert_eq!(&bt[74..78], &crc.to_le_bytes());

        // Exit release with reset_lightbar = true restores default PlayStation blue.
        let reset_usb = release_report(Sony::DualShock4, false, 32, true);
        assert_eq!(reset_usb[1], 0x03);
        assert_eq!((reset_usb[4], reset_usb[5]), (0, 0));
        assert_eq!(&reset_usb[6..9], &LIGHTBAR_DEFAULT);

        // Without a lightbar colour, LED flag stays clear (0x01).
        let no_led = rumble_report(Sony::DualShock4, false, 32, 0x8000, 0, Triggers::default());
        assert_eq!(no_led[1], 0x01);
        assert_eq!(&no_led[6..9], &[0, 0, 0]);
    }

    #[test]
    fn sony_pads_are_known_by_vendor_and_product() {
        assert_eq!(Sony::of(0x054C, 0x0CE6), Some(Sony::DualSense));
        assert_eq!(Sony::of(0x054C, 0x0DF2), Some(Sony::DualSense));
        assert_eq!(Sony::of(0x054C, 0x05C4), Some(Sony::DualShock4));
        assert_eq!(Sony::of(0x054C, 0x09CC), Some(Sony::DualShock4));
        assert_eq!(Sony::of(0x054C, 0x0BA0), Some(Sony::DualShock4));
        assert_eq!(Sony::of(0x054C, 0x0268), None); // DualShock 3
        assert_eq!(Sony::of(0x045E, 0x0B12), None);
    }

    #[test]
    fn env_parsers_trim_cmd_trailing_spaces() {
        // Windows cmd `set VAR=0 && ...` leaves a trailing space on the value.
        assert_eq!(parse_trigger_setting(None), TriggerSetting::Auto);
        assert_eq!(parse_trigger_setting(Some("")), TriggerSetting::Auto);
        assert_eq!(parse_trigger_setting(Some("   ")), TriggerSetting::Auto);
        assert_eq!(parse_trigger_setting(Some("0")), TriggerSetting::Off);
        assert_eq!(parse_trigger_setting(Some("0 ")), TriggerSetting::Off);
        assert_eq!(parse_trigger_setting(Some(" off ")), TriggerSetting::Off);
        assert_eq!(parse_trigger_setting(Some("FALSE")), TriggerSetting::Off);
        assert_eq!(parse_trigger_setting(Some("1 ")), TriggerSetting::ForceOn);
        assert_eq!(parse_trigger_setting(Some(" true ")), TriggerSetting::ForceOn);
        assert_eq!(parse_trigger_setting(Some("2 ")), TriggerSetting::Test);
        assert_eq!(parse_trigger_setting(Some(" 3 ")), TriggerSetting::Demo);

        assert_eq!(parse_dualsense_mode(None), Mode::Auto);
        assert_eq!(parse_dualsense_mode(Some("0 ")), Mode::Off);
        assert_eq!(parse_dualsense_mode(Some(" off ")), Mode::Off);
        assert_eq!(parse_dualsense_mode(Some("1 ")), Mode::Both);
        assert_eq!(parse_dualsense_mode(Some(" Native ")), Mode::Native);
        assert_eq!(parse_dualsense_mode(Some("oops")), Mode::Auto);

    }

    #[test]
    fn a_new_speaker_volume_is_sent_over_both_connections() {
        use super::super::{options, speaker::Audio};
        use larp_game::settings::ControllerOption;
        if !crate::alone(concat!(module_path!(), "::a_new_speaker_volume_is_sent_over_both_connections"), &[]) {
            return;
        }
        let sent = super::PadAudio::new(Audio::Speaker, false, None);
        assert_eq!(sent.volume, 0x64);
        let silent = super::PadAudio::new(Audio::Untouched, false, None);
        options::set(ControllerOption::SpeakerVolume, Some(80.0));
        let next = super::PadAudio::new(Audio::Speaker, false, None);
        // No report for it while the speaker does not play.
        let still = super::PadAudio::new(Audio::Untouched, false, None) == silent;
        options::set(ControllerOption::SpeakerVolume, None);
        assert!(next != sent && still);
        for (bluetooth, length, shared) in [(false, 48, 1), (true, 547, 3)] {
            let mut report = rumble_report(Sony::DualSense, bluetooth, length, 0, 0, Triggers::default());
            super::set_audio(Sony::DualSense, bluetooth, &mut report, next);
            assert_eq!((report[shared] & 0x20, report[shared + 5]), (0x20, 80));
            if bluetooth {
                assert_eq!(report[74..78], crc32(&[&[0xA2], &report[..74]]).to_le_bytes());
            }
        }
    }

    /// A pad that was told nothing yet and is to do nothing.
    fn idle() -> Output {
        Output {
            motors: (0, 0),
            triggers: Triggers::default(),
            lightbar: None,
            audio: PadAudio::new(speaker::Audio::Untouched, false, None),
            player: None,
        }
    }

    use super::super::speaker;

    const LEFT_AT: usize = 22;
    const RIGHT_AT: usize = 11;

    /// The report sent for `next`, which goes out or not, `ms` after `start`;
    /// `None` when none is due.
    fn tell(told: &mut Told, next: Output, went: bool, start: std::time::Instant, ms: u64) -> Option<Vec<u8>> {
        let now = start + std::time::Duration::from_millis(ms);
        told.due(&next, now).then(|| {
            let report = told.report(Sony::DualSense, false, 48, &next);
            told.sent(next, went, now);
            report
        })
    }

    #[test]
    fn a_failed_release_is_sent_again_until_it_goes_out() {
        let start = std::time::Instant::now();
        let active = Triggers { left: [0x21; 11], right: [0x26; 11] };
        for side in [LEFT_AT, RIGHT_AT] {
            let mut told = Told::new(Output { triggers: active, ..idle() });
            let mut wanted = active;
            if side == LEFT_AT { wanted.left = [0; 11] } else { wanted.right = [0; 11] }
            let next = Output { triggers: wanted, ..idle() };
            let mut tell = |went, ms| tell(&mut told, next, went, start, ms);
            for (went, ms) in [(false, 0), (false, 200), (true, 600)] {
                let report = tell(went, ms).unwrap();
                assert_eq!(report[side..side + 11], effect_off());
                let (other, effect) = if side == LEFT_AT { (RIGHT_AT, active.right) } else { (LEFT_AT, active.left) };
                assert_eq!(report[other..other + 11], effect, "the other trigger keeps its effect");
                // Not with every input report in between.
                assert!(went || tell(false, ms + 199).is_none());
            }
            // It went out: that was all.
            assert!(tell(true, 10_000).is_none());
        }
    }

    #[test]
    fn a_new_trigger_effect_wins_over_a_failed_release_and_one_that_may_have_begun_ends() {
        let start = std::time::Instant::now();
        let active = Triggers { left: [0x21; 11], right: [0x26; 11] };
        let mut told = Told::new(Output { triggers: active, ..idle() });
        assert!(tell(&mut told, idle(), false, start, 0).is_some());
        // At once, being another.
        let report = tell(&mut told, Output { triggers: active, ..idle() }, true, start, 1).unwrap();
        assert_eq!((&report[LEFT_AT..LEFT_AT + 11], &report[RIGHT_AT..RIGHT_AT + 11]), (&active.left[..], &active.right[..]));
        // Off, and an effect whose report failed: it may be set.
        assert!(tell(&mut told, idle(), true, start, 2).is_some());
        assert!(tell(&mut told, Output { triggers: active, ..idle() }, false, start, 3).is_some());
        let report = tell(&mut told, idle(), true, start, 4).unwrap();
        assert_eq!((&report[LEFT_AT..LEFT_AT + 11], &report[RIGHT_AT..RIGHT_AT + 11]), (&effect_off()[..], &effect_off()[..]));
        // An explicit off is nothing to release.
        let off = Output { triggers: Triggers { left: effect_off(), right: effect_off() }, ..idle() };
        assert!(tell(&mut told, off, true, start, 5).is_some());
        assert!(tell(&mut told, off, true, start, 10_000).is_none());
    }

    /// Its input goes on: a failed write takes up to 100 ms.
    #[test]
    fn a_pad_that_takes_nothing_is_told_ever_less_often() {
        let start = std::time::Instant::now();
        let mut told = Told::new(idle());
        let on = Output { motors: (0x8000, 0x8000), ..idle() };
        let tries: Vec<u64> = (0..30_000).step_by(100).filter(|&ms| tell(&mut told, on, false, start, ms).is_some()).collect();
        assert_eq!(tries, [0, 200, 600, 1400, 3000, 6200, 12_600, 19_000, 25_400]);
        // A change is told at once, and the count begins again with the first
        // that goes out.
        assert!(tell(&mut told, idle(), true, start, 25_401).is_some());
        assert!(tell(&mut told, on, false, start, 25_402).is_some());
        assert!(tell(&mut told, on, true, start, 25_602).is_some());
    }

    #[test]
    fn a_failed_stop_of_the_motors_is_sent_again() {
        let start = std::time::Instant::now();
        let mut told = Told::new(idle());
        assert!(tell(&mut told, idle(), true, start, 0).is_none());
        let report = tell(&mut told, Output { motors: (0x8000, 0x4000), ..idle() }, true, start, 1).unwrap();
        assert!(report[3] > 0 && report[4] > report[3]);
        for (went, ms) in [(false, 2), (false, 202), (true, 602)] {
            assert_eq!(tell(&mut told, idle(), went, start, ms).unwrap()[3..5], [0, 0]);
        }
        assert!(tell(&mut told, idle(), true, start, 10_000).is_none());
        // The light bar, the mute light and the player lights go back too.
        let lit = Output {
            lightbar: Some([1, 2, 3]),
            audio: PadAudio::new(speaker::Audio::Untouched, false, Some(true)),
            player: Some(0x0A),
            ..idle()
        };
        assert!(tell(&mut told, lit, false, start, 10_001).is_some());
        assert_eq!(told.pad.lightbar, Some([1, 2, 3]));
        assert_eq!(speaker::mute_light(told.pad.audio.mute_light, false), Some(false));
        let dark = Output { audio: PadAudio::new(speaker::Audio::Untouched, false, Some(false)), ..idle() };
        for went in [false, true] {
            let report = told.report(Sony::DualSense, false, 48, &dark);
            told.sent(dark, went, start);
            assert_eq!((report[2] & 0x11, report[9], report[44]), (0x11, 0, player_lights::normal(false)));
        }
        assert_eq!((told.pad.player, told.pad.audio.mute_light), (None, Some(false)));
    }

    /// The speaker's path through reports that fail: what the pad is sent, and
    /// whether the title's main output is left out.
    #[test]
    fn a_failed_report_never_leaves_the_speaker_on_nor_the_sounds_nowhere() {
        if !crate::alone(concat!(module_path!(), "::a_failed_report_never_leaves_the_speaker_on_nor_the_sounds_nowhere"), &[]) {
            return;
        }
        const ID: u64 = 80;
        let _routing = speaker::ROUTING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        speaker::test(true);
        let device = super::super::endpoint::Container::new(1);
        speaker::own(Some(ID), device);
        speaker::headphones(ID, false);
        let start = std::time::Instant::now();
        let mut told = Told::new(idle());
        // One turn of the player and of the reader: the report's enable bits
        // and path, if one is sent, and whether the sounds are the pad's.
        let turn = |told: &mut Told, went: bool, ms: u64| {
            speaker::route(Some(ID));
            let audio = PadAudio::new(speaker::audio(ID, told.pad.audio.speaker, false), false, None);
            let report = tell(told, Output { audio, ..idle() }, went, start, ms);
            speaker::path_set(ID, told.speaker_on);
            (report.map(|r| (r[1] & 0xA0, r[8] & 0x30)), speaker::routed())
        };
        const ON: Option<(u8, u8)> = Some((0xA0, 0x30));
        const BACK: Option<(u8, u8)> = Some((0x80, 0));
        // The first does not go out: the main output has the sounds, and an
        // unchanged one that does gives them to the pad.
        assert_eq!(turn(&mut told, false, 0), (ON, false));
        assert_eq!(turn(&mut told, false, 100), (None, false));
        assert_eq!(turn(&mut told, true, 200), (ON, true));
        assert_eq!(turn(&mut told, true, 201), (None, true));
        // Headphones: off at once, and told until the pad took it.
        speaker::headphones(ID, true);
        assert!(!speaker::routed());
        assert_eq!(turn(&mut told, false, 300), (BACK, false));
        assert_eq!(turn(&mut told, false, 400), (None, false));
        assert_eq!(turn(&mut told, false, 500), (BACK, false));
        // The game closes meanwhile: the speaker is still to be given back.
        assert_eq!(speaker::audio(ID, told.pad.audio.speaker, true), speaker::Audio::Restored);
        assert_eq!(turn(&mut told, true, 900), (BACK, false));
        assert!(matches!(turn(&mut told, true, 901), (Some((0, 0)), false)));
        assert_eq!(turn(&mut told, true, 10_000), (None, false));
        assert_eq!(speaker::audio(ID, told.pad.audio.speaker, true), speaker::Audio::Untouched);
        // Out again, and in while the report that turns it on fails: it may
        // have arrived.
        speaker::headphones(ID, false);
        assert_eq!(turn(&mut told, false, 10_001), (ON, false));
        speaker::headphones(ID, true);
        assert_eq!(turn(&mut told, true, 10_002), (BACK, false));
        // Another pad has the speaker: this one gives it back, and takes it
        // again from the start.
        speaker::headphones(ID, false);
        assert_eq!(turn(&mut told, true, 10_003), (ON, true));
        speaker::own(None, None);
        assert!(!speaker::routed() && !speaker::armed());
        // Back before this reader's next turn: the pad still has it on.
        speaker::own(Some(ID), device);
        speaker::headphones(ID, false);
        assert_eq!(turn(&mut told, true, 10_005), (None, true));
        speaker::own(None, None);
        assert_eq!(turn(&mut told, false, 10_006), (BACK, false));
        assert_eq!(turn(&mut told, true, 10_206), (BACK, false));
        speaker::route(None);
        speaker::test(false);
    }

    #[test]
    fn the_mute_button_is_read_from_a_dualsenses_full_reports() {
        let mut usb = [0u8; 64];
        usb[0] = 0x01;
        usb[10] = 0xFB;
        assert_eq!(mute_held(Sony::DualSense, &usb, false), Some(false));
        usb[10] = 0x04;
        assert_eq!(mute_held(Sony::DualSense, &usb, false), Some(true));
        let mut bluetooth = [0u8; 78];
        bluetooth[0] = 0x31;
        assert_eq!(mute_held(Sony::DualSense, &bluetooth, true), Some(false));
        bluetooth[11] = 0x04;
        assert_eq!(mute_held(Sony::DualSense, &bluetooth, true), Some(true));
        // The short report over Bluetooth, and a DualShock 4's counter there.
        assert_eq!(mute_held(Sony::DualSense, &[0x01, 0, 0, 0, 0, 0, 0, 0x04, 0, 0], true), None);
        assert_eq!(mute_held(Sony::DualShock4, &usb, false), None);
    }

    #[test]
    fn the_mute_light_is_sent_over_both_connections() {
        use super::super::speaker::Audio;
        for (bluetooth, length, shared) in [(false, 48, 1), (true, 547, 3)] {
            for (light, sent) in [(Some(true), (1, 1)), (Some(false), (1, 0)), (None, (0, 0))] {
                let mut report = rumble_report(Sony::DualSense, bluetooth, length, 0, 0, Triggers::default());
                super::set_audio(Sony::DualSense, bluetooth, &mut report, super::PadAudio::new(Audio::Untouched, false, light));
                assert_eq!((report[shared + 1] & 1, report[shared + 8]), sent);
                if bluetooth {
                    assert_eq!(report[74..78], crc32(&[&[0xA2], &report[..74]]).to_le_bytes());
                }
            }
        }
    }

    #[test]
    fn headphones_are_read_from_full_reports_only() {
        let mut usb = [0u8; 64];
        usb[0] = 0x01;
        assert_eq!(headphones(Sony::DualSense, &usb, false), Some(false));
        usb[54] = 0x03;
        assert_eq!(headphones(Sony::DualSense, &usb, false), Some(true));
        assert_eq!(headphones(Sony::DualSense, &usb[..10], true), None);
        assert_eq!(headphones(Sony::DualShock4, &usb, false), None);
        let mut bluetooth = [0u8; 78];
        bluetooth[0] = 0x31;
        bluetooth[55] = 0x01;
        assert_eq!(headphones(Sony::DualSense, &bluetooth, true), Some(true));
    }

    #[test]
    fn lightbar_color_parser_rejects_malformed_hex() {
        // Six bytes can split a character at either channel boundary.
        for raw in [
            "a\u{20ac}bc", "#ab\u{20ac}d", "\u{e9}\u{e9}\u{e9}", "#+f+f+f", "ff00+1",
            "#ff00zz", "", "#", "abcde", "abcdef0", "##123456",
        ] {
            assert_eq!(parse_lightbar_color(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn wanted_stars_light_that_many_player_lights_and_six_blinks() {
        use std::time::Duration;
        let at = |stars| player_lights::pattern(stars, Duration::ZERO);
        // The PS5's player patterns, the same on the left and the right.
        assert_eq!([at(1), at(2), at(3), at(4), at(5)], [0x04, 0x0A, 0x15, 0x1B, 0x1F]);
        for stars in 1..=5u8 {
            assert_eq!(at(stars).count_ones(), u32::from(stars));
            assert_eq!(at(stars).reverse_bits() >> 3, at(stars), "{stars} is symmetric");
        }
        // No stars: none lit, so one star (the middle) is not the normal light.
        assert_eq!(at(0), 0);
        assert_eq!(at(1), player_lights::NORMAL_WITH_LIGHTBAR);
        let six = |ms| player_lights::pattern(6, Duration::from_millis(ms));
        assert_eq!((six(0), six(499), six(500), six(999), six(1000)), (0x1F, 0x1F, 0, 0, 0x1F));
        assert_eq!(player_lights::normal(true), 0x04);
        assert_eq!(player_lights::normal(false), 0);
    }

    #[test]
    fn the_normal_player_lights_come_back_once_and_are_otherwise_left_alone() {
        use player_lights::UNKNOWN;
        // Off from the start, no stars: reports are as before.
        assert_eq!(player_lights_in_report(None, None, true), None);
        // On as the pad connects (or reconnects): set either way.
        assert_eq!(player_lights_in_report(None, Some(UNKNOWN), true), Some(0x04));
        assert_eq!(player_lights_in_report(Some(0x0A), Some(UNKNOWN), true), Some(0x0A));
        // No stars with the setting on: none lit, in every report.
        assert_eq!(player_lights_in_report(Some(0), Some(0x04), true), Some(0));
        // Stars show in every report, light bar or not.
        assert_eq!(player_lights_in_report(Some(0x15), Some(0x15), false), Some(0x15));
        // The setting turned off, the stars not readable, or the game closing:
        // the normal light again.
        assert_eq!(player_lights_in_report(None, Some(0x15), true), Some(0x04));
        assert_eq!(player_lights_in_report(None, Some(0), true), Some(0x04));
        assert_eq!(player_lights_in_report(None, Some(0x15), false), Some(0x00));
    }

    #[test]
    fn player_lights_go_into_dualsense_reports_over_usb_and_bluetooth() {
        let off = Triggers::default();
        let mut usb = rumble_report_with_lightbar(Sony::DualSense, false, 48, 0, 0, off, Some([1, 2, 3]));
        assert_eq!(usb[1 + 43], 0x04);
        set_player_lights(Sony::DualSense, false, &mut usb, 0x15);
        assert_eq!((usb[1 + 1] & 0x10, usb[1 + 43]), (0x10, 0x15));
        set_player_lights(Sony::DualSense, false, &mut usb, 0);
        assert_eq!((usb[1 + 1] & 0x10, usb[1 + 43]), (0x10, 0), "none lit is sent too");
        assert_eq!(&usb[1 + 44..1 + 47], &[1, 2, 3], "the light bar stays");

        let mut bt = rumble_report_with_lightbar(Sony::DualSense, true, 547, 0, 0, off, None);
        set_player_lights(Sony::DualSense, true, &mut bt, 0x1F);
        assert_eq!((bt[3 + 1] & 0x10, bt[3 + 43]), (0x10, 0x1F));
        let crc = crc32(&[&[0xA2], &bt[..74]]);
        assert_eq!(bt[74..78], crc.to_le_bytes());
        assert_eq!(bt.len(), 547);

        // The DualShock 4 has none, and a short report is left alone.
        let ds4 = rumble_report_with_lightbar(Sony::DualShock4, false, 32, 0, 0, off, Some([1, 2, 3]));
        let mut changed = ds4.clone();
        set_player_lights(Sony::DualShock4, false, &mut changed, 0x1F);
        assert_eq!(changed, ds4);
        let mut short = vec![0x02; 32];
        set_player_lights(Sony::DualSense, false, &mut short, 0x1F);
        assert_eq!(short, vec![0x02; 32]);
    }

    #[test]
    fn the_launch_connection_matches_the_menu() {
        assert_eq!(parse_link("\u{feff}Bluetooth\r\n"), Some(Transport::Bluetooth));
        assert_eq!(parse_link(" usb "), Some(Transport::Usb));
        assert_eq!(parse_link("auto"), Some(Transport::Auto));
        assert_eq!(parse_link("?"), None);
        let def = larp_game::normal::SETTINGS.iter().find(|def| def.key == "controller_connection").unwrap();
        for choice in def.choices {
            assert_eq!(parse_link(choice.text), Some(Transport::of(choice.value as f32)), "{}", choice.text);
        }
    }

    #[test]
    fn the_titles_lights_override_a_chosen_colour_only_while_lit() {
        let police = TitleBar::Lit(title_presets::LIGHTBAR_RED);
        let ours = Some(title_presets::LIGHTBAR_MAGENTA);
        let configured = Some(title_presets::LIGHTBAR_WHITE);
        assert_eq!(pick_bar(police, true, ours, configured), Some(title_presets::LIGHTBAR_RED));
        assert_eq!(pick_bar(police, false, ours, configured), ours);
        assert_eq!(pick_bar(TitleBar::Reset, true, ours, configured), ours);
        assert_eq!(pick_bar(police, true, None, configured), configured);
        assert_eq!(pick_bar(TitleBar::Reset, true, None, None), Some(LIGHTBAR_DEFAULT));
        assert_eq!(pick_bar(police, false, None, None), None);
    }

    #[test]
    fn exit_release_report_releases_both_triggers_and_stops_motors() {
        let usb = release_report(Sony::DualSense, false, 48, false);
        assert_eq!(usb[0], 0x02);
        assert_eq!(usb[1], 0x03 | 0x04 | 0x08);
        assert_eq!(usb[2] & 0x04, 0); // lightbar untouched
        assert_eq!((usb[3], usb[4]), (0, 0)); // motors off
        assert_eq!(&usb[11..22], &effect_off()); // R2 off (0x05)
        assert_eq!(&usb[22..33], &effect_off()); // L2 off (0x05)

        let bt = release_report(Sony::DualSense, true, 547, true);
        assert_eq!(bt[0], 0x31);
        assert_eq!(bt[3], 0x03 | 0x04 | 0x08);
        assert_eq!(bt[4] & 0x04, 0x04); // lightbar reset requested
        assert_eq!((bt[5], bt[6]), (0, 0));
        assert_eq!(&bt[13..24], &effect_off());
        assert_eq!(&bt[24..35], &effect_off());
        assert_eq!(&bt[47..50], &LIGHTBAR_DEFAULT);
        let crc = crc32(&[&[0xA2], &bt[..74]]);
        assert_eq!(&bt[74..78], &crc.to_le_bytes());

        let ds4 = release_report(Sony::DualShock4, false, 32, false);
        assert_eq!(&ds4[..6], &[0x05, 0x01, 0x00, 0x00, 0x00, 0x00]);
    }

    fn pads() -> Vec<(u64, PadState)> {
        let mut out = Vec::new();
        pads_into(&mut out, &mut Default::default());
        out
    }

    /// With a pad connected: sends the fixed test effect (feedback on the
    /// right trigger, a weapon stop on the left) for a few seconds. A pad that
    /// takes it is easy to tell from one that does not.
    #[test]
    #[ignore = "needs a pad: cargo test -p hustler-input connected_playstation_triggers -- --ignored --nocapture"]
    fn connected_playstation_triggers() {
        use std::time::{Duration, Instant};
        // The setting is read once, and nothing else has asked yet.
        // SAFETY: this test runs by itself; no other thread reads the environment.
        unsafe { std::env::set_var("LARP_DS_TRIGGERS", "2") };
        let found = Instant::now();
        while pads().is_empty() && found.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(100));
        }
        eprintln!("sending the fixed trigger effect for 8 seconds");
        std::thread::sleep(Duration::from_secs(8));
    }

    #[test]
    fn zero_strength_vibration_releases_trigger_off() {
        // Mode 0x26 with strength 0 must emit effect_off (0x05), not an
        // all-zones-enabled payload with force=0 (which DualSense latches stiff).
        let mut values = [0; 16];
        values[2] = 40;
        let zero_vib = crate::ps5_trigger::title_effect(5, &values).unwrap();
        assert_eq!(zero_vib, effect_off());
        let active = Triggers {
            left: [0; 11],
            right: zone_effect(0x26, 4, 54),
        };
        let released = resolve_trigger_transition(active, Triggers::default());
        assert_eq!(released.right, effect_off());
    }

    #[test]
    fn lightbar_color_parser_supports_off_and_named_presets() {
        assert_eq!(parse_lightbar_color("off"), Some([0, 0, 0]));
        assert_eq!(parse_lightbar_color(" OFF "), Some([0, 0, 0]));
        assert_eq!(parse_lightbar_color("blue"), Some(LIGHTBAR_DEFAULT));
        assert_eq!(parse_lightbar_color("#FF0080"), Some([0xFF, 0x00, 0x80]));
        assert_eq!(parse_lightbar_color("red "), Some(title_presets::LIGHTBAR_RED));
        assert_eq!(parse_lightbar_color("invalid"), None);
        assert_eq!(parse_lightbar_color("a?001"), None);
    }

    #[test]
    fn shutdown_is_idempotent_uninitialized_and_through_disconnect_with_active_trigger() {
        use std::sync::atomic::Ordering;
        use std::time::{Duration, Instant};

        let this = concat!(module_path!(), "::shutdown_is_idempotent_uninitialized_and_through_disconnect_with_active_trigger");
        if !crate::alone(this, &[]) {
            return;
        }

        // 1. Repeated shutdown when the PS5 backend was never initialized:
        //    idempotent, returns false, and never spawns the haptics thread.
        crate::shut_down();
        crate::shut_down();
        assert!(!stop_rumble());
        assert!(!crate::haptics::player_started_for_test());
        assert_eq!(triggers(), Triggers::default());

        // Reset releasing flag for the active-trigger disconnect & shutdown scenarios.
        RELEASING.store(false, Ordering::Release);
        crate::haptics::reset_for_test();

        // 2. Pad connects (partial init: state = None) while an adaptive trigger
        //    and dynamic lightbar are active, then disconnects mid-effect.
        let mut values = [0; 16];
        values[..3].copy_from_slice(&[2, 6, 8]);
        let weapon = crate::ps5_trigger::title_effect(4, &values).unwrap();
        let active = Triggers {
            left: [0; 11],
            right: weapon,
        };
        host::insert_test_pad(9001, true);
        *HOOKED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = active;
        *TITLE_LIGHTBAR
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            TitleBar::Lit(title_presets::LIGHTBAR_RED);
        assert_eq!(triggers(), active);
        assert_eq!(lightbar(), Some(title_presets::LIGHTBAR_RED));

        host::on_pad_disconnected(9001);
        assert!(!CONNECTED_NOW.load(Ordering::Acquire));
        assert_eq!(triggers(), Triggers::default());
        assert_eq!(lightbar(), None);
        // Any active trigger transitions cleanly to DualSense mode 0x05 (off).
        let transition = resolve_trigger_transition(active, triggers());
        assert_eq!(transition.right, effect_off());

        // Repeated shutdown after disconnect must remain a fast no-op.
        crate::shut_down();
        crate::shut_down();
        assert!(!stop_rumble());

        // 3. Concurrent disconnect during shutdown while a trigger is active
        //    (e.g. host_gpu_failed + PadReleaseGuard unwinding simultaneously):
        //    first shutdown wakes promptly on disconnect, second is a no-op.
        RELEASING.store(false, Ordering::Release);
        crate::haptics::reset_for_test();
        host::insert_test_pad(9002, true);
        *HOOKED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = active;
        let disconnector = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(15));
            let rel = release_report(Sony::DualSense, false, 48, true);
            assert_eq!(&rel[11..22], &effect_off());
            assert_eq!(&rel[22..33], &effect_off());
            host::on_pad_disconnected(9002);
        });
        let started = Instant::now();
        assert!(stop_rumble());
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "shutdown should wake promptly when the pad finishes releasing"
        );
        disconnector.join().unwrap();
        // Second and third shutdown calls (e.g. PadReleaseGuard drop) are idempotent.
        crate::shut_down();
        assert!(!stop_rumble());
        assert_eq!(triggers(), Triggers::default());
    }

    /// With a pad connected: rumbles each PlayStation pad for a second, then
    /// prints every change of state for `LARP_PAD_SECONDS` (default 20).
    #[test]
    #[ignore = "needs a pad: cargo test -p hustler-input connected_playstation_pads -- --ignored --nocapture"]
    fn connected_playstation_pads() {
        use std::time::{Duration, Instant};
        let found = Instant::now();
        while pads().is_empty() && found.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(100));
        }
        let ids: Vec<u64> = pads().iter().map(|&(id, _)| id).collect();
        eprintln!("PlayStation pads: {ids:?}");
        for &id in &ids {
            rumble(id, crate::Feedback::current().motors(0xFFFF, 0x8000));
        }
        std::thread::sleep(Duration::from_secs(1));
        for &id in &ids {
            rumble(id, crate::feedback::Motors::default());
        }
        let seconds = std::env::var("LARP_PAD_SECONDS")
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(20);
        let end = Instant::now() + Duration::from_secs(seconds);
        let mut last = Vec::new();
        while Instant::now() < end {
            let now = pads();
            if now != last {
                for (id, pad) in &now {
                    eprintln!(
                        "pad {id}: buttons {:#06x} lt {:.2} rt {:.2} left ({:.2}, {:.2}) right ({:.2}, {:.2})",
                        pad.buttons,
                        pad.left_trigger,
                        pad.right_trigger,
                        pad.left_x,
                        pad.left_y,
                        pad.right_x,
                        pad.right_y
                    );
                }
                last = now;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}
