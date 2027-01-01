// VODKA Continued, 2026-12-28. Expose the game's sync interval from Normal (ce75e9b6).
// VODKA Continued, 2026-12-28. Include skuzadev's 25% and 75% colour filter steps (ce38f2db).
// VODKA Continued, 2026-12-28. Pass the desktop profile's frame generation choices to Native.
// VODKA Continued, 2026-12-28. Honor the desktop NVIDIA default choice for Sinkleberg's Native Ray Reconstruction (53a195d9).
// VODKA Continued, 2026-12-28. Adapt skuzadev's console-dependent upscaler defaults (8792e784).
// VODKA Continued, 2026-12-28. Port Neural Rendering controls by amazedturnip via skuzadev to Sinkleberg's #445.
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's smooth lamp shadows (83340ca1, e4df26cc) to Native.
// VODKA Continued, 2026-12-28. Make Sinkleberg's Reflex Frame Warp (#452) switchable in Native F10.
// VODKA Continued, 2026-12-28. Match ClemEsBot1's vehicles-only first-person view (abb7701c).
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-28. Match ClemEsBot1's default frame cap (142b391f) and share desktop choices.
// VODKA Continued, 2026-12-28. Share HDR calibration from skuzadev, somacoder and hodenbaer (1c0235c5).
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's independent overlay opacity settings (#455, 156414a5).
// VODKA Continued, 2026-12-28. Match the F9 defaults on standalone launches.
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-28. Allow higher DLSS-G rates only within Streamline's reported limit.
// VODKA Continued, 2026-12-28. Wire Beer raw reflection startup and fallback (skuzadev, ba99c9c4).
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's Native resolution support from #446.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/2b9d225b324ad83f509d78e513712018cde08bbd
// VODKA Continued, 2026-12-27. Port twinsticks' touchpad controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Adapt 60un's controller response via skuzadev (75aada96).
// VODKA Continued, 2026-12-27. Port the live performance advisor from main (f71bf6b6).
// VODKA Continued, 2026-12-27. Port overlay appearance from skuzadev, Nikita and xicvz.
// VODKA Continued, 2026-12-27. Restore saved overlay modes from Jospeh, 839a5fd6.
// VODKA Continued, 2026-12-27. Route the active settings menu key.
// VODKA Continued, 2026-12-27. Port the overlay and first-person shortcuts.
//! The title's graphics settings the layer offers the player (the
//! settings file and the menu over the game, `larp_hle::settings`):
//! where each lies in the title's settings block, its type, the values
//! offered, and when a change reaches the picture.
//!
//! The block (0x6F8 bytes) is the one `frame_settings_mgr_apply` takes
//! and makes current: a profile part at +0x10 and the system part at
//! +0x450, whose graphics part is at +0x460, its advanced graphics part
//! at +0x4E0 and its video part at +0x628. Offsets here are of the
//! block, as read in the title's code.

/// The size of a settings block.
pub const BLOCK_SIZE: usize = 0x6F8;

/// How a field is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One byte, 0 or 1.
    Bool,
    U32,
    I32,
    F32,
}

/// What an option sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A field of the title's settings block, at this offset.
    Field { at: usize, kind: Kind },
    /// The render size while an upscaler of ours answers the title's, as
    /// a part of the output size (`apps/larp` `fsr_render_size`).
    UpscalerScale,
    /// The driver's low latency mode (`larp_gpu::reflex`): 0 off, 1 on,
    /// 2 on with boost.
    Reflex,
    AntiLag,
    /// Native experimental Frame Warp & Async Reprojection (`larp_gpu::framewarp`):
    /// 0 off (default), 1 auto (NVIDIA Reflex 2 / Native), 2 nvidia, 3 native, 4 async.
    FrameWarp,
    FrameWarpReach,
    /// What answers the title's upscaler (`larp_gpu::dlss`): 0 the
    /// title's own, 1 DLSS, 2 FSR, 3 XeSS, 4 automatic.
    Upscaler,
    /// Sharpening strength for the DLSS picture, from 0 (off) to 1.
    Sharpening,
    /// Which sharpening filter runs on DLSS output:
    /// 0 AMD RCAS (default), 1 AMD CAS, 2 NVIDIA NIS.
    Sharpener,
    /// DLSS Ray Reconstruction: 0 off, 1 on.
    RayReconstruction,
    /// AMD's denoiser of ray-traced reflections.
    RayRegeneration,
    RayReconstructionPreset,
    RawReflections,
    /// DLSS 5 neural rendering on the finished picture
    /// (`larp_gpu::dlss::nr`, experimental): 0 off, 1 on.
    NeuralRendering,
    /// The size its model works at, each side as a part of the picture's
    /// (`larp_gpu::dlss::nr::ask_scale`): 1, 0.75, 0.5 or 0.25.
    NeuralRenderingScale,
    NeuralTuning(crate::normal::Target),
    /// The pictures frame generation makes to each of the title's frames
    /// (`larp_gpu::dlssfg`): 0 none, 1 to 3.
    FrameGeneration,
    /// What generates them (`larp_gpu::dlssfg`): 1 DLSS, 2 FSR.
    FrameGenerator,
    /// The levels below the title's choice every streamed texture is asked
    /// for (`larp_gpu::cardmem` `ask_texture_drop`): 0 to 2.
    TextureDetail,
    /// How much of the title's upscaler bias to keep: sharp, soft or off.
    TextureSharpness,
    /// Raise anisotropic sampling to 16x, or keep the title's level.
    /// An extra mip level offset, or one of the automatic modes.
    TextureBias,
    /// The title's first-person camera: 0 off, 1 on.
    FirstPerson,
    /// Horizontal field of view in whole degrees at 16:9. Default leaves the camera alone.
    FirstPersonFov,
    /// One of the title's screen effects ([`ScreenEffect`]): 0 left out, 1 kept (the
    /// title's own look).
    ScreenEffect(ScreenEffect),
    /// Reduction of the scene's yellow cast in percent.
    ColorFilter,
    /// Scene exposure in stops.
    Exposure,
    /// A size, two u32 fields of the title's settings block: the width at
    /// `width_at`, the height at `height_at`. Its choices' values are
    /// [`size`]'s.
    OutputSize { width_at: usize, height_at: usize },
    /// How the presentation window is shown (`larp_gpu::ask_display_mode`):
    /// 0 windowed, 1 borderless fullscreen (default; Alt+Enter toggles).
    DisplayMode,
    /// How many refreshes of the screen a present waits for: 0 none, 1 to 4.
    VSync,
    /// Pictures in even steps where the title cannot keep its rate: 0 off, 1 on (default).
    FramePacing,
    /// HDR10 output: 0 off (SDR), 1 on (HDR10).
    Hdr,
    /// White of the interface and panels in nits.
    HdrPaperWhite,
    /// Composite draw distance scale (`lod_scale`, `grass_lod`, and inverse
    /// `small_cull_threshold` for `< 100%`) applied dynamically to un-overridden fields.
    DrawScale,
    /// Live ambient & scenario pedestrian crowd density multiplier (`larp_hle::population`).
    CrowdDensity,
    /// Live road & parked vehicle traffic density multiplier (`larp_hle::population`).
    TrafficDensity,
    /// Virtual key name when the player uses the default.
    PanelKey(&'static str),
    /// Off, compact or detailed performance figures.
    PerfOverlay,
    PerfAlerts,
    /// Performance overlay size relative to the monitor's text scale.
    PanelScale,
    AnisotropicFiltering,
    FullReflections,
    ShadowSmoothing,
    RainFix,
    PanelPosition,
    StickSensitivity(Stick),
    StickCurve(Stick),
    EdgeButton(EdgeButton),
    Touch(TouchOption),
    DualSense(crate::normal::ControllerOption),
    MenuScale,
    OverlayOpacity,
    /// Separate overrides adapted from Sinkleberg #455. Both follow the shared
    /// opacity until an explicit choice is saved.
    MenuOpacity,
    PanelOpacity,
    /// Which top corner the performance overlay sits in
    /// (`larp_gpu::overlay::ask_panel_side`): 0 left, 1 right.
    PanelSide,
    VramLimit,
}

/// Finger gestures on full PlayStation HID reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchOption {
    Touchpad,
    TouchSpeed,
    TouchInvert,
    SwipeUp,
    SwipeDown,
    SwipeLeft,
    SwipeRight,
    SwipeHoldUp,
    SwipeHoldDown,
    SwipeHoldLeft,
    SwipeHoldRight,
}

/// The four extra buttons on a DualSense Edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeButton {
    LeftFn,
    RightFn,
    LeftPaddle,
    RightPaddle,
}

/// One of the pad's sticks ([`Target::StickSensitivity`], [`Target::StickCurve`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stick {
    Left,
    Right,
}

impl Target {
    /// The text of what the layer does with one of its own options left
    /// at default; `None` for a field of the title's, whose default is the
    /// title's value.
    pub const fn layer_default(self) -> Option<&'static str> {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } => None,
            Target::Upscaler => Some("auto"),
            Target::UpscalerScale => None, // F10 and the renderer use the launch console and optional host override.
            Target::Sharpening => Some("0.2"),
            Target::RayReconstruction | Target::RayRegeneration | Target::RawReflections => Some("off"),
            Target::RayReconstructionPreset => Some("auto"),
            Target::NeuralRendering => Some("off"),
            Target::NeuralTuning(target) => target.layer_default(),
            Target::NeuralRenderingScale => Some("100%"),
            Target::Sharpener => Some("rcas"),
            Target::Reflex => Some("off"),
            Target::AntiLag => Some("off"),
            Target::FrameWarp => Some("off"),
            Target::FrameWarpReach => Some("1.9"),
            Target::FrameGeneration => Some("off"),
            Target::FrameGenerator => Some("auto"),
            Target::TextureDetail => Some("full"),
            Target::TextureSharpness => Some("sharp"),
            Target::TextureBias => Some("off"),
            Target::FirstPerson => Some("off"),
            Target::FirstPersonFov => Some("game"),
            // (The blur of what is out of focus flickers with programs made from source: `ScreenEffect::by_default`.)
            Target::ScreenEffect(effect) => Some(if effect.by_default() { "on" } else { "off" }),
            Target::ColorFilter => Some("0%"),
            Target::Exposure => Some("0"),
            Target::DisplayMode => Some("borderless"),
            Target::FramePacing => Some("on"),
            Target::ShadowSmoothing => Some("on"),
            Target::HdrPaperWhite => Some("150"),
            Target::VSync | Target::Hdr | Target::PerfOverlay | Target::EdgeButton(_) => Some("off"),
            Target::DrawScale | Target::CrowdDensity | Target::TrafficDensity | Target::PanelScale => Some("100%"),
            Target::PanelKey(key) => Some(key),
            Target::PerfAlerts => Some("auto"),
            Target::AnisotropicFiltering => Some("16x"),
            Target::FullReflections => Some("off"),
            Target::RainFix => Some("launcher"),
            Target::PanelSide => Some("left"),
            Target::PanelPosition => Some("top-left"),
            Target::DualSense(key) => crate::normal::Target::Controller(key).layer_default(),
            Target::Touch(key) => Some(match key {
                TouchOption::Touchpad => "map and swipes",
                TouchOption::TouchSpeed => "5",
                TouchOption::SwipeUp => "d-pad up",
                TouchOption::SwipeDown => "d-pad down",
                TouchOption::SwipeLeft => "d-pad left",
                TouchOption::SwipeRight => "d-pad right",
                TouchOption::TouchInvert | TouchOption::SwipeHoldUp | TouchOption::SwipeHoldDown
                | TouchOption::SwipeHoldLeft | TouchOption::SwipeHoldRight => "off",
            }),
            Target::StickSensitivity(_) => Some("100%"),
            Target::StickCurve(_) => Some("linear"),
            Target::MenuScale => Some("100%"),
            Target::OverlayOpacity => Some("80%"),
            Target::MenuOpacity | Target::PanelOpacity => None,
            Target::VramLimit => Some("off"),
        }
    }

    /// Whether it sets fields of the title's settings block (else it is one
    /// of the layer's own options).
    pub const fn in_block(self) -> bool {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } | Target::DrawScale => true,
            Target::UpscalerScale
            | Target::Reflex
            | Target::AntiLag
            | Target::FrameWarp
            | Target::FrameWarpReach
            | Target::Upscaler
            | Target::Sharpening
            | Target::Sharpener
            | Target::RayReconstruction
            | Target::RayRegeneration
            | Target::RayReconstructionPreset
            | Target::RawReflections
            | Target::NeuralRendering
            | Target::NeuralRenderingScale
            | Target::NeuralTuning(_)
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::TextureSharpness
            | Target::TextureBias
            | Target::FirstPerson
            | Target::FirstPersonFov
            | Target::ScreenEffect(_)
            | Target::ColorFilter
            | Target::Exposure
            | Target::DisplayMode
            | Target::VSync
            | Target::FramePacing
            | Target::Hdr
            | Target::HdrPaperWhite
            | Target::CrowdDensity
            | Target::TrafficDensity
            | Target::PanelScale
            | Target::AnisotropicFiltering
            | Target::FullReflections
            | Target::ShadowSmoothing
            | Target::RainFix
            | Target::PerfOverlay
            | Target::PerfAlerts
            | Target::PanelKey(_)
            | Target::PanelPosition
            | Target::StickSensitivity(_)
            | Target::StickCurve(_)
            | Target::EdgeButton(_)
            | Target::DualSense(_)
            | Target::Touch(_)
            | Target::MenuScale
            | Target::OverlayOpacity
            | Target::MenuOpacity
            | Target::PanelOpacity
            | Target::PanelSide | Target::VramLimit => false,
        }
    }
}

/// One of the title's screen effects the layer can leave out ([`Target::ScreenEffect`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenEffect {
    /// Depth of field: the circle of confusion made 0 (`larp_gpu::shader_cache`).
    DepthOfField,
    /// The vignette of the final composite (`larp_gpu::shader_cache`).
    Vignette,
    /// The darker vignette when aiming or moving fast (`apps/larp` `hooks::aim_vignette`).
    AimVignette,
    /// The screen gradient behind the dark screen edges, in the composite and the
    /// local-exposure grid (`larp_gpu::shader_cache`).
    DarkEdges,
    /// Heat-haze shimmer distortion in `PS_EarlyComposite_HeatHaze_*` and
    /// `CS_*ApplyDiffusionInScattering_HeatHaze` (`larp_gpu::shader_cache`).
    HeatHaze,
}

impl ScreenEffect {
    /// Whether it is there if nobody chooses. The blur of what is out of focus is not: with programs made from source it flickers over the whole
    /// picture when there is bright light in it (24 Dec, RTX 4090; a pack from elsewhere does not, so the fault is in a program and not found yet).
    pub const fn by_default(self) -> bool {
        !matches!(self, ScreenEffect::DepthOfField)
    }
}

/// `auto` among the frame rates. The title's field never gets it: whoever fills that puts [`auto_frame_rate`] in its place.
pub const AUTO_RATE: f64 = -1.0;

/// Automatic choices lie outside the range of explicit offsets (-16 to 16).
pub const MIP_BIAS_AUTO: f64 = -100.0;
pub const MIP_BIAS_AUTO_SOFT: f64 = -101.0;

/// The NVIDIA default is a zero hint in NGX. The file's zero already means Auto.
pub const RR_NVIDIA_DEFAULT: f64 = -1.0;

const FRAME_RATES: &[Choice] = &[
    c("auto", AUTO_RATE),
    // Only the named choice opts in. Old numeric zeroes must not remove a cap.
    c("sync", 0.0),
    c("20", 20.0),
    c("25", 25.0),
    c("30", 30.0),
    c("40", 40.0),
    c("60", 60.0),
    c("72", 72.0),
    c("90", 90.0),
    c("100", 100.0),
    c("120", 120.0),
    c("144", 144.0),
    c("165", 165.0),
    c("180", 180.0),
    c("240", 240.0),
    c("300", 300.0),
];

/// What `auto` is for the title on a screen that shows so many pictures a second (none: nobody knows): the lowest of the rates offered that is no
/// lower, and at least 60. The title's clock moves on by one such frame at the least, so frames that come faster than it says would make its time
/// run too fast.
pub fn auto_frame_rate(refresh: Option<u32>) -> u32 {
    let hz = refresh.unwrap_or(60).max(60);
    let offered = FRAME_RATES.iter().map(|c| c.value).find(|&rate| rate >= f64::from(hz));
    offered.map_or(hz, |rate| rate as u32)
}

/// A size as one number, a [`Choice`]'s value for [`Target::OutputSize`]:
/// width x 65536 + height. Both sides are below 65536, so the number is
/// below 2^32 and an f64 holds it exactly; [`size_of`] gives the two back.
pub const fn size(width: u32, height: u32) -> f64 {
    (width as u64 * 65536 + height as u64) as f64
}

/// The width and the height of a number made by [`size`].
pub fn size_of(v: f64) -> (u32, u32) {
    let n = v as u64;
    ((n >> 16) as u32, (n & 0xFFFF) as u32)
}

/// The output sizes in the title's own fixed mode list (all 16:9). Any
/// other size of the Resolution option needs `larp-ultrawide`'s
/// any-resolution patches to be shown at that size.
pub const TITLE_SIZES: [(u32, u32); 5] = [
    (3840, 2160),
    (2560, 1440),
    (1920, 1080),
    (1664, 936),
    (1280, 720),
];

/// Whether the title lists `(width, height)` itself ([`TITLE_SIZES`]).
pub fn title_lists(width: u32, height: u32) -> bool {
    TITLE_SIZES.contains(&(width, height))
}

/// The largest the title's UI plane (its second set of back buffers) gets
/// for a `width` x `height` output, for the back-buffer budget: 3840x2160
/// for the sizes it lists; for any other, the size `larp-ultrawide` lays
/// the UI out at with default HUD scale, including the pause map adjustment
/// at native scale. On Series S the patches set the plane's target to this
/// size while `larp_hle` keeps `uiResolution` at 3840x2160.
pub fn ui_plane(width: u32, height: u32) -> (u32, u32) {
    if width == 0 || height == 0 || title_lists(width, height) {
        return (3840, 2160);
    }
    let (w, h) = (f64::from(width), f64::from(height));
    let mut k = (2160.0 / h)
        .max(3840.0 / w)
        .max(1.0)
        .min(16384.0 / w.max(h));
    if (k - 1.0).abs() <= 1e-3 {
        if u64::from(width) * 9 == u64::from(height) * 16 {
            return (width, height);
        }
        k = 1.01;
    }
    ((w * k).round() as u32, (h * k).round() as u32)
}

/// The size a `LARP_RESOLUTION`-style text names, if it is one of the
/// Resolution option's choices (case ignored, e.g. `2560x1600`).
pub fn output_choice(text: &str) -> Option<(u32, u32)> {
    let def = SETTINGS
        .iter()
        .find(|s| matches!(s.target, Target::OutputSize { .. }))?;
    def.choices
        .iter()
        .find(|c| c.text.eq_ignore_ascii_case(text.trim()))
        .map(|c| size_of(c.value))
}

/// When a changed value reaches the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// While it runs: the title does not list the field among those
    /// whose change needs a restart (`frame_settings_needs_restart_cmp`),
    /// and the change goes the way the title's own changes go (its
    /// settings manager's set, then its commit at the manager's update).
    Now,
    /// While it runs, by the title's frame reset: the title lists the
    /// field among those whose change it keeps apart
    /// (`frame_settings_needs_restart_cmp`). Its settings manager's set
    /// puts such a change into its restart-pending block and asks for a
    /// frame reset; at the next frame boundary the render thread commits
    /// the block, gives the alias pool back, runs the 48 callbacks that
    /// make the targets, pools and passes again from the current
    /// settings, and builds the pool anew (the frame reset).
    /// The change goes to the same set as one that takes
    /// effect at once.
    Reset,
    /// At the next start, for the reason given. Only [`Setting::at_launch`]
    /// options are excluded from the file and menu.
    Start(&'static str),
}

/// The page of the menu and the section of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Fields whose effect was read in the title's code, and the layer's
    /// own option.
    Picture,
    /// Hardware-specific controller assignments.
    Controller,
    /// Fields the title reads whose effect on this host is not known.
    Untested,
}

/// One value offered: its text in the file and the menu, and the number
/// stored (as the field's kind; for one of the layer's own options, as its
/// [`Target`] says).
pub use crate::normal::Choice;

/// One option: of the file and the menu, or given at the launch alone
/// ([`Setting::at_launch`]).
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    /// The file's key (ours, not the title's); the option's name in the log.
    pub key: &'static str,
    pub page: Page,
    pub label: &'static str,
    /// What it does, in one line.
    pub about: &'static str,
    pub target: Target,
    pub choices: &'static [Choice],
    pub when: When,
    /// An environment variable that sets the same thing and wins over
    /// the file.
    pub env: Option<&'static str>,
}

impl Setting {
    /// Shared by settings.ini readers in the launcher and runtime. Aliases
    /// resolve only to declared choices, never an arbitrary virtual key.
    pub fn choice_index(&self, value: &str) -> Option<usize> {
        let value = if matches!(self.target, Target::PanelKey(_)) {
            match value.to_ascii_lowercase().as_str() {
                "none" | "disabled" => "off",
                "ins" => "insert",
                "pgup" | "page up" => "pageup",
                "pgdn" | "page down" => "pagedown",
                "scrlk" | "scroll lock" => "scrolllock",
                "prtsc" | "print screen" => "printscreen",
                _ => value,
            }
        } else {
            value
        };
        self.choices.iter().position(|c| c.text.eq_ignore_ascii_case(value)).or_else(|| {
            let number = value.parse::<f64>().ok()?;
            if self.key == "frame_rate" && number.abs() < 1e-4 {
                return None;
            }
            self.choices.iter().position(|c| (c.value - number).abs() < 1e-4)
        })
    }

    /// Parsed and preserved in settings.ini, never listed by either settings UI.
    pub const fn ini_only(&self) -> bool {
        matches!(self.target, Target::RayReconstructionPreset)
    }


    /// Whether the option is given at the launch alone, by its environment
    /// variable: the output size, which the launcher passes through
    /// `LARP_RESOLUTION` instead of writing into `settings.ini`.
    pub const fn at_launch(&self) -> bool {
        matches!(self.target, Target::OutputSize { .. })
    }
}

/// An option given at the launch alone has a variable to be given by.
const _: () = {
    let mut i = 0;
    while i < SETTINGS.len() {
        assert!(!SETTINGS[i].at_launch() || SETTINGS[i].env.is_some());
        i += 1;
    }
};

const fn c(text: &'static str, value: f64) -> Choice {
    Choice { text, value }
}

// Keep the INI text and the slider's numeric steps identical.
macro_rules! numbers {
    ($($angle:literal),+ $(,)?) => {
        &[$(c(stringify!($angle), $angle as f64)),+]
    };
}

const PAD_BUTTONS: &[Choice] = &[
    c("off", 0.0), c("cross", 1.0), c("circle", 2.0), c("square", 3.0), c("triangle", 4.0), c("L1", 5.0),
    c("R1", 6.0), c("L2", 7.0), c("R2", 8.0), c("L3", 9.0), c("R3", 10.0), c("d-pad up", 11.0),
    c("d-pad down", 12.0), c("d-pad left", 13.0), c("d-pad right", 14.0), c("options", 15.0), c("touchpad click", 16.0),
];

const SWITCH: &[Choice] = &[c("off", 0.0), c("on", 1.0)];
/// The title's quality levels (its enum table 0x146D70D18 also has
/// Custom 4 and Special 5, which are not offered).
const QUALITY: &[Choice] = &[c("low", 0.0), c("medium", 1.0), c("high", 2.0), c("ultra", 3.0)];
const DRAW_SCALE: &[Choice] = &[
    c("20%", 0.20),
    c("30%", 0.30),
    c("40%", 0.40),
    c("50%", 0.50),
    c("60%", 0.60),
    c("70%", 0.70),
    c("80%", 0.80),
    c("90%", 0.90),
    c("100%", 1.0),
    c("125%", 1.25),
    c("150%", 1.50),
];
// VODKA Continued 678d3eda, 05be3065 and 2efdc0f9 (GPL-3.0-or-later).
const PANEL_POSITIONS: &[Choice] = &[
    c("top-left", 0.0),
    c("top-right", 1.0),
    c("bottom-left", 2.0),
    c("bottom-right", 3.0),
    c("top-center", 4.0),
    c("bottom-center", 5.0),
];
/// Opacity of the performance overlay, settings and notices.
const OVERLAY_OPACITIES: &[Choice] = &[
    c("40%", 0.40),
    c("45%", 0.45),
    c("50%", 0.50),
    c("55%", 0.55),
    c("60%", 0.60),
    c("65%", 0.65),
    c("70%", 0.70),
    c("75%", 0.75),
    c("80%", 0.80),
    c("85%", 0.85),
    c("90%", 0.90),
    c("95%", 0.95),
    c("100%", 1.0),
];

const PANEL_SCALES: &[Choice] = &[
    c("50%", 0.50),
    c("75%", 0.75),
    c("100%", 1.0),
    c("125%", 1.25),
    c("150%", 1.50),
    c("200%", 2.0),
    c("250%", 2.5),
];

// skuzadev, VODKA Continued 39dce2ad, 903f3ef4 and 274bf1a8 (GPL-3.0-or-later).
const PANEL_KEYS: &[Choice] = &[
    c("f1", 0x70 as f64),
    c("f2", 0x71 as f64),
    c("f3", 0x72 as f64),
    c("f4", 0x73 as f64),
    c("f5", 0x74 as f64),
    c("f6", 0x75 as f64),
    c("f7", 0x76 as f64),
    c("f8", 0x77 as f64),
    c("f9", 0x78 as f64),
    c("f11", 0x7A as f64),
    c("f12", 0x7B as f64),
    c("insert", 0x2D as f64),
    c("home", 0x24 as f64),
    c("end", 0x23 as f64),
    c("pageup", 0x21 as f64),
    c("pagedown", 0x22 as f64),
    c("pause", 0x13 as f64),
    c("scrolllock", 0x91 as f64),
    c("printscreen", 0x2C as f64),
    c("off", 0x00 as f64),
];

/// The overlay's corner.
const PANEL_SIDES: &[Choice] = &[c("left", 0.0), c("right", 1.0)];

const STICK_SCALES: &[Choice] = &[
    c("25%", 0.25),
    c("50%", 0.50),
    c("60%", 0.60),
    c("70%", 0.70),
    c("80%", 0.80),
    c("90%", 0.90),
    c("100%", 1.0),
    c("110%", 1.10),
    c("120%", 1.20),
    c("130%", 1.30),
    c("140%", 1.40),
    c("150%", 1.50),
    c("175%", 1.75),
    c("200%", 2.0),
];
const STICK_CURVES: &[Choice] = &[c("linear", 0.0), c("quadratic", 1.0)];

const DENSITY_SCALE: &[Choice] = &[
    c("0%", 0.0),
    c("10%", 0.10),
    c("25%", 0.25),
    c("40%", 0.40),
    c("50%", 0.50),
    c("65%", 0.65),
    c("75%", 0.75),
    c("85%", 0.85),
    c("100%", 1.0),
    c("125%", 1.25),
    c("150%", 1.50),
];

const fn field(at: usize, kind: Kind) -> Target {
    Target::Field { at, kind }
}

const fn untested(
    key: &'static str,
    label: &'static str,
    about: &'static str,
    at: usize,
    kind: Kind,
    choices: &'static [Choice],
    when: When,
) -> Setting {
    Setting { key, page: Page::Untested, label, about, target: field(at, kind), choices, when, env: None }
}

/// Preserve the Normal tuning defaults, values, units and order used by the shared controls.
macro_rules! neural {
    ($target:ident) => {const {
        let mut i = 0;
        loop {
            let def = &crate::normal::SETTINGS[i];
            if matches!(def.target, crate::normal::Target::$target) {
                break Setting {
                    key: def.key, page: Page::Picture, label: def.label, about: def.about,
                    target: Target::NeuralTuning(def.target), choices: def.choices, when: When::Now, env: def.env,
                };
            }
            i += 1;
        }
    }};
}

/// The HDR calibrations occupy the same U32 fields in the graphics block on both hosts.
/// Import the exact range from Normal and fail the build if the layout ever changes.
const fn hdr_field(offset: usize) -> Setting {
    let mut i = 0;
    while i < crate::normal::SETTINGS.len() {
        let def = &crate::normal::SETTINGS[i];
        if let crate::normal::Target::Field { at, kind: crate::normal::Kind::U32 } = def.target
            && at == offset && matches!(def.when, crate::normal::When::Now)
        {
            return Setting {
                key: def.key, page: Page::Picture, label: def.label, about: def.about,
                target: Target::Field { at, kind: Kind::U32 }, choices: def.choices, when: When::Now, env: def.env,
            };
        }
        i += 1;
    }
    panic!("missing HDR field")
}

/// Take controller choices and their text from the same version as Normal.
/// Native still dispatches through its own input worker.
const fn dualsense(option: crate::normal::ControllerOption) -> Setting {
    let mut i = 0;
    while i < crate::normal::SETTINGS.len() {
        let def = &crate::normal::SETTINGS[i];
        if let crate::normal::Target::Controller(key) = def.target
            && key as usize == option as usize
        {
            return Setting {
                key: def.key, page: Page::Controller, label: def.label, about: def.about,
                target: Target::DualSense(option), choices: def.choices, when: When::Now, env: def.env,
            };
        }
        i += 1;
    }
    panic!("missing controller definition")
}

pub use crate::normal::{ControllerOption, HAPTICS_BOOSTS, RESOLUTIONS};

/// Every option: those of the file and the menu in their order there, and
/// the one given at the launch alone. Left out of the
/// title's graphics, advanced graphics and video parts: what the layer's
/// presentation decides on this host (adapter and output, the other
/// resolutions, refresh rate, the window, triple buffering).
pub const SETTINGS: &[Setting] = &[
    Setting {
        key: "resolution",
        page: Page::Picture,
        label: "Resolution",
        about: "Output size the title renders at: its window, its back buffers and the targets sized from the output (the render size is a part of it).",
        // video.resolutionFullscreen: frame_settings_fill_device_cfg copies
        // it into the device config and takes the mode of that size from
        // the title's own fixed list ([`TITLE_SIZES`]; one not in it
        // becomes a listed one there, while the frame resets take the
        // setting as it is). rdev_init makes the window and the back
        // buffers at the config's size, once; nothing makes the back
        // buffers again for a changed size. For unlisted sizes,
        // the Native host starts `larp-ultrawide`'s any-resolution
        // patches for them, which put the size in the list and give the
        // camera, the UI and the render pools its aspect.
        target: Target::OutputSize { width_at: 0x654, height_at: 0x658 },
        choices: RESOLUTIONS,
        when: When::Start("the title makes its window and back buffers at this size once, at start"),
        env: Some("LARP_RESOLUTION"),
    },
    Setting {
        key: "display_mode",
        page: Page::Picture,
        label: "Window mode",
        about: "Borderless: fills the whole monitor with Direct Flip and instant Alt+Tab (default). Windowed: standard movable window with a frame. Alt+Enter toggles while playing.",
        target: Target::DisplayMode,
        choices: &[c("borderless", 1.0), c("windowed", 0.0)],
        when: When::Now,
        env: Some("LARP_DISPLAY_MODE"),
    },
    Setting {
        key: "frame_pacing",
        page: Page::Picture,
        label: "Smooth frame pacing",
        about: "Keeps frames evenly spaced when the game runs below the frame rate limit. May add a little input delay.",
        target: Target::FramePacing,
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_FRAME_PACING"),
    },
    Setting {
        // (The key the earlier layer has it under. Its "latent sync" is not among them.)
        key: "live_vsync",
        page: Page::Picture,
        label: "V-Sync",
        about: "On: each frame waits for the screen's refresh, and none tears. Half, third, quarter: it stays for two, three or four refreshes.",
        target: Target::VSync,
        choices: &[c("off", 0.0), c("on", 1.0), c("half", 2.0), c("third", 3.0), c("quarter", 4.0)],
        when: When::Now,
        env: Some("LARP_VSYNC"),
    },
    Setting {
        key: "hdr",
        page: Page::Picture,
        label: "HDR10",
        about: "Requires Windows HDR. If the title keeps sending SDR pictures, restart it with HDR on.",
        target: Target::Hdr,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_HDR"),
    },
    hdr_field(0x484),
    hdr_field(0x488),
    hdr_field(0x474),
    Setting {
        key: "hdr_paper_white",
        page: Page::Picture,
        label: "HDR paper white",
        about: "Brightness of the interface and panels in nits on an HDR10 screen.",
        target: Target::HdrPaperWhite,
        choices: numbers![80, 100, 120, 150, 180, 203, 250, 300, 400, 500],
        when: When::Now,
        env: Some("LARP_HDR_PAPER_WHITE"),
    },
    Setting {
        key: "frame_rate",
        page: Page::Picture,
        label: "Frame-rate cap",
        about: "Frames per second. Auto stays just below the screen's refresh rate. Sync uses the game's Sync interval.",
        // video.frameRateLimit: frame_settings_apply_display_q makes the
        // target interval and the game timer's least step from it at
        // every apply.
        target: field(0x660, Kind::U32),
        // (The launch's LARP_FRAME_RATE takes any value.)
        choices: FRAME_RATES,
        when: When::Now,
        env: Some("LARP_FRAME_RATE"),
    },
    Setting {
        key: "upscaler",
        page: Page::Picture,
        label: "Upscaler",
        about: "Auto tries DLSS, FSR, then XeSS. Off or an unavailable choice uses the game's own upscaler and turns off frame generation.",
        target: Target::Upscaler,
        choices: &[c("off", 0.0), c("dlss", 1.0), c("fsr", 2.0), c("xess", 3.0), c("auto", 4.0)],
        when: When::Reset,
        env: Some("LARP_UPSCALER"),
    },
    Setting {
        key: "upscaler_mode",
        page: Page::Picture,
        label: "Upscaler mode",
        about: "The size the game draws at for DLSS, FSR or XeSS. Native uses the full size. Quality is 1280x720 for 1920x1080, and 1712x960 for 2560x1440.",
        target: Target::UpscalerScale,
        choices: &[
            c("native", 1.0),
            c("ultra quality", 0.77),
            c("quality", 2.0 / 3.0),
            c("balanced", 0.58),
            c("performance", 0.5),
            c("ultra performance", 1.0 / 3.0),
        ],
        when: When::Reset,
        env: Some("LARP_UPSCALER_SCALE"),
    },
    Setting {
        key: "upscaler_sharpening",
        page: Page::Picture,
        label: "Upscaler sharpening",
        about: "Sharpen the DLSS picture from off to 1.0. The default strength is 0.2.",
        target: Target::Sharpening,
        choices: &[
            c("off", 0.0),
            c("0.1", 0.1),
            c("0.2", 0.2),
            c("0.3", 0.3),
            c("0.4", 0.4),
            c("0.5", 0.5),
            c("0.6", 0.6),
            c("0.7", 0.7),
            c("0.8", 0.8),
            c("0.9", 0.9),
            c("1", 1.0),
        ],
        when: When::Now,
        env: Some("LARP_SHARPENING"),
    },
    Setting {
        key: "upscaler_sharpener",
        page: Page::Picture,
        label: "DLSS sharpener",
        about: "Choose AMD RCAS (anti-ringing and denoise, default), AMD CAS (contrast-adaptive sharpening) or NVIDIA NIS. Switches live.",
        target: Target::Sharpener,
        choices: &[c("rcas", 0.0), c("cas", 1.0), c("nis", 2.0)],
        when: When::Now,
        env: Some("LARP_SHARPENER"),
    },
    Setting {
        key: "ray_regeneration",
        page: Page::Picture,
        label: "Ray Regeneration (AMD)",
        about: "Use AMD's FSR denoiser on ray-traced reflections. Experimental. Needs a Radeon RX 9000 and amd_fidelityfx_denoiser_dx12.dll.",
        target: Target::RayRegeneration,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_FSR_RR"),
    },
    Setting {
        key: "ray_reconstruction",
        page: Page::Picture,
        label: "Ray Reconstruction",
        about: "Use DLSS to denoise ray-traced reflections and shadows. Requires nvngx_dlssd.dll. The title's spatial filters are configured at startup.",
        target: Target::RayReconstruction,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_RR"),
    },
    Setting {
        key: "ray_reconstruction_preset",
        page: Page::Picture,
        label: "Ray Reconstruction preset",
        about: "DLSS Ray Reconstruction model hint. Auto selects D. Select nvidia to let NVIDIA choose.",
        target: Target::RayReconstructionPreset,
        choices: &[c("auto", 0.0), c("D", 4.0), c("E", 5.0), c("F", 6.0), c("nvidia", RR_NVIDIA_DEFAULT)],
        when: When::Start("the preset is chosen at DLSS initialization"),
        env: Some("LARP_RR_PRESET"),
    },
    Setting {
        key: "raw_reflections",
        page: Page::Picture,
        label: "Raw reflections",
        about: "The game passes unfiltered reflections to DLSS Ray Reconstruction. Both stay on until the game can safely resume filtering.",
        target: Target::RawReflections,
        choices: SWITCH,
        when: When::Start("the title is patched for it at the start"),
        env: Some("LARP_RR_RAW"),
    },
    Setting {
        key: "neural_rendering",
        page: Page::Picture,
        label: "Neural Rendering (DLSS 5)",
        about: "Off by default. Native Windows + upscaler. Get Runtimes in System. RTX 50 uses NVIDIA-signed NGX. RTX 20/30/40 uses hash-pinned openNR.",
        target: Target::NeuralRendering,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "neural_rendering_scale",
        page: Page::Picture,
        label: "Neural Rendering resolution",
        about: "Sets the model resolution. Lower settings reduce GPU work and fine detail. The display resolution stays the same.",
        target: Target::NeuralRenderingScale,
        choices: &[c("100%", 1.0), c("75%", 0.75), c("50%", 0.5), c("25%", 0.25)],
        when: When::Now,
        env: None,
    },
    neural!(NeuralRenderingPasses),
    neural!(NeuralRenderingStyle),
    neural!(NeuralRenderingStrength),
    neural!(NeuralRenderingDetail),
    neural!(NeuralRenderingLocalTone),
    neural!(NeuralRenderingSkinDetail),
    neural!(NeuralRenderingAutoMask),
    neural!(NeuralRenderingPreset),
    Setting {
        key: "frame_generation",
        page: Page::Picture,
        label: "Frame generation",
        about: "Show extra pictures between frames. DLSS needs DLSS upscaling. FSR and XeSS work with any of the three upscalers. DLSS 5x and 6x require a compatible RTX 50 runtime. Other providers keep their own limits.",
        target: Target::FrameGeneration,
        choices: &[c("off", 0.0), c("2x", 1.0), c("3x", 2.0), c("4x", 3.0), c("5x", 4.0), c("6x", 5.0)],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATION"),
    },
    Setting {
        key: "frame_generator",
        page: Page::Picture,
        label: "Frame generator",
        about: "FSR shows 2x. XeSS shows up to 4x on supported cards. Restart to switch between the Streamline and XeSS swap chains.",
        target: Target::FrameGenerator,
        // Keep the existing provider indices. Auto overrides a desktop provider.
        choices: &[c("dlss", 1.0), c("fsr", 2.0), c("xess", 3.0), c("auto", 0.0)],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATOR"),
    },
    Setting {
        key: "reflex",
        page: Page::Picture,
        label: "NVIDIA Reflex",
        about: "The driver starts each frame's game tick as late as the card can take the frame, so what the pad does shows sooner. Boost also holds the card at its highest clock. NVIDIA cards.",
        target: Target::Reflex,
        choices: &[c("off", 0.0), c("on", 1.0), c("boost", 2.0)],
        when: When::Now,
        env: Some("LARP_REFLEX"),
    },
    Setting {
        key: "anti_lag",
        page: Page::Picture,
        label: "AMD Anti-Lag 2",
        about: "Reduces input delay on AMD cards. Pauses while frame generation runs.",
        target: Target::AntiLag,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_ANTI_LAG"),
    },
    Setting {
        key: "frame_warp",
        page: Page::Picture,
        label: "Reflex 2 Frame Warp (Experimental)",
        about: "Experimental NVIDIA Reflex 2 Frame Warp (requires nvngx_latewarp.dll in dlss/). Warps each HUDless 3D frame to your latest camera aim right before display while keeping the HUD unwarped. Best in 1st-person at high FPS without Frame Gen. Off by default.",
        target: Target::FrameWarp,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "anisotropic_filtering",
        page: Page::Picture,
        label: "Anisotropic filtering",
        about: "Sharpens surfaces seen at an angle. Applies to new samplers. Off keeps the title's own filtering.",
        target: Target::AnisotropicFiltering,
        choices: &[c("off", 0.0), c("2x", 2.0), c("4x", 4.0), c("8x", 8.0), c("16x", 16.0)],
        when: When::Now,
        env: Some("LARP_ANISO"),
    },
    Setting {
        key: "shadow_smoothing",
        page: Page::Picture,
        label: "Smooth lamp shadows",
        about: "Soften ray-traced lamp shadows on Medium or higher. Costs some GPU time.",
        target: Target::ShadowSmoothing,
        choices: SWITCH,
        when: When::Start("the filter program is chosen once, at start"),
        env: Some("LARP_SHADOW_SMOOTHING"),
    },
    Setting {
        key: "full_reflections",
        page: Page::Picture,
        label: "Full-detail reflections",
        about: "Trace reflections at full detail at every quality level. Sharper water and glass cost more GPU time.",
        target: Target::FullReflections,
        choices: SWITCH,
        when: When::Reset,
        env: Some("LARP_FULL_REFLECTIONS"),
    },
    Setting {
        key: "frame_warp_reach",
        page: Page::Picture,
        label: "Frame Warp reach",
        about: "Degrees Frame Warp may turn a frame (less in 3rd person, vehicles, low FPS). Above 1.9 leaves NGX's cleanest kernel: more edge smear.",
        target: Target::FrameWarpReach,
        choices: &[c("1.0", 1.0), c("1.5", 1.5), c("1.9", 1.9), c("2.5", 2.5), c("3.0", 3.0), c("4.0", 4.0)],
        when: When::Now,
        env: Some("LARP_FRAME_WARP_MAX_DEG"),
    },
    Setting {
        key: "texture_detail",
        page: Page::Picture,
        label: "Texture detail",
        about: "Streamed textures one or two levels coarser than the title asks for, at every distance: each level down takes about three quarters off the nearest textures' memory on the card. For a card whose memory fills (the VRAM row of the performance overlay).",
        target: Target::TextureDetail,
        choices: &[c("full", 0.0), c("1 level down", 1.0), c("2 levels down", 2.0)],
        when: When::Now,
        env: Some("LARP_TEXTURE_DETAIL"),
    },
    Setting {
        key: "texture_sharpness",
        page: Page::Picture,
        label: "Texture sharpness",
        about: "Sharp keeps upscaled detail. Soft reduces shimmer. Off ignores the upscaler bias. Changes apply as samplers are created.",
        target: Target::TextureSharpness,
        choices: &[c("sharp", 0.0), c("soft", 1.0), c("off", 2.0)],
        when: When::Now,
        env: Some("LARP_SECONDARY_MIP_BIAS"),
    },
    Setting {
        key: "texture_bias",
        page: Page::Picture,
        label: "Texture mip bias",
        about: "Auto and auto-soft fill in missing upscaler bias. Set -16 to 16 to shift mip levels. Changes apply as samplers are created.",
        target: Target::TextureBias,
        choices: &[
            c("auto", MIP_BIAS_AUTO), c("auto-soft", MIP_BIAS_AUTO_SOFT),
            c("-2.0", -2.0), c("-1.5", -1.5), c("-1.0", -1.0), c("-0.75", -0.75), c("-0.5", -0.5), c("-0.25", -0.25),
            c("off", 0.0), c("0.25", 0.25), c("0.5", 0.5), c("1.0", 1.0),
        ],
        when: When::Now,
        env: Some("LARP_MIP_BIAS"),
    },
    Setting {
        key: "depth_of_field",
        page: Page::Picture,
        label: "Depth of field",
        about: "On: the game blurs what is out of focus. Off by default: that blur flickers around bright light.",
        target: Target::ScreenEffect(ScreenEffect::DepthOfField),
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_DEPTH_OF_FIELD"),
    },
    Setting {
        key: "first_person",
        page: Page::Picture,
        label: "First-person view",
        about: "Switches to the character's view everywhere or only in vehicles. F7 toggles your last choice by default. Game build 1.0.2.1 only.",
        target: Target::FirstPerson,
        choices: &[c("off", 0.0), c("on", 1.0), c("vehicles", 2.0)],
        when: When::Now,
        env: Some("LARP_FIRST_PERSON"),
    },
    Setting {
        key: "first_person_fov",
        page: Page::Picture,
        label: "First-person FOV",
        about: "Base horizontal field of view at 16:9. Zoom still works.",
        target: Target::FirstPersonFov,
        choices: numbers![
            70, 71, 72, 73, 74, 75, 76, 77, 78, 79,
            80, 81, 82, 83, 84, 85, 86, 87, 88, 89,
            90, 91, 92, 93, 94, 95, 96, 97, 98, 99,
            100, 101, 102, 103, 104, 105, 106, 107, 108, 109,
            110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120,
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "vignette",
        page: Page::Picture,
        label: "Vignette",
        about: "Off: the corners of the picture are not darkened.",
        target: Target::ScreenEffect(ScreenEffect::Vignette),
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_VIGNETTE"),
    },
    Setting {
        key: "aim_vignette",
        page: Page::Picture,
        label: "Aim and speed vignette",
        about: "Experimental, game build 1.0.2.1 only. Off: no dark vignette when aiming or moving fast; the exposure then stays as it is too.",
        target: Target::ScreenEffect(ScreenEffect::AimVignette),
        choices: SWITCH,
        when: When::Start("the title's code is patched for it once, before it runs"),
        env: Some("LARP_AIM_VIGNETTE"),
    },
    Setting {
        key: "dark_edges",
        page: Page::Picture,
        label: "Dark screen edges",
        about: "Off: the top, the bottom and the sides of the picture are not darkened.",
        target: Target::ScreenEffect(ScreenEffect::DarkEdges),
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_DARK_EDGES"),
    },
    Setting {
        key: "heat_haze",
        page: Page::Picture,
        label: "Heat haze",
        about: "Off: the air over hot ground does not shimmer.",
        target: Target::ScreenEffect(ScreenEffect::HeatHaze),
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_HEAT_HAZE"),
    },
    Setting {
        key: "color_filter",
        page: Page::Picture,
        label: "Colour filter",
        about: "Reduces the yellow cast in the scene. 0% leaves it unchanged and 100% gives the strongest correction.",
        target: Target::ColorFilter,
        choices: &[
            c("0%", 0.0),
            c("10%", 10.0),
            c("20%", 20.0),
            c("25%", 25.0),
            c("30%", 30.0),
            c("40%", 40.0),
            c("50%", 50.0),
            c("60%", 60.0),
            c("70%", 70.0),
            c("75%", 75.0),
            c("80%", 80.0),
            c("90%", 90.0),
            c("100%", 100.0),
        ],
        when: When::Now,
        env: Some("LARP_COLOR_FILTER"),
    },
    Setting {
        key: "exposure",
        page: Page::Picture,
        label: "Exposure (EV)",
        about: "Adjusts scene brightness in stops. +1 doubles the light and -1 halves it. The interface stays the same.",
        target: Target::Exposure,
        choices: &[
            c("-2.0", -2.0),
            c("-1.5", -1.5),
            c("-1.0", -1.0),
            c("-0.75", -0.75),
            c("-0.5", -0.5),
            c("-0.25", -0.25),
            c("0", 0.0),
            c("+0.25", 0.25),
            c("+0.5", 0.5),
            c("+0.75", 0.75),
            c("+1.0", 1.0),
            c("+1.5", 1.5),
            c("+2.0", 2.0),
        ],
        when: When::Now,
        env: Some("LARP_EXPOSURE"),
    },
    Setting {
        key: "draw_scale",
        page: Page::Picture,
        label: "Draw distance scale",
        about: "Scales object and grass detail distances and raises small-object culling below 100% to cut CPU draw calls live.",
        target: Target::DrawScale,
        choices: DRAW_SCALE,
        when: When::Now,
        env: Some("LARP_DRAW_SCALE"),
    },
    Setting {
        key: "crowd_density",
        page: Page::Picture,
        label: "Crowd density",
        about: "Scales ambient pedestrian and scenario spawn density live (0% to 150%) to cut CPU AI and draw load (1.0.2.1).",
        target: Target::CrowdDensity,
        choices: DENSITY_SCALE,
        when: When::Now,
        env: Some("LARP_CROWD_DENSITY"),
    },
    Setting {
        key: "traffic_density",
        page: Page::Picture,
        label: "Traffic density",
        about: "Scales road and parked vehicle spawn density live (0% to 150%) to cut CPU simulation and draw load (1.0.2.1).",
        target: Target::TrafficDensity,
        choices: DENSITY_SCALE,
        when: When::Now,
        env: Some("LARP_TRAFFIC_DENSITY"),
    },
    Setting {
        key: "scaling_mode",
        page: Page::Picture,
        label: "Render scale (title's)",
        about: "The title's own render size as a part of the output size; while DLSS or FSR upscales its size is used instead.",
        // advancedGraphics.scalingMode: frame_render_ratio_by_mode_q.
        target: field(0x594, Kind::I32),
        choices: &[
            c("1/1", 0.0),
            c("1/2", 1.0),
            c("2/3", 2.0),
            c("3/4", 3.0),
            c("4/5", 4.0),
            c("5/6", 5.0),
            c("7/8", 6.0),
            c("9/10", 7.0),
            c("11/12", 8.0),
            c("14/15", 9.0),
            c("29/30", 10.0),
        ],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "taa",
        page: Page::Picture,
        label: "Temporal anti-aliasing",
        about: "The title's temporal anti-aliasing: 0 turns it off, above 0 on (1 is the title's default).",
        // graphics.taa: frame_settings_apply_sharpen_taa_fsr (> 0, == 1).
        target: field(0x4CC, Kind::I32),
        choices: &[c("0", 0.0), c("1", 1.0), c("2", 2.0)],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur",
        page: Page::Picture,
        label: "Motion blur",
        about: "The title's motion blur.",
        // advancedGraphics.motionBlur: frame_settings_apply_motion_blur.
        target: field(0x56C, Kind::Bool),
        choices: SWITCH,
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur_limit",
        page: Page::Picture,
        label: "Motion blur limit",
        about: "Longest blur, the limit of the motion blur's length (the title's default is 16).",
        // advancedGraphics.motionBlurLimit: read every frame by
        // frame_settings_apply_motion_blur.
        target: field(0x570, Kind::F32),
        choices: &[c("4", 4.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("24", 24.0), c("32", 32.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "motion_blur_scale",
        page: Page::Picture,
        label: "Motion blur scale",
        about: "Strength of the motion blur, a factor on its length (the title's default is 1).",
        target: field(0x574, Kind::F32),
        choices: &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "gamma",
        page: Page::Picture,
        label: "Gamma",
        about: "The picture's gamma, 2.4 at the title's default of 15 (gamma x 0.0533 + 1.6).",
        // graphics.gamma: frame_render_settings_init_q at the renderer's
        // start, and frame_settings_listener_gamma_q, a listener of the
        // settings manager's, at every apply that changes it.
        target: field(0x490, Kind::U32),
        choices: &[
            c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("5", 5.0), c("6", 6.0), c("7", 7.0),
            c("8", 8.0), c("9", 9.0), c("10", 10.0), c("11", 11.0), c("12", 12.0), c("13", 13.0), c("14", 14.0),
            c("15", 15.0), c("16", 16.0), c("17", 17.0), c("18", 18.0), c("19", 19.0), c("20", 20.0), c("21", 21.0),
            c("22", 22.0), c("23", 23.0), c("24", 24.0), c("25", 25.0), c("26", 26.0), c("27", 27.0), c("28", 28.0),
            c("29", 29.0), c("30", 30.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "sync_interval",
        page: Page::Picture,
        label: "Sync interval",
        about: "Display refreshes per frame when Frame rate limit is set to Sync. V-Sync is separate.",
        // video.vSync: frame_settings_target_fps.
        target: field(0x664, Kind::U32),
        choices: &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "rain_fix",
        page: Page::Picture,
        label: "Rain fix",
        about: "Restore missing rain in free roam. Default follows the launcher. Missions and cutscenes keep their own rain.",
        target: Target::RainFix,
        choices: SWITCH,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "menu_key",
        page: Page::Picture,
        label: "Settings menu key",
        about: "Open or close settings. Choose F10 to restore the original shortcut.",
        target: Target::PanelKey("f10"),
        choices: &[PANEL_KEYS[0], PANEL_KEYS[1], PANEL_KEYS[2], PANEL_KEYS[3], c("f10", 121.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "first_person_key",
        page: Page::Picture,
        label: "First-person key",
        about: "Off frees F7 for another action. The performance overlay takes priority when assigned to F7.",
        target: Target::PanelKey("f7"),
        choices: &[c("f7", 118.0), c("off", 0.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "panel_key",
        page: Page::Picture,
        label: "Performance overlay key",
        about: "Cycle Off, Simple and Full. This key overrides other actions. Choose Off to disable the shortcut.",
        target: Target::PanelKey("f9"),
        choices: PANEL_KEYS,
        when: When::Now,
        env: Some("LARP_PANEL_KEY"),
    },
    Setting {
        key: "perf_alerts",
        page: Page::Picture,
        label: "Performance alerts",
        about: "Auto warns about sustained memory pressure and shader backlogs. Always shows the current limit. Off keeps the readout in the menu and overlay.",
        target: Target::PerfAlerts,
        choices: &[c("off", 0.0), c("auto", 1.0), c("always", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "perf_overlay",
        page: Page::Picture,
        label: "Performance overlay",
        about: "Show a compact frame rate display or detailed performance statistics.",
        target: Target::PerfOverlay,
        choices: &[c("off", 0.0), c("simple", 1.0), c("full", 2.0)],
        when: When::Now,
        env: Some("LARP_PERF_OVERLAY"),
    },
    Setting {
        key: "panel_scale",
        page: Page::Picture,
        label: "Performance overlay size",
        about: "Resize the performance overlay and its text. Large sizes shrink to fit the screen.",
        target: Target::PanelScale,
        choices: PANEL_SCALES,
        when: When::Now,
        env: Some("LARP_PANEL_SCALE"),
    },
    Setting {
        key: "panel_side",
        page: Page::Picture,
        label: "Performance overlay side",
        about: "Legacy top corner. An explicit panel_position takes priority over this saved setting.",
        target: Target::PanelSide,
        choices: PANEL_SIDES,
        when: When::Now,
        env: Some("LARP_HUD_SIDE"),
    },
    Setting {
        key: "panel_position",
        page: Page::Picture,
        label: "Performance overlay position",
        about: "Choose where on the screen to show the performance overlay.",
        target: Target::PanelPosition,
        choices: PANEL_POSITIONS,
        when: When::Now,
        env: Some("LARP_PANEL_POSITION"),
    },
    Setting {
        key: "overlay_opacity",
        page: Page::Picture,
        label: "Overlay opacity",
        about: "Sets the background for notices and both panels. Menu and performance opacity can override it. Text stays solid.",
        target: Target::OverlayOpacity,
        choices: OVERLAY_OPACITIES,
        when: When::Now,
        env: Some("LARP_OVERLAY_OPACITY"),
    },
    Setting {
        key: "menu_opacity",
        page: Page::Picture,
        label: "Menu opacity",
        about: "Background opacity of the F10 settings menu. Reset to follow Overlay opacity.",
        target: Target::MenuOpacity,
        choices: OVERLAY_OPACITIES,
        when: When::Now,
        env: Some("LARP_MENU_OPACITY"),
    },
    Setting {
        key: "panel_opacity",
        page: Page::Picture,
        label: "Performance overlay opacity",
        about: "Background opacity of the F9 performance overlay. Reset to follow Overlay opacity.",
        target: Target::PanelOpacity,
        choices: OVERLAY_OPACITIES,
        when: When::Now,
        env: Some("LARP_PANEL_OPACITY"),
    },
    Setting {
        key: crate::normal::MENU_SCALE.key,
        page: Page::Picture,
        label: crate::normal::MENU_SCALE.label,
        about: crate::normal::MENU_SCALE.about,
        target: Target::MenuScale,
        choices: crate::normal::MENU_SCALE.choices,
        when: When::Now,
        env: crate::normal::MENU_SCALE.env,
    },
    dualsense(ControllerOption::Connection),
    dualsense(ControllerOption::VibrationStrength),
    dualsense(ControllerOption::HapticsBoost),
    dualsense(ControllerOption::TriggerStrength),
    dualsense(ControllerOption::AimTrigger),
    dualsense(ControllerOption::ShootTrigger),
    dualsense(ControllerOption::BrakeTrigger),
    dualsense(ControllerOption::GasTrigger),
    dualsense(ControllerOption::AlwaysOnStiffness),
    dualsense(ControllerOption::Speaker),
    dualsense(ControllerOption::SpeakerVolume),
    dualsense(ControllerOption::MuteButton),
    dualsense(ControllerOption::PhoneSpeaker),
    dualsense(ControllerOption::CopScanner),
    dualsense(ControllerOption::LightBar),
    dualsense(ControllerOption::LightBarColor),
    dualsense(ControllerOption::JasonLightBar),
    dualsense(ControllerOption::LuciaLightBar),
    dualsense(ControllerOption::WantedStars),
    Setting {
        key: "controller_touchpad",
        page: Page::Controller,
        label: "Touchpad",
        about: "Not on PS5. One finger moves around the map, two zoom it. Swipes are D-pad presses outside the map. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::Touchpad),
        choices: &[c("off", 0.0), c("map", 1.0), c("swipes", 3.0), c("map and swipes", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_touchpad_sensitivity",
        page: Page::Controller,
        label: "Touchpad sensitivity",
        about: "How fast the touchpad moves and zooms the map, 1 to 10. Higher also takes shorter swipes. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::TouchSpeed),
        choices: &[
            c("1", 0.3), c("2", 0.45), c("3", 0.6), c("4", 0.8), c("5", 1.0), c("6", 1.25), c("7", 1.5),
            c("8", 1.9), c("9", 2.4), c("10", 3.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_touchpad_invert",
        page: Page::Controller,
        label: "Invert touchpad map",
        about: "Off: you move across the map the way your finger goes. On: your finger pulls the map along. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::TouchInvert),
        choices: SWITCH,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_swipe_up",
        page: Page::Controller,
        label: "Swipe up",
        about: "What this swipe on the touchpad presses while you play. Needs Swipes on under Touchpad. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::SwipeUp),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_swipe_down",
        page: Page::Controller,
        label: "Swipe down",
        about: "What this swipe on the touchpad presses while you play. Needs Swipes on under Touchpad. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::SwipeDown),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_swipe_left",
        page: Page::Controller,
        label: "Swipe left",
        about: "What this swipe on the touchpad presses while you play. Needs Swipes on under Touchpad. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::SwipeLeft),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_swipe_right",
        page: Page::Controller,
        label: "Swipe right",
        about: "What this swipe on the touchpad presses while you play. Needs Swipes on under Touchpad. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::SwipeRight),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_swipe_up_hold",
        page: Page::Controller,
        label: "Swipe up and hold",
        about: "Held down while the finger stays after the swipe. Off: only the swipe. Needs Swipes on. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::SwipeHoldUp),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_swipe_down_hold",
        page: Page::Controller,
        label: "Swipe down and hold",
        about: "Held down while the finger stays after the swipe. Off: only the swipe. Needs Swipes on. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::SwipeHoldDown),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_swipe_left_hold",
        page: Page::Controller,
        label: "Swipe left and hold",
        about: "Held down while the finger stays after the swipe. Off: only the swipe. Needs Swipes on. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::SwipeHoldLeft),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_swipe_right_hold",
        page: Page::Controller,
        label: "Swipe right and hold",
        about: "Held down while the finger stays after the swipe. Off: only the swipe. Needs Swipes on. Also works with a PS4 controller.",
        target: Target::Touch(TouchOption::SwipeHoldRight),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_edge_left_paddle",
        page: Page::Controller,
        label: "Edge / Left paddle",
        about: "DualSense Edge only. Adds this button before gameplay remapping. Requires a full USB or Bluetooth report.",
        target: Target::EdgeButton(EdgeButton::LeftPaddle),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_edge_right_paddle",
        page: Page::Controller,
        label: "Edge / Right paddle",
        about: "DualSense Edge only. Adds this button before gameplay remapping. Requires a full USB or Bluetooth report.",
        target: Target::EdgeButton(EdgeButton::RightPaddle),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_edge_left_fn",
        page: Page::Controller,
        label: "Edge / Left Fn",
        about: "DualSense Edge only. Adds this button before gameplay remapping. Requires a full USB or Bluetooth report.",
        target: Target::EdgeButton(EdgeButton::LeftFn),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "controller_edge_right_fn",
        page: Page::Controller,
        label: "Edge / Right Fn",
        about: "DualSense Edge only. Adds this button before gameplay remapping. Requires a full USB or Bluetooth report.",
        target: Target::EdgeButton(EdgeButton::RightFn),
        choices: PAD_BUTTONS,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "left_stick_sensitivity",
        page: Page::Picture,
        label: "Left stick sensitivity",
        about: "Controller only. Below 100%, a full push reduces movement and steering.",
        target: Target::StickSensitivity(Stick::Left),
        choices: STICK_SCALES,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "left_stick_curve",
        page: Page::Picture,
        label: "Left stick curve",
        about: "Controller only. Quadratic softens small moves and keeps the full push.",
        target: Target::StickCurve(Stick::Left),
        choices: STICK_CURVES,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "right_stick_sensitivity",
        page: Page::Picture,
        label: "Right stick sensitivity",
        about: "Controller only. Below 100%, a full push turns the camera more slowly.",
        target: Target::StickSensitivity(Stick::Right),
        choices: STICK_SCALES,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "right_stick_curve",
        page: Page::Picture,
        label: "Right stick curve",
        about: "Controller only. Quadratic softens small moves and keeps the full push.",
        target: Target::StickCurve(Stick::Right),
        choices: STICK_CURVES,
        when: When::Now,
        env: None,
    },
    Setting {
        key: "vram_limit",
        page: Page::Picture,
        label: "VRAM budget (MiB)",
        about: "Limits the video memory budget for streaming textures. Lower limits from Windows or the launcher still apply.",
        target: Target::VramLimit,
        choices: &[
            c("off", 0.0), c("4096", 4096.0), c("5120", 5120.0), c("6144", 6144.0), c("6656", 6656.0),
            c("7168", 7168.0), c("8192", 8192.0), c("10240", 10240.0), c("12288", 12288.0), c("16384", 16384.0),
        ],
        when: When::Now,
        env: Some("LARP_VRAM_LIMIT"),
    },
    untested("desired_fps", "Desired frame rate", "A frame rate the title keeps beside the cap; no reader of it was found.", 0x49c, Kind::U32, &[c("30", 30.0), c("40", 40.0), c("60", 60.0)], When::Now),
    untested("directional_shadow_quality", "Sun shadow quality", "Quality of the sun's shadows.", 0x4a0, Kind::I32, QUALITY, When::Reset),
    untested("global_illumination_quality", "Global illumination quality", "Quality of the global illumination.", 0x4a8, Kind::I32, QUALITY, When::Reset),
    untested("graphics_quality_preset", "Graphics quality preset", "The title's graphics preset number; no reader of it was found.", 0x4ac, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("lighting_quality", "Lighting quality", "Quality of the lighting.", 0x4b4, Kind::I32, QUALITY, When::Now),
    untested("local_shadow_quality", "Local shadow quality", "Quality of the shadows of local lights.", 0x4b8, Kind::I32, QUALITY, When::Reset),
    untested("mirror_quality", "Mirror quality", "Quality of mirror reflections.", 0x4bc, Kind::I32, QUALITY, When::Reset),
    untested("particle_quality", "Particle quality", "Quality of particles.", 0x4c0, Kind::I32, QUALITY, When::Now),
    untested("reflection_quality", "Reflection quality", "Quality of reflections.", 0x4c4, Kind::I32, QUALITY, When::Start("a crash was reported after changing reflections during play")),
    untested("subsurface_scatter_quality", "Subsurface scattering", "Quality of subsurface scattering (skin and the like).", 0x4c8, Kind::I32, QUALITY, When::Reset),
    untested("tessellation", "Tessellation", "Tessellation level.", 0x4d0, Kind::I32, QUALITY, When::Now),
    untested("texture_quality", "Texture quality", "Texture quality; no reader of it was found.", 0x4d4, Kind::I32, QUALITY, When::Now),
    untested("volumetrics_quality", "Volumetrics quality", "Quality of volumetric effects (fog, light shafts).", 0x4d8, Kind::I32, QUALITY, When::Now),
    untested("water_quality", "Water quality", "Quality of water.", 0x4dc, Kind::I32, QUALITY, When::Now),
    untested("async_compute_enabled", "Asynchronous compute", "Lets the title run work on its asynchronous compute queue.", 0x4f0, Kind::Bool, SWITCH, When::Now),
    untested("alpha_transmission", "Light through thin surfaces", "Quality of light through thin surfaces (leaves, cloth).", 0x4f4, Kind::I32, QUALITY, When::Now),
    untested("bvh_quality", "Ray-tracing structure quality", "Quality of the ray-tracing structures.", 0x4f8, Kind::I32, QUALITY, When::Now),
    untested("damage_models_enabled", "Damage models", "Damage models of vehicles and objects.", 0x4fc, Kind::Bool, SWITCH, When::Now),
    untested("decal_quality", "Decal quality", "Quality of decals.", 0x500, Kind::I32, QUALITY, When::Now),
    untested("decoration_resolution_shift", "Decoration texture shift", "Resolution of decoration textures, as a power-of-two shift down.", 0x504, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Reset),
    untested("deepsurface_quality", "Deep surface quality", "Quality of deep surfaces (snow, mud, sand that deforms).", 0x508, Kind::I32, QUALITY, When::Reset),
    untested("directional_screen_space_shadow_quality", "Sun screen-space shadows", "Quality of the sun's screen-space shadows.", 0x50c, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("fur_display_quality", "Fur display quality", "Quality of fur.", 0x514, Kind::I32, QUALITY, When::Now),
    untested("grass_lod", "Grass detail distance", "Distance scale of grass detail.", 0x518, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("hair_gpu_memory_budget", "Hair memory budget", "Memory budget of hair on the card.", 0x51c, Kind::I32, QUALITY, When::Now),
    untested("hair_simulation_quality", "Hair simulation quality", "Quality of the hair simulation.", 0x520, Kind::I32, QUALITY, When::Now),
    untested("lod_scale", "Object detail distance", "Distance scale of object detail.", 0x524, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_global", "Texture distance, all", "Texture detail distance scale, all textures.", 0x528, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_mat_high", "Texture distance, high mat.", "Texture detail distance scale, high-detail materials.", 0x52c, Kind::F32, &[c("0.0625", 0.0625), c("0.125", 0.125), c("0.1875", 0.1875), c("0.25", 0.25), c("0.375", 0.375), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested("tex_lod_scale_mat_med", "Texture distance, medium mat.", "Texture detail distance scale, medium-detail materials.", 0x530, Kind::F32, &[c("0.125", 0.125), c("0.25", 0.25), c("0.375", 0.375), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("2", 2.0)], When::Now),
    untested("tex_lod_scale_mat_low", "Texture distance, low mat.", "Texture detail distance scale, low-detail materials.", 0x534, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_buildings", "Texture distance, buildings", "Texture detail distance scale, buildings.", 0x538, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_objects", "Texture distance, objects", "Texture detail distance scale, objects.", 0x53c, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_hd", "Texture distance, HD models", "Texture detail distance scale, high-detail models.", 0x540, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_orphan_hd", "Texture distance, lone HD", "Texture detail distance scale, high-detail models without a parent.", 0x544, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_lod", "Texture distance, distant", "Texture detail distance scale, distant models.", 0x548, Kind::F32, &[c("0.5", 0.5), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("8", 8.0)], When::Now),
    untested("tex_lod_scale_slod1", "Texture distance, far 1", "Texture detail distance scale, far models, level 1.", 0x54c, Kind::F32, &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("6", 6.0), c("8", 8.0), c("16", 16.0)], When::Now),
    untested("tex_lod_scale_slod2", "Texture distance, far 2", "Texture detail distance scale, far models, level 2.", 0x550, Kind::F32, &[c("2", 2.0), c("4", 4.0), c("6", 6.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("32", 32.0)], When::Now),
    untested("tex_lod_scale_slod3", "Texture distance, far 3", "Texture detail distance scale, far models, level 3.", 0x554, Kind::F32, &[c("4", 4.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("24", 24.0), c("32", 32.0), c("64", 64.0)], When::Now),
    untested("tex_lod_scale_slod4", "Texture distance, far 4", "Texture detail distance scale, far models, level 4.", 0x558, Kind::F32, &[c("8", 8.0), c("16", 16.0), c("24", 24.0), c("32", 32.0), c("48", 48.0), c("64", 64.0), c("128", 128.0)], When::Now),
    untested("small_cull_threshold", "Small object cull size", "Size under which small objects are not drawn.", 0x55c, Kind::F32, &[c("0", 0.0), c("0.5", 0.5), c("1", 1.0), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("max_tex_upgrades_per_frame", "Texture upgrades a frame", "Texture detail upgrades the streamer makes a frame at most.", 0x560, Kind::I32, &[c("1", 1.0), c("2", 2.0), c("5", 5.0), c("10", 10.0), c("20", 20.0), c("40", 40.0)], When::Now),
    untested("texture_streaming_quality", "Texture streaming quality", "Quality of texture streaming.", 0x564, Kind::I32, QUALITY, When::Now),
    untested("lens_flares_screen_res_div_exponent", "Lens flare resolution shift", "Resolution of lens flares, as a power-of-two division of the screen.", 0x568, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)], When::Now),
    untested("ped_max_texture_quality", "People texture limit", "Highest texture quality of people.", 0x57c, Kind::I32, QUALITY, When::Now),
    untested("ped_prop_max_texture_quality", "People props texture limit", "Highest texture quality of people's props.", 0x580, Kind::I32, QUALITY, When::Now),
    untested("pom_quality", "Parallax occlusion quality", "Quality of parallax occlusion mapping.", 0x584, Kind::I32, QUALITY, When::Now),
    untested("rt_directional_shadows", "Ray-traced sun shadows", "Ray-traced shadows of the sun.", 0x588, Kind::I32, QUALITY, When::Now),
    untested("rt_local_shadows", "Ray-traced local shadows", "Ray-traced shadows of local lights.", 0x58c, Kind::I32, QUALITY, When::Now),
    untested("rt_lod_light_shadows", "Ray-traced distant lights", "Ray-traced shadows of distant lights.", 0x590, Kind::Bool, SWITCH, When::Now),
    untested("rt_dynamic_shadows", "Ray-traced moving shadows", "Ray-traced shadows of moving objects.", 0x591, Kind::Bool, SWITCH, When::Now),
    untested("shadow_alpha_shadow_quality", "See-through shadow quality", "Quality of shadows of see-through surfaces.", 0x59c, Kind::I32, QUALITY, When::Now),
    untested("shadow_alpha_tinted_shadows", "Tinted see-through shadows", "Tinted shadows of see-through surfaces.", 0x5a0, Kind::Bool, SWITCH, When::Now),
    untested("shadow_grass_shadows", "Grass shadows", "Quality of grass shadows.", 0x5a4, Kind::I32, QUALITY, When::Now),
    untested("shadow_long_shadows", "Long shadows", "Long shadows.", 0x5a8, Kind::Bool, SWITCH, When::Now),
    untested("shadow_particle_shadows", "Particle shadows", "Shadows of particles.", 0x5a9, Kind::Bool, SWITCH, When::Now),
    untested("shadow_soft_shadows", "Soft shadows", "Soft shadows.", 0x5ac, Kind::I32, QUALITY, When::Reset),
    untested("sharpen_intensity", "Sharpening strength (adv.)", "A second sharpening strength, of the advanced part; no reader of it was found.", 0x5b4, Kind::F32, &[c("0", 0.0), c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.25", 1.25), c("1.5", 1.5), c("2", 2.0)], When::Now),
    untested("ssro_sample_count", "Screen-space samples", "Samples of the screen-space reflection and occlusion.", 0x5b8, Kind::I32, &[c("1", 1.0), c("2", 2.0), c("4", 4.0), c("8", 8.0)], When::Now),
    untested("transfer_queues_enabled", "Transfer queues", "Lets the title use its transfer queues.", 0x5c4, Kind::Bool, SWITCH, When::Now),
    untested("tree_quality", "Tree quality", "Quality of trees.", 0x5c8, Kind::I32, QUALITY, When::Now),
    untested("tree_tessellation_enabled", "Tree tessellation", "Tessellation of trees.", 0x5cc, Kind::Bool, SWITCH, When::Now),
    untested("imposter_quality", "Imposter quality", "Quality of imposters (flat stand-ins for distant objects).", 0x5d0, Kind::I32, QUALITY, When::Now),
    untested("vehicle_lod_bias", "Vehicle detail bias", "Detail bias of vehicles.", 0x5d4, Kind::F32, &[c("-1", -1.0), c("-0.5", -0.5), c("0", 0.0), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested("vehicle_max_texture_quality", "Vehicle texture limit", "Highest texture quality of vehicles.", 0x5d8, Kind::I32, QUALITY, When::Now),
    untested("vehicle_hd_count", "High-detail vehicles", "Vehicles in high detail at once.", 0x5dc, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("6", 6.0), c("8", 8.0)], When::Now),
    untested("volumetrics_lighting_quality", "Volumetric lighting quality", "Quality of the lighting of volumetric effects.", 0x5e0, Kind::I32, QUALITY, When::Reset),
    untested("volumetrics_raymarch_resolution_unclamped", "Volumetric full resolution", "Ray marching of volumetric effects at an unclamped resolution.", 0x5e8, Kind::Bool, SWITCH, When::Reset),
    untested("water_lighting_quality", "Water lighting quality", "Quality of the lighting of water.", 0x5ec, Kind::I32, QUALITY, When::Reset),
    untested("water_reflection_res_x", "Water reflection width", "Width of the water reflection.", 0x5f0, Kind::I32, &[c("256", 256.0), c("512", 512.0), c("1024", 1024.0), c("2048", 2048.0)], When::Now),
    untested("water_reflection_res_y", "Water reflection height", "Height of the water reflection.", 0x5f4, Kind::I32, &[c("128", 128.0), c("256", 256.0), c("512", 512.0), c("1024", 1024.0)], When::Now),
    untested("water_reflection_ssr", "Water screen-space reflection", "Screen-space reflections on water.", 0x5f8, Kind::Bool, SWITCH, When::Now),
    untested("water_simulation_quality", "Water simulation quality", "Quality of the water simulation.", 0x604, Kind::I32, QUALITY, When::Reset),
    untested("water_surface_wave_sim_quality", "Water wave simulation", "Quality of the water surface wave simulation.", 0x608, Kind::I32, QUALITY, When::Now),
    untested("water_tessellation_quality", "Water tessellation", "Tessellation of water.", 0x60c, Kind::I32, QUALITY, When::Now),
    untested("weapon_max_texture_quality", "Weapon texture limit", "Highest texture quality of weapons.", 0x610, Kind::I32, QUALITY, When::Now),
    untested("world_height_shadow_quality", "Height-map shadow quality", "Quality of the world height-map shadows.", 0x614, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("map_msaa", "Map multisampling", "Multisampling of the map.", 0x618, Kind::Bool, SWITCH, When::Now),
    untested("vrs_enabled", "Variable-rate shading", "Variable-rate shading.", 0x619, Kind::Bool, SWITCH, When::Now),
    untested("timecycle_quality", "Time-of-day quality", "Quality of the time-of-day effects.", 0x61c, Kind::I32, QUALITY, When::Now),
    untested("manual_mip_bias", "Texture level bias", "Texture level bias added by hand (below 0 sharper, above 0 blurrier).", 0x620, Kind::F32, &[c("-2", -2.0), c("-1", -1.0), c("-0.5", -0.5), c("0", 0.0), c("0.5", 0.5), c("1", 1.0)], When::Now),
];

#[cfg(test)]
mod tests {
    #[test]
    fn all_first_person_modes_match_normal() {
        let native = super::SETTINGS.iter().find(|d| d.key == "first_person").unwrap();
        let normal = crate::normal::SETTINGS.iter().find(|d| d.key == native.key).unwrap();
        assert_eq!(native.choices, normal.choices);
        assert_eq!(native.target.layer_default(), Some("off"));
        assert_eq!(native.choice_index("vehicles"), Some(2));
        assert_eq!(native.choice_index("2"), Some(2));
    }

    #[test]
    fn f10_scale_is_the_shared_host_setting() {
        let normal = &crate::normal::MENU_SCALE;
        let native = super::SETTINGS.iter().find(|s| s.key == normal.key).unwrap();
        assert_eq!((native.label, native.about, native.choices, native.env), (normal.label, normal.about, normal.choices, normal.env));
        assert_eq!(native.target, super::Target::MenuScale);
        assert_eq!(native.target.layer_default(), normal.layer_default());
        assert_eq!(native.when, super::When::Now);
        assert_eq!(native.choices.len(), 9);
        // Flint keeps it in the shared table as well, so that the launcher shows it.
        assert_eq!(crate::normal::SETTINGS.iter().filter(|s| s.key == normal.key).count(), 1);
    }

    use super::*;

    fn lines(text: &str, width: usize) -> usize {
        let mut lines = 1;
        let mut col = 0;
        for word in text.split_whitespace() {
            let w = word.chars().count();
            if col > 0 && col + 1 + w <= width {
                col += 1 + w;
            } else {
                if col > 0 {
                    lines += 1;
                }
                col = w;
            }
        }
        lines
    }

    #[test]
    fn resolution_offers_listed_and_patched_sizes_in_descending_order() {
        let def = SETTINGS.iter().find(|s| s.key == "resolution").unwrap();
        let sizes: Vec<(u32, u32)> = def.choices.iter().map(|c| size_of(c.value)).collect();
        assert!(sizes.windows(2).all(|pair| pair[0] > pair[1]));
        for (w, h) in TITLE_SIZES {
            assert!(sizes.contains(&(w, h)), "{w}x{h}");
            assert!(title_lists(w, h));
        }
        for c in def.choices {
            let (w, h) = size_of(c.value);
            assert_eq!(c.text, format!("{w}x{h}"));
            assert_eq!(output_choice(&c.text.to_uppercase()), Some((w, h)));
            // Only offer unlisted sizes covered by the hosted patches.
            if !title_lists(w, h) {
                assert!(u64::from(w) * u64::from(h) <= 14_400_000);
                assert!((640..=7680).contains(&w) && (360..=4320).contains(&h));
            }
        }
        assert_eq!(ui_plane(2560, 1600), (3840, 2400));
        assert_eq!(ui_plane(1920, 1200), (3840, 2400));
        assert_eq!(ui_plane(3840, 2400), (3878, 2424));
        assert_eq!(ui_plane(5120, 2160), (5171, 2182));
        assert_eq!(ui_plane(1920, 1080), (3840, 2160));
        assert_eq!(output_choice(" 2560x1600 "), Some((2560, 1600)));
        assert!(!title_lists(2560, 1600));
        assert_eq!(output_choice("3441x1440"), None);
    }

    #[test]
    fn ultrawide_preset_requests_the_any_resolution_patches_at_launch() {
        let def = SETTINGS.iter().find(|s| s.key == "resolution").unwrap();
        assert!(def.at_launch());
        assert_eq!(def.env, Some("LARP_RESOLUTION"));
        let (w, h) = output_choice(" 3440X1440 ").unwrap();
        assert_eq!((w, h), (3440, 1440));
        assert!(!title_lists(w, h));
        assert_eq!(ui_plane(w, h), (5160, 2160));
    }

    #[test]
    fn native_mode_and_series_s_help_fit_the_menu() {
        let mode = SETTINGS.iter().find(|s| s.key == "upscaler_mode").unwrap();
        assert_eq!(mode.target.layer_default(), None);
        assert!(lines(mode.about, 74) <= 2);
        for size in ["1920x1080", "2560x1440"] {
            assert!(mode.about.contains(size));
            assert!(output_choice(size).is_some());
        }
        assert!(mode.choices.iter().any(|c| c.text == "native" && c.value == 1.0));
        assert!(mode.choices.iter().any(|c| c.text == "quality" && c.value == 2.0 / 3.0));
    }

    #[test]
    fn sampler_options_fit_the_picture_menu() {
        for key in ["texture_sharpness", "anisotropic_filtering", "texture_bias"] {
            let def = SETTINGS.iter().find(|s| s.key == key).unwrap();
            assert_eq!(def.page, Page::Picture);
            assert!(def.label.len() < 32 && lines(def.about, 74) <= 2, "{key}");
            assert!(def.choices.iter().any(|c| Some(c.text) == def.target.layer_default()));
        }
    }

    #[test]
    fn panel_scale_is_a_live_picture_setting() {
        let def = SETTINGS.iter().find(|s| s.key == "panel_scale").unwrap();
        assert_eq!(def.page, Page::Picture);
        assert_eq!(def.target, Target::PanelScale);
        assert_eq!(def.target.layer_default(), Some("100%"));
        assert!(!def.target.in_block() && !def.at_launch() && !def.ini_only());
        assert_eq!(def.when, When::Now);
        assert_eq!(def.env, Some("LARP_PANEL_SCALE"));
        assert!(def.label.len() < 32 && lines(def.about, 74) <= 2);
        assert_eq!(def.choices.len(), 7);
        for (choice, percent) in def.choices.iter().zip([50, 75, 100, 125, 150, 200, 250]) {
            assert_eq!(choice.text, format!("{percent}%"));
            assert_eq!(choice.value, f64::from(percent) / 100.0);
        }
    }

    #[test]
    fn performance_alerts_are_live_and_auto_is_an_explicit_choice() {
        let s = SETTINGS.iter().find(|s| s.key == "perf_alerts").unwrap();
        assert_eq!((s.page, s.when, s.env), (Page::Picture, When::Now, None));
        assert!(!s.target.in_block() && !s.at_launch() && !s.ini_only());
        assert_eq!(s.target.layer_default(), Some("auto"));
        for (i, label) in ["off", "auto", "always"].iter().enumerate() {
            assert_eq!(s.choice_index(label), Some(i));
            assert_eq!(s.choices[i].value, i as f64);
        }
    }

    #[test]
    fn hdr_calibration_keeps_the_normal_fields_and_every_choice() {
        for (key, offset, count) in [
            ("hdr_peak_brightness", 0x484, 20),
            ("hdr_black_level", 0x488, 21),
            ("hdr_brightness", 0x474, 21),
        ] {
            let native = SETTINGS.iter().find(|d| d.key == key).unwrap();
            let normal = crate::normal::SETTINGS.iter().find(|d| d.key == key).unwrap();
            assert_eq!(native.target, Target::Field { at: offset, kind: Kind::U32 });
            assert_eq!((native.page, native.when), (Page::Picture, When::Now));
            assert!(native.target.in_block() && !native.at_launch() && !native.ini_only());
            assert_eq!((native.label, native.about, native.env), (normal.label, normal.about, normal.env));
            assert_eq!(native.choices.len(), count);
            assert_eq!(native.choices.len(), normal.choices.len());
            for (i, choice) in normal.choices.iter().enumerate() {
                assert_eq!(native.choice_index(choice.text), Some(i));
                assert_eq!(native.choices[i].value, choice.value);
            }
        }
    }

    #[test]
    fn appearance_choices_are_live_and_never_touch_the_engine_block() {
        for (key, count, first, last) in [
            ("panel_position", 6, "top-left", "bottom-center"),
            ("menu_scale", 9, "75%", "115%"),
            ("overlay_opacity", 13, "40%", "100%"),
        ] {
            let def = SETTINGS.iter().find(|s| s.key == key).unwrap();
            assert_eq!((def.page, def.when), (Page::Picture, When::Now));
            assert!(!def.target.in_block() && !def.at_launch() && !def.ini_only());
            assert_eq!(def.choices.len(), count);
            assert_eq!((def.choices[0].text, def.choices[count - 1].text), (first, last));
            for (i, choice) in def.choices.iter().enumerate() {
                assert_eq!(def.choice_index(choice.text), Some(i));
            }
        }
    }

    #[test]
    fn latency_and_memory_controls_fit_the_live_picture_menu() {
        for key in ["anti_lag", "vram_limit"] {
            let def = SETTINGS.iter().find(|s| s.key == key).unwrap();
            assert!(def.label.len() < 32 && lines(def.about, 74) <= 2);
            assert!(matches!(def.when, When::Now));
            assert_eq!(def.target.layer_default(), Some("off"));
            assert!(!def.target.in_block());
        }
    }

    #[test]
    fn panel_side_is_a_live_picture_setting_beside_the_size() {
        let at = |key| SETTINGS.iter().position(|s| s.key == key).unwrap();
        assert_eq!(at("panel_side"), at("panel_scale") + 1);
        let def = &SETTINGS[at("panel_side")];
        assert_eq!(def.page, Page::Picture);
        assert_eq!(def.target, Target::PanelSide);
        assert_eq!(def.target.layer_default(), Some("left"));
        for (key, expected) in [("panel_position", "top-left"), ("overlay_opacity", "80%")] {
            let def = &SETTINGS[at(key)];
            assert_eq!(def.target.layer_default(), Some(expected));
            assert!(def.choices.iter().any(|choice| choice.text == expected));
        }
        assert!(!def.target.in_block() && !def.at_launch() && !def.ini_only());
        assert_eq!(def.when, When::Now);
        assert_eq!(def.env, Some("LARP_HUD_SIDE"));
        assert!(def.label.len() < 32 && lines(def.about, 74) <= 2);
        let choices: Vec<_> = def.choices.iter().map(|c| (c.text, c.value)).collect();
        assert_eq!(choices, [("left", 0.0), ("right", 1.0)]);
    }

    #[test]
    fn menu_keeps_the_five_original_keys_and_cannot_be_disabled() {
        let def = SETTINGS.iter().find(|s| s.key == "menu_key").unwrap();
        assert_eq!(def.target.layer_default(), Some("f10"));
        assert_eq!((def.page, def.when), (Page::Picture, When::Now));
        assert!(!def.target.in_block() && !def.at_launch() && !def.ini_only());
        assert_eq!(def.choices.iter().map(|c| c.value as u8).collect::<Vec<_>>(), [0x70, 0x71, 0x72, 0x73, 0x79]);
        for invalid in ["0", "off", "disabled", "f5", "f9", "f11", "insert"] {
            assert_eq!(def.choice_index(invalid), None);
        }
    }

    #[test]
    fn native_shortcuts_keep_the_original_choices_and_aliases() {
        for (key, usual, count) in [("panel_key", "f9", 20), ("first_person_key", "f7", 2)] {
            let def = SETTINGS.iter().find(|s| s.key == key).unwrap();
            assert_eq!(def.target.layer_default(), Some(usual));
            assert_eq!((def.page, def.when, def.choices.len()), (Page::Picture, When::Now, count));
            assert!(!def.target.in_block() && !def.at_launch() && !def.ini_only());
            assert!(def.label.len() < 32 && lines(def.about, 74) <= 2);
            for (i, c) in def.choices.iter().enumerate() {
                assert_eq!(def.choice_index(&c.text.to_uppercase()), Some(i));
                assert_eq!(def.choice_index(&c.value.to_string()), Some(i));
            }
            for invalid in ["f10", "121", "on", "1", "invalid"] {
                assert_eq!(def.choice_index(invalid), None);
            }
            assert_eq!(def.choice_index("disabled"), def.choice_index("off"));
        }
        let panel = SETTINGS.iter().find(|s| s.key == "panel_key").unwrap();
        for (alias, vk) in [("PgUp", 0x21), ("Page Down", 0x22), ("Ins", 0x2d), ("PrtSc", 0x2c), ("ScrLk", 0x91), ("None", 0)] {
            assert_eq!(panel.choices[panel.choice_index(alias).unwrap()].value as u8, vk);
        }
    }

    #[test]
    fn normal_frame_caps_and_their_default_are_native_choices() {
        let normal = crate::normal::SETTINGS.iter().find(|s| s.key == "frame_rate").unwrap();
        let native = SETTINGS.iter().find(|s| s.key == "frame_rate").unwrap();
        assert_eq!(normal.layer_default().unwrap().parse::<u32>().unwrap(), crate::normal::DEFAULT_FRAME_RATE);
        assert_eq!(native.env, normal.env);
        for choice in normal.choices {
            let index = native.choice_index(choice.text).unwrap();
            assert_eq!(native.choices[index].value, choice.value);
        }
    }

    #[test]
    fn auto_is_never_below_what_the_screen_shows() {
        let at = [None, Some(30), Some(59), Some(60), Some(75), Some(120), Some(143), Some(144), Some(200), Some(300), Some(360)];
        assert_eq!(at.map(auto_frame_rate), [60, 60, 60, 60, 90, 120, 144, 144, 240, 300, 360]);
        let def = SETTINGS.iter().find(|s| s.key == "frame_rate").unwrap();
        assert!(def.choices.is_sorted_by(|a, b| a.value < b.value) && def.choices[0].text == "auto");
    }

    #[test]
    fn every_key_is_in_the_table_once() {
        for (n, s) in SETTINGS.iter().enumerate() {
            assert!(SETTINGS[n + 1..].iter().all(|o| o.key != s.key), "{}", s.key);
            if let Some(env) = s.env {
                assert!(SETTINGS[n + 1..].iter().all(|o| o.env != Some(env)), "{env}");
            }
        }
    }

    #[test]
    fn scene_colour_and_exposure_are_live_picture_settings() {
        for (key, target, default, env) in [
            ("color_filter", Target::ColorFilter, "0%", "LARP_COLOR_FILTER"),
            ("exposure", Target::Exposure, "0", "LARP_EXPOSURE"),
        ] {
            let def = SETTINGS.iter().find(|s| s.key == key).unwrap();
            assert_eq!((def.page, def.target, def.when), (Page::Picture, target, When::Now));
            assert_eq!((target.layer_default(), def.env), (Some(default), Some(env)));
            assert!(!target.in_block() && !def.at_launch() && !def.ini_only());
            assert!(def.label.len() < 32 && lines(def.about, 74) <= 2);
            assert!(def.choices.iter().any(|c| c.text == default && c.value == 0.0));
        }
    }

    #[test]
    fn the_screen_effects_keep_the_titles_look_unless_asked() {
        let keys = ["depth_of_field", "vignette", "aim_vignette", "dark_edges", "heat_haze"];
        for key in keys {
            let s = SETTINGS.iter().find(|s| s.key == key).expect(key);
            assert!(matches!(s.target, Target::ScreenEffect(_)), "{key}");
            assert_eq!(s.page, Page::Picture, "{key}");
            assert_eq!(s.choices, SWITCH, "{key}");
            assert_eq!(s.target.layer_default(), Some(if key == "depth_of_field" { "off" } else { "on" }), "{key}");
            assert!(!s.target.in_block(), "{key}");
            assert!(!s.at_launch(), "{key}");
            // (The one of them that is a jump in the engine's code is changed before that runs.)
            assert_eq!(matches!(s.when, When::Start(_)), key == "aim_vignette", "{key}");
            assert_eq!(s.env, Some(format!("LARP_{}", key.to_ascii_uppercase()).as_str()), "{key}");
            assert!(lines(s.about, 74) <= 2, "{key}: {}", s.about);
        }
    }
}
