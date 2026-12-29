//! PengVIn, the other engine on Linux: a native program that runs the game without
//! Wine or Proton. Flint only starts it. It keeps its own `config.toml`, saves and
//! shader cache; the choices made in Flint go along as `--set` for that launch, so
//! an option left on its default here stays what PengVIn's own launcher says.
use super::{Environment, Options};
use crate::{
    config::Config,
    process::Kind,
    settings::{DEFAULT, Values},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Which engine runs the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Engine {
    /// PengVIn on a Radeon card if it is installed, otherwise Vodka.
    #[default]
    Auto,
    Pengvin,
    /// The Windows engine, through Proton or Wine.
    Vodka,
}

const AMD: u32 = 0x1002;
/// On the command, so that whoever runs it knows how to read and stop it.
const MARK: &str = "FLINT_ENGINE";
const NAME: &str = "pengvin";

/// The program: the player's choice, one next to the launcher, PengVIn's own
/// installation or one in `PATH`.
pub(crate) fn program(options: &Options) -> Option<PathBuf> {
    let env = Environment::capture();
    if !options.pengvin.as_os_str().is_empty() {
        return env.expand(&options.pengvin).ok().filter(|p| p.is_file());
    }
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(NAME).join(NAME)));
    let installed = env.xdg("XDG_DATA_HOME", ".local/share").ok().map(|data| data.join("PengVIn/current/pengvin"));
    let path = env.value("PATH").map(|p| std::env::split_paths(p).map(|dir| dir.join(NAME)).collect::<Vec<_>>());
    beside
        .into_iter()
        .chain(installed)
        .chain(path.unwrap_or_default())
        .find(|p| p.is_file())
}

/// The program to run if this launch is one of PengVIn's.
pub(crate) fn chosen(options: &Options, vendor: Option<u32>) -> Result<Option<PathBuf>> {
    let found = program(options);
    match options.engine {
        Engine::Vodka => Ok(None),
        Engine::Auto => Ok(found.filter(|_| vendor == Some(AMD))),
        Engine::Pengvin => found
            .map(Some)
            .context("PengVIn was not found. Choose its program under System → Linux setup, or choose another engine."),
    }
}

/// The card's generation. On Linux the launcher leaves an AMD card's `arch` unknown, because
/// Proton's settings depend on it, but the name says it.
pub(crate) fn generation(hardware: &crate::hardware::Hardware) -> String {
    crate::hardware::architecture(hardware.gpu.as_deref())
}

/// Flint's choices in PengVIn's words. `default` and what PengVIn has no equal for are left out.
fn translated(config: &Config, saved: &Values, arch: &str) -> Vec<(&'static str, String)> {
    let launch = &config.launch;
    let get = |key: &str| {
        let value = config.linux.pins.get(key).or_else(|| saved.get(key))?;
        (value != DEFAULT).then_some(value.as_str())
    };
    let mut out: Vec<(&'static str, String)> = vec![
        ("title.console", launch.console.clone()),
        ("title.skip_bink", if launch.skip_intro { "intro" } else { "off" }.into()),
        ("title.free_roam_rain", launch.rain_fix.to_string()),
        ("display.vsync", launch.vsync.to_string()),
    ];
    // As for Vodka: the launch choice first, then the one the game's menu saved.
    let size = Some(launch.resolution.as_str()).filter(|size| *size != DEFAULT).or_else(|| get("resolution"));
    out.extend(size.map(|size| ("display.output", size.into())));
    if let Some(mode) = get("display_mode") {
        out.push(("display.fullscreen", (mode == "borderless").to_string()));
    }
    if let Some(fps) = get("frame_rate").and_then(|v| v.parse::<f64>().ok()).filter(|fps| *fps > 0.0) {
        out.push(("display.frame_interval", format!("{:.3}", 1000.0 / fps)));
    }
    if let Some(upscaler) = get("upscaler") {
        let name = match upscaler {
            // Off leaves the game's own upscaler in both.
            "off" => Some("title"),
            "fsr" if matches!(arch, "rdna2" | "rdna3" | "rdna4") => Some("fsr4"),
            "fsr" => Some("fsr3"),
            "dlss" => Some("dlss"),
            "xess" => Some("xess"),
            _ => None,
        };
        out.extend(name.map(|name| ("display.upscaler", name.into())));
    }
    if let Some(mode) = get("upscaler_mode") {
        out.push(("display.upscaler_quality", mode.replace(' ', "_")));
    }
    if let Some(sharpness) = get("upscaler_sharpening") {
        out.push(("display.fsr_sharpness", if sharpness == "off" { "0" } else { sharpness }.into()));
    }
    match get("frame_generation") {
        Some("off") => out.push(("display.frame_generation", "off".into())),
        Some(times) => {
            let generator = match get("frame_generator") {
                Some("dlss") => "full",
                Some("xess") => "xefg",
                _ => "fsr",
            };
            out.push(("display.frame_generation", generator.into()));
            out.push(("display.frame_generation_frames", times.trim_end_matches('x').into()));
        }
        None => {}
    }
    for (ours, theirs) in [
        ("ray_regeneration", "display.ray_regeneration"),
        ("hdr", "display.hdr"),
        ("full_reflections", "display.full_reflections"),
        ("depth_of_field", "display.depth_of_field"),
        ("vignette", "display.vignette"),
        ("heat_haze", "display.heat_haze"),
    ] {
        if let Some(value @ ("on" | "off")) = get(ours) {
            out.push((theirs, (value == "on").to_string()));
        }
    }
    let texture = match get("texture_detail") {
        Some("full") => Some("full"),
        Some("1 level down") => Some("half"),
        Some("2 levels down") => Some("quarter"),
        _ => None,
    };
    out.extend(texture.map(|t| ("display.texture_detail", t.into())));
    let hud = match get("perf_overlay") {
        Some("off") => Some("off"),
        Some("simple") => Some("mini"),
        Some("full") => Some("full"),
        _ => None,
    };
    out.extend(hud.map(|h| ("display.perf_hud", h.into())));
    if let Some(corner) = get("panel_position") {
        out.push(("display.perf_hud_corner", corner.replace("center", "middle").replace('-', "_")));
    }
    out
}

/// The game folder PengVIn gets: the one Flint checked.
pub(crate) fn command(program: &Path, config: &Config, saved: &Values, arch: &str, kind: Kind) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .envs(&Environment::capture().0)
        .env(MARK, NAME)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if kind == Kind::Shaders {
        cmd.arg("shaders");
    } else {
        cmd.args(["run", "--json"]);
    }
    cmd.arg("--game").arg(&config.paths.game_dir);
    for (key, value) in translated(config, saved, arch) {
        cmd.arg("--set").arg(format!("{key}={value}"));
    }
    if kind == Kind::Shaders {
        cmd.arg("compile");
    }
    cmd
}

pub(crate) fn marked(cmd: &Command) -> bool {
    cmd.get_envs().any(|(key, value)| key == MARK && value.is_some_and(|v| v == NAME))
}

/// Everything PengVIn checks before it starts, without starting anything.
pub(super) fn check(program: &Path, config: &Config, saved: &Values, arch: &str) -> Result<String> {
    let mut cmd = command(program, config, saved, arch, Kind::Play);
    let out = cmd.arg("--dry-run").output().with_context(|| format!("Running {}", program.display()))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let Ok(plan) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        bail!("PengVIn did not accept these settings: {}", stderr.trim());
    };
    let text = |key: &str| -> Vec<String> {
        let list = plan[key].as_array().map(Vec::as_slice).unwrap_or_default();
        list.iter()
            .filter_map(|v| v.as_str().or_else(|| v["message"].as_str()))
            .map(str::to_owned)
            .collect()
    };
    let problems = text("problems");
    ensure!(problems.is_empty(), "PengVIn: {}", problems.join("\n"));
    ensure!(out.status.success(), "PengVIn check failed ({}): {}", out.status, stderr.trim());
    Ok(text("notes").join("\n"))
}

/// What `pengvin run --json` says, as far as Flint shows it.
#[derive(Debug, PartialEq)]
pub(crate) enum Event {
    Shaders { done: u64, total: u64 },
    Playing,
    Refused(String),
    Note(String),
}

pub(crate) fn event(line: &str) -> Option<Event> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let text = |key: &str| value[key].as_str().map(str::to_owned);
    match value["event"].as_str()? {
        "shaders" => Some(Event::Shaders {
            done: value["done"].as_u64()?,
            total: value["total"].as_u64()?,
        }),
        "phase" if value["phase"] == "title" && value["state"] == "started" => Some(Event::Playing),
        "refused" => text("message").map(Event::Refused),
        "note" => text("text").map(Event::Note),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(list: &[(&str, &str)]) -> Values {
        list.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect()
    }

    #[test]
    fn choices_are_translated_and_defaults_are_left_to_pengvin() {
        let mut config = Config::default();
        config.launch.resolution = DEFAULT.into();
        let keys = |list: &[(&'static str, String)]| list.iter().map(|(k, _)| *k).collect::<Vec<_>>();
        let plain = translated(&config, &values(&[("upscaler", DEFAULT)]), "rdna4");
        assert_eq!(keys(&plain), ["title.console", "title.skip_bink", "title.free_roam_rain", "display.vsync"]);

        let menu = translated(&config, &values(&[("resolution", "1920x1080")]), "rdna4");
        assert!(menu.contains(&("display.output", "1920x1080".into())));
        config.launch.resolution = "3840x2160".into();
        // A pin wins over the saved setting, as it does for Vodka.
        config.linux.pins.insert("upscaler_mode".into(), "ultra quality".into());
        let saved = values(&[
            ("display_mode", "borderless"), ("frame_rate", "120"), ("upscaler", "fsr"),
            ("upscaler_mode", "performance"), ("frame_generation", "2x"), ("ray_regeneration", "on"),
            ("panel_position", "top-center"), ("texture_detail", "1 level down"), ("perf_overlay", "simple"),
            // The launcher locks this one on Linux, so it must not switch PengVIn's off.
            ("neural_rendering", "off"),
        ]);
        let list = translated(&config, &saved, "rdna4");
        let get = |key: &str| list.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str());
        for (key, value) in [
            ("display.output", "3840x2160"), ("display.fullscreen", "true"), ("display.frame_interval", "8.333"),
            ("display.upscaler", "fsr4"), ("display.upscaler_quality", "ultra_quality"),
            ("display.frame_generation", "fsr"), ("display.frame_generation_frames", "2"),
            ("display.ray_regeneration", "true"), ("display.perf_hud_corner", "top_middle"),
            ("display.texture_detail", "half"), ("display.perf_hud", "mini"),
        ] {
            assert_eq!(get(key), Some(value), "{key}");
        }
        assert_eq!(get("display.neural_rendering"), None);
        let old = translated(&config, &saved, "rdna1");
        assert!(old.contains(&("display.upscaler", "fsr3".into())));
    }

    #[test]
    fn the_engine_follows_the_choice_the_card_and_the_program() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join(NAME);
        std::fs::write(&file, b"").unwrap();
        let mut options = Options { pengvin: file.clone(), ..Default::default() };
        assert_eq!(options.engine, Engine::Auto);
        assert_eq!(chosen(&options, Some(AMD)).unwrap(), Some(file.clone()));
        assert_eq!(chosen(&options, Some(0x10de)).unwrap(), None);
        options.engine = Engine::Vodka;
        assert_eq!(chosen(&options, Some(AMD)).unwrap(), None);
        options.engine = Engine::Pengvin;
        assert_eq!(chosen(&options, Some(0x10de)).unwrap(), Some(file));
        options.pengvin = temp.path().join("missing");
        assert!(chosen(&options, Some(AMD)).is_err());
        options.engine = Engine::Auto;
        assert_eq!(chosen(&options, Some(AMD)).unwrap(), None);
    }

    #[test]
    fn commands_and_events_have_pengvins_form() {
        let mut config = Config::default();
        config.paths.game_dir = "/games/a b".into();
        let args = |kind| {
            let cmd = command(Path::new("/p/pengvin"), &config, &Values::new(), "rdna4", kind);
            assert!(marked(&cmd));
            cmd.get_args().map(|a| a.to_str().unwrap().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(args(Kind::Play)[..4], ["run", "--json", "--game", "/games/a b"]);
        let shaders = args(Kind::Shaders);
        assert_eq!((shaders[0].as_str(), shaders.last().unwrap().as_str()), ("shaders", "compile"));
        assert!(!marked(&Command::new("run.sh")));

        assert_eq!(event(r#"{"event":"phase","phase":"title","state":"started","code":null}"#), Some(Event::Playing));
        assert_eq!(event(r#"{"event":"phase","phase":"title","state":"finished","code":0}"#), None);
        assert_eq!(event(r#"{"event":"shaders","done":3,"total":9}"#), Some(Event::Shaders { done: 3, total: 9 }));
        let refused = r#"{"event":"refused","kind":"game","code":13,"message":"no game"}"#;
        assert_eq!(event(refused), Some(Event::Refused("no game".into())));
        assert_eq!(event("plain text"), None);
    }
}
