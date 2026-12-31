// VODKA Continued, 2026-12-29. Keep incomplete groups at the original density (skuza-oss, 225e47f8).
//! How many people and cars there are: five functions of the engine's say how full its streets are to be, and each answers with its number times the
//! player's now.
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Release};

use larp_game::hooks::{Function, Hooks, Population};

/// So much more than the engine would have at the most.
const MOST: f32 = 1.5;
const AS_IT_IS: u32 = 1f32.to_bits();

/// Floats: people; the most of them at once, which never becomes more (it has room for just as many); cars.
static PEOPLE: AtomicU32 = AtomicU32::new(AS_IT_IS);
static ROOM: AtomicU32 = AtomicU32::new(AS_IT_IS);
static CARS: AtomicU32 = AtomicU32::new(AS_IT_IS);

fn share(asked: Option<f32>, available: bool) -> f32 {
    asked.filter(|s| available && s.is_finite()).map_or(1.0, |s| s.clamp(0.0, MOST))
}

/// People, as a share of what the engine would have.
pub fn set_people(asked: Option<f32>) {
    let share = share(asked, super::gameplay().crowd);
    PEOPLE.store(share.to_bits(), Release);
    ROOM.store(share.min(1.0).to_bits(), Release);
}

/// Cars, on the road and parked.
pub fn set_cars(asked: Option<f32>) {
    CARS.store(share(asked, super::gameplay().traffic).to_bits(), Release);
}

/// `$ours`: the engine's function (what it is given goes through untouched), and its number times `$by`.
macro_rules! times {
    ($($ours:ident, $engines:ident, $by:ident;)*) => {$(
        static $engines: AtomicUsize = AtomicUsize::new(0);
        #[unsafe(naked)]
        extern "C" fn $ours() {
            core::arch::naked_asm!(
                "pushfq",
                "sub rsp, 0x20",
                "call qword ptr [rip + {engines}]",
                "vmulss xmm0, xmm0, dword ptr [rip + {by}]",
                "add rsp, 0x20",
                "popfq",
                "ret",
                engines = sym $engines,
                by = sym $by,
            )
        }
    )*};
}
times! {
    people_at_once, PEOPLE_AT_ONCE, ROOM;
    people, PEOPLE_THERE, PEOPLE;
    people_busy, PEOPLE_BUSY, PEOPLE;
    cars, CARS_THERE, CARS;
    cars_parked, CARS_PARKED, CARS;
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize, hooks: &'static Hooks) -> Result<(bool, bool), String> {
    groups(hooks.population.as_ref(), |f, ours, engines| {
        // SAFETY: by contract.
        unsafe { super::optional_before(base, f, ours, engines, "how full the streets are") }
    })
}

fn groups(
    population: Option<&Population>,
    mut place: impl FnMut(&Function, usize, &AtomicUsize) -> Result<bool, String>,
) -> Result<(bool, bool), String> {
    let Some(p) = population else { return Ok((false, false)) };
    let mut crowd = true;
    for (f, ours, engines) in [
        (&p.ped_desired_scale, people_at_once as *const () as usize, &PEOPLE_AT_ONCE),
        (&p.ped_density, people as *const () as usize, &PEOPLE_THERE),
        (&p.ped_scenario_density, people_busy as *const () as usize, &PEOPLE_BUSY),
    ] {
        crowd &= place(f, ours, engines)?;
    }
    let mut traffic = true;
    for (f, ours, engines) in [
        (&p.vehicle_density, cars as *const () as usize, &CARS_THERE),
        (&p.vehicle_parked_density, cars_parked as *const () as usize, &CARS_PARKED),
    ] {
        traffic &= place(f, ours, engines)?;
    }
    Ok((crowd, traffic))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_groups_stay_at_stock_independently_for_every_combination() {
        assert_eq!(groups(None, |_, _, _| panic!("no table")), Ok((false, false)));
        let p = super::super::places().unwrap().population.as_ref().unwrap();
        let order = [
            p.ped_desired_scale.rva, p.ped_density.rva, p.ped_scenario_density.rva,
            p.vehicle_density.rva, p.vehicle_parked_density.rva,
        ];
        for mask in 0..32 {
            let mut calls = 0;
            let (crowd, traffic) = groups(Some(p), |f, _, _| {
                assert_eq!(f.rva, order[calls]);
                let active = mask & (1 << calls) != 0;
                calls += 1;
                Ok(active)
            }).unwrap();
            assert_eq!(calls, 5);
            assert_eq!(crowd, mask & 7 == 7);
            assert_eq!(traffic, mask & 24 == 24);
            for value in [0.0, 0.75, 1.5] {
                assert_eq!(share(Some(value), crowd), if crowd { value } else { 1.0 });
                assert_eq!(share(Some(value), traffic), if traffic { value } else { 1.0 });
            }
        }
        let mut calls = 0;
        let failed = groups(Some(p), |_, _, _| {
            calls += 1;
            if calls == 2 { Err("invalid image".into()) } else { Ok(false) }
        });
        assert!(failed.is_err());
        assert_eq!(calls, 2);
    }

    #[test]
    fn the_engines_numbers_are_multiplied() {
        extern "C" fn engines(a: f32, b: u32) -> f32 {
            a * b as f32
        }
        for slot in [&PEOPLE_AT_ONCE, &PEOPLE_THERE, &PEOPLE_BUSY, &CARS_THERE, &CARS_PARKED] {
            slot.store(engines as *const () as usize, Release);
        }
        let all = || {
            [people_at_once, people, people_busy, cars, cars_parked].map(|f: extern "C" fn()| {
                // SAFETY: each passes everything on to the function above.
                unsafe { std::mem::transmute::<extern "C" fn(), extern "C" fn(f32, u32) -> f32>(f)(0.5, 4) }
            })
        };
        assert_eq!(all(), [2.0; 5]);
        set_people(Some(1.25));
        set_cars(Some(0.5));
        assert_eq!(all(), [2.0, 2.5, 2.5, 1.0, 1.0]);
        set_people(Some(9.0));
        set_cars(Some(f32::NAN));
        assert_eq!(all(), [2.0, 3.0, 3.0, 2.0, 2.0]);
        set_people(Some(-1.0));
        set_cars(None);
        assert_eq!(all(), [0.0, 0.0, 0.0, 2.0, 2.0]);
        set_people(None);
        assert_eq!(all(), [2.0; 5]);
    }
}
