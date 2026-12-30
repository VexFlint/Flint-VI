// VODKA Continued, 2026-12-28. Adapt Sinkleberg's Native resolution support from #446.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/2b9d225b324ad83f509d78e513712018cde08bbd
//! The block of memory the engine cuts its back buffers from.
//!
//! It asks for one block, as large as a number it has for each kind of console says, cuts every back buffer out of it, and stops the program unless
//! less than 2 MiB are left. So the number must fit the output of this run: two pictures of that size, and two for the interface, which has a plane
//! of its own of 3840x2160 (none if the output has that size itself). A settled ultrawide target can scale the interface and removes the leftover check.
use larp_game::settings::ui_plane;

/// A picture is kept in squares of so many pixels a side, 64 KiB each.
const SQUARE: u32 = 128;
const SQUARE_BYTES: u64 = 64 << 10;
/// What is left must be less than this.
const STEP: u64 = 2 << 20;

fn bytes(width: u32, height: u32, ui: Option<(u32, u32)>) -> Option<u32> {
    if width == 0 || height == 0 {
        return None;
    }
    let picture = |(w, h): (u32, u32)| u64::from(w.div_ceil(SQUARE)) * u64::from(h.div_ceil(SQUARE)) * SQUARE_BYTES;
    let interface = match ui {
        // A custom HUD scale can require a larger plane than the preset.
        Some(size) => picture(size).max(picture((3840, 2160))),
        None if (width, height) == (3840, 2160) => 0,
        None => picture(ui_plane(width, height)),
    };
    u32::try_from((2 * (picture((width, height)) + interface)).next_multiple_of(STEP)).ok()
}

/// Makes the block fit an output of this size.
///
/// # Safety
/// The program of this build is mapped at `base` and has not made its back buffers yet. (That happens once, after its first settings.)
pub unsafe fn fit(base: usize, width: u32, height: u32) -> Result<(), String> {
    let sites = super::known(super::places()?.capacities.as_ref(), "the back buffers' block")?.backbuffer_budget;
    let ui = crate::ultrawide::ultrawide_target().filter(|t| t.output == (width, height)).map(|t| t.ui);
    let bytes = bytes(width, height, ui).ok_or_else(|| format!("no back buffers for an output of {width}x{height}"))?;
    for (rva, opcode, stock) in sites {
        let code = |n: u32| {
            let mut code = [opcode; 5];
            code[1..].copy_from_slice(&n.to_le_bytes());
            code
        };
        // SAFETY: by contract: only making the back buffers runs this code.
        unsafe { super::change(base, rva, &code(stock), &code(bytes), "the back buffers' block") }?;
    }
    if let Some(ui) = ui {
        crate::ultrawide::approve_ui_plane(ui);
    }
    tracing::info!("the engine: {} MiB for the back buffers of an output of {width}x{height}", bytes >> 20);
    Ok(())
}

#[cfg(test)]
mod tests {
    fn bytes(w: u32, h: u32) -> Option<u32> {
        super::bytes(w, h, None)
    }

    #[test]
    fn custom_hud_and_stock_planes_both_fit() {
        assert!(super::bytes(3440, 1440, Some((6450, 2700))) > bytes(3440, 1440));
        assert!(super::bytes(3840, 2160, Some((3840, 2160))) > bytes(3840, 2160));
        assert_eq!(super::bytes(1920, 1080, Some((1920, 1080))), bytes(1920, 1080));
    }

    #[test]
    fn the_block_fits_each_output() {
        // The engine's own two numbers: two pictures of 3840x2160 on one console, two of 1920x1080 and the interface's on the other.
        assert_eq!((bytes(3840, 2160), bytes(1920, 1080)), (Some(0x0400_0000), Some(0x0520_0000)));
        assert_eq!([(2560, 1440), (1664, 936), (1280, 720)].map(|(w, h)| bytes(w, h)), [Some(0x05E0_0000), Some(0x04E0_0000), Some(0x0480_0000)]);
        // Outputs of another shape have a larger plane for the interface.
        assert_eq!([(2560, 1600), (1920, 1200), (3840, 2400)].map(|(w, h)| bytes(w, h)), [Some(0x0680_0000), Some(0x05A0_0000), Some(0x0920_0000)]);
        assert_eq!((bytes(0, 1440), bytes(2560, 0)), (None, None));
    }
}
