// VODKA Continued, 2026-12-28. Apply the desktop Rain Fix override on launch and after F10 reset.
// VODKA Continued, 2026-12-28. Keep skuza-oss's restart rule (ad61e457) and tomk134's raw reflection level (3417f477).
// VODKA Continued, 2026-12-28. Restore Normal's TAAU Render scale in F10 (ce75e9b6).
// VODKA Continued, 2026-12-28. Respect the game's sync interval from Normal (ce75e9b6).
// VODKA Continued, 2026-12-28. Pass the desktop profile's frame generation choices to Native.
// VODKA Continued, 2026-12-29. Inherit desktop picture settings on separate Play and F10 reset.
// VODKA Continued, 2026-12-29. Keep skuza-oss's draw and density choices (225e47f8) as launch defaults.
// VODKA Continued, 2026-12-28. Honor the desktop NVIDIA default choice for Sinkleberg's Native Ray Reconstruction (53a195d9).
// VODKA Continued, 2026-12-28. Pass the desktop profile's Reflex and Anti-Lag 2 choices to Native.
// VODKA Continued, 2026-12-28. Match Normal's Reflex and Anti-Lag 2 controls and live feedback in Native F10.
// VODKA Continued, 2026-12-28. Separate saved and fixed settings as in Normal's startup report (ce75e9b6).
// VODKA Continued, 2026-12-28. Preserve jitter from larp-more-better b72e757d06 via skuzadev (8c0a147c).
// VODKA Continued, 2026-12-28. Adapt skuzadev's Series S DLAA guard (bc10254c) to Native's checked render pools.
// VODKA Continued, 2026-12-28. Keep Native image quality preferences editable and report the last recorded upscaling pass.
// VODKA Continued, 2026-12-28. Adapt skuzadev's console-dependent upscaler defaults (8792e784).
// VODKA Continued, 2026-12-28. Pass desktop image quality choices to Native, including Sinkleberg's RR and sharpening integrations.
// VODKA Continued, 2026-12-28. Pass the Neural Rendering choices by amazedturnip via skuzadev to Native.
// VODKA Continued, 2026-12-28. Port Neural Rendering controls by amazedturnip via skuzadev to Sinkleberg's #445.
// VODKA Continued, 2026-12-28. Carry skuza-oss's screen effect preferences (16cf2f16, c8f4ca2f) into Play native.
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's smooth lamp shadows (83340ca1, e4df26cc) to Native.
// VODKA Continued, 2026-12-28. Carry the active profile's Frame Warp preferences into separate Native play.
// VODKA Continued, 2026-12-28. Make Sinkleberg's Reflex Frame Warp (#452) switchable in Native F10.
// VODKA Continued, 2026-12-28. Match ClemEsBot1's vehicles-only first-person view (abb7701c).
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-28. Match ClemEsBot1's default frame cap (142b391f) and share desktop choices.
// VODKA Continued, 2026-12-28. Adapt the Normal HDR startup refresh from skuzadev, somacoder and hodenbaer (1c0235c5).
// VODKA Continued, 2026-12-28. Carry the active profile's HDR defaults into separate Native play.
// VODKA Continued, 2026-12-28. Share HDR calibration from skuzadev, somacoder and hodenbaer (1c0235c5).
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's independent overlay opacity settings (#455, 156414a5).
// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's shared F9 panel and advice (a0c9b4d9, 0f4c4eb4).
// VODKA Continued, 2026-12-28. Preserve the active profile's DualSense choices on separate Native play.
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-28. Address Sinkleberg's #340 report on F9 and multiplier overrides.
// VODKA Continued, 2026-12-28. Allow higher DLSS-G rates only within Streamline's reported limit.
// VODKA Continued, 2026-12-28. Wire Beer raw reflection startup and fallback (skuzadev, ba99c9c4).
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's Native resolution support from #446.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/2b9d225b324ad83f509d78e513712018cde08bbd
// VODKA Continued, 2026-12-27. Port twinsticks' touchpad controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Adapt 60un's controller response via skuzadev (75aada96).
// VODKA Continued, 2026-12-27. Port the live performance advisor from main (f71bf6b6).
// VODKA Continued, 2026-12-27. Apply desktop overlay preferences and preserve legacy corners.
// VODKA Continued, 2026-12-27. Restore saved overlay modes from Jospeh, 839a5fd6.
// VODKA Continued, 2026-12-27. Apply desktop shortcut defaults and report the live menu key.
// VODKA Continued, 2026-12-27. Port the overlay and first-person shortcuts.
// VODKA Continued, 2026-12-26. Report unavailable NVIDIA settings in the Picture menu.
//! What the player set (`docs/PC_SYSTEM.md`, "Settings"): `settings.ini` beside the saves, and what comes of it.
//!
//! An option is one of three kinds. Most are the engine's: fields of its own settings, for which the console's version has no menu. They go into
//! every block of settings the engine is about to make current ([`applying`]), so that already the first one has them. Some are ours, and who hears
//! of those stands in [`tell`]. The rest are options of the program that ran this game before: there is nothing for them here yet. They stay in the
//! file as they are, and the log names those that would change something. Some of its keys are no option here at all ([`before`]).
//!
//! The file is the player's: a key is only ever replaced in its line, when the player changes it here. An environment variable that says the same
//! wins over it.
mod before;
mod hdr_refresh;
mod raw;
pub(crate) use raw::{
    Receipt as RawReceipt, armed as raw_armed, completed as raw_completed,
    presented as raw_presented, receipt as raw_receipt,
    frame_begins as raw_frame_begins, frame_reset as raw_frame_reset,
    reset_requested as raw_reset_requested,
    install as install_raw, notice as raw_notice,
    running as raw_running, stand_down as stand_down_raw, watching as raw_watching,
};
pub(crate) mod controller;
mod file;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use larp_core::patience::Patience;
use larp_game::hooks::SettingsManager;
use larp_game::settings::{
    AUTO_RATE, BLOCK_SIZE, Kind, MIP_BIAS_AUTO, MIP_BIAS_AUTO_SOFT, SETTINGS, ScreenEffect, Setting, TITLE_SIZES, Target, When,
    auto_frame_rate, size, size_of, title_lists,
};

use crate::engine;
use crate::render::sharpen;
use crate::start::desktop;
use crate::start::desktop::shortcuts::{CAMERA, DUALSENSE, EDGE, EFFECTS, GENERATION, HDR, IMAGE_QUALITY, KEYS, LATENCY, NEURAL, PICTURE, STICKS, TOUCH, UNSET, WARP, WORLD, neural_code};
use crate::render::{GIVEN_UP, dlss, framegen, streamline};
use crate::render::nr;

/// An option, and what the player wants of it.
struct Opt {
    def: &'static Setting,
    /// Which of its choices stands in the file; none: as the engine has it, or we.
    pick: Option<usize>,
    /// The saved selection at launch, for restart feedback.
    started: Option<usize>,
    /// Desktop default for this launch. Never written as a native selection.
    profile: Option<usize>,
    /// A numeric mip offset from the file between the menu's choices.
    custom: Option<f64>,
    /// What an environment variable says.
    env: Option<f64>,
    /// The engine's own value, as its first settings have it.
    own: Option<f64>,
}

impl Opt {
    fn value(&self) -> Option<f64> {
        self.env.or(self.custom).or_else(|| self.pick.or(self.profile).map(|i| self.def.choices[i].value))
    }

    fn usual(&self) -> String {
        if self.def.key == crate::scale::KEY && self.profile.is_none() {
            return crate::scale::DEFAULT.into();
        }
        self.profile.map(|i| self.def.choices[i].text.to_owned())
            .or_else(|| (self.def.target == Target::UpscalerScale).then(|| self.text(f64::from(dlss::default_mode()))))
            .or_else(|| self.def.target.layer_default().map(str::to_owned))
            .or_else(|| self.default_limit().map(|v| self.text(v)))
            .or_else(|| self.own.map(|v| self.text(v))).unwrap_or_default()
    }

    fn shortcut(&self, pick: Option<usize>) -> u8 {
        let default = || self.def.choice_index(self.def.target.layer_default().unwrap()).unwrap();
        self.env.unwrap_or_else(|| self.def.choices[pick.or(self.profile).unwrap_or_else(default)].value) as u8
    }

    fn default_limit(&self) -> Option<f64> {
        (self.def.key == "frame_rate").then_some(f64::from(larp_game::normal::DEFAULT_FRAME_RATE))
    }

    /// The rate of frames is to be the screen's.
    fn by_screen(&self) -> bool {
        self.def.key == "frame_rate" && self.value() == Some(AUTO_RATE)
    }

    fn by_interval(&self) -> bool {
        self.def.key == "frame_rate" && self.value() == Some(0.0)
    }

    /// What of it goes into the engine's settings, on a screen that shows `refresh` pictures a second.
    fn given(&self, refresh: Option<u32>) -> Option<f64> {
        if self.by_screen() { Some(auto_frame_rate(refresh).into()) } else { self.value().or_else(|| self.default_limit()) }
    }

    /// Raw tracing needs Ultra for the whole run, even after filtering returns.
    fn launch_choice(&self, raw: bool) -> Option<usize> {
        if raw && self.def.key == "reflection_quality" {
            return self.def.choice_index("ultra");
        }
        self.started
    }

    /// Override only the title's block, never the saved TAA choice. A live
    /// block may still contain our zero from the previous TAAU frame.
    fn block_value(&self, refresh: Option<u32>, sync: Option<u32>, protect: bool) -> Option<f64> {
        // Reapplying another setting must not submit a pending restart choice.
        if matches!(self.def.when, When::Start(_)) && matches!(self.def.target, Target::Field { .. }) {
            return self.env.or_else(|| self.launch_choice(raw::armed()).or(self.profile).map(|i| self.def.choices[i].value));
        }
        if self.def.key == crate::scale::KEY {
            if crate::scale::held().is_some() { return None; }
            if self.value() == Some(0.0) && crate::scale::full_limited() {
                return self.def.choices.iter().find(|c| c.text == crate::scale::DEFAULT).map(|c| c.value);
            }
        }
        if self.by_interval() {
            return sync.map(f64::from);
        }
        let value = self.given(refresh);
        if protect && self.def.key == "taa" && value == Some(0.0) {
            static NOTE: std::sync::Once = std::sync::Once::new();
            NOTE.call_once(|| tracing::warn!(
                "settings: ignoring taa = 0 to preserve temporal upscaler jitter (LARP_ALLOW_TAA_OFF=1 to override)"
            ));
            return Some(self.own.filter(|&v| v > 0.0).unwrap_or(1.0));
        }
        value
    }

    /// A value as the file would have it.
    fn text(&self, v: f64) -> String {
        if self.def.target == Target::TextureBias {
            return self.def.choices.iter().find(|c| c.value == v).map_or_else(|| v.to_string(), |c| c.text.into());
        }
        if self.def.target == Target::ColorFilter {
            return format!("{}%", (v * 1000.0).round() / 1000.0);
        }
        match (self.def.choices.iter().find(|c| (c.value - v).abs() < 1e-4), self.def.target) {
            (_, Target::VramLimit) => if v <= 0.0 { "off".into() } else { format!("{v:.0}") },
            (Some(c), _) => c.text.into(),
            (None, Target::PanelScale | Target::MenuScale | Target::OverlayOpacity | Target::MenuOpacity | Target::PanelOpacity) => format!("{}%", (v * 100.0).round()),
            (None, Target::OutputSize { .. }) => {
                let (w, h) = size_of(v);
                format!("{w}x{h}")
            }
            _ => format!("{}", (v * 1000.0).round() / 1000.0),
        }
    }
}

struct State {
    // What the first-person shortcut restores, even after getting out.
    last_view: Option<usize>,
    buttons: controller::Buttons,
    path: PathBuf,
    /// Why nothing of what stands in the file counts.
    unread: Option<String>,
    opts: Vec<Opt>,
    /// The size of the pictures the engine makes, once its first settings are current.
    output: Option<(u32, u32)>,
    /// What of the engine's own the player changed, and the engine has not heard of.
    changed: Vec<&'static str>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static SAVE: Mutex<()> = Mutex::new(());

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- The file and the environment ---------------------------------------------------------------------------------------------------------

/// The choice of `of` with this text, or with this number; `Some(None)`: `default`; none: it has no such choice.
fn choice(of: &Setting, text: &str) -> Option<Option<usize>> {
    if text.eq_ignore_ascii_case("default")
        || (of.target == Target::UpscalerScale && text.eq_ignore_ascii_case("auto"))
    {
        return Some(None);
    }
    // The old sharpness switch says "1" for sharp, and numeric offsets
    // must neither round to a preset nor name an internal automatic mode.
    if matches!(of.target, Target::TextureSharpness | Target::TextureBias) {
        let value = meant(of, text)?;
        return of.choices.iter().position(|c| c.value == value).map(Some);
    }
    if matches!(of.target, Target::MenuOpacity | Target::PanelOpacity) {
        // Accept the same spellings as #455 without rounding an off-grid INI value to a preset.
        let value = percentage(text, 0.4, 1.0)?;
        return of.choices.iter().position(|c| (c.value - value).abs() < 1e-6).map(Some);
    }
    let text = match of.target {
        Target::AnisotropicFiltering if matches!(text.to_ascii_lowercase().as_str(), "on" | "true" | "yes" | "1") => "16x",
        Target::AnisotropicFiltering if matches!(text.to_ascii_lowercase().as_str(), "false" | "no") => "off",
        Target::PanelSide if text.eq_ignore_ascii_case("top-left") => "left",
        Target::PanelSide if text.eq_ignore_ascii_case("top-right") => "right",
        Target::Upscaler if ["taa", "native"].iter().any(|s| text.eq_ignore_ascii_case(s)) => "off",
        _ => text,
    };
    of.choice_index(text).map(Some)
}

/// A part of the whole: "75%", "0.75".
fn part(text: &str, from: f64, to: f64) -> Option<f64> {
    let part = match text.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f64>().ok()? / 100.0,
        None => text.parse().ok()?,
    };
    (from..=to).contains(&part).then_some(part)
}

// Main accepts ratios, percentages and whole-number percentages.
fn percentage(text: &str, low: f64, high: f64) -> Option<f64> {
    part(text, low, high).or_else(|| {
        let v = text.parse::<f64>().ok()? / 100.0;
        (low..=high).contains(&v).then_some(v)
    })
}

fn percent(text: &str, low: f64, high: f64) -> Option<f64> {
    let fraction = percentage(text, low, high)?;
    Some((fraction * 100.0).round() / 100.0)
}

#[path = "../../../../../crates/larp-hle/src/settings/legacy.rs"]
mod legacy;
#[path = "../../../../../crates/larp-gpu/src/vram/limit.rs"]
mod limit;
use limit::vram_mib;

/// What the text of an option's environment variable means.
fn meant(of: &Setting, text: &str) -> Option<f64> {
    let text = text.trim();
    let word = text.to_ascii_lowercase();
    match of.target {
        // The environment names a multiplier, not the number of extra
        // pictures stored by the renderer. Keep the old 1 (on) alias.
        // Matches Sinkleberg's numeric spelling in #701 (59e857ef).
        Target::FrameGeneration => match word.as_str() {
            "off" | "false" | "no" => Some(0.0),
            "on" | "true" | "yes" => Some(1.0),
            _ => {
                if let Ok(n) = word.parse::<f64>() {
                    return match n {
                        0.0 | 1.0 => Some(n),
                        n if n >= 2.0 => of.choices.iter().find(|c| c.value + 1.0 == n).map(|c| c.value),
                        _ => None,
                    };
                }
                of.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text)).map(|c| c.value)
            }
        },
        // The desktop sends "default" for NVIDIA default. In the file
        // "default" resets the override, so that choice is spelled "nvidia".
        Target::RayReconstructionPreset if word == "default" => Some(larp_game::settings::RR_NVIDIA_DEFAULT),
        Target::Field { .. } if of.key == "frame_rate" && matches!(word.as_str(), "auto" | "sync") =>
            choice(of, text).flatten().map(|i| of.choices[i].value),
        // (Any rate, not only those of the menus.)
        Target::Field { .. } => text.parse::<u32>().ok().filter(|n| (1..=1000).contains(n)).map(f64::from),
        // The legacy environment switch uses 1 for Full, unlike the INI.
        Target::PerfOverlay => match word.as_str() {
            "0" | "off" | "false" | "no" => Some(0.0),
            "mini" | "small" | "simple" => Some(1.0),
            "1" | "on" | "true" | "yes" | "full" | "2" => Some(2.0),
            _ => None,
        },
        Target::PanelPosition => of.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text)).map(|c| c.value),
        Target::PanelScale => percent(text, 0.5, 2.5),
        Target::MenuScale => percent(text, 0.75, 1.15),
        Target::OverlayOpacity | Target::MenuOpacity | Target::PanelOpacity => percent(text, 0.4, 1.0),
        Target::PanelKey(_) => of.choice_index(text).map(|i| of.choices[i].value),
        Target::HdrPaperWhite => text.parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n.clamp(80.0, 500.0)),
        Target::AnisotropicFiltering if let Ok(n) = text.parse::<u32>() && n > 1 => Some(n.min(16) as f64),
        Target::AnisotropicFiltering => choice(of, text).flatten().map(|i| of.choices[i].value),
        Target::VramLimit => vram_mib(&word),
        Target::Sharpening if word == "off" => Some(0.0),
        Target::Sharpening => part(text, 0.0, 1.0),
        Target::Sharpener => choice(of, text).flatten().map(|i| of.choices[i].value),
        Target::FrameWarpReach => crate::render::framewarp::parse_reach_env(text).map(f64::from),
        Target::DrawScale => part(text, 0.2, 1.5),
        Target::TextureSharpness => crate::render::samplers::parse_texture_sharpness(text).map(f64::from),
        Target::TextureBias => match word.as_str() {
            "off" | "0" | "0.0" | "default" => Some(0.0),
            "auto" => Some(MIP_BIAS_AUTO),
            "auto-soft" | "auto_soft" => Some(MIP_BIAS_AUTO_SOFT),
            _ => text.parse::<f64>().ok().filter(|v| (-16.0..=16.0).contains(v)),
        },
        Target::OutputSize { .. } if word == "auto" => crate::system::window::first_screen().map(|(w, h)| listed(w, h)).map(|(w, h)| size(w, h)),
        Target::CrowdDensity | Target::TrafficDensity => part(text, 0.0, 1.5),
        Target::ColorFilter | Target::Exposure if matches!(word.as_str(), "off" | "default") => Some(0.0),
        Target::ColorFilter => {
            // Bare fractions include 1 (full correction). An explicit 1% always means one percent.
            let percent = match text.strip_suffix('%') {
                Some(n) => n.trim().parse::<f64>().ok()?,
                None => {
                    let n = text.parse::<f64>().ok()?;
                    if n <= 1.0 { n * 100.0 } else { n }
                }
            };
            (0.0..=100.0).contains(&percent).then_some(percent)
        }
        Target::Exposure => text.parse::<f64>().ok().filter(|v| (-2.0..=2.0).contains(v)),
        Target::DisplayMode => match word.as_str() {
            "windowed" | "window" | "0" => Some(0.0),
            "borderless" | "borderless-fullscreen" | "borderless_fullscreen" | "fullscreen" | "exclusive" | "1" => Some(1.0),
            _ => None,
        },
        _ => match (choice(of, text).flatten(), word.as_str()) {
            (Some(i), _) => Some(of.choices[i].value),
            (None, "off" | "false" | "no") => Some(0.0),
            (None, "on" | "true" | "yes") => Some(1.0),
            _ => None,
        },
    }
}

fn environment(of: &Setting) -> Option<f64> {
    // Auto can resolve to an ini size even when no display mode was reported.
    if of.at_launch() && let Some(target) = crate::ultrawide::ultrawide_target() {
        return Some(size(target.output.0, target.output.1));
    }
    let mut name = of.env?;
    let text = if of.target == Target::AnisotropicFiltering {
        if let Ok(text) = std::env::var("LARP_ANISO") {
            // The old Native override is a minimum texel count, even for 1.
            return text.trim().parse::<u32>().ok().map(|n| n.min(16) as f64).or_else(|| meant(of, &text));
        }
        name = "LARP_ANISO_16";
        std::env::var(name).ok()?
    } else {
        std::env::var(name).ok()?
    };
    let value = meant(of, &text);
    if value.is_none() {
        tracing::warn!("settings: {name}={text} is nothing {} can be; the file counts", of.key);
    }
    value
}

fn native_key(key: &str) -> &str {
    if key == "rr_preset" { "ray_reconstruction_preset" } else { legacy::legacy_alias(key).unwrap_or(key) }
}

/// Whether `key` is an old name whose new one is in `file` too. The new one counts then, wherever it stands, as with Normal.
/// (`antilag2` keeps its own rule: the last line counts, and saving renames it.)
fn outdated(file: &file::File, key: &str) -> bool {
    key != "antilag2" && legacy::legacy_alias(key).is_some_and(|new| file.entries().any(|e| e.key == new))
}

/// The options as `file` has them. Of a key that stands there twice the last value counts that is one.
fn options(path: &Path, file: &file::File) -> Vec<Opt> {
    let shared = std::env::var_os("VODKA_NATIVE_SHARED_SETTINGS").is_some_and(|v| v == "1");
    options_for(path, file, shared)
}

fn options_for(path: &Path, file: &file::File, shared: bool) -> Vec<Opt> {
    let mut opts: Vec<_> = SETTINGS.iter().map(|def| Opt { def, pick: None, started: None, custom: None, profile: None, env: environment(def), own: None }).collect();
    for line in file.strays() {
        tracing::warn!("settings: {} line {line}: no `key = value`", path.display());
    }
    for e in file.entries() {
        let at = format!("{} line {}", path.display(), e.line);
        if outdated(file, e.key) {
            continue;
        }
        let key = native_key(e.key);
        let Some(o) = opts.iter_mut().find(|o| o.def.key == key) else {
            if controller::known(e.key) {
                continue;
            }
            if before::says(e.key, e.value) == before::Says::Unknown {
                tracing::warn!("settings: {at}: nobody knows `{}`", e.key);
            }
            continue;
        };
        if matches!(o.def.target, Target::FrameWarpReach | Target::VramLimit | Target::ColorFilter | Target::Exposure) {
            if e.value.eq_ignore_ascii_case("default") {
                o.pick = None;
                o.custom = None;
            } else if let Some(value) = meant(o.def, e.value) {
                // Warp validates in f32. Recover the exact catalog entry for
                // values like 1.9 before falling back to a custom position.
                o.pick = o.def.choices.iter().position(|c| {
                    c.value == value || (o.def.target == Target::FrameWarpReach && c.value as f32 == value as f32)
                });
                o.custom = o.pick.is_none().then_some(value);
            } else {
                tracing::warn!("settings: {at}: invalid {} value `{}`", e.key, e.value);
            }
            continue;
        }
        // Normal stores sharpness as 0/1/2. Native's original switch uses 1 for Sharp.
        let selected = if shared && o.def.target == Target::TextureSharpness {
            o.def.choice_index(e.value).map(Some).or_else(|| choice(o.def, e.value))
        } else {
            choice(o.def, e.value)
        };
        match selected {
            // (The size of the picture is given at the start of the program.)
            Some(pick) if o.def.at_launch() => {
                if pick.is_some() {
                    tracing::warn!("settings: {at}: {} is given by {}, not here", e.key, o.def.env.unwrap_or_default());
                }
            }
            Some(pick) => (o.pick, o.custom) = (pick, None),
            None if o.def.target == Target::TextureBias => {
                if let Some(v) = meant(o.def, e.value) {
                    (o.pick, o.custom) = (None, Some(v));
                } else {
                    tracing::warn!("settings: {at}: {} needs off, auto, auto-soft or a number from -16 to 16, got {}", e.key, e.value);
                }
            }
            None => tracing::warn!("settings: {at}: {} is one of {}, not `{}`", e.key, file::values(o.def), e.value),
        }
    }
    opts
}

/// The desktop supplies defaults, never locked choices. Native settings.ini overrides
/// them, and a direct LARP_PANEL_KEY still wins. Validate each code against its own list.
fn shortcut_defaults(opts: &mut [Opt], defaults: [u8; 3]) {
    for (key, vk) in KEYS.into_iter().zip(defaults) {
        let Some(o) = opts.iter_mut().find(|o| o.def.key == key) else { continue };
        o.profile = o.def.choices.iter().position(|c| c.value == f64::from(vk));
    }
    // As on main (skuzadev, 274bf1a8), a duplicate must never lock the player out.
    // Keep the file intact and make the menu show the same fallback that input uses.
    let panel = opts.iter().find(|o| o.def.key == "panel_key").map(|o| o.shortcut(o.pick));
    if let Some(menu) = opts.iter_mut().find(|o| o.def.key == "menu_key")
        && Some(menu.shortcut(menu.pick)) == panel
    {
        // Recover for this run only. Default must still select the desktop
        // key after the player moves the overlay away from it.
        menu.pick = menu.def.choice_index("f10");
        tracing::warn!("settings: overlay shortcut conflicts with settings, restoring F10");
    }
}

fn check_shortcut(opts: &[Opt], o: &Opt, pick: Option<usize>) -> Result<(), String> {
    let vk = o.shortcut(pick);
    if vk == o.shortcut(o.pick) {
        return Ok(());
    }
    let other = match o.def.key {
        "panel_key" => "menu_key",
        "menu_key" => "panel_key",
        _ => return hustler_input::mnk::check_shortcut(vk),
    };
    if opts.iter().any(|other_opt| other_opt.def.key == other && other_opt.shortcut(other_opt.pick) == vk) {
        return Err("The menu and overlay need different keys.".into());
    }
    hustler_input::mnk::check_shortcut(vk)
}

/// What `file` sets of the earlier program's options that there is nothing for here yet, as it has them.
fn not_yet(file: &file::File) -> Vec<String> {
    let set = file.entries().filter(|e| !controller::known(e.key) && before::says(e.key, e.value) == before::Says::NotYet);
    set.map(|e| format!("{} = {}", e.key, e.value)).collect()
}

/// How long somebody else may have the file for himself.
const PATIENCE: Duration = Duration::from_secs(3);

fn read(path: &Path) -> std::io::Result<Option<String>> {
    match Patience::of(PATIENCE).with(|| larp_core::text::read(path)) {
        Ok(text) if text.contains('\0') => Err(std::io::Error::other("it has bytes that are no text")),
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Puts `text` in the place of the file, which still has to say `before` (nothing: there is none). Either all of it is there afterwards or nothing
/// has changed.
fn write(path: &Path, before: Option<&str>, text: &str) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let new = path.with_extension(format!("ini.{}.{}.new", std::process::id(), NEXT.fetch_add(1, Relaxed)));
    let mut file = std::fs::File::create_new(&new)?;
    let done = (|| {
        std::io::Write::write_all(&mut file, text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        Patience::of(PATIENCE).with(|| {
            if read(path)?.as_deref() != before {
                return Err(std::io::Error::other("somebody else changed it meanwhile"));
            }
            std::fs::rename(&new, path)
        })
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

/// Writes what is chosen for one option into the file. One after the other, and each what is chosen by then: of two changes in quick succession the last
/// one stands there.
fn keep_chosen(path: &Path, of: &'static Setting) -> Result<(), String> {
    let _one = SAVE.lock().unwrap_or_else(PoisonError::into_inner);
    let value = state().as_ref().and_then(|s| {
        let o = s.opts.iter().find(|o| o.def.key == of.key)?;
        o.custom.map(|v| o.text(v)).or_else(|| o.pick.map(|i| of.choices[i].text.to_owned()))
    });
    let kept = keep(path, of, value.as_deref().unwrap_or("default"));
    kept.map_err(|e| format!("it counts until the game ends; it is not kept: {e}"))
}

/// Writes a value for one option into the file, as it is by now.
fn keep(path: &Path, of: &Setting, value: &str) -> std::io::Result<()> {
    let before = read(path)?;
    let mut file = file::File::parse(&before.clone().unwrap_or_else(file::default_text));
    file.set(of.key, value, of.page);
    write(path, before.as_deref(), &file.text())
}

// Match the Normal startup report before shortcut recovery or profile
// defaults change any selections. Provider availability is not known yet.
fn startup_report(opts: &[Opt], patched: Option<crate::ultrawide::UltrawideTarget>) -> crate::session::Settings {
    let mut report = crate::session::Settings::default();
    for o in opts {
        let key = o.def.key;
        if o.def.at_launch() {
            if let Some(v) = o.env {
                // Use the same fallback as the back-buffer budget and the title block.
                let requested = size_of(v);
                let (w, h) = run_size(requested, patched);
                let source = if patched.is_some() { "the ultrawide patch" } else { "LARP_RESOLUTION" };
                report.output = Some(if (w, h) == requested {
                    format!("{w}x{h} from {source}")
                } else {
                    format!("{w}x{h} (requested {}x{} via {source})", requested.0, requested.1)
                });
            }
            continue;
        }
        report.total += 1;
        if let Some(value) = o.custom.map(|v| startup_text(o, v)).or_else(|| o.pick.map(|i| o.def.choices[i].text.to_owned())) {
            report.saved.push(format!("{key}={value}"));
        }
        if let (Some(v), Some(name)) = (o.env, o.def.env) {
            let name = if o.def.target == Target::AnisotropicFiltering && std::env::var("LARP_ANISO").is_err() {
                "LARP_ANISO_16"
            } else { name };
            report.fixed.push(format!("{key}={} ({name})", startup_text(o, v)));
        }
    }
    report
}

// Custom values near a preset must not be logged as that preset.
fn startup_text(o: &Opt, v: f64) -> String {
    if let Some(preset) = o.def.choices.iter().find(|c| c.value == v) {
        return preset.text.into();
    }
    match o.def.target {
        Target::ColorFilter => format!("{v}%"),
        Target::FrameWarpReach | Target::TextureSharpness | Target::Sharpening => (v as f32).to_string(),
        _ => v.to_string(),
    }
}

fn desktop_report(report: &mut crate::session::Settings, opts: &[Opt]) {
    for o in opts {
        if o.pick.is_none() && o.custom.is_none() && o.env.is_none() && let Some(i) = o.profile {
            report.desktop.push(format!("{}={}", o.def.key, o.def.choices[i].text));
        }
    }
}

/// Reads the player's settings (a file with every option at its default is written if there is none) and tells everybody of ours. Once, before the
/// engine is changed.
pub fn load(path: PathBuf) {
    let mut unread = None;
    let text = match read(&path) {
        Ok(Some(text)) => text,
        Ok(None) => {
            let text = file::default_text();
            if let Err(e) = write(&path, None, &text) {
                tracing::warn!("settings: {} is not written: {e}", path.display());
            }
            text
        }
        Err(e) => {
            tracing::warn!("settings: {} is not read, everything is as if nothing were set: {e}", path.display());
            unread = Some(format!("settings.ini was not read, and nothing in it counts until the next start: {e}"));
            String::new()
        }
    };
    let file = file::File::parse(&text);
    let mut opts = options(&path, &file);
    let mut report = startup_report(&opts, crate::ultrawide::ultrawide_target());
    let defaults = desktop::keys().and_then(|keys| keys.read().ok()).map_or([UNSET; 3], |[a, b, c, _]| [a, b, c]);
    shortcut_defaults(&mut opts, defaults);
    if let Some(mode) = desktop::keys().and_then(|keys| keys.overlay())
        && let Some(o) = opts.iter_mut().find(|o| o.def.target == Target::PerfOverlay)
    {
        o.profile = o.def.choices.iter().position(|c| c.value == f64::from(mode));
    }
    if let Some(keys) = desktop::keys() {
        appearance_defaults(&mut opts, keys.appearance());
        hdr_defaults(&mut opts, keys.hdr());
        frame_rate_default(&mut opts, keys.frame_rate());
        camera_defaults(&mut opts, keys.camera());
        scaled_defaults(&mut opts, WORLD, keys.world());
        scaled_defaults(&mut opts, PICTURE, keys.picture());
        scaled_defaults(&mut opts, WARP, keys.warp());
        scaled_defaults(&mut opts, EFFECTS, keys.effects());
        neural_defaults(&mut opts, keys.neural());
        scaled_defaults(&mut opts, IMAGE_QUALITY, keys.image_quality());
        scaled_defaults(&mut opts, LATENCY, keys.latency());
        scaled_defaults(&mut opts, GENERATION, keys.generation());
        raw::profile(&mut opts, keys.raw_reflections());
        rain_profile(&mut opts, keys.rain_fix());
        if let Some(o) = opts.iter_mut().find(|o| o.def.target == Target::ShadowSmoothing) {
            o.profile = keys.shadow_smoothing().map(usize::from);
        }
        stick_defaults(&mut opts, keys.sticks());
        edge_defaults(&mut opts, keys.edge());
        touch_defaults(&mut opts, keys.touch());
        scaled_defaults(&mut opts, DUALSENSE, keys.dualsense());
        if let Some(alerts) = keys.alerts()
            && let Some(o) = opts.iter_mut().find(|o| o.def.target == Target::PerfAlerts)
        {
            o.profile = o.def.choices.iter().position(|c| c.value == f64::from(alerts));
        }
    }
    for o in &mut opts {
        o.started = o.pick;
        if o.def.target == Target::ShadowSmoothing {
            o.started = SMOOTH.get().copied().map(usize::from).or(o.started);
        }
    }
    let not_yet = not_yet(&file);
    if !not_yet.is_empty() {
        tracing::info!("settings: set for the program before this one, and nothing here does it yet: {}", not_yet.join(", "));
    }
    desktop_report(&mut report, &opts);
    report.report(&path);
    raw::load(&opts);
    opts.iter().for_each(tell);
    apply_interval(&opts, crate::system::window::refresh());
    let hdr = opts.iter().find(|o| o.def.target == Target::Hdr).and_then(Opt::value) == Some(1.0);
    hdr_refresh::STARTUP.start(hdr, std::env::var("LARP_HDR_REFRESH").ok().as_deref());
    let buttons = controller::Buttons::load(&file, desktop::keys().and_then(|keys| keys.buttons()));
    buttons.publish();
    *state() = Some(State { last_view: None, buttons, path, unread, opts, output: None, changed: Vec::new() });
}

fn rain_profile(opts: &mut [Opt], value: Option<bool>) {
    if let Some(o) = opts.iter_mut().find(|o| o.def.target == Target::RainFix) {
        o.profile = value.map(usize::from);
    }
}

/// What the player should know of the file.
pub(crate) fn trouble() -> Option<String> {
    state().as_ref()?.unread.clone()
}

// ---- What is ours -------------------------------------------------------------------------------------------------------------------------

/// Tells who has to know of an option that is not only a field of the engine's settings.
fn tell(o: &Opt) {
    let value = o.value();
    match o.def.target {
        // (The engine counts its time by the field; how long a frame really takes is the renderer's.)
        Target::Field { .. } if o.by_screen() => {
            let refresh = crate::system::window::refresh();
            let most = below(refresh);
            match refresh {
                Some(hz) => tracing::info!("settings: frame_rate = auto: the screen shows {hz} pictures a second, the game makes at most {most}"),
                None => tracing::warn!("settings: frame_rate = auto: nobody knows how many pictures a second the screen shows; at most {most}"),
            }
            crate::render::frames::limit(Some(most));
        }
        Target::Field { .. } if o.def.key == "frame_rate" && !o.by_interval() => crate::render::frames::limit(o.given(None).map(|v| v.round() as u32)),
        Target::Field { .. } if o.def.key == crate::scale::KEY => {
            crate::scale::choose(o.pick.or(o.profile).map(|index| o.def.choices[index].text));
        }
        Target::DisplayMode => crate::system::window::covers(value != Some(0.0)),
        Target::Hdr => crate::render::hdr::enable(value == Some(1.0)),
        Target::HdrPaperWhite => crate::render::hdr::set_white(value.map(|v| v as f32)),
        Target::FramePacing => crate::render::frames::evenly(value != Some(0.0)),
        Target::VSync => crate::render::frames::wait_refreshes(value.map_or(0, |v| v as u32)),
        // Like the upscaler, this lives outside the settings block and requests its own frame reset.
        Target::FullReflections => engine::reflections::choose(value == Some(1.0)),
        Target::AnisotropicFiltering => crate::render::samplers::filtering(value.unwrap_or(16.0) as u32),
        // LARP_RAIN_FIX is the launcher's fallback, so it must not lock the F10 override.
        Target::RainFix => engine::rain::set(value.map(|v| v != 0.0)),
        Target::TextureDetail => engine::leave_out_levels(value.unwrap_or(0.0) as u32),
        Target::PanelSide | Target::PanelPosition | Target::PanelScale | Target::MenuScale | Target::OverlayOpacity | Target::MenuOpacity | Target::PanelOpacity => {
            crate::panels::restyle();
        }
        Target::StickSensitivity(stick) => hustler_input::sticks::set_sensitivity(stick, value.unwrap_or(1.0)),
        Target::StickCurve(stick) => hustler_input::sticks::set_quadratic(stick, value == Some(1.0)),
        Target::EdgeButton(button) => hustler_input::edge::set(button, value.unwrap_or(0.0) as u8),
        Target::Touch(key) => hustler_input::touchpad::set(key, value.map(|v| v as f32)),
        Target::DualSense(key) => hustler_input::dualsense::set(key, value.map(|v| v as f32)),
        Target::PerfOverlay => crate::panels::set_overlay(value.unwrap_or(0.0) as u8),
        Target::PerfAlerts => crate::panels::set_alerts(value.unwrap_or(1.0) as u8),
        Target::PanelKey(_) => {
            let vk = o.shortcut(o.pick);
            match o.def.key {
                "menu_key" => {
                    hustler_input::mnk::set_menu_key(vk);
                    if let Some(keys) = desktop::keys() {
                        let _ = keys.report(vk);
                    }
                }
                "panel_key" => hustler_input::mnk::set_panel_key(vk),
                "first_person_key" => hustler_input::mnk::set_first_person_key(vk),
                _ => unreachable!(),
            }
        }
        Target::TextureSharpness => crate::render::samplers::ask_texture_sharpness(value.unwrap_or(0.0) as u32),
        Target::TextureBias => crate::render::mip_bias::ask(value.unwrap_or(0.0)),
        Target::FirstPerson => engine::first_person::set(value.unwrap_or_default() as u8),
        Target::FirstPersonFov => engine::view_angle::set(value.map(|v| v as f32).filter(|&v| v > 0.0)),
        Target::CrowdDensity => engine::crowds::set_people(value.map(|v| v as f32)),
        Target::TrafficDensity => engine::crowds::set_cars(value.map(|v| v as f32)),
        Target::ScreenEffect(effect) => engine::effects::keep(effect, value.map_or(effect.by_default(), |v| v != 0.0)),
        Target::ColorFilter => crate::render::screen::set_color_filter(value.map(|percent| percent / 100.0)),
        Target::Exposure => crate::render::screen::set_exposure_ev(value),
        Target::FrameWarp => crate::render::framewarp::enable(value == Some(1.0)),
        Target::FrameWarpReach => crate::render::framewarp::set_reach(value.map(|v| v as f32)),
        Target::FrameGeneration => streamline::generate(value),
        Target::FrameGenerator => framegen::choose(value),
        Target::NeuralRendering => nr::choose(value == Some(1.0)),
        Target::NeuralRenderingScale => nr::choose_scale(value),
        Target::NeuralTuning(_) => nr::configure(o.def.key, value),
        Target::Upscaler => dlss::choose(value),
        Target::RayReconstruction => dlss::choose_rr(value),
        Target::RayRegeneration => crate::render::rr::amd::choose(value),
        Target::RayReconstructionPreset => dlss::choose_rr_preset(value),
        Target::Sharpening => sharpen::ask(value.unwrap_or(0.2)),
        Target::Sharpener => sharpen::ask_mode(value.unwrap_or(0.0) as u32),
        Target::UpscalerScale => dlss::choose_scale(value),
        Target::Reflex => streamline::hold_back(value),
        Target::AntiLag => crate::render::antilag::set(value == Some(1.0)),
        Target::VramLimit => crate::render::card::set_vram_limit_mb(value.map(|v| v.round() as u64).filter(|&mb| mb >= 512)),
        _ => {}
    }
}

/// So many frames a second are just below what the screen shows: a screen of variable refresh shows each when it is there, and none waits for the
/// screen. (`refresh - refresh * refresh / 3600`, as Reflex has it; the earlier layer's rule too.)
fn below(refresh: Option<u32>) -> u32 {
    refresh.map_or(60, |hz| hz - (hz * hz).div_ceil(3600).min(hz / 2))
}

// The title sees a fixed 60 Hz mode. Resolve Sync to the same positive
// rate in both clocks so a faster display cannot outrun the game timer.
fn interval_rate(opts: &[Opt], refresh: Option<u32>) -> Option<u32> {
    if !opts.iter().any(Opt::by_interval) { return None; }
    let interval = opts.iter().find(|o| o.def.key == "sync_interval")
        .and_then(|o| o.value().or(o.own))
        .filter(|n| (1.0..=4.0).contains(n))
        .unwrap_or(1.0) as u32;
    let hz = refresh.filter(|&n| n != 0).unwrap_or(60);
    Some((hz / interval).max(1))
}

fn apply_interval(opts: &[Opt], refresh: Option<u32>) -> Option<u32> {
    let rate = interval_rate(opts, refresh)?;
    crate::render::frames::limit(Some(rate));
    Some(rate)
}

/// The window is on a screen that shows another number of pictures a second than before.
pub(crate) fn screen_changed() {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let Some(o) = s.opts.iter().find(|o| o.by_screen() || o.by_interval()) else { return };
    tell(o);
    apply_interval(&s.opts, crate::system::window::refresh());
    // (Before its first settings the engine has none to change: those get it.)
    if s.output.is_some() {
        s.changed.push(o.def.key);
        CHANGED.store(true, Release);
    }
}

pub(crate) fn held_for_raw(key: &str) -> Option<&'static str> {
    let target = match key {
        "upscaler" => Target::Upscaler,
        "ray_reconstruction" => Target::RayReconstruction,
        _ => return None,
    };
    if !raw::held(target) { return None; }
    Some(raw::hold_reason(&state().as_ref()?.opts))
}

fn wanted(target: Target) -> Option<f64> {
    state().as_ref()?.opts.iter().find(|o| o.def.target == target)?.value()
}

// VODKA Continued, 2026-12-29. Do not attribute a session to a pending restart choice.
fn observed_choice(o: &Opt) -> Option<String> {
    let value = if matches!(o.def.when, When::Start(_)) {
        o.env.or_else(|| o.started.or(o.profile).map(|i| o.def.choices[i].value))
    } else {
        o.value()
    }?;
    Some(startup_text(o, value))
}

static VRAM_REVISION: AtomicU64 = AtomicU64::new(0);

pub(crate) fn vram_revision() -> u64 {
    VRAM_REVISION.load(Acquire)
}

fn affects_vram(key: &str) -> bool {
    matches!(key, "vram_limit" | "upscaler" | "upscaler_mode" | "scaling_mode" | "ray_reconstruction" | "ray_regeneration"
        | "frame_generation" | "frame_generator" | "texture_detail" | "frame_warp" | "neural_rendering"
        | "neural_rendering_scale" | "neural_rendering_passes" | "bvh_quality" | "vehicle_max_texture_quality")
}

pub(crate) fn vram_choices(revision: u64) -> Option<(PathBuf, (u32, u32), std::collections::BTreeMap<&'static str, String>)> {
    let guard = STATE.try_lock().ok()?;
    let s = guard.as_ref()?;
    if revision != vram_revision() {
        return None;
    }
    let output = s.output?;
    let values = s.opts.iter().filter_map(|o| Some((o.def.key, observed_choice(o)?))).collect();
    Some((s.path.with_file_name("vram-observed.json"), output, values))
}

// AMD can prepare pipelines before the settings manager starts. Freeze just
// this preference first, so the worker and the game choose the same program.
static SMOOTH: OnceLock<bool> = OnceLock::new();

fn lamp_choice(text: &str, profile: Option<bool>) -> bool {
    let def = SETTINGS.iter().find(|s| s.target == Target::ShadowSmoothing).unwrap();
    let file = file::File::parse(text);
    let saved = file.entries().filter(|e| e.key == def.key).filter_map(|e| choice(def, e.value)).last().flatten();
    saved.map(|i| def.choices[i].value != 0.0).or(profile).unwrap_or(true)
}

pub(crate) fn start_shadows(path: &Path) {
    SMOOTH.get_or_init(|| {
        let def = SETTINGS.iter().find(|s| s.target == Target::ShadowSmoothing).unwrap();
        if let Some(value) = environment(def) {
            return value != 0.0;
        }
        let text = read(path).ok().flatten().unwrap_or_default();
        lamp_choice(&text, desktop::keys().and_then(|keys| keys.shadow_smoothing()))
    });
}

pub(crate) fn smooth_shadows() -> bool {
    SMOOTH.get().copied().unwrap_or(true)
}

/// Whether one of the engine's effects of the screen stays.
pub fn screen_effect_kept(effect: ScreenEffect) -> bool {
    wanted(Target::ScreenEffect(effect)).map_or(effect.by_default(), |v| v != 0.0)
}

/// Use the same settled size for the early budget and every settings block.
pub fn output() -> Option<(u32, u32)> {
    let guard = state();
    let given = guard.as_ref()?.opts.iter().find(|o| o.def.at_launch())?.value()?;
    Some(run_size(size_of(given), crate::ultrawide::ultrawide_target()))
}

fn run_size((w, h): (u32, u32), patched: Option<crate::ultrawide::UltrawideTarget>) -> (u32, u32) {
    match patched {
        Some(target) => target.output,
        None if title_lists(w, h) => (w, h),
        None => listed(w, h),
    }
}

fn listed(w: u32, h: u32) -> (u32, u32) {
    let fits = TITLE_SIZES.iter().copied().filter(|&(lw, lh)| lw <= w && lh <= h);
    fits.max_by_key(|&(lw, lh)| u64::from(lw) * u64::from(lh)).unwrap_or((1280, 720))
}

/// Cycle the effective mode. An environment override lasts only for the
/// session. Otherwise Off means default unless a desktop default would
/// turn the panel back on at the next launch.
fn advance_overlay(o: &mut Opt) -> bool {
    let next = (o.value().unwrap_or(0.0) as usize + 1) % o.def.choices.len();
    if let Some(env) = &mut o.env {
        *env = o.def.choices[next].value;
        return false;
    }
    o.pick = (next != 0 || o.profile.unwrap_or(0) != 0).then_some(next);
    true
}

/// Called on the panel thread. Release the settings lock before doing I/O.
/// A failed write still leaves the live mode in effect for the next press.
pub(crate) fn cycle_overlay() -> Result<(), String> {
    let (path, def) = {
        let mut guard = state();
        let s = guard.as_mut().ok_or("there are no settings")?;
        let o = s.opts.iter_mut().find(|o| o.def.target == Target::PerfOverlay).ok_or("no performance overlay")?;
        let save = advance_overlay(o);
        tell(o);
        if !save {
            return Ok(());
        }
        (s.path.clone(), o.def)
    };
    keep_chosen(&path, def)
}

fn stick_defaults(opts: &mut [Opt], values: [u8; 4]) {
    for ((key, unit), value) in STICKS.into_iter().zip(values) {
        if let Some(o) = opts.iter_mut().find(|o| o.def.key == key) {
            o.profile = o.def.choices.iter().position(|c| (c.value * f64::from(unit)).round() == f64::from(value));
        }
    }
}

fn edge_defaults(opts: &mut [Opt], values: [u8; 4]) {
    for (key, value) in EDGE.into_iter().zip(values) {
        if let Some(o) = opts.iter_mut().find(|o| o.def.key == key) {
            o.profile = o.def.choices.iter().position(|c| c.value == f64::from(value));
        }
    }
}

fn touch_defaults(opts: &mut [Opt], values: [u8; TOUCH.len()]) {
    scaled_defaults(opts, TOUCH, values);
}

fn scaled_defaults<const N: usize>(opts: &mut [Opt], fields: [(&str, u8); N], values: [u8; N]) {
    for ((key, unit), value) in fields.into_iter().zip(values) {
        if let Some(o) = opts.iter_mut().find(|o| o.def.key == key) {
            o.profile = o.def.choices.iter().position(|c| (c.value * f64::from(unit)).round() == f64::from(value));
        }
    }
}

fn neural_defaults(opts: &mut [Opt], bytes: [u8; NEURAL.len()]) {
    for ((key, unit), code) in NEURAL.into_iter().zip(bytes) {
        if let Some(o) = opts.iter_mut().find(|o| o.def.key == key) {
            o.profile = o.def.choices.iter().position(|c| neural_code(c.value, unit) == code);
        }
    }
}

// Only choices offered by this runtime can become defaults. Saved Native picks
// and environment overrides retain their usual precedence through Opt::value.
fn frame_rate_default(opts: &mut [Opt], fps: Option<u16>) {
    if let Some(o) = opts.iter_mut().find(|o| o.def.key == "frame_rate") {
        o.profile = fps.filter(|&v| v != 0).and_then(|v| o.def.choices.iter().position(|c| c.value == f64::from(v)));
    }
}

fn camera_defaults(opts: &mut [Opt], values: [Option<u8>; CAMERA.len()]) {
    for (key, value) in CAMERA.into_iter().zip(values) {
        if let Some(o) = opts.iter_mut().find(|o| o.def.key == key) {
            o.profile = value.and_then(|v| o.def.choices.iter().position(|c| c.value == f64::from(v)));
        }
    }
}

fn hdr_defaults(opts: &mut [Opt], values: [Option<u16>; HDR.len()]) {
    for (key, value) in HDR.into_iter().zip(values) {
        if let Some(o) = opts.iter_mut().find(|o| o.def.key == key) {
            o.profile = value.and_then(|v| o.def.choices.iter().position(|c| c.value == f64::from(v)));
        }
    }
}

fn appearance_defaults(opts: &mut [Opt], [position, opacity, scale]: [u8; 3]) {
    use Target::*;
    for o in opts {
        let (byte, unit) = match o.def.target {
            PanelPosition => (position, 1.0),
            OverlayOpacity => (opacity, 100.0),
            PanelScale => (scale, 100.0),
            _ => continue,
        };
        o.profile = o.def.choices.iter().position(|c| c.value == f64::from(byte) / unit);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Appearance {
    pub position: u8,
    pub opacity: f32,
    pub menu_opacity: Option<f32>,
    pub panel_opacity: Option<f32>,
    pub scale: f32,
    pub menu: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self { menu_opacity: None, panel_opacity: None, position: 0, opacity: 0.8, scale: 1.0, menu: 1.0 }
    }
}

// The old F9 side sets the default corner when the new setting is
// unselected. Both names use 0 for top left and 1 for top right.
fn appearance_of(opts: &[Opt], preview: Option<(&str, Option<usize>)>) -> Appearance {
    let mut appearance = Appearance::default();
    let side = opts.iter().find(|o| o.def.target == Target::PanelSide);
    for o in opts {
        let pick = match preview {
            Some((key, pick)) if key == o.def.key => pick,
            _ => o.pick,
        };
        let choice = |i: usize| o.def.choices[i].value;
        let value = o.env.or_else(|| pick.or(o.profile).map(choice));
        match o.def.target {
            Target::PanelPosition => {
                appearance.position = o.env.or_else(|| side.and_then(|s| s.env))
                    .or_else(|| pick.map(choice)).or_else(|| side.and_then(Opt::value))
                    .or(value).unwrap_or(0.0) as u8;
            }
            Target::MenuOpacity => appearance.menu_opacity = value.map(|v| v as f32),
            Target::PanelOpacity => appearance.panel_opacity = value.map(|v| v as f32),
            Target::OverlayOpacity => appearance.opacity = value.unwrap_or(0.8) as f32,
            Target::PanelScale => appearance.scale = value.unwrap_or(1.0) as f32,
            Target::MenuScale => appearance.menu = value.unwrap_or(1.0) as f32,
            _ => {}
        }
    }
    appearance
}

pub(crate) fn appearance(preview: Option<(&str, Option<usize>)>) -> Appearance {
    state().as_ref().map(|s| appearance_of(&s.opts, preview)).unwrap_or_default()
}

/// An option as a menu shows it.
pub(crate) struct Shown {
    pub(crate) def: &'static Setting,
    /// What it is if nothing is chosen, if that is known.
    pub(crate) usual: String,
    pub(crate) pick: Option<usize>,
    pub(crate) started: Option<usize>,
    /// A value from the file and the index of the next higher choice.
    pub(crate) custom: Option<(String, usize)>,
    /// An environment variable says it: the value, and which.
    pub(crate) fixed: Option<(String, &'static str)>,
}

pub(crate) fn shown() -> Vec<Shown> {
    let guard = state();
    shown_for(guard.as_ref().map_or(&[], |s| s.opts.as_slice()))
}

fn shown_for(opts: &[Opt]) -> Vec<Shown> {
    let side = opts.iter().find(|o| o.def.target == Target::PanelSide);
    // Visibility follows the requested HDR mode, even before the display switches.
    // Preserve the other mode's saved choices for the next switch.
    let hdr = opts.iter().find(|o| o.def.target == Target::Hdr).and_then(Opt::value) == Some(1.0);
    let all = opts.iter().filter_map(|o| {
        match o.def.key {
            "hdr_peak_brightness" | "hdr_black_level" | "hdr_brightness" | "hdr_paper_white" if !hdr => return None,
            "gamma" if hdr => return None,
            _ => {}
        }
        // Present the legacy left/right choices in the same position selector.
        if o.def.target == Target::PanelSide {
            return None;
        }
        // Availability affects the current session, not the preference.
        // Keep Off and reset accessible. The catalog handles conditional rows.
        let preference = matches!(o.def.target, Target::FrameGenerator | Target::FrameGeneration
            | Target::Reflex | Target::AntiLag
            | Target::Upscaler | Target::UpscalerScale | Target::Sharpener | Target::Sharpening | Target::RayReconstruction)
            || (o.def.target == Target::RayRegeneration && o.value() == Some(1.0));
        if o.def.at_launch() || o.def.ini_only() || (!preference && idle(o.def)) {
            return None;
        }
        let mut usual = o.usual();
        if o.def.target == Target::RainFix && o.profile.is_none() {
            usual = o.text(if engine::rain::default_enabled() { 1.0 } else { 0.0 });
        }
        if let Target::DualSense(key) = o.def.target && o.profile.is_none() {
            use hustler_input::dualsense;
            use larp_game::normal::ControllerOption as C;
            let value = match key {
                C::Connection => Some(f64::from(dualsense::default_connection())),
                C::VibrationStrength => Some(f64::from(dualsense::default_vibration_strength())),
                C::TriggerStrength => Some(f64::from(dualsense::default_trigger_strength())),
                C::AimTrigger | C::ShootTrigger | C::BrakeTrigger | C::GasTrigger => {
                    let shared = opts.iter()
                        .find(|o| o.def.target == Target::DualSense(C::TriggerStrength)).and_then(Opt::value);
                    Some(shared.unwrap_or_else(|| f64::from(dualsense::default_trigger_strength())))
                }
                _ => None,
            };
            if let Some(v) = value {
                usual = o.text(v);
            }
        }
        if matches!(o.def.target, Target::MenuOpacity | Target::PanelOpacity) {
            usual = "Overlay opacity".into();
        }
        let mut fixed = o.env.map(|v| {
            // Sharpening accepts any fraction. Rounding a small positive
            // value to Off would hide the independently editable filter.
            let label = if o.def.target == Target::Sharpening && v as f32 > 0.0 {
                (v as f32).to_string()
            } else {
                o.text(v)
            };
            (label, o.def.env.unwrap_or_default())
        });
        if raw::held(o.def.target) {
            fixed = Some((o.text(1.0), ""));
        }
        if o.def.key == crate::scale::KEY {
            fixed = crate::scale::fixed();
        }
        if o.def.target == Target::PanelPosition && let Some(side) = side {
            if let Some(v) = side.value() {
                usual = o.text(v);
            }
            if fixed.is_none() && let Some(v) = side.env {
                fixed = Some((o.text(v), "LARP_HUD_SIDE"));
            }
        }
        Some(Shown {
            def: o.def,
            usual,
            pick: o.pick,
            started: o.launch_choice(raw::armed()),
            custom: o.custom.map(|v| (o.text(v), o.def.choices.partition_point(|c| c.value < v))),
            fixed,
        })
    });
    all.collect()
}

/// Some preferences are editable even before a provider is ready.
fn idle(of: &Setting) -> bool {
    use Target::*;
    match of.target {
        Reflex => return !streamline::there(),
        AntiLag => return !crate::render::antilag::there(),
        FrameGeneration | FrameGenerator => return !framegen::available(),
        Upscaler | UpscalerScale | Sharpener | Sharpening => return !dlss::any(),
        RayReconstruction | RayReconstructionPreset => return !dlss::rr_there(),
        RayRegeneration => return crate::render::rr::amd::missing().is_some(),
        // The preferences apply before model discovery. F10 reports
        // whether the upscaler and model can actually run this frame.
        NeuralRendering | NeuralRenderingScale | NeuralTuning(_) => return false,
        _ => {}
    }
    false
}

/// The player chooses for an option: one of its choices, or none. It counts at once where that is possible; the file keeps it. An error says why it
/// does not, or that it only counts until the game ends.
pub(crate) fn choose(key: &str, pick: Option<usize>) -> Result<(), String> {
    let (path, def) = take(key, pick)?;
    keep_chosen(&path, def)
}

/// An option gets another value until the game ends, as the file would name it. (For scenes.)
pub(crate) fn try_out(key: &str, value: &str) -> Result<(), String> {
    take(key, named(key, value)?).map(|_| ())
}

/// The choice of an option that the file would name so (none: its default).
pub(crate) fn named(key: &str, value: &str) -> Result<Option<usize>, String> {
    let pick = SETTINGS.iter().find(|def| def.key == key).and_then(|def| choice(def, value));
    pick.ok_or_else(|| format!("no setting is {key} = {value}"))
}

/// The choice counts, as far as that is possible at once. The file, and the option it is.
fn take(key: &str, pick: Option<usize>) -> Result<(PathBuf, &'static Setting), String> {
    let mut guard = state();
    let s = guard.as_mut().ok_or("there are no settings")?;
    let index = s.opts.iter().position(|o| o.def.key == key).ok_or("nobody knows it")?;
    let o = &s.opts[index];
    if key == crate::scale::KEY && let Some(why) = crate::scale::held() {
        return Err(why.into());
    }
    if raw::held(o.def.target) {
        return Err(raw::hold_reason(&s.opts).into());
    }
    if let Some(by) = o.def.env.filter(|_| o.env.is_some()) {
        return Err(format!("{by} in the environment says it"));
    }
    if o.def.target == Target::PanelPosition && s.opts.iter().any(|s| s.def.target == Target::PanelSide && s.env.is_some()) {
        return Err("LARP_HUD_SIDE in the environment says it".into());
    }
    // Turning back to the file's extra choice before the menu settles.
    if o.custom.is_some() && pick == Some(o.def.choices.len()) {
        return Ok((s.path.clone(), o.def));
    }
    if pick.is_some_and(|i| i >= o.def.choices.len()) {
        return Err("it has no such choice".into());
    }
    if matches!(o.def.target, Target::PanelKey(_)) {
        check_shortcut(&s.opts, o, pick)?;
    }
    let o = &mut s.opts[index];
    let changed = affects_vram(key) && (o.pick != pick || o.custom.is_some());
    o.pick = pick;
    o.custom = None;
    let def = o.def;
    tracing::info!("settings: {key} = {}", pick.map_or("default", |i| def.choices[i].text));
    tell(o);
    if changed {
        VRAM_REVISION.fetch_add(1, Release);
    }
    if matches!(key, "frame_rate" | "sync_interval") {
        apply_interval(&s.opts, crate::system::window::refresh());
    }
    if def.target.in_block() && !matches!(def.when, When::Start(_)) {
        s.changed.push(def.key);
        CHANGED.store(true, Release);
    } else if def.target == Target::Upscaler && s.output.is_some() {
        upscaler_changed();
    }
    Ok((s.path.clone(), def))
}

// Called after an F10 commit or a renderer fallback. Leave all block
// reads and writes to the title's settings thread.
pub(crate) fn upscaler_changed() {
    CHANGED.store(true, Release);
}

fn protect_jitter() -> bool {
    jitter_required(dlss::needs_jitter(), std::env::var("LARP_ALLOW_TAA_OFF").ok().as_deref())
}

fn jitter_required(external: bool, allow_off: Option<&str>) -> bool {
    external && !allow_off.is_some_and(|v| v.trim() == "1")
}

/// F7 toggles the saved mode. A player on foot with Vehicles selected
/// is still using that preference, even while the camera is third person.
fn toggle_view(o: &mut Opt, last: &mut Option<usize>) -> Option<&'static str> {
    if o.env.is_some() {
        return None;
    }
    let current = o.pick.or(o.profile).unwrap_or(0);
    let next = if current != 0 {
        *last = Some(current);
        0
    } else {
        last.unwrap_or(1)
    };
    o.pick = Some(next);
    Some(o.def.choices[next].text)
}

pub fn change_first_person() {
    let path = state().as_mut().and_then(|s| {
        let o = s.opts.iter_mut().find(|o| o.def.target == Target::FirstPerson)?;
        let mode = toggle_view(o, &mut s.last_view)?;
        tell(o);
        Some((s.path.clone(), o.def, mode))
    });
    let Some((path, def, mode)) = path else { return };
    // (Whoever presses the key is the thread the game runs on, and a disk may take its time.)
    let written = move || match keep_chosen(&path, def) {
        Ok(()) => tracing::info!("settings: {} = {}", def.key, mode),
        Err(why) => tracing::warn!("settings: {} = {}: {why}", def.key, mode),
    };
    if let Err(e) = std::thread::Builder::new().name("pc-settings".into()).spawn(written) {
        tracing::warn!("settings: what was changed is not kept: {e}");
    }
}

// ---- The engine's own ---------------------------------------------------------------------------------------------------------------------

/// A block of the engine's settings.
#[derive(Clone, Copy)]
struct Block(*mut u8);

impl Block {
    /// # Safety
    /// It is a block of the engine's, which nobody else is at, and has a field of `kind` at `at`.
    unsafe fn get(self, at: usize, kind: Kind) -> f64 {
        // SAFETY: by contract.
        unsafe {
            let at = self.0.add(at);
            match kind {
                Kind::Bool => f64::from(at.read()),
                Kind::U32 => f64::from(at.cast::<u32>().read_unaligned()),
                Kind::I32 => f64::from(at.cast::<i32>().read_unaligned()),
                Kind::F32 => f64::from(at.cast::<f32>().read_unaligned()),
            }
        }
    }

    /// # Safety
    /// As for [`Self::get`].
    unsafe fn put(self, at: usize, kind: Kind, v: f64) {
        // SAFETY: by contract.
        unsafe {
            let at = self.0.add(at);
            match kind {
                Kind::Bool => at.write((v != 0.0).into()),
                Kind::U32 => at.cast::<u32>().write_unaligned(v as u32),
                Kind::I32 => at.cast::<i32>().write_unaligned(v as i32),
                Kind::F32 => at.cast::<f32>().write_unaligned(v as f32),
            }
        }
    }

    /// The value of an option; none: it is not one of the engine's.
    ///
    /// # Safety
    /// As for [`Self::get`]: the fields are those of the table.
    unsafe fn has(self, target: Target) -> Option<f64> {
        // SAFETY: by contract.
        unsafe {
            match target {
                Target::Field { at, kind } => Some(self.get(at, kind)),
                Target::OutputSize { width_at, height_at } => Some(size(self.get(width_at, Kind::U32) as u32, self.get(height_at, Kind::U32) as u32)),
                _ => None,
            }
        }
    }

    /// # Safety
    /// As for [`Self::has`].
    unsafe fn takes(self, target: Target, v: f64) {
        // SAFETY: by contract.
        unsafe {
            match target {
                Target::Field { at, kind } => self.put(at, kind, v),
                Target::OutputSize { width_at, height_at } => {
                    let (w, h) = size_of(v);
                    self.put(width_at, Kind::U32, w.into());
                    self.put(height_at, Kind::U32, h.into());
                }
                _ => {}
            }
        }
    }
}

/// What the option for how far things are drawn makes of the engine's own value of a field; none: it does not concern this one.
fn at_distance(key: &str, own: f64, scale: f64) -> Option<f64> {
    Some(match key {
        "lod_scale" if own > 0.0 => (own * scale).clamp(0.15, 4.0),
        "grass_lod" if own > 0.0 => (own * scale).clamp(0.1, 4.0),
        // (From which size on something is left out: it goes the other way, and only things closer than usual are.)
        "small_cull_threshold" if scale < 1.0 && own > 0.0 => (own / scale).min(4.0),
        "small_cull_threshold" if scale < 1.0 => ((1.0 - scale) * 2.5).clamp(0.0, 4.0),
        _ => return None,
    })
}

/// The engine is about to make these settings current: the player's go in. What there is to say, the first time.
///
/// # Safety
/// `block` is a block of the engine's settings, and nobody else is at it.
unsafe fn applying(s: &mut State, block: Block) -> Option<String> {
    // SAFETY: same engine-owned block as the caller.
    unsafe { applying_with_refresh(s, block, &hdr_refresh::STARTUP, protect_jitter()) }
}

/// # Safety
/// Same preconditions as `applying`.
unsafe fn applying_with_refresh(s: &mut State, block: Block, startup: &hdr_refresh::Refresh, protect: bool) -> Option<String> {
    // SAFETY: the same engine-owned block.
    unsafe { apply_for_display(s, block, startup, protect, crate::system::window::refresh()) }
}

/// # Safety
/// As for [`applying`].
unsafe fn apply_for_display(s: &mut State, block: Block, startup: &hdr_refresh::Refresh, protect: bool, refresh: Option<u32>) -> Option<String> {
    let first = s.output.is_none();
    // The cap precedes the interval in the catalog. Read the game's
    // original interval before resolving the cap on the first apply.
    if first && let Some(o) = s.opts.iter_mut().find(|o| o.def.key == "sync_interval") {
        // SAFETY: the same settings block as below.
        o.own = unsafe { block.has(o.def.target) };
    }
    let sync = apply_interval(&s.opts, refresh);
    let scale = s.opts.iter().find(|o| o.def.target == Target::DrawScale).and_then(Opt::value);
    let mut ours = Vec::new();
    // SAFETY: by contract; the places of the fields are the table's.
    unsafe {
        for o in &mut s.opts {
            let Some(was) = block.has(o.def.target) else { continue };
            let (was, step) = if o.def.key == hdr_refresh::KEY {
                startup.applying(was, s.changed.contains(&hdr_refresh::KEY))
            } else { (was, None) };
            let own = *o.own.get_or_insert(was);
            let now = o.block_value(refresh, sync, protect).or_else(|| at_distance(o.def.key, own, scale?));
            let now = step.or(now);
            if let Some(v) = now {
                block.takes(o.def.target, v);
                ours.push(format!("{} = {} (it had {})", o.def.key, o.text(v), o.text(was)));
            }
        }
        // The size of the picture is settled once: the engine makes its pictures once.
        if let Some(o) = s.opts.iter().find(|o| o.def.at_launch()) {
            let (w, h) = size_of(block.has(o.def.target).unwrap_or_default());
            let (w, h) = *s.output.get_or_insert_with(|| run_size((w, h), crate::ultrawide::ultrawide_target()));
            block.takes(o.def.target, size(w, h));
            interface(block, (w, h));
            ours.push(format!("the picture is {w}x{h}"));
        }
    }
    first.then(|| ours.join(", "))
}

/// The engine can draw its interface into a picture of its own over the other one. It is to have one of 3840x2160 unless the picture is as large
/// itself: the memory for both is measured for that ([`engine::budget`]).
///
/// # Safety
/// As for [`applying`].
unsafe fn interface(block: Block, output: (u32, u32)) {
    const OWN: usize = 0x638;
    const WIDTH: usize = 0x63C;
    const HEIGHT: usize = 0x640;
    // SAFETY: by contract; read in the engine's code.
    unsafe {
        let plane = crate::ultrawide::approved_ui_plane();
        if output == (3840, 2160) && plane.is_none() {
            block.put(OWN, Kind::Bool, 0.0);
        } else {
            block.put(OWN, Kind::Bool, 1.0);
            let (w, h) = plane.unwrap_or((3840, 2160));
            block.put(WIDTH, Kind::U32, w.into());
            block.put(HEIGHT, Kind::U32, h.into());
        }
    }
}

static BASE: OnceLock<usize> = OnceLock::new();
static EARLY_BUDGET: OnceLock<(u32, u32)> = OnceLock::new();

/// A successful early fit only covers that exact output. With Auto the
/// first apply may be the first time a size is known. Never patch twice.
fn budget_matches(early: Option<(u32, u32)>, output: (u32, u32), fit: impl FnOnce() -> bool) -> bool {
    output.0 > 0 && output.1 > 0 && early.map_or_else(fit, |size| size == output)
}
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

extern "system" fn apply(manager: usize, block: *mut u8, flag: u32) -> u64 {
    let told = state().as_mut().map(|s| {
        // SAFETY: the engine's settings, which it is about to copy.
        let said = unsafe { applying(s, Block(block)) };
        (said, s.output)
    });
    if let Some((Some(said), output)) = told {
        tracing::info!("settings: the engine's first ones: {said}");
        if let (Some((w, h)), Some(&base)) = (output, BASE.get()) {
            // system::memory::install must have installed both the enlarged
            // shared heap and the render pool before title code can run.
            if budget_matches(EARLY_BUDGET.get().copied(), (w, h), || {
                // SAFETY: the first settings apply precedes picture creation.
                match unsafe { engine::budget::fit(base, w, h) } {
                    Ok(()) => true,
                    Err(why) => { tracing::error!("{why}"); false }
                }
            }) {
                dlss::approve_output((w, h));
            }
        }
    }
    // SAFETY: the engine's function, with its own arguments.
    unsafe {
        let original: extern "system" fn(usize, *mut u8, u32) -> u64 = std::mem::transmute(ORIGINAL.load(Relaxed));
        original(manager, block, flag)
    }
}

/// Something waits for the engine to hear of it.
static CHANGED: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicUsize = AtomicUsize::new(0);
/// What the option for how far things are drawn changes ([`at_distance`]).
const BY_DISTANCE: [&str; 3] = ["lod_scale", "grass_lod", "small_cull_threshold"];

/// Puts what the player changed into a copy of the engine's settings. What it was, for the log.
///
/// # Safety
/// As for [`applying`].
unsafe fn changing(s: &mut State, block: Block) -> String {
    // SAFETY: the same private copy.
    unsafe { changing_with_jitter(s, block, protect_jitter()) }
}

/// # Safety
/// As for [`changing`].
unsafe fn changing_with_jitter(s: &mut State, block: Block, protect: bool) -> String {
    // SAFETY: the same private copy.
    unsafe { change_for_display(s, block, protect, crate::system::window::refresh()) }
}

/// # Safety
/// As for [`changing`].
unsafe fn change_for_display(s: &mut State, block: Block, protect: bool, refresh: Option<u32>) -> String {
    let changed = std::mem::take(&mut s.changed);
    let farther = changed.contains(&"draw_scale");
    let scale = s.opts.iter().find(|o| o.def.target == Target::DrawScale).and_then(Opt::value);
    let sync = apply_interval(&s.opts, refresh);
    let interval_changed = sync.is_some() && changed.contains(&"sync_interval");
    let mut given = Vec::new();
    for o in &s.opts {
        let key = o.def.key;
        // The renderer can change without an edit to the title's own settings.
        // Honour pending edits first and avoid resubmitting an unchanged block.
        let edited = changed.contains(&key) || (interval_changed && key == "frame_rate") || (farther && BY_DISTANCE.contains(&key));
        if !edited && !(key == "taa" && o.value() == Some(0.0)) { continue; }
        let Some(own) = o.own else { continue };
        let v = o.block_value(refresh, sync, protect).or_else(|| at_distance(key, own, scale?)).unwrap_or(own);
        // SAFETY: same private copy and field table as the write below.
        if !edited && unsafe { block.has(o.def.target) } == Some(v) { continue; }
        // SAFETY: by contract.
        unsafe { block.takes(o.def.target, v) };
        given.push(format!("{key} = {}", o.text(v)));
    }
    given.join(", ")
}

/// # Safety
/// The caller owns the aligned private copy of the current settings block.
unsafe fn calibration_step(s: &State, block: Block, refresh: &hdr_refresh::Refresh) -> bool {
    let Some(o) = s.opts.iter().find(|o| o.def.key == hdr_refresh::KEY) else {
        refresh.finish();
        return false;
    };
    let Target::Field { at, kind: Kind::U32 } = o.def.target else {
        refresh.finish();
        return false;
    };
    // SAFETY: this field is checked against the shared catalog at compile time.
    let level = unsafe { block.get(at, Kind::U32) } as u32;
    let Some(to) = refresh.next(level, &s.changed) else { return false };
    // SAFETY: the same private field, never the file or the stored preference.
    unsafe { block.put(at, Kind::U32, f64::from(to)) };
    true
}

/// The engine asks once a frame whether its settings want something done. What the player changed meanwhile goes to it then, the way its own menus
/// would change it: a copy of what is current with the new values in it, given to its function for that. It makes them current when it is time.
extern "system" fn asked(manager: usize) -> u64 {
    let hdr_due = hdr_refresh::STARTUP.due(|| {
        if !crate::render::frames::hdr_world_ready() { return false; }
        // A display query can temporarily fail during a mode switch. A confirmed
        // SDR display or a refused PQ colour space ends the startup attempt.
        match crate::render::hdr::title_info() {
            Ok(Some(_)) => crate::render::hdr::active_peak() > 0,
            Ok(None) => {
                hdr_refresh::STARTUP.finish();
                false
            }
            Err(()) => false,
        }
    });
    if (CHANGED.load(Acquire) || hdr_due)
        && crate::render::pictures_given_up() < GIVEN_UP
        && let Some(m) = engine::places().ok().and_then(|places| places.settings.as_ref())
    {
        // SAFETY: the engine's keeper of its settings, on the thread that looks after them.
        unsafe { hand_over(manager, m, hdr_due) };
    }
    // SAFETY: the engine's function, with its own argument.
    let original: extern "system" fn(usize) -> u64 = unsafe { std::mem::transmute(ASKED.load(Relaxed)) };
    original(manager)
}

/// # Safety
/// `manager` is the engine's keeper of its settings, as `m` has it, and nobody else is at it.
unsafe fn hand_over(manager: usize, m: &SettingsManager, hdr_due: bool) {
    // SAFETY: by contract.
    let waits = [m.pending_flag_at, m.restart_flag_at].iter().any(|at| unsafe { ((manager + at) as *const u8).read() } != 0);
    if waits {
        // (It is still at the change before: with the next frame, then.)
        return;
    }
    let mut copy = vec![0u128; BLOCK_SIZE.div_ceil(16)];
    let block = copy.as_mut_ptr().cast::<u8>();
    let (given, stepped) = {
        let mut guard = state();
        let Some(s) = guard.as_mut() else { return };
        // Acquire a fallback signalled by the renderer even if this handover
        // was already due for another setting.
        CHANGED.swap(false, Acquire);
        // SAFETY: as many bytes on both sides; the copy is ours alone.
        unsafe {
            std::ptr::copy_nonoverlapping((manager + m.current_at) as *const u8, block, BLOCK_SIZE);
            let block = Block(block);
            let stepped = hdr_due && calibration_step(s, block, &hdr_refresh::STARTUP);
            (changing(s, block), stepped)
        }
    };
    if given.is_empty() && !stepped {
        return;
    }
    // SAFETY: the function in the keeper's own table; it copies the block.
    let took = unsafe {
        let table = (manager as *const usize).read();
        let take: extern "system" fn(usize, *const u8) -> u8 = std::mem::transmute(((table + m.set_slot) as *const usize).read());
        take(manager, block) & 1 != 0
    };
    if stepped {
        if !took { hdr_refresh::STARTUP.finish(); }
        tracing::info!(took, "settings: startup HDR refresh");
    }
    if !given.is_empty() {
        tracing::info!("settings: the engine {}: {given}", if took { "changes" } else { "has already" });
    }
}

/// Puts [`applying`] before the engine's own function that makes settings current, and [`asked`] before the one that says whether there are new ones.
///
/// # Safety
/// The program of this build is mapped at `base` and nothing of it runs yet; [`load`] was called.
pub unsafe fn install(base: usize) -> Result<(), String> {
    let _ = BASE.set(base);
    let manager = engine::places()?.settings.as_ref().ok_or("the engine: its settings are not in the table for this build")?;
    let f = &manager.apply;
    // SAFETY: by contract; the bytes are compared.
    unsafe {
        if let Some((w, h)) = output() {
            engine::budget::fit(base, w, h)?;
            let _ = EARLY_BUDGET.set((w, h));
        }
        let ours = [(f, apply as *const () as usize, &ORIGINAL), (&manager.needs_update, asked as *const () as usize, &ASKED)];
        for (f, ours, original) in ours {
            larp_loader::detour(base + f.rva, f.entry, f.rip_relative, ours, original).map_err(|e| format!("settings: the engine's at +{:#x}: {e}", f.rva))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use larp_game::settings::BLOCK_SIZE;

    use super::*;
    use std::os::windows::fs::OpenOptionsExt as _;

    #[test]
    fn active_controller_bindings_are_not_reported_as_unsupported() {
        let mut text = String::new();
        for key in desktop::shortcuts::BUTTON_KEYS.into_iter().flatten() {
            text.push_str(&format!("{key} = 4\n"));
        }
        assert!(not_yet(&file::File::parse(&text)).is_empty());
        text.push_str("f10_menu_style = dock_right\n");
        assert_eq!(not_yet(&file::File::parse(&text)), ["f10_menu_style = dock_right"]);
    }

    #[test]
    fn dualsense_profile_preserves_every_level_and_lets_native_override_it() {
        let mut all = opts("controller_haptics_boost = off\ncontroller_speaker = off\n");
        for (index, (key, unit)) in DUALSENSE.into_iter().enumerate() {
            let def = setting(key);
            assert!(matches!(def.target, Target::DualSense(_)));
            assert_eq!(DUALSENSE.iter().filter(|(k, _)| *k == key).count(), 1);
            let mut values = [UNSET; DUALSENSE.len()];
            for (pick, c) in def.choices.iter().enumerate() {
                values[index] = (c.value * f64::from(unit)).round() as u8;
                assert_ne!(values[index], UNSET, "{key}");
                scaled_defaults(&mut all, DUALSENSE, values);
                let o = opt(&mut all, key);
                assert_eq!(o.profile, Some(pick), "{key}");
                assert_eq!(o.usual(), c.text, "{key}");
                let expected = o.pick.map_or(c.value, |i| def.choices[i].value);
                assert_eq!(o.value(), Some(expected), "{key}");
            }
        }
        scaled_defaults(&mut all, DUALSENSE, [254; DUALSENSE.len()]);
        assert!(all.iter().all(|o| o.profile.is_none()));
        let mut values = [UNSET; DUALSENSE.len()];
        values[2] = 31;
        scaled_defaults(&mut all, DUALSENSE, values);
        let boost = opt(&mut all, "controller_haptics_boost");
        assert_eq!(boost.value(), Some(1.0));
        boost.pick = None;
        assert_eq!(boost.value(), Some(7.75));
        scaled_defaults(&mut all, DUALSENSE, [UNSET; DUALSENSE.len()]);
        assert_eq!(opt(&mut all, "controller_haptics_boost").value(), None);
    }

    #[test]
    fn dualsense_choices_match_normal_and_round_trip_through_the_controller_section() {
        let mut count = 0;
        for def in SETTINGS {
            let Target::DualSense(option) = def.target else { continue };
            count += 1;
            let normal = larp_game::normal::SETTINGS.iter().find(|other| other.key == def.key).unwrap();
            assert_eq!(normal.target, larp_game::normal::Target::Controller(option));
            assert_eq!(def.target.layer_default(), normal.target.layer_default(), "{}", def.key);
            assert!(!idle(def) && !def.ini_only() && !def.target.in_block(), "{}", def.key);
            assert!(matches!(def.when, When::Now));
            assert_eq!(def.choices.len(), normal.choices.len());
            for (index, item) in normal.choices.iter().enumerate() {
                let text = format!("[controller]\n{} = {}\n", def.key, item.text);
                let mut all = opts(&text);
                let selected = opt(&mut all, def.key);
                assert_eq!(selected.pick, Some(index), "{text}");
                assert_eq!(selected.value(), Some(item.value), "{text}");
                assert_eq!(selected.text(item.value), item.text, "{text}");
                assert!(not_yet(&file::File::parse(&text)).is_empty(), "{text}");
            }
            let reset = format!("[controller]\n{0} = {1}\n{0} = default\n", def.key, def.choices[0].text);
            assert_eq!(opt(&mut opts(&reset), def.key).value(), None, "{}", def.key);
        }
        assert_eq!(count, 19);
    }

    #[test]
    fn desktop_picture_defaults_match_normal_and_yield_to_native_choices() {
        let mut all = opts("");
        for (index, (key, unit)) in PICTURE.into_iter().enumerate() {
            let normal = larp_game::normal::SETTINGS.iter().find(|d| d.key == key).unwrap();
            let def = setting(key);
            for c in normal.choices {
                let pick = choice(def, c.text).flatten().unwrap();
                let mut values = [UNSET; PICTURE.len()];
                let factor = if key == "anisotropic_filtering" { 16 } else { unit };
                values[index] = (c.value * f64::from(factor)) as u8;
                scaled_defaults(&mut all, PICTURE, values);
                let o = opt(&mut all, key);
                assert_eq!(o.profile, Some(pick), "{key} = {}", c.text);
                assert_eq!(o.usual(), def.choices[pick].text);
                let saved = (pick + 1) % def.choices.len();
                o.pick = Some(saved);
                o.env = Some(0.0);
                assert_eq!(o.value(), Some(0.0));
                o.env = None;
                assert_eq!(o.value(), Some(def.choices[saved].value));
                o.pick = None;
                assert_eq!(o.value(), Some(def.choices[pick].value));
            }
        }
        for invalid in [254, UNSET] {
            scaled_defaults(&mut all, PICTURE, [invalid; PICTURE.len()]);
            assert!(PICTURE.iter().all(|&(key, _)| opt(&mut all, key).profile.is_none()));
            assert_eq!(opt(&mut all, "scaling_mode").usual(), crate::scale::DEFAULT);
        }
    }

    #[test]
    fn desktop_picture_defaults_preserve_custom_filter_and_sync_interval() {
        let mut all = opts("frame_rate=sync\nsync_interval=3\ncolor_filter=37.5%\nanisotropic_filtering=4x\n");
        scaled_defaults(&mut all, PICTURE, [0, 30, 0, 2, 1, 16, 0, 75, 1, 3, 24, 10, 0, 4]);
        assert_eq!(interval_rate(&all, Some(120)), Some(40));
        assert_eq!(opt(&mut all, "color_filter").value(), Some(37.5));
        assert_eq!(opt(&mut all, "anisotropic_filtering").value(), Some(4.0));
        opt(&mut all, "sync_interval").pick = None;
        opt(&mut all, "color_filter").custom = None;
        opt(&mut all, "anisotropic_filtering").pick = None;
        assert_eq!(interval_rate(&all, Some(120)), Some(30));
        assert_eq!(opt(&mut all, "color_filter").value(), Some(75.0));
        assert_eq!(opt(&mut all, "anisotropic_filtering").value(), Some(16.0));
        assert_eq!(opt(&mut all, "motion_blur_scale").block_value(None, None, false), Some(0.75));
        assert_eq!(opt(&mut all, "taa").block_value(None, None, true), Some(1.0));
    }

    #[test]
    fn draw_and_density_preserve_zero_and_recover_the_profile_after_reset() {
        let mut all = opts("");
        let mut count = 0;
        for (index, (key, unit)) in WORLD.into_iter().enumerate() {
            let def = setting(key);
            for (pick, choice) in def.choices.iter().enumerate() {
                let mut defaults = [UNSET; WORLD.len()];
                defaults[index] = (choice.value * f64::from(unit)).round() as u8;
                scaled_defaults(&mut all, WORLD, defaults);
                let o = opt(&mut all, key);
                assert_eq!(o.profile, Some(pick), "{key}");
                assert_eq!(o.usual(), choice.text);
                assert_eq!(o.value(), Some(choice.value));
                let saved = (pick + 1) % def.choices.len();
                o.pick = Some(saved);
                o.env = Some(1.0);
                assert_eq!(o.value(), Some(1.0));
                o.env = None;
                assert_eq!(o.value(), Some(def.choices[saved].value));
                o.pick = None;
                assert_eq!(o.value(), Some(choice.value));
                count += 1;
            }
        }
        assert_eq!(count, 33);
        for byte in [55, 151, 254, UNSET] {
            scaled_defaults(&mut all, WORLD, [byte; WORLD.len()]);
            assert!(WORLD.iter().all(|&(key, _)| opt(&mut all, key).profile.is_none()));
        }
    }

    #[test]
    fn draw_and_density_defaults_reach_the_settings_block_and_startup_report() {
        let _guard = crate::d3d::tests::one_at_a_time();
        let mut s = State {
            last_view: None, buttons: Default::default(), path: PathBuf::new(), unread: None,
            opts: opts("traffic_density = 50%\n"), output: None, changed: Vec::new(),
        };
        scaled_defaults(&mut s.opts, WORLD, [50, 0, 150]);
        let mut report = crate::session::Settings::default();
        desktop_report(&mut report, &s.opts);
        assert_eq!(report.desktop, ["draw_scale=50%", "crowd_density=0%"]);
        assert_eq!(opt(&mut s.opts, "traffic_density").value(), Some(0.5));
        let mut bytes = vec![0u8; BLOCK_SIZE];
        let block = Block(bytes.as_mut_ptr());
        let lod = setting("lod_scale").target;
        // SAFETY: a private settings block and synthetic display rate.
        unsafe {
            block.takes(lod, 1.0);
            apply_for_display(&mut s, block, &hdr_refresh::Refresh::new(), false, Some(120));
            assert_eq!(block.has(lod), Some(0.5));
            let saved = setting("draw_scale").choice_index("125%").unwrap();
            for (choice, expected) in [(Some(saved), 1.25), (None, 0.5)] {
                opt(&mut s.opts, "draw_scale").pick = choice;
                s.changed.push("draw_scale");
                change_for_display(&mut s, block, false, Some(120));
                assert_eq!(block.has(lod), Some(expected));
            }
        }
    }

    #[test]
    fn first_person_defaults_yield_to_the_native_file_and_environment() {
        let mut all = opts("[picture]\nfirst_person = off\nfirst_person_fov = 100\n");
        camera_defaults(&mut all, [Some(2), Some(91)]);
        for (key, saved, profile) in [("first_person", 0.0, 2.0), ("first_person_fov", 100.0, 91.0)] {
            let row = opt(&mut all, key);
            assert_eq!(row.value(), Some(saved));
            row.pick = None;
            assert_eq!(row.value(), Some(profile));
            row.env = Some(saved);
            assert_eq!(row.value(), Some(saved));
            row.env = None;
        }
        camera_defaults(&mut all, [Some(3), Some(121)]);
        for key in CAMERA {
            assert_eq!(opt(&mut all, key).value(), None);
        }
    }

    #[test]
    fn first_person_key_preserves_the_mode_and_respects_overrides() {
        let mut all = opts("first_person = vehicles\n");
        let row = opt(&mut all, "first_person");
        assert_eq!(row.value(), Some(2.0));
        for (text, value) in [("on", 1.0), ("vehicles", 2.0), ("2", 2.0), ("off", 0.0)] {
            assert_eq!(meant(row.def, text), Some(value));
        }
        let mut last = None;
        assert_eq!(toggle_view(row, &mut last), Some("off"));
        assert_eq!(toggle_view(row, &mut last), Some("vehicles"));
        row.pick = Some(1);
        assert_eq!(toggle_view(row, &mut last), Some("off"));
        assert_eq!(toggle_view(row, &mut last), Some("on"));
        row.env = Some(2.0);
        assert_eq!(toggle_view(row, &mut last), None);
        assert_eq!(row.pick, Some(1));
        row.env = None;
        row.pick = None;
        row.profile = Some(2);
        assert_eq!(toggle_view(row, &mut last), Some("off"));
        assert_eq!(toggle_view(row, &mut last), Some("vehicles"));
    }

    fn opts(text: &str) -> Vec<Opt> {
        let mut all = options(Path::new("settings.ini"), &file::File::parse(text));
        // (Whoever runs the tests may have some of the variables.)
        all.iter_mut().for_each(|o| o.env = None);
        all
    }

    #[test]
    fn neural_choices_round_trip_and_remain_editable_without_a_model() {
        let normal = larp_game::normal::SETTINGS.iter().filter(|d| d.key.starts_with("neural_rendering"));
        let mut tested = 0;
        for def in normal {
            let key = def.key;
            let local = SETTINGS.iter().find(|d| d.key == key).unwrap();
            assert_eq!(local.target.layer_default(), def.target.layer_default(), "{key}");
            assert_eq!(local.env, def.env);
            assert_eq!(local.choices, def.choices);
            assert!(matches!(local.when, When::Now));
            for (i, c) in def.choices.iter().enumerate() {
                let mut ini = file::File::parse("[picture]\nunrelated = retained\n");
                ini.set(key, c.text, local.page);
                let text = ini.text();
                assert!(text.contains("unrelated = retained"));
                assert!(not_yet(&file::File::parse(&text)).is_empty());
                let mut all = opts(&text);
                assert_eq!(opt(&mut all, key).value(), Some(c.value));
                let visible = shown_for(&all);
                let row = visible.iter().find(|o| o.def.key == key).unwrap();
                assert_eq!(row.pick, Some(i), "{key}");
                assert!(row.fixed.is_none());
                ini.set(key, "default", local.page);
                assert_eq!(opt(&mut opts(&ini.text()), key).value(), None);
                tested += 1;
            }
        }
        assert_eq!(tested, 38);
    }

    #[test]
    fn series_s_needs_a_budget_for_the_settled_size() {
        let hd = (1920, 1080);
        assert!(budget_matches(Some(hd), hd, || panic!("already fitted")));
        assert!(!budget_matches(Some(hd), (2560, 1440), || panic!("cannot patch twice")));
        assert!(!budget_matches(None, (0, 0), || panic!("invalid output")));
        assert!(!budget_matches(None, hd, || false));
        assert!(budget_matches(None, hd, || true));
    }

    #[test]
    fn sharpness_locks_keep_the_renderers_fraction_between_presets() {
        let mut all = opts("upscaler = dlss\nupscaler_sharpening = off\n");
        for (text, label) in [("0.25", "0.25"), ("25%", "0.25"), ("0.00001", "0.00001"), ("0", "off")] {
            let o = opt(&mut all, "upscaler_sharpening");
            o.env = meant(o.def, text);
            let rows = shown_for(&all);
            let row = rows.iter().find(|row| row.def.key == "upscaler_sharpening").unwrap();
            assert_eq!(row.fixed, Some((label.to_owned(), "LARP_SHARPENING")));
        }
    }

    #[test]
    fn reflection_quality_waits_for_restart_across_other_settings_changes() {
        let key = "reflection_quality";
        let def = setting(key);
        assert!(matches!(def.when, When::Start(_)));
        let ultra = def.choice_index("ultra").unwrap();
        assert_eq!(def.choices[ultra].value, 3.0);
        let mut bytes = vec![0u8; BLOCK_SIZE];
        let block = Block(bytes.as_mut_ptr());
        for original in [None, Some(0), Some(1), Some(2), Some(3)] {
            let mut s = State {
                last_view: None, buttons: Default::default(), path: PathBuf::new(), unread: None,
                opts: opts(""), output: None, changed: Vec::new(),
            };
            let quality = opt(&mut s.opts, key);
            quality.pick = original;
            quality.started = original;
            let expected = original.map_or(1.0, |i| def.choices[i].value);
            let startup = hdr_refresh::Refresh::new();
            // SAFETY: private settings block with the title's field layout.
            unsafe {
                block.takes(def.target, 1.0);
                apply_for_display(&mut s, block, &startup, false, Some(120));
                assert_eq!(block.has(def.target), Some(expected));
                for next in [Some(0), Some(1), Some(2), Some(3), None] {
                    let quality = opt(&mut s.opts, key);
                    quality.pick = next;
                    assert_eq!(quality.launch_choice(false), original);
                    assert_eq!(quality.launch_choice(true), Some(ultra));
                    assert_eq!(quality.pick, next);
                    s.changed.push("motion_blur");
                    change_for_display(&mut s, block, false, Some(120));
                    apply_for_display(&mut s, block, &startup, false, Some(120));
                    assert_eq!(block.has(def.target), Some(expected));
                    assert_eq!(opt(&mut s.opts, key).pick, next);
                }
            }
        }
    }

    #[test]
    fn raw_reflections_keep_the_launch_choice_until_restart() {
        let key = "raw_reflections";
        for profile in [None, Some(false), Some(true)] {
            let mut all = opts("[picture]\nraw_reflections = on\n");
            raw::profile(&mut all, profile);
            assert!(raw::enabled(&all));
            let on = named(key, "on").unwrap();
            let off = named(key, "off").unwrap();
            let o = opt(&mut all, key);
            assert_eq!(o.pick, on);
            assert!(matches!(o.def.when, When::Start(_)));
            o.started = o.pick;
            o.pick = off;
            assert_eq!(o.started, on);
            assert!(!raw::enabled(&all));
            opt(&mut all, key).pick = named(key, "default").unwrap();
            assert_eq!(raw::enabled(&all), profile == Some(true));
            for value in [0.0, 1.0] {
                opt(&mut all, key).env = Some(value);
                assert_eq!(raw::enabled(&all), value == 1.0);
            }
        }
        assert!(not_yet(&file::File::parse("raw_reflections = on")).is_empty());
    }

    #[test]
    fn generation_uses_the_desktop_pair_until_overridden_or_reset() {
        for extras in 0..=5 {
            for provider in 0..=3 {
                let mut all = opts("frame_generation = off\nframe_generator = auto\n");
                scaled_defaults(&mut all, GENERATION, [extras, provider]);
                for (key, value) in [("frame_generation", extras), ("frame_generator", provider)] {
                    let o = opt(&mut all, key);
                    let profile = o.def.choices.iter().find(|c| c.value == f64::from(value)).unwrap();
                    assert_eq!(o.usual(), profile.text);
                    assert_eq!(o.value(), Some(0.0));
                    o.env = Some(1.0);
                    assert_eq!(o.value(), Some(1.0));
                    o.env = None;
                    o.pick = named(key, "default").unwrap();
                    assert_eq!(o.value(), Some(profile.value));
                }
                let mut report = crate::session::Settings::default();
                desktop_report(&mut report, &all);
                assert_eq!(report.desktop.len(), 2);
            }
        }
        for bad in [UNSET, 6, 100] {
            let mut all = opts("");
            scaled_defaults(&mut all, GENERATION, [bad, bad]);
            for (key, _) in GENERATION {
                assert_eq!(opt(&mut all, key).value(), None);
            }
        }
    }

    #[test]
    fn latency_keeps_explicit_off_and_follows_the_profile_after_reset() {
        let mut all = opts("");
        let mut count = 0;
        for (index, (key, unit)) in LATENCY.into_iter().enumerate() {
            let def = larp_game::normal::SETTINGS.iter().find(|d| d.key == key).unwrap();
            let mut defaults = [UNSET; LATENCY.len()];
            for choice in def.choices {
                defaults[index] = (choice.value * f64::from(unit)).round() as u8;
                scaled_defaults(&mut all, LATENCY, defaults);
                let o = opt(&mut all, key);
                o.env = None;
                assert_eq!(o.usual(), choice.text, "{key}");
                assert_eq!(o.value(), Some(choice.value), "{key}");
                let other = (o.profile.unwrap() + 1) % o.def.choices.len();
                let overridden = o.def.choices[other].value;
                o.pick = Some(other);
                assert_eq!(o.value(), Some(overridden));
                o.env = Some(choice.value);
                assert_eq!(o.value(), o.env);
                o.env = None;
                o.pick = None;
                assert_eq!(o.value(), Some(choice.value));
                count += 1;
            }
        }
        assert_eq!(count, 5);
        for missing in [UNSET, 222] {
            scaled_defaults(&mut all, LATENCY, [missing; LATENCY.len()]);
            for (key, _) in LATENCY {
                let o = opt(&mut all, key);
                assert_eq!(o.value(), None);
                assert_eq!(o.usual(), o.def.target.layer_default().unwrap());
            }
        }
    }

    #[test]
    fn latency_preferences_stay_editable_unless_fixed_by_the_environment() {
        for (key, saved, default) in [("reflex", "boost", "off"), ("anti_lag", "on", "off")] {
            let mut all = opts(&format!("{key} = {saved}\n"));
            for locked in [false, true] {
                let o = opt(&mut all, key);
                o.env = locked.then_some(0.0);
                let rows = shown_for(&all);
                let mut matches = rows.iter().filter(|o| o.def.key == key);
                let row = matches.next().unwrap();
                assert!(matches.next().is_none());
                assert_eq!(row.usual, default);
                assert_eq!(row.def.choices[row.pick.unwrap()].text, saved);
                assert_eq!(row.fixed.as_ref().map(|(value, by)| (value.as_str(), *by)),
                    locked.then_some(("off", row.def.env.unwrap())));
            }
        }
    }

    #[test]
    fn saved_image_quality_choices_and_environment_locks_survive_missing_providers() {
        let mut all = opts("upscaler = xess\nupscaler_mode = balanced\nupscaler_sharpening = 0.8\n\
            upscaler_sharpener = nis\nray_reconstruction = on\n");
        for locked in [false, true] {
            for (key, _) in IMAGE_QUALITY {
                let o = opt(&mut all, key);
                o.env = locked.then_some(o.def.choices[0].value);
            }
            let visible = shown_for(&all);
            for ((key, _), saved) in IMAGE_QUALITY.into_iter().zip(["xess", "balanced", "0.8", "nis", "on"]) {
                let mut matching = visible.iter().filter(|o| o.def.key == key);
                let row = matching.next().unwrap();
                assert!(matching.next().is_none());
                assert_eq!(row.def.choices[row.pick.unwrap()].text, saved);
                assert_eq!(row.fixed.is_some(), locked);
                if let Some((_, by)) = row.fixed.as_ref() { assert_eq!(Some(*by), row.def.env); }
            }
        }
    }

    #[test]
    fn upscaler_mode_auto_clears_an_earlier_mode_and_keeps_the_profile_dynamic() {
        for reset in ["Auto", "auto", "DEFAULT"] {
            let mut all = opts(&format!("upscaler = auto\nupscaler_mode = native\nupscaler_mode = {reset}\n"));
            assert_eq!(opt(&mut all, "upscaler").value(), Some(4.0));
            let mode = opt(&mut all, "upscaler_mode");
            assert_eq!((mode.pick, mode.value()), (None, None));
            assert_eq!(mode.usual(), mode.text(f64::from(dlss::default_mode())));
            scaled_defaults(&mut all, IMAGE_QUALITY, [UNSET, 58, UNSET, UNSET, UNSET]);
            let mode = opt(&mut all, "upscaler_mode");
            assert_eq!(mode.value(), Some(0.58));
            assert_eq!(mode.usual(), "balanced");
        }
        let mut all = opts("upscaler_mode = default\nupscaler_mode = quality\nupscaler_mode = invalid\n");
        let mode = opt(&mut all, "upscaler_mode");
        assert_eq!(mode.value(), Some(2.0 / 3.0));
        assert_eq!(mode.text(f64::from(2.0f32 / 3.0)), "quality");
        assert_eq!(mode.text(0.5), "performance");
    }

    #[test]
    fn image_quality_preserves_exact_scales_and_follows_the_profile_after_reset() {
        let mut all = opts("");
        let mut count = 0;
        for (index, (key, unit)) in IMAGE_QUALITY.into_iter().enumerate() {
            let def = larp_game::normal::SETTINGS.iter().find(|d| d.key == key).unwrap();
            let mut defaults = [UNSET; IMAGE_QUALITY.len()];
            for choice in def.choices {
                defaults[index] = (choice.value * f64::from(unit)).round() as u8;
                scaled_defaults(&mut all, IMAGE_QUALITY, defaults);
                let o = opt(&mut all, key);
                o.env = None;
                assert_eq!(o.usual(), choice.text, "{key}");
                assert_eq!(o.value(), Some(choice.value), "{key}");
                let other = (o.profile.unwrap() + 1) % o.def.choices.len();
                let overridden = o.def.choices[other].value;
                o.pick = Some(other);
                assert_eq!(o.value(), Some(overridden));
                o.env = Some(choice.value);
                assert_eq!(o.value(), o.env);
                o.env = None;
                o.pick = None;
                assert_eq!(o.value(), Some(choice.value));
                count += 1;
            }
        }
        assert_eq!(count, 26);
        for missing in [UNSET, 222] {
            scaled_defaults(&mut all, IMAGE_QUALITY, [missing; IMAGE_QUALITY.len()]);
            for (key, _) in IMAGE_QUALITY {
                let o = opt(&mut all, key);
                assert_eq!(o.value(), None);
                if o.def.target == Target::UpscalerScale {
                    assert_eq!(o.usual(), o.text(f64::from(dlss::default_mode())));
                } else {
                    assert_eq!(o.usual(), o.def.target.layer_default().unwrap());
                }
            }
        }
        let mut native = opts("upscaler = auto\nupscaler_mode = native\nupscaler_sharpening = 0.8\n\
            upscaler_sharpener = nis\nray_reconstruction = off\n");
        scaled_defaults(&mut native, IMAGE_QUALITY, [1, 67, 0, 0, 1]);
        for ((key, _), (saved, reset)) in IMAGE_QUALITY.into_iter().zip([
            (4.0, 1.0), (1.0, 2.0 / 3.0), (0.8, 0.0), (2.0, 0.0), (0.0, 1.0),
        ]) {
            let o = opt(&mut native, key);
            o.env = None;
            assert_eq!(o.value(), Some(saved), "{key}");
            o.pick = None;
            assert_eq!(o.value(), Some(reset), "{key}");
        }
    }

    #[test]
    fn neural_profile_choices_survive_native_overrides_and_reset() {
        let mut all = opts("");
        let mut count = 0;
        for (index, (key, unit)) in NEURAL.into_iter().enumerate() {
            let def = larp_game::normal::SETTINGS.iter().find(|d| d.key == key).unwrap();
            let mut defaults = [UNSET; NEURAL.len()];
            for (pick, choice) in def.choices.iter().enumerate() {
                defaults[index] = neural_code(choice.value, unit);
                neural_defaults(&mut all, defaults);
                let o = opt(&mut all, key);
                assert_eq!(o.profile, Some(pick));
                assert_eq!(o.usual(), choice.text);
                assert_eq!(o.value(), Some(choice.value));
                let other = (pick + 1) % def.choices.len();
                o.pick = Some(other);
                assert_eq!(o.value(), Some(def.choices[other].value));
                o.pick = None;
                assert_eq!(o.value(), Some(choice.value));
                count += 1;
            }
            for unknown in [UNSET, 222] {
                defaults[index] = unknown;
                neural_defaults(&mut all, defaults);
                let o = opt(&mut all, key);
                assert_eq!(o.profile, None);
                assert_eq!(o.value(), None);
                assert_eq!(o.usual(), def.target.layer_default().unwrap());
            }
        }
        assert_eq!(count, 38);
    }

    #[test]
    fn rain_reset_restores_the_desktop_override_or_the_launcher() {
        for value in [None, Some(true), Some(false)] {
            for (file, pick) in [("", None), ("rain_fix = off", Some(0.0)), ("rain_fix = on", Some(1.0))] {
                let mut all = opts(file);
                rain_profile(&mut all, value);
                let o = opt(&mut all, "rain_fix");
                let profile = value.map(|on| f64::from(u8::from(on)));
                assert_eq!(o.value(), pick.or(profile));
                assert_eq!(o.usual(), value.map_or("launcher", |on| if on { "on" } else { "off" }));
                o.pick = None;
                assert_eq!(o.value(), profile);
            }
        }
    }

    #[test]
    fn screen_effects_follow_explicit_choices_after_reset_and_keep_safe_defaults() {
        let mut all = opts("");
        let count = all.iter().filter(|o| matches!(o.def.target, Target::ScreenEffect(_))).count();
        assert_eq!(EFFECTS.len(), count);
        for (index, (key, _)) in EFFECTS.into_iter().enumerate() {
            for value in [0, 1, UNSET, 2] {
                let mut defaults = [UNSET; EFFECTS.len()];
                defaults[index] = value;
                scaled_defaults(&mut all, EFFECTS, defaults);
                let o = opt(&mut all, key);
                let Target::ScreenEffect(effect) = o.def.target else { panic!("{key}") };
                assert_eq!(o.profile, (value <= 1).then_some(usize::from(value)));
                let on = if value <= 1 { value == 1 } else { effect.by_default() };
                assert_eq!(o.usual(), if on { "on" } else { "off" });
                o.pick = Some(usize::from(!on));
                assert_eq!(o.value(), Some(f64::from(u8::from(!on))));
                o.env = Some(f64::from(u8::from(on)));
                assert_eq!(o.value(), o.env);
                o.env = None;
                o.pick = None;
                assert_eq!(o.value().map_or(effect.by_default(), |v| v != 0.0), on);
            }
        }
    }

    #[test]
    fn early_lamp_choice_matches_the_menu_with_desktop_defaults_and_duplicates() {
        for (text, profile, expected) in [
            ("", None, true),
            ("", Some(false), false),
            ("shadow_smoothing = off\nshadow_smoothing = junk", Some(true), false),
            ("shadow_smoothing = on\nshadow_smoothing = default", Some(false), false),
            ("shadow_smoothing = 0\nshadow_smoothing = On", Some(false), true),
            ("shadow_smoothing = 1\nshadow_smoothing = 0", None, false),
        ] {
            let text = format!("[picture]\n{text}\n");
            assert_eq!(lamp_choice(&text, profile), expected);
            assert!(not_yet(&file::File::parse(&text)).is_empty());
            let mut all = opts(&text);
            let o = opt(&mut all, "shadow_smoothing");
            o.profile = profile.map(usize::from);
            assert_eq!(o.value() != Some(0.0), expected);
            for (v, on) in [("0", false), ("off", false), ("1", true), ("yes", true)] {
                o.env = meant(o.def, v);
                assert_eq!(o.value(), Some(f64::from(u8::from(on))));
            }
            o.env = meant(o.def, "unknown");
            assert_eq!(o.value() != Some(0.0), expected);
        }
    }

    #[test]
    fn warp_reset_uses_the_desktop_profile_after_native_values_and_environment() {
        let mut all = opts("[picture]\nframe_warp = off\nframe_warp_reach = 3.75\n");
        scaled_defaults(&mut all, WARP, [1, 19]);
        let mode = opt(&mut all, "frame_warp");
        assert_eq!(mode.value(), Some(0.0));
        mode.pick = None;
        assert_eq!(mode.value(), Some(1.0));
        let reach = opt(&mut all, "frame_warp_reach");
        reach.env = Some(5.0);
        assert_eq!(reach.value(), Some(5.0));
        reach.env = None;
        assert_eq!(reach.value(), Some(3.75));
        reach.custom = None;
        assert_eq!(reach.value(), Some(1.9));
        for (byte, expected) in [(10, 1.0), (15, 1.5), (19, 1.9), (25, 2.5), (30, 3.0), (40, 4.0)] {
            scaled_defaults(&mut all, WARP, [0, byte]);
            assert_eq!(opt(&mut all, "frame_warp").value(), Some(0.0));
            assert_eq!(opt(&mut all, "frame_warp_reach").value(), Some(expected));
        }
        for invalid in [[UNSET, UNSET], [2, 41]] {
            scaled_defaults(&mut all, WARP, invalid);
            for (key, _) in WARP {
                assert_eq!(opt(&mut all, key).value(), None);
            }
        }
    }

    #[test]
    fn warp_preserves_custom_reach_and_recovers_every_preset_including_1_9() {
        let mut all = opts("[picture]\nframe_warp = on\nframe_warp_reach = 3.75\n");
        opt(&mut all, "frame_warp_reach").env = None;
        let rows = shown_for(&all);
        let switch = rows.iter().find(|r| r.def.key == "frame_warp").unwrap();
        assert_eq!(switch.pick, Some(1));
        assert!(switch.fixed.is_none());
        let reach = rows.iter().find(|r| r.def.key == "frame_warp_reach").unwrap();
        assert_eq!(reach.usual, "1.9");
        assert_eq!(reach.custom, Some(("3.75".to_owned(), 5)));
        for (index, preset) in reach.def.choices.iter().enumerate() {
            let mut all = opts(&format!("[picture]\nframe_warp_reach = {}\n", preset.text));
            let row = opt(&mut all, "frame_warp_reach");
            row.env = None;
            assert_eq!(row.pick, Some(index));
            assert_eq!(row.custom, None);
            assert_eq!(row.value(), Some(preset.value));
        }
    }

    #[test]
    fn shared_warp_settings_are_live_in_the_menu() {
        let file = file::File::parse("[picture]\nframe_warp = on\nframe_warp_reach = 3.75\n");
        let mut opts = options(Path::new("settings.ini"), &file);
        for (key, value) in [("frame_warp", 1.0), ("frame_warp_reach", 3.75)] {
            let o = opt(&mut opts, key);
            o.env = None;
            assert_eq!(o.value(), Some(value));
            assert!(!o.def.ini_only() && !idle(o.def) && matches!(o.def.when, When::Now));
        }
        let reach = opt(&mut opts, "frame_warp_reach");
        assert_eq!(meant(reach.def, "0.1"), Some(0.5));
        assert_eq!(meant(reach.def, "20"), Some(15.0));
        assert_eq!(meant(reach.def, "NaN"), None);
        assert!(not_yet(&file).is_empty());
    }

    fn opt<'a>(all: &'a mut [Opt], key: &str) -> &'a mut Opt {
        all.iter_mut().find(|o| o.def.key == key).unwrap()
    }

    fn setting(key: &str) -> &'static Setting {
        SETTINGS.iter().find(|s| s.key == key).unwrap()
    }

    #[test]
    fn gestures_follow_the_desktop_until_overridden() {
        let mut all = opts("[controller]\ncontroller_touchpad=off\ncontroller_swipe_up=off\ncontroller_touchpad_sensitivity=bad\n");
        touch_defaults(&mut all, [3, 60, 1, 11, UNSET, 99, 14, 7, 8, UNSET, 16]);
        for (key, usual, chosen) in [
            ("controller_touchpad", "swipes", Some(0.0)),
            ("controller_touchpad_sensitivity", "10", Some(3.0)),
            ("controller_touchpad_invert", "on", Some(1.0)),
            ("controller_swipe_up", "d-pad up", Some(0.0)),
            ("controller_swipe_down", "d-pad down", None),
            ("controller_swipe_left", "d-pad left", None),
            ("controller_swipe_right", "d-pad right", Some(14.0)),
            ("controller_swipe_up_hold", "L2", Some(7.0)),
            ("controller_swipe_down_hold", "R2", Some(8.0)),
            ("controller_swipe_left_hold", "off", None),
            ("controller_swipe_right_hold", "touchpad click", Some(16.0)),
        ] {
            let o = opt(&mut all, key);
            assert_eq!((o.usual().as_str(), o.value()), (usual, chosen), "{key}");
            assert_eq!(o.def.page, larp_game::settings::Page::Controller);
            assert_eq!(o.def.when, When::Now);
            assert!(!idle(o.def) && !o.def.ini_only() && !o.def.at_launch() && !o.def.target.in_block());
        }
        for (index, (key, unit)) in TOUCH.into_iter().enumerate() {
            for (pick, entry) in setting(key).choices.iter().enumerate() {
                let mut values = [UNSET; TOUCH.len()];
                values[index] = (entry.value * f64::from(unit)).round() as u8;
                touch_defaults(&mut all, values);
                let o = opt(&mut all, key);
                o.pick = None;
                assert_eq!(o.profile, Some(pick));
                assert_eq!(o.value(), Some(entry.value));
            }
        }
    }

    #[test]
    fn edge_uses_each_saved_choice_and_distinguishes_off_from_default() {
        let mut all = opts("[controller]\ncontroller_edge_left_fn=off\ncontroller_edge_right_fn=7\ncontroller_edge_right_fn=bad\n");
        edge_defaults(&mut all, [16, UNSET, 2, 17]);
        for (key, usual, value) in [
            ("controller_edge_left_paddle", "touchpad click", Some(16.0)),
            ("controller_edge_right_paddle", "off", None),
            ("controller_edge_left_fn", "circle", Some(0.0)),
            ("controller_edge_right_fn", "off", Some(7.0)),
        ] {
            let o = opt(&mut all, key);
            assert_eq!(o.usual(), usual);
            assert_eq!(o.value(), value);
            assert_eq!(o.def.choices.len(), 17);
            assert_eq!(o.def.page, larp_game::settings::Page::Controller);
            assert!(!idle(o.def) && !o.def.ini_only() && !o.def.at_launch() && !o.def.target.in_block());
            assert_eq!(o.def.when, When::Now);
            o.pick = choice(o.def, "default").unwrap();
            assert_eq!(o.value().unwrap_or_default(), if usual == "circle" { 2.0 } else if usual == "off" { 0.0 } else { 16.0 });
        }
    }

    #[test]
    fn stick_defaults_allow_live_overrides_and_restore_the_profile() {
        let mut all = opts("left_stick_curve=linear\nright_stick_sensitivity=200%\nright_stick_sensitivity=30%\n");
        stick_defaults(&mut all, [25, 1, 175, 0]);
        for (key, saved, normal, value) in [
            ("left_stick_sensitivity", "25%", "100%", 0.25),
            ("left_stick_curve", "quadratic", "linear", 0.0),
            ("right_stick_sensitivity", "175%", "100%", 2.0),
            ("right_stick_curve", "linear", "linear", 0.0),
        ] {
            let o = opt(&mut all, key);
            assert_eq!(o.usual(), saved);
            assert_eq!(o.value(), Some(value));
            assert!(!idle(o.def) && !o.def.ini_only() && !o.def.at_launch() && !o.def.target.in_block());
            assert!(matches!(o.def.when, When::Now));
            o.pick = choice(o.def, "default").unwrap();
            assert_eq!(o.text(o.value().unwrap()), saved);
            o.profile = None;
            assert_eq!(o.usual(), normal);
        }
        stick_defaults(&mut all, [0, 2, 201, UNSET]);
        for (key, _) in STICKS {
            assert_eq!(opt(&mut all, key).value(), None);
        }
    }

    #[test]
    fn alert_choices_and_reset_keep_the_profile_and_other_settings() {
        let mut all = opts("perf_alerts=off\nperf_alerts=typo\nperf_overlay=full\n");
        let o = opt(&mut all, "perf_alerts");
        o.profile = Some(2);
        assert_eq!(o.value(), Some(0.0));
        assert_eq!(o.usual(), "always");
        o.pick = choice(o.def, "auto").unwrap();
        assert_eq!(o.value(), Some(1.0));
        o.pick = choice(o.def, "default").unwrap();
        assert_eq!(o.value(), Some(2.0));
        assert_eq!(opt(&mut all, "perf_overlay").value(), Some(2.0));
    }

    #[test]
    fn standalone_f9_reset_shows_the_defaults_it_uses() {
        let mut all = opts("panel_position=bottom-right\noverlay_opacity=40%\n");
        assert_eq!(appearance_of(&all, None).position, 3);
        for (name, label) in [("panel_position", "top-left"), ("panel_side", "left"), ("overlay_opacity", "80%")] {
            let o = opt(&mut all, name);
            o.pick = choice(o.def, "default").unwrap();
            assert_eq!(o.usual(), label);
        }
        let reset = appearance_of(&all, None);
        assert_eq!((reset.position, reset.opacity), (0, 0.8));
        assert_eq!(reset, appearance_of(&opts(""), None));
    }

    #[test]
    fn opacity_ini_accepts_bare_percentages_and_ratios_without_rounding_to_a_preset() {
        for (menu, panel) in [("60", "95"), ("60%", "0.95"), ("0.60", "95%"), ("60.0", "95.0")] {
            let all = opts(&format!("[picture]\nmenu_opacity={menu}\npanel_opacity={panel}\n"));
            let style = appearance_of(&all, None);
            assert_eq!((style.menu_opacity, style.panel_opacity), (Some(0.6), Some(0.95)));
        }
        for (i, percent) in (40..=100).step_by(5).enumerate() {
            let all = opts(&format!("menu_opacity={percent}\npanel_opacity={percent}"));
            let style = appearance_of(&all, None);
            let expected = Some(percent as f32 / 100.0);
            assert_eq!((style.menu_opacity, style.panel_opacity), (expected, expected));
            assert_eq!(named("panel_opacity", &percent.to_string()).unwrap(), Some(i));
        }
        for bad in ["39%", "101", "60.1", "0.951", "NaN", "inf"] {
            let all = opts(&format!("menu_opacity={bad}\npanel_opacity={bad}"));
            assert_eq!(appearance_of(&all, None), Appearance::default());
        }
    }

    #[test]
    fn independent_opacity_overrides_follow_the_global_setting_after_reset() {
        let mut all = opts("overlay_opacity=75%\nmenu_opacity=60%\npanel_opacity=0.95\n");
        appearance_defaults(&mut all, [0, 65, 100]);
        let style = appearance_of(&all, None);
        assert_eq!((style.opacity, style.menu_opacity, style.panel_opacity), (0.75, Some(0.6), Some(0.95)));
        let reset = appearance_of(&all, Some(("menu_opacity", None)));
        assert_eq!((reset.menu_opacity, reset.panel_opacity), (None, Some(0.95)));
        let shared = appearance_of(&all, Some(("overlay_opacity", None)));
        assert_eq!(shared, Appearance { opacity: 0.65, ..style });
        assert_eq!(appearance_of(&all, None), style);
        opt(&mut all, "panel_opacity").env = Some(0.5);
        assert_eq!(appearance_of(&all, Some(("panel_opacity", None))).panel_opacity, Some(0.5));
        let mut defaults = opts("menu_opacity=default\npanel_opacity=default\n");
        appearance_defaults(&mut defaults, [0, 65, 100]);
        assert_eq!(appearance_of(&defaults, None), Appearance { opacity: 0.65, ..Default::default() });
        for (key, env) in [("menu_opacity", "LARP_MENU_OPACITY"), ("panel_opacity", "LARP_PANEL_OPACITY")] {
            let def = setting(key);
            assert_eq!((def.env, def.choices.len(), def.when), (Some(env), 13, When::Now));
            assert!(!idle(def) && !def.at_launch() && !def.ini_only() && !def.target.in_block());
            for (i, choice) in def.choices.iter().enumerate() {
                let amount = (40 + 5 * i) as f64 / 100.0;
                assert_eq!(meant(def, choice.text), Some(amount));
                assert_eq!(named(key, choice.text).unwrap(), Some(i));
                let preview = appearance_of(&defaults, Some((key, Some(i))));
                let pair = if key == "menu_opacity" { (Some(amount as f32), None) } else { (None, Some(amount as f32)) };
                assert_eq!((preview.menu_opacity, preview.panel_opacity), pair);
            }
        }
    }

    #[test]
    fn overlay_appearance_preserves_native_and_legacy_preferences() {
        let mut all = opts("");
        assert_eq!(appearance_of(&all, None), Appearance::default());
        appearance_defaults(&mut all, [UNSET, 0, 255]);
        assert_eq!(appearance_of(&all, None), Appearance::default());
        appearance_defaults(&mut all, [0, 80, 100]);
        let desktop = Appearance::default();
        assert_eq!(appearance_of(&all, None), desktop);
        let mut all = opts("panel_side=right\npanel_scale=250%\noverlay_opacity=40%\nmenu_scale=115%\n");
        appearance_defaults(&mut all, [4, 65, 75]);
        let expected = Appearance { position: 1, opacity: 0.4, scale: 2.5, menu: 1.15, ..Default::default() };
        assert_eq!(appearance_of(&all, None), expected);
        assert_eq!(appearance_of(&all, Some(("overlay_opacity", None))).opacity, 0.65);
        assert_eq!(appearance_of(&all, Some(("panel_position", Some(5)))).position, 5);
        assert_eq!(appearance_of(&all, None), expected);
        opt(&mut all, "panel_position").pick = Some(2);
        assert_eq!(appearance_of(&all, None).position, 2);
        opt(&mut all, "panel_side").env = Some(0.0);
        assert_eq!(appearance_of(&all, None).position, 0);
        opt(&mut all, "panel_position").env = Some(3.0);
        assert_eq!(appearance_of(&all, None).position, 3);
    }

    #[test]
    fn overlay_percentages_and_positions_reject_invalid_overrides() {
        for (key, value, expected) in [
            ("menu_scale", "115", 1.15), ("menu_scale", "75%", 0.75), ("menu_scale", "0.95", 0.95),
            ("menu_opacity", "60", 0.6), ("panel_opacity", "0.85", 0.85),
            ("overlay_opacity", "40", 0.4), ("overlay_opacity", " 72.5% ", 0.73),
            ("panel_scale", "250%", 2.5), ("panel_scale", "50", 0.5), ("panel_scale", "1.24", 1.24),
            ("panel_position", " Bottom-Center ", 5.0), ("panel_side", "off", 0.0), ("panel_side", "right", 1.0),
        ] {
            assert_eq!(meant(setting(key), value), Some(expected));
        }
        for (key, value) in [
            ("menu_scale", "116"), ("menu_scale", "NaN"), ("overlay_opacity", "39%"), ("overlay_opacity", "101"),
            ("menu_opacity", "39%"), ("panel_opacity", "101%"), ("menu_opacity", "NaN"), ("panel_opacity", "inf"),
            ("panel_scale", "true"), ("panel_scale", "0.49"), ("panel_position", "on"), ("panel_position", "middle"),
        ] {
            assert_eq!(meant(setting(key), value), None);
        }
    }

    #[test]
    fn overlay_appearance_saves_choices_without_rewriting_legacy_keys() {
        let mut file = file::File::parse("[picture]\n; keep\npanel_side = left\nother = kept\n");
        for key in ["panel_position", "overlay_opacity", "menu_opacity", "panel_opacity", "menu_scale", "panel_scale"] {
            let def = setting(key);
            for (i, choice) in def.choices.iter().enumerate() {
                file.set(key, choice.text, def.page);
                let mut all = opts(&file.text());
                assert_eq!(opt(&mut all, key).pick, Some(i));
                assert!(file.text().contains("; keep\npanel_side = left\nother = kept\n"));
            }
            file.set(key, "default", def.page);
        }
        assert_eq!(appearance_of(&opts(&file.text()), None).position, 0);
    }

    #[test]
    fn overlay_cycles_restore_at_startup_without_touching_other_lines() {
        let def = setting("perf_overlay");
        assert_eq!((def.target.layer_default(), def.page, def.when), (Some("off"), larp_game::settings::Page::Picture, When::Now));
        assert!(!idle(def) && !def.at_launch() && !def.ini_only() && !def.target.in_block());
        let text = "[picture]\r\nperf_overlay = simple ; keep\r\nunknown = kept\r\n";
        let mut file = file::File::parse(text);
        for (mode, name) in [(2.0, "full"), (0.0, "default"), (1.0, "simple")] {
            let mut all = opts(&file.text());
            let o = opt(&mut all, "perf_overlay");
            assert!(advance_overlay(o));
            assert_eq!(o.value().unwrap_or(0.0), mode);
            file.set(def.key, o.pick.map_or("default", |i| def.choices[i].text), def.page);
            assert_eq!(file.text(), text.replace("simple", name));
            let mut reopened = opts(&file.text());
            assert_eq!(opt(&mut reopened, def.key).value().unwrap_or(0.0), mode);
        }
    }

    #[test]
    fn overlay_switch_is_temporary_and_keeps_the_saved_choice() {
        let mut all = opts("perf_overlay=1\n");
        let o = opt(&mut all, "perf_overlay");
        assert_eq!(o.value(), Some(1.0));
        for (word, value) in [("off", 0.0), ("0", 0.0), ("No", 0.0), ("false", 0.0), (" mini ", 1.0),
                              ("small", 1.0), ("simple", 1.0), ("1", 2.0), ("full", 2.0), ("2", 2.0), ("yes", 2.0)] {
            assert_eq!(meant(o.def, word), Some(value));
        }
        for word in ["", "3", "broken"] {
            assert_eq!(meant(o.def, word), None);
        }
        o.env = meant(o.def, "1");
        for next in [0.0, 1.0, 2.0] {
            assert!(!advance_overlay(o));
            assert_eq!((o.value(), o.pick), (Some(next), Some(1)));
        }
    }

    #[test]
    fn cycling_off_overrides_a_visible_desktop_default() {
        let mut all = opts("perf_overlay=default\n");
        let o = opt(&mut all, "perf_overlay");
        o.profile = o.def.choice_index("full");
        assert_eq!(o.usual(), "full");
        assert!(advance_overlay(o));
        assert_eq!((o.value(), o.pick), (Some(0.0), Some(0)));
        o.pick = None;
        assert_eq!(o.value(), Some(2.0));
    }

    #[test]
    fn shortcut_defaults_follow_the_profile_but_remain_editable() {
        let mut all = opts("menu_key = default\nfirst_person_key = f7\n");
        shortcut_defaults(&mut all, [0x71, 0, 0]);
        let menu = opt(&mut all, "menu_key");
        assert_eq!((menu.pick, menu.shortcut(None), menu.usual().as_str()), (None, 0x71, "f2"));
        menu.pick = menu.def.choice_index("f3");
        assert_eq!(menu.shortcut(menu.pick), 0x72);
        assert_eq!(menu.shortcut(None), 0x71);
        assert_eq!(opt(&mut all, "panel_key").value(), Some(0.0));
        assert_eq!(opt(&mut all, "first_person_key").value(), Some(118.0));
        let mut native = opts("menu_key = F4\npanel_key = F1\n");
        shortcut_defaults(&mut native, [0x70, 0x78, UNSET]);
        let menu = native.iter().find(|o| o.def.key == "menu_key").unwrap();
        assert_eq!(menu.shortcut(menu.pick), 0x73);
        assert!(check_shortcut(&native, menu, None).is_err());
        let panel = native.iter().find(|o| o.def.key == "panel_key").unwrap();
        assert!(check_shortcut(&native, panel, panel.def.choice_index("f4")).is_err());
    }

    #[test]
    fn recovery_keeps_the_desktop_default_across_reset_and_restart() {
        let original = "menu_key=default\npanel_key=f2\n";
        let defaults = [0x71, 0x78, UNSET];
        let mut all = opts(original);
        shortcut_defaults(&mut all, defaults);
        let menu = opt(&mut all, "menu_key");
        assert_eq!(menu.shortcut(menu.pick), 0x79);
        assert_eq!(menu.usual(), "f2");
        let menu = all.iter().find(|o| o.def.key == "menu_key").unwrap();
        assert!(check_shortcut(&all, menu, None).is_err());
        let panel = opt(&mut all, "panel_key");
        panel.pick = panel.def.choice_index("f3");
        let mut saved = file::File::parse(original);
        saved.set(panel.def.key, "f3", panel.def.page);
        let menu = opt(&mut all, "menu_key");
        menu.pick = menu.def.choice_index("f1");
        assert_eq!(menu.shortcut(menu.pick), 0x70);
        let menu = all.iter().find(|o| o.def.key == "menu_key").unwrap();
        saved.set(menu.def.key, "default", menu.def.page);
        let live = menu.shortcut(None);
        assert_eq!(live, 0x71);
        let mut reopened = opts(&saved.text());
        shortcut_defaults(&mut reopened, defaults);
        let menu = opt(&mut reopened, "menu_key");
        assert_eq!(menu.shortcut(menu.pick), live);
    }

    #[test]
    fn shortcut_conflicts_always_leave_a_working_settings_key() {
        for (text, defaults, env) in [
            ("menu_key=f1\npanel_key=f1\n", [UNSET; 3], None),
            ("menu_key=F2\n", [UNSET, 0x71, UNSET], None),
            ("panel_key=f3\n", [0x72, UNSET, UNSET], None),
            ("", [0x73, 0x73, UNSET], None),
            ("menu_key=f1\npanel_key=off\n", [UNSET; 3], Some(112.0)),
            ("menu_key=off\n", [0, 0x79, 1], None),
        ] {
            let mut all = opts(text);
            opt(&mut all, "panel_key").env = env;
            shortcut_defaults(&mut all, defaults);
            let menu = opt(&mut all, "menu_key");
            assert_eq!(menu.shortcut(menu.pick), 0x79);
            let panel = opt(&mut all, "panel_key");
            assert_ne!(panel.shortcut(panel.pick), 0x79);
        }
    }

    #[test]
    fn shortcut_values_survive_round_trips_and_reject_reserved_or_invalid_keys() {
        for key in KEYS {
            let def = setting(key);
            assert!(!idle(def));
            let mut file = file::File::parse(&format!("[picture]\n{key} = default ; keep\nother = kept\n"));
            for (i, c) in def.choices.iter().enumerate() {
                file.set(key, c.text, def.page);
                let saved = file.text();
                assert!(saved.contains(" ; keep\nother = kept"));
                let mut all = opts(&saved);
                assert_eq!(opt(&mut all, key).pick, Some(i));
                assert_eq!(meant(def, c.text), Some(c.value));
            }
            assert_eq!(choice(def, "default"), Some(None));
            if key != "menu_key" {
                assert_eq!(meant(def, "f10"), None);
            }
            for bad in ["1", "yes", "on", "f5-invalid", "0xffff"] {
                assert_eq!(meant(def, bad), None);
            }
        }
        let mut all = opts("panel_key = PgUp\npanel_key = f10\nfirst_person_key = disabled\n");
        let panel = opt(&mut all, "panel_key");
        panel.env = meant(panel.def, "print screen");
        assert_eq!(panel.value(), Some(44.0));
        panel.env = None;
        assert_eq!(panel.value(), Some(33.0));
        assert_eq!(opt(&mut all, "first_person_key").value(), Some(0.0));
    }

    #[test]
    fn environment_uses_displayed_multipliers_instead_of_extra_frames() {
        let def = setting("frame_generation");
        for n in 2..=6 {
            let expected = Some(f64::from(n - 1));
            for text in [format!("{n}"), format!(" {n}X "), format!("{n}.0")] {
                assert_eq!(meant(def, &text), expected, "{text}");
            }
        }
        for text in ["off", "false", "0"] {
            assert_eq!(meant(def, text), Some(0.0));
        }
        for text in ["on", "true", "1"] {
            assert_eq!(meant(def, text), Some(1.0));
        }
        for text in ["1x", "7", "7x", "2.5", "-1", "NaN", "inf", ""] {
            assert_eq!(meant(def, text), None, "{text}");
        }
    }

    #[test]
    fn higher_dlss_requests_round_trip_and_turn_off_without_changing_provider() {
        let mut saved = file::File::parse("[picture]\nframe_generator = dlss\nframe_generation = off\n");
        for (text, count) in [("5x", 4.0), ("6x", 5.0), ("off", 0.0)] {
            saved.set("frame_generation", text, setting("frame_generation").page);
            let mut all = opts(&saved.text());
            assert_eq!(opt(&mut all, "frame_generator").value(), Some(1.0));
            let setting = opt(&mut all, "frame_generation");
            assert_eq!(setting.value(), Some(count));
            assert_eq!(setting.text(count), text);
            assert_eq!(setting.pick, choice(setting.def, text).unwrap());
        }
    }

    #[test]
    fn the_last_good_value_counts_and_the_environment_before_it() {
        let mut all = opts("[picture]\nframe_rate = 30\nframe_rate = 40\nframe_rate = 45\nvignette = OFF\nvignette = typo\nheat_haze = off\nheat_haze = default\nwho = 1\nstray\n");
        assert_eq!(opt(&mut all, "frame_rate").value(), Some(40.0));
        assert_eq!((opt(&mut all, "vignette").value(), opt(&mut all, "heat_haze").value()), (Some(0.0), None));
        let rate = opt(&mut all, "frame_rate");
        rate.env = Some(144.0);
        assert_eq!((rate.value(), rate.text(144.0), rate.text(40.0)), (Some(144.0), "144".into(), "40".into()));
    }

    #[test]
    fn legacy_anti_lag_uses_the_same_choice_and_save_slot() {
        let mut all = opts("antilag2 = on\n");
        let lag = opt(&mut all, "anti_lag");
        assert_eq!(lag.pick, Some(1));
        assert_eq!(lag.def.env, Some("LARP_ANTI_LAG"));
        assert_eq!(meant(lag.def, "1"), Some(1.0));
        let mut file = file::File::parse("anti_lag = off\nantilag2 = on\n");
        file.set("anti_lag", "off", lag.def.page);
        assert_eq!(opt(&mut opts(&file.text()), "anti_lag").pick, Some(0));
        assert_eq!(opt(&mut opts("antilag2 = on\nanti_lag = off"), "anti_lag").pick, Some(0));
    }

    #[test]
    fn vram_file_and_environment_share_units_and_limits() {
        for (text, expected) in [
            ("6144", 6144.0), ("6500MB", 6500.0), ("6500", 6500.0), ("6500.5 MiB", 6501.0),
            ("512m", 512.0), ("6.5GB", 6656.0), ("7g", 7168.0), ("128", 131072.0),
            ("off", 0.0), ("0", 0.0), ("false", 0.0), ("no", 0.0),
        ] {
            let mut all = opts(&format!("vram_limit = {text}"));
            let limit = opt(&mut all, "vram_limit");
            assert_eq!(limit.def.env, Some("LARP_VRAM_LIMIT"));
            assert_eq!(limit.value(), Some(expected), "{text}");
            assert_eq!(meant(limit.def, text), Some(expected));
            assert_eq!(limit.text(expected), if expected == 0.0 { "off".into() } else { expected.to_string() });
            limit.env = meant(limit.def, "default");
            assert_eq!(limit.value(), Some(0.0));
        }
        for bad in ["129", "511MB", "129GB", "NaN", "inf", "-1", "on", "6Gi"] {
            let mut all = opts(&format!("vram_limit = 6500\nvram_limit = {bad}"));
            let limit = opt(&mut all, "vram_limit");
            assert_eq!(meant(limit.def, bad), None);
            assert_eq!(limit.value(), Some(6500.0));
        }
        let mut all = opts("vram_limit = 6500\nvram_limit = 6.5GB");
        assert_eq!(opt(&mut all, "vram_limit").pick, Some(4));
    }

    #[test]
    fn sync_interval_is_opt_in_and_follows_the_screen_and_title_default() {
        let mut all = opts("frame_rate = sync\nsync_interval = 3\nlive_vsync = half\n");
        frame_rate_default(&mut all, Some(25));
        let shown = shown_for(&all);
        let row = shown.iter().find(|o| o.def.key == "sync_interval").unwrap();
        assert_eq!(row.pick, Some(2));
        assert!(row.fixed.is_none() && matches!(row.def.when, When::Reset));
        assert!(opt(&mut all, "frame_rate").by_interval());
        for (hz, rate) in [(None, 20), (Some(0), 20), (Some(120), 40), (Some(144), 48), (Some(59), 19)] {
            assert_eq!(interval_rate(&all, hz), Some(rate));
        }
        assert_eq!(opt(&mut all, "live_vsync").value(), Some(2.0));
        let interval = opt(&mut all, "sync_interval");
        interval.pick = None;
        interval.own = Some(4.0);
        assert_eq!(interval_rate(&all, Some(120)), Some(30));
        opt(&mut all, "frame_rate").env = Some(90.0);
        assert_eq!(interval_rate(&all, Some(120)), None);
        let cap = opt(&mut all, "frame_rate");
        cap.env = None;
        cap.pick = None;
        assert_eq!(cap.given(None), Some(25.0));
        assert_eq!(interval_rate(&all, Some(120)), None);
        for name in ["0", "0.0", "-0", "default", "auto", "60"] {
            let mut all = opts(&format!("frame_rate = {name}\nsync_interval = 4\n"));
            frame_rate_default(&mut all, Some(0));
            assert_eq!(interval_rate(&all, Some(120)), None);
            assert!(opt(&mut all, "frame_rate").given(None).unwrap() > 0.0);
        }
    }

    #[test]
    fn interval_edits_and_reset_reach_the_game_without_replacing_an_explicit_cap() {
        let _guard = crate::d3d::tests::one_at_a_time();
        let mut bytes = vec![0u8; BLOCK_SIZE];
        let block = Block(bytes.as_mut_ptr());
        let mut s = State { last_view: None, buttons: Default::default(), path: PathBuf::new(), unread: None,
            opts: opts("frame_rate = 60\nsync_interval = 3\n"), output: None, changed: Vec::new() };
        // SAFETY: the synthetic block belongs to this test.
        unsafe {
            block.put(0x664, Kind::U32, 2.0);
            applying_with_refresh(&mut s, block, &hdr_refresh::Refresh::new(), false);
            assert_eq!(block.get(0x664, Kind::U32), 3.0);
            for (key, text, cap, interval) in [
                ("sync_interval", "4", 60.0, 4.0), ("frame_rate", "sync", 30.0, 4.0),
                ("sync_interval", "1", 120.0, 1.0), ("sync_interval", "3", 40.0, 3.0),
                ("sync_interval", "default", 60.0, 2.0), ("frame_rate", "default", 60.0, 2.0),
            ] {
                let o = opt(&mut s.opts, key);
                o.pick = choice(o.def, text).unwrap();
                s.changed.push(key);
                change_for_display(&mut s, block, false, Some(120));
                assert_eq!((block.get(0x660, Kind::U32), block.get(0x664, Kind::U32)), (cap, interval));
            }
        }
        crate::render::frames::limit(None);
    }

    #[test]
    fn sync_uses_physical_refresh_for_the_game_clock_at_startup_and_after_a_move() {
        let _guard = crate::d3d::tests::one_at_a_time();
        let mut bytes = vec![0u8; BLOCK_SIZE];
        let block = Block(bytes.as_mut_ptr());
        let mut s = State { last_view: None, buttons: Default::default(), path: PathBuf::new(), unread: None,
            opts: opts("frame_rate = 25\n"), output: None, changed: Vec::new() };
        let cap = opt(&mut s.opts, "frame_rate");
        cap.env = meant(cap.def, " Sync ");
        // SAFETY: the synthetic settings block belongs to this test.
        unsafe {
            block.put(0x664, Kind::U32, 2.0);
            apply_for_display(&mut s, block, &hdr_refresh::Refresh::new(), false, Some(120));
            assert_eq!(block.get(0x660, Kind::U32), 60.0);
            for (hz, target) in [(144, 72.0), (60, 30.0), (120, 60.0)] {
                s.changed.push("frame_rate");
                change_for_display(&mut s, block, false, Some(hz));
                assert_eq!(block.get(0x660, Kind::U32), target);
                assert_eq!(block.get(0x664, Kind::U32), 2.0);
            }
        }
        crate::render::frames::limit(None);
    }

    #[test]
    fn the_screens_own_rate_is_never_what_the_engine_gets_as_it_stands() {
        let mut all = opts("frame_rate = auto\nlod_scale = 2\n");
        let rate = opt(&mut all, "frame_rate");
        assert_eq!((rate.value(), rate.text(AUTO_RATE), rate.by_screen()), (Some(AUTO_RATE), "auto".into(), true));
        assert_eq!([None, Some(120), Some(143), Some(360)].map(|hz| rate.given(hz)), [60.0, 120.0, 144.0, 360.0].map(Some));
        // The game's clock moves on by a frame of that rate at the least: what is shown never comes faster.
        assert_eq!([None, Some(24), Some(60), Some(120), Some(144), Some(165), Some(240), Some(500)].map(below), [60, 23, 59, 116, 138, 157, 224, 430]);
        assert!((24..=1000).all(|hz| below(Some(hz)) < hz && below(Some(hz)) <= auto_frame_rate(Some(hz))));
        // Any other rate goes as it is, whatever the screen.
        rate.pick = choice(rate.def, "30").unwrap();
        assert_eq!((rate.by_screen(), rate.given(Some(120))), (false, Some(30.0)));
        assert_eq!(opt(&mut all, "lod_scale").given(Some(120)), opt(&mut all, "lod_scale").value());
    }

    #[test]
    fn a_variable_may_say_it_in_its_own_words() {
        let all = [
            ("frame_rate", " Auto ", Some(AUTO_RATE)),
            ("frame_rate", " SyNc ", Some(0.0)),
            ("frame_rate", "144", Some(144.0)),
            ("frame_rate", "0", None),
            ("frame_rate", "fast", None),
            ("traffic_density", "75%", Some(0.75)),
            ("traffic_density", "0.5", Some(0.5)),
            ("traffic_density", "9", None),
            ("display_mode", " Windowed ", Some(0.0)),
            ("display_mode", "fullscreen", Some(1.0)),
            ("resolution", "2560x1440", Some(size(2560, 1440))),
            ("resolution", "2560x1441", None),
            ("hdr", "true", Some(1.0)),
            ("hdr", "1", Some(1.0)),
            ("hdr_paper_white", "217", Some(217.0)),
            ("hdr_paper_white", "50", Some(80.0)),
            ("hdr_paper_white", "700", Some(500.0)),
            ("hdr_paper_white", "NaN", None),
            ("live_vsync", "1", Some(1.0)),
            ("live_vsync", "true", Some(1.0)),
            ("live_vsync", "0", Some(0.0)),
            ("live_vsync", "Half", Some(2.0)),
            ("live_vsync", "4", Some(4.0)),
            ("live_vsync", "5", None),
            ("upscaler", "off", Some(0.0)),
            ("upscaler", "taa", Some(0.0)),
            ("upscaler", "native", Some(0.0)),
            ("upscaler", "dlss", Some(1.0)),
            ("upscaler", "fsr", Some(2.0)),
            ("upscaler", "XeSS", Some(3.0)),
            ("frame_generator", "xess", Some(3.0)),
            ("frame_generator", "fsr", Some(2.0)),
            ("frame_generation", "4x", Some(3.0)),
            ("frame_generation", "5x", Some(4.0)),
            ("frame_generation", "6x", Some(5.0)),
            ("frame_generation", "7x", None),
            ("upscaler", "auto", Some(4.0)),
            ("upscaler_sharpening", "0.4", Some(0.4)),
            ("upscaler_sharpening", "40%", Some(0.4)),
            ("upscaler_sharpening", " OFF ", Some(0.0)),
            ("upscaler_sharpening", "0.375", Some(0.375)),
            ("upscaler_sharpening", "101%", None),
            ("upscaler_sharpening", "NaN", None),
            ("upscaler_sharpener", "rcas", Some(0.0)),
            ("upscaler_sharpener", "CAS", Some(1.0)),
            ("upscaler_sharpener", " nis ", Some(2.0)),
            ("upscaler_sharpener", "2", Some(2.0)),
            ("upscaler_sharpener", "on", None),
            ("first_person", "1", Some(1.0)),
            ("full_reflections", "on", Some(1.0)),
            ("anisotropic_filtering", "8x", Some(8.0)),
            ("anisotropic_filtering", "32", Some(16.0)),
            ("perf_overlay", "mini", Some(1.0)),
            ("perf_overlay", "1", Some(2.0)),
            ("perf_overlay", "full", Some(2.0)),
        ];
        for (key, text, want) in all {
            assert_eq!(meant(setting(key), text), want, "{key}={text}");
        }
    }

    #[test]
    fn observed_choices_follow_live_values_and_the_launch_preset() {
        let mut all = opts("ray_reconstruction_preset = F\ntexture_detail = full\n");
        let rr = opt(&mut all, "ray_reconstruction_preset");
        rr.started = rr.def.choice_index("E");
        assert_eq!(observed_choice(rr).as_deref(), Some("E"));
        rr.env = Some(4.0);
        assert_eq!(observed_choice(rr).as_deref(), Some("D"));
        let textures = opt(&mut all, "texture_detail");
        assert_eq!(observed_choice(textures).as_deref(), Some("full"));
        textures.pick = textures.def.choice_index("1 level down");
        assert_eq!(observed_choice(textures).as_deref(), Some("1 level down"));
    }

    #[test]
    fn rr_nvidia_default_is_distinct_from_auto_and_reset() {
        use larp_game::settings::RR_NVIDIA_DEFAULT;
        let key = "ray_reconstruction_preset";
        let def = setting(key);
        for name in ["default", " DEFAULT ", "nvidia"] {
            assert_eq!(meant(def, name), Some(RR_NVIDIA_DEFAULT));
        }
        for (name, value) in [
            ("nvidia", Some(RR_NVIDIA_DEFAULT)), ("default", None), ("auto", Some(0.0)), ("0", Some(0.0)),
        ] {
            for alias in ["rr_preset", key] {
                let mut all = opts(&format!("{key} = E\n{alias} = {name}\n"));
                let o = opt(&mut all, key);
                o.env = None;
                assert_eq!(o.value(), value, "{alias} = {name}");
                o.env = meant(def, "default");
                assert_eq!(o.value(), Some(RR_NVIDIA_DEFAULT));
                assert_eq!(o.text(o.value().unwrap()), "nvidia");
                o.env = None;
                assert_eq!(o.value(), value);
            }
        }
    }

    #[test]
    fn rr_settings_accept_live_switch_and_startup_presets() {
        assert_eq!(meant(setting("ray_reconstruction"), "1"), Some(1.0));
        for (name, n) in [("auto", 0.0), ("d", 4.0), ("E", 5.0), ("F", 6.0), ("6", 6.0)] {
            assert_eq!(meant(setting("ray_reconstruction_preset"), name), Some(n));
        }
        let options = opts("ray_reconstruction = on\nrr_preset = E\nray_reconstruction_preset = F\n");
        let value = |key| options.iter().find(|o| o.def.key == key).unwrap().value();
        assert_eq!(value("ray_reconstruction"), Some(1.0));
        assert_eq!(value("ray_reconstruction_preset"), Some(6.0));
    }

    #[test]
    fn shared_sharpness_uses_normal_numbers_without_changing_native_aliases() {
        let key = "texture_sharpness";
        let pick = |text: &str, shared| {
            let file = file::File::parse(text);
            let mut all = options_for(Path::new("settings.ini"), &file, shared);
            let o = opt(&mut all, key);
            o.pick.map(|i| o.def.choices[i].text)
        };
        for (value, normal, native) in [
            ("0", "sharp", Some("off")), ("1", "soft", Some("sharp")), ("2", "off", None),
            ("sharp", "sharp", Some("sharp")), ("soft", "soft", Some("soft")), ("off", "off", Some("off")),
        ] {
            let text = format!("{key} = {value}\n{key} = bad\n");
            assert_eq!(pick(&text, true), Some(normal), "{value}");
            assert_eq!(pick(&text, false), native, "{value}");
            assert_eq!(pick(&format!("{text}{key} = default\n"), true), None);
        }
    }

    #[test]
    fn sampler_settings_have_the_same_meaning_in_the_file_and_the_environment() {
        for (key, name, default, cases) in [
            ("texture_sharpness", "LARP_SECONDARY_MIP_BIAS", "sharp", &[
                ("sharp", 0.0), ("1", 0.0), ("TRUE", 0.0), ("on", 0.0), ("yes", 0.0), ("soft", 1.0),
                ("off", 2.0), ("0", 2.0), ("no", 2.0), ("false", 2.0),
            ][..]),
            ("anisotropic_filtering", "LARP_ANISO", "16x", &[
                ("on", 16.0), ("16", 16.0), ("16X", 16.0), ("1", 16.0), ("true", 16.0), ("yes", 16.0),
                ("off", 0.0), ("0", 0.0), ("false", 0.0), ("no", 0.0),
            ][..]),
            ("texture_bias", "LARP_MIP_BIAS", "off", &[
                ("auto", MIP_BIAS_AUTO), ("auto-soft", MIP_BIAS_AUTO_SOFT), ("auto_soft", MIP_BIAS_AUTO_SOFT),
                ("-0.5", -0.5), ("-0.35", -0.35), ("off", 0.0), ("0", 0.0), ("0.0", 0.0), ("-16", -16.0), ("16", 16.0),
            ][..]),
        ] {
            let def = setting(key);
            assert_eq!((def.env, def.target.layer_default()), (Some(name), Some(default)));
            assert!(!def.at_launch() && !def.ini_only() && !idle(def) && !def.target.in_block());
            assert_eq!(def.when, When::Now);
            for &(text, value) in cases {
                assert_eq!(meant(def, text), Some(value), "{name}={text}");
                let mut all = opts(&format!("{key} = {text}\n"));
                assert_eq!(opt(&mut all, key).value(), Some(value), "{key}={text}");
            }
        }
    }

    #[test]
    fn a_custom_bias_is_exact_and_only_another_valid_choice_replaces_it() {
        let key = "texture_bias";
        let def = setting(key);
        assert_eq!(meant(def, "default"), Some(0.0));
        for bad in ["-100", "-101", "NaN", "inf", "-inf", "-16.01", "16.01", "true"] {
            assert_eq!(meant(def, bad), None);
            assert_eq!(choice(def, bad), None);
        }
        let mut all = opts("texture_bias = auto\ntexture_bias = -0.35\ntexture_bias = -100\n");
        let bias = opt(&mut all, key);
        assert_eq!((bias.value(), bias.pick), (Some(-0.35), None));
        for (v, text) in [(0.0, "off"), (MIP_BIAS_AUTO, "auto"), (MIP_BIAS_AUTO_SOFT, "auto-soft"), (-0.35, "-0.35"), (0.00001, "0.00001")] {
            assert_eq!(bias.text(v), text);
        }
        bias.env = meant(def, "auto-soft");
        assert_eq!(bias.value(), Some(MIP_BIAS_AUTO_SOFT));
        for (text, value) in [("default", None), ("off", Some(0.0)), ("-1", Some(-1.0)), ("0.00001", Some(0.00001))] {
            let mut all = opts(&format!("texture_bias = -0.35\ntexture_bias = {text}\n"));
            assert_eq!(opt(&mut all, key).value(), value);
        }
    }

    #[test]
    fn scene_adjustments_accept_the_same_units_in_the_file_and_environment() {
        for (key, text, want) in [
            ("color_filter", "off", 0.0),
            ("color_filter", "35%", 35.0),
            ("color_filter", "35", 35.0),
            ("color_filter", "0.35", 35.0),
            ("color_filter", "1%", 1.0),
            ("color_filter", "1", 100.0),
            ("color_filter", "0.5", 50.0),
            ("exposure", "off", 0.0),
            ("exposure", "-0.3", -0.3),
            ("exposure", "+2", 2.0),
            ("exposure", "-2.0", -2.0),
        ] {
            assert_eq!(meant(setting(key), text), Some(want));
            let mut all = opts(&format!("{key} = {text}\n{key} = NaN\n"));
            let o = opt(&mut all, key);
            assert_eq!(o.value(), Some(want));
            assert_eq!(o.pick, o.def.choices.iter().position(|c| c.value == want));
            o.env = Some(0.0);
            assert_eq!(o.value(), Some(0.0));
        }
        for (key, bad) in [("color_filter", ["-1", "101%", "inf"]), ("exposure", ["-2.01", "+2.00001", "NaN"])] {
            assert!(bad.iter().all(|v| meant(setting(key), v).is_none()));
            assert_eq!(meant(setting(key), "default"), Some(0.0));
            let mut all = opts(&format!("{key} = 0.37\n{key} = default\n"));
            assert_eq!(opt(&mut all, key).value(), None);
        }
    }

    #[test]
    fn taa_off_survives_boot_switches_and_failure_without_rewriting_the_file() {
        for title in [0, 1, 2] {
            let mut storage = vec![0u128; BLOCK_SIZE.div_ceil(16)];
            let block = Block(storage.as_mut_ptr().cast());
            let file = file::File::parse("taa = 0\n");
            let mut s = State { last_view: None, path: PathBuf::new(), unread: None,
                opts: options(Path::new("settings.ini"), &file), output: None, changed: Vec::new(),
                buttons: Default::default() };
            s.opts.retain(|o| o.def.key == "taa");
            let target = s.opts[0].def.target;
            let saved = s.opts[0].pick;
            let positive = f64::from(title.max(1));
            // SAFETY: this aligned settings block belongs to the test.
            unsafe {
                block.takes(target, f64::from(title));
                applying_with_refresh(&mut s, block, &hdr_refresh::STARTUP, true);
                assert_eq!(block.has(target), Some(positive));
                for (external, expected) in [(false, 0.0), (true, positive), (false, 0.0)] {
                    assert!(changing_with_jitter(&mut s, block, external).contains("taa"));
                    assert_eq!(block.has(target), Some(expected));
                    assert!(changing_with_jitter(&mut s, block, external).is_empty());
                    assert_eq!(s.opts[0].pick, saved);
                    assert_eq!(s.opts[0].value(), Some(0.0));
                    assert_eq!(s.opts[0].own, Some(f64::from(title)));
                }
            }
            assert_eq!(file.text(), "taa = 0\n");
        }
    }

    #[test]
    fn taa_switches_preserve_pending_edits_defaults_and_explicit_opt_out() {
        assert!(!jitter_required(false, None));
        assert!(jitter_required(true, None));
        for text in ["", "0", "true", "01"] {
            assert!(jitter_required(true, Some(text)));
        }
        let mut storage = vec![0u128; BLOCK_SIZE.div_ceil(16)];
        let block = Block(storage.as_mut_ptr().cast());
        let mut s = State { last_view: None, path: PathBuf::new(), unread: None,
            opts: opts("taa = 0\n"), output: None, changed: Vec::new(), buttons: Default::default() };
        let target = setting("taa").target;
        // SAFETY: this aligned settings block belongs to the test.
        unsafe {
            block.takes(target, 2.0);
            applying_with_refresh(&mut s, block, &hdr_refresh::STARTUP, false);
            assert_eq!(block.has(target), Some(0.0));
            for (pick, protect, expected) in [("1", true, 1.0), ("default", true, 2.0),
                ("0", true, 2.0), ("0", jitter_required(true, Some(" 1 ")), 0.0), ("2", false, 2.0)] {
                let taa = opt(&mut s.opts, "taa");
                taa.pick = choice(taa.def, pick).unwrap();
                s.changed.push("taa");
                assert!(changing_with_jitter(&mut s, block, protect).contains("taa"));
                assert!(s.changed.is_empty());
                assert_eq!(block.has(target), Some(expected));
            }
        }
    }

    #[test]
    fn frame_limit_reaches_the_title_and_resets_to_the_profile() {
        let mut storage = vec![0u128; BLOCK_SIZE.div_ceil(16)];
        let block = Block(storage.as_mut_ptr().cast());
        let key = "frame_rate";
        let mut s = State { last_view: None, path: PathBuf::new(), unread: None, opts: opts(""),
            output: None, changed: Vec::new(), buttons: Default::default() };
        let rate = setting(key);
        let Target::Field { at, kind: Kind::U32 } = rate.target else { panic!("expected a frame cap") };
        // SAFETY: the test owns this aligned title settings block.
        unsafe {
            block.put(at, Kind::U32, 30.0);
            applying(&mut s, block);
            assert_eq!(block.get(at, Kind::U32), 60.0);
            assert_eq!(opt(&mut s.opts, key).own, Some(30.0));

            frame_rate_default(&mut s.opts, Some(25));
            assert_eq!(opt(&mut s.opts, key).usual(), "25");
            for (value, expected) in [("default", 25.0), ("120", 120.0), ("default", 25.0)] {
                opt(&mut s.opts, key).pick = choice(rate, value).unwrap();
                s.changed.push(key);
                changing(&mut s, block);
                assert_eq!(block.get(at, Kind::U32), expected);
            }
            frame_rate_default(&mut s.opts, Some(999));
            assert_eq!(opt(&mut s.opts, key).given(None), Some(60.0));
        }
        for def in rate.choices {
            let mut all = opts(&format!("frame_rate = {}\n", def.text));
            frame_rate_default(&mut all, Some(25));
            let cap = opt(&mut all, key);
            assert_eq!(cap.value(), Some(def.value));
            if def.value == AUTO_RATE {
                assert_eq!(cap.given(Some(143)), Some(144.0));
                assert_eq!(cap.given(Some(60)), Some(60.0));
            } else {
                assert_eq!(cap.given(Some(143)), Some(def.value));
            }
        }
    }

    #[test]
    fn normal_frame_limit_applies_to_the_game_without_a_saved_override() {
        let mut all = opts("frame_rate = default\n");
        let rate = opt(&mut all, "frame_rate");
        rate.own = Some(30.0);
        assert_eq!(rate.value(), None);
        assert_eq!(rate.usual(), "60");
        assert_eq!(rate.given(Some(144)), Some(60.0));
        rate.pick = rate.def.choice_index("30");
        assert_eq!(rate.given(None), Some(30.0));
        rate.env = Some(90.0);
        assert_eq!(rate.given(None), Some(90.0));
    }

    #[test]
    fn startup_report_keeps_saved_choices_when_overridden_or_unavailable() {
        let mut all = opts("upscaler = off\nupscaler = dlss\nupscaler = invalid\nsync_interval = 2\nscaling_mode = 1/2\ntexture_bias = -0.8125\nexposure = 0.00001\n");
        opt(&mut all, "upscaler").env = Some(2.0);
        opt(&mut all, "upscaler_sharpening").env = Some(0.00001);
        let mut report = startup_report(&all, None);
        frame_rate_default(&mut all, Some(25));
        opt(&mut all, "upscaler").profile = Some(0);
        opt(&mut all, "texture_bias").profile = Some(0);
        opt(&mut all, "upscaler_sharpening").profile = Some(0);
        desktop_report(&mut report, &all);
        assert_eq!(report.total, all.len() - 1);
        assert_eq!(report.saved.len(), 5);
        assert!(report.saved.iter().any(|s| s == "sync_interval=2"));
        assert!(report.saved.iter().any(|s| s == "exposure=0.00001"));
        assert!(report.saved.iter().any(|s| s == "upscaler=dlss"));
        assert!(report.saved.iter().any(|s| s == "texture_bias=-0.8125"));
        assert_eq!(report.desktop, ["frame_rate=25"]);
        assert_eq!(report.fixed, ["upscaler=fsr (LARP_UPSCALER)", "upscaler_sharpening=0.00001 (LARP_SHARPENING)"]);
        assert!(report.saved.iter().any(|s| s == "scaling_mode=1/2"));
        assert_eq!(opt(&mut all, "upscaler").value(), Some(2.0));
    }

    #[test]
    fn startup_report_separates_output_and_does_not_guess_the_provider() {
        let mut all = opts("frame_generation = 6x\nframe_generator = dlss\nray_reconstruction = on\nreflex = on\n");
        let saved = startup_report(&all, None);
        assert_eq!(saved.output, None);
        assert!(saved.fixed.is_empty());
        assert_eq!(saved.saved.len(), 4);
        assert!(saved.saved.iter().any(|s| s == "frame_generation=6x"));
        for (w, h, patched, source) in [(1920, 1080, false, "LARP_RESOLUTION"), (5120, 1440, true, "the ultrawide patch")] {
            opt(&mut all, "resolution").env = Some(size(w, h));
            let target = patched.then(|| crate::ultrawide::UltrawideTarget { output: (w, h), ui: larp_ultrawide::ui_size((w, h)) });
            let report = startup_report(&all, target);
            assert_eq!(report.saved, saved.saved);
            assert_eq!(report.output, Some(format!("{w}x{h} from {source}")));
            assert!(report.fixed.is_empty());
        }
    }

    #[test]
    fn startup_report_keeps_the_requested_size_alongside_a_failed_patch_fallback() {
        let mut all = opts("");
        opt(&mut all, "resolution").env = Some(size(5120, 1440));
        let report = startup_report(&all, None);
        assert_eq!(report.output.as_deref(), Some("2560x1440 (requested 5120x1440 via LARP_RESOLUTION)"));
        assert!(report.fixed.is_empty());
    }

    #[test]
    fn startup_report_keeps_off_grid_environment_values_exact() {
        let mut all = opts("");
        for (key, raw) in [
            ("crowd_density", "0.00005"), ("traffic_density", "0.99999"), ("draw_scale", "0.99996"),
            ("hdr_paper_white", "203.00001"),
        ] {
            let o = opt(&mut all, key);
            let value = meant(o.def, raw).unwrap();
            assert_eq!(startup_text(o, value), raw, "{key}");
            assert_eq!(meant(o.def, &startup_text(o, value)), Some(value));
        }
        // Overlay settings intentionally round to whole percentage points on input.
        for (key, raw, shown) in [("panel_scale", "0.99999", "100%"), ("menu_opacity", "0.80123", "80%")] {
            let o = opt(&mut all, key);
            let value = meant(o.def, raw).unwrap();
            assert_eq!(startup_text(o, value), shown);
            assert_eq!(meant(o.def, shown), Some(value));
        }
    }

    #[test]
    fn conditional_controls_follow_the_installed_runtimes() {
        let text = "reflex = on\nhdr = off\ndepth_of_field = off\nvignette = on\naim_vignette = off\nframe_generation = 2x\nframe_generator = dlss\nray_reconstruction = off\nframe_rate = 60\npanel_scale = 100%\n";
        let missing: Vec<_> = opts(text).iter().filter(|o| o.value().is_some() && idle(o.def)).map(|o| o.def.key).collect();
        let mut want = vec!["ray_reconstruction"];
        if !streamline::there() { want.push("reflex"); }
        if !framegen::available() { want.extend(["frame_generation", "frame_generator"]); }
        want.sort_by_key(|k| SETTINGS.iter().position(|s| s.key == *k));
        assert_eq!(missing, want);
    }

    #[test]
    fn a_file_of_the_program_before_brings_no_heap_of_warnings() {
        use before::Says::*;
        let text = "exposure = 0.5\nhdr_peak_nits = default\nlive_drop_late = DEFAULT\nquality_preset = ultra\nf10_menu_style = dock_right\nreflex = boost\nexposur = 1\n";
        let file = file::File::parse(text);
        // (What has a key here and nothing behind it is named with the options.)
        assert_eq!(not_yet(&file), ["f10_menu_style = dock_right"]);
        let said: Vec<_> = file.entries().filter(|e| !SETTINGS.iter().any(|s| s.key == e.key)).map(|e| before::says(e.key, e.value)).collect();
        assert_eq!(said, [Nothing, Nothing, Nothing, NotYet, Unknown]);
    }

    #[test]
    fn old_names_of_options_count_until_the_new_one_is_there() {
        for &(old, new) in legacy::LEGACY_KEY_ALIASES {
            let def = setting(new);
            let (first, last) = (&def.choices[0], def.choices.last().unwrap());
            let mut all = opts(&format!("{old} = {}\n", last.text));
            assert_eq!(opt(&mut all, new).value(), Some(last.value), "{old}");
            if old == "antilag2" {
                continue;
            }
            for text in [
                format!("{old} = {}\n{new} = {}\n", last.text, first.text),
                format!("{new} = {}\n{old} = {}\n", first.text, last.text),
            ] {
                assert_eq!(opt(&mut opts(&text), new).value(), Some(first.value), "{text}");
            }
            assert_eq!(opt(&mut opts(&format!("{new} = default\n{old} = {}\n", last.text)), new).value(), None, "{new}");
        }
    }

    #[test]
    fn options_only_other_versions_had_are_no_surprise() {
        use before::Says::*;
        for key in ["fov_third_on_foot", "film_grain", "hud_scale"] {
            assert_eq!(before::says(key, "default"), Nothing, "{key}");
            assert_eq!(before::says(key, "on"), NotYet, "{key}");
        }
        assert_eq!(opt(&mut opts("ray_regeneration = on"), "ray_regeneration").value(), Some(1.0));
        // (Without the card or its library it can still be turned off.)
        assert!(shown_for(&opts("ray_regeneration = on")).iter().any(|s| s.def.key == "ray_regeneration"));
        assert_eq!(before::says("preload_threads", "4"), Nothing);
    }

    #[test]
    fn shared_launcher_options_are_known() {
        let text = "[picture]
raw_reflections = on
full_reflections = on
anisotropic_filtering = 16x
perf_overlay = simple
panel_position = top-right
rain_fix = on
texture_sharpness = soft
anti_lag = on
neural_rendering_detail = default
hdr_black_level = default
[controller]
controller_light_bar = on
controller_remap_drone_square = default
right_stick_curve = default";
        let mut all = opts(text);
        for entry in file::File::parse(text).entries() {
            let key = native_key(entry.key);
            assert!(all.iter().any(|o| o.def.key == key) || before::says(key, entry.value) != before::Says::Unknown, "{key}");
        }
        for (key, value) in [("full_reflections", 1.0), ("anisotropic_filtering", 16.0), ("perf_overlay", 1.0), ("panel_position", 1.0), ("rain_fix", 1.0)] {
            let o = opt(&mut all, key);
            assert_eq!(o.value(), Some(value), "{key}");
            assert!(!idle(o.def) && !o.def.ini_only() && !o.def.target.in_block());
            assert_eq!(matches!(o.def.when, When::Reset), key == "full_reflections");
        }
        assert_eq!(opt(&mut opts("panel_position = top-left"), "panel_position").value(), Some(0.0));
        for (text, level) in [("off", 0), ("1", 16), ("2x", 2), ("4", 4), ("8X", 8), ("on", 16), ("16x", 16)] {
            let mut all = opts(&format!("anisotropic_filtering = {text}"));
            assert_eq!(opt(&mut all, "anisotropic_filtering").value(), Some(level.into()));
        }
    }

    #[test]
    fn a_choice_changes_one_line_of_the_players_file() {
        let folder = std::env::temp_dir().join(format!("hustler-settings-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("settings.ini");
        // None yet: all of it is written, and reads as nothing set.
        keep(&path, setting("first_person"), "on").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let set: Vec<_> = opts(&text).iter().filter(|o| o.value().is_some()).map(|o| o.def.key).collect();
        assert_eq!(set, ["first_person"]);
        std::fs::write(&path, "panel_position = top-left\n").unwrap();
        keep(&path, setting("panel_position"), "top-right").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "panel_position = top-right\n");
        // The player's own, with notes, other line ends and keys nobody here knows.
        let theirs = "; mine\r\n[picture]\r\nhdr = on ; for the TV\r\nsync_interval_of_mine = 1\r\nfirst_person = on\r\n";
        std::fs::write(&path, theirs).unwrap();
        keep(&path, setting("first_person"), "off").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), theirs.replace("first_person = on", "first_person = off"));
        // Somebody else wrote it meanwhile: theirs stays.
        assert!(write(&path, Some("what it was"), "ours").is_err());
        assert!(write(&path, None, "ours").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), theirs.replace("first_person = on", "first_person = off"));
        // Written with an editor that takes two bytes for a letter: read all the same, and written the usual way.
        let wide = |text: &str| [vec![0xFF, 0xFE], text.encode_utf16().flat_map(u16::to_le_bytes).collect()].concat();
        std::fs::write(&path, wide(theirs)).unwrap();
        keep(&path, setting("first_person"), "off").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), theirs.replace("first_person = on", "first_person = off"));
        // Somebody has it for himself for a moment.
        let held = std::fs::File::options().read(true).share_mode(0).open(&path).unwrap();
        assert!(std::fs::read(&path).is_err());
        std::thread::scope(|s| {
            s.spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                drop(held);
            });
            keep(&path, setting("first_person"), "on").unwrap();
        });
        assert_eq!(std::fs::read_to_string(&path).unwrap(), theirs);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "nothing is left over");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_a_settled_target_overrides_the_list_including_auto() {
        for preset in larp_game::settings::RESOLUTIONS {
            let output = size_of(preset.value);
            if title_lists(output.0, output.1) {
                assert_eq!(run_size(output, None), output);
                continue;
            }
            let target = crate::ultrawide::UltrawideTarget { output, ui: larp_ultrawide::ui_size(output) };
            assert_eq!(run_size(output, Some(target)), output);
            assert_eq!(run_size((1920, 1080), Some(target)), output);
            assert_eq!(run_size(output, None), listed(output.0, output.1));
            assert_ne!(run_size(output, None), output);
        }
    }

    #[test]
    fn hdr_defaults_respect_native_selections_environment_and_reset() {
        let mut all = opts("hdr=off\nhdr_peak_brightness=800\nhdr_black_level=55\nhdr_paper_white=150\n");
        let defaults = [Some(1), Some(4000), Some(0), Some(75), Some(500)];
        hdr_defaults(&mut all, defaults);
        let values = |all: &mut [Opt]| HDR.map(|key| opt(all, key).value());
        assert_eq!(values(&mut all), [Some(0.0), Some(800.0), Some(55.0), Some(75.0), Some(150.0)]);
        for key in HDR {
            opt(&mut all, key).pick = named(key, "default").unwrap();
        }
        assert_eq!(values(&mut all), defaults.map(|v| v.map(f64::from)));
        assert_eq!(opt(&mut all, "hdr_peak_brightness").usual(), "4000");
        assert!(shown_for(&all).iter().any(|o| o.def.key == "hdr_brightness"));
        opt(&mut all, "hdr").env = Some(0.0);
        opt(&mut all, "hdr_paper_white").env = Some(203.0);
        assert_eq!(values(&mut all), [Some(0.0), Some(4000.0), Some(0.0), Some(75.0), Some(203.0)]);
        assert!(!shown_for(&all).iter().any(|o| o.def.key == "hdr_brightness"));
        hdr_defaults(&mut all, [Some(2), Some(65534), Some(101), Some(26), Some(79)]);
        assert!(HDR.into_iter().all(|key| opt(&mut all, key).profile.is_none()));
    }

    #[test]
    fn hdr_defaults_apply_at_start_and_return_after_a_live_reset() {
        let mut storage = vec![0u8; BLOCK_SIZE];
        let block = Block(storage.as_mut_ptr());
        let mut s = State { last_view: None, path: PathBuf::new(), unread: None, opts: opts("hdr=on\nhdr_brightness=90"),
            output: None, changed: Vec::new(), buttons: Default::default() };
        hdr_defaults(&mut s.opts, [Some(1), Some(2500), Some(0), Some(75), Some(203)]);
        // SAFETY: the test owns the entire synthetic title settings block.
        unsafe {
            block.put(0x488, Kind::U32, 50.0);
            block.put(0x474, Kind::U32, 50.0);
            applying(&mut s, block);
            assert_eq!(block.get(0x484, Kind::U32), 2500.0);
            assert_eq!(block.get(0x488, Kind::U32), 0.0);
            assert_eq!(block.get(0x474, Kind::U32), 90.0);
            opt(&mut s.opts, "hdr_brightness").pick = None;
            s.changed.push("hdr_brightness");
            changing(&mut s, block);
            assert_eq!(block.get(0x474, Kind::U32), 75.0);
        }
    }

    #[test]
    fn hdr_picture_controls_follow_the_requested_mode_without_losing_values() {
        let mut all = opts("[picture]\nhdr=off\nhdr_black_level=25\nhdr_paper_white=203\ngamma=15\n");
        let check = |all: &[Opt], hdr: bool| {
            let visible = shown_for(all);
            let has = |key: &str| visible.iter().any(|o| o.def.key == key);
            assert!(has("hdr"));
            assert_eq!(has("gamma"), !hdr);
            for key in ["hdr_peak_brightness", "hdr_black_level", "hdr_brightness", "hdr_paper_white"] {
                assert_eq!(has(key), hdr, "{key}");
            }
        };
        check(&all, false);
        opt(&mut all, "hdr").env = Some(1.0);
        check(&all, true);
        opt(&mut all, "hdr").env = None;
        opt(&mut all, "hdr").pick = named("hdr", "on").unwrap();
        check(&all, true);
        opt(&mut all, "hdr").env = Some(0.0);
        check(&all, false);
        assert_eq!(opt(&mut all, "hdr_black_level").value(), Some(25.0));
        assert_eq!(opt(&mut all, "hdr_paper_white").value(), Some(203.0));
    }

    #[test]
    fn hdr_refresh_keeps_the_profile_and_leaves_the_player_in_control() {
        let mut storage = vec![0u128; BLOCK_SIZE.div_ceil(16)];
        let block = Block(storage.as_mut_ptr().cast());
        let step = hdr_refresh::Refresh::new();
        let key = hdr_refresh::KEY;
        let mut s = State { last_view: None, path: PathBuf::new(), unread: None, opts: opts("hdr=on"), output: None,
            changed: Vec::new(), buttons: Default::default() };
        hdr_defaults(&mut s.opts, [Some(1), None, Some(100), None, None]);
        step.start(true, None);
        // SAFETY: an aligned private copy of the title settings block.
        unsafe {
            block.put(0x488, Kind::U32, 50.0);
            applying_with_refresh(&mut s, block, &step, false);
            assert_eq!(block.get(0x488, Kind::U32), 100.0);
            assert!(calibration_step(&s, block, &step));
            assert_eq!(block.get(0x488, Kind::U32), 99.0);
            applying_with_refresh(&mut s, block, &step, false);
            assert_eq!(block.get(0x488, Kind::U32), 99.0);
            assert!(calibration_step(&s, block, &step));
            applying_with_refresh(&mut s, block, &step, false);
            assert_eq!(block.get(0x488, Kind::U32), 100.0);
            assert_eq!(opt(&mut s.opts, key).own, Some(50.0));
            assert_eq!(opt(&mut s.opts, key).pick, None);
            assert!(!step.due(|| true));

            // A live choice made while the manager is accepting the step wins.
            step.start(true, None);
            assert!(calibration_step(&s, block, &step));
            opt(&mut s.opts, key).pick = named(key, "25").unwrap();
            s.changed.push(key);
            applying_with_refresh(&mut s, block, &step, false);
            assert_eq!(block.get(0x488, Kind::U32), 25.0);
            assert!(!step.due(|| true));
            changing(&mut s, block);
            assert_eq!(block.get(0x488, Kind::U32), 25.0);
        }
    }

    #[test]
    fn hdr_calibration_round_trips_and_restores_the_titles_fields() {
        let fields = [("hdr_peak_brightness", 0x484), ("hdr_black_level", 0x488), ("hdr_brightness", 0x474)];
        let mut storage = vec![0u8; BLOCK_SIZE];
        let block = Block(storage.as_mut_ptr());
        let original = [1000.0, 50.0, 50.0];
        // SAFETY: this test owns the entire settings block, including these three U32 fields.
        let read = || fields.map(|(_, at)| unsafe { block.get(at, Kind::U32) });
        for ((_, at), value) in fields.into_iter().zip(original) {
            // SAFETY: same private block.
            unsafe { block.put(at, Kind::U32, value) };
        }
        let text = "[picture]\n; keep\nhdr=on\nhdr_peak_brightness=2000\nhdr_black_level=20\nhdr_brightness=75\n";
        let mut file = file::File::parse(text);
        let mut s = State { last_view: None, path: PathBuf::new(), unread: None, opts: opts(text), output: None,
            changed: Vec::new(), buttons: Default::default() };
        // SAFETY: all writes remain within the private block.
        unsafe { applying(&mut s, block) };
        let mut expected = [2000.0, 20.0, 75.0];
        assert_eq!(read(), expected);
        for (index, (key, _)) in fields.into_iter().enumerate() {
            let def = setting(key);
            for choice in def.choices {
                file.set(key, choice.text, def.page);
                let mut saved = opts(&file.text());
                let pick = opt(&mut saved, key).pick;
                assert_eq!(pick, named(key, choice.text).unwrap());
                opt(&mut s.opts, key).pick = pick;
                s.changed.push(key);
                // SAFETY: same private block.
                unsafe { changing(&mut s, block) };
                expected[index] = choice.value;
                assert_eq!(read(), expected, "{key} = {}", choice.text);
            }
            file.set(key, "default", def.page);
            let mut saved = opts(&file.text());
            assert_eq!(opt(&mut saved, key).value(), None);
            opt(&mut s.opts, key).pick = None;
            s.changed.push(key);
            // SAFETY: same private block.
            unsafe { changing(&mut s, block) };
            expected[index] = original[index];
            assert_eq!(read(), expected, "{key} reset");
        }
        assert!(file.text().contains("; keep\n"));
        assert_eq!(read(), original);
    }

    #[test]
    fn the_engines_settings_get_the_players_and_keep_the_rest() {
        let mut block = vec![0u8; BLOCK_SIZE];
        let b = Block(block.as_mut_ptr());
        let field = |key: &str| match setting(key).target {
            Target::Field { at, kind } => (at, kind),
            _ => panic!("{key} is no field"),
        };
        let (rate, lod, grass, small) = (field("frame_rate"), field("lod_scale"), field("grass_lod"), field("small_cull_threshold"));
        let Target::OutputSize { width_at, height_at } = setting("resolution").target else { panic!() };
        // SAFETY: a block of this test's.
        unsafe {
            let fill = || {
                b.put(rate.0, rate.1, 30.0);
                b.put(lod.0, lod.1, 1.0);
                b.put(grass.0, grass.1, 0.5);
                b.put(small.0, small.1, 0.0);
                b.put(width_at, Kind::U32, 1920.0);
                b.put(height_at, Kind::U32, 1200.0);
                b.put(0x638, Kind::Bool, 0.0);
            };
            fill();
            let mut s = State { last_view: None, buttons: Default::default(), path: PathBuf::new(), unread: None, opts: opts("frame_rate = 60\ngrass_lod = default\n"), output: None, changed: Vec::new() };
            opt(&mut s.opts, "draw_scale").env = Some(0.5);
            let said = applying(&mut s, b).unwrap();
            assert!(said.contains("frame_rate = 60 (it had 30)") && said.contains("the picture is 1920x1080"), "{said}");
            let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-5, "{a} {b}");
            near(b.get(rate.0, rate.1), 60.0);
            near(b.get(lod.0, lod.1), 0.5);
            near(b.get(grass.0, grass.1), 0.25);
            near(b.get(small.0, small.1), 1.25);
            // The size the engine does not have became one it has, and the interface has its own picture.
            assert_eq!((b.get(width_at, Kind::U32), b.get(height_at, Kind::U32)), (1920.0, 1080.0));
            assert_eq!([0x638, 0x63C, 0x640].map(|at| b.get(at, if at == 0x638 { Kind::Bool } else { Kind::U32 })), [1.0, 3840.0, 2160.0]);
            // Again: the same comes out of it, and nothing is said.
            fill();
            assert_eq!(applying(&mut s, b), None);
            near(b.get(lod.0, lod.1), 0.5);
            assert_eq!(b.get(height_at, Kind::U32), 1080.0);
            // As large as the interface's picture: it needs none.
            let mut s = State { last_view: None, buttons: Default::default(), path: PathBuf::new(), unread: None, opts: opts(""), output: None, changed: Vec::new() };
            b.put(width_at, Kind::U32, 3840.0);
            b.put(height_at, Kind::U32, 2160.0);
            assert!(applying(&mut s, b).unwrap().ends_with("the picture is 3840x2160"));
            assert_eq!(b.get(0x638, Kind::Bool), 0.0);
        }
        assert_eq!([(2560, 1600), (3440, 1440), (1680, 1050), (800, 600)].map(|(w, h)| listed(w, h)), [(2560, 1440), (2560, 1440), (1664, 936), (1280, 720)]);
    }

    #[test]
    fn a_change_goes_into_a_copy_of_what_the_engine_has() {
        let at = |key: &str| match setting(key).target {
            Target::Field { at, kind } => (at, kind),
            _ => unreachable!(),
        };
        let mut bytes = vec![0u8; BLOCK_SIZE];
        let block = Block(bytes.as_mut_ptr());
        // SAFETY: this test's own.
        let get = |key: &str| unsafe { block.get(at(key).0, at(key).1) };
        let put = |key: &str, v| unsafe { block.put(at(key).0, at(key).1, v) };
        put("frame_rate", 30.0);
        put("lod_scale", 1.0);
        put("small_cull_threshold", 1.0);
        let mut s = State { last_view: None, buttons: Default::default(), path: PathBuf::new(), unread: None, opts: opts("frame_rate = 60\n"), output: Some((2560, 1440)), changed: Vec::new() };
        // SAFETY: as above.
        let turn = |s: &mut State| unsafe { changing(s, block) };
        // (What the engine had by itself is known from its first settings.)
        for o in &mut s.opts {
            // SAFETY: as above.
            o.own = unsafe { block.has(o.def.target) };
        }
        assert_eq!(turn(&mut s), "");
        let pick = |s: &mut State, key: &'static str, text: &str| {
            let o = s.opts.iter_mut().find(|o| o.def.key == key).unwrap();
            o.pick = choice(o.def, text).unwrap();
            s.changed.push(key);
        };
        pick(&mut s, "frame_rate", "default");
        assert_eq!((turn(&mut s).as_str(), get("frame_rate")), ("frame_rate = 60", 60.0));
        // The screen's own rate is one the engine can count with.
        pick(&mut s, "frame_rate", "auto");
        assert!(turn(&mut s).starts_with("frame_rate = ") && get("frame_rate") >= 60.0, "{}", get("frame_rate"));
        // How far things are drawn is three fields, except what the player has set by itself.
        pick(&mut s, "draw_scale", "50%");
        pick(&mut s, "small_cull_threshold", "4");
        turn(&mut s);
        assert_eq!((get("lod_scale"), get("small_cull_threshold"), get("grass_lod")), (0.5, 4.0, 0.0));
        pick(&mut s, "draw_scale", "default");
        pick(&mut s, "small_cull_threshold", "default");
        turn(&mut s);
        assert_eq!((get("lod_scale"), get("small_cull_threshold")), (1.0, 1.0));
        assert!(s.changed.is_empty());
    }

    #[test]
    fn taau_modes_reach_the_renderer_as_ratios_and_the_game_as_mode_ids() {
        let _guard = crate::d3d::tests::one_at_a_time();
        let key = crate::scale::KEY;
        let ratios = [1.0, 0.5, 2.0/3.0, 0.75, 0.8, 5.0/6.0, 7.0/8.0, 0.9, 11.0/12.0, 14.0/15.0, 29.0/30.0];
        let normal = larp_game::normal::SETTINGS.iter().find(|o| o.key == key).unwrap();
        assert_eq!(ratios.len(), normal.choices.len());
        for (c, ratio) in normal.choices.iter().zip(ratios) {
            let mut all = opts(&format!("upscaler = off\nscaling_mode = {}\n", c.text));
            let shown = shown_for(&all);
            let row = shown.iter().find(|row| row.def.key == key).unwrap();
            assert_eq!(row.usual, "2/3");
            assert_eq!(row.def.choices[row.pick.unwrap()].text, c.text);
            assert!(row.fixed.is_none() && matches!(row.def.when, When::Reset));
            let mode = opt(&mut all, key);
            tell(mode);
            crate::scale::reset();
            let limited = ratio == 1.0 && crate::scale::full_limited();
            assert_eq!(crate::scale::limited(), limited);
            assert_eq!(crate::scale::current(), if limited { 2.0/3.0 } else { ratio });
            assert_eq!(mode.block_value(None, None, false), Some(if limited { 2.0 } else { c.value }));
            mode.pick = None;
            tell(mode);
            crate::scale::reset();
            assert_eq!(crate::scale::current(), 2.0/3.0);
            assert!(!crate::scale::pending());
        }
    }

    #[test]
    fn sharpening_defaults_and_live_choices_reach_the_renderer() {
        let _guard = crate::d3d::tests::one_at_a_time();
        let mut all = opts("upscaler_sharpening = off\nupscaler_sharpener = nis\n");
        let strength = opt(&mut all, "upscaler_sharpening");
        assert_eq!(strength.def.env, Some("LARP_SHARPENING"));
        assert_eq!(strength.def.target.layer_default(), Some("0.2"));
        tell(strength);
        assert_eq!(sharpen::strength(), 0.0);
        strength.pick = None;
        tell(strength);
        assert_eq!(sharpen::strength(), 0.2);
        let filter = opt(&mut all, "upscaler_sharpener");
        assert_eq!(filter.def.env, Some("LARP_SHARPENER"));
        assert_eq!(filter.def.target.layer_default(), Some("rcas"));
        tell(filter);
        assert_eq!(sharpen::mode(), sharpen::Mode::Nis);
        filter.pick = None;
        tell(filter);
        assert_eq!(sharpen::mode(), sharpen::Mode::Rcas);
        sharpen::ask(0.0);
    }

    #[test]
    fn generation_preferences_remain_accessible_without_a_device() {
        let mut all = opts("frame_generation = 6x\nframe_generator = xess\n");
        for o in &mut all { o.env = None; }
        let visible = shown_for(&all);
        for (key, text) in [("frame_generation", "6x"), ("frame_generator", "xess")] {
            let row = visible.iter().find(|o| o.def.key == key).unwrap();
            assert_eq!(row.def.choices[row.pick.unwrap()].text, text);
            assert!(row.fixed.is_none());
        }
    }

    #[test]
    fn runtime_availability_does_not_depend_on_neural_preferences() {
        let hidden: Vec<_> = SETTINGS.iter().filter(|d| idle(d)).map(|d| d.key).collect();
        for key in ["upscaler", "upscaler_mode", "upscaler_sharpening", "upscaler_sharpener"] {
            assert_eq!(hidden.contains(&key), !dlss::any());
        }
        for key in ["frame_generation", "frame_generator"] {
            assert_eq!(hidden.contains(&key), !framegen::available());
        }
        assert_eq!(hidden.contains(&"reflex"), !streamline::there());
        assert_eq!(hidden.contains(&"ray_reconstruction"), !dlss::rr_there());
        assert!(!hidden.contains(&"sync_interval") && !hidden.contains(&"scaling_mode"));
        assert!(!hidden.iter().any(|key| key.starts_with("neural_rendering")));
        assert!(!hidden.contains(&"dark_edges"), "{hidden:?}");
        for key in ["hdr", "hdr_paper_white"] {
            let def = SETTINGS.iter().find(|d| d.key == key).unwrap();
            assert!(!idle(def) && !def.at_launch() && !def.ini_only() && matches!(def.when, When::Now));
        }
        assert!(choose("no such thing", None).is_err());
    }
}
