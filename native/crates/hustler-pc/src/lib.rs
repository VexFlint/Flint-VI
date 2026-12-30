//! The game on a PC.
//!
//! The game's program was built for a console: its engine speaks to that one's graphics chip, memory, files, sound and system. Here is what stands in
//! the place of all these parts, inside the program: PC code that does what the engine asks for with Windows, Direct3D 12 and nothing else. Nothing is
//! translated on the way, and nothing here knows what the console would have done with an answer.
//!
//! * [`start`]: from Windows' first call into our library to the engine's own entry point.
//! * [`render`]: everything that is drawn (`docs/PC_RENDER.md`).
//! * [`system`]: memory, files, saves, the user, the window, threads, the network (`docs/PC_SYSTEM.md`). Input and sound are crates of their own
//!   (`hustler-input`, `hustler-sound`).
//! * [`engine`]: what is changed in the engine itself: mistakes of its own, sizes, and what the settings ask of it. [`settings`]: the player's file.
//!   [`scale`]: the size it draws in.
//! * [`panels`]: figures and the settings' menu over the picture.
//! * [`scene`]: scripted scenes for tests. [`mods`]: libraries of others beside the program.
//!
//! [`title`] names the build all addresses are of; [`d3d`] is what every caller of Direct3D shares.
pub mod d3d;
pub mod engine;
pub mod mods;
pub mod panels;
pub mod render;
pub mod scale;
mod ultrawide;
pub mod scene;
mod session;
pub mod settings;
pub mod start;
pub mod system;
pub mod title;

#[path = "../../../../crates/larp-gpu/src/gamedisplay.rs"]
mod gamedisplay;
#[allow(dead_code)]
#[path = "../../../../crates/larp-gpu/src/outputrate.rs"]
mod outputrate;
#[allow(dead_code)]
#[path = "../../../../crates/larp-gpu/src/windowplace.rs"]
mod windowplace;

fn runs_under_wine() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    // SAFETY: query an export of the already loaded system module.
    unsafe {
        let dll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        !dll.is_null() && GetProcAddress(dll, c"wine_get_version".as_ptr().cast()).is_some()
    }
}
