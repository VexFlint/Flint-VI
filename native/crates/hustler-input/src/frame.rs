// VODKA Continued, 2026-12-29. Match skuzadev's physical key prompt selection (27988e9d).
// VODKA Continued, 2026-12-29. Adapt keyboard map handoff by skuzadev and zDiazG (a2442c89, eddcb41a).
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-27. Match Normal's shared View binding and split click (8cb94504, 9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' touchpad controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Adapt 60un's controller response via skuzadev (75aada96).
// VODKA Continued, 2026-12-27. Adapt Ibn-batutta's right-stick handoff from Normal (d136bc78).
// VODKA Continued, 2026-12-27. Port dsh38 and skuzadev's optional pilot controls (9aee8837, ec6b44f7).
// VODKA Continued, 2026-12-27. Adapt ash's keyboard gas ramp via skuzadev (bcf39640).
// VODKA Continued, 2026-12-27. Port the desktop controller-only switch (main 91e3fde5).
//! One frame's input, read as the frame begins.
//!
//! Pads, keys and mouse are read at one moment, on the thread that makes the frame, when the engine asks for the first of them
//! ([`crate::engine`]). Everything it asks afterwards is answered from that, so a press reaches the game in the very frame that reads it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::joined::{AutoHid, MotorTarget, joined_input, select_host_pads};
use crate::keys::{self, Kept, Keys};
use crate::native_actions::{self, StickContext};
use crate::pad::{LastInput, PADS, PadState, fallback, merged, note_input};
use crate::script::Scripted;
use crate::{aircraft, mouselook, vehicle, menumouse, mapped, mnk, playstation, rumble};

/// The game's window is in front. Until a frame has looked it counts as if it were.
static FOCUSED: AtomicBool = AtomicBool::new(true);
/// ... and nothing of ours has the input.
static THE_GAMES: AtomicBool = AtomicBool::new(false);
/// When the player last did something in the game's window: milliseconds by [`clock`] and one (0: nothing yet).
static TOUCHED: AtomicU64 = AtomicU64::new(0);

/// What the engine is told in this frame.
#[derive(Clone, Copy)]
pub(crate) struct Shown {
    pub(crate) pad: PadState,
    /// The buttons of the pad's last state that was another one than this.
    pub(crate) before: u32,
}

static SHOWN: Mutex<Shown> = Mutex::new(Shown { pad: PadState::REST, before: 0 });
/// What all pads together read, also while something of ours has the input.
static PADS_NOW: Mutex<(PadState, bool)> = Mutex::new((PadState::REST, false));
/// The input thread has the title's current seat. The renderer reads this
/// snapshot without following live title pointers.
static IN_VEHICLE: AtomicBool = AtomicBool::new(false);

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn focused() -> bool {
    FOCUSED.load(Relaxed)
}

/// Whether this frame's input is the game's: its window is in front, and nothing of ours has the input.
pub(crate) fn is_the_games() -> bool {
    THE_GAMES.load(Relaxed)
}

fn clock() -> u64 {
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    BEGAN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// The player did something just now; it counts if the game's window is in front, for the game or for a panel of ours.
pub(crate) fn touched() {
    if focused() {
        TOUCHED.store(clock() + 1, Relaxed);
    }
}

pub(crate) fn untouched_for() -> Option<Duration> {
    let at = TOUCHED.load(Relaxed);
    (at != 0).then(|| Duration::from_millis((clock() + 1).saturating_sub(at)))
}

pub(crate) fn shown() -> Shown {
    *lock(&SHOWN)
}

pub(crate) fn pads_now() -> PadState {
    lock(&PADS_NOW).0
}

pub(crate) fn focused_pad() -> Option<PadState> {
    let (pad, focused) = *lock(&PADS_NOW);
    focused.then_some(pad)
}

pub(super) fn in_vehicle() -> bool {
    IN_VEHICLE.load(Relaxed)
}

pub(super) fn suspend_warp() {
    if crate::warp_callbacks().is_some() {
        IN_VEHICLE.store(false, Relaxed);
        mouselook::suspend_warp();
    }
}

impl Shown {
    fn next(&mut self, pad: PadState) {
        if pad != self.pad {
            *self = Self { pad, before: self.pad.buttons };
        }
    }
}

// Match Normal's View + Menu chord (readmet3xt-lab/Beer-by-Foxhound
// 58ac30e). Test each routed physical pad before merging or remapping it.
#[derive(Default)]
struct MenuChord {
    held: bool,
    unfocused: bool,
}

impl MenuChord {
    const BUTTONS: u32 = crate::pad::VIEW | crate::pad::MENU;

    fn press(&mut self, focused: bool, pads: impl Iterator<Item = u32>) -> bool {
        if !focused {
            self.unfocused = true;
            return false;
        }
        let mut any = false;
        let mut both = false;
        for buttons in pads {
            any |= buttons & Self::BUTTONS != 0;
            both |= buttons & Self::BUTTONS == Self::BUTTONS;
        }
        let toggle = both && !self.held && !self.unfocused;
        // Neither half of the closing shortcut should reach gameplay.
        self.held = both || (any && self.held);
        self.unfocused = false;
        toggle
    }
}

#[test]
fn menu_chord_uses_one_pad_and_requires_release_after_closing_or_focus_loss() {
    use crate::pad::{VIEW, MENU};
    let mut keys = MenuChord::default();
    let chord = VIEW | MENU;
    assert!(!keys.press(true, [VIEW, MENU].into_iter()));
    assert!(keys.press(true, [0, chord].into_iter()));
    assert!(!keys.press(true, [chord].into_iter()));
    assert!(!keys.press(true, [MENU].into_iter()));
    assert!(keys.held);
    assert!(!keys.press(true, [chord].into_iter()));
    assert!(!keys.press(true, [0].into_iter()));
    assert!(keys.press(true, [chord].into_iter()));
    assert!(!keys.press(false, std::iter::empty()));
    assert!(!keys.press(true, [chord].into_iter()));
    assert!(!keys.press(true, [0].into_iter()));
    assert!(!keys.held);
    assert!(!keys.press(false, std::iter::empty()));
    assert!(!keys.press(true, [chord].into_iter()));
}

/// What is kept from one frame to the next.
struct Reader {
    chord: MenuChord,
    /// The PlayStation pads' waits are counted from here.
    began: Instant,
    script: Option<Scripted>,
    auto: AutoHid,
    /// States and instance ids from one host poll.
    pads: [Option<PadState>; PADS],
    devices: mapped::Devices,
    hid_owner: bool,
    /// Host buttons after device selection, before combining the controllers.
    host_buttons: [u32; PADS],
    remaps: crate::remap::Routing,
    aircraft: aircraft::Routing,
    /// What the PlayStation pads read, by their numbers.
    reports: Vec<(u64, PadState)>,
    /// The pads whose motors turn.
    motors: Vec<MotorTarget>,
    /// A pad was used: from then on a keyboard without bindings is a keyboard, and no stand-in for a pad.
    pad_used: bool,
    key_directions: u32,
    prompt_keys: Keys,
    buttons: Kept,
    keys: Kept,
    /// Something of ours had the input in the frame before.
    out: bool,
    /// The next frame shows every press since this one, not only the last.
    every_press: bool,
}

/// What all pads together read, and which kind of them the player is using.
struct Pads {
    all: PadState,
    /// The scripted first slot, if still selected after device routing.
    scripted: Option<PadState>,
    mode: playstation::Mode,
    used: Option<LastInput>,
}

impl Reader {
    fn new(script: Option<Scripted>) -> Self {
        Self {
            chord: MenuChord::default(),
            began: Instant::now(),
            script,
            auto: AutoHid::default(),
            pads: [None; PADS],
            devices: mapped::Devices::default(),
            hid_owner: true,
            host_buttons: [0; PADS],
            remaps: crate::remap::Routing::default(),
            aircraft: aircraft::Routing::default(),
            reports: Vec::new(),
            motors: Vec::new(),
            pad_used: false,
            key_directions: 0,
            prompt_keys: Keys::default(),
            buttons: Kept::default(),
            keys: Kept::default(),
            out: false,
            every_press: false,
        }
    }

    fn set_devices(&mut self, devices: mapped::Devices) {
        for slot in 0..PADS {
            if self.devices.id(slot) != devices.id(slot) {
                self.auto.forget_host(slot);
                self.aircraft.forget_host(slot);
                self.remaps.forget_host(slot);
            }
        }
        self.devices = devices;
    }

    /// Combine host pads with any PlayStation pads not already read through SDL.
    fn pads(
        &mut self,
        mode: playstation::Mode,
        focused: bool,
        now: u64,
        read: impl FnOnce(&mut Vec<(u64, PadState)>, &mut crate::touchpad::Poll),
    ) -> Pads {
        let devices = self.devices;
        self.auto.sample(mode, &self.pads, now, &mut self.reports, |reports, touch| {
            if devices.sample_hid(mode) {
                read(reports, touch);
            }
        });
        // Losing focus clears the input, not the physical reader's ownership.
        self.hid_owner = !devices.has_sony() || (mode == playstation::Mode::Native && !self.reports.is_empty());
        let mut pads = self.pads;
        if focused {
            self.auto.motor_targets(mode, &pads, &self.reports, &mut self.motors);
            devices.bind(&mut self.motors);
        } else {
            // Everything is let go, and no motor turns, until the player is back.
            pads.fill(None);
            self.reports.clear();
            self.motors.clear();
        }
        let active = devices.activity(&pads);
        // The script plays on the first pad, for runs nobody plays: without the focus too, and it is no player's hand.
        if let Some(script) = &self.script {
            pads[0] = Some(script.over(pads[0].unwrap_or_default()));
        }
        // (One that nobody holds reads its rest and adds nothing.)
        let hid = self.reports.iter().map(|&(_, pad)| pad).reduce(|all, pad| merged(&[Some(all), Some(pad)]));
        let used = select_host_pads(mode, &mut pads, active, hid);
        self.host_buttons = pads.map(|pad| pad.map_or(0, |p| p.buttons));
        Pads { all: joined_input(mode, &pads, hid), scripted: self.script.as_ref().and(pads[0]), mode, used }
    }

    /// The game's part of what the pads read, nothing while something of ours has the input (`out`).
    fn game_pad(&mut self, out: bool, all: PadState) -> PadState {
        let buttons = self.buttons.pass_buttons(out, all.buttons);
        if out { PadState::REST } else { PadState { buttons, ..all } }
    }
}

static READER: Mutex<Option<Reader>> = Mutex::new(None);

/// The script to play, if there is one. Before the first frame.
pub(crate) fn begin(script: Option<Scripted>) {
    aircraft::publish(0);
    *lock(&READER) = Some(Reader::new(script));
}

/// Reads everything for the frame that begins. The answer is the keyboard's keys.
pub(crate) fn next() -> Keys {
    let window = keys::window().filter(|&hwnd| mouselook::title_window(hwnd));
    let focused = window.is_some();
    let (out, (made, world)) = (crate::held_out(), crate::progress());
    FOCUSED.store(focused, Relaxed);
    THE_GAMES.store(focused && !out, Relaxed);
    crate::touchpad::frame(focused, out);
    crate::seat::sample(|| focused && !out && world && mouselook::pad_gameplay());
    if !focused || out {
        suspend_warp();
    }

    let mut reader = lock(&READER);
    let reader = reader.get_or_insert_with(|| Reader::new(None));
    if let Some(script) = &mut reader.script {
        script.advance(Instant::now(), made, world);
    }
    let devices = mapped::read(&mut reader.pads);
    reader.set_devices(devices);
    let now = reader.began.elapsed().as_micros() as u64;
    let pads = reader.pads(playstation::mode(), focused, now, playstation::pads_into);
    let native = pads.mode == playstation::Mode::Native && !reader.reports.is_empty();
    playstation::select_reader(reader.hid_owner);
    let hosts = reader.pads.iter().flatten().filter(|_| !native).map(|p| p.buttons);
    let hid = reader.reports.iter().map(|(_, p)| p.buttons);
    let pressed = reader.chord.press(focused, hosts.chain(hid));
    if pressed && let Some(host) = crate::HOST.get() {
        (host.toggle_menu)();
    }
    let out = out || pressed;
    if pressed {
        THE_GAMES.store(false, Relaxed);
        suspend_warp();
    }
    playstation::select_output(pads.mode, &reader.motors);
    rumble::route(&reader.motors);
    for_game(reader, window, out, pads)
}

fn for_game(reader: &mut Reader, window: Option<windows_sys::Win32::Foundation::HWND>, out: bool, Pads { all, scripted, mode, used }: Pads) -> Keys {
    *lock(&PADS_NOW) = (all, window.is_some());
    if let Some(input) = used
        && !out
    {
        note_input(input);
        menumouse::on_pad_activity();
        reader.pad_used = true;
    }
    let mut pad = reader.game_pad(out, all);
    if reader.chord.held {
        pad.buttons &= !MenuChord::BUTTONS;
        reader.host_buttons.iter_mut().for_each(|buttons| *buttons &= !MenuChord::BUTTONS);
    }
    // Selection and F10 see the original readings. Route the physical
    // devices individually before flight actions and keyboard emulation.
    if out || reader.remaps.active() {
        let masked = all.buttons & !pad.buttons;
        let mut hosts = reader.pads;
        let native = mode == playstation::Mode::Native && !reader.reports.is_empty();
        if window.is_none() || native {
            hosts.fill(None);
        }
        reader.remaps.route(&mut hosts, &mut reader.reports, masked, out);
        if !out {
            reader.host_buttons = hosts.map(|p| p.map_or(0, |v| v.buttons));
            if let Some(script) = &reader.script && !native {
                let mut state = script.over(hosts[0].unwrap_or_default());
                state.buttons = hosts[0].map_or(0, |p| p.buttons) | (state.buttons & !masked);
                hosts[0] = Some(state);
            }
            let hid = reader.reports.iter().map(|&(_, p)| p).reduce(|a, b| merged(&[Some(a), Some(b)]));
            pad = joined_input(mode, &hosts, hid);
        }
    }
    // F10, activity and mouse handoff all see full travel. Shape only the
    // selected physical axes, before any keyboard or mouse axes replace them.
    let physical = window.and(reader.pads[0]);
    let shaped = |pad| crate::sticks::shaped(pad, physical, scripted, crate::mouselook::pad_gameplay);

    if window.is_some() && !out && let Some(warp) = crate::warp_callbacks() {
        let base = crate::HOST.get().map_or(0, |host| host.image.base());
        let locked = !crate::progress().1 || mouselook::warp_camera_unavailable(base);
        let seat = if locked {
            vehicle::Seat::None
        } else {
            vehicle::controller_seat()
        };
        let locked = locked || native_actions::right_stick_context(|| seat) == StickContext::Minigame;
        IN_VEHICLE.store(seat != vehicle::Seat::None, Relaxed);
        mouselook::publish_warp_pad(warp, locked, pad);
    }
    // Disabling custom bindings alone still exposes raw keys and the fixed pad mapping.
    if mnk::controller_only() {
        reader.aircraft.reset();
        aircraft::publish(0);
        if used.is_some() {
            touched();
        }
        lock(&SHOWN).next(shaped(pad));
        return Keys::default();
    }

    let down = if window.is_some() { keys::down() } else { Keys::default() };
    // (Fingers only: the script's presses are not in `used`, and those a scene makes come as messages of the window's.)
    if used.is_some() || !down.is_empty() {
        touched();
    }
    let passed = reader.keys.pass(out, down);
    if out || reader.out {
        // What was pressed for something of ours, the key that closed it among them.
        keys::forget_all();
    }
    reader.out = out;
    let held = keys::frame(passed, if reader.every_press { keys::ALL } else { keys::LAST });
    let typed = mnk::sample(
        window.filter(|_| !out), keys::was_unfocused(), held, passed.buttons(), pad.right_stick_active(),
    );
    finish_frame(reader, pad, held, typed, shaped)
}

fn finish_frame(
    reader: &mut Reader,
    mut pad: PadState,
    held: Keys,
    typed: Option<mnk::Sample>,
    shaped: impl FnOnce(PadState) -> PadState,
) -> Keys {
    reader.every_press = typed.as_ref().is_some_and(|typed| typed.retain_taps);
    let keyboard = held.without(keys::MOUSE);
    let typed = typed.unwrap_or_else(|| mnk::Sample {
        pad: if reader.pad_used { PadState::REST } else { fallback(keyboard) },
        ..Default::default()
    });
    menumouse::on_keys(typed.pad, &mut reader.key_directions);
    // A virtual stick can hold a mouse angle indefinitely. Only a new
    // physical press counts here. Raw motion has its own prompt threshold.
    // Button messages already exclude clicks that just brought us to the front.
    let pressed = keyboard.without(reader.prompt_keys);
    reader.prompt_keys = keyboard;
    if !pad.pressed() && pressed.iter().any(|vk| {
        !matches!(vk, 0x2C | 0x5B..=0x5D | 0xA4..=0xB7 | 0xC3..=0xDA | 0xE5 | 0xE7 | 0xFF)
    }) {
        note_input(LastInput::KeyboardMouse);
    }
    // The script is already mixed into host slot zero. Never reinterpret a
    // scripted press as a physical one. Route before adding keyboard input.
    let wheel = typed.aircraft_wheel.filter(|_| reader.script.is_none());
    let fire_ready = wheel.is_some() && crate::native_actions::aircraft_fire_ready();
    let actions = reader.aircraft.route(&mut pad, &reader.host_buttons, &reader.reports, wheel, fire_ready);
    aircraft::publish(actions);
    lock(&SHOWN).next(typed.merge(shaped(pad)));
    keyboard
}

/// The frame could not be read: nothing is pressed in it.
pub(crate) fn nothing() -> Keys {
    aircraft::publish(0);
    if let Some(reader) = lock(&READER).as_mut() {
        reader.aircraft.reset();
    }
    THE_GAMES.store(false, Relaxed);
    crate::touchpad::frame(false, false);
    suspend_warp();
    lock(&SHOWN).next(PadState::REST);
    Keys::default()
}

#[cfg(test)]
pub(crate) fn show(pad: PadState) {
    lock(&SHOWN).next(pad);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::{A, B, X};
    use crate::playstation::Mode;

    const PRESSED: PadState = PadState { buttons: A, left_trigger: 0.5, left_x: -0.75, ..PadState::REST };

    fn frame(reader: &mut Reader, focused: bool, now: u64, reports: &[(u64, PadState)]) -> PadState {
        reader.pads(Mode::Auto, focused, now, |out, _| out.extend_from_slice(reports)).all
    }

    #[test]
    fn sdl_replacement_does_not_inherit_a_held_aircraft_wheel() {
        let mut reader = Reader::new(None);
        let mut read = |id, open| {
            reader.set_devices(mapped::Devices::fake(0, id, false));
            reader.pads[0] = Some(PadState { buttons: X, ..PadState::REST });
            let mut pad = frame(&mut reader, true, 0, &[]);
            reader.aircraft.route(&mut pad, &reader.host_buttons, &[], Some(open), false);
            pad.buttons
        };
        assert_eq!(read(7, false), crate::pad::LEFT_SHOULDER);
        assert_eq!(read(7, true), crate::pad::LEFT_SHOULDER);
        assert_eq!(read(8, true), X);
    }

    #[test]
    fn sdl_sony_reads_once_and_native_only_takes_over_while_reporting() {
        for mode in [Mode::Auto, Mode::Both, Mode::Off, Mode::Native] {
            let mut reader = Reader::new(None);
            reader.set_devices(mapped::Devices::fake(1, 17, true));
            reader.pads[1] = Some(PRESSED);
            let mut reads = 0;
            for (tick, hid) in [None, Some(PadState::REST), Some(PadState { buttons: B, ..PadState::REST }), None].into_iter().enumerate() {
                let got = reader.pads(mode, true, tick as u64 * 20_000, |reports, _| {
                    reads += 1;
                    reports.extend(hid.map(|pad| (7, pad)));
                });
                let native = mode == Mode::Native && hid.is_some();
                let expected = if native { hid.unwrap() } else { PRESSED };
                assert_eq!(got.all, expected);
                assert_eq!(got.used, expected.pressed().then_some(LastInput::PlayStationPad));
                let target = if native { MotorTarget::Hid(7) } else { MotorTarget::Sdl(1, 17) };
                assert_eq!(reader.motors, [target]);
            }
            assert_eq!(reads, if mode == Mode::Native { 4 } else { 0 });
            let lost = reader.pads(mode, false, 90_000, |reports, _| reports.push((7, PRESSED)));
            assert_eq!(reader.hid_owner, mode == Mode::Native);
            assert_eq!((lost.all, lost.used), (PadState::REST, None));
            assert!(reader.motors.is_empty());
            reader.set_devices(mapped::Devices::fake(1, 99, false));
            let back = reader.pads(mode, true, 100_000, |_, _| {});
            assert_eq!((back.all, back.used), (PRESSED, Some(LastInput::Pad)));
            assert_eq!(reader.motors, [MotorTarget::Sdl(1, 99)]);
        }
    }

    #[test]
    fn polled_activation_click_leaves_prompts_on_the_pad_until_the_next_click() {
        use crate::pad::last_input;
        use windows_sys::Win32::UI::WindowsAndMessaging as wm;
        let test = concat!(module_path!(), "::polled_activation_click_leaves_prompts_on_the_pad_until_the_next_click");
        let Some(ini) = mnk::tests::alone_with_bindings(test, false) else { return };
        std::fs::write(ini, "MoveUp = W\n").unwrap();
        assert!(mnk::enabled());
        let mut reader = Reader::new(None);
        let message = |kind, data| mnk::window_message(std::ptr::null_mut(), kind, 0, data);
        note_input(LastInput::Pad);
        message(wm::WM_MOUSEACTIVATE, ((wm::WM_LBUTTONDOWN as isize) << 16) | wm::HTCLIENT as isize);
        message(wm::WM_LBUTTONDOWN, 0);
        for _ in 0..2 {
            let held = [1].into_iter().collect();
            assert!(finish_frame(&mut reader, PadState::REST, held, None, |pad| pad).is_empty());
            assert_eq!(last_input(), Some(LastInput::Pad));
        }
        message(wm::WM_LBUTTONUP, 0);
        assert_eq!(last_input(), Some(LastInput::Pad));
        message(wm::WM_LBUTTONDOWN, 0);
        assert_eq!(last_input(), Some(LastInput::KeyboardMouse));
    }

    #[test]
    fn virtual_stick_keeps_its_angle_without_claiming_the_keyboard_prompts() {
        use crate::pad::last_input;
        let test = concat!(module_path!(), "::virtual_stick_keeps_its_angle_without_claiming_the_keyboard_prompts");
        if !crate::alone(test, &[]) {
            return;
        }
        let mut reader = Reader::new(None);
        let angle = 200.0 * 0.045 * 0.06;
        let mut sample = |keys: Keys| {
            let typed = mnk::Sample {
                pad: PadState { right_x: angle, ..PadState::REST },
                ..Default::default()
            };
            finish_frame(&mut reader, PadState::REST, keys, Some(typed), |pad| pad);
            assert_eq!(shown().pad.right_x, angle);
            last_input()
        };
        note_input(LastInput::Pad);
        assert_eq!(sample(Keys::default()), Some(LastInput::Pad));
        assert_eq!(sample([0xA4].into_iter().collect()), Some(LastInput::Pad));
        let key = [b'W'].into_iter().collect();
        assert_eq!(sample(key), Some(LastInput::KeyboardMouse));
        note_input(LastInput::PlayStationPad);
        assert_eq!(sample(key), Some(LastInput::PlayStationPad));
        assert_eq!(sample(Keys::default()), Some(LastInput::PlayStationPad));
        assert_eq!(sample(key), Some(LastInput::KeyboardMouse));
    }

    #[test]
    fn controller_only_never_emulates_a_pad_or_types_into_the_game() {
        let test = concat!(module_path!(), "::controller_only_never_emulates_a_pad_or_types_into_the_game");
        if !crate::alone(test, &[("VODKA_NATIVE_CONTROLLER_ONLY", &"1"), ("LARP_MNK", &"0")]) {
            return;
        }
        assert!(!mnk::enabled());
        assert!(mnk::aim_settings().is_none());
        let mut reader = Reader::new(None);
        let mut read = |out, all, used| {
            keys::press(b'W');
            assert!(for_game(&mut reader, None, out, Pads { all, scripted: None, mode: Mode::Auto, used }).is_empty());
            shown().pad
        };
        assert_eq!(read(false, PadState::REST, None), PadState::REST);
        assert_eq!(crate::pad::last_input(), None);
        assert_eq!(read(false, PRESSED, Some(LastInput::PlayStationPad)), PRESSED);
        assert_eq!(read(true, PRESSED, None), PadState::REST);
        assert_eq!(pads_now(), PRESSED);
        assert_eq!(read(false, PadState::REST, None), PadState::REST);
        assert_eq!(crate::pad::last_input(), Some(LastInput::PlayStationPad));
    }

    #[test]
    fn a_touch_counts_when_the_window_is_in_front() {
        FOCUSED.store(false, Relaxed);
        assert_eq!(crate::haptics::focused_stream(Some(42)), None);
        touched();
        assert_eq!(untouched_for(), None, "in another window");
        FOCUSED.store(true, Relaxed);
        assert_eq!(crate::haptics::focused_stream(Some(42)), Some(42));
        assert_eq!(crate::haptics::focused_stream(None), None);
        assert_eq!(untouched_for(), None, "the window in front is no touch");
        touched();
        let at_once = untouched_for().expect("a touch");
        std::thread::sleep(Duration::from_millis(30));
        FOCUSED.store(false, Relaxed);
        touched();
        let later = untouched_for().expect("a touch");
        FOCUSED.store(true, Relaxed);
        assert!(at_once < Duration::from_secs(5) && later >= at_once + Duration::from_millis(25), "{at_once:?}, {later:?}");
    }

    #[test]
    fn a_pad_is_read_in_its_frame() {
        let mut reader = Reader::new(None);
        assert_eq!(frame(&mut reader, true, 0, &[]), PadState::REST);
        assert!(reader.motors.is_empty());
        reader.pads[2] = Some(PRESSED);
        assert_eq!(frame(&mut reader, true, 16_667, &[]), PRESSED);
        assert_eq!(reader.motors, [MotorTarget::Host(2)]);
    }

    #[test]
    fn a_pad_leaves_and_comes_back_in_another_place() {
        let mut reader = Reader::new(None);
        reader.pads[0] = Some(PRESSED);
        assert_eq!(frame(&mut reader, true, 0, &[]), PRESSED);
        reader.pads[0] = None;
        assert_eq!(frame(&mut reader, true, 16_667, &[]), PadState::REST);
        assert!(reader.motors.is_empty());
        reader.pads[3] = Some(PRESSED);
        assert_eq!(frame(&mut reader, true, 33_333, &[]), PRESSED);
        assert_eq!(reader.motors, [MotorTarget::Host(3)]);
        // A PlayStation pad comes back with a new number.
        reader.pads[3] = None;
        for (id, begins) in [(7, 1_000_000), (9, 2_000_000)] {
            assert_eq!(frame(&mut reader, true, begins, &[(id, PRESSED)]).buttons, A, "at once: no other pad could be the same finger's");
            assert_eq!(reader.motors, [MotorTarget::Hid(id)]);
            assert_eq!(frame(&mut reader, true, begins + 16_667, &[]), PadState::REST);
        }
    }

    #[test]
    fn every_playstation_pad_plays_and_the_one_in_the_hand_shakes() {
        for mode in [Mode::Auto, Mode::Native, Mode::Both] {
            let mut reader = Reader::new(None);
            let mut frame = |now, first, second| {
                let pads = reader.pads(mode, true, now, |out, _| out.extend([(1, first), (2, second)]));
                (pads.all, pads.used, reader.motors.clone())
            };
            // The first lies on its charging cable.
            let (all, used, motors) = frame(0, PadState::REST, PRESSED);
            assert_eq!((all, used), (PRESSED, Some(LastInput::PlayStationPad)), "{mode:?}");
            if mode == Mode::Auto {
                assert_eq!(motors, [MotorTarget::Hid(2)]);
                assert_eq!(frame(16_667, PadState::REST, PadState::REST).2, [MotorTarget::Hid(2)], "it was the last");
                assert_eq!(frame(33_333, PRESSED, PadState::REST).2, [MotorTarget::Hid(1)]);
            }
            let (all, ..) = frame(50_000, PadState { buttons: X, left_x: 0.3, ..PadState::REST }, PRESSED);
            assert_eq!(all, PadState { buttons: A | X, ..PRESSED }, "both at once: every button, and the stick that is further out");
        }
    }

    #[test]
    fn without_the_focus_everything_is_let_go_and_no_motor_turns() {
        for mode in [Mode::Auto, Mode::Native, Mode::Both, Mode::Off] {
            let mut reader = Reader::new(None);
            let frame = |reader: &mut Reader, focused, now| {
                let pads = reader.pads(mode, focused, now, |out, _| out.push((1, PadState { buttons: X, ..PadState::REST })));
                (pads.all, pads.used)
            };
            reader.pads[1] = Some(PRESSED);
            frame(&mut reader, true, 0);
            let (there, _) = frame(&mut reader, true, 50_000);
            assert_ne!(there, PadState::REST);
            assert!(!reader.motors.is_empty());
            assert_eq!(frame(&mut reader, false, 66_667), (PadState::REST, None));
            assert!(reader.motors.is_empty(), "{mode:?}");
            assert_eq!(frame(&mut reader, true, 83_333).0, there);
            assert!(!reader.motors.is_empty());
        }
    }

    #[test]
    fn a_panel_of_ours_has_the_pad_and_the_button_that_closed_it() {
        let mut reader = Reader::new(None);
        let stick = PadState { left_x: 0.5, ..PadState::REST };
        let with = |buttons| PadState { buttons, ..stick };
        assert_eq!(reader.game_pad(false, with(A)), with(A));
        assert_eq!(reader.game_pad(true, with(A)), PadState::REST);
        // B closes the panel, and stays down for a while.
        assert_eq!(reader.game_pad(false, with(A | B)), with(A));
        assert_eq!(reader.game_pad(false, with(B)), stick);
        assert_eq!(reader.game_pad(false, stick), stick);
        assert_eq!(reader.game_pad(false, with(B)), with(B));
    }

    #[test]
    fn pilot_actions_use_selected_pads_and_respect_f10_release() {
        use crate::pad::{LEFT_SHOULDER, RIGHT_SHOULDER};

        let mut reader = Reader::new(None);
        reader.pads[0] = Some(PadState { buttons: LEFT_SHOULDER, ..PadState::REST });
        let mut poll = |mode, focused, out, buttons| {
            let pads = reader.pads(mode, focused, 0, |reports, _| {
                reports.push((9, PadState { buttons, ..PadState::REST }));
            });
            let mut pad = reader.game_pad(out, pads.all);
            let actions = reader.aircraft.route(&mut pad, &reader.host_buttons, &reader.reports,
                (focused && !out).then_some(false), true);
            (pads.all.buttons, pad.buttons, actions)
        };
        assert_eq!(poll(Mode::Native, true, false, A), (A, A, A));
        let both = LEFT_SHOULDER | RIGHT_SHOULDER;
        assert_eq!(poll(Mode::Both, true, false, RIGHT_SHOULDER), (both, 0, both));
        assert_eq!(poll(Mode::Both, true, true, X), (LEFT_SHOULDER | X, 0, 0));
        assert_eq!(poll(Mode::Both, true, false, X), (LEFT_SHOULDER | X, 0, LEFT_SHOULDER));
        assert_eq!(poll(Mode::Both, false, false, X), (0, 0, 0));
        assert_eq!(poll(Mode::Both, true, false, X), (LEFT_SHOULDER | X, LEFT_SHOULDER, LEFT_SHOULDER));
    }

    #[test]
    fn a_script_plays_without_the_focus_and_is_no_players_hand() {
        let mut reader = Reader::new(Some(crate::script::from_text("0s down A")));
        reader.script.as_mut().unwrap().advance(Instant::now(), 1, false);
        for focused in [true, false] {
            let pads = reader.pads(Mode::Auto, focused, 0, |_, _| {});
            assert_eq!((pads.all.buttons, pads.used), (A, None));
        }
        reader.pads[0] = Some(PadState { buttons: X, ..PadState::REST });
        let pads = reader.pads(Mode::Auto, true, 0, |_, _| {});
        assert_eq!((pads.all.buttons, pads.used), (A | X, Some(LastInput::Pad)));
    }

    #[test]
    fn the_state_before_is_the_last_that_was_another() {
        let mut shown = Shown { pad: PadState::REST, before: 0 };
        let with = |buttons, left_x| PadState { buttons, left_x, ..PadState::REST };
        shown.next(with(A, 0.0));
        shown.next(with(A, 0.0));
        assert_eq!((shown.pad.buttons, shown.before), (A, 0));
        shown.next(with(0, 0.0));
        shown.next(with(0, 0.0));
        assert_eq!((shown.pad.buttons, shown.before), (0, A));
        shown.next(with(0, 0.5));
        assert_eq!((shown.pad.buttons, shown.before), (0, 0));
    }

    /// Without the focus, so the keys' part is not in it ([`crate::keys`] measures that), and without PlayStation pads.
    #[test]
    #[ignore = "measures this computer"]
    fn a_whole_frame() {
        if !crate::alone(concat!(module_path!(), "::a_whole_frame"), &[("LARP_DUALSENSE", &"0"), ("LARP_MNK", &"0")]) {
            return;
        }
        begin(None);
        crate::xinput::start();
        rumble::start();
        let mut times: Vec<_> = (0..1000)
            .map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(2));
                let begun = Instant::now();
                std::hint::black_box(next());
                begun.elapsed()
            })
            .collect();
        times.sort();
        println!("a frame: {:?} as a rule, {:?} one in a hundred, at worst {:?}", times[500], times[990], times[999]);
    }
}
