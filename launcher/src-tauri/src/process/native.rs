//! The native renderer (`native/` in the repository): another program that draws
//! from the game's own data instead of what the console version records. It
//! understands the same settings, saves and `LARP_*` variables, so its command
//! is the normal one with another program. `flint-native.exe --hosted` prepares
//! what is missing by itself and ends everything it started with itself.
use super::*;

pub(crate) const FOLDER: &str = "native";
pub(crate) const EXE: &str = "flint-native.exe";

/// Whether this run is one of Native's: on Windows nothing else plays the game.
/// NVIDIA's profile belongs to the core.
pub(super) fn runs(kind: Kind) -> bool {
    matches!(kind, Kind::Play | Kind::Shaders)
}

pub(super) fn command(normal: &Command, config: &Config, root: &Path, kind: Kind) -> Result<Command> {
    let nvidia = crate::hardware::detect().vendor_id == Some(0x10de);
    Ok(command_for(&root.join(FOLDER).join(EXE), normal, config, root, kind, nvidia))
}

/// What it says before it prepares, and before the game starts (`PREPARING` and `STARTING` in `native/apps/launcher`).
const PREPARING: &str = "Preparing now.";
const STARTING: &str = "Starting the game.";

/// How far a start of the native renderer is. The game's window comes minutes after the program if shaders are missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Preparing,
    Started,
}

pub(super) fn stage(line: &Line) -> Option<Stage> {
    if line.source != "stdout" {
        None
    } else if line.text.trim_end().ends_with(PREPARING) {
        Some(Stage::Preparing)
    } else {
        (line.text.trim_end() == STARTING).then_some(Stage::Started)
    }
}

/// Why this PC cannot run it, as far as the launcher knows. No card is refused here:
/// Native itself checks what the card can do before it prepares anything, and a beta
/// needs to hear where it fails.
pub(crate) fn refused(os: &str) -> Option<&'static str> {
    let build: u32 = os.split("10.0.").nth(1)?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    (build < 26100).then_some("Flint needs Windows 11 24H2 or newer.")
}

/// Flint does not download a missing one by itself: it says what to do instead.
pub(super) fn ensure_there(root: &Path) -> Result<()> {
    ensure!(
        root.join(FOLDER).join(EXE).is_file(),
        "Some Flint files are missing next to flint-vi.exe. Extract the complete Flint Windows zip again."
    );
    Ok(())
}

/// Microsoft's Direct3D is not in the package: its licence does not let Flint pass it on, and Native is made for this one version.
/// Without this, a new installation stopped at a message about Native's own command line. `launcher/src/shell.ts` adds the button.
pub(super) fn ensure_direct3d(root: &Path) -> Result<()> {
    ensure!(
        crate::runtimes::verified(root, "agility"),
        "Flint needs Microsoft's Direct3D 12 files. Open Runtimes and click Install recommended, then press Play again."
    );
    Ok(())
}

fn command_for(exe: &Path, normal: &Command, config: &Config, root: &Path, kind: Kind, nvidia: bool) -> Command {
    let mut child = crate::platform::command(exe);
    child
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in normal.get_envs() {
        match value {
            Some(value) => child.env(key, value),
            None => child.env_remove(key),
        };
    }
    let launch = &config.launch;
    // The normal runtime takes these two as arguments.
    child.env("LARP_CONSOLE", &launch.console);
    if let Some(mb) = launch.stream_budget {
        child.env("LARP_STREAM_BUDGET_MB", mb.to_string());
    }
    child.env("VODKA_NATIVE_ROOT", config.paths.cache_dir.join(FOLDER));
    child
        .arg(if kind == Kind::Play { "play" } else { "prepare" })
        .arg(&config.paths.game_dir)
        .arg("--hosted");
    if nvidia {
        child.arg("--nvidia");
    }
    child
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(folder: &Path) -> Config {
        let game = folder.join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(config::GAME_EXE), b"exe").unwrap();
        let mut config = Config {
            paths: config::Paths {
                game_dir: game,
                larp_exe: folder.join("app").join("flint-vi.exe"),
                data_dir: folder.join("data"),
                cache_dir: folder.join("cache"),
                ..Default::default()
            },
            ..Default::default()
        };
        config.launch.console = "series-x".into();
        config.launch.stream_budget = Some(4096);
        config
    }

    #[test]
    fn the_native_renderer_gets_the_players_settings_and_its_own_folder() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(temp.path());
        let root = temp.path().join("app");
        let normal = prepare_command(&config, &root, Kind::Play).unwrap();
        let exe = root.join(FOLDER).join(EXE);
        for (kind, nvidia, args) in [(Kind::Play, true, "play"), (Kind::Shaders, false, "prepare")] {
            let child = command_for(&exe, &normal, &config, &root, kind, nvidia);
            assert_eq!(child.get_program(), exe);
            let mut want = vec![args.into(), config.paths.game_dir.clone().into_os_string(), "--hosted".into()];
            want.extend(nvidia.then(|| std::ffi::OsString::from("--nvidia")));
            assert_eq!(child.get_args().collect::<Vec<_>>(), want);
            let envs: std::collections::HashMap<_, _> = child.get_envs().collect();
            let has = |name: &str| envs[std::ffi::OsStr::new(name)].unwrap().to_owned();
            assert_eq!(has("LARP_CONSOLE"), "series-x");
            assert_eq!(has("LARP_STREAM_BUDGET_MB"), "4096");
            assert_eq!(Path::new(&has("LARP_DATA_DIR")), config.paths.data_dir);
            assert_eq!(Path::new(&has("VODKA_NATIVE_ROOT")), config.paths.cache_dir.join("native"));
        }
    }

    #[test]
    fn only_an_older_windows_is_refused() {
        for old in ["Windows 11 · 10.0.22631", "Windows 10 · 10.0.19045"] {
            assert!(refused(old).unwrap().contains("24H2"), "{old}");
        }
        for new in ["Windows 11 · 10.0.26100", "Windows 11 · 10.0.26300", "Windows 11"] {
            assert_eq!(refused(new), None, "{new}");
        }
    }

    #[test]
    fn the_launcher_knows_when_the_native_renderer_prepares_and_when_the_game_starts() {
        let line = |source, text: &str| Line { source, text: text.into() };
        assert_eq!(stage(&line("stdout", "Run native prepare first Preparing now.")), Some(Stage::Preparing));
        assert_eq!(stage(&line("stdout", "Starting the game.")), Some(Stage::Started));
        assert_eq!(stage(&line("stderr", "Starting the game.")), None);
        assert_eq!(stage(&line("stdout", "PROGRESS 64/25905")), None);
        let starter = include_str!("../../../../native/apps/launcher/src/main.rs");
        for (name, text) in [("PREPARING", PREPARING), ("STARTING", STARTING)] {
            assert!(starter.contains(&format!("const {name}: &str = \"{text}\";")), "{name}");
        }
    }

    #[test]
    fn a_new_installation_is_told_to_get_direct3d_first() {
        let temp = tempfile::tempdir().unwrap();
        let why = ensure_direct3d(temp.path()).unwrap_err().to_string();
        assert!(why.contains("Direct3D 12 files") && why.contains("Install recommended"), "{why}");
        // Another file under that name is not it.
        fs::create_dir_all(temp.path().join("D3D12")).unwrap();
        fs::write(temp.path().join("D3D12/D3D12Core.dll"), b"another").unwrap();
        assert!(ensure_direct3d(temp.path()).is_err());
    }

    #[test]
    fn only_play_and_preparation_are_the_native_renderers() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(temp.path());
        assert!(runs(Kind::Play) && runs(Kind::Shaders) && !runs(Kind::Profile));
        let normal = Command::new("normal");
        let root = temp.path().join("app");
        assert!(ensure_there(&root).unwrap_err().to_string().contains("Extract the complete"));
        fs::create_dir_all(root.join(FOLDER)).unwrap();
        fs::write(root.join(FOLDER).join(EXE), b"exe").unwrap();
        ensure_there(&root).unwrap();
        command(&normal, &config, &root, Kind::Play).unwrap();
    }
}
