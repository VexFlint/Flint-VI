// VODKA Continued, 2026-12-29. Adapt skuzadev's cinematic bars option (a5c12d3a), found by DriveLab.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/a5c12d3ab287b388d100e38276e28a1835031144
//! The title draws these bars during cutscenes and the idle camera, independently of the window's aspect ratio.
//! DriveLab (codefloe.com/eswrg1243124srg/DriveLab, MIT, src/helpers/test_letterbox_code.py) found the height calculation.
use larp_loader::DetourError;

const LETTERBOX_SITE: usize = 0x191_4942;
const HEIGHT: &[u8; 4] = &[0xC5, 0xE8, 0x59, 0xC0];
const ZERO_HEIGHT: &[u8; 4] = &[0xC5, 0xE8, 0x57, 0xC2];
/// The bytes before, at and after the letterbox height instruction on game build 1.0.2.1.
const LETTERBOX_GUARDS: [(usize, &[u8]); 3] = [
    (0x191_4932, &[0xC5, 0xFB, 0x10, 0x15, 0x92, 0xCD, 0xFA, 0x07]),
    (LETTERBOX_SITE, HEIGHT),
    (0x191_4946, &[0xC5, 0xF8, 0x13, 0x05, 0x8A, 0xCD, 0xFA, 0x07]),
];

/// # Safety
/// The verified title is mapped at base and no title thread is running yet.
pub(super) unsafe fn install(hash: &str, base: usize, image_size: usize) -> Result<(), String> {
    apply(
        super::variable("LARP_NO_LETTERBOX").as_deref(),
        hash,
        image_size,
        |rva, bytes| {
            // SAFETY: apply checked the build and bounds of each code range before reading it.
            unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) == bytes }
        },
        |rva, old, new| {
            // SAFETY: the same length and guarded instruction as in Normal, before the title starts.
            unsafe { larp_loader::patch(base + rva, old, new) }
        },
    )
}

fn apply(
    setting: Option<&str>,
    hash: &str,
    image_size: usize,
    matches: impl Fn(usize, &[u8]) -> bool,
    patch: impl FnOnce(usize, &[u8], &[u8]) -> Result<(), DetourError>,
) -> Result<(), String> {
    if setting.map(str::trim) != Some("1") {
        return Ok(());
    }
    if hash != crate::title::BUILD || larp_game::identify(hash).is_none() || LETTERBOX_GUARDS.iter().any(|(rva, bytes)| rva + bytes.len() > image_size) {
        tracing::warn!("cinematic bars unchanged for an unrecognized or truncated image");
        return Ok(());
    }
    for (rva, bytes) in LETTERBOX_GUARDS {
        if !matches(rva, bytes) {
            tracing::warn!("cinematic bars unchanged because the code differs at title+{rva:#x}");
            return Ok(());
        }
    }
    // Recheck the complete instruction, including the unchanged prefix, at the write.
    match patch(LETTERBOX_SITE, HEIGHT, ZERO_HEIGHT) {
        Ok(()) => tracing::info!("cinematic bars removed at startup"),
        Err(e @ DetourError::Stuck(_)) => return Err(format!("could not restore the cinematic bar calculation: {e}")),
        Err(e) => tracing::warn!("cinematic bars unchanged: {e}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::title::BUILD;

    /// A stand-in image covering the guarded range, filled with the expected bytes.
    fn image() -> (usize, Vec<u8>) {
        let start = LETTERBOX_GUARDS.iter().map(|g| g.0).min().unwrap();
        let end = LETTERBOX_GUARDS.iter().map(|(rva, b)| rva + b.len()).max().unwrap();
        let mut code = vec![0xCC; end - start];
        for (rva, bytes) in LETTERBOX_GUARDS {
            code[rva - start..rva - start + bytes.len()].copy_from_slice(bytes);
        }
        (start, code)
    }

    #[test]
    fn disabled_unknown_and_truncated_images_are_never_read() {
        let (start, code) = image();
        let end = start + code.len();
        let skip = |setting: Option<&str>, hash: &str, size| {
            apply(setting, hash, size, |_, _| panic!("read"), |_, _, _| panic!("write")).unwrap();
        };
        for setting in [None, Some("0"), Some("true"), Some("on"), Some("invalid")] {
            skip(setting, BUILD, end);
        }
        skip(Some("1"), &BUILD[..63], end);
        skip(Some("1"), BUILD, end - 1);
    }

    #[test]
    fn only_the_height_changes_and_an_existing_change_is_left_alone() {
        let (start, code) = image();
        let mut after = code.clone();
        let end = start + code.len();
        apply(
            Some(" 1 "),
            BUILD,
            end,
            |rva, bytes| &code[rva - start..rva - start + bytes.len()] == bytes,
            |rva, old, new| {
                assert_eq!(rva, LETTERBOX_SITE);
                assert_eq!(old, &[0xC5, 0xE8, 0x59, 0xC0]);
                assert_eq!(new, &[0xC5, 0xE8, 0x57, 0xC2]);
                after[rva - start..rva - start + old.len()].copy_from_slice(new);
                Ok(())
            },
        ).unwrap();
        assert_ne!(after, code);
        apply(Some("1"), BUILD, end, |rva, bytes| &after[rva - start..rva - start + bytes.len()] == bytes, |_, _, _| panic!("second write")).unwrap();
    }

    #[test]
    fn any_changed_guard_byte_prevents_the_write() {
        let (start, clean) = image();
        for (rva, bytes) in LETTERBOX_GUARDS {
            for i in 0..bytes.len() {
                let mut code = clean.clone();
                code[rva - start + i] ^= 0xff;
                apply(
                    Some("1"),
                    BUILD,
                    start + code.len(),
                    |r, b| &code[r - start..r - start + b.len()] == b,
                    |_, _, _| panic!("changed guard at {rva:#x}"),
                ).unwrap();
            }
        }
    }

    #[test]
    fn a_failed_rollback_stops_startup() {
        let (start, code) = image();
        let failure = |error| apply(Some("1"), BUILD, start + code.len(), |_, _| true, |_, _, _| Err(error));
        assert!(failure(DetourError::OtherCode(0)).is_ok());
        assert!(failure(DetourError::Protect(0)).is_ok());
        assert!(failure(DetourError::Finish(0)).is_ok());
        assert!(failure(DetourError::Stuck(0)).is_err());
    }
}
