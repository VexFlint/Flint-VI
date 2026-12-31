// VODKA Continued, 2026-12-28. Keep the standalone VISE choice separate from ordinary mod folders.
// VODKA Continued, 2026-12-28. Adapt Sinkleberg's Native mod support from #446 (2b9d225b).
//! Native mods: every `.dll` and `.asi` in the `mods` folder beside
//! the installation or program (after the configured folder) is loaded before the title
//! starts. Ported from LarpCity's `apps/larp/src/mods.rs` (the `mods\`
//! loader; its MFG Unlocker, `winmm.dll` and host-name parts are not part of
//! this port). `LARP_NO_MODS=1` turns it off.
//!
//! The `.asi` files beside a plugin host ([`ASI_HOSTS`], ViceHook) are left
//! to that host, which loads them itself once it has loaded; if it fails to
//! load, they are loaded here as without it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Set by the launcher's Play online button, the only start that loads FasterMP.
const PLAY_ONLINE: &str = "VODKA_PLAY_ONLINE";

/// Plugin hosts that load the `.asi` files beside them themselves.
const ASI_HOSTS: &[&str] = &["vicehook.dll"];

/// What happened to one mod file in [`load_folders`].
#[derive(Debug, PartialEq, Eq)]
enum ModEvent {
    /// Loaded.
    Loaded(PathBuf),
    /// `LoadLibraryW` failed with this Windows error.
    Failed(PathBuf, u32),
    /// An `.asi` beside a plugin host that loaded: the host loads it. Loaded
    /// here as well, it would run twice, or fail with error 126 when it sorts
    /// before the host DLL it imports.
    LeftToHost { asi: PathBuf, host: PathBuf },
}

#[cfg(windows)]
fn load_library(path: &Path) -> Result<(), u32> {
    use std::os::windows::ffi::OsStrExt;
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
        fn LoadLibraryExW(name: *const u16, file: *mut std::ffi::c_void, flags: u32) -> *mut std::ffi::c_void;
        fn GetLastError() -> u32;
    }
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if path.is_absolute() {
        for ch in &mut wide {
            if *ch == b'/' as u16 {
                *ch = b'\\' as u16;
            }
        }
    }
    wide.push(0);
    // SAFETY: a NUL-terminated UTF-16 path; altered search path resolves sibling DLLs (such as vise_core.dll) beside an absolute module path.
    let handle = unsafe {
        if path.is_absolute() {
            LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH)
        } else {
            LoadLibraryW(wide.as_ptr())
        }
    };
    if handle.is_null() {
        // SAFETY: plain query of this thread's last error.
        Err(unsafe { GetLastError() })
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn load_library(_path: &Path) -> Result<(), u32> {
    Err(0)
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn file_stem(path: &Path) -> String {
    path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Loads the mods of `folders` (each one's `.dll` and `.asi` files, the
/// folders in search order) with `load`, by file name within a folder, a file
/// name already seen in an earlier folder skipped, and tells `event` what
/// happened to each. In a folder with a plugin host, the `.asi` files wait
/// for the host's result: left to the host once it has loaded, else loaded
/// after it, as without a host.
fn load_folders(folders: Vec<Vec<PathBuf>>, mut load: impl FnMut(&Path) -> Result<(), u32>, mut event: impl FnMut(ModEvent)) {
    let lower = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase());
    let mut seen: HashSet<String> = HashSet::new();
    let mut load_one = |path: PathBuf, event: &mut dyn FnMut(ModEvent)| -> bool {
        match load(&path) {
            Ok(()) => {
                event(ModEvent::Loaded(path));
                true
            }
            Err(code) => {
                event(ModEvent::Failed(path, code));
                false
            }
        }
    };
    for mut files in folders {
        files.sort();
        let host = files
            .iter()
            .find(|p| lower(p).is_some_and(|n| ASI_HOSTS.contains(&n.as_str()) && !seen.contains(&n)))
            .cloned();
        let mut waiting: Vec<PathBuf> = Vec::new();
        let mut host_loaded = false;
        for path in files {
            let Some(name) = lower(&path) else { continue };
            if !seen.insert(name) {
                continue;
            }
            if host.is_some() && has_ext(&path, "asi") {
                waiting.push(path);
            } else if host.as_ref() == Some(&path) {
                host_loaded = load_one(path, &mut event);
            } else {
                load_one(path, &mut event);
            }
        }
        for asi in waiting {
            match &host {
                Some(host) if host_loaded => event(ModEvent::LeftToHost { asi, host: host.clone() }),
                _ => {
                    load_one(asi, &mut event);
                }
            }
        }
    }
}

fn enabled(key: &str) -> bool {
    std::env::var(key).is_ok_and(|v| v.trim() == "1")
}

fn folder(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn beside_program(name: &str) -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join(name))
}

/// FasterMP. Its helper gives up if the title is not there five minutes after it
/// was loaded, and the first start prepares shaders for longer.
fn waits_for_the_title(path: &Path) -> bool {
    path.file_name().is_some_and(|name| ["sixm.dll", "sixm_host.dll"].iter().any(|own| name.eq_ignore_ascii_case(own)))
}

static LATE: std::sync::Mutex<Vec<Vec<PathBuf>>> = std::sync::Mutex::new(Vec::new());

/// Loads what [`load_mods`] left for the moment the title begins.
pub fn load_late_mods() {
    let folders = std::mem::take(&mut *LATE.lock().unwrap_or_else(|e| e.into_inner()));
    load_folders(folders, load_library, report);
}

fn report(event: ModEvent) {
    match event {
        ModEvent::Loaded(dll) => {
            let name = file_stem(&dll);
            tracing::info!(mod_name = %name, path = %dll.display(), "mod loaded");
            eprintln!("Mod {name} loaded ({}).", dll.display());
        }
        ModEvent::Failed(dll, code) => {
            let name = file_stem(&dll);
            tracing::warn!(mod_name = %name, path = %dll.display(), error = code, "mod failed to load");
            eprintln!("Mod {name} did not load (Windows error {code}): running without it.");
        }
        ModEvent::LeftToHost { asi, host } => {
            let name = file_stem(&asi);
            let host_file = host.file_name().unwrap_or_default().to_string_lossy();
            tracing::info!(mod_name = %name, path = %asi.display(), host = %host.display(), "mod left to its plugin host");
            eprintln!("Mod {name}: left to {host_file}, which loads the .asi files beside it.");
        }
    }
}

// Reuse the same streaming Windows SHA-256 helper as Neural Rendering.
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../../../../crates/larp-gpu/src/dlss/nr/runtime/digest.rs"]
mod digest;

#[cfg(windows)]
fn load_vise(root: &Path, identity: &str) -> Option<ModEvent> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    // Refuse conflicts and swapped files on every startup. Keep both files
    // open without write or delete sharing while Windows loads the adapter.
    let module = root.join("xinput1_4.dll");
    let open = |path: &Path| {
        let file = OpenOptions::new().read(true).share_mode(1)
            .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
            .open(path).ok()?;
        let meta = file.metadata().ok()?;
        (meta.is_file() && meta.file_attributes() & 0x400 == 0).then_some(file)
    };
    let proxy = open(&module)?;
    let core = open(&root.join("vise_core.dll"))?;
    let (proxy_hash, core_hash) = identity.split_once(':')?;
    let absent = |name: &str| matches!(root.join(name).symlink_metadata(), Err(err) if err.kind() == std::io::ErrorKind::NotFound);
    if proxy.metadata().ok()?.len() > 16 * 1024 * 1024
        || digest::sha256(&proxy)? != proxy_hash
        || digest::sha256(&core)? != core_hash
        || !absent("xinput1_4.dll.off")
        || !absent("xinput1_4.dll.disabled")
    {
        return None;
    }
    Some(match load_library(&module) {
        Ok(()) => ModEvent::Loaded(module),
        Err(code) => ModEvent::Failed(module, code),
    })
}

// Desktop play uses the same installation for both. Selecting VISE on the command
// line must never opt in to DLLs from another installation's mods folder.
fn mod_roots(install: Option<PathBuf>, selected: Option<PathBuf>, exclusive: bool) -> (Option<PathBuf>, Option<PathBuf>) {
    if exclusive {
        return (None, None);
    }
    let default = install.as_ref().map(|dir| dir.join("mods")).or_else(|| beside_program("mods"));
    let vise = selected.or(install).filter(|dir| dir.is_absolute());
    (default, vise)
}

/// A nonempty exclusive override also excludes the installation's VISE adapter.
pub fn load_mods() {
    let custom = folder("LARP_MODS_DIR");
    let only = custom.is_some() && enabled("LARP_MODS_DIR_ONLY");
    let (default, vise_dir) = mod_roots(folder("VODKA_NATIVE_INSTALL_DIR"), folder("VODKA_NATIVE_VISE_DIR"), only);
    // Normal's Native mods switch is independent of the VISE loader.
    let dirs = if enabled("LARP_NO_MODS") {
        tracing::info!("native mods: off (LARP_NO_MODS=1)");
        [None, None]
    } else {
        [custom, default]
    };
    let mut seen = HashSet::new();
    let vise = vise_dir.zip(std::env::var("VODKA_NATIVE_VISE").ok())
        .filter(|(_, identity)| !identity.is_empty() && !enabled("VISE_XINPUT_NO_BOOTSTRAP"));
    let folders: Vec<Vec<PathBuf>> = dirs.into_iter().flatten()
        .filter(|dir| {
            let Ok(canon) = dir.canonicalize() else { return false };
            seen.insert(canon.to_string_lossy().to_lowercase())
        })
        .filter_map(|dir| std::fs::read_dir(&dir).ok())
        .map(|entries| {
            entries.flatten()
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
                .map(|e| e.path())
                .filter(|p| has_ext(p, "dll") || has_ext(p, "asi"))
                .filter(|p| vise.is_none() || !p.file_name().is_some_and(|name|
                    name.eq_ignore_ascii_case("xinput1_4.dll") || name.eq_ignore_ascii_case("vise_core.dll")))
                .collect()
        })
        .collect();
    // Reserve the verified names before ordinary mods can shadow either file.
    #[cfg(windows)]
    if let Some((root, identity)) = vise {
        match load_vise(&root, &identity) {
            Some(event) => report(event),
            None => {
                tracing::warn!("VISE adapter or core changed since launch");
                eprintln!("VISE files changed or are unavailable. Check the Mods page and restart.");
            }
        }
    }
    let (late, now) = split_late(folders);
    if enabled(PLAY_ONLINE) {
        *LATE.lock().unwrap_or_else(|e| e.into_inner()) = late;
    }
    load_folders(now, load_library, report);
}

/// (Those that wait for the title, the others.) Each keeps the order of the folders.
fn split_late(folders: Vec<Vec<PathBuf>>) -> (Vec<Vec<PathBuf>>, Vec<Vec<PathBuf>>) {
    folders.into_iter().map(|files| files.into_iter().partition(|path| waits_for_the_title(path))).unzip()
}

#[cfg(test)]
mod tests {
    use super::{ModEvent, load_folders, split_late};
    use std::path::PathBuf;

    #[test]
    fn only_fastermp_waits_until_the_title_begins() {
        let paths = |names: &[&str]| -> Vec<PathBuf> { names.iter().map(PathBuf::from).collect() };
        let (late, now) = split_late(vec![paths(&["a/Sixm.dll", "a/menu.asi"]), paths(&["b/sixm_host.dll", "b/sixm.dll.txt", "b/x.dll"])]);
        assert_eq!(late, [paths(&["a/Sixm.dll"]), paths(&["b/sixm_host.dll"])]);
        assert_eq!(now, [paths(&["a/menu.asi"]), paths(&["b/sixm.dll.txt", "b/x.dll"])]);
    }

    #[test]
    fn vise_and_standard_folders_are_independent() {
        let base = std::env::temp_dir();
        let install = base.join("installation");
        let standalone = base.join("standalone");
        let desktop = super::mod_roots(Some(install.clone()), None, false);
        assert_eq!(desktop, (Some(install.join("mods")), Some(install.clone())));
        let both = super::mod_roots(Some(standalone.clone()), Some(install.clone()), false);
        assert_eq!(both, (Some(standalone.join("mods")), Some(install.clone())));
        assert_eq!(super::mod_roots(None, Some(install.clone()), false).1, Some(install.clone()));
        assert_eq!(super::mod_roots(Some(standalone.clone()), Some(install), true), (None, None));
        assert_eq!(super::mod_roots(Some(standalone), Some("relative".into()), false).1, None);
    }

    #[cfg(all(windows, target_pointer_width = "64"))]
    #[test]
    fn win64_mod_loading() {
        use std::{env, fs, process::Command};
        const CHILD: &str = "mod-fixture.exe";
        let exe = env::current_exe().unwrap();
        if exe.ends_with(CHILD) {
            super::load_mods();
            super::load_late_mods();
            // With one test thread, libtest leaves the test name on the current line.
            println!();
            // DllMain sets each module's name to its actual loaded path.
            for file in ["first.dll", "ViceHook.dll", "plugin.asi", "installed.dll", "local.dll", "xinput1_4.dll", "sixm.dll"] {
                if let Some(path) = env::var_os(file) {
                    let path = PathBuf::from(path);
                    let dir = path.parent().unwrap().file_name().unwrap();
                    println!("attached {file} in {}", dir.to_string_lossy());
                }
            }
            return;
        }

        // A private copy gives each child a real executable-side mods folder.
        // No environment mutation or loaded libraries survive the child.
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = env::temp_dir().join(format!("native-mods-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let _cleanup = Temp(dir.clone());
        for name in ["custom", "install/mods", "generation/mods"] {
            fs::create_dir_all(dir.join(name)).unwrap();
        }
        let child = dir.join("generation").join(CHILD);
        fs::copy(exe, &child).unwrap();
        let dll = dir.join("fixture.dll");
        let source = dir.join("fixture.rs");
        fs::write(&source, r#"
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetModuleFileNameW(module: usize, path: *mut u16, size: u32) -> u32;
                fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
            }
            #[unsafe(no_mangle)]
            unsafe extern "system" fn DllMain(module: usize, reason: u32, _: usize) -> i32 {
                if reason == 1 {
                    let mut path = [0u16; 1024];
                    let len = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), 1024) } as usize;
                    if len == 0 || len >= path.len() { return 0; }
                    let name = path[..len].iter().rposition(|&c| c == 92).map_or(0, |i| i + 1);
                    return unsafe { SetEnvironmentVariableW(path[name..].as_ptr(), path.as_ptr()) };
                }
                1
            }
        "#).unwrap();
        let built = Command::new("rustc").args(["--edition=2024", "--crate-type", "cdylib", "-Dwarnings"])
            .arg(source).arg("-o").arg(&dll).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        for file in ["custom/first.dll", "custom/ViceHook.dll", "custom/plugin.asi", "install/mods/FIRST.DLL",
            "install/mods/installed.dll", "install/mods/sixm.dll", "install/xinput1_4.dll", "generation/mods/local.dll"] {
            fs::copy(&dll, dir.join(file)).unwrap();
        }
        let hash = super::digest::sha256(fs::File::open(&dll).unwrap()).unwrap();
        let identity = format!("{hash}:{hash}");
        fs::copy(&dll, dir.join("install/vise_core.dll")).unwrap();
        let standalone = Command::new(&child)
            .args(["--exact", "mods::tests::win64_mod_loading", "--nocapture"])
            .env_remove("LARP_MODS_DIR").env_remove("LARP_MODS_DIR_ONLY").env_remove("LARP_NO_MODS")
            .env_remove("VODKA_NATIVE_INSTALL_DIR").env_remove("VODKA_NATIVE_VISE")
            .env_remove("VODKA_NATIVE_VISE_DIR")
            .output().unwrap();
        let log = String::from_utf8_lossy(&standalone.stdout);
        assert!(standalone.status.success() && log.contains("attached local.dll in mods") && !log.contains("attached installed.dll"), "{log}");
        let launch = |only: bool, off: bool, custom: bool, vise: bool, suppress: bool| {
            let result = Command::new(&child)
                .args(["--exact", "mods::tests::win64_mod_loading", "--nocapture"])
                .env("LARP_MODS_DIR", if custom { dir.join("custom") } else { PathBuf::new() })
                .env("LARP_MODS_DIR_ONLY", if only { "1" } else { "0" })
                .env("LARP_NO_MODS", if off { "1" } else { "0" })
                .env("VODKA_NATIVE_INSTALL_DIR", dir.join("install"))
                .env_remove("VODKA_NATIVE_VISE_DIR")
                .env("VODKA_NATIVE_VISE", if vise { identity.as_str() } else { "" })
                .env("VISE_XINPUT_NO_BOOTSTRAP", if suppress { "1" } else { "0" })
                .output().unwrap();
            let log = String::from_utf8_lossy(&result.stderr);
            let out = String::from_utf8_lossy(&result.stdout);
            assert!(result.status.success() && out.contains("1 passed"), "{out} {log}");
            (out.lines().filter(|l| l.starts_with("attached ")).collect::<Vec<_>>().join("\n"), log.into_owned())
        };
        let run = |only, off, custom| launch(only, off, custom, true, false);
        // FasterMP is there in every run here. Only Play online loads it.
        let online = Command::new(&child)
            .args(["--exact", "mods::tests::win64_mod_loading", "--nocapture"])
            .env_remove("LARP_MODS_DIR").env_remove("LARP_MODS_DIR_ONLY").env_remove("LARP_NO_MODS").env_remove("VODKA_NATIVE_VISE")
            .env("VODKA_NATIVE_INSTALL_DIR", dir.join("install"))
            .env(super::PLAY_ONLINE, "1")
            .output().unwrap();
        let log = String::from_utf8_lossy(&online.stdout);
        assert!(online.status.success() && log.contains("attached sixm.dll in mods"), "{log}");
        let (loaded, log) = run(false, false, true);
        assert!(log.contains("Mod first loaded (") && log.contains("Mod plugin: left to ViceHook.dll") && !log.contains(r"\\?\"), "{log}");
        let hosted = "attached first.dll in custom\nattached ViceHook.dll in custom";
        let defaults = "attached installed.dll in mods\nattached xinput1_4.dll in install";
        assert_eq!(loaded, format!("{hosted}\n{defaults}"));
        assert_eq!(run(true, false, true).0, hosted);
        assert_eq!(run(false, true, true).0, "attached xinput1_4.dll in install");
        for (vise, suppress) in [(false, false), (true, true)] {
            assert_eq!(launch(false, true, true, vise, suppress).0, "");
            assert_eq!(launch(false, false, true, vise, suppress).0, format!("{hosted}
attached installed.dll in mods"));
        }
        assert_eq!(run(true, false, false).0, format!("attached first.dll in mods\n{defaults}"));
        let adapter = dir.join("install/xinput1_4.dll");
        fs::write(dir.join("install/mods/xinput1_4.dll"), b"invalid DLL").unwrap();
        assert_eq!(run(false, false, true).0, format!("{hosted}\n{defaults}"));
        for conflict in ["install/xinput1_4.dll.off", "install/xinput1_4.dll.disabled"] {
            fs::write(dir.join(conflict), []).unwrap();
            assert_eq!(run(false, true, false).0, "");
            fs::remove_file(dir.join(conflict)).unwrap();
        }
        for path in [adapter, dir.join("install/vise_core.dll")] {
            fs::remove_file(&path).unwrap();
            assert_eq!(run(false, true, false).0, "");
            // The binary is still loadable with a trailing byte, but its identity changed.
            let mut changed = fs::read(&dll).unwrap();
            changed.push(1);
            fs::write(&path, changed).unwrap();
            assert_eq!(run(false, true, false).0, "");
            fs::copy(&dll, path).unwrap();
        }
        assert_eq!(run(false, true, false).0, "attached xinput1_4.dll in install");
        fs::write(dir.join("custom/ViceHook.dll"), b"invalid DLL").unwrap();
        let (loaded, log) = run(true, false, true);
        assert!(log.contains("Mod ViceHook did not load (Windows error") && log.contains("Mod plugin loaded ("), "{log}");
        assert_eq!(loaded, "attached first.dll in custom\nattached plugin.asi in custom");
    }

    fn run(folders: Vec<Vec<&str>>, fail: &[&str]) -> Vec<ModEvent> {
        let folders = folders.into_iter().map(|f| f.into_iter().map(PathBuf::from).collect()).collect();
        let mut events = Vec::new();
        load_folders(
            folders,
            |p| if fail.iter().any(|f| p.ends_with(f)) { Err(126) } else { Ok(()) },
            |e| events.push(e),
        );
        events
    }

    #[test]
    fn name_matching_folds_only_ascii_like_the_mods_page() {
        let events = run(vec![vec!["a/Écho.dll"], vec!["b/écho.dll", "b/ÉCHO.dll"]], &[]);
        assert_eq!(events, [ModEvent::Loaded("a/Écho.dll".into()), ModEvent::Loaded("b/écho.dll".into())]);
    }

    #[test]
    fn loads_dlls_and_asis_and_skips_duplicate_names() {
        let events = run(vec![vec!["a/menu.dll", "a/trainer.asi"], vec!["b/MENU.dll", "b/other.dll"]], &[]);
        assert_eq!(
            events,
            vec![
                ModEvent::Loaded("a/menu.dll".into()),
                ModEvent::Loaded("a/trainer.asi".into()),
                ModEvent::Loaded("b/other.dll".into()),
            ]
        );
    }

    #[test]
    fn asis_beside_vicehook_are_left_to_it_unless_it_fails() {
        let events = run(vec![vec!["m/x.asi", "m/ViceHook.dll"]], &[]);
        assert_eq!(
            events,
            vec![
                ModEvent::Loaded("m/ViceHook.dll".into()),
                ModEvent::LeftToHost { asi: "m/x.asi".into(), host: "m/ViceHook.dll".into() },
            ]
        );
        let events = run(vec![vec!["m/x.asi", "m/ViceHook.dll"]], &["ViceHook.dll"]);
        assert_eq!(
            events,
            vec![ModEvent::Failed("m/ViceHook.dll".into(), 126), ModEvent::Loaded("m/x.asi".into())]
        );
    }
}
