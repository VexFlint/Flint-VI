// VODKA Continued, 2026-12-29. Include Native's requested texture cache in VRAM history.
// VODKA Continued, 2026-12-29. Share skuzadev's Normal VRAM observations (15449c1f) with Native.
//! Only a completed window crosses to the writer. Each renderer builds its own
//! copy of the summary module, with its own bounded channel and session.
#[path = "../../../../../../crates/larp-gpu/src/vram/record.rs"]
mod record;
#[path = "../../../../../../crates/larp-gpu/src/cardmem/summary.rs"]
mod summary;

use super::super::{files, frames, int8};
use record::{Settings, VramObserved};
use std::sync::{Mutex, OnceLock};
use summary::Window;

static DEVICE: OnceLock<(String, String)> = OnceLock::new();

// Match the full driver string in the launcher's Windows adapter list.
fn driver_version(vendor: u32, driver: u64) -> Option<String> {
    if driver == 0 || driver > i64::MAX as u64 {
        return None;
    }
    let [a, b, c, d] = [48, 32, 16, 0].map(|shift| (driver >> shift) & 0xffff);
    let mut version = format!("{a}.{b}.{c}.{d}");
    if vendor == super::driver_profile::NVIDIA && a != 0 && c % 10 != 0 && d <= 9999 {
        let digits = (c % 10) * 10000 + d;
        version.push_str(&format!(" (NVIDIA {}.{:02})", digits / 100, digits % 100));
    }
    Some(version)
}

pub(super) fn adapter(name: String, vendor: u32, driver: u64) {
    if !name.trim().is_empty() && let Some(version) = driver_version(vendor, driver) {
        let _ = DEVICE.set((name, version));
    }
}

fn settings(
    (w, h): (u32, u32),
    values: &std::collections::BTreeMap<&str, String>,
    cap: u64,
    env: impl Fn(&str) -> Option<String>,
) -> Option<Settings> {
    let small = env("LARP_CONSOLE").is_some_and(|v| v.trim().eq_ignore_ascii_case("series-s"));
    let console = if small { "series-s" } else { "series-x" };
    let mut s = Settings::from_choices(console, &format!("{w}x{h}"), |key| {
        values.get(key).cloned().unwrap_or_else(|| "default".into())
    });
    s.rr_preset = match values.get("ray_reconstruction_preset").map(String::as_str) {
        Some("nvidia") => "default",
        Some(preset @ ("D" | "E" | "F")) => preset,
        _ => "auto",
    }.into();
    s.dlss_preset = match env("LARP_DLSS_PRESET").unwrap_or_default().trim().to_ascii_uppercase().as_str() {
        "J" | "10" => "J",
        "K" | "11" => "K",
        "L" | "12" => "L",
        "M" | "13" => "M",
        _ => "default",
    }.into();
    s.dlss_int8 = env("LARP_DLSS_INT8").map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| matches!(int8::dlss_int8_modes(v), Ok(Some(_)))).unwrap_or_else(|| "off".into());
    s.stream_budget = env("LARP_STREAM_BUDGET_MB").and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&mb| mb <= u64::MAX >> 20).unwrap_or_default();
    s.card_budget = if cap == u64::MAX { 0 } else { cap >> 20 };
    // History reserves zero for Auto. A raw override disabling retention has no matching profile.
    s.kept_mips_mb = match files::kept_cap(env) {
        Some(0) => return None,
        Some(bytes) => bytes >> 20,
        None => 0,
    };
    Some(s)
}

fn observe(window: &mut Window, revision: u64, frame: u64, [used, room, system]: [u64; 3]) -> Option<Window> {
    if revision != window.revision {
        *window = Window::EMPTY;
        window.revision = revision;
    }
    if frame == 0 || room == 0 || system == 0 {
        return None;
    }
    let pressure = u32::from(super::low_memory(used, room)) + u32::from(used >= room);
    window.observe(used, system, room, || room.saturating_sub(super::SHORT), pressure);
    frame.is_multiple_of(900).then(|| std::mem::take(window))
}

pub(super) fn frame(revision: u64, sample: [u64; 3]) {
    static WINDOW: Mutex<Window> = Mutex::new(Window::EMPTY);
    let Some((gpu, driver)) = DEVICE.get() else { return };
    if !frames::world_drawn() {
        return;
    }
    let Ok(mut pending) = WINDOW.try_lock() else { return };
    let Some(done) = observe(&mut pending, revision, frames::now(), sample) else { return };
    drop(pending);
    done.publish_with(|session, window| {
        // Read the cap before checking the revision under the settings lock.
        // A queued window cannot outlive the settings that produced its samples.
        let cap = super::pretended(u64::MAX);
        let Some((path, output, values)) = crate::settings::vram_choices(window.revision) else { return };
        let Some(settings) = settings(output, &values, cap, |k| std::env::var(k).ok()) else { return };
        if let Some(record) = session.record(window, settings, gpu, driver, true) {
            let _ = summary::save(&path, &record);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_full_selected_driver_matches_the_launcher() {
        let umd = (32 << 48) | (15 << 16) | 7205;
        assert_eq!(driver_version(0x10de, umd).as_deref(), Some("32.0.15.7205 (NVIDIA 572.05)"));
        assert_eq!(driver_version(0x1002, umd).as_deref(), Some("32.0.15.7205"));
        assert_eq!(driver_version(0x10de, 42).as_deref(), Some("0.0.0.42"));
        assert_eq!(driver_version(0x10de, 0), None);
    }

    #[test]
    fn texture_cache_history_uses_the_runtime_cap_and_native_override() {
        for (native, launcher, bytes) in [
            (None, None, None),
            (None, Some("0"), Some(0)),
            (None, Some(" 384 "), Some(384 << 20)),
            (Some("0"), Some("384"), Some(0)),
            (Some("256"), Some("384"), Some(256 << 20)),
            (Some("bad"), Some("384"), Some(384 << 20)),
            (Some("17592186044416"), Some("384"), Some(u64::MAX)),
            (None, Some("17592186044415"), Some((u64::MAX >> 20) << 20)),
            (None, Some("17592186044416"), None),
            (None, Some("-1"), None),
            (None, Some("1.5"), None),
        ] {
            let env = |key: &str| match key {
                "LARP_KEPT_TEXTURES_MB" => native.map(str::to_owned),
                "LARP_KEPT_MIPS_MB" => launcher.map(str::to_owned),
                _ => None,
            };
            assert_eq!(files::kept_cap(env), bytes);
            let saved = settings((1920, 1080), &Default::default(), u64::MAX, env);
            let expected = (bytes != Some(0)).then(|| bytes.unwrap_or_default() >> 20);
            assert_eq!(saved.map(|s| s.kept_mips_mb), expected);
        }
    }

    #[test]
    fn launch_values_are_bounded_and_canonical() {
        let values = [("ray_reconstruction_preset", "nvidia".into()), ("upscaler", "dlss".into())].into();
        let selected = settings((2560, 1440), &values, 6144 << 20, |k| Some(match k {
            "LARP_CONSOLE" => "Series-S",
            "LARP_DLSS_PRESET" => " k ",
            "LARP_DLSS_INT8" => "auto-precision",
            "LARP_STREAM_BUDGET_MB" => "2048",
            _ => return None,
        }.into())).unwrap();
        assert_eq!(selected.console, "series-s");
        assert_eq!(selected.resolution, "2560x1440");
        assert_eq!(selected.upscaler, "dlss");
        assert_eq!(selected.rr_preset, "default");
        assert_eq!(selected.dlss_preset, "K");
        assert_eq!(selected.dlss_int8, "auto-precision");
        assert_eq!((selected.stream_budget, selected.card_budget), (2048, 6144));
        let auto = settings((1920, 1080), &Default::default(), u64::MAX, |_| Some("unknown".into())).unwrap();
        assert_eq!((auto.stream_budget, auto.card_budget), (0, 0));
        assert_eq!(auto.rr_preset, "auto");
        assert!(!serde_json::to_string(&auto).unwrap().contains("unknown"));
    }

    #[test]
    fn a_live_cap_change_starts_fresh_even_when_the_original_value_returns() {
        let mut window = Window::EMPTY;
        let mut session = summary::Session::default();
        let current = settings((1920, 1080), &Default::default(), 7200 << 20, |_| None).unwrap();
        let mut count = |done| session.record(done, current.clone(), "card", "driver", true);
        let high = [7100 << 20, 7200 << 20, 8192 << 20];
        let low = [5000 << 20, 7200 << 20, 8192 << 20];
        let old = observe(&mut window, 0, 900, high).unwrap();
        assert!(count(old).is_none());
        assert!(count(old).is_none());
        assert!(observe(&mut window, 1, 1799, [7000 << 20, 4096 << 20, 8192 << 20]).is_none());
        let fresh = observe(&mut window, 2, 1800, low).unwrap();
        assert_ne!(old.revision, fresh.revision);
        assert!(count(fresh).is_none());
        assert!(count(fresh).is_none());
        let record = count(fresh).unwrap();
        assert_eq!((record.total_samples, record.peak_used_mb, record.over_target_samples), (3, 5000, 0));
    }

    #[test]
    fn capped_world_samples_preserve_the_uncapped_budget_and_replace_only_a_file() {
        let mut session = summary::Session::default();
        let mut window = Window::EMPTY;
        let mut current = settings((1920, 1080), &Default::default(), 6000 << 20, |_| None).unwrap();
        let sample = |used: u64| [used << 20, 6000 << 20, 7200 << 20];
        assert!(observe(&mut window, 0, 0, sample(7123)).is_none());
        assert!(observe(&mut window, 0, 1, sample(3499)).is_none());
        assert!(observe(&mut window, 0, 900, [6900 << 20, 0, 0]).is_none());
        assert_eq!(window, Window::EMPTY);
        for frame in 1..2700 {
            let used = if frame == 2 { 6400 } else { 5000 };
            if let Some(done) = observe(&mut window, 0, frame, sample(used)) {
                assert!(session.record(done, current.clone(), "card", "driver", true).is_none());
            }
        }
        let last = observe(&mut window, 0, 2700, sample(5240)).unwrap();
        let report = session.record(last, current.clone(), "card", "driver", true).unwrap();
        assert_eq!((report.median_budget_mb, report.median_used_mb, report.peak_used_mb), (7200, 5000, 6400));
        assert_eq!((report.max_pressure_level, report.over_target_samples, report.total_samples), (2, 2, 2700));
        current.card_budget = 0;
        assert!(session.record(last, current, "card", "driver", true).is_none());

        let dir = std::env::temp_dir().join(format!("native-vram-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("vram-observed.json");
        std::fs::write(&path, b"old").unwrap();
        summary::save(&path, &report).unwrap();
        let read: VramObserved = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(read.native);
        assert_eq!(read.settings.card_budget, 6000);
        assert_eq!(read.windows, 3);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        summary::save(&path, &report).unwrap();
        std::fs::remove_dir(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
