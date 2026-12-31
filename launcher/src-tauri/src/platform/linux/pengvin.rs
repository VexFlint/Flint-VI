//! PengVIn, the other engine on Linux: a native program that runs the game without
//! Wine or Proton. Flint starts it with a config file of Flint's own, written from the
//! same choices Vodka gets (`table`), and reads back what the player changed in its
//! in-game menu. PengVIn's own `config.toml` is only the start of that file, for the
//! options Flint does not have.
use super::{Environment, Options};
use crate::{
    config::Config,
    process::Kind,
    settings::{self, DEFAULT, Values},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(crate) mod table;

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

/// Flint's choices for PengVIn: `pengvin.toml` beside the launcher's own config.
pub(crate) struct Choices<'a> {
    pub base: &'a Path,
    pub config: &'a Config,
    pub saved: &'a Values,
    /// [`generation`] of the card.
    pub card: &'a str,
}

impl Choices<'_> {
    fn look(&self) -> table::Look<'_> {
        table::Look {
            saved: self.saved,
            pins: &self.config.linux.pins,
            series_x: self.config.launch.console == "series-x",
            card: self.card,
        }
    }

    fn file(&self) -> PathBuf {
        self.base.join("pengvin.toml")
    }

    /// What was changed in PengVIn's in-game menu since the last [`Self::write`].
    pub(crate) fn read_back(&self) -> Result<Values> {
        table::read_back(&self.file(), &self.look())
    }

    fn write(&self, file: &Path) -> Result<()> {
        if !file.exists()
            && let Ok(own) = Environment::capture().xdg("XDG_CONFIG_HOME", ".config")
        {
            settings::atomic_write(file, settings::read_optional(&own.join("PengVIn/config.toml"))?.as_bytes())?;
        }
        // Flint's size for this console unless one was saved; the preset follows the console.
        let size = settings::saved_resolution(&self.config.paths.data_dir)?.unwrap_or_else(|| {
            crate::hardware::default_resolution(&self.config.launch.console, super::primary_display()).into()
        });
        table::write(file, &self.look(), &[("display.output", size.into()), ("graphics.preset", serde_json::Value::Null)])
    }

    /// Choices of one launch. As in Vodka they win over the saved ones, every time.
    fn launch(&self) -> Vec<(String, serde_json::Value)> {
        let launch = &self.config.launch;
        let rain = self.saved.get("rain_fix").map_or(launch.rain_fix, |value| value == "on");
        let mut out = vec![
            ("title.console".to_owned(), launch.console.clone().into()),
            ("title.skip_bink".to_owned(), if launch.skip_intro { "intro" } else { "off" }.into()),
            ("title.free_roam_rain".to_owned(), rain.into()),
            ("display.vsync".to_owned(), launch.vsync.into()),
            ("run.precompile".to_owned(), precompile(&launch.prepare_mode).into()),
        ];
        if launch.resolution != DEFAULT {
            out.push(("display.output".into(), launch.resolution.clone().into()));
        }
        out.extend(table::pinned(&self.look()));
        out
    }
}

/// Which shaders are made before the game starts.
fn precompile(mode: &str) -> &'static str {
    match mode {
        "balanced" => "first",
        "fast" => "smart",
        _ => "all",
    }
}

/// The game folder PengVIn gets: the one Flint checked.
fn command_with(program: &Path, choices: &Choices, file: &Path, kind: Kind) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .envs(&Environment::capture().0)
        .env(MARK, NAME)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    match kind {
        Kind::Shaders => cmd.arg("shaders"),
        // The player's click, and the only launch that downloads or compiles anything.
        Kind::Parts => cmd.arg("setup"),
        _ => cmd.args(["run", "--json", "--no-setup"]),
    };
    cmd.arg("--config").arg(file);
    if kind != Kind::Parts {
        cmd.arg("--game").arg(&choices.config.paths.game_dir);
    }
    for (key, value) in choices.launch() {
        let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
        cmd.arg("--set").arg(format!("{key}={value}"));
    }
    if kind == Kind::Shaders {
        cmd.arg("compile");
    }
    cmd
}

/// Writes the choices and gives the command that uses them.
pub(crate) fn command(program: &Path, choices: &Choices, kind: Kind) -> Result<Command> {
    let file = choices.file();
    choices.write(&file).context("PengVIn's settings could not be written")?;
    Ok(command_with(program, choices, &file, kind))
}

/// Saves what the player changed in PengVIn's menu as Flint's choices; says how many.
pub(crate) fn keep_changes(base: &Path, config: &Config, hardware: &crate::hardware::Hardware) -> Result<usize> {
    let data = &config.paths.data_dir;
    let saved = settings::load(data)?;
    let card = generation(hardware);
    let changes = Choices { base, config, saved: &saved, card: &card }.read_back()?;
    if !changes.is_empty() {
        settings::save(data, &changes)?;
    }
    Ok(changes.len())
}

pub(crate) fn marked(cmd: &Command) -> bool {
    cmd.get_envs().any(|(key, value)| key == MARK && value.is_some_and(|v| v == NAME))
}

/// Everything PengVIn checks before it starts, without starting anything.
pub(super) fn check(program: &Path, choices: &Choices) -> Result<String> {
    // In a folder of its own: a check must not touch what the next launch reads back.
    let temp = tempfile::tempdir()?;
    let copy = temp.path().join("pengvin.toml");
    choices.write(&copy)?;
    let mut cmd = command_with(program, choices, &copy, Kind::Play);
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
    ensure!(problems.is_empty(), "PengVIn: {}", problems.iter().map(|text| plain(text)).collect::<Vec<_>>().join("\n"));
    // An older driver still runs, and the game has noise filters of its own.
    let missing: Vec<_> = text("setup").into_iter().filter(|step| step != "mesa" && step != "ray-regeneration").collect();
    ensure!(missing.is_empty(), "PengVIn: {} must be installed first. {PARTS_HINT}", missing.join(", "));
    ensure!(out.status.success(), "PengVIn check failed ({}): {}", out.status, stderr.trim());
    Ok(text("notes").join("\n"))
}

const PARTS_HINT: &str = "Click Install PengVIn parts in System.";

/// PengVIn names its own command for what is missing; in Flint that is a button.
fn plain(text: &str) -> String {
    match text.split_once(": pengvin setup") {
        // `no patched RADV at <path>`: the driver.
        Some((what, _)) if what.starts_with("no patched") => format!("The PengVIn graphics driver must be installed first. {PARTS_HINT}"),
        Some((what, _)) => format!("{what}. {PARTS_HINT}"),
        None => text.to_owned(),
    }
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
        "refused" => text("message").map(|why| Event::Refused(plain(&why))),
        "note" => text("text").map(Event::Note),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        config.launch.resolution = "1920x1080".into();
        config.linux.pins.insert("upscaler_mode".into(), "ultra quality".into());
        let saved = Values::from([("rain_fix".into(), "off".into())]);
        let choices = Choices { base: Path::new("/b"), config: &config, saved: &saved, card: "rdna4" };
        let args = |kind| {
            let cmd = command_with(Path::new("/p/pengvin"), &choices, &choices.file(), kind);
            assert!(marked(&cmd));
            cmd.get_args().map(|a| a.to_str().unwrap().to_owned()).collect::<Vec<_>>()
        };
        let play = args(Kind::Play);
        assert_eq!(play[..7], ["run", "--json", "--no-setup", "--config", "/b/pengvin.toml", "--game", "/games/a b"]);
        assert_eq!(args(Kind::Parts)[..3], ["setup", "--config", "/b/pengvin.toml"]);
        assert!(!args(Kind::Parts).contains(&"--game".to_owned()));
        // The launch's own choices and pins win every time, so they are not left to the file.
        for set in [
            "display.output=1920x1080", "display.upscaler_quality=ultra_quality", "title.free_roam_rain=false",
            "run.precompile=all", "title.skip_bink=intro",
        ] {
            assert!(play.iter().any(|arg| arg == set), "{set}: {play:?}");
        }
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

    #[test]
    fn missing_parts_name_the_button() {
        let line = r#"{"event":"refused","message":"AMD FSR must be installed first: pengvin setup fsr4"}"#;
        let expected = format!("AMD FSR must be installed first. {PARTS_HINT}");
        assert_eq!(event(line), Some(Event::Refused(expected)));
        assert!(plain("no patched RADV at /a/b.json: pengvin setup builds it").starts_with("The PengVIn graphics driver must"));
        assert_eq!(plain("The game folder is empty"), "The game folder is empty");
    }

    /// Like `pengvin_takes_every_choice`, for the whole command: `FLINT_PENGVIN` and `FLINT_GAME`.
    #[test]
    #[ignore = "needs the PengVIn program and the game"]
    fn pengvin_takes_every_launch() {
        let program = PathBuf::from(std::env::var_os("FLINT_PENGVIN").expect("FLINT_PENGVIN"));
        let game = PathBuf::from(std::env::var_os("FLINT_GAME").expect("FLINT_GAME"));
        for (console, mode, size, wanted) in [
            ("series-x", "full", "default", "1920x1080"),
            ("series-s", "balanced", "2560x1440", "2560x1440"),
            ("series-x", "fast", "3840x2160", "3840x2160"),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let mut config = Config::default();
            config.paths.game_dir = game.clone();
            config.paths.data_dir = temp.path().join("data");
            config.launch.console = console.into();
            config.launch.prepare_mode = mode.into();
            config.launch.resolution = size.into();
            let ini = settings::path(&config.paths.data_dir);
            std::fs::create_dir_all(ini.parent().unwrap()).unwrap();
            std::fs::write(&ini, "resolution = 1920x1080\nupscaler_mode = balanced\n").unwrap();
            let saved = settings::load(&config.paths.data_dir).unwrap();
            let choices = Choices { base: temp.path(), config: &config, saved: &saved, card: "rdna4" };
            let out = command(&program, &choices, Kind::Play).unwrap().arg("--dry-run").output().unwrap();
            let plan: serde_json::Value = serde_json::from_slice(&out.stdout)
                .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stderr)));
            let entries = plan["config"]["entries"].as_array().unwrap_or_else(|| panic!("{plan}"));
            let value = |key: &str| &entries.iter().find(|entry| entry["key"] == key).expect(key)["value"];
            assert_eq!(value("display.output"), wanted);
            assert_eq!(value("title.console"), console);
            assert_eq!(value("run.precompile"), precompile(mode));
            assert_eq!(value("display.upscaler_quality"), "balanced");
            println!("{console} {mode} {size}: problems {}", plan["problems"]);
        }
    }
}
