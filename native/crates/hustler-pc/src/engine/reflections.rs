// VODKA Continued, 2026-12-28. Wire Beer raw reflection startup and fallback (skuzadev, ba99c9c4).
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Adapted from gi_ultra.rs (GPL-3.0-or-later). Range repair by aqu1nex
//! (VODKA #533), Nerr/larp-nerr f73e22b and sov87's larp-rt-ultra.
//! Half-grid switches found by Beer, via larp-more-better and @freyandere
//! (VODKA #5090). Only the reset thread changes them after installation.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use windows::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const TABLE: usize = 0x06b4_d760;
const ROW: usize = 0x100;
const SIZE: usize = ROW * 4;
const RANGES: [usize; 3] = [0x80, 0x90, 0xa0];
const SHIPPED: [[f32; 4]; 4] = [[0.5, 1.0, 0.5, 0.5], [0.75, 1.0, 0.75, 0.75], [0.0, 0.25, 0.0, 0.0], [1.0; 4]];

/// Validate all twelve entries before changing the prepared copy. Use the
/// console's Medium ranges without touching Ultra's resolution or ray count.
fn repair(table: &mut [u8]) -> bool {
    if table.len() != SIZE {
        return false;
    }
    for (row, expected) in SHIPPED.iter().enumerate() {
        for range in RANGES {
            for (word, value) in expected.iter().enumerate() {
                let at = row * ROW + range + word * 4;
                if table[at..at + 4] != value.to_le_bytes() {
                    return false;
                }
            }
        }
    }
    for range in RANGES {
        let start = ROW + range;
        table.copy_within(start..start + 16, 3 * ROW + range);
    }
    true
}

/// A level's three switches for the half grid, one for each kind of surface.
const HALF_GRID: usize = 0x20;
const HALF: [u8; 12] = [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0];
const FULL: [u8; 12] = [0; 12];

/// The places in `table` to write [`FULL`] over [`HALF`]: every level below Ultra. None if a
/// level is not as shipped.
fn half_grids(table: &[u8]) -> Option<[usize; 3]> {
    let at = |row: usize| row * ROW + HALF_GRID;
    let is = |row: usize, grid: [u8; 12]| table.get(at(row)..at(row) + grid.len()) == Some(&grid[..]);
    ((0..3).all(|row| is(row, HALF)) && is(3, FULL)).then_some([at(0), at(1), at(2)])
}

static TABLE_AT: OnceLock<usize> = OnceLock::new();
static PENDING: AtomicBool = AtomicBool::new(false);

struct Detail {
    wanted: bool,
    applied: bool,
}

static DETAIL: Mutex<Detail> = Mutex::new(Detail {
    wanted: false,
    applied: false,
});

pub(crate) fn choose(full: bool) {
    let mut detail = DETAIL.lock().unwrap_or_else(PoisonError::into_inner);
    detail.wanted = full;
    PENDING.store(!crate::settings::raw_armed() && full != detail.applied, Relaxed);
}

pub(crate) fn pending() -> bool {
    PENDING.load(Relaxed)
}

// Older prepared images already have Medium's three ranges in Ultra.
// Accept only a complete repair and still check the other nine entries.
fn prepare(table: &mut [u8; SIZE]) -> bool {
    if half_grids(table).is_none() {
        return false;
    }
    if repair(table) {
        return true;
    }
    // Reconstruct the shipped Ultra row in a scratch copy. Repair checks
    // all lower levels, then equality proves every Ultra range was repaired.
    let mut copy = *table;
    for range in RANGES {
        let at = 3 * ROW + range;
        for word in copy[at..at + 16].chunks_exact_mut(4) {
            word.copy_from_slice(&1.0f32.to_le_bytes());
        }
    }
    repair(&mut copy) && copy == *table
}

/// # Safety
/// See super::install.
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    if crate::title::BUILD != BUILD {
        return Err("reflections: unsupported build".into());
    }
    let start = base + TABLE;
    // SAFETY: this build's table, before any thread of the title runs.
    let old = unsafe { crate::title::get::<[u8; SIZE]>(start) };
    let mut new = old;
    if !prepare(&mut new) {
        return Err("reflections: unrecognized quality table".into());
    }
    let mut detail = DETAIL.lock().unwrap_or_else(PoisonError::into_inner);
    let full = detail.wanted;
    if full {
        for at in half_grids(&new).unwrap() {
            new[at..at + FULL.len()].copy_from_slice(&FULL);
        }
    }
    // SAFETY: as above. Compare the entire original before writing any change.
    unsafe { super::change(base, TABLE, &old, &new, "reflection quality")? };
    TABLE_AT.set(start).map_err(|_| "reflections: already installed")?;
    detail.applied = full;
    PENDING.store(false, Relaxed);
    Ok(())
}

/// # Safety
/// The mapped table at start is idle until the reset reads it.
unsafe fn switch(start: usize, full: bool) -> Result<(), String> {
    let (from, to) = if full { (HALF, FULL) } else { (FULL, HALF) };
    let offsets = [0, ROW, 2 * ROW].map(|row| row + HALF_GRID);
    for at in offsets.into_iter().chain([3 * ROW + HALF_GRID]) {
        // SAFETY: the four grid entries in the installed table.
        let grid = unsafe { crate::title::get::<[u8; 12]>(start + at) };
        let expected = if at < 3 * ROW { from } else { FULL };
        if grid != expected {
            return Err("reflections: unexpected grid".into());
        }
    }
    // All three grids lie on one data page. Acquire write access once,
    // before touching any row, and leave the intervening data alone.
    const _: () = assert!(TABLE % 4096 + SIZE <= 4096);
    let mut before = PAGE_PROTECTION_FLAGS::default();
    // SAFETY: the installed table is idle through the reset callback.
    unsafe {
        VirtualProtect(start as *const _, SIZE, PAGE_READWRITE, &mut before).map_err(|e| format!("reflection grid: {e}"))?;
        for at in offsets {
            crate::title::put(start + at, to);
        }
        if let Err(e) = VirtualProtect(start as *const _, SIZE, before, &mut before) {
            tracing::error!("reflections: restoring page protection failed: {e}");
        }
    }
    Ok(())
}

/// Bind the raw filter switches to the grid mode actually installed by
/// full_reflections. The independent Ultra range repair stays in place.
/// The grid remains full for this run even after filters return to stock.
pub(crate) fn arm_raw(
    install: impl FnOnce(bool) -> Result<Result<(), &'static str>, String>,
) -> Result<Result<(), &'static str>, String> {
    if TABLE_AT.get().is_none() {
        return Ok(Err("site_mismatch"));
    }
    let mut detail = DETAIL.lock().unwrap_or_else(PoisonError::into_inner);
    let result = install(detail.applied)?;
    if result.is_ok() {
        detail.applied = true;
        PENDING.store(false, Relaxed);
    }
    Ok(result)
}

/// The first reset callback after committing settings, before rebuilding pictures.
pub(crate) fn reset() {
    if crate::settings::raw_armed() {
        crate::settings::raw_frame_reset();
        return;
    }
    let Some(&start) = TABLE_AT.get() else { return };
    let mut detail = DETAIL.lock().unwrap_or_else(PoisonError::into_inner);
    if detail.wanted != detail.applied {
        // SAFETY: the title owns this reset, and the installed table lives for the process.
        match unsafe { switch(start, detail.wanted) } {
            Ok(()) => detail.applied = detail.wanted,
            Err(e) => tracing::warn!("{e}; reflection detail unchanged"),
        }
    }
    // A rejected change must not trigger a reset loop. A later choice can retry.
    PENDING.store(false, Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_detail_changes_only_the_half_grids_below_ultra() {
        let mut table = fixture();
        assert_eq!(half_grids(&table), None, "not as shipped");
        for row in 0..4 {
            let at = row * ROW + HALF_GRID;
            table[at..at + 12].copy_from_slice(if row < 3 { &HALF } else { &FULL });
        }
        assert_eq!(half_grids(&table), Some([0x20, 0x120, 0x220]));
        assert_eq!(half_grids(&table[..SIZE - ROW]), None);
        for row in 0..4 {
            let mut other = table;
            other[row * ROW + HALF_GRID + 4] ^= 1;
            assert_eq!(half_grids(&other), None, "level {row}");
        }
        // The ranges repaired above are elsewhere, in either order.
        assert!(repair(&mut table));
        assert_eq!(half_grids(&table), Some([0x20, 0x120, 0x220]));
    }

    fn fixture() -> [u8; SIZE] {
        let mut table = [0xa5; SIZE];
        for (row, values) in SHIPPED.iter().enumerate() {
            for range in RANGES {
                for (word, value) in values.iter().enumerate() {
                    let at = row * ROW + range + word * 4;
                    table[at..at + 4].copy_from_slice(&value.to_le_bytes());
                }
            }
        }
        table
    }

    #[test]
    fn only_the_three_empty_ultra_ranges_change() {
        let mut table = fixture();
        let old = table;
        assert!(repair(&mut table));
        for offset in 0..SIZE {
            let expected = if (0x380..0x3b0).contains(&offset) {
                old[offset - 2 * ROW]
            } else {
                old[offset]
            };
            assert_eq!(table[offset], expected);
        }
        for range in RANGES {
            let at = 3 * ROW + range;
            let read = |i: usize| f32::from_le_bytes(table[i..i + 4].try_into().unwrap());
            assert_eq!((read(at + 4) - read(at)).recip(), 4.0);
        }
        let repaired = table;
        assert!(!repair(&mut table));
        assert_eq!(table, repaired);
    }

    #[test]
    fn unexpected_or_truncated_tables_remain_intact() {
        let mut table = fixture();
        assert!(!repair(&mut table[..SIZE - 1]));
        assert_eq!(table, fixture());
        for row in 0..4 {
            for range in RANGES {
                let mut table = fixture();
                table[row * ROW + range + 15] ^= 0x80;
                let before = table;
                assert!(!repair(&mut table));
                assert_eq!(table, before);
            }
        }
    }

    fn shipped() -> [u8; SIZE] {
        let mut table = fixture();
        for row in 0..4 {
            let at = row * ROW + HALF_GRID;
            table[at..at + 12].copy_from_slice(if row < 3 { &HALF } else { &FULL });
        }
        table
    }

    #[test]
    fn installation_rejects_mixed_or_corrupted_tables() {
        for at in [0x20, 0x180, 0x290, 0x320, 0x3a0] {
            let mut table = shipped();
            table[at] ^= 1;
            let before = table;
            assert!(!prepare(&mut table));
            assert_eq!(table, before);
        }
        let mut mixed = shipped();
        mixed.copy_within(0x180..0x190, 0x380);
        assert!(!prepare(&mut mixed));
    }

    #[test]
    fn grids_round_trip_and_reject_damage_before_writing() {
        let mut table = shipped();
        assert!(prepare(&mut table));
        let off = table;
        assert!(prepare(&mut table));
        assert_eq!(table, off);
        for full in [true, false, true] {
            // SAFETY: private writable fixture.
            unsafe { switch(table.as_mut_ptr() as usize, full) }.unwrap();
            let mut expected = off;
            if full {
                for at in [0x20, 0x120, 0x220] {
                    expected[at..at + 12].fill(0);
                }
            }
            assert_eq!(table, expected);
        }
        for row in 0..4 {
            let mut damaged = table;
            damaged[row * ROW + HALF_GRID + 8] = 7;
            let before = damaged;
            // SAFETY: private writable fixture.
            assert!(unsafe { switch(damaged.as_mut_ptr() as usize, false) }.is_err());
            assert_eq!(damaged, before);
        }
    }

    #[test]
    fn original_image_when_available() {
        assert_eq!(crate::title::BUILD, BUILD);
        let Some(dir) = std::env::var_os("LARP_GAME_DIR") else { return };
        let path = std::path::PathBuf::from(dir).join(crate::title::PROGRAM);
        let data = std::fs::read(path).unwrap();
        assert_eq!(blake3::hash(&data).to_hex().as_str(), BUILD);
        let image = larp_pe::ImageInfo::parse(&data).unwrap();
        let at = image.rva_to_file_offset(TABLE as u32).unwrap() as usize;
        let mut table: [u8; SIZE] = data[at..at + SIZE].try_into().unwrap();
        assert_eq!(half_grids(&table), Some([0x20, 0x120, 0x220]));
        assert!(repair(&mut table));
    }
}
