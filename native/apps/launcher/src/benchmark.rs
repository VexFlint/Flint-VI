// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-29.
//! VIrage excludes its direct child from background load. Keep the lock here
//! and give it the actual program and environment selected for hosted Play.
use super::{Command, OsStr, PROGRAM, Path, PathBuf, Result, fs};

pub(super) struct Run {
    package: PathBuf,
    track: PathBuf,
    settings: PathBuf,
    runs: PathBuf,
}

impl Run {
    pub(super) fn parse<'a>(args: &mut impl Iterator<Item = &'a str>) -> Result<Self> {
        let mut path = || -> Result<PathBuf> {
            let path = PathBuf::from(args.next().ok_or("Incomplete VIrage request")?);
            if !path.is_absolute() {
                return Err("VIrage requires absolute paths".into());
            }
            Ok(path)
        };
        let this = Self { package: path()?, track: path()?, settings: path()?, runs: path()? };
        if !this.track.starts_with(this.package.join("tracks"))
            || !this.track.is_file()
            || !this.package.join("virage.exe").is_file()
            || !this.package.join("tools/virage.dll").is_file()
            || !this.settings.is_dir()
            || !this.runs.is_dir()
        {
            return Err("Missing VIrage package, track or run folder".into());
        }
        Ok(this)
    }

    pub(super) fn command(&self, game: &Command, root: &Path) -> Result<Command> {
        let mods = self.runs.join("mods");
        // Never reuse a folder with another run's DLL or any player mods.
        fs::create_dir(&mods)?;
        // An existing file prevents the input layer seeding a fallback under the user profile.
        let bindings = self.runs.join("bindings.ini");
        fs::File::create_new(&bindings)?;
        let mut runner = Command::new(self.package.join("virage.exe"));
        for (key, value) in game.get_envs() {
            match value {
                Some(value) => runner.env(key, value),
                None => runner.env_remove(key),
            };
        }
        let folder = game.get_envs()
            .find(|(k, _)| k.eq_ignore_ascii_case("LARP_GAME_DIR"))
            .and_then(|(_, value)| value)
            .ok_or("Missing Native game folder")?;
        runner.current_dir(&self.package)
            .env("VODKA_NATIVE_BENCHMARK", "1")
            .env("LARP_MODS_DIR", &mods)
            .env("LARP_MODS_DIR_ONLY", "1")
            .env("VISE_XINPUT_NO_BOOTSTRAP", "1")
            .env_remove("VODKA_NATIVE_VISE")
            .env_remove("VODKA_NATIVE_VISE_DIR")
            .env("LARP_PC_RENDER_PREPARE", "0")
            .env("LARP_MNK_BINDINGS", &bindings)
            .env_remove("VODKA_NATIVE_SHARED_BINDINGS")
            .env("LARP_FRAME_GENERATION", "off")
            .env("LARP_XESS_FG", "0")
            .env("LARP_WINDOW_MEMORY", "0")
            .env_remove("LARP_DATA_DIR")
            .arg("--track").arg(&self.track)
            .arg("--executable").arg(game.get_program())
            .arg("--game").arg(Path::new(folder).join(PROGRAM))
            .arg("--title-settings").arg(&self.settings)
            .arg("--runs").arg(&self.runs)
            .arg("--cache").arg(root.join("cache"))
            .arg("--mods-dir").arg(&mods)
            .args(["--env-prefix", "LARP_", "--no-inject", "--startup-timeout", "900"]);
        if game.get_args().any(|a| a == OsStr::new("-skipToIIS")) {
            runner.arg("--title-arg=-skipToIIS");
        }
        Ok(runner)
    }
}
