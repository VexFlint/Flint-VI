// VODKA Continued, 2026-12-28. Apply Normal's Render scale (ce75e9b6) at Native picture resets.
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's Native resolution support from #446.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/2b9d225b324ad83f509d78e513712018cde08bbd
//! The title's TAAU initializer uses a constant even when the settings block
//! requests another ratio. Supply the scale selected for this set of pictures.
use std::sync::{OnceLock, atomic::{AtomicU32, Ordering::*}};

pub(crate) const KEY: &str = "scaling_mode";
pub(crate) const DEFAULT: &str = "2/3";

/// The upscaler's settings: `mov dword ptr [rcx + 0x90], 0.6667`, in the image of the one build the crate knows.
const SETTING: usize = 0x28F_1E78;
const TWO_THIRDS: f32 = f32::from_bits(0x3F2A_AAAB);
/// What the title itself cuts a scale to.
const LEAST: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Control {
    Menu,
    Environment(f32),
    Full,
    Unavailable,
}

static CONTROL: OnceLock<Control> = OnceLock::new();

fn control() -> Control {
    CONTROL.get().copied().unwrap_or(Control::Menu)
}

pub(crate) fn fixed() -> Option<(String, &'static str)> {
    match control() {
        Control::Menu => None,
        Control::Environment(v) => Some((v.to_string(), "LARP_PC_SCALE")),
        Control::Full => Some(("1/1".into(), "")),
        Control::Unavailable => Some(("Game".into(), "")),
    }
}

pub(crate) fn held() -> Option<&'static str> {
    match control() {
        Control::Menu => None,
        Control::Environment(_) => Some("LARP_PC_SCALE fixes the TAAU scale for this launch."),
        Control::Full => Some("Ultrawide settings disable upscaling. Set disable_upscaling to off and restart."),
        Control::Unavailable => Some("TAAU scale control unavailable. The game keeps its own scale."),
    }
}

// Read the fractions from the catalog. The numbers in the title's settings
// block are mode IDs, with full resolution at zero.
fn fraction(text: &str) -> Option<f32> {
    let (n, d) = text.split_once('/')?;
    let value = f32::from(n.parse::<u16>().ok()?) / f32::from(d.parse::<u16>().ok()?);
    (0.5..=1.0).contains(&value).then_some(value)
}

static REQUESTED: AtomicU32 = AtomicU32::new(TWO_THIRDS.to_bits());
static CURRENT: AtomicU32 = AtomicU32::new(TWO_THIRDS.to_bits());

pub(crate) fn choose(text: Option<&str>) {
    REQUESTED.store(text.and_then(fraction).unwrap_or(TWO_THIRDS).to_bits(), Release);
}

fn wanted() -> f32 {
    crate::render::dlss::taau_scale(f32::from_bits(REQUESTED.load(Acquire)))
}

pub(crate) fn pending() -> bool {
    control() == Control::Menu && wanted().to_bits() != CURRENT.load(Acquire)
}

pub(crate) fn limited() -> bool {
    control() == Control::Menu && REQUESTED.load(Acquire) == 1.0f32.to_bits() && full_limited()
}

pub(crate) fn full_limited() -> bool {
    crate::render::dlss::taau_scale(1.0) < 1.0
}

pub(crate) fn current() -> f32 {
    match control() {
        Control::Environment(v) => v,
        Control::Full => 1.0,
        _ => f32::from_bits(CURRENT.load(Acquire)),
    }
}

pub(crate) fn reset() {
    if control() == Control::Menu {
        CURRENT.store(wanted().to_bits(), Release);
    }
}

/// The instruction that sets `scale`.
fn sets(scale: f32) -> [u8; 10] {
    let mut code = [0xC7, 0x81, 0x90, 0, 0, 0, 0, 0, 0, 0];
    code[6..].copy_from_slice(&scale.to_bits().to_le_bytes());
    code
}

/// What `LARP_PC_SCALE` asks for; `None`: the title's own.
fn asked(value: Option<&str>) -> Result<Option<f32>, String> {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else { return Ok(None) };
    match value.parse::<f32>() {
        Ok(scale) if (LEAST..=1.0).contains(&scale) => Ok(Some(scale)),
        _ => Err(format!("LARP_PC_SCALE={value}: a scale is a number from {LEAST} to 1")),
    }
}

/// Install once before launch. Later edits only change data at a picture reset.
///
/// # Safety
/// The image at `base` is the build this crate is for, mapped, and none of its code runs yet.
pub unsafe fn install(base: usize) -> Result<(), String> {
    let forced = asked(std::env::var("LARP_PC_SCALE").ok().as_deref())?;
    // SAFETY: the caller's verified image, before any title thread runs.
    let mode = unsafe { install_at(base + SETTING, forced) }?;
    CONTROL.set(mode).map_err(|_| "TAAU scale already installed")?;
    reset();
    tracing::info!(?mode, "TAAU render scale");
    Ok(())
}

// The original store changes neither registers nor flags. Preserve RAX
// across the aligned 32-bit load of CURRENT and the same store to TAAU.
fn scale_store() -> Vec<u8> {
    let mut code = vec![0x50, 0xA1]; // push rax, mov eax, moffs32
    code.extend(CURRENT.as_ptr().addr().to_le_bytes());
    code.extend([0x89, 0x81, 0x90, 0, 0, 0, 0x58, 0xC3]); // mov [rcx+90h], eax, pop rax, ret
    code
}

/// # Safety
/// The ten-byte TAAU store in the verified, idle image. No entry inside it.
unsafe fn install_at(at: usize, forced: Option<f32>) -> Result<Control, String> {
    if let Some(scale) = forced {
        // SAFETY: same store, preserving the direct launch override.
        unsafe { apply_at(at, scale) }?;
        return Ok(Control::Environment(scale));
    }
    // SAFETY: the whole store is readable by contract.
    if unsafe { std::slice::from_raw_parts(at as *const u8, 10) } == sets(1.0) {
        return Ok(Control::Full);
    }
    // SAFETY: the checked store is a single instruction. The replacement
    // reads a process-lifetime aligned value and writes the same field.
    match unsafe { larp_loader::call_stub(at, &sets(TWO_THIRDS), &scale_store()) } {
        Ok(()) => Ok(Control::Menu),
        Err(e @ larp_loader::DetourError::Stuck(_)) => Err(format!("the title's scale: {e}")),
        Err(e) => {
            tracing::warn!("TAAU keeps its own scale: {e}");
            Ok(Control::Unavailable)
        }
    }
}

unsafe fn apply_at(at: usize, scale: f32) -> Result<(), String> {
    let cur = unsafe { std::slice::from_raw_parts(at as *const u8, 10) };
    let expected = if cur == sets(1.0) { sets(1.0) } else { sets(TWO_THIRDS) };
    unsafe { larp_loader::patch(at, &expected, &sets(scale)) }.map_err(|e| format!("the title's scale: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_scale_the_title_keeps_is_taken() {
        assert_eq!(asked(None), Ok(None));
        assert_eq!(asked(Some("  ")), Ok(None));
        assert_eq!(asked(Some(" 1 ")), Ok(Some(1.0)));
        assert_eq!(asked(Some("0.77")), Ok(Some(0.77)));
        for wrong in ["1.5", "0", "0.1", "-1", "NaN", "inf", "full"] {
            assert!(asked(Some(wrong)).is_err(), "{wrong}");
        }
    }

    #[test]
    fn only_the_known_taau_setting_is_replaced_and_full_scale_stays_fixed() {
        let stock = sets(TWO_THIRDS);
        let full = sets(1.0);
        let other = sets(0.8);
        for (mut code, forced, expected) in [
            (stock, None, Control::Menu),
            (full, None, Control::Full),
            (full, Some(0.7), Control::Environment(0.7)),
            (other, None, Control::Unavailable),
        ] {
            let original = code;
            // SAFETY: private synthetic store. No code in it runs.
            assert_eq!(unsafe { install_at(code.as_mut_ptr() as usize, forced) }, Ok(expected));
            match expected {
                Control::Menu => assert_eq!(code[0], 0xE8),
                Control::Environment(v) => assert_eq!(code, sets(v)),
                _ => assert_eq!(code, original),
            }
        }
        let mut unknown = other;
        // SAFETY: private synthetic store. A forced override must fail without changing it.
        assert!(unsafe { install_at(unknown.as_mut_ptr() as usize, Some(0.7)) }.is_err());
        assert_eq!(unknown, other);
        for text in ["", "0", "0/1", "1/0", "0/0", "2/1", "1/3"] {
            assert_eq!(fraction(text), None);
        }
    }

    #[test]
    fn initialization_reads_the_current_float_and_preserves_the_register() {
        use iced_x86::{Decoder, DecoderOptions, Mnemonic::*, Register::*};
        let code = scale_store();
        let instructions: Vec<_> = Decoder::new(64, &code, DecoderOptions::NONE).into_iter().collect();
        let names: Vec<_> = instructions.iter().map(|i| i.mnemonic()).collect();
        assert_eq!(names, [Push, Mov, Mov, Pop, Ret]);
        assert_eq!(instructions[0].op0_register(), RAX);
        let load = instructions[1];
        assert_eq!(load.op0_register(), EAX);
        assert_eq!(load.memory_base(), None);
        assert_eq!(load.memory_displacement64(), CURRENT.as_ptr().addr() as u64);
        let store = instructions[2];
        assert_eq!((store.memory_base(), store.memory_displacement64(), store.op1_register()), (RCX, 0x90, EAX));
        assert_eq!(instructions[3].op0_register(), RAX);
    }

    #[test]
    fn the_instruction_is_the_title_s_with_another_number() {
        assert_eq!(sets(TWO_THIRDS), [0xC7, 0x81, 0x90, 0x00, 0x00, 0x00, 0xAB, 0xAA, 0x2A, 0x3F]);
        assert_eq!(sets(1.0), [0xC7, 0x81, 0x90, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x3F]);
    }

    #[test]
    fn patch_accepts_stock_or_ultrawide_full_scale() {
        let mut buf = sets(1.0);
        unsafe { apply_at(buf.as_mut_ptr() as usize, 0.8) }.unwrap();
        assert_eq!(buf, sets(0.8));
        assert!(unsafe { apply_at(buf.as_mut_ptr() as usize, 0.75) }.is_err());
    }
}
