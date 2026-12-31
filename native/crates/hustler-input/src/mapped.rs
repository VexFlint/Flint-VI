// VODKA Continued, 2026-12-29. Share Normal's SDL gamepad reader, including
// Adam's HID priority (3661ad38), skuzadev's prompts (d05f17a7) and
// Ibn-batutta's independent rumble and stop handling (cc2caf1d, cfd32988).
//! The host side of a frame comes from exactly one reader, selected at startup.

use std::sync::{Arc, OnceLock};

use crate::feedback::Motors;
use crate::joined::MotorTarget;
use crate::pad::*;
use crate::{lock, playstation, xinput as host};

// Packet counts and edge masks are consumed by Normal's polling interface.
#[allow(dead_code)]
#[path = "../../../../crates/larp-hle/src/modules/gameinput/sdl.rs"]
mod sdl;

static SDL: OnceLock<Arc<sdl::Shared>> = OnceLock::new();

fn open<T>(asked: Option<&str>, load: impl FnOnce() -> Result<T, String>) -> Option<T> {
    if !sdl::allowed(asked) {
        return None;
    }
    load().map_err(|why| tracing::warn!("host pads: falling back to XInput: {why}")).ok()
}

/// Asks early whether every USB and Bluetooth device answers, which SDL's start
/// depends on. To be called once the mods are loaded.
pub fn ask_devices_early() {
    if sdl::allowed(std::env::var_os("LARP_SDL").as_deref().map(|v| v.to_string_lossy()).as_deref()) {
        sdl::ask_early();
    }
}

pub(super) fn start() {
    let asked = std::env::var_os("LARP_SDL");
    let asked = asked.as_deref().map(|v| v.to_string_lossy());
    // The engine gives us two body motors. Its adaptive triggers travel
    // through playstation, independently of the host pad's rumble.
    if let Some(reader) = open(asked.as_deref(), || sdl::start(|| {}, None)) {
        reader.select_output(true, playstation::transfer_output);
        let _ = SDL.set(reader);
    } else {
        host::start();
    }
}

pub(super) fn connected() -> (bool, bool) {
    let native = playstation::connected();
    let Some(reader) = SDL.get() else { return (native, host::connected()) };
    let pads = reader.slots();
    let sony = native || pads.iter().flatten().any(|pad| pad.is_playstation);
    let other = pads.iter().flatten().any(|pad| !pad.is_playstation);
    (sony, other)
}

pub(super) fn select_output(hid: bool) {
    if let Some(reader) = SDL.get() {
        reader.select_output(hid, playstation::transfer_output);
    }
}

pub(super) fn stop() {
    if let Some(reader) = SDL.get()
        && !reader.shutdown(std::time::Duration::from_millis(250))
    {
        tracing::warn!("SDL did not acknowledge the motor stop before shutdown");
    }
}

pub(super) fn rumble(slot: usize, id: u32, motors: Motors) {
    if let Some(reader) = SDL.get() {
        reader.request(slot, id, motors);
    }
}

/// SDL can reuse a slot between two frames. Keep its instance id and
/// controller family from the same snapshot as the buttons.
#[derive(Clone, Copy, Default)]
pub(super) struct Devices {
    slots: Option<[Option<(u32, bool)>; PADS]>,
}

pub(super) fn read(pads: &mut [Option<PadState>; PADS]) -> Devices {
    match SDL.get() {
        Some(shared) => from_slots(&shared.slots(), pads),
        None => {
            host::read(pads);
            Devices::default()
        }
    }
}

fn from_slots(slots: &[Option<sdl::Snapshot>; PADS], pads: &mut [Option<PadState>; PADS]) -> Devices {
    *pads = slots.map(|pad| pad.map(|p| p.state));
    Devices { slots: Some(slots.map(|pad| pad.map(|p| (p.id, p.is_playstation)))) }
}

impl Devices {
    pub(super) fn id(&self, slot: usize) -> Option<u32> {
        self.slots.as_ref()?.get(slot)?.map(|(id, _)| id)
    }

    pub(super) fn has_sony(&self) -> bool {
        self.slots.as_ref().is_some_and(|s| s.iter().flatten().any(|&(_, sony)| sony))
    }

    pub(super) fn sample_hid(&self, mode: playstation::Mode) -> bool {
        use playstation::Mode;
        match mode {
            Mode::Off => false,
            Mode::Native => true,
            Mode::Auto | Mode::Both => !self.has_sony(),
        }
    }

    pub(super) fn activity(&self, pads: &[Option<PadState>; PADS]) -> Option<LastInput> {
        let mut active = None;
        for (slot, pad) in pads.iter().enumerate() {
            if pad.is_some_and(|p| p.pressed()) {
                if self.slots.as_ref().and_then(|s| s[slot]).is_some_and(|(_, sony)| sony) {
                    return Some(LastInput::PlayStationPad);
                }
                active = Some(LastInput::Pad);
            }
        }
        active
    }

    pub(super) fn bind(&self, targets: &mut Vec<MotorTarget>) {
        let Some(slots) = &self.slots else { return };
        targets.retain_mut(|target| {
            if let MotorTarget::Host(slot) = *target {
                let Some((id, _)) = slots[slot] else { return false };
                *target = MotorTarget::Sdl(slot, id);
            }
            true
        });
    }

    #[cfg(test)]
    pub(super) fn fake(slot: usize, id: u32, sony: bool) -> Self {
        let mut slots = [None; PADS];
        slots[slot] = Some((id, sony));
        Self { slots: Some(slots) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disabled_reader_never_loads_and_startup_failure_allows_xinput() {
        for off in ["off", "FALSE", "0", " no "] {
            assert_eq!(open::<()>(Some(off), || panic!("SDL disabled")), None);
        }
        assert_eq!(open(None, || Ok(7)), Some(7));
        assert_eq!(open::<()>(Some("1"), || Err("missing runtime".into())), None);
    }

    #[test]
    fn mapped_pads_keep_their_family_buttons_and_motor_address() {
        let reader = sdl::Shared::default();
        let state = PadState { buttons: VIEW, ..PadState::REST };
        let first = sdl::Snapshot { id: 12, state, down: 0x20, changes: 1, is_playstation: true };
        let mut pads = [None; PADS];
        reader.slots()[1] = Some(first);
        let devices = from_slots(&reader.slots(), &mut pads);
        assert_eq!(pads[1], Some(state));
        assert_eq!(devices.activity(&pads), Some(LastInput::PlayStationPad));
        assert_eq!(reader.prompt_pad(), Some(LastInput::PlayStationPad));
        reader.slots()[1] = Some(sdl::Snapshot { id: 34, is_playstation: false, ..first });
        let mut targets = vec![MotorTarget::Host(0), MotorTarget::Host(1)];
        devices.bind(&mut targets);
        assert_eq!(targets, [MotorTarget::Sdl(1, 12)]);
        let old = Some((12, crate::Feedback::FIRST.motors(123, 456)));
        assert_eq!(sdl::request_for(34, old), None);
        let next = from_slots(&reader.slots(), &mut pads);
        assert_eq!(next.activity(&pads), Some(LastInput::Pad));
        assert!(next.sample_hid(playstation::Mode::Auto));
        reader.slots()[1] = None;
        from_slots(&reader.slots(), &mut pads);
        assert_eq!(pads, [None; PADS]);
    }
}
