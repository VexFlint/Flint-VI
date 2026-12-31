//! A guard for the supported build against a child entity that no longer exists.
//!
//! The title's composite entity (children in an array at `+0x170`, their
//! count at `+0x16c`) passes its state on to each child with a virtual call
//! (`+0xdab0f1: call [rax+0x28]`, `rax = [child]`), and later asks each
//! child what it is (`+0xdab162`, `call [rax+0x90]`). When the child's
//! first eight bytes are zero (the object is gone and its memory has been
//! given back or cleared, which the console, where freed memory keeps its
//! contents, never shows), both read a null vtable and the title faults with
//! `0xc0000005 (read 0x28)`.
//!
//! This skips such a child instead: nothing is called on it and nothing is
//! written to it. `LARP_CHILD_GUARD=0` leaves the title's code as it is.
//!
//! From Suspect (`crashguard.rs`, GPL-3.0-or-later). Flint compares both sites
//! before it writes to either, and runs both stubs in a test.

use crate::title_code::{self, Site};

/// `mov rax, [r15]` / `call [rax+0x28]`, in the loop that passes state on.
const PASS_ON: Site = Site { at: 0xDA_B0EE, bytes: &[0x49, 0x8b, 0x07, 0xff, 0x50, 0x28] };
/// Stand-in: a null vtable skips the child (the return goes on to the loop's
/// test, `+0xdab11f`, past the copy of the state into the child); any other
/// child gets the call as before (a jump, so the callee returns where the
/// call would have).
///
/// ```text
/// mov rax, [r15]; test rax, rax; jz skip
/// jmp [rax+0x28]
/// skip: add qword [rsp], 0x2c; ret
/// ```
const PASS_ON_STUB: [u8; 17] = [
    0x49, 0x8b, 0x07, 0x48, 0x85, 0xc0, 0x74, 0x03, 0xff, 0x60, 0x28, 0x48, 0x83, 0x04, 0x24, 0x2c,
    0xc3,
];

/// `mov edx, 0x1d458290`, the first of the three type questions asked of each
/// child (`+0xdab162` and on).
const ASK: Site = Site { at: 0xDA_B157, bytes: &[0xba, 0x90, 0x82, 0x45, 0x1d] };
/// Stand-in: a null vtable skips the child (the return goes on to
/// `+0xdab196`, the next child).
///
/// ```text
/// cmp qword [rdi], 0; je skip
/// mov edx, 0x1d458290; ret
/// skip: add qword [rsp], 0x3a; ret
/// ```
const ASK_STUB: [u8; 18] = [
    0x48, 0x83, 0x3f, 0x00, 0x74, 0x06, 0xba, 0x90, 0x82, 0x45, 0x1d, 0xc3, 0x48, 0x83, 0x04, 0x24,
    0x3a, 0xc3,
];

/// Compares both sites, and then puts a call of its stub in each.
///
/// # Safety
/// `base` is a mapped image that reaches past both, and no title code runs yet.
unsafe fn place(base: usize) -> Result<(), String> {
    // SAFETY: by the contract.
    unsafe { title_code::compare(base, &[&PASS_ON, &ASK]) }?;
    for (site, stub) in [(&PASS_ON, &PASS_ON_STUB[..]), (&ASK, &ASK_STUB[..])] {
        // SAFETY: whole instructions, compared above. Each works without the other.
        unsafe { crate::call_stub(base + site.at, site.bytes, stub) }
            .map_err(|e| format!("title+{:#x}: {e}", site.at))?;
    }
    Ok(())
}

/// Puts the guard in the image at `base`, if it is the build it was written for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    title_code::guard(
        blake3_hex,
        "LARP_CHILD_GUARD",
        "child entities",
        "a child entity that is gone ends the game",
        // SAFETY: the mapped image of the build, before any title thread runs.
        || unsafe { place(base) },
    );
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::title_code::image::Image;

    /// The title's instructions as a function of the child's address.
    type Run = extern "system" fn(*const usize) -> u32;

    extern "system" fn callee() -> u32 {
        7
    }

    #[test]
    fn a_child_answers_as_before_and_one_that_is_gone_is_skipped() {
        let image = Image::new(&[&PASS_ON, &ASK]);
        // push r15; sub rsp, 20h; mov r15, rcx
        image.write(PASS_ON.at - 9, &[0x41, 0x57, 0x48, 0x83, 0xEC, 0x20, 0x49, 0x89, 0xCF]);
        // The callee's answer; add rsp, 20h; pop r15; ret
        image.write(PASS_ON.at + 6, &[0x48, 0x83, 0xC4, 0x20, 0x41, 0x5F, 0xC3]);
        // Where a skipped child goes on: mov eax, 99, and the same end.
        image.write(0xDA_B11F, &[0xB8, 99, 0, 0, 0, 0x48, 0x83, 0xC4, 0x20, 0x41, 0x5F, 0xC3]);
        // push rdi; sub rsp, 20h; mov rdi, rcx
        image.write(ASK.at - 8, &[0x57, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCF]);
        // mov eax, edx; add rsp, 20h; pop rdi; ret
        image.write(ASK.at + 5, &[0x89, 0xD0, 0x48, 0x83, 0xC4, 0x20, 0x5F, 0xC3]);
        image.write(0xDA_B196, &[0xB8, 99, 0, 0, 0, 0x48, 0x83, 0xC4, 0x20, 0x5F, 0xC3]);
        // SAFETY: the code just written, for this signature.
        let run = |at: usize| unsafe { std::mem::transmute::<usize, Run>(image.base + at) };
        let (pass_on, ask) = (run(PASS_ON.at - 9), run(ASK.at - 8));

        let vtable = [callee as *const () as usize; 8];
        let child = vtable.as_ptr() as usize;
        assert_eq!((pass_on(&child), ask(&child)), (7, 0x1d45_8290), "as the title has it");
        // SAFETY: the code of the test's own image, which nothing runs now.
        unsafe { place(image.base) }.unwrap();
        assert_eq!((pass_on(&child), ask(&child)), (7, 0x1d45_8290), "as before");
        // Before, the first of these read address 28h.
        assert_eq!((pass_on(&0), ask(&0)), (99, 99));
    }

    #[test]
    fn other_code_is_left_as_it_is() {
        let sites = [&PASS_ON, &ASK];
        Image::new(&sites).refuses_other_code(&sites, place);
    }
}
