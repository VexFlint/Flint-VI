// VODKA Continued, 2026-12-27. Reuse skuzadev's controller speaker path (de3a1dfa, d958b287, 6dd7de21, a0bcfc07).
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/de3a1dfa6d1deb649a5637aabf7b395628b3e4c7
// Share the patch rollback and instruction cache checks as well as the
// speaker jump. A failed rollback is fatal during title initialization.
#[path = "../../../../crates/larp-loader/src/detour.rs"]
mod checked;
pub use checked::*;

#[cfg(test)]
mod jump_tests {
    use super::*;

    #[test]
    fn a_branch_keeps_its_condition_and_rejects_a_stale_or_unrelated_site() {
        let original = [0x0f, 0x85, 1, 0, 0, 0];
        let mut image = [0x90; 16];
        image[..6].copy_from_slice(&original);
        let site = image.as_mut_ptr() as usize;
        // SAFETY: a private synthetic buffer with complete instruction bytes.
        // No code in this test is executed.
        unsafe {
            assert!(matches!(jump_site(site, &[0x90; 6], site + 11), Err(DetourError::OtherCode(_))));
            assert_eq!(&image[..6], &original);
            jump_site(site, &original, site + 11).unwrap();
            assert_eq!(&image[..6], &[0x0f, 0x85, 5, 0, 0, 0]);
            assert!(matches!(jump_site(site, &original, site + 9), Err(DetourError::OtherCode(_))));
            assert_eq!(&image[..6], &[0x0f, 0x85, 5, 0, 0, 0]);
            assert_eq!(image[6], 0x90);
        }
    }
}
