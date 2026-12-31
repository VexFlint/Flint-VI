// VODKA Continued, 2026-12-29. Append active desktop picture choices for separate Play.
// VODKA Continued, 2026-12-29. Append skuza-oss's draw and density percentages (225e47f8).
// VODKA Continued, 2026-12-28. Pass the active profile's Rain Fix override separately from its launch fallback.
// VODKA Continued, 2026-12-28. Pass the desktop profile's frame generation choices to Native.
// VODKA Continued, 2026-12-28. Pass the desktop profile's Reflex and Anti-Lag 2 choices to Native.
// VODKA Continued, 2026-12-28. Pass desktop image quality choices to Native, including Sinkleberg's RR and sharpening integrations.
// VODKA Continued, 2026-12-28. Pass the Neural Rendering choices by amazedturnip via skuzadev to Native.
// VODKA Continued, 2026-12-28. Carry skuza-oss's screen effect preferences (16cf2f16, c8f4ca2f) into Play native.
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's smooth lamp shadows (83340ca1, e4df26cc) to Native.
// VODKA Continued, 2026-12-28. Carry the active profile's Frame Warp preferences into separate Native play.
// VODKA Continued, 2026-12-28. Match ClemEsBot1's vehicles-only first-person view (abb7701c).
// VODKA Continued, 2026-12-28. Match ClemEsBot1's default frame cap (142b391f) and share desktop choices.
// VODKA Continued, 2026-12-28. Carry the active profile's HDR defaults into separate Native play.
// VODKA Continued, 2026-12-28. Preserve the active profile's DualSense choices on separate Native play.
// VODKA Continued, 2026-12-27. Port twinsticks' touchpad controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Adapt 60un's controller response via skuzadev (75aada96).
// VODKA Continued, 2026-12-27. Port the live performance advisor from main (f71bf6b6).
// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Shared by the Windows launcher and native runtime.
// VODKA Continued, 2026-12-27. Append an optional overlay default.
// VODKA Continued, 2026-12-27. Extend the launch mapping with display preferences.
// VODKA Continued, 2026-12-27. Normalize missing positions as suggested by lixonik.
//! One launch, including replacement processes. The desktop seeds three shortcuts
//! before spawning the helper. Only the game writes the fourth byte, the live
//! menu key. No filenames, settings text, user IDs or game logs cross this channel.
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU8, Ordering};
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_WRITE, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE,
    UnmapViewOfFile,
};
use windows::core::HSTRING;

// VODKA Continued, 2026-12-27. Carry the saved shader progress choice from main (8c65543e).
pub(crate) const KEYS: [&str; 3] = ["menu_key", "panel_key", "first_person_key"];
pub(crate) const UNSET: u8 = 0xff; // Zero is a real choice (Off).
// Keep the original four bytes at the same offsets for older launchers
// and games. The optional fifth byte holds mode + 1, zero means absent.
const PREFIX: usize = 4;
const WITH_MODE: usize = PREFIX + 1;
const WITH_APPEARANCE: usize = WITH_MODE + 3;
const WITH_ALERTS: usize = WITH_APPEARANCE + 1;
const WITH_BANNER: usize = WITH_ALERTS + 1;
// Scale as a whole percent, curve as linear (0) or quadratic (1).
// Append the four optional defaults without changing any earlier offset.
pub(crate) const STICKS: [(&str, u8); 4] = [
    ("left_stick_sensitivity", 100),
    ("left_stick_curve", 1),
    ("right_stick_sensitivity", 100),
    ("right_stick_curve", 1),
];
const WITH_STICKS: usize = WITH_BANNER + STICKS.len();
const WITH_BUTTONS: usize = WITH_STICKS + 5 * 16;
pub(crate) const EDGE: [&str; 4] = [
    "controller_edge_left_paddle",
    "controller_edge_right_paddle",
    "controller_edge_left_fn",
    "controller_edge_right_fn",
];
const WITH_EDGE: usize = WITH_BUTTONS + EDGE.len();
// The ten sensitivity values from 0.3 to 3.0 are exact in twentieths.
pub(crate) const TOUCH: [(&str, u8); 11] = [
    ("controller_touchpad", 1),
    ("controller_touchpad_sensitivity", 20),
    ("controller_touchpad_invert", 1),
    ("controller_swipe_up", 1),
    ("controller_swipe_down", 1),
    ("controller_swipe_left", 1),
    ("controller_swipe_right", 1),
    ("controller_swipe_up_hold", 1),
    ("controller_swipe_down_hold", 1),
    ("controller_swipe_left_hold", 1),
    ("controller_swipe_right_hold", 1),
];
const WITH_TOUCH: usize = WITH_EDGE + TOUCH.len();

// Append after touch so earlier desktop and runtime builds keep every
// existing byte. Use the numeric values, independent of menu order.
// Scale vibration by ten and haptics boost by four to keep fractions.
pub(crate) const DUALSENSE: [(&str, u8); 19] = [
    ("controller_connection", 1),
    ("controller_vibration_strength", 10),
    ("controller_haptics_boost", 4),
    ("controller_trigger_strength", 1),
    ("controller_trigger_aim", 1),
    ("controller_trigger_shoot", 1),
    ("controller_trigger_brake", 1),
    ("controller_trigger_gas", 1),
    ("controller_trigger_stiffness", 1),
    ("controller_speaker", 1),
    ("controller_speaker_volume", 1),
    ("controller_mute_button", 1),
    ("controller_speaker_phone", 1),
    ("controller_cop_scanner", 1),
    ("controller_light_bar", 1),
    ("controller_light_bar_color", 1),
    ("controller_light_bar_jason", 1),
    ("controller_light_bar_lucia", 1),
    ("controller_wanted_stars", 1),
];
const WITH_DUALSENSE: usize = WITH_TOUCH + DUALSENSE.len();
// Append the settings in their own units, including peaks above 255 nits.
// A zeroed or absent tail from an older launcher carries no HDR preferences.
pub(crate) const HDR: [&str; 5] = ["hdr", "hdr_peak_brightness", "hdr_black_level", "hdr_brightness", "hdr_paper_white"];
const WITH_HDR: usize = WITH_DUALSENSE + 2 * HDR.len();
// Store the rate in FPS. Zero or an absent tail leaves Native at the shared default.
const WITH_RATE: usize = WITH_HDR + 2;
// Append the view and horizontal field of view. Preserve all old offsets.
// Zero means there was no choice or the launcher predates these defaults.
pub(crate) const CAMERA: [&str; 2] = ["first_person", "first_person_fov"];
const WITH_CAMERA: usize = WITH_RATE + CAMERA.len();
// Preserve earlier offsets. Encode the switch and reach in tenths of a degree.
// As with the other byte settings, zero on the wire means no preference.
pub(crate) const WARP: [(&str, u8); 2] = [("frame_warp", 1), ("frame_warp_reach", 10)];
const WITH_WARP: usize = WITH_CAMERA + WARP.len();
// Append the optional lamp filter. Older mappings leave this byte zero.
const WITH_LAMPS: usize = WITH_WARP + 1;
// Leave every earlier byte in place. A zeroed tail carries no preferences.
pub(crate) const EFFECTS: [(&str, u8); 5] = [
    ("depth_of_field", 1),
    ("vignette", 1),
    ("aim_vignette", 1),
    ("dark_edges", 1),
    ("heat_haze", 1),
];
const WITH_EFFECTS: usize = WITH_LAMPS + EFFECTS.len();
// Keep the earlier offsets. Use the actual setting value, so rearranging
// the menu cannot change what a different version of the player receives.
pub(crate) const NEURAL: [(&str, u8); 10] = [
    ("neural_rendering", 1),
    ("neural_rendering_scale", 100),
    ("neural_rendering_passes", 1),
    ("neural_rendering_style", 1),
    ("neural_rendering_strength", 100),
    ("neural_rendering_detail", 100),
    ("neural_rendering_local_tone", 100),
    ("neural_rendering_skin_detail", 100),
    ("neural_rendering_auto_mask", 1),
    ("neural_rendering_preset", 1),
];
const WITH_NEURAL: usize = WITH_EFFECTS + NEURAL.len();
// Use stable provider/filter IDs, percentages for the six render scales
// and tenths for strength. The player looks up its own exact scale value.
pub(crate) const IMAGE_QUALITY: [(&str, u8); 5] = [
    ("upscaler", 1),
    ("upscaler_mode", 100),
    ("upscaler_sharpening", 10),
    ("upscaler_sharpener", 1),
    ("ray_reconstruction", 1),
];
const WITH_IMAGE_QUALITY: usize = WITH_NEURAL + IMAGE_QUALITY.len();
pub(crate) const LATENCY: [(&str, u8); 2] = [("reflex", 1), ("anti_lag", 1)];
const WITH_LATENCY: usize = WITH_IMAGE_QUALITY + LATENCY.len();
pub(crate) const GENERATION: [(&str, u8); 2] = [("frame_generation", 1), ("frame_generator", 1)];
const WITH_GENERATION: usize = WITH_LATENCY + GENERATION.len();
const WITH_RAW: usize = WITH_GENERATION + 1;
const WITH_RAIN: usize = WITH_RAW + 1;
pub(crate) const WORLD: [(&str, u8); 3] = [("draw_scale", 100), ("crowd_density", 100), ("traffic_density", 100)];
const WITH_WORLD: usize = WITH_RAIN + WORLD.len();
// Native choice values, with blur strength in quarters and filter reduction in whole percent.
pub(crate) const PICTURE: [(&str, u8); 14] = [
    ("display_mode", 1),
    ("gamma", 1),
    ("frame_pacing", 1),
    ("texture_detail", 1),
    ("texture_sharpness", 1),
    ("anisotropic_filtering", 1),
    ("full_reflections", 1),
    ("color_filter", 1),
    ("motion_blur", 1),
    ("motion_blur_scale", 4),
    ("motion_blur_limit", 1),
    ("scaling_mode", 1),
    ("taa", 1),
    ("sync_interval", 1),
];
const SIZE: usize = WITH_WORLD + PICTURE.len();

pub(crate) fn neural_code(value: f64, unit: u8) -> u8 {
    // Skin detail Auto (-1) must be distinct from both 0% and UNSET.
    if value == -1.0 { 101 } else { (value * f64::from(unit)).round() as u8 }
}

// Zero means no desktop layout. An unset button travels as 1, so even
// an empty desktop layout is distinct from an older zero-padded mapping.
macro_rules! buttons {
    ($seat:literal) => {
        [
            concat!("controller_remap_", $seat, "cross"),
            concat!("controller_remap_", $seat, "circle"),
            concat!("controller_remap_", $seat, "square"),
            concat!("controller_remap_", $seat, "triangle"),
            concat!("controller_remap_", $seat, "l1"),
            concat!("controller_remap_", $seat, "r1"),
            concat!("controller_remap_", $seat, "l2"),
            concat!("controller_remap_", $seat, "r2"),
            concat!("controller_remap_", $seat, "l3"),
            concat!("controller_remap_", $seat, "r3"),
            concat!("controller_remap_", $seat, "up"),
            concat!("controller_remap_", $seat, "down"),
            concat!("controller_remap_", $seat, "left"),
            concat!("controller_remap_", $seat, "right"),
            concat!("controller_remap_", $seat, "options"),
            concat!("controller_remap_", $seat, "touchpad_click"),
        ]
    };
}
pub(crate) const BUTTON_KEYS: [[&str; 16]; 5] = [
    buttons!(""),
    buttons!("drive_"),
    buttons!("boat_"),
    buttons!("fly_"),
    buttons!("drone_"),
];

// Off, top-left and a missing value must stay distinct. The size and
// opacity fields are whole percentages, not truncated fractional scales.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Defaults {
    pub(crate) keys: [u8; 3],
    pub(crate) mode: u8,
    pub(crate) alerts: u8,
    pub(crate) hide_pipeline_banner: bool,
    pub(crate) position: u8,
    pub(crate) opacity: u8,
    pub(crate) scale: u8,
    pub(crate) sticks: [u8; 4],
    pub(crate) buttons: Option<[[u8; 16]; 5]>,
    pub(crate) edge: [u8; 4],
    pub(crate) touch: [u8; TOUCH.len()],
    pub(crate) dualsense: [u8; DUALSENSE.len()],
    pub(crate) hdr: [Option<u16>; HDR.len()],
    pub(crate) frame_rate: Option<u16>,
    pub(crate) camera: [Option<u8>; CAMERA.len()],
    pub(crate) warp: [u8; WARP.len()],
    pub(crate) shadow_smoothing: Option<bool>,
    pub(crate) effects: [u8; EFFECTS.len()],
    pub(crate) neural: [u8; NEURAL.len()],
    pub(crate) image_quality: [u8; IMAGE_QUALITY.len()],
    pub(crate) latency: [u8; LATENCY.len()],
    pub(crate) generation: [u8; GENERATION.len()],
    pub(crate) raw_reflections: Option<bool>,
    pub(crate) rain_fix: Option<bool>,
    pub(crate) world: [u8; WORLD.len()],
    pub(crate) picture: [u8; PICTURE.len()],
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            keys: [UNSET; 3],
            mode: UNSET,
            alerts: UNSET,
            hide_pipeline_banner: false,
            position: UNSET,
            opacity: UNSET,
            scale: UNSET,
            sticks: [UNSET; 4],
            buttons: None,
            edge: [UNSET; 4],
            touch: [UNSET; TOUCH.len()],
            dualsense: [UNSET; DUALSENSE.len()],
            hdr: [None; HDR.len()],
            frame_rate: None,
            camera: [None; CAMERA.len()],
            warp: [UNSET; WARP.len()],
            shadow_smoothing: None,
            effects: [UNSET; EFFECTS.len()],
            neural: [UNSET; NEURAL.len()],
            image_quality: [UNSET; IMAGE_QUALITY.len()],
            latency: [UNSET; LATENCY.len()],
            generation: [UNSET; GENERATION.len()],
            raw_reflections: None,
            rain_fix: None,
            world: [UNSET; WORLD.len()],
            picture: [UNSET; PICTURE.len()],
        }
    }
}

fn overlay_mode(encoded: u8) -> Option<u8> {
    encoded.checked_sub(1).filter(|mode| *mode <= 2)
}

// Positions 0..=5 travel as 1..=6. An older launcher also wrote
// UNSET literally. Treat that and other unknown bytes as absent.
fn encode_position(position: u8) -> u8 {
    if position <= 5 { position + 1 } else { 0 }
}

fn decode_position(byte: u8) -> u8 {
    match byte {
        1..=6 => byte - 1,
        _ => UNSET,
    }
}

pub(crate) struct Channel(OwnedHandle);

impl Channel {
    /// The launcher creates the mapping first. The game only opens an existing one.
    pub(crate) fn connect(id: &str, defaults: Option<Defaults>) -> io::Result<Self> {
        if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name = HSTRING::from(format!(r"Local\VodkaNativeKeys-v1-{id}"));
        // SAFETY: the name lives through both calls. The successful handle is owned once.
        let channel = unsafe {
            if defaults.is_some() {
                let raw = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    0,
                    SIZE as u32,
                    &name,
                )?;
                let exists = GetLastError() == ERROR_ALREADY_EXISTS;
                let owned = OwnedHandle::from_raw_handle(raw.0);
                if exists {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                Self(owned)
            } else {
                let raw = OpenFileMappingW(FILE_MAP_WRITE.0, false, &name)?;
                Self(OwnedHandle::from_raw_handle(raw.0))
            }
        };
        if let Some(Defaults {
            keys,
            mode,
            alerts,
            hide_pipeline_banner,
            position,
            opacity,
            scale,
            sticks,
            buttons,
            edge,
            touch,
            dualsense,
            hdr,
            frame_rate,
            camera,
            warp,
            shadow_smoothing,
            effects,
            neural,
            image_quality,
            latency,
            generation,
            raw_reflections,
            rain_fix,
            world,
            picture,
        }) = defaults
        {
            channel.with_bytes::<SIZE, _>(|bytes| {
                bytes[PREFIX].store(if mode <= 2 { mode + 1 } else { 0 }, Ordering::Release);
                bytes[5].store(encode_position(position), Ordering::Release);
                bytes[6].store(opacity, Ordering::Release);
                bytes[7].store(scale, Ordering::Release);
                // As with the overlay mode, zero is absent and one means Off.
                bytes[WITH_APPEARANCE]
                    .store(if alerts <= 2 { alerts + 1 } else { 0 }, Ordering::Release);
                bytes[WITH_ALERTS].store(u8::from(hide_pipeline_banner), Ordering::Release);
                for (byte, value) in bytes[WITH_BANNER..].iter().zip(sticks) {
                    // Zero-filled older mappings and UNSET both mean no override.
                    byte.store(value.wrapping_add(1), Ordering::Release);
                }
                if let Some(layout) = buttons {
                    for (byte, value) in bytes[WITH_STICKS..].iter().zip(layout.into_iter().flatten()) {
                        byte.store(value.saturating_add(1), Ordering::Release);
                    }
                }
                // Keep a missing profile distinct from an explicit Off.
                for (byte, value) in bytes[WITH_BUTTONS..].iter().zip(edge.into_iter().chain(touch).chain(dualsense)) {
                    byte.store(value.wrapping_add(1), Ordering::Release);
                }
                // These pairs are written once before spawning the game.
                for (pair, value) in bytes[WITH_DUALSENSE..WITH_HDR].chunks_exact(2).zip(hdr) {
                    let encoded = value.and_then(|v| v.checked_add(1)).unwrap_or(0);
                    for (byte, part) in pair.iter().zip(encoded.to_le_bytes()) {
                        byte.store(part, Ordering::Release);
                    }
                }
                for (byte, part) in bytes[WITH_HDR..WITH_RATE].iter().zip(frame_rate.unwrap_or(0).to_le_bytes()) {
                    byte.store(part, Ordering::Release);
                }
                for (byte, value) in bytes[WITH_RATE..WITH_CAMERA].iter().zip(camera) {
                    byte.store(value.and_then(|v| v.checked_add(1)).unwrap_or(0), Ordering::Release);
                }
                for (byte, value) in bytes[WITH_CAMERA..WITH_WARP].iter().zip(warp) {
                    byte.store(value.wrapping_add(1), Ordering::Release);
                }
                bytes[WITH_WARP].store(shadow_smoothing.map_or(0, |on| u8::from(on) + 1), Ordering::Release);
                for (byte, value) in bytes[WITH_LAMPS..WITH_EFFECTS].iter().zip(effects) {
                    byte.store(value.wrapping_add(1), Ordering::Release);
                }
                for (byte, value) in bytes[WITH_EFFECTS..WITH_NEURAL].iter().zip(neural) {
                    byte.store(value.wrapping_add(1), Ordering::Release);
                }
                for (byte, value) in bytes[WITH_NEURAL..WITH_IMAGE_QUALITY].iter().zip(image_quality) {
                    byte.store(value.wrapping_add(1), Ordering::Release);
                }
                for (byte, value) in bytes[WITH_IMAGE_QUALITY..WITH_LATENCY].iter().zip(latency) {
                    byte.store(value.wrapping_add(1), Ordering::Release);
                }
                for (byte, value) in bytes[WITH_LATENCY..WITH_GENERATION].iter().zip(generation) {
                    byte.store(value.wrapping_add(1), Ordering::Release);
                }
                bytes[WITH_GENERATION].store(raw_reflections.map_or(0, |on| u8::from(on) + 1), Ordering::Release);
                bytes[WITH_RAW].store(rain_fix.map_or(0, |on| u8::from(on) + 1), Ordering::Release);
                for (byte, value) in bytes[WITH_RAIN..].iter().zip(world.into_iter().chain(picture)) {
                    byte.store(value.wrapping_add(1), Ordering::Release);
                }
                for (slot, value) in bytes.iter().zip(keys) {
                    slot.store(value, Ordering::Release);
                }
            })?;
        }
        Ok(channel)
    }

    // Map only on launch, a shortcut edit or a visible desktop status refresh.
    fn with_bytes<const N: usize, T>(&self, f: impl FnOnce(&[AtomicU8; N]) -> T) -> io::Result<T> {
        // SAFETY: the mapping stays owned throughout the call. The mapped view is
        // aligned for byte atomics. No references escape the closure or survive unmap.
        unsafe {
            let view = MapViewOfFile(HANDLE(self.0.as_raw_handle()), FILE_MAP_WRITE, 0, 0, N);
            if view.Value.is_null() {
                return Err(io::Error::last_os_error());
            }
            let result = f(&*view.Value.cast::<[AtomicU8; N]>());
            UnmapViewOfFile(view)?;
            Ok(result)
        }
    }

    // An older mapping may reject a larger view or supply a zeroed tail.
    // Either leaves the four shortcut bytes usable and the mode unset.
    #[allow(dead_code)] // Only the game reads the desktop default.
    pub(crate) fn overlay(&self) -> Option<u8> {
        let byte = self
            .with_bytes::<WITH_MODE, _>(|bytes| bytes[PREFIX].load(Ordering::Acquire))
            .ok()?;
        overlay_mode(byte)
    }

    // Keep the four- and five-byte reads independent. Older mappings may
    // reject this longer view or provide only zeroes after their prefix.
    pub(crate) fn appearance(&self) -> [u8; 3] {
        self.with_bytes::<WITH_APPEARANCE, _>(|bytes| {
            [
                decode_position(bytes[5].load(Ordering::Acquire)),
                bytes[6].load(Ordering::Acquire),
                bytes[7].load(Ordering::Acquire),
            ]
        })
        .unwrap_or([UNSET; 3])
    }

    pub(crate) fn alerts(&self) -> Option<u8> {
        let byte = self
            .with_bytes::<WITH_ALERTS, _>(|b| b[WITH_APPEARANCE].load(Ordering::Acquire))
            .ok()?;
        overlay_mode(byte)
    }

    pub(crate) fn hide_pipeline_banner(&self) -> bool {
        self.with_bytes::<WITH_BANNER, _>(|bytes| bytes[WITH_ALERTS].load(Ordering::Acquire))
            .ok()
            == Some(1)
    }

    pub(crate) fn sticks(&self) -> [u8; 4] {
        self.with_bytes::<WITH_STICKS, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_BANNER + i].load(Ordering::Acquire).wrapping_sub(1))
        })
        .unwrap_or([UNSET; 4])
    }

    pub(crate) fn buttons(&self) -> Option<[[u8; 16]; 5]> {
        self.with_bytes::<WITH_BUTTONS, _>(|bytes| {
            let mut layout = [[0; 16]; 5];
            for (slot, byte) in layout.iter_mut().flatten().zip(&bytes[WITH_STICKS..]) {
                *slot = byte.load(Ordering::Acquire).checked_sub(1).filter(|&b| b <= 16)?;
            }
            Some(layout)
        }).ok()?
    }

    pub(crate) fn edge(&self) -> [u8; 4] {
        self.with_bytes::<WITH_EDGE, _>(|bytes| {
            std::array::from_fn(|i| {
                let value = bytes[WITH_BUTTONS + i].load(Ordering::Acquire).wrapping_sub(1);
                if value <= 16 { value } else { UNSET }
            })
        }).unwrap_or([UNSET; 4])
    }

    pub(crate) fn touch(&self) -> [u8; TOUCH.len()] {
        self.with_bytes::<WITH_TOUCH, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_EDGE + i].load(Ordering::Acquire).wrapping_sub(1))
        }).unwrap_or([UNSET; TOUCH.len()])
    }

    pub(crate) fn dualsense(&self) -> [u8; DUALSENSE.len()] {
        self.with_bytes::<WITH_DUALSENSE, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_TOUCH + i].load(Ordering::Acquire).wrapping_sub(1))
        }).unwrap_or([UNSET; DUALSENSE.len()])
    }

    pub(crate) fn generation(&self) -> [u8; GENERATION.len()] {
        self.with_bytes::<WITH_GENERATION, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_LATENCY + i].load(Ordering::Acquire).wrapping_sub(1))
        }).unwrap_or([UNSET; GENERATION.len()])
    }

    pub(crate) fn raw_reflections(&self) -> Option<bool> {
        match self.with_bytes::<WITH_RAW, _>(|bytes| bytes[WITH_GENERATION].load(Ordering::Acquire)).ok()? {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        }
    }

    pub(crate) fn rain_fix(&self) -> Option<bool> {
        match self.with_bytes::<WITH_RAIN, _>(|bytes| bytes[WITH_RAW].load(Ordering::Acquire)).ok()? {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        }
    }

    pub(crate) fn world(&self) -> [u8; WORLD.len()] {
        self.with_bytes::<WITH_WORLD, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_RAIN + i].load(Ordering::Acquire).wrapping_sub(1))
        }).unwrap_or([UNSET; WORLD.len()])
    }

    pub(crate) fn picture(&self) -> [u8; PICTURE.len()] {
        self.with_bytes::<SIZE, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_WORLD + i].load(Ordering::Acquire).wrapping_sub(1))
        }).unwrap_or([UNSET; PICTURE.len()])
    }

    pub(crate) fn latency(&self) -> [u8; LATENCY.len()] {
        self.with_bytes::<WITH_LATENCY, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_IMAGE_QUALITY + i].load(Ordering::Acquire).wrapping_sub(1))
        }).unwrap_or([UNSET; LATENCY.len()])
    }

    pub(crate) fn image_quality(&self) -> [u8; IMAGE_QUALITY.len()] {
        self.with_bytes::<WITH_IMAGE_QUALITY, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_NEURAL + i].load(Ordering::Acquire).wrapping_sub(1))
        }).unwrap_or([UNSET; IMAGE_QUALITY.len()])
    }

    pub(crate) fn neural(&self) -> [u8; NEURAL.len()] {
        self.with_bytes::<WITH_NEURAL, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_EFFECTS + i].load(Ordering::Acquire).wrapping_sub(1))
        }).unwrap_or([UNSET; NEURAL.len()])
    }

    pub(crate) fn effects(&self) -> [u8; EFFECTS.len()] {
        self.with_bytes::<WITH_EFFECTS, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_LAMPS + i].load(Ordering::Acquire).wrapping_sub(1))
        }).unwrap_or([UNSET; EFFECTS.len()])
    }

    pub(crate) fn shadow_smoothing(&self) -> Option<bool> {
        match self.with_bytes::<WITH_LAMPS, _>(|bytes| bytes[WITH_WARP].load(Ordering::Acquire)).ok()? {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        }
    }

    pub(crate) fn warp(&self) -> [u8; WARP.len()] {
        self.with_bytes::<WITH_WARP, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_CAMERA + i].load(Ordering::Acquire).wrapping_sub(1))
        }).unwrap_or([UNSET; WARP.len()])
    }

    pub(crate) fn camera(&self) -> [Option<u8>; CAMERA.len()] {
        self.with_bytes::<WITH_CAMERA, _>(|bytes| {
            std::array::from_fn(|i| bytes[WITH_RATE + i].load(Ordering::Acquire).checked_sub(1))
        }).unwrap_or([None; CAMERA.len()])
    }

    pub(crate) fn frame_rate(&self) -> Option<u16> {
        self.with_bytes::<WITH_RATE, _>(|bytes| {
            u16::from_le_bytes(std::array::from_fn(|i| bytes[WITH_HDR + i].load(Ordering::Acquire)))
        }).ok().filter(|&fps| fps > 0)
    }

    pub(crate) fn hdr(&self) -> [Option<u16>; HDR.len()] {
        self.with_bytes::<WITH_HDR, _>(|bytes| {
            std::array::from_fn(|i| {
                let start = WITH_DUALSENSE + 2 * i;
                let pair = std::array::from_fn(|j| bytes[start + j].load(Ordering::Acquire));
                u16::from_le_bytes(pair).checked_sub(1)
            })
        }).unwrap_or([None; HDR.len()])
    }

    pub(crate) fn read(&self) -> io::Result<[u8; PREFIX]> {
        self.with_bytes::<PREFIX, _>(|bytes| {
            std::array::from_fn(|i| bytes[i].load(Ordering::Acquire))
        })
    }

    pub(crate) fn report(&self, menu: u8) -> io::Result<()> {
        self.with_bytes::<PREFIX, _>(|bytes| bytes[3].store(menu, Ordering::Release))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::GUID;

    #[test]
    fn missing_and_unknown_overlay_bytes_do_not_override_native_choices() {
        assert_eq!(
            [0, 1, 2, 3, 4, UNSET].map(overlay_mode),
            [None, Some(0), Some(1), Some(2), None, None]
        );
    }

    #[test]
    fn positions_round_trip_and_unknown_bytes_are_absent() {
        for position in 0..=5 {
            assert_eq!(encode_position(position), position + 1);
            assert_eq!(decode_position(position + 1), position);
        }
        assert_eq!(decode_position(0), UNSET);
        for position in 6..=u8::MAX {
            assert_eq!(encode_position(position), 0);
        }
        for byte in 7..=u8::MAX {
            assert_eq!(decode_position(byte), UNSET);
        }
    }

    #[test]
    fn older_desktop_mapping_has_no_latency_choices_and_keeps_image_quality() {
        let id = format!("{:032x}", GUID::new().unwrap().to_u128());
        let name = HSTRING::from(format!(r"Local\VodkaNativeKeys-v1-{id}"));
        // SAFETY: the name lives through creation. The channel owns the new mapping.
        let desktop = unsafe {
            let raw = CreateFileMappingW(
                INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, WITH_IMAGE_QUALITY as u32, &name,
            ).unwrap();
            Channel(OwnedHandle::from_raw_handle(raw.0))
        };
        desktop.with_bytes::<WITH_IMAGE_QUALITY, _>(|bytes| {
            bytes[WITH_IMAGE_QUALITY - 1].store(2, Ordering::Release);
        }).unwrap();
        let game = Channel::connect(&id, None).unwrap();
        assert_eq!(game.latency(), [UNSET; LATENCY.len()]);
        assert_eq!(game.generation(), [UNSET; GENERATION.len()]);
        assert_eq!(game.image_quality(), [UNSET, UNSET, UNSET, UNSET, 1]);
    }

    #[test]
    fn older_desktop_mapping_has_no_generation_choices_and_keeps_latency() {
        let id = format!("{:032x}", GUID::new().unwrap().to_u128());
        let name = HSTRING::from(format!(r"Local\VodkaNativeKeys-v1-{id}"));
        // SAFETY: the name lives through creation. The channel owns the new mapping.
        let desktop = unsafe {
            let raw = CreateFileMappingW(
                INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, WITH_LATENCY as u32, &name,
            ).unwrap();
            Channel(OwnedHandle::from_raw_handle(raw.0))
        };
        desktop.with_bytes::<WITH_LATENCY, _>(|bytes| {
            bytes[WITH_LATENCY - 1].store(2, Ordering::Release);
        }).unwrap();
        let game = Channel::connect(&id, None).unwrap();
        assert_eq!(game.generation(), [UNSET; GENERATION.len()]);
        assert_eq!(game.latency(), [UNSET, 1]);
        assert_eq!(game.raw_reflections(), None);
        assert_eq!(game.rain_fix(), None);
        assert_eq!(game.world(), [UNSET; WORLD.len()]);
    }

    #[test]
    fn older_desktop_preserves_rain_without_draw_or_density_overrides() {
        let id = format!("{:032x}", GUID::new().unwrap().to_u128());
        let name = HSTRING::from(format!(r"Local\VodkaNativeKeys-v1-{id}"));
        // SAFETY: private fixture with the previous mapping length.
        let desktop = unsafe {
            let raw = CreateFileMappingW(
                INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, WITH_RAIN as u32, &name,
            ).unwrap();
            Channel(OwnedHandle::from_raw_handle(raw.0))
        };
        desktop.with_bytes::<WITH_RAIN, _>(|bytes| bytes[WITH_RAW].store(1, Ordering::Release)).unwrap();
        let game = Channel::connect(&id, None).unwrap();
        assert_eq!(game.rain_fix(), Some(false));
        assert_eq!(game.world(), [UNSET; WORLD.len()]);
        assert_eq!(game.picture(), [UNSET; PICTURE.len()]);
    }

    #[test]
    fn raw_reflections_preserve_off_and_the_existing_generation_pair() {
        for choice in [None, Some(true), Some(false)] {
            let id = format!("{:032x}", GUID::new().unwrap().to_u128());
            let rain_fix = choice.map(|on| !on);
            let defaults = Defaults { generation: [3, 1], raw_reflections: choice, rain_fix, ..Defaults::default() };
            let desktop = Channel::connect(&id, Some(defaults)).unwrap();
            let game = Channel::connect(&id, None).unwrap();
            assert_eq!(game.generation(), [3, 1]);
            assert_eq!(game.raw_reflections(), choice);
            assert_eq!(game.rain_fix(), rain_fix);
            desktop.with_bytes::<SIZE, _>(|bytes| bytes[WITH_RAW].store(3, Ordering::Release)).unwrap();
            assert_eq!(game.rain_fix(), None);
            assert_eq!(game.raw_reflections(), choice);
            desktop.with_bytes::<SIZE, _>(|bytes| bytes[WITH_GENERATION].store(3, Ordering::Release)).unwrap();
            assert_eq!(game.raw_reflections(), None);
        }
    }

    #[test]
    fn shortcut_defaults_survive_a_restart_and_the_hint_is_per_launch() {
        assert!(Channel::connect("bad", None).is_err());
        let id = format!("{:032x}", GUID::new().unwrap().to_u128());
        assert!(Channel::connect(&id, None).is_err());
        let keys = [0x72, UNSET, 0];
        let defaults = Defaults {
            keys,
            mode: 2,
            alerts: 0,
            hide_pipeline_banner: true,
            position: 0,
            opacity: 65,
            scale: 125,
            sticks: [25, 0, 175, 1],
            edge: [1, 16, 0, UNSET],
            touch: [3, 60, 1, 0, 1, 2, 3, 16, UNSET, 7, 8],
            hdr: [Some(1), Some(4000), Some(0), None, Some(500)],
            frame_rate: Some(25),
            camera: [Some(2), Some(91)],
            warp: [0, 19],
            shadow_smoothing: Some(false),
            effects: [1, 0, UNSET, 1, 0],
            neural: [1, 25, 3, 0, 40, 75, 100, 101, 0, UNSET],
            image_quality: [2, 67, 0, 2, 1],
            latency: [2, 0],
            generation: [5, 1],
            raw_reflections: Some(true),
            rain_fix: Some(false),
            world: [125, 0, 150],
            picture: [0, 30, 1, 2, 1, 16, 0, 75, 1, 3, 24, 10, 0, UNSET],
            dualsense: [2, 7, 31, 13, UNSET, 0, 15, 10, 8, 2, 100, 1, 0, 0, 1, 3, 5, 7, 1],
            buttons: Some(std::array::from_fn(|set| std::array::from_fn(|i| ((set + i) % 16 + 1) as u8))),
        };
        let desktop = Channel::connect(&id, Some(defaults)).unwrap();
        assert!(Channel::connect(&id, Some(Defaults::default())).is_err());
        assert_eq!(desktop.read().unwrap(), [0x72, UNSET, 0, 0]);
        for vk in [0x72, 0x79, 0x71] {
            let game = Channel::connect(&id, None).unwrap();
            assert_eq!(game.read().unwrap()[..3], keys);
            assert_eq!(game.overlay(), Some(2));
            assert_eq!(game.alerts(), Some(0));
            assert!(game.hide_pipeline_banner());
            assert_eq!(game.appearance(), [0, 65, 125]);
            assert_eq!(game.sticks(), [25, 0, 175, 1]);
            assert_eq!(game.buttons(), defaults.buttons);
            assert_eq!(game.edge(), defaults.edge);
            assert_eq!(game.touch(), defaults.touch);
            assert_eq!(game.dualsense(), defaults.dualsense);
            assert_eq!(game.hdr(), defaults.hdr);
            assert_eq!(game.frame_rate(), defaults.frame_rate);
            assert_eq!(game.camera(), defaults.camera);
            assert_eq!(game.warp(), defaults.warp);
            assert_eq!(game.shadow_smoothing(), defaults.shadow_smoothing);
            assert_eq!(game.rain_fix(), defaults.rain_fix);
            assert_eq!(game.effects(), defaults.effects);
            assert_eq!(game.neural(), defaults.neural);
            assert_eq!(game.image_quality(), defaults.image_quality);
            assert_eq!(game.latency(), defaults.latency);
            assert_eq!(game.generation(), defaults.generation);
            assert_eq!(game.raw_reflections(), defaults.raw_reflections);
            assert_eq!(game.rain_fix(), defaults.rain_fix);
            assert_eq!(game.world(), defaults.world);
            assert_eq!(game.picture(), defaults.picture);
            game.report(vk).unwrap();
            assert_eq!(desktop.read().unwrap()[3], vk);
        }
        drop(desktop);
        assert!(Channel::connect(&id, None).is_err());

        let desktop = Channel::connect(&id, Some(Defaults::default())).unwrap();
        let game = Channel::connect(&id, None).unwrap();
        assert_eq!(game.appearance(), [UNSET; 3]);
        assert_eq!(game.sticks(), [UNSET; 4]);
        assert_eq!(game.buttons(), None);
        assert_eq!(game.edge(), [UNSET; 4]);
        assert_eq!(game.touch(), [UNSET; TOUCH.len()]);
        assert_eq!(game.dualsense(), [UNSET; DUALSENSE.len()]);
        assert_eq!(game.hdr(), [None; HDR.len()]);
        assert_eq!(game.frame_rate(), None);
        assert_eq!(game.camera(), [None; CAMERA.len()]);
        assert_eq!(game.warp(), [UNSET; WARP.len()]);
        assert_eq!(game.shadow_smoothing(), None);
        assert_eq!(game.rain_fix(), None);
        assert_eq!(game.world(), [UNSET; WORLD.len()]);
        assert_eq!(game.picture(), [UNSET; PICTURE.len()]);
        assert_eq!(game.effects(), [UNSET; EFFECTS.len()]);
        assert_eq!(game.neural(), [UNSET; NEURAL.len()]);
        assert_eq!(game.image_quality(), [UNSET; IMAGE_QUALITY.len()]);
        assert_eq!(game.latency(), [UNSET; LATENCY.len()]);
        assert_eq!(game.generation(), [UNSET; GENERATION.len()]);
        assert_eq!(game.alerts(), None);
        assert!(!game.hide_pipeline_banner());
        assert_eq!(
            desktop
                .with_bytes::<SIZE, _>(|b| b[5].load(Ordering::Acquire))
                .unwrap(),
            0
        );
    }
}
