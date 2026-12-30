// VODKA Continued, 2026-12-27. Port twinsticks' DualSense controls via skuzadev (9cc2bd79).
// SPDX-License-Identifier: GPL-3.0-or-later
// https://git.vodka.build/skuza/vodka/pulls/19
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/9cc2bd7907dc447c11ef1d5971b7ea66d53504de
//! What the title's memory says of the player, for the controllers' own
//! threads. It is read on the title's thread, with its poll of the pads, and
//! only what an option in use asks for; the pads' threads read what was
//! published last, and nothing once it is old (the title stopped polling).

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use larp_game::normal::ControllerOption;

use super::{dualsense, playstation, vehicle};
use crate::vehicle::{Character, TriggerPlace};

/// What was read of the player; the default is what not knowing means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Seat {
    /// The player plays: no menu, no cutscene.
    pub gameplay: bool,
    pub place: TriggerPlace,
    pub character: Option<Character>,
    pub stars: Option<u8>,
}

impl Default for Seat {
    fn default() -> Self {
        Seat { gameplay: false, place: TriggerPlace::Unsure, character: None, stars: None }
    }
}

/// How long a reading counts.
const FRESH_MS: u64 = 500;
/// The time's place, above the values.
const TIME: u32 = 16;

/// [`pack`]ed, all of it in one store; 0 before the first.
static PUBLISHED: AtomicU64 = AtomicU64::new(0);

fn pack(seat: Seat, ms: u64) -> u64 {
    let place = match seat.place {
        TriggerPlace::Unsure => 0,
        TriggerPlace::OnFoot => 1,
        TriggerPlace::Driving => 2,
    };
    let character = match seat.character {
        None => 0,
        Some(Character::Jason) => 1,
        Some(Character::Lucia) => 2,
    };
    let stars = seat.stars.map_or(0, |stars| u64::from(stars.min(14)) + 1);
    (ms << TIME) | u64::from(seat.gameplay) | (place << 1) | (character << 3) | (stars << 5)
}

fn unpack(packed: u64, ms: u64) -> Seat {
    if packed == 0 || ms.saturating_sub(packed >> TIME) > FRESH_MS {
        return Seat::default();
    }
    Seat {
        gameplay: packed & 1 != 0,
        place: match (packed >> 1) & 3 {
            1 => TriggerPlace::OnFoot,
            2 => TriggerPlace::Driving,
            _ => TriggerPlace::Unsure,
        },
        character: match (packed >> 3) & 3 {
            1 => Some(Character::Jason),
            2 => Some(Character::Lucia),
            _ => None,
        },
        stars: ((packed >> 5) & 0xf).checked_sub(1).map(|stars| stars as u8),
    }
}

/// Milliseconds since the first call, from 1.
fn ms() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_millis() as u64 + 1
}

/// The player as last read.
pub(super) fn now() -> Seat {
    unpack(PUBLISHED.load(Ordering::Acquire), ms())
}

/// Reads what the options in use need and publishes it: with every poll of the
/// title's. `gameplay` is asked for at most once.
pub(super) fn sample(gameplay: impl FnOnce() -> bool) {
    if !playstation::connected() {
        return;
    }
    let any = |list: &[ControllerOption]| list.iter().any(|&option| dualsense::chosen(option).is_some());
    use ControllerOption::*;
    let stiff = dualsense::chosen(AlwaysOnStiffness).is_some_and(|level| level >= 0.5);
    // Read only on the input thread, also when the mouse hooks are off.
    let base = crate::HOST.get().map_or(0, |host| host.image.base());
    let seat = Seat {
        gameplay: stiff && gameplay(),
        place: if any(&[AimTrigger, ShootTrigger, BrakeTrigger, GasTrigger]) {
            // SAFETY: the Native host retains the checked 1.0.2.1 image.
            unsafe { vehicle::trigger_place(base) }
        } else {
            TriggerPlace::Unsure
        },
        // SAFETY: same checked image as above. Both readers allow a missing host.
        character: any(&[JasonLightBar, LuciaLightBar]).then(|| unsafe { vehicle::character(base) }).flatten(),
        // SAFETY: same checked image as above.
        stars: (dualsense::chosen(WantedStars) == Some(1.0)).then(|| unsafe { vehicle::wanted_stars(base) }).flatten(),
    };
    PUBLISHED.store(pack(seat, ms()), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reading_comes_back_and_an_old_one_says_nothing() {
        for gameplay in [false, true] {
            for place in [TriggerPlace::Unsure, TriggerPlace::OnFoot, TriggerPlace::Driving] {
                for character in [None, Some(Character::Jason), Some(Character::Lucia)] {
                    for stars in [None, Some(0), Some(3), Some(6)] {
                        let seat = Seat { gameplay, place, character, stars };
                        let packed = pack(seat, 1000);
                        assert_eq!(unpack(packed, 1000), seat);
                        assert_eq!(unpack(packed, 1000 + FRESH_MS), seat);
                        assert_eq!(unpack(packed, 1001 + FRESH_MS), Seat::default());
                    }
                }
            }
        }
        assert_eq!(unpack(0, 1), Seat::default());
    }
}
