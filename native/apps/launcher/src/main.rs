// VODKA Continued, 2026-12-29. Keep the desktop texture cache limit across Native restarts.
// VODKA Continued, 2026-12-29. Keep the prepared Native generation locked during VIrage runs.
// VODKA Continued, 2026-12-29. Keep the desktop controller camera override for Play and restart.
// VODKA Continued, 2026-12-28. Reject empty Native tools before creating player files.
// VODKA Continued, 2026-12-28. Opt into a trusted VISE installation independently of standalone mods.
// VODKA Continued, 2026-12-28. Read S3RAPH-1M's stereo mix options independently of the decode buffer.
// VODKA Continued, 2026-12-28. Match skuzadev's local Steadier sound setting (5935fb30).
// VODKA Continued, 2026-12-28. Match the launcher's intro movie choice on the initial play command.
// VODKA Continued, 2026-12-28. Follow skuzadev's Rain Fix profile migration (def5a82c) without editing the file.
// VODKA Continued, 2026-12-28. Keep driver cache controls on play regardless of the installed upscalers.
// VODKA Continued, 2026-12-28. Honor the raw reflection override on standalone NVIDIA play.
// VODKA Continued, 2026-12-28. Apply the desktop's NVIDIA package policy to Play native (ciborg900 #448).
// VODKA Continued, 2026-12-28. Pass skuzadev's separate SR and RR choices (01a10509) to both Native play commands.
// VODKA Continued, 2026-12-28. Carry skuzadev's Ray Reconstruction preset (01a10509) into separate Native play.
// VODKA Continued, 2026-12-28. Forward the controller output choices to separate Native play.
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's Native mod support from #446 (2b9d225b).
// VODKA Continued, 2026-12-28. Check standalone generation choices against the installed SDK.
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's Native resolution support from #446.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/2b9d225b324ad83f509d78e513712018cde08bbd
// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Report only the current standalone play log.
// VODKA Continued, 2026-12-27. Opt into the saved desktop bindings (main 8b3fad8e).
// VODKA Continued, 2026-12-27. Port the desktop controller-only switch (main 91e3fde5).
// VODKA Continued, 2026-12-27. Supervise replacements and report their actual exit status.
// VODKA Continued, 2026-12-27. Pass the desktop stop event to native play alone.
// VODKA Continued, 2026-12-27. Keep the play lock through native restarts.
// VODKA Continued, 2026-12-27. Read selected launch values from an explicit desktop configuration.
// VODKA Continued, 2026-12-27. Accept the DirectStorage texture cache limit for native play.
// VODKA Continued, 2026-12-27. Forward the original launcher's memory budgets to native play.
// VODKA Continued, 2026-12-26. Opt in to GPU crash diagnostics for one launch.
// VODKA Continued, 2026-12-26. Adapted ClemEsBot1's drive path fix for the runtime alone.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/29fe57ff60d60de6b1627ae02db7b678573e9566
// VODKA Continued, 2026-12-26. Learned pipeline warmup inspired by Nyutt, Hustler PR 2 (GPL-3.0-or-later).
// https://git.gtahub.st/skodar/CoinTosser/pulls/2 at 5bf114b3874421cdaf37449dabb40c0758f8686b
// VODKA Continued, 2026-12-26. Remember the NVIDIA choice per prepared generation.
//! Opt-in Windows launcher. It never starts the default renderer or writes into the installation.
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

mod benchmark;
#[cfg(windows)]
mod family;
#[path = "../../../game_options.rs"]
mod game_options;
use game_options::GameOptions;
#[allow(dead_code)]
#[path = "../../../../crates/larp-gpu/src/gamedisplay.rs"]
mod gamedisplay;
mod installed;
#[path = "../../../restart.rs"]
pub mod restart;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const PROGRAM: &str = "game_scarlett_master.exe";
const DEFAULT_DSTORAGE_GB: u64 = 15;
#[path = "../../../dlss_int8.rs"]
mod int8;

const USAGE: &str = "flint-native plan|prepare|play <game folder> [--nvidia | --no-nvidia] [--mfg | --dlss-int8 MODE [--dlss-int8-fg]] [--resolution auto|WIDTHxHEIGHT] [--ultrawide] [--mods [--mods-dir FOLDER]] [--vise-dir FOLDER] [--fetch] [--allow-nvidia-profile] [--warmup-learned] [--dred off|faults|hw|full] [--controller-only[=auto|xbox|playstation] | --bindings FILE] [--intro show|skip] [--shader-progress shown|hidden] [--launcher-config FILE] [--card-budget MB] [--stream-budget MB] [--dstorage-cache-gb GiB]\nFor standalone play or plan, --mods enables DLL and ASI mods in the standalone mods folder. Use --mods-dir with --mods to search an existing absolute folder first.\nUse --vise-dir with a trusted, enabled VISE installation for standalone plan or play. This is independent of --mods.\nFor standalone play or plan, --ultrawide with Auto reads uw-options.ini in the standalone ultrawide folder and uses the display size by default. An explicit preset sets the size directly.\nUse --intro show or --intro skip with plan or play to override Skip intro videos for the first start.\nUse --launcher-config with plan or play to read Skip intro videos, Steadier sound and its audio overrides, game thread overrides, game language, theme, VSync, mip bias, Resizable BAR, async compute, cinematic bars, learned warmup, Reflex and TAA overrides, tearing, recording worker count, offline add-on choices, desktop resolution and display, ultrawide, budgets, texture cache, shader progress, Rain Fix (on by default), Weather Fix (opt-in), GPU diagnostic overrides, the Super Resolution and Ray Reconstruction presets and DualSense triggers, trigger strength, haptics and light bar. Use Play native in the launcher to inherit all 19 DualSense settings.ini choices. Native stays on Series X.\nUse --dstorage-cache-gb only with plan or play. Use 0 to bypass the texture disk cache.\nUse memory budgets only with plan or play. Each takes at least 512 MB.\nUse --bindings with standalone plan or play for an existing absolute .ini file. In-game edits write to this file.\nUse --controller-only only with plan or play. Omit the icon style to keep native prompts.\nUse --dred only with plan or play. Full diagnostics can slow the game.\nOnly prepare --fetch may download Microsoft Direct3D and optional NVIDIA components.\nFor standalone plan or play only, --mfg or --dlss-int8 requires NVIDIA preparation and the matching verified SDK package. Modes are auto-precision, auto-performance, m-int8, m-perf, l-int8 and l-perf. Add --dlss-int8-fg for INT8 frame generation.\nPrepare with --nvidia to remember NVIDIA support. Plan or play with --no-nvidia to skip it once.";
const TOOLS: [&str; 4] = [
    "flint-program.exe",
    "flint_game.dll",
    "flint-shadermaker.exe",
    "flint-packtool.exe",
];

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Plan,
    Prepare,
    Play,
}

#[derive(Debug, PartialEq, Eq)]
enum Helper {
    Mfg,
    Int8 { mode: String, generation: bool },
}

impl Helper {
    fn package(&self) -> &'static str {
        match self {
            Self::Mfg => "mfg",
            Self::Int8 { .. } => "dlss-int8",
        }
    }

    fn configure(&self, cmd: &mut Command, sdk: &Path) {
        let dir = sdk.join(self.package());
        match self {
            Self::Mfg => {
                cmd.env("LARP_MFG_UNLOCKER", dir.join("MFGUnlocker.dll"));
            }
            Self::Int8 { mode, generation } => {
                cmd.env("LARP_DLSS_INT8", mode)
                    .env("LARP_DLSS_INT8_DIR", dir)
                    .env("LARP_DLSS_INT8_FG", if *generation { "1" } else { "0" });
            }
        }
    }
}

// Play native can offer two candidates on Ada. Only the renderer
// knows whether the player's Native INI overrides the desktop profile.
#[derive(Default)]
struct DesktopPackages {
    mfg_from: Option<u8>,
    custom: Option<PathBuf>,
    int8: Option<(String, bool)>,
}

impl DesktopPackages {
    fn requested(&self) -> bool {
        self.mfg_from.is_some() || self.int8.is_some() || self.custom.is_some()
    }

    fn valid(&self) -> bool {
        (self.custom.is_none() || self.mfg_from.is_some())
            && !(self.mfg_from.is_some() && self.int8.as_ref().is_some_and(|(_, fg)| *fg))
    }

    fn configure(&self, cmd: &mut Command, mut verified: impl FnMut(&str) -> Option<PathBuf>) {
        if let Some(minimum) = self.mfg_from {
            cmd.env("VODKA_NATIVE_MFG_FROM", minimum.to_string());
            // An explicit custom file is the player's choice, never a
            // reason to substitute the bundled version if it disappears.
            let path = match &self.custom {
                Some(path) => (path.is_absolute()
                    && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
                    && path.is_file()).then(|| path.clone()),
                None => verified("mfg").map(|root| root.join("mfg/MFGUnlocker.dll")),
            };
            if let Some(path) = path {
                cmd.env("VODKA_NATIVE_MFG_FILE", path);
            }
        }
        if let Some((mode, generation)) = &self.int8 {
            if let Some(root) = verified("dlss-int8") {
                Helper::Int8 { mode: mode.clone(), generation: *generation }.configure(cmd, &root);
            } else {
                cmd.env("VODKA_NATIVE_INT8_MISSING", "1");
            }
        }
    }
}

// VODKA Continued, 2026-12-27. Carry the saved shader progress choice from main (8c65543e).
struct Session {
    action: Action,
    bin: PathBuf,
    game: PathBuf,
    root: PathBuf,
    resolution: String,
    display: Option<String>,
    game_options: GameOptions,
    ultrawide: bool,
    // Package selection is part of the preparation key. A one-run opt-out
    // must still validate every file in the prepared generation.
    nvidia: bool,
    skip_nvidia: bool,
    helper: Option<Helper>,
    desktop_packages: DesktopPackages,
    optional: Vec<&'static str>,
    fetch: bool,
    profile: bool,
    warmup: bool,
    mods: bool,
    mods_dir: Option<PathBuf>,
    vise: Option<Vise>,
    /// Started by VODKA's launcher, with the player's settings in its variables.
    hosted: bool,
    benchmark: Option<benchmark::Run>,
    desktop_stop: Option<String>,
    bindings: Option<PathBuf>,
    controller_only: Option<&'static str>,
    dlss_preset: Option<String>,
    rr_preset: Option<String>,
    pad_output: PadOutput,
    dred: Option<&'static str>,
    hide_pipeline_banner: bool,
    rain_fix: Option<bool>,
    weather_fix: bool,
    skip_intro: bool,
    audio: [Option<OsString>; AUDIO.len()],
    threads: [Option<OsString>; THREADS.len()],
    theme: Option<String>,
    render_options: [Option<OsString>; RENDER_OPTIONS.len()],
    card_budget: Option<u64>,
    stream_budget: Option<u64>,
    kept_mips_mb: Option<u64>,
    dstorage_gb: u64,
    /// Windows' own Direct3D is too old to ask the card and to make the shaders with.
    windows_10: bool,
}

/// Windows before 11 24H2 (build 26100), whose own Direct3D has no enhanced barriers. The pull request that brought this tried it on Windows 10.
#[cfg(windows)]
fn windows_10() -> bool {
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    let mut version = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    // SAFETY: a structure of ours with its size in it.
    let status = unsafe { windows_sys::Wdk::System::SystemServices::RtlGetVersion(&mut version) };
    status >= 0 && version.dwBuildNumber < 26100
}

#[cfg(not(windows))]
fn windows_10() -> bool {
    false
}

// Keep the original selection across supervised restarts. A changed installation requires a new launch.
struct Vise {
    dir: PathBuf,
    identity: String,
}

impl Vise {
    fn identity(dir: &Path) -> Option<String> {
        if !installed::check_dir(dir).ok()? || enabled("VISE_XINPUT_NO_BOOTSTRAP") {
            return None;
        }
        installed::native_vise_identity(dir)
    }

    fn select(dir: PathBuf) -> Result<Self> {
        let identity = Self::identity(&dir).ok_or(
            "Use --vise-dir with a trusted, absolute local folder containing one active VISE installation. Check the Mods page and VISE_XINPUT_NO_BOOTSTRAP.",
        )?;
        Ok(Self { dir, identity })
    }

    fn verify(&self) -> io::Result<()> {
        if Self::identity(&self.dir).as_ref() != Some(&self.identity) {
            return Err(io::Error::other("VISE changed or was disabled. Check the Mods page and start again."));
        }
        Ok(())
    }
}

fn enabled(key: &str) -> bool {
    env::var(key).is_ok_and(|v| v.trim() == "1")
}

// The active profile lives in launch. The profiles map only holds inactive
// snapshots. Never take paths, arbitrary environment variables or permissions
// from the desktop configuration.
#[derive(serde::Deserialize)]
struct Desktop<'a> {
    #[serde(default, rename = "rainFixDefaultV090")]
    rain_fix_default_v090: bool,
    #[serde(default, borrow)]
    theme: Option<&'a serde_json::value::RawValue>,
    #[serde(borrow)]
    launch: &'a serde_json::value::RawValue,
}

#[derive(serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Launch {
    #[serde(skip)]
    theme: Option<String>,
    prepare_mode: String,
    lazy_pipelines: bool,
    resolution: String,
    game_display: serde_json::Value,
    #[serde(flatten)]
    game_options: GameOptions,
    ultrawide: bool,
    card_budget: Option<u64>,
    stream_budget: Option<u64>,
    kept_mips_mb: Option<u64>,
    dstorage_cache_gb: Option<u64>,
    gpu_crash_diagnostics: bool,
    hide_pipeline_banner: bool,
    rain_fix: bool,
    weather_fix: bool,
    skip_intro: bool,
    steadier_sound: bool,
    custom_env: serde_json::Value,
    dlss_preset: Option<String>,
    rr_preset: Option<String>,
    #[serde(flatten)]
    pad_output: PadOutput,
}

impl Default for Launch {
    fn default() -> Self {
        Self {
            theme: None,
            prepare_mode: "full".into(),
            lazy_pipelines: false,
            resolution: "default".into(),
            game_display: serde_json::Value::Null,
            game_options: GameOptions::default(),
            ultrawide: false,
            card_budget: None,
            stream_budget: None,
            kept_mips_mb: None,
            dstorage_cache_gb: None,
            gpu_crash_diagnostics: false,
            rain_fix: true,
            weather_fix: false,
            skip_intro: true,
            steadier_sound: false,
            custom_env: serde_json::Value::Null,
            dlss_preset: None,
            rr_preset: None,
            pad_output: PadOutput::default(),
            hide_pipeline_banner: false,
        }
    }
}

// Only the first two controls have Steadier sound defaults. Stereo always needs its own opt-in.
const AUDIO: [(&str, Option<&str>); 11] = [
    ("LARP_AUDIO_BUFFER_MS", Some("150")),
    ("LARP_AUDIO_MMCSS", Some("1")),
    ("LARP_STEREO_AUDIO", None),
    ("LARP_SPATIAL_FRAMES", None),
    ("LARP_SPATIAL_LATENCY_MS", None),
    ("LARP_SPATIAL_LOG", None),
    ("LARP_SPATIAL_GAIN_DB", None),
    ("LARP_SPATIAL_BASS_DB", None),
    ("LARP_SPATIAL_BASS_HZ", None),
    ("LARP_SPATIAL_LFE_DB", None),
    ("LARP_AUDIO_PRIORITY", None),
];

const THREADS: [&str; 8] = [
    "LARP_DENORMALS", "LARP_TITLE_PRIORITY_MAX", "LARP_PRIORITY_BOOST", "LARP_CORES",
    "LARP_AUDIO_CORES", "LARP_CARD_TIMES", "LARP_AUDIO_TIMING", "LARP_RECORD_POOL",
];

const RENDER_OPTIONS: [&str; 7] = [
    "LARP_KEPT_TEXTURES_MB",
    "LARP_ALLOW_TAA_OFF", "LARP_SL_REFLEX_LIMIT", "LARP_SL_REFLEX_SLEEP",
    "LARP_SL_REFLEX_MARKERS_OPT", "LARP_REFLEX_CPU_SLEEP", "LARP_REFLEX_WITH_XEFG",
];

fn audio_options(saved: &Launch, inherited: impl Fn(&str) -> Option<OsString>) -> Result<[Option<OsString>; AUDIO.len()]> {
    let options = AUDIO.map(|(key, default)| {
        inherited(key).or_else(|| default.filter(|_| saved.steadier_sound).map(OsString::from))
    });
    profile_options(saved, AUDIO.map(|(name, _)| name), options, "audio")
}

// As on desktop, only listed keys may cross from the active profile into the game.
fn profile_options<const N: usize>(
    saved: &Launch,
    names: [&str; N],
    mut options: [Option<OsString>; N],
    group: &str,
) -> Result<[Option<OsString>; N]> {
    let mut seen = [false; N];
    for entry in saved.custom_env.as_str().unwrap_or_default().split(';') {
        let (name, value) = entry.split_once('=').unwrap_or((entry, ""));
        let Some(i) = names.iter().position(|key| key.eq_ignore_ascii_case(name.trim())) else { continue };
        let value = value.trim();
        if seen[i] || value.is_empty() || value.contains(char::is_control) {
            return Err(format!("Check the {group} overrides in the active launcher profile.").into());
        }
        options[i] = Some(value.into());
        seen[i] = true;
    }
    Ok(options)
}

// Direct --launcher-config reads saved options. Only the desktop launch
// can pass a live pair of reader overrides, including an explicit opt-out.
#[derive(Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PadOutput {
    ds_input: Option<String>,
    ds_prefer_native: bool,
    #[serde(skip)]
    reader: Option<(Option<String>, Option<String>)>,
    #[serde(skip)]
    skip_sdl: bool,
    ds_triggers: Option<bool>,
    ds_haptics: Option<bool>,
    ds_trigger_strength: Option<String>,
    ds_lightbar: Option<String>,
}

impl PadOutput {
    fn from_desktop(get: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            reader: Some((get("LARP_DUALSENSE"), get("LARP_DS_SDL"))),
            ds_triggers: (get("LARP_DS_TRIGGERS").as_deref() == Some("0")).then_some(false),
            ds_haptics: (get("LARP_DS_HAPTICS").as_deref() == Some("0")).then_some(false),
            ds_trigger_strength: get("LARP_DS_TRIGGER_STRENGTH"),
            ds_lightbar: get("LARP_DS_LIGHTBAR"),
            ..Self::default()
        }
    }

    fn apply(&self, cmd: &mut Command) {
        if let Some((hid, sdl)) = &self.reader {
            if let Some(value) = hid.as_deref().map(str::trim)
                && matches!(value.to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no" | "1" | "native" | "auto") {
                cmd.env("LARP_DUALSENSE", value);
            }
            if let Some(value @ ("0" | "1")) = sdl.as_deref().map(str::trim) {
                cmd.env("LARP_DS_SDL", value);
            }
        } else {
            let legacy = self.ds_prefer_native.then_some("native");
            match self.ds_input.as_deref().or(legacy) {
                Some("native") => { cmd.env("LARP_DUALSENSE", "native").env("LARP_DS_SDL", "0"); }
                Some("sdl") => { cmd.env("LARP_DUALSENSE", "auto").env("LARP_DS_SDL", "1"); }
                _ => {}
            }
        }
        if self.skip_sdl {
            cmd.env("LARP_SDL", "0");
        }
        // As in Normal, enabled means Auto. Force-on would affect Xbox pads.
        if self.ds_triggers == Some(false) {
            cmd.env("LARP_DS_TRIGGERS", "0");
        }
        if self.ds_haptics == Some(false) {
            cmd.env("LARP_DS_HAPTICS", "0");
        }
        if let Some(strength @ ("strong" | "medium" | "weak" | "off")) = self.ds_trigger_strength.as_deref() {
            cmd.env("LARP_DS_TRIGGER_STRENGTH", strength);
        }
        if let Some(color @ ("off" | "blue" | "red" | "amber" | "magenta" | "white")) = self.ds_lightbar.as_deref() {
            cmd.env("LARP_DS_LIGHTBAR", color);
        }
    }
}

impl GameOptions {
    fn from_desktop(get: impl Fn(&str) -> Option<String>) -> Self {
        let owned = get("LARP_OWNED").unwrap_or_default();
        let selected = |id: &str| owned.split(',').any(|part| part == id);
        Self {
            ultimate_edition: selected(game_options::ULTIMATE),
            vice_city_pack: selected(game_options::VICE_CITY),
            game_language: get("LARP_GAME_LANGUAGE").unwrap_or_default(),
            subrender_workers: get("LARP_SUBRENDER_WORKERS").and_then(|v| v.parse().ok()).unwrap_or(0),
            allow_tearing: get("LARP_NO_TEARING").as_deref() != Some("1"),
            vsync: get("LARP_VSYNC").as_deref() == Some("1"),
            mip_bias: get("LARP_MIP_BIAS").and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()),
            resizable_bar: get("LARP_RESIZABLE_BAR").as_deref() != Some("off"),
            async_compute: get("LARP_ASYNC_COMPUTE").as_deref() != Some("0"),
            no_letterbox: get("LARP_NO_LETTERBOX").as_deref() == Some("1"),
        }
    }
}

fn desktop_launch(path: &str) -> Result<Launch> {
    const LIMIT: u64 = 8 << 20;
    let file = File::open(path).map_err(|_| "Cannot open launcher-config.json.")?;
    if !file.metadata()?.is_file() {
        return Err("Choose a regular launcher-config.json file.".into());
    }
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err("Launcher configuration exceeds 8 MiB.".into());
    }
    // Accept the same Windows byte order marks as the desktop launcher.
    // Require objects at both levels. Serde also accepts positional arrays
    // for structs, which could give unrelated values a meaning here.
    let invalid =
        "Invalid launcher-config.json. Save the active profile in the desktop launcher first.";
    let json = std::str::from_utf8(&data)
        .map_err(|_| invalid)?
        .trim_start_matches('\u{feff}');
    if !json.trim_start().starts_with('{') {
        return Err(invalid.into());
    }
    let desktop: Desktop = serde_json::from_str(json).map_err(|_| invalid)?;
    if !desktop.launch.get().starts_with('{') {
        return Err(invalid.into());
    }
    // Never echo the contents of a private configuration in a parse error.
    let mut launch: Launch = serde_json::from_str(desktop.launch.get()).map_err(|_| invalid)?;
    if launch.kept_mips_mb.is_some_and(|mb| !(1..=(u64::MAX >> 20)).contains(&mb)) {
        return Err(invalid.into());
    }
    if let Some(raw) = desktop.theme {
        if !raw.get().starts_with('{') {
            return Err(invalid.into());
        }
        let theme: game_options::Theme = serde_json::from_str(raw.get()).map_err(|_| invalid)?;
        launch.theme = Some(theme.overlay());
    }
    if !desktop.rain_fix_default_v090 {
        launch.rain_fix = true;
    }
    Ok(launch)
}

const BUDGET_ERROR: &str =
    "Expected a memory budget in whole MB, at least 512 and small enough to fit in bytes.";
const CACHE_ERROR: &str = "Expected a whole DirectStorage cache size in GiB from 0 to 17179869183.";

fn number(text: Option<&str>, error: &'static str) -> Result<u64> {
    text.and_then(|v| v.parse().ok())
        .ok_or_else(|| error.into())
}

/// The launcher reads these two: until the second one it shows the preparation, not a running game (`native.rs` there).
const PREPARING: &str = "Preparing now.";
const STARTING: &str = "Starting the game.";

/// Hosted play requests fault addresses by default. Hardware history is lighter than named markers.
/// Only explicit full diagnostics add the per-command markers.
fn card_record(hosted: bool, asked: Option<&str>) -> Option<&'static str> {
    match asked.map(|value| value.trim().to_ascii_lowercase()).as_deref() {
        None => hosted.then_some("faults"),
        Some("" | "0" | "off") => None,
        Some("faults") => Some("faults"),
        Some("hw") => Some("hw"),
        Some(_) => Some("1"),
    }
}

// Windows may retain the spelling of an inherited key after an override.
fn preset_request<'a>(cmd: &'a Command, key: &str) -> Option<&'a OsStr> {
    cmd.get_envs()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .and_then(|(_, value)| value)
}

fn child(exe: &Path, cwd: &Path, hosted: bool) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(cwd);
    for (key, _) in env::vars_os() {
        if isolated(&key) && !(hosted && is_launchers(&key)) {
            cmd.env_remove(key);
        }
    }
    cmd
}

/// What the player chose in VODKA's launcher. (Not what steers a renderer: those are other switches here.)
fn is_launchers(key: &OsStr) -> bool {
    let key = key.to_string_lossy().to_ascii_uppercase();
    key.starts_with("LARP_")
        && ![
            "LARP_PC_",
            "LARP_D3D12_",
            "LARP_CACHE_DIR",
            "LARP_GAME_DIR",
        ]
        .iter()
        .any(|p| key.starts_with(p))
}

fn isolated(key: &OsStr) -> bool {
    let key = key.to_string_lossy().to_ascii_uppercase();
    ["LARP_", "HUSTLER_", "VODKA_NATIVE_"]
        .iter()
        .any(|prefix| key.starts_with(prefix))
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd
        .status()
        .map_err(|err| format!("Cannot start {:?}: {err}", cmd.get_program()))?;
    if !status.success() {
        return Err(format!("{:?} exited with {status}", cmd.get_program()).into());
    }
    Ok(())
}

// Windows can reuse a PID. Never truncate evidence from an earlier session.
fn play_log(root: &Path) -> io::Result<(String, File)> {
    let pid = std::process::id();
    let name = format!("play-{pid}.log");
    match File::create_new(root.join(&name)) {
        Ok(file) => Ok((name, file)),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let name = format!("play-{pid}-{stamp}.log");
            let file = File::create_new(root.join(&name))?;
            Ok((name, file))
        }
        Err(e) => Err(e),
    }
}

#[derive(Debug)]
struct GameExit(std::process::ExitStatus);

impl std::fmt::Display for GameExit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Native game exited with {}", self.0)
    }
}

impl std::error::Error for GameExit {}

/// The code the game ended with where it says why: a lost card, or a crash
/// (an NTSTATUS error). The desktop launcher picks its advice by it.
#[cfg(windows)]
fn told_exit(error: &(dyn std::error::Error + 'static)) -> Option<i32> {
    let code = error.downcast_ref::<GameExit>()?.0.code()?;
    matches!(code as u32, 0x887A_0005 | 0x887A_0006 | 0x887A_0007 | 0xC000_0000..).then_some(code)
}

// A matching runtime asks this helper to start the next game after the old
// one exits. Keep one lock and log, but wait for every process in the chain.
fn play(
    command: impl FnMut(Option<&str>) -> Command,
    mut log: Option<(String, File)>,
    mut verify: impl FnMut() -> io::Result<()>,
    started: impl FnOnce(),
) -> Result<()> {
    let mut started = Some(started);
    let mut log_error = None;
    let status = restart::supervise(command, |mut cmd| {
        // A replacement uses the same selection, but its files can change while the game runs.
        verify()?;
        let mut announce = || {
            if let Some(started) = started.take() {
                started();
            }
        };
        match log.as_mut() {
            Some((_, log)) => play_once(cmd, log, &mut log_error, announce),
            None => {
                let mut game = cmd.spawn()?;
                announce();
                game.wait()
            }
        }
    });
    // A failed game can still have useful output. Check the open file even
    // on a supervision error, and never print the player's account path.
    if let Some((name, file)) = log
        && file.metadata().is_ok_and(|m| m.len() != 0)
    {
        use std::io::Write;
        let _ = writeln!(
            io::stderr(),
            r"Play log for this launch: %LOCALAPPDATA%\VodkaContinued\Native\{name}"
        );
        if log_error.is_some() {
            let _ = writeln!(io::stderr(), "The play log may be incomplete.");
        }
    }
    let status = status?;
    if !status.success() {
        return Err(GameExit(status).into());
    }
    if let Some(error) = log_error {
        return Err(error.into());
    }
    Ok(())
}

fn play_once(
    mut cmd: Command,
    log: &mut File,
    log_error: &mut Option<io::Error>,
    announce: impl FnOnce(),
) -> io::Result<std::process::ExitStatus> {
    let (mut reader, writer) = io::pipe()?;
    let mut game = cmd.stdout(writer.try_clone()?).stderr(writer).spawn()?;
    announce();
    // Drain descendants too, including games with the older restart path.
    drop(cmd);
    if log_error.is_none() {
        *log_error = io::copy(&mut reader, log).err();
    }
    if log_error.is_some() {
        // A full disk must not discard a restart or release the session lock.
        let _ = io::copy(&mut reader, &mut io::sink());
    }
    game.wait()
}

fn digest(paths: &[PathBuf], extra: &[u8]) -> Result<String> {
    let mut sum = blake3::Hasher::new();
    sum.update(extra);
    for path in paths {
        let mut file = File::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
        let size = file.metadata()?.len();
        if size == 0 {
            return Err(format!("{} is empty", path.display()).into());
        }
        sum.update(&size.to_le_bytes());
        if io::copy(&mut file, &mut sum)? != size {
            return Err("File changed during validation".into());
        }
    }
    Ok(sum.finalize().to_hex().to_string())
}

fn lock(root: &Path) -> Result<File> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("session.lock"))?;
    file.try_lock()
        .map_err(|e| format!("Another native session may be running ({e})"))?;
    Ok(file)
}

fn output_hash(dir: &Path) -> Result<String> {
    digest(
        &["flint-vi-native.exe", "flint_game.dll", "render.pack"].map(|f| dir.join(f)),
        b"vodka-native-v1",
    )
}

// Each preparation writes a new generation. This file is the only publication point.
fn publish(root: &Path, id: &str, key: &str, output: &str, nvidia: bool) -> Result<()> {
    let path = root.join("current.new");
    let choice = if nvidia { "nvidia\n" } else { "" };
    fs::write(&path, format!("{id}\n{key}\n{output}\n{choice}"))?;
    File::options().write(true).open(&path)?.sync_all()?;
    fs::rename(path, root.join("current"))?;
    Ok(())
}

struct Generation {
    dir: PathBuf,
    key: String,
    output: String,
    nvidia: bool,
}

impl Generation {
    // Read the choice and the hashes from the same atomic publication.
    // Earlier three-line records still require an explicit --nvidia.
    fn read(root: &Path) -> Result<Option<Self>> {
        let note = match fs::read_to_string(root.join("current")) {
            Ok(note) => note,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let invalid = "Invalid native generation. Run prepare again.";
        let mut lines = note.lines();
        let id = lines.next().ok_or(invalid)?;
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid.into());
        }
        let key = lines.next().ok_or(invalid)?.to_owned();
        let output = lines.next().ok_or(invalid)?.to_owned();
        let nvidia = match (lines.next(), lines.next()) {
            (None, None) => false,
            (Some("nvidia"), None) => true,
            _ => return Err(invalid.into()),
        };
        Ok(Some(Self {
            dir: root.join(id),
            key,
            output,
            nvidia,
        }))
    }

    fn selected(self, key: &str) -> Result<PathBuf> {
        if self.key != key {
            return Err("Native inputs or settings changed. Run prepare again. For NVIDIA support, use prepare --nvidia.".into());
        }
        if self.output != output_hash(&self.dir)? {
            return Err("Native files are incomplete or damaged. Run prepare again.".into());
        }
        Ok(self.dir)
    }
}

// The game's virtual drive expects ordinary Win32 paths. Keep the canonical
// path for preparation and only shorten a drive path that still resolves
// to exactly the same folder. UNC and volume prefixes have different rules.
fn runtime_game_dir(game: &Path, resolve: impl FnOnce(&Path) -> io::Result<PathBuf>) -> &Path {
    let Some(plain) = game.to_str().and_then(|s| s.strip_prefix(r"\\?\")) else {
        return game;
    };
    if matches!(plain.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic())
        && plain.encode_utf16().count() < 260
        && resolve(Path::new(plain)).is_ok_and(|p| p.as_os_str() == game.as_os_str())
    {
        return Path::new(plain);
    }
    game
}

impl Session {
    fn parse(args: &[String], bin: PathBuf, root: PathBuf) -> Result<Self> {
        let [action, game, options @ ..] = args else {
            return Err(USAGE.into());
        };
        let action = match action.as_str() {
            "plan" => Action::Plan,
            "prepare" => Action::Prepare,
            "play" => Action::Play,
            _ => return Err(USAGE.into()),
        };
        let mut resolution = None;
        let mut ultrawide = false;
        let mut config = None;
        let mut profile = false;
        let mut skip_nvidia = false;
        let mut helper = None;
        let mut desktop_packages = DesktopPackages::default();
        let mut int8_fg = false;
        let mut benchmark = None;
        let mut warmup = false;
        let mut mods_dir = None;
        let mut vise_dir = None;
        let mut desktop_stop = None;
        let mut bindings = None;
        let mut controller_only = None;
        let mut dred = None;
        let mut hide_pipeline_banner = None;
        let mut skip_intro = None;
        let mut card_budget = None;
        let mut stream_budget = None;
        let mut dstorage_gb = None;
        let mut mods = false;
        let (mut nvidia, mut fetch, mut hosted) = (false, false, false);
        let mut args = options.iter().map(String::as_str);
        while let Some(arg) = args.next() {
            match arg {
                "--desktop-stop" if action == Action::Play && desktop_stop.is_none() => {
                    let id = args.next().ok_or(USAGE)?;
                    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
                        return Err(USAGE.into());
                    }
                    desktop_stop = Some(id.to_owned());
                }
                "--fetch" if !fetch && action == Action::Prepare => fetch = true,
                "--mods" if !mods && action != Action::Prepare => mods = true,
                "--vise-dir" if vise_dir.is_none() && action != Action::Prepare => {
                    vise_dir = Some(PathBuf::from(args.next().ok_or(USAGE)?));
                }
                "--mods-dir" if mods_dir.is_none() && action != Action::Prepare => {
                    let dir = PathBuf::from(args.next().ok_or(USAGE)?);
                    if !dir.is_absolute() || !dir.is_dir() {
                        return Err("Use --mods-dir with an existing absolute folder.".into());
                    }
                    mods_dir = Some(dir);
                }
                "--warmup-learned" if !warmup && action != Action::Prepare => warmup = true,
                "--launcher-config" if config.is_none() && action != Action::Prepare => {
                    config = Some(args.next().ok_or(USAGE)?);
                }
                "--dstorage-cache-gb" if dstorage_gb.is_none() && action != Action::Prepare => {
                    dstorage_gb = Some(number(args.next(), CACHE_ERROR)?);
                }
                "--card-budget" if card_budget.is_none() && action != Action::Prepare => {
                    card_budget = Some(number(args.next(), BUDGET_ERROR)?);
                }
                "--stream-budget" if stream_budget.is_none() && action != Action::Prepare => {
                    stream_budget = Some(number(args.next(), BUDGET_ERROR)?);
                }
                "--intro" if skip_intro.is_none() && action != Action::Prepare => {
                    skip_intro = Some(match args.next() {
                        Some("show") => false,
                        Some("skip") => true,
                        _ => return Err(USAGE.into()),
                    });
                }
                "--shader-progress"
                    if hide_pipeline_banner.is_none() && action != Action::Prepare =>
                {
                    hide_pipeline_banner = Some(match args.next() {
                        Some("shown") => false,
                        Some("hidden") => true,
                        _ => return Err(USAGE.into()),
                    });
                }
                "--bindings" if bindings.is_none() && action != Action::Prepare => {
                    let path = PathBuf::from(args.next().ok_or(USAGE)?);
                    if !path.is_absolute()
                        || !path
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"))
                        || !path.is_file()
                    {
                        return Err(
                            "Use an absolute path to an existing .ini file for --bindings.".into(),
                        );
                    }
                    bindings = Some(path);
                }
                value
                    if value.starts_with("--controller-only")
                        && controller_only.is_none()
                        && action != Action::Prepare =>
                {
                    controller_only = Some(match value {
                        "--controller-only" => "native",
                        "--controller-only=auto" => "auto",
                        "--controller-only=xbox" => "xbox",
                        "--controller-only=playstation" => "playstation",
                        _ => return Err(USAGE.into()),
                    });
                }
                "--dred" if dred.is_none() && action != Action::Prepare => {
                    dred = Some(match args.next() {
                        Some("off") => None,
                        Some("faults") => Some("faults"),
                        Some("hw") => Some("hw"),
                        Some("full") => Some("1"),
                        _ => return Err(USAGE.into()),
                    });
                }
                "--desktop-mfg-from" if desktop_packages.mfg_from.is_none() => {
                    desktop_packages.mfg_from = Some(match args.next() {
                        Some("2") => 2,
                        Some("3") => 3,
                        _ => return Err(USAGE.into()),
                    });
                }
                "--desktop-mfg-file" if desktop_packages.custom.is_none() => {
                    // Keep even an invalid legacy path as an explicit choice. Only
                    // the game knows whether the saved Native settings need it.
                    desktop_packages.custom = Some(PathBuf::from(args.next().ok_or(USAGE)?));
                }
                "--desktop-int8" | "--desktop-int8-fg" if desktop_packages.int8.is_none() => {
                    let mode = args.next().ok_or(USAGE)?;
                    if !matches!(int8::dlss_int8_modes(mode), Ok(Some(_))) {
                        return Err(USAGE.into());
                    }
                    desktop_packages.int8 = Some((mode.to_owned(), arg == "--desktop-int8-fg"));
                }
                "--mfg" if helper.is_none() => helper = Some(Helper::Mfg),
                "--dlss-int8" if helper.is_none() => {
                    let mode = args.next().ok_or(USAGE)?;
                    if !matches!(int8::dlss_int8_modes(mode), Ok(Some(_))) {
                        return Err(USAGE.into());
                    }
                    helper = Some(Helper::Int8 { mode: mode.to_owned(), generation: false });
                }
                "--dlss-int8-fg" if !int8_fg => int8_fg = true,
                "--nvidia" if !nvidia && !skip_nvidia => nvidia = true,
                "--no-nvidia" if !nvidia && !skip_nvidia && action != Action::Prepare => {
                    skip_nvidia = true
                }
                "--hosted" if !hosted => hosted = true,
                "--virage" if action == Action::Play && hosted && benchmark.is_none() => {
                    benchmark = Some(benchmark::Run::parse(&mut args)?);
                }
                "--allow-nvidia-profile" if !profile && action != Action::Prepare => profile = true,
                "--ultrawide" if !ultrawide => ultrawide = true,
                "--resolution" if resolution.is_none() => {
                    resolution = Some(args.next().ok_or(USAGE)?);
                }
                _ => return Err(USAGE.into()),
            }
        }
        if int8_fg {
            let Some(Helper::Int8 { generation, .. }) = &mut helper else {
                return Err(USAGE.into());
            };
            *generation = true;
        }
        if (helper.is_some() && (hosted || skip_nvidia || action == Action::Prepare))
            || (desktop_packages.requested() && (desktop_stop.is_none() || helper.is_some()
                || config.is_some() || hosted || skip_nvidia || !desktop_packages.valid()))
            || (profile && !nvidia)
            || (hosted && (fetch || mods))
            || (vise_dir.is_some() && (hosted || desktop_stop.is_some()))
            || (benchmark.is_some() && (config.is_some() || profile || desktop_stop.is_some()))
            || (mods_dir.is_some() && !mods)
            || (bindings.is_some() && (hosted || controller_only.is_some()))
            || game.is_empty()
            || !root.is_absolute()
            || !bin.is_absolute()
        {
            return Err(USAGE.into());
        }
        if vise_dir.is_some() && mods_dir.is_some() && enabled("LARP_MODS_DIR_ONLY") {
            return Err("An exclusive mod folder excludes VISE. Omit --vise-dir or disable LARP_MODS_DIR_ONLY.".into());
        }
        let vise = vise_dir.map(Vise::select).transpose()?;
        // Merge once so explicit options always win, in either order. Apply
        // the same native range checks to saved and command-line values.
        let mut saved = config.map(desktop_launch).transpose()?.unwrap_or_default();
        // A direct profile may opt out of SDL. It cannot name a DLL directory.
        if config.is_some() {
            warmup |= saved.prepare_mode == "full" && !saved.lazy_pipelines;
            saved.pad_output.skip_sdl = saved.custom_env.as_str().unwrap_or_default().split(';').any(|entry| {
                entry.split_once('=').is_some_and(|(name, value)| {
                    name.trim().eq_ignore_ascii_case("LARP_SDL")
                        && matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
                })
            });
        }
        let audio = if hosted || action == Action::Prepare {
            Default::default()
        } else {
            audio_options(&saved, |key| env::var_os(key))?
        };
        let threads = if action == Action::Prepare {
            Default::default()
        } else {
            profile_options(&saved, THREADS, THREADS.map(|key| env::var_os(key)), "thread")?
        };
        let render_options = if hosted || action == Action::Prepare {
            Default::default()
        } else {
            profile_options(&saved, RENDER_OPTIONS, RENDER_OPTIONS.map(|key| env::var_os(key)), "render")?
        };
        let mut rain_fix = config.map(|_| saved.rain_fix);
        if desktop_stop.is_some() && config.is_none() {
            saved.weather_fix = env::var_os("LARP_WEATHER_FIX").is_some_and(|v| v == "1");
            rain_fix = match env::var("LARP_RAIN_FIX").as_deref() {
                Ok("0") => Some(false),
                Ok("1") => Some(true),
                _ => None,
            };
            saved.pad_output = PadOutput::from_desktop(|name| env::var(name).ok());
            saved.game_options = GameOptions::from_desktop(|name| env::var(name).ok());
            saved.theme = env::var("LARP_OVERLAY_THEME").ok();
            saved.kept_mips_mb = env::var("LARP_KEPT_MIPS_MB").ok()
                .and_then(|v| v.trim().parse::<u64>().ok()).filter(|&mb| mb <= u64::MAX >> 20);
            saved.dlss_preset = env::var("LARP_DLSS_PRESET").ok();
            saved.rr_preset = env::var("LARP_RR_PRESET").ok();
        }
        let display = if config.is_some() {
            saved.game_display.as_str().and_then(gamedisplay::Choice::parse)
        } else {
            env::var("LARP_DISPLAY").ok().as_deref().and_then(gamedisplay::Choice::parse)
        };
        let display = match display {
            Some(gamedisplay::Choice::Primary) => Some("primary".into()),
            Some(gamedisplay::Choice::Display(id)) => Some(id),
            _ => None,
        };
        let resolution = resolution.unwrap_or(match saved.resolution.as_str() {
            "default" => "auto",
            other => other,
        });
        if ultrawide && (hosted || action == Action::Prepare || resolution != "auto") {
            return Err("Use --ultrawide with standalone plan or play and --resolution auto.".into());
        }
        if resolution != "auto" && larp_game::settings::output_choice(resolution).is_none() {
            return Err(
                "Unsupported native resolution. Use --resolution auto or a launcher preset.".into(),
            );
        }
        let card_budget = card_budget.or(saved.card_budget);
        let stream_budget = stream_budget.or(saved.stream_budget);
        if [card_budget, stream_budget]
            .into_iter()
            .flatten()
            .any(|mb| !(512..=(u64::MAX >> 20)).contains(&mb))
        {
            return Err(BUDGET_ERROR.into());
        }
        let dstorage_gb = dstorage_gb
            .or(saved.dstorage_cache_gb)
            .unwrap_or(DEFAULT_DSTORAGE_GB);
        if dstorage_gb > u64::MAX >> 30 {
            return Err(CACHE_ERROR.into());
        }
        let dred = if action == Action::Prepare {
            None
        } else if let Some(mode) = dred {
            mode
        } else {
            let inherited = (hosted || desktop_stop.is_some()).then(|| env::var_os("LARP_D3D12_DRED")).flatten();
            let [requested] = profile_options(&saved, ["LARP_D3D12_DRED"], [inherited], "GPU diagnostics")?;
            let value = requested.as_deref().map(OsStr::to_string_lossy);
            card_record(hosted, value.as_deref().or(saved.gpu_crash_diagnostics.then_some("1")))
        };
        let game = fs::canonicalize(game)?;
        Ok(Self {
            action,
            bin,
            root,
            game,
            resolution: resolution.into(),
            display,
            game_options: saved.game_options,
            ultrawide: resolution == "auto" && (ultrawide || saved.ultrawide),
            nvidia,
            skip_nvidia,
            helper,
            desktop_packages,
            optional: Vec::new(),
            profile,
            warmup,
            mods_dir,
            vise,
            bindings,
            controller_only,
            pad_output: saved.pad_output,
            dlss_preset: saved.dlss_preset,
            rr_preset: saved.rr_preset,
            desktop_stop,
            dred,
            hide_pipeline_banner: hide_pipeline_banner.unwrap_or(saved.hide_pipeline_banner),
            rain_fix,
            weather_fix: saved.weather_fix,
            skip_intro: skip_intro.unwrap_or(saved.skip_intro),
            audio,
            threads,
            theme: saved.theme,
            render_options,
            card_budget,
            stream_budget,
            kept_mips_mb: saved.kept_mips_mb,
            dstorage_gb,
            mods,
            fetch,
            hosted,
            windows_10: windows_10(),
            benchmark,
        })
    }

    // Only the installed launcher selects a shared cache. A standalone launch
    // must ignore this variable even if an option value looks like a flag.
    fn use_host_root(&mut self, root: Option<std::ffi::OsString>) -> Result<()> {
        if self.hosted
            && let Some(path) = root.filter(|p| !p.is_empty())
        {
            let root = PathBuf::from(path);
            if !root.is_absolute() {
                return Err("Expected an absolute native cache directory".into());
            }
            self.root = root;
        }
        Ok(())
    }

    fn packages(&self) -> Vec<&'static str> {
        let mut packages = vec!["direct3d"];
        if self.nvidia {
            packages.push("nvidia");
        }
        packages.extend_from_slice(&self.optional);
        packages
    }

    fn tool(&self, name: &str) -> Command {
        let mut cmd = child(&self.bin.join(name), &self.root, false);
        if self.hosted {
            cmd.env("VODKA_NATIVE_PROGRESS", "1");
        }
        if self.windows_10 {
            cmd.env("VODKA_NATIVE_D3D12", self.sdk().join("D3D12"));
        }
        cmd
    }

    /// Where the runtime files are: VODKA's own installation has them in the same folders.
    fn sdk(&self) -> PathBuf {
        match self.bin.parent() {
            Some(installation) if self.hosted => installation.to_path_buf(),
            _ => self.root.join("sdk"),
        }
    }

    fn has(&self, folder: &Path, package: &str) -> bool {
        self.tool("flint-shadermaker.exe")
            .arg("has")
            .arg(folder)
            .arg(package)
            .status()
            .is_ok_and(|s| s.success())
    }

    // Recheck each candidate on every start, including supervised restarts.
    // The INT8 package writes its own INI. Keep that write out of the install.
    fn desktop_package(&self, name: &str) -> Option<PathBuf> {
        let sdk = self.sdk();
        if self.has(&sdk, name) {
            return Some(sdk);
        }
        let install = self.bin.parent()?;
        if !self.has(install, name) {
            return None;
        }
        if name == "mfg" {
            return Some(install.to_owned());
        }
        let cache = self.root.join("cache/desktop-packages");
        if !self.has(&cache, name) {
            run(self.tool("flint-shadermaker.exe").arg("stage").arg(install).arg(&cache).arg(name)).ok()?;
            if !self.has(&cache, name) {
                return None;
            }
        }
        Some(cache)
    }

    fn ray_reconstruction_stage(&self, dir: &Path) -> Option<Command> {
        const DLL: &str = "dlss/nvngx_dlssd.dll";
        let sdk = self.sdk();
        if !self.nvidia || dir.join(DLL).is_file() || !sdk.join(DLL).is_file() {
            return None;
        }
        let mut cmd = self.tool("flint-shadermaker.exe");
        cmd.arg("stage").arg(sdk).arg(dir).arg("dlss-rr");
        Some(cmd)
    }

    /// Ray Regeneration may be downloaded after the generation was made.
    fn ray_regeneration_stage(&self, dir: &Path) -> Option<Command> {
        const DLL: &str = "fsr/amd_fidelityfx_denoiser_dx12.dll";
        let sdk = self.sdk();
        if !self.optional.contains(&"amd") || dir.join(DLL).is_file() || !sdk.join(DLL).is_file() {
            return None;
        }
        let mut cmd = self.tool("flint-shadermaker.exe");
        cmd.arg("stage").arg(sdk).arg(dir).arg("fsr-rr");
        Some(cmd)
    }

    fn fetch_packages(&self) -> Result<()> {
        for package in self.packages() {
            if self.optional.contains(&package) {
                continue;
            }
            run(self
                .tool("flint-shadermaker.exe")
                .arg("fetch")
                .arg(self.sdk())
                .arg(package))?;
        }
        Ok(())
    }

    fn runtime(&self, dir: &Path, check: bool) -> Command {
        let mut cmd = self.configured(dir, check);
        if check || self.skip_intro {
            cmd.arg("-skipToIIS");
        }
        cmd
    }

    fn configured(&self, dir: &Path, check: bool) -> Command {
        let mut cmd = child(&dir.join("flint-vi-native.exe"), &self.root, self.hosted);
        if check || self.action == Action::Prepare {
            cmd.env_remove("LARP_KEPT_MIPS_MB");
            GameOptions::default().apply(&mut cmd);
            cmd.env_remove("LARP_OVERLAY_THEME");
            for key in RENDER_OPTIONS {
                cmd.env_remove(key);
            }
        } else if !self.hosted {
            if let Some(mb) = self.kept_mips_mb {
                cmd.env("LARP_KEPT_MIPS_MB", mb.to_string());
            }
            self.game_options.apply(&mut cmd);
            if let Some(theme) = &self.theme {
                cmd.env("LARP_OVERLAY_THEME", theme);
            }
            for (key, value) in RENDER_OPTIONS.into_iter().zip(&self.render_options) {
                let Some(value) = value else { continue };
                if !matches!(key, "LARP_ALLOW_TAA_OFF" | "LARP_KEPT_TEXTURES_MB") && (!self.nvidia || self.skip_nvidia) {
                    continue;
                }
                if key != "LARP_REFLEX_WITH_XEFG" || value == "1" {
                    cmd.env(key, value);
                }
            }
        }
        cmd.env_remove("LARP_DISPLAY").env_remove("LARP_WINDOW_MEMORY");
        if !check && self.action != Action::Prepare {
            if let Some(display) = &self.display {
                cmd.env("LARP_DISPLAY", display);
            }
            if !gamedisplay::memory_enabled() {
                cmd.env("LARP_WINDOW_MEMORY", "0");
            }
        }
        let audio = AUDIO.map(|(name, _)| name).into_iter().zip(&self.audio);
        for (name, value) in audio.chain(THREADS.into_iter().zip(&self.threads)) {
            if check || self.action == Action::Prepare {
                cmd.env_remove(name);
            } else if let Some(value) = value {
                cmd.env(name, value);
            }
        }
        for key in ["LARP_DRIVER_CACHE_WARM", "LARP_DRIVER_CACHE_TRIM"] {
            if check || self.action == Action::Prepare {
                cmd.env_remove(key);
            } else if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        let game = runtime_game_dir(&self.game, |p| fs::canonicalize(p));
        cmd.env("LARP_GAME_DIR", game)
            .env("LARP_CACHE_DIR", self.root.join("cache"));
        // Preparation never runs third-party code. Standalone sessions do
        // not inherit player folders or consent from a desktop launch.
        let disabled = enabled("LARP_NO_MODS");
        let installation = self.bin.parent().filter(|_| self.hosted);
        if check || self.action == Action::Prepare || (!self.hosted && (!self.mods || disabled)) {
            cmd.env("LARP_NO_MODS", "1");
        } else if !self.hosted {
            // Keep the player's mods outside the disposable generation.
            cmd.env("VODKA_NATIVE_INSTALL_DIR", &self.root);
        }
        if !check && self.action == Action::Play && let Some(vise) = &self.vise {
            cmd.env("VODKA_NATIVE_VISE_DIR", &vise.dir).env("VODKA_NATIVE_VISE", &vise.identity);
        }
        // The desktop's separate Play button points to the verified runner
        // while keeping its own standalone cache and ultrawide configuration.
        let shortcut = self.desktop_stop.as_ref()
            .and_then(|_| env::var_os("VODKA_NATIVE_INSTALL_DIR"))
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute());
        let install = installation.or(shortcut.as_deref());
        if check || self.action == Action::Prepare {
            cmd.env("LARP_SDL", "0").env_remove("LARP_SDL_PATH")
                .env_remove("LARP_DUALSENSE").env_remove("LARP_DS_SDL");
        } else {
            // flint-vi-native.exe runs from a disposable generation. Use the runtime
            // beside the selected core, or beside the standalone helper.
            let folder = env::var_os("LARP_SDL_PATH")
                .filter(|_| self.hosted || self.desktop_stop.is_some())
                .map(PathBuf::from).filter(|p| p.is_absolute());
            cmd.env("LARP_SDL_PATH", folder.as_deref().or(install).unwrap_or(&self.bin));
            if let Some(value) = env::var_os("LARP_SDL") {
                cmd.env("LARP_SDL", value);
            }
        }
        if let Some(dir) = install {
            cmd.env("VODKA_NATIVE_INSTALL_DIR", dir);
            if !check && self.action == Action::Play {
                if let Some(identity) = env::var_os("VODKA_NATIVE_VISE") {
                    cmd.env("VODKA_NATIVE_VISE", identity);
                }
            }
        }
        // On separate desktop play an exclusive folder must still exclude VISE when DLLs are off.
        if !check && self.mods && (!disabled || shortcut.is_some()) && let Some(extra) = &self.mods_dir {
            cmd.env("LARP_MODS_DIR", extra);
            if enabled("LARP_MODS_DIR_ONLY") {
                cmd.env("LARP_MODS_DIR_ONLY", "1");
            }
        }
        cmd.env("VODKA_NATIVE_ULTRAWIDE_DIR", installation.unwrap_or(&self.root).join("ultrawide"));
        if !self.hosted && !check && self.ultrawide {
            cmd.env("LARP_ULTRAWIDE", "1");
        }
        let limit = if check {
            DEFAULT_DSTORAGE_GB
        } else {
            self.dstorage_gb
        };
        let defaults = [
            ("LARP_DATA_DIR", self.root.join("data").into_os_string()),
            ("LARP_DSTORAGE_CACHE_GB", limit.to_string().into()),
            ("LARP_RESOLUTION", self.resolution.clone().into()),
        ];
        for (name, value) in defaults {
            if !self.hosted || env::var_os(name).is_none_or(|v| v.is_empty()) {
                cmd.env(name, value);
            } else if name == "LARP_DATA_DIR" && !check && self.action != Action::Prepare {
                cmd.env("VODKA_NATIVE_SHARED_SETTINGS", "1");
            }
        }
        if self.nvidia && !self.skip_nvidia {
            cmd.env("LARP_PC_DLSS", "1").env("LARP_PC_STREAMLINE", "1");
            // Hosted play already has the launcher's environment. For SR
            // "default" means Auto. Only RR uses that word to ask NVIDIA.
            if !self.hosted && !check && self.action != Action::Prepare {
                if let Some(value) = env::var_os("LARP_RR_RAW") {
                    cmd.env("LARP_RR_RAW", value);
                }
                if let Some(preset @ ("J" | "K" | "L" | "M")) = self.dlss_preset.as_deref() {
                    cmd.env("LARP_DLSS_PRESET", preset);
                }
                if let Some(preset @ ("D" | "E" | "F" | "default")) = self.rr_preset.as_deref() {
                    cmd.env("LARP_RR_PRESET", preset);
                }
            }
            if !check && let Some(helper) = &self.helper {
                helper.configure(&mut cmd, &self.sdk());
            }
        }
        if let Some(id) = self.desktop_stop.as_ref().filter(|_| !check) {
            cmd.env("VODKA_NATIVE_DESKTOP_STOP", id);
        }
        // A hosted launch must only load the verified copies in this generation.
        for (name, switch, path, folder) in [
            ("amd", "LARP_PC_FSR", "LARP_FSR_PATH", "fsr"),
            ("intel", "LARP_PC_XESS", "LARP_XESS_PATH", "xess"),
        ] {
            cmd.env(switch, if self.optional.contains(&name) { "1" } else { "0" });
            cmd.env(path, dir.join(folder));
        }
        if self.warmup && !check {
            cmd.env("VODKA_NATIVE_WARMUP_LEARNED", "1");
        }
        if !check {
            if !self.hosted && self.action != Action::Prepare {
                self.pad_output.apply(&mut cmd);
                if let Some(on) = self.rain_fix {
                    cmd.env("LARP_RAIN_FIX", if on { "1" } else { "0" });
                }
                if self.weather_fix {
                    cmd.env("LARP_WEATHER_FIX", "1");
                }
            }
            if let Some(icons) = self.controller_only {
                cmd.env("VODKA_NATIVE_CONTROLLER_ONLY", "1")
                    .env("LARP_MNK", "0");
                if (self.hosted || self.desktop_stop.is_some())
                    && let Ok(center) = env::var("VODKA_NATIVE_CONTROLLER_CENTER")
                    && matches!(center.as_str(), "off" | "auto" | "on")
                {
                    cmd.env("VODKA_NATIVE_CONTROLLER_CENTER", center);
                }
                if icons != "native" {
                    cmd.env("LARP_PROMPTS", icons);
                }
            }
            if let Some(path) = &self.bindings {
                cmd.env("LARP_MNK_BINDINGS", path)
                    .env("VODKA_NATIVE_SHARED_BINDINGS", "1");
            }
            if self.hide_pipeline_banner {
                cmd.env("LARP_HIDE_PIPELINE_BANNER", "1");
            }
            for (key, budget) in [
                ("LARP_CARD_BUDGET_MB", self.card_budget),
                ("LARP_STREAM_BUDGET_MB", self.stream_budget),
            ] {
                if let Some(mb) = budget {
                    cmd.env(key, mb.to_string());
                }
            }
        }
        if let Some(mode) = self.dred.filter(|_| !check) {
            cmd.env("LARP_D3D12_DRED", mode);
        }
        if check {
            cmd.env("VODKA_NATIVE_VALIDATE", "1");
        } else if self.profile {
            cmd.env("VODKA_NATIVE_ALLOW_PROFILE", "1");
        }
        cmd
    }

    fn key(&self) -> Result<(String, String)> {
        let settings = self
            .tool("flint-shadermaker.exe")
            .arg("settings")
            .arg(&self.game)
            .arg("render.pack")
            .output()?;
        if !settings.status.success() || settings.stdout.is_empty() {
            return Err(format!(
                "Cannot query graphics settings. {}",
                String::from_utf8_lossy(&settings.stderr)
            )
            .into());
        }
        let mut inputs = vec![self.game.join(PROGRAM), self.game.join("shaders.rpf")];
        inputs.extend(TOOLS.map(|name| self.bin.join(name)));
        // The adapter LUID identifies one device on this boot. Pass it to
        // every worker and game process, but key persistent files by settings.
        let text = std::str::from_utf8(&settings.stdout)?.trim();
        let (adapter, options) = text.split_once(' ').ok_or("Missing graphics adapter")?;
        if adapter.len() != 16
            || !adapter.bytes().all(|b| b.is_ascii_hexdigit())
            || options.is_empty()
        {
            return Err("Invalid graphics adapter or shader settings".into());
        }
        let mut extra = options.as_bytes().to_vec();
        extra.push(self.nvidia.into());
        for package in &self.optional {
            extra.extend_from_slice(package.as_bytes());
        }
        Ok((digest(&inputs, &extra)?, adapter.to_owned()))
    }

    fn prepare(&self, key: &str, adapter: &str) -> Result<()> {
        let id = format!(
            "{:032x}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let dir = self.root.join(&id);
        fs::create_dir(&dir)?;
        let sdk = self.sdk();
        run(self
            .tool("flint-program.exe")
            .arg("pc-program")
            .arg(self.game.join(PROGRAM))
            .arg(dir.join("flint-vi-native.exe"))
            .arg("d137"))?;
        fs::copy(
            self.bin.join("flint_game.dll"),
            dir.join("flint_game.dll"),
        )?;
        if self.fetch && !self.windows_10 {
            self.fetch_packages()?;
        }
        for package in self.packages() {
            run(self
                .tool("flint-shadermaker.exe")
                .arg("stage")
                .arg(&sdk)
                .arg(&dir)
                .arg(package))
            .map_err(|e| format!("{e}. Install the pinned SDK files or use prepare --fetch."))?;
        }
        let pack = dir.join("render.pack");
        run(self
            .tool("flint-shadermaker.exe")
            .env("VODKA_NATIVE_ADAPTER", adapter)
            .arg("make")
            .arg(&self.game)
            .arg(&pack)
            .arg("--cache")
            .arg(self.root.join("cache")))?;
        // created.bin includes speculative pipelines with no usable plain shader.
        // The native validator checks actual drawn.bin dependencies.
        run(self.tool("flint-packtool.exe").arg("check").arg(&pack))?;
        run(self
            .runtime(&dir, true)
            .env("VODKA_NATIVE_ADAPTER", adapter))?;
        let (new_key, new_adapter) = self.key()?;
        if key != new_key || adapter != new_adapter {
            return Err("Inputs changed during preparation. Retry prepare.".into());
        }
        publish(&self.root, &id, key, &output_hash(&dir)?, self.nvidia)
    }

    fn verify_play(&self) -> io::Result<()> {
        if let Some(vise) = &self.vise {
            vise.verify()?;
        }
        if let Some(helper) = &self.helper {
            let name = helper.package();
            if !self.has(&self.sdk(), name) {
                return Err(io::Error::other(format!(
                    "Missing or changed {name} files. Install the matching package in the standalone sdk folder."
                )));
            }
        }
        Ok(())
    }

    fn execute(mut self) -> Result<()> {
        for path in [self.game.join(PROGRAM), self.game.join("shaders.rpf")] {
            if !path.is_file() {
                return Err(format!("Missing {}", path.display()).into());
            }
        }
        for name in TOOLS {
            if !self.bin.join(name).metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
                return Err(format!("Missing or empty Native tool: {name}").into());
            }
        }
        let _held = if self.action == Action::Plan {
            None
        } else {
            fs::create_dir_all(&self.root)?;
            Some(lock(&self.root)?)
        };
        #[cfg(windows)]
        if self.hosted && self.action != Action::Plan {
            family::begin()?;
        }
        if self.hosted
            && self.nvidia
            && self.action != Action::Plan
            && !self.has(&self.sdk(), "nvidia")
        {
            println!(
                "DLSS is off: the installation does not have the versions of DLSS and Streamline that this renderer was tested with."
            );
            self.nvidia = false;
        }
        if self.action != Action::Plan {
            let sdk = self.sdk();
            self.optional = ["amd", "intel"].into_iter().filter(|name| self.has(&sdk, name)).collect();
        }
        if self.action == Action::Prepare {
            // (On Windows 10 the card can only be asked with Microsoft's files.)
            if self.fetch && self.windows_10 {
                self.fetch_packages()?;
            }
            let (key, adapter) = self.key()?;
            return self.prepare(&key, &adapter);
        }
        let current = Generation::read(&self.root);
        // Hosted selection follows the current adapter and installed SDK. Standalone
        // generation records retain the choice made during preparation.
        if !self.hosted {
            self.nvidia |= current
                .as_ref()
                .map_err(|e| e.to_string())?
                .as_ref()
                .is_some_and(|g| g.nvidia);
        }
        if let Some(helper) = &self.helper {
            if !self.nvidia {
                return Err("This option requires a generation prepared with --nvidia.".into());
            }
            let name = helper.package();
            if self.action == Action::Plan {
                println!("Optional NVIDIA runtime requested: {name}");
            }
        }
        if self.action == Action::Plan {
            println!("Native Series X resolution: {}", self.resolution);
            if !self.hosted {
                if self.mods && !enabled("LARP_NO_MODS") {
                    if let Some(dir) = &self.mods_dir {
                        println!("First mod folder: {}", dir.display());
                    }
                    if self.mods_dir.is_none() || !enabled("LARP_MODS_DIR_ONLY") {
                        println!("Default mod folder: {}", self.root.join("mods").display());
                    }
                } else {
                    println!("Native mods: off");
                }
                if self.vise.is_some() {
                    println!("VISE: active installation selected");
                } else {
                    println!("VISE: off");
                }
            }
            if self.dstorage_gb == 0 {
                println!("DirectStorage texture disk cache: off");
            } else {
                println!(
                    "DirectStorage texture disk cache limit: {} GiB",
                    self.dstorage_gb
                );
            }
            if let Some(mb) = self.card_budget {
                println!("VRAM budget cap requested: {mb} MB");
            }
            if let Some(mb) = self.stream_budget {
                println!("Streaming target requested: {mb} MB");
            }
            let progress = if self.hide_pipeline_banner {
                "hidden"
            } else {
                "shown"
            };
            println!("In-game shader progress: {progress}");
            if let Some(icons) = self.controller_only {
                println!("Controller only, prompts: {icons}");
            }
            if let Some(mode) = self.dred {
                let details = if mode == "1" { "full" } else { mode };
                println!("GPU crash diagnostics requested: {details}");
            }
            let mut preview = self.runtime(&self.root.join("<generation>"), false);
            if let Some(value) = preset_request(&preview, "LARP_DLSS_PRESET") {
                println!("Super Resolution preset requested: {}", value.to_string_lossy());
            }
            if let Some(value) = preset_request(&preview, "LARP_RR_PRESET") {
                let preset = if value == "default" { "NVIDIA default".into() } else { value.to_string_lossy() };
                println!("Ray Reconstruction preset requested: {preset}");
            }
            if self.bindings.is_some() {
                preview.env("LARP_MNK_BINDINGS", "<shared bindings>");
            }
            println!(
                "Game folder: {}\nIsolated files: {}\nPackages: {:?}\nNVIDIA features requested: {}\nPlay: {:?}",
                self.game.display(),
                self.root.display(),
                self.packages(),
                self.nvidia && !self.skip_nvidia,
                preview
            );
            return Ok(());
        }
        let (key, adapter) = self.key()?;
        let select = |current: Result<Option<Generation>>| {
            current?.ok_or("Run native prepare first")?.selected(&key)
        };
        let dir = match select(current) {
            Err(why) if self.hosted && self.benchmark.is_none() => {
                println!("{why} {PREPARING}");
                self.prepare(&key, &adapter)?;
                select(Generation::read(&self.root))?
            }
            found => found?,
        };
        for package in self.packages() {
            run(self
                .tool("flint-shadermaker.exe")
                .arg("has")
                .arg(&dir)
                .arg(package))
            .map_err(|_| format!("Missing or changed {package} runtime. Run prepare again."))?;
        }
        if let Some(mut stage) = self.ray_reconstruction_stage(&dir) {
            if run(&mut stage).is_err() {
                eprintln!("Warning: could not stage optional DLSS Ray Reconstruction.");
            }
        }
        if let Some(mut stage) = self.ray_regeneration_stage(&dir) {
            if run(&mut stage).is_err() {
                eprintln!("Warning: could not stage optional FSR Ray Regeneration.");
            }
        }
        if let Some(benchmark) = &self.benchmark {
            if enabled("LARP_NO_MODS") {
                return Err("VIrage needs its benchmark mod. Native mods are disabled.".into());
            }
            self.verify_play()?;
            let mut game = self.runtime(&dir, false);
            game.env("VODKA_NATIVE_ADAPTER", &adapter);
            let result = run(&mut benchmark.command(&game, &self.root)?);
            #[cfg(windows)]
            if let Some(family) = family::ours() {
                family.until_alone();
            }
            return result;
        }
        // The desktop reads the hosted output. Standalone launches keep one log across restarts.
        let log = if self.hosted {
            None
        } else {
            Some(play_log(&self.root)?)
        };
        let played = play(
            |arguments| {
                let mut cmd = match arguments {
                    None => self.runtime(&dir, false),
                    Some(arguments) => {
                        let mut cmd = self.configured(&dir, false);
                        #[cfg(windows)]
                        std::os::windows::process::CommandExt::raw_arg(&mut cmd, arguments);
                        #[cfg(not(windows))]
                        cmd.arg(arguments);
                        cmd
                    }
                };
                if self.nvidia && !self.skip_nvidia && !self.hosted && self.desktop_stop.is_some() {
                    self.desktop_packages.configure(&mut cmd, |name| self.desktop_package(name));
                }
                cmd.env("VODKA_NATIVE_ADAPTER", &adapter);
                cmd
            },
            log,
            || self.verify_play(),
            || {
                if self.hosted || self.desktop_stop.is_some() {
                    use std::io::Write;
                    let _ = writeln!(io::stdout(), "{STARTING}");
                }
            },
        );
        #[cfg(windows)]
        if let Some(family) = family::ours() {
            family.until_alone();
        }
        played
    }
}

fn start() -> Result<()> {
    let bin = env::current_exe()?
        .parent()
        .ok_or("Missing executable directory")?
        .to_path_buf();
    let args: Vec<_> = env::args().skip(1).collect();
    let root = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Missing LOCALAPPDATA")?)
        .join("VodkaContinued")
        .join("Native");
    let mut session = Session::parse(&args, bin, root)?;
    session.use_host_root(env::var_os("VODKA_NATIVE_ROOT"))?;
    session.execute()
}

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!(
                "{e}\nFlint could not start the game. This is a beta: in the launcher, use Copy report and Report issue so that we can find and fix the problem."
            );
            #[cfg(windows)]
            if let Some(code) = told_exit(e.as_ref()) {
                std::process::exit(code);
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
