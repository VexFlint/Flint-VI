// VODKA Continued, 2026-12-29. Aintor's phone photo correction (RDNA #118) via skuzadev (0baee1c6).
//! The export and JPEG readers initialize a fresh layout instead of using the
//! item's own layout. Point both pitch pairs at the rows placed by Calls::place.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use larp_game::hooks::CallSite;
use larp_loader::DetourError;

use super::{ALIGNMENT, at, blocks_of_four, get, put};

#[path = "../../../../../../crates/larp-gpu/src/copyback/pitch.rs"]
mod pitch;

type Original = extern "system" fn(usize, usize) -> usize;
static ORIGINAL: OnceLock<Original> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);

/// # Safety
/// All three readers pass a writable LinearLayout and the descriptor at +8 of a
/// readback item they hold through the last pixel read. The original accepts both.
pub(super) unsafe fn init(layout: usize, desc: usize, original: impl FnOnce(usize, usize) -> usize, enabled: bool) -> usize {
    let result = original(layout, desc);
    let Some(item) = desc.checked_sub(at::LOOKS) else {
        return result;
    };
    if !enabled || item == 0 || layout == 0 || layout.checked_add(0x23).is_none() || item.checked_add(at::PITCH + 3).is_none() {
        return result;
    }
    // SAFETY: item and layout are live for this call. No pixel address is dereferenced.
    unsafe {
        let own = get::<usize>(item + at::OWN);
        let rows = get::<usize>(item + at::ROWS);
        let stride = get::<u32>(item + at::PITCH);
        let height = u32::from(get::<u16>(item + at::HEIGHT));
        let width = get::<u16>(item + at::WIDTH);
        let row = get::<u32>(layout + 0x18);
        if own == 0
            || own.checked_next_multiple_of(ALIGNMENT) != Some(rows)
            || width == 0
            || row == 0
            || !stride.is_multiple_of(256)
            || get::<u8>(item + at::DIMENSION) == 3
            || blocks_of_four(get(item + at::FORMAT))
        {
            return result;
        }
        if let Some((row, slice)) = pitch::linear_layout_pitches(row, get(layout + 0x20), stride, height)
            && rows.checked_add(slice as usize).is_some()
        {
            for off in [0x08, 0x18] {
                put(layout + off, row);
                put(layout + off + 4, slice);
            }
        }
    }
    result
}

extern "system" fn reader(layout: usize, desc: usize) -> usize {
    let original = ORIGINAL.get().expect("photo reader installed before its initializer");
    // SAFETY: only the three calls with this exact signature enter here.
    unsafe { init(layout, desc, |a, b| original(a, b), ENABLED.load(Ordering::Acquire)) }
}

fn readers(
    sites: &[CallSite; 3],
    matches: impl Fn(&CallSite) -> bool,
    mut place: impl FnMut(&CallSite) -> Result<(), DetourError>,
) -> Result<bool, String> {
    if !sites.iter().all(matches) {
        tracing::warn!("photo layout calls differ, keeping the original reader");
        return Ok(false);
    }
    for site in sites {
        match place(site) {
            Ok(()) => {}
            Err(e @ (DetourError::NoRoom(_) | DetourError::Reach(_) | DetourError::Protect(_) | DetourError::Finish(_))) => {
                tracing::warn!("photo pitch correction unavailable: {e}");
                return Ok(false);
            }
            Err(e) => return Err(format!("photo reader installation: {e}")),
        }
    }
    Ok(true)
}

/// # Safety
/// The verified game image is mapped at base and no title code has started.
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    let Some(copy) = crate::engine::places()?.copy_back else {
        return Ok(());
    };
    // SAFETY: original initializer for these sites in this exact image.
    let original = unsafe { std::mem::transmute::<usize, Original>(base + copy.calls.linear_layout_init) };
    ORIGINAL.set(original).map_err(|_| "photo reader already installed")?;
    let ready = readers(
        &copy.linear_layout_inits,
        // SAFETY: five-byte calls in the verified image, before startup.
        |site| unsafe { get::<[u8; 5]>(base + site.rva) == site.bytes },
        // SAFETY: same signature and image. Partially installed readers only forward.
        |site| unsafe { larp_loader::call_site(base + site.rva, &site.bytes, reader as *const () as usize) },
    )?;
    ENABLED.store(ready, Ordering::Release);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_three_verified_readers_must_be_ready() {
        let sites = [0, 1, 2].map(|rva| CallSite { rva, bytes: [0; 5] });
        for bad in 0..3 {
            assert!(!readers(&sites, |s| s.rva != bad, |_| panic!()).unwrap());
            let mut n = 0;
            assert!(
                !readers(
                    &sites,
                    |_| true,
                    |s| {
                        n += 1;
                        if s.rva == bad { Err(DetourError::Finish(bad)) } else { Ok(()) }
                    }
                )
                .unwrap()
            );
            assert_eq!(n, bad + 1);
        }
        assert!(readers(&sites, |_| true, |_| Ok(())).unwrap());
        assert!(readers(&sites, |_| true, |_| Err(DetourError::Stuck(2))).is_err());
    }

    #[test]
    fn only_live_matching_padded_rows_change_the_two_pitch_pairs() {
        for (enabled, own, rows, pitch, height, format, adjust) in [
            (true, 512, 512, 3584, 536, 28, true),
            (true, 528, 1024, 3584, 536, 28, true),
            (false, 512, 512, 3584, 536, 28, false),
            (true, 0, 512, 3584, 536, 28, false),
            (true, 528, 512, 3584, 536, 28, false),
            (true, 512, 512, 3584, 535, 28, false),
            (true, 512, 512, 3584, 536, 71, false),
            (true, 512, 512, 3585, 536, 28, false),
            (true, 512, 512, 3328, 536, 28, false),
            (true, 512, 512, 1u32 << 31, 536, 28, false),
            (true, usize::MAX, 512, 3584, 536, 28, false),
        ] {
            let mut item = [0usize; 12];
            let i = item.as_mut_ptr() as usize;
            // SAFETY: fields fit in this fixture. The synthetic row pointers are never dereferenced.
            unsafe {
                put(i + at::WIDTH, 864u16);
                put(i + at::HEIGHT, height as u16);
                put(i + at::FORMAT, format as u8);
                put(i + at::DIMENSION, 2u8);
                put(i + at::OWN, own);
                put(i + at::ROWS, rows as usize);
                put(i + at::PITCH, pitch);
            }
            let before = item;
            let mut fields = [0xA5A5_A5A5u32; 12];
            let mut expected = fields;
            expected[6] = 3456;
            expected[8] = 536;
            let mut calls = 0;
            // SAFETY: both fixtures cover the complete accessed range.
            let result = unsafe {
                init(
                    fields.as_mut_ptr() as usize,
                    i + 8,
                    |a, b| {
                        calls += 1;
                        assert_eq!(b, i + 8);
                        put(a + 0x18, 3456u32);
                        put(a + 0x20, 536u32);
                        99
                    },
                    enabled,
                )
            };
            if adjust {
                expected[2..4].copy_from_slice(&[3584, 1_921_024]);
                expected[6..8].copy_from_slice(&[3584, 1_921_024]);
            }
            assert_eq!((result, calls, fields, item), (99, 1, expected, before));
        }
    }

    #[test]
    fn invalid_ranges_only_call_the_original() {
        for (a, b) in [(0, 16), (16, 0), (16, 8), (usize::MAX, 16), (16, usize::MAX)] {
            // SAFETY: the original ignores both pointers. No other access is allowed.
            assert_eq!(unsafe { init(a, b, |x, y| x ^ y, true) }, a ^ b);
        }
    }
}
