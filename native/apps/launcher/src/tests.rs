// VODKA Continued, 2026-12-29. Verify texture cache overrides only reach gameplay.
// VODKA Continued, 2026-12-29. Verify the controller camera choice is confined to desktop play.
// VODKA Continued, 2026-12-28. Check Native tool availability with inert fixtures.
// VODKA Continued, 2026-12-28. Check standalone VISE consent and supervised restarts with inert files.
// VODKA Continued, 2026-12-28. Check inherited and saved stereo settings on launch and restart.
// VODKA Continued, 2026-12-28. Verify audio defaults, overrides and preparation isolation.
// VODKA Continued, 2026-12-28. Check the initial intro switch independently of validation and restart.
// VODKA Continued, 2026-12-28. Check active and legacy Rain Fix defaults on both launch paths.
// VODKA Continued, 2026-12-28. Check driver cache overrides in play and preparation.
// VODKA Continued, 2026-12-28. Check raw reflections in the standalone NVIDIA launch environment.
// VODKA Continued, 2026-12-28. Apply the desktop's NVIDIA package policy to Play native (ciborg900 #448).
// VODKA Continued, 2026-12-28. Pass skuzadev's separate SR and RR choices (01a10509) to both Native play commands.
// VODKA Continued, 2026-12-28. Carry skuzadev's Ray Reconstruction preset (01a10509) into separate Native play.
// VODKA Continued, 2026-12-28. Forward the controller output choices to separate Native play.
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's Native mod support from #446 (2b9d225b).
// VODKA Continued, 2026-12-28. Check standalone generation choices against the installed SDK.
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's Native resolution support from #446.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/2b9d225b324ad83f509d78e513712018cde08bbd
// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Verify explicit key binding selection.
// VODKA Continued, 2026-12-27. Check log isolation when process IDs repeat.
// VODKA Continued, 2026-12-27. Port the desktop controller-only switch (main 91e3fde5).
// VODKA Continued, 2026-12-27. Verify the final game status across supervised restarts.
// VODKA Continued, 2026-12-27. Test saved settings and explicit overrides.
// VODKA Continued, 2026-12-27. Check cache controls and inherited environment isolation.
// VODKA Continued, 2026-12-27. Check memory overrides and isolation.
// VODKA Continued, 2026-12-26. Opt in to GPU crash diagnostics for one launch.
// VODKA Continued, 2026-12-26. Adapted ClemEsBot1's drive path fix for the runtime alone.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/29fe57ff60d60de6b1627ae02db7b678573e9566
// VODKA Continued, 2026-12-26. Learned pipeline warmup inspired by Nyutt, Hustler PR 2 (GPL-3.0-or-later).
// https://git.gtahub.st/skodar/CoinTosser/pulls/2 at 5bf114b3874421cdaf37449dabb40c0758f8686b
// VODKA Continued, 2026-12-26. Test per-generation NVIDIA selection.
use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = env::temp_dir().join(format!(
            "vodka-native-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn session(&self, action: &str, options: &[&str]) -> Result<Session> {
        let mut args = vec![action.into(), self.0.display().to_string()];
        args.extend(options.iter().map(|s| s.to_string()));
        Session::parse(&args, self.0.clone(), self.0.join("player files"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_benchmark_uses_the_prepared_program_and_only_its_run_folder() {
    let dir = Folder::new("benchmark");
    let package = dir.0.join("package");
    let track = package.join("tracks/a.toml");
    let runs = dir.0.join("run one");
    let settings = dir.0.join("isolated");
    for path in [package.join("tracks"), package.join("tools"), settings.clone(), runs.clone()] {
        fs::create_dir_all(path).unwrap();
    }
    for file in [package.join("virage.exe"), package.join("tools/virage.dll"), track.clone()] {
        fs::write(file, b"fixture").unwrap();
    }
    let options = [
        "--hosted", "--virage", package.to_str().unwrap(), track.to_str().unwrap(),
        settings.to_str().unwrap(), runs.to_str().unwrap(),
    ];
    for action in ["prepare", "plan"] {
        assert!(dir.session(action, &options).is_err());
    }
    assert!(dir.session("play", &options[1..]).is_err());
    assert!(dir.session("play", &options[..5]).is_err());
    let session = dir.session("play", &options).unwrap();
    let generation = dir.0.join("generation");
    let mut game = session.configured(&generation, false);
    game.arg("-skipToIIS")
        .env("VODKA_NATIVE_ADAPTER", "000000001234abcd")
        .env("LARP_DATA_DIR", "personal")
        .env("LARP_MNK_BINDINGS", "bindings")
        .env("VODKA_NATIVE_VISE", "enabled")
        .env("LARP_XESS_FG", "3");
    let bench = session.benchmark.as_ref().unwrap();
    let runner = bench.command(&game, &session.root).unwrap();
    assert_eq!(Path::new(runner.get_program()), package.join("virage.exe"));
    let args: Vec<_> = runner.get_args().collect();
    let value = |name: &str| args[args.iter().position(|&arg| arg == name).unwrap() + 1];
    assert_eq!(Path::new(value("--executable")), generation.join("flint-vi-native.exe"));
    assert_eq!(Path::new(value("--cache")), session.root.join("cache"));
    assert_eq!(Path::new(value("--mods-dir")), runs.join("mods"));
    assert_eq!(Path::new(value("--title-settings")), settings);
    assert_eq!(Path::new(value("--runs")), runs);
    assert_eq!(Path::new(value("--track")), track);
    assert!(args.contains(&OsStr::new("--title-arg=-skipToIIS")));
    assert!(args.contains(&OsStr::new("--no-inject")));
    let value = |name: &str| runner.get_envs().find(|(k, _)| k.eq_ignore_ascii_case(name)).unwrap().1;
    assert_eq!(value("LARP_MODS_DIR"), Some(runs.join("mods").as_os_str()));
    for key in ["LARP_MODS_DIR_ONLY", "VODKA_NATIVE_BENCHMARK", "VISE_XINPUT_NO_BOOTSTRAP"] {
        assert_eq!(value(key), Some(OsStr::new("1")));
    }
    assert_eq!(value("LARP_PC_RENDER_PREPARE"), Some(OsStr::new("0")));
    assert_eq!(value("LARP_MNK_BINDINGS"), Some(runs.join("bindings.ini").as_os_str()));
    assert!(runs.join("bindings.ini").is_file());
    for key in ["LARP_DATA_DIR", "VODKA_NATIVE_SHARED_BINDINGS", "VODKA_NATIVE_VISE"] {
        assert_eq!(value(key), None);
    }
    assert_eq!(value("LARP_FRAME_GENERATION"), Some(OsStr::new("off")));
    assert_eq!(value("LARP_XESS_FG"), Some(OsStr::new("0")));
    assert_eq!(value("VODKA_NATIVE_ADAPTER"), Some(OsStr::new("000000001234abcd")));
    assert!(bench.command(&game, &session.root).is_err());
}

#[test]
fn desktop_package_options_require_separate_play_and_valid_combinations() {
    let dir = Folder::new("desktop packages");
    let id = "0123456789abcdef0123456789abcdef";
    for action in ["plan", "prepare", "play"] {
        assert!(dir.session(action, &["--desktop-mfg-from", "2"]).is_err());
        assert!(dir.session(action, &["--desktop-int8", "auto-precision"]).is_err());
    }
    for opts in [
        &["--desktop-mfg-from", "4"][..],
        &["--desktop-mfg-from", "3", "--desktop-mfg-from", "2"],
        &["--desktop-mfg-from", "3", "--desktop-int8-fg", "m-perf"],
        &["--desktop-mfg-from", "2", "--desktop-mfg-file"],
        &["--desktop-mfg-file", "local.dll"],
        &["--desktop-int8", "off"], &["--desktop-int8", "unknown"],
        &["--desktop-int8", "m-int8", "--mfg"],
        &["--desktop-int8", "l-int8", "--dlss-int8", "auto-performance"],
        &["--desktop-int8", "m-perf", "--desktop-int8-fg", "m-perf"],
        &["--hosted", "--desktop-mfg-from", "3"],
        &["--no-nvidia", "--desktop-int8-fg", "m-int8"],
    ] {
        let mut args = vec!["--desktop-stop", id];
        args.extend_from_slice(opts);
        assert!(dir.session("play", &args).is_err(), "{args:?}");
    }
}

#[test]
fn desktop_packages_are_verified_per_start_and_custom_paths_do_not_fall_back() {
    let dir = Folder::new("desktop packages");
    let id = "0123456789abcdef0123456789abcdef";
    let get = |cmd: &Command, key: &str| cmd.get_envs()
        .find(|(name, _)| name.eq_ignore_ascii_case(key)).and_then(|(_, value)| value.map(OsStr::to_owned));
    let mut requests = vec![];
    for (flag, fg) in [("--desktop-int8", "0"), ("--desktop-int8-fg", "1")] {
        for mode in ["auto-precision", "auto-performance", "m-perf", "l-perf", "m-int8", "l-int8"] {
            let mut opts = vec!["--desktop-stop", id, flag, mode];
            if fg == "0" { opts.extend(["--desktop-mfg-from", "3"]); }
            let session = dir.session("play", &opts).unwrap();
            for ok in [true, false, true] {
                let mut cmd = Command::new("unused");
                session.desktop_packages.configure(&mut cmd, |name| {
                    requests.push(name.to_string());
                    ok.then(|| dir.0.clone())
                });
                assert_eq!(get(&cmd, "LARP_DLSS_INT8"), ok.then(|| mode.into()));
                assert_eq!(get(&cmd, "LARP_DLSS_INT8_FG"), ok.then(|| fg.into()));
                assert_eq!(get(&cmd, "VODKA_NATIVE_INT8_MISSING"), (!ok).then(|| "1".into()));
                assert_eq!(get(&cmd, "VODKA_NATIVE_MFG_FROM"), (fg == "0").then(|| "3".into()));
                assert_eq!(get(&cmd, "VODKA_NATIVE_MFG_FILE"), (ok && fg == "0").then(|| dir.0.join("mfg/MFGUnlocker.dll").into_os_string()));
                assert!(get(&cmd, "LARP_MFG_UNLOCKER").is_none());
            }
        }
    }
    assert_eq!(requests.iter().filter(|k| k.as_str() == "mfg").count(), 18);
    assert_eq!(requests.iter().filter(|k| k.as_str() == "dlss-int8").count(), 36);
    let invalid = dir.0.join("old.txt");
    fs::write(&invalid, b"fixture only").unwrap();
    for path in ["local.dll", invalid.to_str().unwrap()] {
        let session = dir.session("play", &["--desktop-stop", id, "--desktop-mfg-from", "2",
            "--desktop-mfg-file", path]).unwrap();
        let mut cmd = Command::new("unused");
        session.desktop_packages.configure(&mut cmd, |_| panic!("unexpected fallback"));
        assert_eq!(get(&cmd, "VODKA_NATIVE_MFG_FROM"), Some("2".into()));
        assert!(get(&cmd, "VODKA_NATIVE_MFG_FILE").is_none());
    }
    let path = dir.0.join("custom MFG.dll");
    let session = dir.session("play", &["--desktop-stop", id, "--desktop-mfg-from", "2",
        "--desktop-mfg-file", path.to_str().unwrap()]).unwrap();
    for exists in [false, true] {
        if exists { fs::write(&path, b"fixture only").unwrap(); }
        let mut cmd = Command::new("unused");
        session.desktop_packages.configure(&mut cmd, |_| panic!("unexpected fallback"));
        assert_eq!(get(&cmd, "VODKA_NATIVE_MFG_FILE"), exists.then(|| path.clone().into_os_string()));
    }
}

#[test]
fn desktop_stop_is_one_play_only() {
    let dir = Folder::new("desktop");
    let flag = "--desktop-stop";
    let id = "0123456789abcdef0123456789abcdef";
    for action in ["plan", "prepare"] {
        assert!(dir.session(action, &[flag, id]).is_err());
    }
    for options in [
        &[flag][..],
        &[flag, "bad"],
        &[flag, "z123456789abcdef0123456789abcdef"],
        &[flag, id, flag, id],
    ] {
        assert!(dir.session("play", options).is_err());
    }
    let key = OsStr::new("VODKA_NATIVE_DESKTOP_STOP");
    let event = |args: &[&str], check| {
        dir.session("play", args)
            .unwrap()
            .runtime(&dir.0, check)
            .get_envs()
            .find(|(name, _)| *name == key)
            .and_then(|(_, v)| v.map(OsStr::to_owned))
    };
    assert!(isolated(key));
    assert_eq!(event(&[], false), None);
    assert_eq!(event(&[flag, id], true), None);
    assert_eq!(event(&[flag, id], false), Some(id.into()));
}

#[test]
fn play_stages_late_ray_reconstruction_only_when_missing() {
    for hosted in [false, true] {
        let folder = Folder::new("rr");
        let mut session = folder.session("play", &["--nvidia"]).unwrap();
        session.hosted = hosted;
        session.bin = folder.0.join("install/native");
        let sdk = if hosted { folder.0.join("install") } else { session.root.join("sdk") };
        let dir = session.root.join("generation");
        let dll = "dlss/nvngx_dlssd.dll";
        assert!(session.ray_reconstruction_stage(&dir).is_none());
        fs::create_dir_all(sdk.join("dlss")).unwrap();
        fs::write(sdk.join(dll), b"fixture").unwrap();
        let cmd = session.ray_reconstruction_stage(&dir).unwrap();
        assert_eq!(cmd.get_program(), session.bin.join("flint-shadermaker.exe"));
        assert!(cmd.get_args().eq([
            OsStr::new("stage"), sdk.as_os_str(), dir.as_os_str(), OsStr::new("dlss-rr")
        ]));
        session.nvidia = false;
        assert!(session.ray_reconstruction_stage(&dir).is_none());
        session.nvidia = true;
        fs::create_dir_all(dir.join("dlss")).unwrap();
        fs::write(dir.join(dll), b"staged").unwrap();
        assert!(session.ray_reconstruction_stage(&dir).is_none());
    }
}

#[test]
fn play_stages_late_ray_regeneration_only_when_missing() {
    for hosted in [false, true] {
        let folder = Folder::new("fsr-rr");
        let mut session = folder.session("play", &[]).unwrap();
        session.hosted = hosted;
        session.bin = folder.0.join("install/native");
        session.optional = vec!["amd"];
        let sdk = if hosted { folder.0.join("install") } else { session.root.join("sdk") };
        let dir = session.root.join("generation");
        let dll = "fsr/amd_fidelityfx_denoiser_dx12.dll";
        assert!(session.ray_regeneration_stage(&dir).is_none());
        fs::create_dir_all(sdk.join("fsr")).unwrap();
        fs::write(sdk.join(dll), b"fixture").unwrap();
        let cmd = session.ray_regeneration_stage(&dir).unwrap();
        assert!(cmd.get_args().eq([
            OsStr::new("stage"), sdk.as_os_str(), dir.as_os_str(), OsStr::new("fsr-rr")
        ]));
        session.optional.clear();
        assert!(session.ray_regeneration_stage(&dir).is_none());
        session.optional = vec!["amd"];
        fs::create_dir_all(dir.join("fsr")).unwrap();
        fs::write(dir.join(dll), b"staged").unwrap();
        assert!(session.ray_regeneration_stage(&dir).is_none());
    }
}

#[test]
fn no_implicit_download_or_launch() {
    let dir = Folder::new("flags");
    assert!(dir.session("default", &[]).is_err());
    assert!(dir.session("plan", &["--fetch"]).is_err());
    assert!(dir.session("play", &["--fetch"]).is_err());
    assert!(
        dir.session("prepare", &["--resolution", "invalid"])
            .is_err()
    );
    assert!(dir.session("prepare", &["--nvidia", "--nvidia"]).is_err());
    let prepare = dir.session("prepare", &["--fetch", "--nvidia"]).unwrap();
    assert!(prepare.fetch);
    assert_eq!(prepare.packages(), ["direct3d", "nvidia"]);
    assert_eq!(dir.session("play", &[]).unwrap().packages(), ["direct3d"]);
}

#[test]
fn warmup_learned_is_explicit_and_only_for_play() {
    let dir = Folder::new("learned");
    let flag = "--warmup-learned";
    let key = OsStr::new("VODKA_NATIVE_WARMUP_LEARNED");
    assert!(isolated(key));
    assert!(dir.session("prepare", &[flag]).is_err());
    assert!(dir.session("play", &[flag, flag]).is_err());
    let enabled = |action, flags: &[&str], check| {
        dir.session(action, flags)
            .unwrap()
            .runtime(&dir.0, check)
            .get_envs()
            .any(|(k, v)| k == key && v == Some(OsStr::new("1")))
    };
    for action in ["plan", "play"] {
        assert!(!enabled(action, &[], false));
        assert!(enabled(action, &[flag], false));
        assert!(enabled(action, &["--nvidia", flag], false));
        assert!(!enabled(action, &[flag], true));
    }
}

#[test]
fn missing_or_empty_tools_stop_before_creating_player_files() {
    let dir = Folder::new("incomplete");
    for file in [PROGRAM, "shaders.rpf"].into_iter().chain(TOOLS) {
        fs::write(dir.0.join(file), b"fixture").unwrap();
    }
    for name in TOOLS {
        let path = dir.0.join(name);
        fs::remove_file(&path).unwrap();
        let plan = || dir.session("plan", &["--resolution", "1920x1080"]).unwrap();
        let root = plan().root;
        assert!(plan().execute().unwrap_err().to_string().contains(name));
        fs::create_dir(&path).unwrap();
        assert!(plan().execute().unwrap_err().to_string().contains(name));
        fs::remove_dir(&path).unwrap();
        fs::write(&path, []).unwrap();
        for action in ["plan", "prepare", "play"] {
            let session = dir.session(action, &["--resolution", "1920x1080"]).unwrap();
            assert!(session.execute().unwrap_err().to_string().contains(name));
        }
        assert!(!root.exists());
        fs::write(path, b"fixture").unwrap();
    }
}

#[test]
fn preview_does_not_write_and_uses_the_same_play_arguments() {
    let dir = Folder::new("preview");
    let args = ["--resolution", "1920x1080", "--nvidia"];
    assert!(dir.session("plan", &args).unwrap().execute().is_err());
    for file in TOOLS.into_iter().chain([PROGRAM, "shaders.rpf"]) {
        fs::write(dir.0.join(file), b"fixture").unwrap();
    }
    dir.session("plan", &args).unwrap().execute().unwrap();
    let plan = dir.session("plan", &args).unwrap();
    assert!(!plan.root.exists());
    let play = dir.session("play", &args).unwrap();
    let a = plan.runtime(&dir.0, false);
    let b = play.runtime(&dir.0, false);
    assert_eq!(a.get_program(), b.get_program());
    assert!(a.get_args().eq(b.get_args()));
    assert!(a.get_envs().eq(b.get_envs()));
    assert_eq!(b.get_args().collect::<Vec<_>>(), ["-skipToIIS"]);
    let vars: std::collections::BTreeMap<_, _> = b.get_envs().collect();
    for (key, value) in [
        ("LARP_RESOLUTION", "1920x1080"),
        ("LARP_NO_MODS", "1"),
        ("LARP_PC_DLSS", "1"),
        ("LARP_PC_STREAMLINE", "1"),
    ] {
        assert_eq!(vars[OsStr::new(key)], Some(OsStr::new(value)));
    }
    assert!(
        vars.get(OsStr::new("VODKA_NATIVE_VALIDATE"))
            .copied()
            .flatten()
            .is_none()
    );
    assert!(
        play.runtime(&dir.0, true)
            .get_envs()
            .any(|(key, value)| key == "VODKA_NATIVE_VALIDATE" && value == Some(OsStr::new("1")))
    );
    assert!(isolated(OsStr::new("lArP_PC_render_swap")));
    assert!(isolated(OsStr::new("HUSTLER_AFTER")));
    assert!(!isolated(OsStr::new("PATH")));
}

#[test]
fn interrupted_update_and_stale_or_partial_generations() {
    let dir = Folder::new("selection");
    let id = "0123456789abcdef0123456789abcdef";
    let generation = dir.0.join(id);
    fs::create_dir(&generation).unwrap();
    for name in ["flint-vi-native.exe", "flint_game.dll", "render.pack"] {
        fs::write(generation.join(name), b"test").unwrap();
    }
    let digest = output_hash(&generation).unwrap();
    let selected = |key: &str| -> Result<PathBuf> {
        Generation::read(&dir.0)?.ok_or("missing")?.selected(key)
    };
    assert!(selected("a").is_err());
    publish(&dir.0, id, "a", &digest, false).unwrap();
    fs::write(dir.0.join("current.new"), "interrupted").unwrap();
    assert_eq!(selected("a").unwrap(), generation);
    assert!(selected("b").is_err());
    fs::write(generation.join("render.pack"), b"same").unwrap();
    assert!(selected("a").is_err());
    fs::remove_file(generation.join("render.pack")).unwrap();
    assert!(selected("a").is_err());
    publish(&dir.0, "../../outside", "a", &digest, false).unwrap();
    assert!(selected("a").is_err());
}

#[test]
fn second_writer_is_refused_until_release() {
    let dir = Folder::new("lock");
    let first = lock(&dir.0).unwrap();
    assert!(lock(&dir.0).is_err());
    drop(first);
    assert!(lock(&dir.0).is_ok());
}

#[test]
fn persistent_driver_changes_need_separate_play_consent() {
    let dir = Folder::new("profile");
    let flag = "--allow-nvidia-profile";
    let key = OsStr::new("VODKA_NATIVE_ALLOW_PROFILE");
    assert!(dir.session("prepare", &["--nvidia", flag]).is_err());
    assert!(dir.session("play", &[flag]).is_err());
    let enabled = |options: &[&str], check| {
        let session = dir.session("play", options).unwrap();
        session
            .runtime(&dir.0, check)
            .get_envs()
            .any(|(k, v)| k == key && v == Some(OsStr::new("1")))
    };
    assert!(!enabled(&["--nvidia"], false));
    assert!(!enabled(&["--nvidia", flag], true));
    assert!(enabled(&["--nvidia", flag], false));
}

#[test]
fn nvidia_choice_belongs_to_a_successful_preparation() {
    let dir = Folder::new("nvidia");
    let id = "0123456789abcdef0123456789abcdef";
    let read = || Generation::read(&dir.0);
    assert!(read().unwrap().is_none());
    for enabled in [false, true, false] {
        publish(&dir.0, id, "key", "output", enabled).unwrap();
        assert_eq!(read().unwrap().unwrap().nvidia, enabled);
    }
    for extra in ["unknown", "nvidia\nextra", "nvidia\n\n", "nvidia ", ""] {
        fs::write(
            dir.0.join("current"),
            format!("{id}\nkey\noutput\n{extra}\n"),
        )
        .unwrap();
        assert!(read().is_err());
    }
}

#[test]
fn skipping_nvidia_cannot_enable_driver_changes() {
    let dir = Folder::new("skip");
    let skip = "--no-nvidia";
    assert!(dir.session("prepare", &[skip]).is_err());
    for action in ["plan", "play"] {
        assert!(dir.session(action, &[skip]).is_ok());
        for other in [skip, "--nvidia", "--allow-nvidia-profile"] {
            assert!(dir.session(action, &[skip, other]).is_err());
            assert!(dir.session(action, &[other, skip]).is_err());
        }
    }
}

#[test]
fn only_equivalent_drive_paths_lose_the_verbatim_prefix() {
    for plain in [r"C:\Games\The title", r"d:\", r"E:\A & B\Été"] {
        let full = PathBuf::from(format!(r"\\?\{plain}"));
        let got = runtime_game_dir(&full, |p| {
            assert_eq!(p.as_os_str(), plain);
            Ok(full.clone())
        });
        assert_eq!(got.as_os_str(), plain);
        let different = runtime_game_dir(&full, |_| Ok(PathBuf::from(r"\\?\C:\Other")));
        assert_eq!(different, full);
        let missing = runtime_game_dir(&full, |_| Err(io::ErrorKind::NotFound.into()));
        assert_eq!(missing, full);
    }
}

#[test]
fn other_namespaces_and_extended_paths_stay_intact() {
    let long = format!(r"\\?\D:\{}\{}", "a".repeat(128), "b".repeat(128));
    for path in [
        r"C:\Games",
        r"\\server\share",
        r"\\?\UNC\server\share",
        r"\\?\Volume{1}\Games",
        r"\\.\device",
        r"\\?\C:relative",
        r"\\?\1:\Games",
        "/games",
        "",
        &long,
    ] {
        let got = runtime_game_dir(Path::new(path), |_| panic!("unexpected lookup"));
        assert_eq!(got.as_os_str(), path);
    }
}

#[cfg(windows)]
#[test]
fn runtime_gets_the_ordinary_game_drive_for_validation_and_play() {
    let dir = Folder::new("game path");
    let full = fs::canonicalize(&dir.0).unwrap();
    // The temp folder itself can be a junction or live on a network share.
    let expected = match full.components().next() {
        Some(std::path::Component::Prefix(prefix))
            if matches!(prefix.kind(), std::path::Prefix::VerbatimDisk(_))
                && full.to_str().unwrap().encode_utf16().count() < 264 =>
        {
            OsStr::new(&full.to_str().unwrap()[4..])
        }
        _ => full.as_os_str(),
    };
    for (action, check) in [("plan", false), ("prepare", true), ("play", false)] {
        let session = dir.session(action, &[]).unwrap();
        let cmd = session.runtime(&dir.0, check);
        let env: std::collections::BTreeMap<_, _> = cmd.get_envs().collect();
        assert_eq!(env[OsStr::new("LARP_GAME_DIR")], Some(expected));
        assert_eq!(session.game, full);
    }
}

#[test]
fn shared_bindings_are_explicit_and_only_for_standalone_play() {
    let dir = Folder::new("shared controls");
    let ini = dir.0.join("Key 設定.INI");
    let path = ini.to_str().unwrap();
    let invalid = dir.0.join("profile.txt");
    fs::write(&invalid, "MoveUp = W").unwrap();
    fs::write(&ini, "MoveUp = Z").unwrap();
    let selected = |cmd: Command| {
        cmd.get_envs()
            .find(|(key, _)| *key == "LARP_MNK_BINDINGS")
            .and_then(|(_, value)| value.map(PathBuf::from))
    };
    for action in ["plan", "play"] {
        let session = dir.session(action, &["--bindings", path]).unwrap();
        assert_eq!(selected(session.runtime(&dir.0, false)), Some(ini.clone()));
        assert_eq!(selected(session.runtime(&dir.0, true)), None);
        assert_eq!(selected(session.tool("flint-shadermaker.exe")), None);
        assert_eq!(
            selected(dir.session(action, &[]).unwrap().runtime(&dir.0, false)),
            None
        );
        for bad in [
            &["--bindings"][..],
            &["--bindings", "relative.ini"],
            &["--bindings", invalid.to_str().unwrap()],
            &["--bindings", path, "--bindings", path],
            &["--bindings", path, "--controller-only=xbox"],
            &["--controller-only", "--bindings", path],
            &["--hosted", "--bindings", path],
            &["--bindings", path, "--hosted"],
        ] {
            assert!(dir.session(action, bad).is_err(), "{bad:?}");
        }
    }
    assert!(dir.session("prepare", &["--bindings", path]).is_err());
    assert_eq!(fs::read_to_string(&ini).unwrap(), "MoveUp = Z");
    fs::remove_file(&ini).unwrap();
    assert!(dir.session("play", &["--bindings", path]).is_err());
    fs::create_dir(&ini).unwrap();
    assert!(dir.session("play", &["--bindings", path]).is_err());
}

#[test]
fn controller_camera_follows_desktop_play_and_restart_only() {
    const KEY: &str = "VODKA_NATIVE_CONTROLLER_CENTER";
    let folder = Folder::new("controller-camera");
    let kept = env::var(KEY).ok().filter(|s| matches!(s.as_str(), "off" | "auto" | "on"));
    let read = |cmd: Command| preset_request(&cmd, KEY).map(|s| s.to_string_lossy().into_owned());
    for desktop in [&["--hosted"][..], &["--desktop-stop", "0123456789abcdef0123456789abcdef"]] {
        let play = folder.session("play", desktop).unwrap();
        assert_eq!(read(play.runtime(&folder.0, false)), None);
        let args = [desktop, &["--controller-only=xbox"]].concat();
        let play = folder.session("play", &args).unwrap();
        assert_eq!(read(play.runtime(&folder.0, false)), kept);
        assert_eq!(read(play.configured(&folder.0, false)), kept);
        assert_eq!(read(play.runtime(&folder.0, true)), None);
        assert_eq!(read(play.tool("flint-shadermaker.exe")), None);
    }
    let direct = folder.session("play", &["--controller-only"]).unwrap();
    assert_eq!(read(direct.runtime(&folder.0, false)), None);
}

#[test]
fn controller_only_is_explicit_and_only_for_play() {
    let dir = Folder::new("controller-only");
    let input = |cmd: Command| {
        ["VODKA_NATIVE_CONTROLLER_ONLY", "LARP_MNK", "LARP_PROMPTS"].map(|name| {
            cmd.get_envs()
                .find(|(k, _)| *k == name)
                .and_then(|(_, v)| v.map(|s| s.to_owned()))
        })
    };
    for action in ["plan", "play"] {
        assert_eq!(
            input(dir.session(action, &[]).unwrap().runtime(&dir.0, false)),
            [None, None, None]
        );
        for (arg, icons) in [
            ("--controller-only", None),
            ("--controller-only=auto", Some("auto")),
            ("--controller-only=xbox", Some("xbox")),
            ("--controller-only=playstation", Some("playstation")),
        ] {
            let session = dir.session(action, &[arg]).unwrap();
            assert_eq!(
                input(session.runtime(&dir.0, false)),
                [Some("1".into()), Some("0".into()), icons.map(Into::into)]
            );
            assert_eq!(input(session.runtime(&dir.0, true)), [None, None, None]);
            assert_eq!(input(session.tool("flint-shadermaker.exe")), [None, None, None]);
            assert!(dir.session(action, &[arg, "--controller-only"]).is_err());
            assert!(dir.session("prepare", &[arg]).is_err());
        }
        for bad in [
            "--controller-only=",
            "--controller-only=keys",
            "--controller-only=1",
        ] {
            assert!(dir.session(action, &[bad]).is_err());
        }
    }
    assert!(isolated(OsStr::new("vodka_native_controller_only")));
}

#[test]
fn crash_details_are_explicit_and_only_for_play() {
    let dir = Folder::new("diagnostics");
    let dred = |cmd: &Command| {
        cmd.get_envs()
            .find(|(k, _)| *k == "LARP_D3D12_DRED")
            .and_then(|(_, v)| v.map(OsStr::to_owned))
    };
    for action in ["plan", "play"] {
        for (mode, value) in [("faults", "faults"), ("hw", "hw"), ("full", "1")] {
            let session = dir.session(action, &["--dred", mode]).unwrap();
            assert_eq!(
                dred(&session.runtime(&dir.0, false)).as_deref(),
                Some(OsStr::new(value))
            );
            assert_eq!(dred(&session.runtime(&dir.0, true)), None);
            assert_eq!(dred(&session.tool("flint-shadermaker.exe")), None);
        }
        assert_eq!(
            dred(&dir.session(action, &[]).unwrap().runtime(&dir.0, false)),
            None
        );
        for invalid in [
            &["--dred"][..],
            &["--dred", "invalid"],
            &["--dred", "off", "--dred", "full"],
            &["--dred", "--nvidia"],
            &["--dred", "faults", "--dred", "full"],
        ] {
            assert!(dir.session(action, invalid).is_err());
        }
    }
    assert!(dir.session("prepare", &["--dred", "full"]).is_err());
    assert!(isolated(OsStr::new("larp_d3d12_dred")));
}

#[test]
fn memory_budgets_are_explicit_and_runtime_only() {
    let dir = Folder::new("budgets");
    let card = "--card-budget";
    let stream = "--stream-budget";
    let values = |cmd: &Command| {
        ["LARP_CARD_BUDGET_MB", "LARP_STREAM_BUDGET_MB"].map(|key| {
            cmd.get_envs()
                .find(|(k, _)| *k == key)
                .and_then(|(_, v)| v.map(OsStr::to_owned))
        })
    };
    for flag in [card, stream] {
        assert!(dir.session("prepare", &[flag, "512"]).is_err());
        for action in ["plan", "play"] {
            assert!(dir.session(action, &[flag]).is_err());
            for bad in ["", "0", "511", "-512", "3.5", "8192MB", "17592186044416"] {
                assert!(dir.session(action, &[flag, bad]).is_err());
            }
            assert!(dir.session(action, &[flag, "512", flag, "1024"]).is_err());
            assert!(dir.session(action, &[flag, "17592186044415"]).is_ok());
        }
    }
    for action in ["plan", "play"] {
        let session = dir.session(action, &[card, "6144", stream, "512"]).unwrap();
        assert_eq!(
            values(&session.runtime(&dir.0, false)),
            [Some("6144".into()), Some("512".into())]
        );
        assert_eq!(values(&session.runtime(&dir.0, true)), [None, None]);
        assert_eq!(values(&session.tool("flint-shadermaker.exe")), [None, None]);
        let plain = dir.session(action, &[]).unwrap();
        assert_eq!(values(&plain.runtime(&dir.0, false)), [None, None]);
        assert_eq!(plain.packages(), session.packages());
    }
}

#[test]
fn texture_cache_limit_only_applies_to_play() {
    let dir = Folder::new("texture-cache");
    let flag = "--dstorage-cache-gb";
    let limit = |cmd: &Command| {
        cmd.get_envs()
            .find(|(k, _)| *k == "LARP_DSTORAGE_CACHE_GB")
            .and_then(|(_, v)| v.map(OsStr::to_owned))
    };
    assert!(dir.session("prepare", &[flag, "0"]).is_err());
    for action in ["plan", "play"] {
        let default = dir.session(action, &[]).unwrap();
        assert_eq!(limit(&default.runtime(&dir.0, false)), Some("15".into()));
        assert!(dir.session(action, &[flag]).is_err());
        assert!(dir.session(action, &[flag, "0", flag, "1"]).is_err());
        for bad in [
            "",
            "-1",
            "1.5",
            "4GB",
            "17179869184",
            "18446744073709551616",
        ] {
            assert!(dir.session(action, &[flag, bad]).is_err());
        }
        for value in ["0", "4", "16", "17179869183"] {
            let session = dir.session(action, &[flag, value]).unwrap();
            assert_eq!(limit(&session.runtime(&dir.0, false)), Some(value.into()));
            assert_eq!(limit(&session.runtime(&dir.0, true)), Some("15".into()));
            assert_eq!(limit(&session.tool("flint-shadermaker.exe")), None);
            assert_eq!(default.packages(), session.packages());
        }
    }
}

#[test]
fn plan_finds_preset_overrides_with_inherited_windows_key_casing() {
    let mut preview = Command::new("unused");
    for (key, inherited, value) in [
        ("LARP_DLSS_PRESET", "larp_dlss_preset", "K"),
        ("LARP_RR_PRESET", "LaRp_rR_pReSeT", "F"),
    ] {
        preview.env_remove(inherited);
        assert_eq!(preset_request(&preview, key), None);
        preview.env(key, value);
        assert_eq!(preset_request(&preview, key), Some(OsStr::new(value)));
    }
}

#[test]
fn direct_reflex_sleep_does_not_grant_profile_access_or_reach_validation() {
    const KEY: &str = "LARP_REFLEX_CPU_SLEEP";
    const CHILD: &str = "VODKA_TEST_NVAPI_REFLEX";
    const PROFILE: &str = "VODKA_NATIVE_ALLOW_PROFILE";
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::direct_reflex_sleep_does_not_grant_profile_access_or_reach_validation"])
            .env(CHILD, "1").env(KEY, "never").env(PROFILE, "1").output().unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("1 passed"), "{log}");
        return;
    }
    let dir = Folder::new("direct reflex");
    let cleared = |cmd: &Command, key: &str| cmd.get_envs().any(|(k, v)| k == key && v.is_none());
    for args in [&["--nvidia"][..], &["--nvidia", "--hosted"], &["--nvidia", "--desktop-stop", "0123456789abcdef0123456789abcdef"]] {
        let play = dir.session("play", args).unwrap();
        let cmd = play.runtime(&dir.0, false);
        assert!(cleared(&cmd, PROFILE));
        let cpu = cmd.get_envs().find(|(k, _)| *k == KEY).map_or(Some(OsStr::new("never")), |(_, v)| v);
        assert_eq!(cpu, Some(OsStr::new("never")), "{args:?}");
    }
    let standalone = dir.session("play", &["--nvidia"]).unwrap();
    for cmd in [standalone.runtime(&dir.0, true), dir.session("play", &["--no-nvidia"]).unwrap().runtime(&dir.0, false)] {
        assert!(cleared(&cmd, KEY) && cleared(&cmd, PROFILE));
    }
}

#[test]
fn driver_cache_controls_reach_only_play_even_without_dlss() {
    const CHILD: &str = "VODKA_TEST_CACHE_CONTROLS";
    let settings = [("LARP_DRIVER_CACHE_WARM", " OFF "), ("LARP_DRIVER_CACHE_TRIM", "pressure")];
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::driver_cache_controls_reach_only_play_even_without_dlss"])
            .env(CHILD, "1").envs(settings).env("LARP_DRIVER_CACHE_OTHER", "1").output().unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("1 passed"), "{log}");
        return;
    }
    let dir = Folder::new("driver cache");
    let preview = dir.session("plan", &["--no-nvidia"]).unwrap().runtime(&dir.0, false);
    for (key, value) in settings {
        assert_eq!(preset_request(&preview, key), Some(OsStr::new(value)));
    }
    for args in [&["--no-nvidia"][..], &["--nvidia", "--hosted"], &["--nvidia", "--desktop-stop", "0123456789abcdef0123456789abcdef"]] {
        let session = dir.session("play", args).unwrap();
        let play = session.runtime(&dir.0, false);
        let check = session.runtime(&dir.0, true);
        for (key, value) in settings {
            assert_eq!(preset_request(&play, key), Some(OsStr::new(value)));
            assert!(check.get_envs().any(|(k, v)| k.eq_ignore_ascii_case(key) && v.is_none()));
        }
        if !session.hosted {
            assert!(play.get_envs().any(|(k, v)| k == "LARP_DRIVER_CACHE_OTHER" && v.is_none()));
        }
    }
    let prepare = dir.session("prepare", &["--nvidia"]).unwrap().runtime(&dir.0, false);
    for (key, _) in settings {
        assert!(prepare.get_envs().any(|(k, v)| k.eq_ignore_ascii_case(key) && v.is_none()));
    }
}

#[test]
fn raw_reflections_override_is_limited_to_standalone_nvidia_play() {
    const KEY: &str = "LARP_RR_RAW";
    const CHILD: &str = "VODKA_TEST_RR_RAW";
    if env::var_os(CHILD).is_none() {
        for value in ["off", "on"] {
            let output = Command::new(env::current_exe().unwrap())
                .args(["--exact", "tests::raw_reflections_override_is_limited_to_standalone_nvidia_play"])
                .env(CHILD, "1").env(KEY, value).output().unwrap();
            let log = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && log.contains("1 passed"), "{value:?}: {log}");
        }
        return;
    }
    let dir = Folder::new("raw reflection setting");
    for args in [&["--nvidia"][..], &["--nvidia", "--desktop-stop", "0123456789abcdef0123456789abcdef"]] {
        let session = dir.session("play", args).unwrap();
        assert_eq!(preset_request(&session.runtime(&dir.0, false), KEY), env::var_os(KEY).as_deref());
        assert_eq!(preset_request(&session.runtime(&dir.0, true), KEY), None);
    }
    for (action, args) in [("prepare", "--nvidia"), ("play", "--no-nvidia")] {
        let cmd = dir.session(action, &[args]).unwrap().runtime(&dir.0, false);
        assert!(cmd.get_envs().any(|(key, value)| key == KEY && value.is_none()));
    }
}

#[test]
fn standalone_forwards_only_the_streamline_reflex_diagnostics_for_nvidia() {
    const CHILD: &str = "VODKA_TEST_SL_REFLEX";
    let settings = [
        ("LARP_SL_REFLEX_LIMIT", "output"),
        ("LARP_SL_REFLEX_SLEEP", "off"),
        ("LARP_SL_REFLEX_MARKERS_OPT", "true"),
    ];
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::standalone_forwards_only_the_streamline_reflex_diagnostics_for_nvidia"])
            .env(CHILD, "1").envs(settings).env("LARP_SL_REFLEX_OTHER", "1").output().unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("1 passed"), "{log}");
        return;
    }
    let dir = Folder::new("streamline reflex");
    for args in [&["--nvidia"][..], &["--nvidia", "--hosted"], &["--nvidia", "--desktop-stop", "0123456789abcdef0123456789abcdef"]] {
        let cmd = dir.session("play", args).unwrap().runtime(&dir.0, false);
        for (key, value) in settings {
            let actual = cmd.get_envs().find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map_or(Some(OsStr::new(value)), |(_, value)| value);
            assert_eq!(actual, Some(OsStr::new(value)), "{args:?}: {key}");
        }
    }
    let standalone = dir.session("play", &["--nvidia"]).unwrap();
    assert!(standalone.runtime(&dir.0, false).get_envs().any(|(k, v)| k == "LARP_SL_REFLEX_OTHER" && v.is_none()));
    for cmd in [standalone.runtime(&dir.0, true), dir.session("play", &[]).unwrap().runtime(&dir.0, false)] {
        for (key, _) in settings {
            assert!(cmd.get_envs().any(|(k, v)| k == key && v.is_none()), "{key}");
        }
    }
}

#[test]
fn reflex_with_xess_reaches_both_launch_paths_only_by_explicit_request() {
    const KEY: &str = "LARP_REFLEX_WITH_XEFG";
    const CHILD: &str = "VODKA_TEST_REFLEX_WITH_XEFG";
    if env::var_os(CHILD).is_none() {
        for value in ["1", "0", "on", " 1", ""] {
            let output = Command::new(env::current_exe().unwrap())
                .args(["--exact", "tests::reflex_with_xess_reaches_both_launch_paths_only_by_explicit_request"])
                .env(CHILD, "1").env(KEY, value).output().unwrap();
            let log = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && log.contains("1 passed"), "{value:?}: {log}");
        }
        return;
    }
    let dir = Folder::new("reflex with xess");
    let requested = env::var_os(KEY).unwrap();
    for args in [&["--nvidia"][..], &["--nvidia", "--hosted"], &["--nvidia", "--desktop-stop", "0123456789abcdef0123456789abcdef"]] {
        let session = dir.session("play", args).unwrap();
        let cmd = session.runtime(&dir.0, false);
        let actual = cmd.get_envs().find(|(key, _)| key.eq_ignore_ascii_case(KEY))
            .map_or(Some(requested.as_os_str()), |(_, value)| value);
        assert_eq!(actual.is_some_and(|v| v == "1"), requested == "1", "{args:?}");
    }
    let plain = dir.session("play", &[]).unwrap().runtime(&dir.0, false);
    assert!(plain.get_envs().any(|(key, value)| key == KEY && value.is_none()));
}

#[test]
fn dlss_presets_only_reach_nvidia_play_from_the_selected_profile() {
    const SR: &str = "LARP_DLSS_PRESET";
    const RR: &str = "LARP_RR_PRESET";
    const CHILD: &str = "VODKA_TEST_RR_PROFILE";
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::dlss_presets_only_reach_nvidia_play_from_the_selected_profile"])
            .env(CHILD, "1")
            .env(SR, "J")
            .env(RR, "E")
            .output().unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("1 passed"), "{log}");
        return;
    }
    let dir = Folder::new("rr profile");
    let path = dir.0.join("launcher-config.json");
    let file = path.to_str().unwrap();
    let id = "0123456789abcdef0123456789abcdef";
    let values = |cmd: Command| {
        [SR, RR].map(|key| cmd.get_envs().find(|(k, _)| *k == key).map(|(_, v)| v.map(|s| s.to_owned())))
    };
    let play = |args: &[&str]| dir.session("play", args).unwrap().runtime(&dir.0, false);
    let cleared = [Some(None), Some(None)];
    // Without an explicit launcher, remove both inherited hints.
    assert_eq!(values(play(&["--nvidia"])), cleared);
    assert_eq!(values(play(&["--nvidia", "--hosted"])), [None, None]);
    let desktop = play(&["--nvidia", "--desktop-stop", id]);
    assert_eq!(values(desktop), [Some(Some("J".into())), Some(Some("E".into()))]);
    assert_eq!(values(play(&["--desktop-stop", id])), cleared);
    for (sr, rr) in [
        ("default", "auto"), ("default", "default"), ("J", "auto"), ("K", "default"),
        ("L", "D"), ("M", "E"), ("F", "F"), ("13", "6"), ("J", "bad"), ("", ""),
    ] {
        let text = serde_json::json!({"launch": {"dlssPreset": sr, "rrPreset": rr}}).to_string();
        fs::write(&path, &text).unwrap();
        let expected: [Option<Option<std::ffi::OsString>>; 2] = [
            Some(matches!(sr, "J" | "K" | "L" | "M").then(|| sr.into())),
            Some(matches!(rr, "default" | "D" | "E" | "F").then(|| rr.into())),
        ];
        for action in ["play", "plan"] {
            let mut session = dir.session(action, &["--launcher-config", file]).unwrap();
            assert_eq!(values(session.runtime(&dir.0, false)), cleared);
            session.nvidia = true; // Remembered from preparation.
            assert_eq!(values(session.runtime(&dir.0, false)), expected);
            assert_eq!(values(session.runtime(&dir.0, true)), cleared);
            assert_eq!(values(session.tool("flint-shadermaker.exe")), cleared);
            session.skip_nvidia = true;
            assert_eq!(values(session.runtime(&dir.0, false)), cleared);
        }
        let explicit = play(&["--nvidia", "--desktop-stop", id, "--launcher-config", file]);
        assert_eq!(values(explicit), expected);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn controller_feedback_only_reaches_play_from_explicit_desktop_choices() {
    let dir = Folder::new("controller profile");
    let path = dir.0.join("launcher-config.json");
    fs::write(&path, r#"{"launch":{"dsTriggers":false,"dsHaptics":false,"dsTriggerStrength":"weak","dsLightbar":"amber"}}"#).unwrap();
    let read = |session: &Session, check| {
        session.runtime(&dir.0, check).get_envs().filter_map(|(key, value)| {
            let key = key.to_str()?;
            (key.starts_with("LARP_DS_") && key != "LARP_DS_SDL")
                .then_some((key.to_owned(), value?.to_str()?.to_owned()))
        }).collect::<std::collections::BTreeMap<_, _>>()
    };
    let config = ["--launcher-config", path.to_str().unwrap()];
    let expected = std::collections::BTreeMap::from([
        ("LARP_DS_TRIGGERS".to_owned(), "0".to_owned()),
        ("LARP_DS_HAPTICS".to_owned(), "0".to_owned()),
        ("LARP_DS_TRIGGER_STRENGTH".to_owned(), "weak".to_owned()),
        ("LARP_DS_LIGHTBAR".to_owned(), "amber".to_owned()),
    ]);
    let mut session = dir.session("play", &config).unwrap();
    assert_eq!(read(&session, false), expected);
    assert!(read(&session, true).is_empty());
    assert!(read(&dir.session("play", &[]).unwrap(), false).is_empty());
    session.pad_output = PadOutput::from_desktop(|key| expected.get(key).cloned());
    assert_eq!(read(&session, false), expected);
    session.pad_output = PadOutput::from_desktop(|_| Some("1".to_owned()));
    assert!(read(&session, false).is_empty());
    fs::write(&path, r#"{"launch":{"dsTriggers":true,"dsHaptics":true,"dsTriggerStrength":"bad","dsLightbar":"dynamic"}}"#).unwrap();
    assert!(read(&dir.session("plan", &config).unwrap(), false).is_empty());
}

#[test]
fn controller_input_migrates_and_survives_restarts_only_for_play() {
    let dir = Folder::new("mapped pads");
    let path = dir.0.join("launcher-config.json");
    let file = ["--launcher-config", path.to_str().unwrap()];
    for (launch, hid, sdl) in [
        (r#"{"dsPreferNative":true}"#, Some("native"), Some("0")),
        (r#"{"dsInput":"sdl","dsPreferNative":true}"#, Some("auto"), Some("1")),
        (r#"{"dsInput":"native"}"#, Some("native"), Some("0")),
        (r#"{"dsInput":"auto","dsPreferNative":true}"#, None, None),
        (r#"{"dsInput":"unknown"}"#, None, None),
        ("{}", None, None),
    ] {
        fs::write(&path, format!(r#"{{"launch":{launch}}}"#)).unwrap();
        let session = dir.session("play", &file).unwrap();
        for check in [false, true, false] {
            let cmd = session.runtime(&dir.0, check);
            for (key, asked) in [("LARP_DUALSENSE", hid), ("LARP_DS_SDL", sdl)] {
                let expected = if check { None } else { asked };
                assert_eq!(preset_request(&cmd, key), expected.map(OsStr::new), "{launch}");
            }
        }
    }
}

#[test]
fn controller_input_direct_profile_can_disable_sdl_but_cannot_redirect_it() {
    let dir = Folder::new("mapped opt out");
    let file = dir.0.join("launcher-config.json");
    fs::write(&file, r#"{"launch":{"customEnv":"LARP_SDL_PATH=untrusted; larp_sdl = FALSE"}}"#).unwrap();
    let play = dir.session("play", &["--launcher-config", file.to_str().unwrap()]).unwrap();
    let cmd = play.runtime(&dir.0, false);
    assert_eq!(preset_request(&cmd, "LARP_SDL"), Some(OsStr::new("0")));
    assert_eq!(preset_request(&cmd, "LARP_SDL_PATH"), Some(dir.0.as_os_str()));
}

#[test]
fn controller_input_uses_the_install_folder_and_isolates_direct_launches() {
    const CHILD: &str = "VODKA_TEST_MAPPED";
    let dir = Folder::new("controller runtime");
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::controller_input_uses_the_install_folder_and_isolates_direct_launches"])
            .env(CHILD, "1").env("LARP_SDL_PATH", &dir.0).env("LARP_SDL", "off")
            .env("LARP_DUALSENSE", "auto").env("LARP_DS_SDL", "1").output().unwrap();
        assert!(output.status.success(), "{output:?}");
        return;
    }
    let folder = env::var_os("LARP_SDL_PATH").unwrap();
    for args in [&[][..], &["--desktop-stop", "0123456789abcdef0123456789abcdef"], &["--hosted"]] {
        let session = dir.session("play", args).unwrap();
        let cmd = session.runtime(&dir.0, false);
        let path = if args.is_empty() { dir.0.as_os_str() } else { folder.as_os_str() };
        assert_eq!(preset_request(&cmd, "LARP_SDL_PATH"), Some(path));
        assert_eq!(preset_request(&cmd, "LARP_SDL"), Some(OsStr::new("off")));
        if !session.hosted {
            assert_eq!(preset_request(&cmd, "LARP_DS_SDL"), (!args.is_empty()).then(|| OsStr::new("1")));
            assert_eq!(preset_request(&cmd, "LARP_DUALSENSE"), (!args.is_empty()).then(|| OsStr::new("auto")));
        }
        let check = session.runtime(&dir.0, true);
        assert_eq!(preset_request(&check, "LARP_SDL"), Some(OsStr::new("0")));
        for key in ["LARP_DS_SDL", "LARP_DUALSENSE", "LARP_SDL_PATH"] {
            assert_eq!(preset_request(&check, key), None);
        }
    }
}

#[test]
fn game_options_survive_separate_play_restarts_and_stay_out_of_validation() {
    const CHILD: &str = "VODKA_TEST_GAME_OPTIONS";
    let settings = [
        ("LARP_KEPT_MIPS_MB", "384"),
        ("LARP_GAME_LANGUAGE", "fr-FR"), ("LARP_NO_TEARING", "1"),
        ("LARP_SUBRENDER_WORKERS", "8"), ("LARP_OWNED", "9PLVSSH8849X"),
        ("LARP_VSYNC", "1"), ("LARP_MIP_BIAS", "-0.5"), ("LARP_RESIZABLE_BAR", "off"),
        ("LARP_NO_LETTERBOX", "1"), ("LARP_ASYNC_COMPUTE", "0"),
        ("LARP_OVERLAY_THEME", "paper;accent=#abcdef"),
    ];
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::game_options_survive_separate_play_restarts_and_stay_out_of_validation"])
            .env("LARP_DATA_DIR", env::temp_dir())
            .env("VODKA_NATIVE_SHARED_SETTINGS", "stale")
            .env(CHILD, "1").envs(settings).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        return;
    }
    let dir = Folder::new("game settings");
    for args in [&[][..], &["--desktop-stop", "0123456789abcdef0123456789abcdef"], &["--hosted"]] {
        let session = dir.session("play", args).unwrap();
        for check in [false, true, false] {
            let cmd = session.runtime(&dir.0, check);
            let (_, shared) = cmd.get_envs().find(|(k, _)| *k == "VODKA_NATIVE_SHARED_SETTINGS").unwrap();
            assert_eq!(shared, (session.hosted && !check).then(|| OsStr::new("1")));
            for (key, value) in settings {
                let effective = cmd.get_envs().find(|(k, _)| *k == key).map_or(Some(OsStr::new(value)), |(_, v)| v);
                assert_eq!(effective, (!check && !args.is_empty()).then(|| OsStr::new(value)), "{key}");
            }
        }
    }
}

#[test]
fn game_options_follow_the_active_profile_only_during_play() {
    let dir = Folder::new("game options");
    let path = dir.0.join("launcher-config.json");
    let config = ["--launcher-config", path.to_str().unwrap()];
    let active = serde_json::json!({
        "ultimateEdition": true, "viceCityPack": true, "allowTearing": false,
        "keptMipsMb": 1,
        "subrenderWorkers": 7, "gameLanguage": "pt-BR",
        "vsync": true, "mipBias": -0.5, "resizableBar": false,
        "noLetterbox": true, "asyncCompute": false,
    });
    for enabled in [true, false] {
        let selected = if enabled { active.clone() } else { serde_json::json!({}) };
        let theme = enabled.then(|| serde_json::json!({
            "preset": "paper", "colors": {"accent":"#abcdef", "bg":"#gggggg", "unused":"#123456"}
        }));
        let data = serde_json::json!({"launch": selected, "theme": theme, "profiles": {"inactive": active}});
        fs::write(&path, data.to_string()).unwrap();
        let session = dir.session("play", &config).unwrap();
        for check in [false, true, false] {
            let cmd = session.runtime(&dir.0, check);
            for (key, value) in [
                ("LARP_KEPT_MIPS_MB", "1"),
                ("LARP_GAME_LANGUAGE", "pt-BR"), ("LARP_NO_TEARING", "1"),
                ("LARP_SUBRENDER_WORKERS", "7"), ("LARP_OWNED", "9PN4LLBR8RCH,9PLVSSH8849X"),
                ("LARP_VSYNC", "1"), ("LARP_MIP_BIAS", "-0.5"), ("LARP_RESIZABLE_BAR", "off"),
                ("LARP_NO_LETTERBOX", "1"), ("LARP_ASYNC_COMPUTE", "0"),
                ("LARP_OVERLAY_THEME", "paper;accent=#abcdef"),
            ] {
                let actual = cmd.get_envs().find(|(k, _)| *k == key).and_then(|(_, v)| v);
                assert_eq!(actual, (enabled && !check).then(|| OsStr::new(value)), "{key}");
            }
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), data.to_string());
    }
}

#[test]
fn game_options_limit_render_overrides_and_warmup_to_supported_play() {
    let dir = Folder::new("render profile");
    let path = dir.0.join("launcher-config.json");
    let args = ["--launcher-config", path.to_str().unwrap()];
    let custom = format!("LARP_NOT_LISTED=1;{}", RENDER_OPTIONS.map(|key| format!("{key}=1")).join(";"));
    for (mode, lazy, learned) in [("full", false, true), ("full", true, false), ("balanced", false, false)] {
        let profile = serde_json::json!({"launch": {
            "prepareMode": mode, "lazyPipelines": lazy, "customEnv": custom,
        }});
        fs::write(&path, profile.to_string()).unwrap();
        for gpu in ["--nvidia", "--no-nvidia"] {
            for action in ["plan", "play"] {
                let session = dir.session(action, &[args[0], args[1], gpu]).unwrap();
                for check in [false, true, false] {
                    let cmd = session.runtime(&dir.0, check);
                    let enabled = |key: &str| cmd.get_envs().any(|(k,v)| k == key && v == Some(OsStr::new("1")));
                    assert_eq!(enabled("VODKA_NATIVE_WARMUP_LEARNED"), learned && !check);
                    assert!(!enabled("LARP_NOT_LISTED"));
                    for key in RENDER_OPTIONS {
                        let all_cards = matches!(key, "LARP_ALLOW_TAA_OFF" | "LARP_KEPT_TEXTURES_MB");
                        assert_eq!(enabled(key), !check && (gpu == "--nvidia" || all_cards), "{key}");
                    }
                }
            }
        }
        assert!(dir.session("play", &[args[0], args[1], "--warmup-learned"]).unwrap().warmup);
    }
    for invalid in [
        r#"{"launch":{"customEnv":"LARP_SL_REFLEX_LIMIT=1;larp_sl_reflex_limit=0"}}"#,
        r#"{"launch":{"customEnv":"LARP_ALLOW_TAA_OFF="}}"#,
        r#"{"launch":{},"theme":["paper",{}]}"#,
    ] {
        fs::write(&path, invalid).unwrap();
        assert!(dir.session("play", &args).is_err());
    }
}

#[test]
fn display_environment_is_scoped_to_play() {
    const CHILD: &str = "VODKA_TEST_DISPLAY_CHOICE";
    const DISPLAY: &str = r"\\.\DISPLAY2";
    if env::var_os(CHILD).is_none() {
        let result = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::display_environment_is_scoped_to_play"])
            .env(CHILD, "1").env("LARP_DISPLAY", DISPLAY).env("LARP_WINDOW_MEMORY", "0").output().unwrap();
        assert!(result.status.success(), "{result:?}");
        return;
    }
    let dir = Folder::new("display transport");
    let get = |cmd: &Command, key: &str| cmd.get_envs().find(|(k, _)| *k == key).map(|(_, v)| v.map(OsStr::to_owned));
    for options in [&[][..], &["--hosted"], &["--desktop-stop", "0123456789abcdef0123456789abcdef"]] {
        let session = dir.session("play", options).unwrap();
        for check in [false, true, false] {
            let cmd = session.runtime(&dir.0, check);
            assert_eq!(get(&cmd, "LARP_DISPLAY"), Some((!check).then(|| DISPLAY.into())));
            assert_eq!(get(&cmd, "LARP_WINDOW_MEMORY"), Some((!check).then(|| "0".into())));
        }
    }
    let path = dir.0.join("launcher-config.json");
    fs::write(&path, r#"{"launch":{"gameDisplay":"last"}}"#).unwrap();
    let last = dir.session("play", &["--launcher-config", path.to_str().unwrap()]).unwrap();
    let prepare = dir.session("prepare", &[]).unwrap();
    for session in [last, prepare] {
        assert_eq!(get(&session.runtime(&dir.0, false), "LARP_DISPLAY"), Some(None));
    }
}

#[test]
fn display_choice_reaches_play_and_restarts_but_not_validation() {
    let dir = Folder::new("display");
    let path = dir.0.join("launcher-config.json");
    let config = ["--launcher-config", path.to_str().unwrap()];
    let id = r"\\?\DISPLAY#TEST#uid2";
    for (choice, expected) in [("primary", Some("primary")), (id, Some(id)), ("last", None), ("invalid", None)] {
        let data = serde_json::json!({"launch": {"gameDisplay": choice}, "profiles": {"inactive": {"gameDisplay": "primary"}}});
        fs::write(&path, data.to_string()).unwrap();
        let play = dir.session("play", &config).unwrap();
        for check in [false, true, false] {
            let cmd = play.runtime(&dir.0, check);
            let value = cmd.get_envs().find(|(key, _)| *key == "LARP_DISPLAY").and_then(|(_, v)| v);
            assert_eq!(value, if check { None } else { expected.map(OsStr::new) }, "{choice}");
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), data.to_string());
    }
}

#[test]
fn automatic_gpu_details_reach_desktop_play_and_restarts_only() {
    const KEY: &str = "LARP_D3D12_DRED";
    const CHILD: &str = "VODKA_TEST_DESKTOP_DRED";
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::automatic_gpu_details_reach_desktop_play_and_restarts_only"])
            .env(CHILD, "1").env(KEY, "hw").output().unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("1 passed"), "{log}");
        return;
    }
    let dir = Folder::new("desktop-dred");
    for args in [&["--hosted"][..], &["--desktop-stop", "0123456789abcdef0123456789abcdef"]] {
        let selected = dir.session("play", args).unwrap();
        for cmd in [selected.runtime(&dir.0, false), selected.configured(&dir.0, false)] {
            assert_eq!(preset_request(&cmd, KEY), Some(OsStr::new("hw")));
        }
        for cmd in [selected.runtime(&dir.0, true), selected.tool("flint-shadermaker.exe")] {
            assert!(cmd.get_envs().any(|(k, v)| k.eq_ignore_ascii_case(KEY) && v.is_none()));
        }
    }
    assert!(dir.session("play", &[]).unwrap().dred.is_none());
}

#[test]
fn explicit_gpu_record_overrides_the_manual_profile_on_play_and_restart() {
    let dir = Folder::new("gpu-mode");
    let path = dir.0.join("launcher-config.json");
    let config = ["--launcher-config", path.to_str().unwrap()];
    for (value, expected) in [("Hw", Some("hw")), ("OFF", None), ("0", None), ("faults", Some("faults"))] {
        let saved = serde_json::json!({"launch": {
            "gpuCrashDiagnostics": true, "customEnv": format!("larp_d3d12_dred={value}")
        }});
        fs::write(&path, saved.to_string()).unwrap();
        let selected = dir.session("play", &config).unwrap();
        assert_eq!(selected.dred, expected);
        for cmd in [selected.runtime(&dir.0, false), selected.configured(&dir.0, false)] {
            assert_eq!(preset_request(&cmd, "LARP_D3D12_DRED"), expected.map(OsStr::new));
        }
        assert!(preset_request(&selected.runtime(&dir.0, true), "LARP_D3D12_DRED").is_none());
        let flags = [&config[..], &["--dred", "full"]].concat();
        assert_eq!(dir.session("play", &flags).unwrap().dred, Some("1"));
    }
}

#[test]
fn active_desktop_profile_is_opt_in_and_explicit_values_win() {
    let dir = Folder::new("profile with spaces");
    let path = dir.0.join("launcher-config.json");
    let config = ["--launcher-config", path.to_str().unwrap()];
    fs::write(
        &path,
        r#"{"launch":{"resolution":"3440x1440","streamBudget":1024,"cardBudget":4096,
        "dstorageCacheGb":4,"gpuCrashDiagnostics":true,"allowNvidiaProfile":true,"nvidia":true}}"#,
    )
    .unwrap();
    for action in ["plan", "play"] {
        let plain = dir.session(action, &[]).unwrap();
        assert_eq!(plain.resolution, "auto");
        assert!(plain.dred.is_none());
        assert_eq!(dir.session(action, &config).unwrap().resolution, "3440x1440");
        let overrides = [
            "--resolution",
            "1280x720",
            "--card-budget",
            "8192",
            "--dstorage-cache-gb",
            "0",
            "--dred",
            "off",
        ];
        for flags in [
            [&config[..], &overrides].concat(),
            [&overrides[..], &config].concat(),
        ] {
            let session = dir.session(action, &flags).unwrap();
            assert_eq!(session.resolution, "1280x720");
            assert_eq!(session.card_budget, Some(8192));
            assert_eq!(session.stream_budget, Some(1024));
            assert_eq!(session.dstorage_gb, 0);
            assert!(session.dred.is_none());
            assert!(!session.profile && !session.nvidia);
        }
    }
}

#[test]
fn invalid_desktop_profiles_fail_before_preparation_or_play() {
    let dir = Folder::new("bad-profile");
    let path = dir.0.join("launcher-config.json");
    let config = ["--launcher-config", path.to_str().unwrap()];
    assert!(dir.session("plan", &config).is_err());
    fs::write(&path, r#"{"launch":{}}"#).unwrap();
    assert_eq!(dir.session("plan", &config).unwrap().resolution, "auto");
    assert!(dir.session("prepare", &config).is_err());
    assert!(dir.session("plan", &config[..1]).is_err());
    assert!(dir.session("play", &[config, config].concat()).is_err());
    for bad in [
        "{",
        "{}",
        r#"{"profiles":{}}"#,
        r#"{"launch":[]}"#,
        r#"{"launch":{"resolution":null}}"#,
        r#"[{"resolution":"auto"}]"#,
        r#"{"launch":{"cardBudget":511}}"#,
        r#"{"launch":{"streamBudget":17592186044416}}"#,
        r#"{"launch":{"keptMipsMb":0}}"#,
        r#"{"launch":{"keptMipsMb":17592186044416}}"#,
        r#"{"launch":{"dstorageCacheGb":17179869184}}"#,
        r#"{"launch":{"gpuCrashDiagnostics":"private-value"}}"#,
        r#"{"launch":{"resolution":"private-value"}}"#,
        r#"{"launch":{"cardBudget":512,"cardBudget":1024}}"#,
    ] {
        fs::write(&path, bad).unwrap();
        let error = dir.session("play", &config).err().unwrap().to_string();
        assert!(!error.contains("private-value"));
    }
    File::create(&path).unwrap().set_len((8 << 20) + 1).unwrap();
    assert!(dir.session("plan", &config).is_err());
    assert!(!dir.0.join("player files").exists());
}

#[test]
fn only_supported_values_follow_the_current_profile() {
    let dir = Folder::new("active");
    let path = dir.0.join("launcher-config.json");
    let config = ["--launcher-config", path.to_str().unwrap()];
    let data = concat!(
        "\u{feff}\u{feff}",
        r#"{
        "activeProfile":"Playing",
        "profiles":{"Other":{"launch":{"resolution":"3840x2160","cardBudget":999}}},
        "launch":{"resolution":"1920x1080","cardBudget":6144,"streamBudget":2048,
                  "dstorageCacheGb":0,"gpuCrashDiagnostics":true,"console":"series-s",
                  "customEnv":"LARP_UNRELATED=ignored"}
    }"#
    );
    fs::write(&path, data).unwrap();
    for action in ["plan", "play"] {
        let first = dir.session(action, &config).unwrap();
        assert_eq!(first.resolution, "1920x1080");
        assert_eq!(first.card_budget, Some(6144));
        assert_eq!(first.stream_budget, Some(2048));
        assert_eq!(first.dstorage_gb, 0);
        assert_eq!(first.dred, Some("1"));
        let game = first.runtime(&dir.0, false);
        for key in ["LARP_UNRELATED", "LARP_CONSOLE"] {
            assert!(!game.get_envs().any(|(k, v)| k == key && v.is_some()));
        }
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), data);
    fs::write(
        &path,
        r#"{"launch":{"resolution":"default","gpuCrashAuto":true}}"#,
    )
    .unwrap();
    let next = dir.session("play", &config).unwrap();
    assert_eq!(next.resolution, "auto");
    assert_eq!(next.dstorage_gb, DEFAULT_DSTORAGE_GB);
    assert!(next.card_budget.is_none() && next.stream_budget.is_none() && next.dred.is_none());
}

#[test]
fn reusing_a_process_id_preserves_the_previous_log() {
    use std::io::Write;
    let folder = Folder::new("play-logs");
    let (first, mut original) = play_log(&folder.0).unwrap();
    assert_eq!(first, format!("play-{}.log", std::process::id()));
    original.write_all(b"earlier run").unwrap();
    drop(original);
    let (next, mut current) = play_log(&folder.0).unwrap();
    assert_ne!(first, next);
    current.write_all(b"this run").unwrap();
    drop(current);
    assert_eq!(fs::read(folder.0.join(first)).unwrap(), b"earlier run");
    assert_eq!(fs::read(folder.0.join(next)).unwrap(), b"this run");
}

// Run this test binary as a synthetic game, without a renderer or game files.
#[cfg(windows)]
#[test]
fn restart_child() {
    let Ok(action) = env::var("TEST_RESTART_ACTION") else {
        return;
    };
    let id = env::var(restart::KEY).unwrap();
    eprintln!("test game {action}");
    match action.as_str() {
        "unwritten" => std::process::exit(restart::EXIT as i32),
        "gpu" => std::process::exit(0x887A_0005_u32 as i32),
        "fail" => std::process::exit(23),
        "ok" => (),
        _ => {
            restart::send(&id, &action).unwrap();
            std::process::exit(restart::EXIT as i32);
        }
    }
}

#[cfg(windows)]
#[test]
fn start_signal_requires_verified_files_and_a_successful_spawn() {
    let dir = Folder::new("failed-start");
    for hosted in [false, true] {
        for valid in [false, true] {
            let mut started = false;
            let log = (!hosted).then(|| play_log(&dir.0).unwrap());
            let result = play(
                |_| Command::new(dir.0.join("absent.exe")),
                log,
                || if valid { Ok(()) } else { Err(io::Error::other("changed")) },
                || started = true,
            );
            assert!(result.is_err());
            assert!(!started, "hosted={hosted}, verified={valid}");
        }
    }
}

#[cfg(windows)]
#[test]
fn native_replacements_report_their_own_exit_and_keep_one_log() {
    for (actions, success) in [
        (&["ok"][..], true),
        (&["fail"], false),
        (&["unwritten"], false),
        (&["", "ok"], true),
        (&["first", "fail"], false),
        (&["first", "gpu"], false),
        (&["first", r#"-mode "two words" 雪"#, "ok"], true),
        (&["first", "second", "fail"], false),
    ] {
        let folder = Folder::new("restart");
        let (name, log) = play_log(&folder.0).unwrap();
        let mut calls = 0usize;
        let mut started = false;
        let result = play(
            |args| {
                assert_eq!(args, calls.checked_sub(1).map(|i| actions[i]));
                let mut cmd = Command::new(env::current_exe().unwrap());
                cmd.args(["--exact", "tests::restart_child", "--nocapture"])
                    .env("TEST_RESTART_ACTION", actions[calls]);
                calls += 1;
                cmd
            },
            Some((name.clone(), log)),
            || Ok(()),
            || started = true,
        );
        assert!(started);
        assert_eq!(calls, actions.len());
        assert_eq!(result.is_ok(), success, "{actions:?}: {result:?}");
        let contents = fs::read_to_string(folder.0.join(name)).unwrap();
        assert_eq!(contents.matches("test game ").count(), actions.len());
        assert_eq!(
            result.as_ref().err().and_then(|e| told_exit(e.as_ref())),
            (actions.last() == Some(&"gpu")).then_some(0x887A_0005_u32 as i32)
        );
        if actions.last() == Some(&"fail") {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .starts_with("Native game exited with ")
            );
        }
    }
}

#[test]
fn inherited_audio_options_reach_play_and_restarts_but_not_validation() {
    const CHILD: &str = "VODKA_TEST_AUDIO_CONTROLS";
    let choices = [
        ("LARP_AUDIO_BUFFER_MS", "175"), ("LARP_AUDIO_MMCSS", "0"), ("LARP_STEREO_AUDIO", "1"),
        ("LARP_AUDIO_PRIORITY", "off"),
        ("LARP_SPATIAL_FRAMES", "960"), ("LARP_SPATIAL_LATENCY_MS", "80"), ("LARP_SPATIAL_LOG", "1"),
        ("LARP_SPATIAL_GAIN_DB", "-3"), ("LARP_SPATIAL_BASS_DB", "2"), ("LARP_SPATIAL_BASS_HZ", "100"),
        ("LARP_SPATIAL_LFE_DB", "-6"),
    ];
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::inherited_audio_options_reach_play_and_restarts_but_not_validation"])
            .env(CHILD, "1").envs(choices).output().unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("1 passed"), "{log}");
        return;
    }
    let dir = Folder::new("audio-controls");
    for args in [&[][..], &["--hosted"], &["--desktop-stop", "0123456789abcdef0123456789abcdef"]] {
        let s = dir.session("play", args).unwrap();
        for (key, value) in choices {
            for cmd in [s.runtime(&dir.0, false), s.configured(&dir.0, false)] {
                let set = cmd.get_envs().find(|(k, _)| k.eq_ignore_ascii_case(key));
                if s.hosted {
                    assert!(set.is_none(), "hosted play must inherit {key}");
                } else {
                    assert_eq!(set.unwrap().1, Some(OsStr::new(value)));
                }
            }
            let prepare = dir.session("prepare", &[]).unwrap().runtime(&dir.0, false);
            for cmd in [s.runtime(&dir.0, true), prepare] {
                assert!(cmd.get_envs().any(|(k, v)| k.eq_ignore_ascii_case(key) && v.is_none()));
            }
        }
    }
}

#[test]
fn thread_overrides_reach_play_and_restarts_but_not_validation() {
    const CHILD: &str = "VODKA_TEST_THREAD_CONTROLS";
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::thread_overrides_reach_play_and_restarts_but_not_validation"])
            .env(CHILD, "1")
            .env("LARP_DENORMALS", "keep")
            .env("LARP_TITLE_PRIORITY_MAX", "off")
            .env("LARP_PRIORITY_BOOST", "title")
            .env("LARP_CORES", "title")
            .env("LARP_AUDIO_CORES", "primary")
            .env("LARP_CARD_TIMES", "1")
            .env("LARP_AUDIO_TIMING", "1")
            .env("LARP_RECORD_POOL", "25000")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("1 passed"), "{log}");
        return;
    }
    let dir = Folder::new("thread-controls");
    let profile = dir.0.join("profile.json");
    let config = ["--launcher-config", profile.to_str().unwrap()];
    let save = |custom: &str| {
        let json = serde_json::json!({"launch":{"customEnv":custom}});
        fs::write(&profile, json.to_string()).unwrap();
    };
    save("larp_denormals = flush; LARP_TITLE_PRIORITY_MAX = -1; larp_priority_boost=allow; larp_cores=free; larp_audio_cores=all; larp_card_times=0; larp_audio_timing=0; larp_record_pool=0; LARP_TITLE_OTHER=1");
    let prepare = dir.session("prepare", &[]).unwrap().runtime(&dir.0, false);
    for args in [
        &[][..],
        &["--hosted"],
        &["--desktop-stop", "0123456789abcdef0123456789abcdef"],
        &config,
    ] {
        let session = dir.session("play", args).unwrap();
        let check = session.runtime(&dir.0, true);
        for (name, inherited, saved) in [
            ("LARP_DENORMALS", "keep", "flush"),
            ("LARP_TITLE_PRIORITY_MAX", "off", "-1"),
            ("LARP_PRIORITY_BOOST", "title", "allow"),
            ("LARP_CORES", "title", "free"),
            ("LARP_AUDIO_CORES", "primary", "all"),
            ("LARP_CARD_TIMES", "1", "0"),
            ("LARP_AUDIO_TIMING", "1", "0"),
            ("LARP_RECORD_POOL", "25000", "0"),
        ] {
            for cmd in [session.runtime(&dir.0, false), session.configured(&dir.0, false)] {
                let expected = if args == config { saved } else { inherited };
                assert_eq!(preset_request(&cmd, name), Some(OsStr::new(expected)), "{args:?} {name}");
                assert!(!cmd.get_envs().any(|(k, v)| k == "LARP_TITLE_OTHER" && v.is_some()));
            }
            for cmd in [&check, &prepare] {
                assert!(cmd.get_envs().any(|(k, v)| k.eq_ignore_ascii_case(name) && v.is_none()));
            }
        }
    }
    for bad in ["LARP_DENORMALS=keep;larp_denormals=keep", "LARP_TITLE_PRIORITY_MAX="] {
        save(bad);
        assert!(dir.session("play", &config).is_err());
    }
}

#[test]
fn stereo_uses_the_active_profile_and_remains_independent_of_steadier_sound() {
    let dir = Folder::new("stereo");
    let path = dir.0.join("profile.json");
    for enabled in [true, false] {
        let saved = Launch { steadier_sound: enabled, ..Launch::default() };
        assert!(audio_options(&saved, |_| None).unwrap()[2..].iter().all(Option::is_none));
        let text = serde_json::json!({
            "profiles":{"inactive":{"launch":{"customEnv":"LARP_STEREO_AUDIO=1"}}},
            "launch":{"steadierSound":enabled,"customEnv":"larp_stereo_audio=0; LARP_SPATIAL_GAIN_DB = -5; LARP_SPATIAL_OTHER=1"}
        }).to_string();
        fs::write(&path, &text).unwrap();
        let launch = desktop_launch(path.to_str().unwrap()).unwrap();
        let options = audio_options(&launch, |_| Some("1".into())).unwrap();
        assert_eq!(options[2].as_deref(), Some(OsStr::new("0")));
        for action in ["plan", "play"] {
            let session = dir.session(action, &["--launcher-config", path.to_str().unwrap()]).unwrap();
            for cmd in [session.runtime(&dir.0, false), session.configured(&dir.0, false)] {
                let get = |name: &str| cmd.get_envs().find(|(k, _)| k.eq_ignore_ascii_case(OsStr::new(name))).and_then(|(_, v)| v);
                assert_eq!(get("LARP_STEREO_AUDIO"), Some(OsStr::new("0")));
                assert_eq!(get("LARP_SPATIAL_GAIN_DB"), Some(OsStr::new("-5")));
                assert_eq!(get("LARP_SPATIAL_OTHER"), None);
            }
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn steadier_sound_uses_only_the_active_audio_choices() {
    let dir = Folder::new("sound");
    let path = dir.0.join("profile.json");
    let config = ["--launcher-config", path.to_str().unwrap()];
    let values = |cmd: Command| AUDIO.map(|(key, _)| {
        cmd.get_envs().find(|(k, _)| k.eq_ignore_ascii_case(OsStr::new(key))).and_then(|(_, v)| v.map(OsStr::to_owned))
    });
    for (enabled, custom, expected) in [
        (false, "", [None, None]),
        (true, "", [Some("150"), Some("1")]),
        (true, "larp_audio_buffer_ms = 220", [Some("220"), Some("1")]),
        (true, "LARP_AUDIO_MMCSS=0", [Some("150"), Some("0")]),
        (false, "LARP_AUDIO_MMCSS = on; LARP_AUDIO_BUFFER_MS=0", [Some("0"), Some("on")]),
    ] {
        let text = serde_json::json!({
            "profiles":{"other":{"launch":{"steadierSound":true}}},
            "launch":{"steadierSound":enabled,"customEnv":format!("LARP_UNRELATED=ignored;{custom}")}
        }).to_string();
        fs::write(&path, &text).unwrap();
        let saved = desktop_launch(path.to_str().unwrap()).unwrap();
        assert_eq!(audio_options(&saved, |_| None).unwrap()[..2], expected.map(|v| v.map(OsString::from)));
        let effective = audio_options(&saved, |name| env::var_os(name)).unwrap();
        for action in ["plan", "play"] {
            let session = dir.session(action, &config).unwrap();
            let cmd = session.runtime(&dir.0, false);
            assert!(!cmd.get_envs().any(|(k, v)| k == "LARP_UNRELATED" && v.is_some()));
            assert_eq!(values(cmd), effective);
            assert_eq!(values(session.configured(&dir.0, false)), effective);
            assert!(values(session.runtime(&dir.0, true)).iter().all(Option::is_none));
            assert!(values(session.tool("flint-shadermaker.exe")).iter().all(Option::is_none));
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
    let mut saved = Launch { steadier_sound: true, ..Launch::default() };
    let inherited = |key: &str| (key == "LARP_AUDIO_BUFFER_MS").then(|| "90".into());
    assert_eq!(audio_options(&saved, inherited).unwrap()[..2], [Some("90".into()), Some("1".into())]);
    saved.custom_env = "larp_audio_buffer_ms=45; larp_audio_priority = off".into();
    assert_eq!(audio_options(&saved, inherited).unwrap()[..2], [Some("45".into()), Some("1".into())]);
    let options = audio_options(&saved, |_| Some("1".into())).unwrap();
    let index = AUDIO.iter().position(|(key, _)| *key == "LARP_AUDIO_PRIORITY").unwrap();
    assert_eq!(options[index].as_deref(), Some(OsStr::new("off")));
    for invalid in ["LARP_AUDIO_PRIORITY=1;larp_audio_priority=0", "LARP_AUDIO_BUFFER_MS", "LARP_AUDIO_MMCSS=1;larp_audio_mmcss=0", "LARP_AUDIO_BUFFER_MS=x\0y"] {
        saved.custom_env = invalid.into();
        assert!(audio_options(&saved, inherited).is_err());
    }
}

#[test]
fn intro_videos_follow_the_active_profile_and_explicit_options_win() {
    let dir = Folder::new("intro");
    let path = dir.0.join("profile.json");
    let config = ["--launcher-config", path.to_str().unwrap()];
    let skips = |cmd: Command| cmd.get_args().eq([OsStr::new("-skipToIIS")]);
    for action in ["plan", "play"] {
        let runtime = |args: &[&str]| dir.session(action, args).unwrap().runtime(&dir.0, false);
        assert!(skips(runtime(&[])));
        assert!(skips(runtime(&["--intro", "skip"])));
        assert_eq!(runtime(&["--hosted", "--intro", "show"]).get_args().count(), 0);
        for text in [
            r#"{"launch":{},"profiles":{"inactive":{"launch":{"skipIntro":false}}}}"#,
            r#"{"launch":{"skipIntro":true}}"#,
        ] {
            fs::write(&path, text).unwrap();
            assert!(skips(runtime(&config)));
            assert_eq!(runtime(&[config[0], config[1], "--intro", "show"]).get_args().count(), 0);
        }
        let text = r#"{"launch":{"skipIntro":false}}"#;
        fs::write(&path, text).unwrap();
        let session = dir.session(action, &config).unwrap();
        assert_eq!(session.runtime(&dir.0, false).get_args().count(), 0);
        assert!(skips(session.runtime(&dir.0, true)));
        assert_eq!(session.configured(&dir.0, false).get_args().count(), 0);
        for args in [
            [config[0], config[1], "--intro", "skip"],
            ["--intro", "skip", config[0], config[1]],
        ] {
            assert!(skips(runtime(&args)));
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        fs::write(&path, r#"{"launch":{"skipIntro":"false"}}"#).unwrap();
        assert!(dir.session(action, &config).is_err());
        for bad in [&["--intro"][..], &["--intro", "no"], &["--intro", "skip", "--intro", "show"]] {
            assert!(dir.session(action, bad).is_err());
        }
    }
    assert!(dir.session("prepare", &["--intro", "show"]).is_err());
}

#[test]
fn rain_fix_follows_the_active_profile_only_for_standalone_play() {
    let dir = Folder::new("rain-fix");
    let path = dir.0.join("profile.json");
    let config = ["--launcher-config", path.to_str().unwrap()];
    let value = |cmd: &Command, name: &str| {
        cmd.get_envs().find(|(k, _)| k.eq_ignore_ascii_case(OsStr::new(name)))
            .and_then(|(_, v)| v?.to_str()).map(str::to_owned)
    };
    let rain = "LARP_RAIN_FIX";
    let weather = "LARP_WEATHER_FIX";
    for action in ["plan", "play"] {
        let plain = dir.session(action, &[]).unwrap();
        for name in [rain, weather] {
            assert_eq!(value(&plain.runtime(&dir.0, false), name), None);
            assert!(isolated(OsStr::new(name)));
            assert!(is_launchers(OsStr::new(name)));
        }
        for (text, expected, opt_in) in [
            (r#"{"launch":{"rainFix":false}}"#, "1", None),
            (r#"{"rainFixDefaultV090":false,"launch":{"rainFix":false,"weatherFix":true}}"#, "1", Some("1")),
            (r#"{"rainFixDefaultV090":true,"launch":{},"profiles":{"other":{"launch":{"rainFix":false,"weatherFix":true}}}}"#, "1", None),
            (r#"{"rainFixDefaultV090":true,"launch":{"rainFix":true,"weatherFix":false}}"#, "1", None),
            (r#"{"rainFixDefaultV090":true,"launch":{"rainFix":false,"weatherFix":true}}"#, "0", Some("1")),
            (r#"{"rainFixDefaultV090":true,"launch":{"rainFix":false}}"#, "0", None),
        ] {
            fs::write(&path, text).unwrap();
            let saved = dir.session(action, &config).unwrap();
            let cmd = saved.runtime(&dir.0, false);
            for name in [rain, weather] {
                assert_eq!(value(&saved.runtime(&dir.0, true), name), None);
                assert_eq!(value(&saved.tool("flint-shadermaker.exe"), name), None);
            }
            assert_eq!(value(&cmd, rain).as_deref(), Some(expected));
            assert_eq!(value(&cmd, weather).as_deref(), opt_in);
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        for bad in [r#"{"launch":{"rainFix":"0"}}"#, r#"{"launch":{"weatherFix":1}}"#, r#"{"rainFixDefaultV090":1,"launch":{}}"#] {
            fs::write(&path, bad).unwrap();
            assert!(dir.session(action, &config).is_err());
        }
    }
    assert!(dir.session("prepare", &config).is_err());
}

#[test]
fn shader_progress_follows_the_active_launch_without_changing_preparation() {
    let dir = Folder::new("shader-progress");
    let path = dir.0.join("profile.json");
    let config = ["--launcher-config", path.to_str().unwrap()];
    let flag = "--shader-progress";
    let hidden = |cmd: Command| {
        cmd.get_envs()
            .any(|(k, v)| k == "LARP_HIDE_PIPELINE_BANNER" && v == Some(OsStr::new("1")))
    };
    for action in ["plan", "play"] {
        let runtime = |args: &[&str]| dir.session(action, args).unwrap().runtime(&dir.0, false);
        assert!(!hidden(runtime(&[])));
        let text = r#"{"launch":{"hidePipelineBanner":true}}"#;
        fs::write(&path, text).unwrap();
        assert!(hidden(runtime(&config)));
        let saved = dir.session(action, &config).unwrap();
        assert!(!hidden(saved.runtime(&dir.0, true)));
        assert!(!hidden(saved.tool("flint-shadermaker.exe")));
        for args in [
            [config[0], config[1], flag, "shown"],
            [flag, "shown", config[0], config[1]],
        ] {
            assert!(!hidden(runtime(&args)));
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        fs::write(
            &path,
            r#"{"profiles":{"other":{"launch":{"hidePipelineBanner":true}}},"launch":{}}"#,
        )
        .unwrap();
        assert!(!hidden(runtime(&config)));
        assert!(hidden(runtime(&[flag, "hidden"])));
        fs::write(&path, r#"{"launch":{"hidePipelineBanner":"true"}}"#).unwrap();
        assert!(dir.session(action, &config).is_err());
        for invalid in [
            &[flag][..],
            &[flag, "yes"],
            &[flag, "hidden", flag, "shown"],
        ] {
            assert!(dir.session(action, invalid).is_err());
        }
    }
    assert!(dir.session("prepare", &[flag, "hidden"]).is_err());
    assert!(isolated(OsStr::new("larp_hide_pipeline_banner")));
}

#[test]
fn the_launcher_keeps_the_players_settings_and_no_switch_of_a_renderer() {
    for kept in [
        "LARP_RESOLUTION",
        "larp_console",
        "LARP_DATA_DIR",
        "LARP_MNK_BINDINGS",
        "LARP_OWNED",
        "LARP_MODS_DIR",
        "LARP_MODS_DIR_ONLY",
    ] {
        assert!(is_launchers(kept.as_ref()), "{kept}");
    }
    for ours in [
        "LARP_PC_DLSS",
        "LARP_D3D12_BG_MODE",
        "LARP_CACHE_DIR",
        "LARP_GAME_DIR",
        "HUSTLER_COLLECTS",
        "VODKA_NATIVE_ADAPTER",
        "PATH",
    ] {
        assert!(!is_launchers(ours.as_ref()), "{ours}");
    }
    let game = Folder::new("hosted");
    let parse = |options: &[&str]| {
        let args: Vec<_> = ["play", game.0.to_str().unwrap()]
            .iter()
            .chain(options)
            .map(|a| a.to_string())
            .collect();
        Session::parse(
            &args,
            env::temp_dir().join("installation").join("native"),
            env::temp_dir().join("root"),
        )
    };
    let hosted = parse(&["--hosted"]).unwrap();
    assert_eq!(hosted.sdk(), env::temp_dir().join("installation"));
    assert_eq!(
        parse(&[]).unwrap().sdk(),
        env::temp_dir().join("root").join("sdk")
    );
    assert!(parse(&["--hosted", "--hosted"]).is_err());
}

#[test]
fn hosted_play_tracks_the_installation_and_keeps_diagnostics_explicit() {
    let folder = Folder::new("native-hosted");
    let cache = folder.0.join("installation");
    let mut hosted = folder.session("play", &["--hosted"]).unwrap();
    assert!(hosted.use_host_root(Some("relative".into())).is_err());
    hosted.use_host_root(Some(cache.clone().into())).unwrap();
    assert_eq!(hosted.root, cache);
    let mut standalone = folder.session("play", &[]).unwrap();
    let before = standalone.root.clone();
    standalone.use_host_root(Some(cache.into())).unwrap();
    assert_eq!(standalone.root, before);
    for (args, expected) in [
        (
            &["--hosted"][..],
            card_record(true, env::var("LARP_D3D12_DRED").ok().as_deref()),
        ),
        (&["--hosted", "--dred", "faults"], Some("faults")),
        (&["--hosted", "--dred", "off"], None),
        (&["--dred", "full", "--hosted"], Some("1")),
    ] {
        let session = folder.session("play", args).unwrap();
        for check in [false, true] {
            let child = session.runtime(&folder.0, check);
            let value = child
                .get_envs()
                .find(|(k, _)| *k == "LARP_D3D12_DRED")
                .and_then(|(_, v)| v);
            assert_eq!(
                value,
                if check {
                    None
                } else {
                    expected.map(OsStr::new)
                }
            );
        }
    }
    assert!(folder.session("prepare", &["--hosted", "--fetch"]).is_err());
    let session = folder
        .session("play", &["--hosted", "--controller-only=xbox"])
        .unwrap();
    for cmd in [
        session.runtime(&folder.0, false),
        session.configured(&folder.0, false),
    ] {
        let vars: std::collections::BTreeMap<_, _> = cmd.get_envs().collect();
        assert_eq!(
            vars[OsStr::new("VODKA_NATIVE_CONTROLLER_ONLY")],
            Some(OsStr::new("1"))
        );
        assert_eq!(vars[OsStr::new("LARP_PROMPTS")], Some(OsStr::new("xbox")));
    }
}

#[test]
fn the_full_record_of_the_card_is_kept_only_when_the_launcher_asks() {
    for (hosted, asked, kept) in [
        (true, Some("hw"), Some("hw")),
        (true, Some("1"), Some("1")),
        (true, Some("0"), None),
        (true, Some(" "), None),
        (true, Some("OFF"), None),
        (true, None, Some("faults")),
        (false, None, None),
        (false, Some(" HW "), Some("hw")),
        (false, Some("faults"), Some("faults")),
        (false, Some("1"), Some("1")),
    ] {
        assert_eq!(card_record(hosted, asked), kept, "{hosted} {asked:?}");
    }
}

#[test]
fn optional_upscalers_are_enabled_only_for_staged_packages() {
    let dir = Folder::new("upscalers");
    let mut session = dir.session("play", &["--hosted"]).unwrap();
    for (packages, amd, intel) in [
        (vec![], "0", "0"), (vec!["amd"], "1", "0"),
        (vec!["intel"], "0", "1"), (vec!["amd", "intel"], "1", "1"),
    ] {
        session.optional = packages;
        assert_eq!(&session.packages()[1..], session.optional);
        let cmd = session.runtime(&dir.0, false);
        let vars: std::collections::BTreeMap<_, _> = cmd.get_envs().collect();
        for (name, value, folder) in [("FSR", amd, "fsr"), ("XESS", intel, "xess")] {
            assert_eq!(vars[OsStr::new(&format!("LARP_PC_{name}"))], Some(OsStr::new(value)));
            assert_eq!(vars[OsStr::new(&format!("LARP_{name}_PATH"))], Some(dir.0.join(folder).as_os_str()));
        }
    }
}

#[test]
fn all_launcher_presets_reach_the_native_host_without_enabling_mods() {
    let dir = Folder::new("presets");
    assert_eq!(larp_game::settings::RESOLUTIONS.len(), 24);
    for preset in larp_game::settings::RESOLUTIONS {
        let session = dir.session("plan", &["--resolution", preset.text]).unwrap();
        let command = session.configured(&dir.0, false);
        let var = |key: &str| command.get_envs().find(|(name, _)| *name == key).and_then(|(_, value)| value);
        assert_eq!(var("LARP_RESOLUTION"), Some(std::ffi::OsStr::new(preset.text)));
        assert_eq!(var("LARP_NO_MODS"), Some(std::ffi::OsStr::new("1")));
        assert_eq!(var("VODKA_NATIVE_ULTRAWIDE_DIR"), Some(session.root.join("ultrawide").as_os_str()));
    }
    assert!(dir.session("plan", &["--resolution", "3441x1440"]).is_err());
}

#[test]
fn ultrawide_auto_follows_the_profile_unless_a_size_is_selected() {
    let dir = Folder::new("wide-auto");
    let path = dir.0.join("launcher-config.json");
    fs::write(&path, r#"{"launch":{"resolution":"default","ultrawide":true}}"#).unwrap();
    let config = ["--launcher-config", path.to_str().unwrap()];
    let enabled = |cmd: Command| cmd.get_envs().any(|(k, v)| k == "LARP_ULTRAWIDE" && v == Some(OsStr::new("1")));
    for action in ["plan", "play"] {
        for args in [&["--ultrawide"][..], &config] {
            let s = dir.session(action, args).unwrap();
            assert!(enabled(s.configured(&dir.0, false)));
            assert!(!enabled(s.configured(&dir.0, true)));
        }
        for size in ["3840x1080", "5120x1440", "2560x1080", "1600x1200", "2160x1440", "1920x1200"] {
            let s = dir.session(action, &[config[0], config[1], "--resolution", size]).unwrap();
            assert_eq!(s.resolution, size);
            assert!(!enabled(s.configured(&dir.0, false)));
        }
        assert!(dir.session(action, &["--ultrawide", "--resolution", "5120x1440"]).is_err());
        assert!(dir.session(action, &["--hosted", "--ultrawide"]).is_err());
        assert!(dir.session(action, &["--ultrawide", "--ultrawide"]).is_err());
    }
    assert!(dir.session("prepare", &["--ultrawide"]).is_err());
}

#[test]
fn explicitly_selected_helpers_do_not_mix_or_reach_preparation() {
    let dir = Folder::new("generation-helper");
    for bad in [
        &["--mfg", "--dlss-int8", "m-int8"][..],
        &["--mfg", "--dlss-int8-fg"], &["--no-nvidia", "--mfg"], &["--hosted", "--mfg"],
        &["--dlss-int8-fg"], &["--dlss-int8", "bad"], &["--dlss-int8", "off"],
        &["--dlss-int8", "auto-precision", "--hosted"], &["--mfg", "--mfg"],
    ] {
        assert!(dir.session("play", bad).is_err(), "{bad:?}");
    }
    assert!(dir.session("prepare", &["--mfg"]).is_err());
    let has = |cmd: &Command, key: &str| cmd.get_envs().find(|(k, _)| k == &key).and_then(|(_, v)| v).map(OsStr::to_owned);
    for action in ["plan", "play"] {
        for mode in ["auto-precision", "auto-performance", "m-int8", "m-perf", "l-int8", "l-perf"] {
            for fg in [false, true] {
                let mut args = vec!["--nvidia", "--dlss-int8", mode];
                if fg { args.insert(0, "--dlss-int8-fg"); }
                let session = dir.session(action, &args).unwrap();
                let cmd = session.runtime(&dir.0, false);
                assert_eq!(has(&cmd, "LARP_MFG_UNLOCKER"), None);
                assert_eq!(has(&cmd, "LARP_DLSS_INT8"), Some(mode.into()));
                assert_eq!(has(&cmd, "LARP_DLSS_INT8_DIR"), Some(session.sdk().join("dlss-int8").into_os_string()));
                assert_eq!(has(&cmd, "LARP_DLSS_INT8_FG"), Some(if fg { "1" } else { "0" }.into()));
                assert_eq!(has(&session.runtime(&dir.0, true), "LARP_DLSS_INT8"), None);
            }
        }
        let mfg = dir.session(action, &["--nvidia", "--mfg"]).unwrap();
        assert_eq!(has(&mfg.runtime(&dir.0, false), "LARP_MFG_UNLOCKER"), Some(mfg.sdk().join("mfg").join("MFGUnlocker.dll").into_os_string()));
        assert_eq!(has(&mfg.runtime(&dir.0, false), "LARP_DLSS_INT8"), None);
        assert_eq!(has(&mfg.runtime(&dir.0, true), "LARP_MFG_UNLOCKER"), None);
    }
}

#[test]
fn only_windows_10_gets_direct3d_from_the_package_for_preparation() {
    let dir = Folder::new("windows-10");
    let mut session = dir.session("prepare", &[]).unwrap();
    let mut folder = |windows_10, hosted| {
        (session.windows_10, session.hosted) = (windows_10, hosted);
        let tool = session.tool("flint-shadermaker.exe");
        tool.get_envs().find(|(k, _)| *k == "VODKA_NATIVE_D3D12").and_then(|(_, v)| v.map(PathBuf::from))
    };
    assert_eq!(folder(false, false), None);
    assert_eq!(folder(false, true), None);
    assert_eq!(folder(true, false), Some(dir.0.join("player files").join("sdk").join("D3D12")));
    assert_eq!(folder(true, true), Some(dir.0.parent().unwrap().join("D3D12")));
}

#[test]
fn every_launcher_preset_reaches_standalone_play() {
    let dir = Folder::new("resolution");
    let resolution = larp_game::settings::SETTINGS.iter().find(|s| s.key == "resolution").unwrap();
    for size in resolution.choices.iter().map(|c| c.text).chain(["auto"]) {
        let session = dir.session("play", &["--resolution", size]).unwrap();
        assert!(session.runtime(&dir.0, false).get_envs().any(|(key, v)| key == "LARP_RESOLUTION" && v == Some(OsStr::new(size))));
    }
    assert!(dir.session("play", &["--resolution", "3440x1440"]).is_ok());
    assert!(dir.session("play", &["--resolution", "3441x1440"]).is_err());
}

#[test]
fn helper_plan_checks_the_nvidia_choice_without_fetching_or_preparing() {
    let dir = Folder::new("helper-plan");
    for file in [PROGRAM, "shaders.rpf"].into_iter().chain(TOOLS) {
        fs::write(dir.0.join(file), b"fixture").unwrap();
    }
    for args in [vec!["--mfg"], vec!["--dlss-int8", "auto-precision", "--dlss-int8-fg"]] {
        let plan = dir.session("plan", &args).unwrap();
        let root = plan.root.clone();
        assert!(plan.execute().unwrap_err().to_string().contains("--nvidia"));
        let mut enabled = args;
        enabled.push("--nvidia");
        dir.session("plan", &enabled).unwrap().execute().unwrap();
        assert!(!root.exists());
    }
}

#[cfg(windows)]
#[test]
fn changed_helper_stops_a_supervised_replacement_before_spawn() {
    let dir = Folder::new("helper-restart");
    let package = dir.0.join("helper.dll");
    fs::write(&package, b"verified").unwrap();
    let (name, log) = play_log(&dir.0).unwrap();
    let mut checks = 0;
    let err = play(
        |args| {
            if args.is_some() {
                fs::write(&package, b"replaced").unwrap();
            }
            let mut cmd = Command::new(env::current_exe().unwrap());
            cmd.args(["--exact", "tests::restart_child", "--nocapture"])
                .env("TEST_RESTART_ACTION", if args.is_some() { "ok" } else { "again" });
            cmd
        },
        Some((name.clone(), log)),
        || {
            checks += 1;
            if fs::read(&package)? != b"verified" {
                return Err(io::Error::other("changed helper"));
            }
            Ok(())
        },
        || {},
    ).unwrap_err();
    assert_eq!(checks, 2);
    assert_eq!(err.to_string(), "changed helper");
    let contents = fs::read_to_string(dir.0.join(name)).unwrap();
    assert!(contents.contains("test game again"));
    assert!(!contents.contains("test game ok"));
}

// Inert files, as in the desktop Mods tests. No adapter runs in these tests.
fn vise_fixture(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    let mut adapter = b"MZ...vise_core_bootstrap\0".to_vec();
    adapter.extend("VISE_XINPUT_NO_BOOTSTRAP\0".encode_utf16().flat_map(u16::to_le_bytes));
    fs::write(dir.join(installed::PROXY), adapter).unwrap();
    fs::write(dir.join("vise_core.dll"), b"fixture").unwrap();
}

#[test]
fn vise_requires_one_active_installation_and_explicit_standalone_consent() {
    let dir = Folder::new("vise");
    let install = dir.0.join("selected folder");
    let path = install.to_str().unwrap();
    let args = ["--vise-dir", path];
    assert!(dir.session("play", &args).is_err());
    vise_fixture(&install);
    let adapter = install.join(installed::PROXY);
    let parked = install.join(installed::PROXY_OFF);
    assert!(dir.session("prepare", &args).is_err());
    for invalid in [
        &["--vise-dir"][..], &["--vise-dir", "."], &["--vise-dir", path, "--vise-dir", path],
        &["--hosted", "--vise-dir", path], &["--vise-dir", path, "--desktop-stop", "0123456789abcdef0123456789abcdef"],
    ] {
        assert!(dir.session("play", invalid).is_err());
    }
    for action in ["plan", "play"] {
        fs::rename(&adapter, &parked).unwrap();
        assert!(dir.session(action, &args).is_err());
        fs::copy(&parked, &adapter).unwrap();
        assert!(dir.session(action, &args).is_err());
        fs::remove_file(&parked).unwrap();
        let manifest = install.join(".vise-manage-manifest.json");
        fs::write(&manifest, br#"{"schema":"vise.manage-manifest.v1","files":[{"path":"xinput1_4.dll","sha256":"wrong"}]}"#).unwrap();
        assert!(dir.session(action, &args).is_err());
        fs::remove_file(manifest).unwrap();
        fs::remove_file(install.join("vise_core.dll")).unwrap();
        assert!(dir.session(action, &args).is_err());
        vise_fixture(&install);
    }
    fs::write(&adapter, b"unrecognized").unwrap();
    assert!(dir.session("play", &args).is_err());
    assert_eq!(fs::read(&adapter).unwrap(), b"unrecognized");
}

#[test]
fn vise_selection_is_independent_and_stays_out_of_preparation_and_validation() {
    const CHILD: &str = "VODKA_TEST_VISE";
    if env::var_os(CHILD).is_none() {
        for mode in ["both", "no-mods", "no-vise", "exclusive"] {
            let result = Command::new(env::current_exe().unwrap())
                .args(["--exact", "tests::vise_selection_is_independent_and_stays_out_of_preparation_and_validation"])
                .env(CHILD, mode)
                .env("VODKA_NATIVE_VISE", "stale")
                .env("VODKA_NATIVE_VISE_DIR", "stale")
                .env("LARP_NO_MODS", if mode == "no-mods" { "1" } else { "0" })
                .env("LARP_MODS_DIR_ONLY", if mode == "exclusive" { "1" } else { "0" })
                .env("VISE_XINPUT_NO_BOOTSTRAP", if mode == "no-vise" { "1" } else { "0" })
                .output().unwrap();
            let report = String::from_utf8_lossy(&result.stdout);
            assert!(result.status.success() && report.contains("1 passed"), "{mode}: {report}");
        }
        return;
    }
    let mode = env::var(CHILD).unwrap();
    let dir = Folder::new("vise-selection");
    let install = dir.0.join("selected");
    vise_fixture(&install);
    let path = install.to_str().unwrap();
    let extra = dir.0.to_str().unwrap();
    let read = |cmd: &Command, name: &str| cmd.get_envs()
        .find(|(k, _)| k.eq_ignore_ascii_case(OsStr::new(name))).and_then(|(_, v)| v.map(OsStr::to_owned));
    let isolated = |cmd: Command| {
        for key in ["VODKA_NATIVE_VISE", "VODKA_NATIVE_VISE_DIR"] {
            assert!(cmd.get_envs().any(|(name, value)| name == key && value.is_none()));
        }
    };
    isolated(dir.session("play", &[]).unwrap().runtime(&dir.0, false));
    isolated(dir.session("prepare", &[]).unwrap().runtime(&dir.0, false));
    let both = ["--mods", "--mods-dir", extra, "--vise-dir", path];
    if mode == "exclusive" {
        assert!(dir.session("play", &both).is_err());
        let cmd = dir.session("play", &both[..3]).unwrap().runtime(&dir.0, false);
        assert_eq!(read(&cmd, "LARP_MODS_DIR_ONLY"), Some("1".into()));
        return;
    }
    if mode == "no-vise" {
        assert!(dir.session("play", &both).is_err());
        return;
    }
    let script = install.join("scripts").join("test.luau.off");
    fs::create_dir(script.parent().unwrap()).unwrap();
    fs::write(&script, b"disabled").unwrap();
    for args in [&both[..], &both[3..]] {
        let session = dir.session("play", args).unwrap();
        isolated(session.runtime(&dir.0, true));
        isolated(session.tool("flint-shadermaker.exe"));
        for cmd in [session.runtime(&dir.0, false), session.configured(&dir.0, false)] {
            assert_eq!(read(&cmd, "VODKA_NATIVE_VISE_DIR"), Some(install.clone().into_os_string()));
            assert_eq!(read(&cmd, "VODKA_NATIVE_VISE"), Some(installed::native_vise_identity(&install).unwrap().into()));
            let ordinary = mode != "no-mods" && args == both;
            assert_eq!(read(&cmd, "LARP_NO_MODS"), (!ordinary).then(|| "1".into()));
            assert_eq!(read(&cmd, "VODKA_NATIVE_INSTALL_DIR"), ordinary.then(|| session.root.clone().into_os_string()));
            assert_eq!(read(&cmd, "LARP_MODS_DIR"), ordinary.then(|| extra.into()));
        }
    }
    for file in [PROGRAM, "shaders.rpf"].into_iter().chain(TOOLS) {
        fs::write(dir.0.join(file), b"fixture").unwrap();
    }
    let plan = dir.session("plan", &both).unwrap();
    let root = plan.root.clone();
    plan.execute().unwrap();
    assert!(!root.exists());
    assert_eq!(fs::read(script).unwrap(), b"disabled");
}

#[cfg(windows)]
#[test]
fn vise_is_rechecked_before_a_supervised_replacement() {
    let dir = Folder::new("vise-restart");
    let installation = dir.0.join("selected");
    vise_fixture(&installation);
    let args = ["--vise-dir", installation.to_str().unwrap()];
    if enabled("VISE_XINPUT_NO_BOOTSTRAP") {
        assert!(dir.session("play", &args).is_err());
        return;
    }
    let session = dir.session("play", &args).unwrap();
    let (name, log) = play_log(&dir.0).unwrap();
    let err = play(
        |args| {
            if args.is_some() {
                fs::write(installation.join("vise_core.dll"), b"changed").unwrap();
            }
            let mut cmd = Command::new(env::current_exe().unwrap());
            cmd.args(["--exact", "tests::restart_child", "--nocapture"])
                .env("TEST_RESTART_ACTION", if args.is_some() { "ok" } else { "again" });
            cmd
        },
        Some((name.clone(), log)),
        || session.verify_play(),
        || {},
    ).unwrap_err();
    assert!(err.to_string().contains("VISE changed"));
    let contents = fs::read_to_string(dir.0.join(name)).unwrap();
    assert!(contents.contains("test game again") && !contents.contains("test game ok"));
    let refreshed = dir.session("play", &args).unwrap();
    refreshed.verify_play().unwrap();
    fs::rename(installation.join(installed::PROXY), installation.join(installed::PROXY_DISABLED)).unwrap();
    assert!(refreshed.verify_play().is_err());
}

#[test]
fn standalone_mods_require_consent_and_validation_always_disables_them() {
    let dir = Folder::new("mods");
    assert!(dir.session("prepare", &["--mods"]).is_err());
    assert!(dir.session("play", &["--mods", "--mods"]).is_err());
    assert!(dir.session("play", &["--hosted", "--mods"]).is_err());
    for action in ["plan", "play"] {
        for flags in [&[][..], &["--mods"], &["--hosted"]] {
            let session = dir.session(action, flags).unwrap();
            for check in [false, true] {
                let cmd = session.runtime(&dir.0, check);
                let value = |key: &str| cmd.get_envs().find(|(k, _)| *k == key).and_then(|(_, v)| v);
                // Hosted play inherits the launcher's choice without overriding it.
                let disabled = env::var("LARP_NO_MODS").is_ok_and(|v| v.trim() == "1");
                let off = check || flags.is_empty() || (!session.hosted && disabled);
                assert_eq!(value("LARP_NO_MODS"), off.then_some(OsStr::new("1")));
                let install = session.bin.parent().filter(|_| session.hosted);
                let mod_root = install.or_else(|| (!off).then_some(session.root.as_path()));
                assert_eq!(value("VODKA_NATIVE_INSTALL_DIR"), mod_root.map(Path::as_os_str));
                let ini = install.unwrap_or(&session.root).join("ultrawide");
                assert_eq!(value("VODKA_NATIVE_ULTRAWIDE_DIR"), Some(ini.as_os_str()));
            }
        }
    }
}

#[test]
fn inherited_mod_settings_are_isolated_except_for_an_explicit_stop() {
    const CHILD: &str = "NATIVE_TEST_MOD_ENV";
    if env::var_os(CHILD).is_none() {
        let result = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::inherited_mod_settings_are_isolated_except_for_an_explicit_stop"])
            .env(CHILD, "1")
            .env("LARP_NO_MODS", "1")
            .env("LARP_MODS_DIR", "other")
            .env("LARP_MODS_DIR_ONLY", "1")
            .env("LARP_ULTRAWIDE", "1")
            .env("VODKA_NATIVE_VISE", "selected-identity")
            .env("VODKA_NATIVE_VISE_DIR", "stale")
            .env("VODKA_NATIVE_INSTALL_DIR", env::temp_dir())
            .output().unwrap();
        let log = String::from_utf8_lossy(&result.stdout);
        assert!(result.status.success() && log.contains("1 passed"), "{log}");
        return;
    }
    let dir = Folder::new("mod-env");
    let standalone = dir.session("play", &["--mods"]).unwrap().runtime(&dir.0, false);
    let hosted = dir.session("play", &["--hosted"]).unwrap().runtime(&dir.0, false);
    let check = dir.session("play", &["--hosted"]).unwrap().runtime(&dir.0, true);
    let shortcut = dir.session("play", &["--desktop-stop", "0123456789abcdef0123456789abcdef",
        "--mods", "--mods-dir", dir.0.to_str().unwrap()]).unwrap().runtime(&dir.0, false);
    for (name, expected) in [("LARP_MODS_DIR", dir.0.as_os_str()), ("LARP_MODS_DIR_ONLY", OsStr::new("1")),
        ("LARP_NO_MODS", OsStr::new("1"))] {
        assert!(shortcut.get_envs().any(|(k, v)| k == name && v == Some(expected)), "{name}");
    }
    let root = shortcut.get_envs().find(|(k, _)| *k == "VODKA_NATIVE_INSTALL_DIR").unwrap().1;
    assert_eq!(root, Some(env::temp_dir().as_os_str()));
    assert!(standalone.get_envs().any(|(k, v)| k == "VODKA_NATIVE_INSTALL_DIR" && v.is_none()));
    for (cmd, enabled) in [(&hosted, true), (&shortcut, true), (&standalone, false), (&check, false)] {
        assert!(cmd.get_envs().any(|(key, value)| key == "VODKA_NATIVE_VISE_DIR" && value.is_none()));
        let actual = cmd.get_envs().find(|(k, _)| *k == "VODKA_NATIVE_VISE").unwrap().1;
        assert_eq!(actual, enabled.then_some(OsStr::new("selected-identity")));
    }
    for name in ["LARP_NO_MODS", "LARP_MODS_DIR", "LARP_MODS_DIR_ONLY", "LARP_ULTRAWIDE"] {
        assert!(!hosted.get_envs().any(|(key, _)| key == name), "{name} should be inherited");
        let expected = (name == "LARP_NO_MODS").then_some(OsStr::new("1"));
        assert!(standalone.get_envs().any(|(key, value)| key == name && value == expected), "{name}");
    }
}

#[test]
fn a_standalone_folder_requires_an_explicit_request_and_is_never_used_for_validation() {
    let dir = Folder::new("mods-dir");
    let custom = dir.0.to_str().unwrap();
    for args in [&["--mods-dir", custom][..], &["--mods", "--mods-dir", "."], &["--mods", "--mods-dir", custom, "--hosted"]] {
        assert!(dir.session("play", args).is_err());
    }
    let args = ["--mods-dir", custom, "--mods"];
    assert!(dir.session("prepare", &args).is_err());
    for action in ["play", "plan"] {
        let s = dir.session(action, &args).unwrap();
        for check in [false, true] {
            let cmd = s.runtime(&dir.0, check);
            let active = !check && !env::var("LARP_NO_MODS").is_ok_and(|v| v.trim() == "1");
            assert_eq!(cmd.get_envs().any(|(k, v)| k == "LARP_MODS_DIR" && v == Some(dir.0.as_os_str())), active);
        }
    }
}

#[test]
#[cfg(windows)]
fn a_crash_of_the_game_reaches_the_desktop_launcher() {
    use std::os::windows::process::ExitStatusExt;
    let told = |code| told_exit(&GameExit(std::process::ExitStatus::from_raw(code)));
    for code in [0x887A_0005, 0xC000_0005, 0xC000_001D, 0xC000_0409_u32] {
        assert_eq!(told(code), Some(code as i32), "{code:#x}");
    }
    for code in [1, 23, 0x8000_0003] {
        assert_eq!(told(code), None, "{code:#x}");
    }
}
