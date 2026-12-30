use serde::{Deserialize, Serialize};
use std::path::Path;

#[cfg(not(windows))]
pub(crate) use crate::platform::detect;
pub(crate) use detect as for_diagnostics;

#[cfg(windows)]
pub(crate) fn detect() -> Hardware {
    let mut hw = crate::platform::detect();
    if hw.vendor_id == Some(0x1002)
        && let Some(version) = detect_amd_driver(hw.gpu.as_deref())
    {
        hw.driver = Some(version);
    }
    hw
}

// AMD driver selection adapted from iTwiixZ / vodka-rdna (GPL-3.0-or-later).
#[cfg(any(windows, test))]
type DriverVersion = ((u32, u32, u32), String);

#[cfg(any(windows, test))]
fn newest(current: Option<DriverVersion>, candidate: DriverVersion) -> DriverVersion {
    match current {
        Some(previous) if previous.0 >= candidate.0 => previous,
        _ => candidate,
    }
}

#[cfg(any(windows, test))]
fn select_amd_driver(
    gpu_name: Option<&str>,
    entries: impl IntoIterator<Item = (Option<String>, String)>,
) -> Option<String> {
    let mut matched = None;
    let mut best_any = None;
    for (desc, version) in entries {
        let mut parts = version.split('.');
        let mut next = || parts.next()?.parse::<u32>().ok();
        let (Some(major), Some(minor), Some(patch)) = (next(), next(), next()) else {
            continue;
        };
        let candidate = ((major, minor, patch), version);
        if gpu_name
            .zip(desc.as_deref())
            .is_some_and(|(gpu, name)| gpu.eq_ignore_ascii_case(name))
        {
            matched = Some(newest(matched, candidate));
        } else {
            best_any = Some(newest(best_any, candidate));
        }
    }
    matched.or(best_any).map(|(_, version)| version)
}

#[cfg(windows)]
fn detect_amd_driver(gpu_name: Option<&str>) -> Option<String> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyW, RegGetValueW,
        RegOpenKeyExW,
    };
    use windows::core::{PCWSTR, w};

    fn value(key: HKEY, subkey: PCWSTR, name: PCWSTR) -> Option<String> {
        let mut data = [0u16; 256];
        let mut size = std::mem::size_of_val(&data) as u32;
        // SAFETY: Both names are null terminated and size is the buffer capacity in bytes.
        unsafe {
            RegGetValueW(
                key,
                subkey,
                name,
                RRF_RT_REG_SZ,
                None,
                Some(data.as_mut_ptr().cast()),
                Some(&mut size),
            )
        }
        .ok()
        .ok()?;
        Some(
            String::from_utf16_lossy(&data[..size as usize / 2])
                .trim_end_matches('\0')
                .trim()
                .to_owned(),
        )
    }

    let class =
        w!(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}");
    let mut key = HKEY::default();
    // SAFETY: The class name is static and key is closed after enumeration.
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, class, None, KEY_READ, &mut key) }.is_ok() {
        let mut entries = Vec::new();
        let mut name = [0u16; 256];
        for index in 0.. {
            // SAFETY: The buffer holds a full registry key name and its terminator.
            if unsafe { RegEnumKeyW(key, index, Some(&mut name)) }.is_err() {
                break;
            }
            let subkey = PCWSTR(name.as_ptr());
            if let Some(version) = value(key, subkey, w!("RadeonSoftwareVersion")) {
                entries.push((value(key, subkey, w!("DriverDesc")), version));
            }
        }
        // SAFETY: The successful open above owns this handle.
        let _ = unsafe { RegCloseKey(key) };
        if let Some(version) = select_amd_driver(gpu_name, entries) {
            return Some(version);
        }
    }
    let version = value(
        HKEY_LOCAL_MACHINE,
        w!(r"SOFTWARE\AMD\CN"),
        w!("RadeonSoftwareVersion"),
    )?;
    select_amd_driver(None, [(None, version)])
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AdditionalAdapter {
    pub gpu: String,
    pub vram_bytes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_version: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub gpu: Option<String>,
    pub arch: String,
    pub vendor_id: Option<u32>,
    pub vram_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ram_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_height: Option<u32>,
    /// Whether programs can write straight into the card's memory; `None`: not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resizable_bar: Option<bool>,
    pub logical_cores: usize,
    pub os: String,
    pub driver: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_version: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) additional_adapters: Vec<AdditionalAdapter>,
    /// Installed memory modules from SMBIOS; empty when unavailable.
    #[serde(skip)]
    pub(crate) memory_modules: Vec<crate::memory::MemoryModule>,
}

/// The display size that Ultrawide fills when Resolution is Auto. Without a
/// requested size the game reads the display it opens on itself, accepting the
/// range of `auto_res` in larp-ultrawide's options.rs.
pub(crate) fn ultrawide_display(ultrawide: bool, display: Option<(u32, u32)>) -> Option<(u32, u32)> {
    display.filter(|(width, height)| {
        ultrawide && (640..=7680).contains(width) && (360..=4320).contains(height)
    })
}

/// `res_x` and `res_y` of the options file Ultrawide reads beside flint-vi.exe, by
/// the rules of `parse` in larp-ultrawide's options.rs. The game renders at that
/// size on any display. The file is only read: the game creates it.
pub(crate) fn ultrawide_size(larp_exe: &Path) -> Option<(u32, u32)> {
    let text = std::fs::read_to_string(larp_exe.parent()?.join("ultrawide").join("uw-options.ini")).ok()?;
    let side = |key: &str, low: f64, high: f64| {
        let value = text.lines().find_map(|line| {
            let line = line.split("//").next()?.split([';', '#']).next()?;
            let (name, value) = line.split_once('=')?;
            let value = value.trim();
            (name.trim().eq_ignore_ascii_case(key) && !value.is_empty()).then_some(value)
        })?;
        value.parse::<f64>().ok().filter(|v| (low..=high).contains(v)).map(|v| v as u32)
    };
    side("res_x", 640.0, 7680.0).zip(side("res_y", 360.0, 4320.0))
}

/// The output size of an Auto resolution, matching outputSize in controls.ts.
/// `fixed` is the size from `ultrawide_size`.
pub(crate) fn auto_output(
    console: &str,
    ultrawide: bool,
    fixed: Option<(u32, u32)>,
    display: Option<(u32, u32)>,
) -> String {
    match fixed.filter(|_| ultrawide).or_else(|| ultrawide_display(ultrawide, display)) {
        Some((width, height)) => format!("{width}x{height}"),
        None => default_resolution(console, display).into(),
    }
}

// Keep the ordering policy in sync with outputSize in controls.ts.
pub(crate) fn default_resolution(console: &str, display: Option<(u32, u32)>) -> &'static str {
    let x = console == "series-x";
    let Some((width, height)) = display else {
        return if x { "3840x2160" } else { "1920x1080" };
    };
    let cap = if x { 3840 * 2400 } else { 2560 * 1440 };
    // New presets are manual-only until their Auto budgets are verified.
    const AUTO_SIZES: [&str; 11] = [
        "3840x2400", "3840x2160", "3440x1440", "2560x1600", "2560x1440", "1920x1200",
        "1920x1080", "1680x1050", "1664x936", "1280x800", "1280x720",
    ];
    crate::settings::resolution_sizes()
        .filter(|size| AUTO_SIZES.contains(size))
        .filter_map(|text| {
            let (w, h) = text.split_once('x')?;
            let (w, h) = (w.parse::<u32>().ok()?, h.parse::<u32>().ok()?);
            let same_aspect = u64::from(w) * u64::from(height) == u64::from(h) * u64::from(width);
            (w <= width && h <= height && w * h <= cap).then_some(((same_aspect, w * h), text))
        })
        .max_by_key(|&(rank, _)| rank)
        .map_or("1280x720", |(_, size)| size)
}

#[test]
fn auto_resolution_respects_display_aspect_and_console_budget() {
    for (display, s, x) in [
        (None, "1920x1080", "3840x2160"),
        (Some((3840, 2400)), "1920x1200", "3840x2400"),
        (Some((3840, 2160)), "2560x1440", "3840x2160"),
        (Some((3440, 1440)), "2560x1440", "3440x1440"),
        (Some((2880, 1800)), "1920x1200", "2560x1600"),
        (Some((5120, 2160)), "2560x1440", "3840x2160"),
        (Some((5120, 1440)), "2560x1440", "3440x1440"),
        (Some((3840, 1600)), "2560x1440", "3440x1440"),
        (Some((3840, 1080)), "1920x1080", "1920x1080"),
        (Some((2880, 1920)), "2560x1440", "2560x1600"),
        (Some((2560, 1080)), "1920x1080", "1920x1080"),
        (Some((2160, 1440)), "1920x1200", "1920x1200"),
        (Some((1600, 1200)), "1280x800", "1280x800"),
        (Some((1600, 900)), "1280x720", "1280x720"),
        (Some((1440, 1080)), "1280x800", "1280x800"),
        (Some((1440, 900)), "1280x800", "1280x800"),
        (Some((1280, 960)), "1280x800", "1280x800"),
        (Some((1366, 768)), "1280x720", "1280x720"),
        (Some((1024, 600)), "1280x720", "1280x720"),
    ] {
        assert_eq!(default_resolution("series-s", display), s);
        assert_eq!(default_resolution("series-x", display), x);
        assert_eq!(auto_output("series-s", false, None, display), s);
        assert_eq!(auto_output("series-x", false, None, display), x);
    }
}

#[test]
fn auto_ultrawide_output_is_the_display_size() {
    for console in ["series-s", "series-x"] {
        for (w, h) in [(3840, 1600), (5120, 2160), (5120, 1440), (3440, 1440), (2560, 1080), (1920, 1080)] {
            assert_eq!(auto_output(console, true, None, Some((w, h))), format!("{w}x{h}"));
        }
        // The game leaves these to the standard choice as well.
        for display in [None, Some((7681, 2160)), Some((5120, 4321)), Some((639, 360)), Some((640, 359))] {
            assert_eq!(auto_output(console, true, None, display), default_resolution(console, display));
        }
    }
    for (display, s, x) in [
        ((3840, 1600), "2560x1440", "3440x1440"),
        ((5120, 2160), "2560x1440", "3840x2160"),
        ((2560, 1080), "1920x1080", "1920x1080"),
    ] {
        assert_eq!(auto_output("series-s", false, None, Some(display)), s);
        assert_eq!(auto_output("series-x", false, None, Some(display)), x);
    }
}

#[test]
fn a_fixed_ultrawide_size_wins_over_the_display() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("flint-vi.exe");
    let ini = dir.path().join("ultrawide").join("uw-options.ini");
    assert_eq!(ultrawide_size(&exe), None);
    assert!(!ini.exists() && !ini.parent().unwrap().exists());
    std::fs::create_dir(ini.parent().unwrap()).unwrap();
    for (text, size) in [
        ("auto_res = true\nres_x = 2176\nres_y = 1224\n", Some((2176, 1224))),
        ("RES_X=2176 // wide\n; res_y = 900\nres_y =\nres_y = 1224 # high\n", Some((2176, 1224))),
        ("res_x = 640\nres_y = 4320", Some((640, 4320))),
        ("res_x =\nres_y =\n", None),
        ("res_x = 2176\nres_y =\n", None),
        ("// res_x = 2176\nres_y = 1224\n", None),
        ("res_x = 2176\nres_y = 4321\n", None),
        ("res_x = 639\nres_y = 1224\n", None),
        ("res_x = wide\nres_y = 1224\n", None),
    ] {
        std::fs::write(&ini, text).unwrap();
        assert_eq!(ultrawide_size(&exe), size, "{text}");
        for console in ["series-s", "series-x"] {
            for display in [Some((3840, 2160)), Some((7681, 2160)), None] {
                let shown = auto_output(console, true, None, display);
                let expected = size.map_or(shown, |(w, h)| format!("{w}x{h}"));
                assert_eq!(auto_output(console, true, size, display), expected);
                assert_eq!(auto_output(console, false, size, display), default_resolution(console, display));
            }
        }
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), text);
    }
}

pub(crate) fn architecture(name: Option<&str>) -> String {
    adapter_family(name.unwrap_or_default()).into()
}

// Keep this classifier in sync with larp-gpu's overlay/advisor.rs.
fn adapter_family(adapter: &str) -> &'static str {
    let lower = adapter.trim_end_matches('\0').to_ascii_lowercase();
    // Workstation model numbers overlap multiple GeForce generations.
    if lower.contains("rtx") {
        for word in lower.split_ascii_whitespace() {
            match word {
                "blackwell" => return "blackwell",
                "ada" => return "ada",
                "quadro" => return "turing",
                _ => {}
            }
        }
    }
    if let Some((_, suffix)) = lower.split_once("rx") {
        let model = suffix.trim_start().as_bytes();
        if model.iter().take_while(|b| b.is_ascii_digit()).count() == 4 {
            return match model[0] {
                b'6' => "rdna2",
                b'7' => "rdna3",
                b'9' => "rdna4",
                _ => "unknown",
            };
        }
    }
    let name = lower.replace(' ', "");
    for (model, arch) in [
        ("titanrtx", "turing"),
        ("rtxa", "ampere"),
        ("rtx2050", "ampere"),
        ("rtx20", "turing"),
        ("gtx16", "turing"),
        ("rtx30", "ampere"),
        ("rtx40", "ada"),
        ("rtx50", "blackwell"),
        ("intel(r)arc", "arc"),
        ("intelarc", "arc"),
    ] {
        if name.contains(model) {
            return arch;
        }
    }
    "unknown"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_matching_amd_driver_wins_in_either_registry_order() {
        let mut entries = [
            (Some("RX 7900 XT".into()), "26.8.1".into()),
            (Some("rx 7900 xt".into()), "26.11.2".into()),
            (Some("RX 9070 XT".into()), "27.1.1".into()),
        ];
        for _ in 0..2 {
            assert_eq!(
                select_amd_driver(Some("RX 7900 XT"), entries.clone()).as_deref(),
                Some("26.11.2")
            );
            entries.reverse();
        }
    }

    #[test]
    fn newest_fallback_amd_driver_wins_in_either_registry_order() {
        let mut entries = [
            (Some("RX 6800".into()), "26.11.2".into()),
            (None, "26.11.10".into()),
            (Some("RX 7900 XT".into()), "invalid".into()),
        ];
        for _ in 0..2 {
            for gpu in [None, Some("RX 7900 XT")] {
                assert_eq!(
                    select_amd_driver(gpu, entries.clone()).as_deref(),
                    Some("26.11.10")
                );
            }
            entries.reverse();
        }
    }

    /// The overlay has its own copy, because the launcher does not link the
    /// runtime. A new card added to one must be added to the other.
    #[test]
    fn card_families_match_the_overlay() {
        fn body<'a>(source: &'a str, name: &str) -> Vec<&'a str> {
            let start = source.find(&format!("fn {name}(adapter: &str)")).expect(name);
            let body = &source[source[start..].find('{').unwrap() + start..];
            body.lines().take_while(|line| *line != "}").collect()
        }
        let ours = body(include_str!("hardware.rs"), "adapter_family");
        let overlay = body(include_str!("../../../crates/larp-gpu/src/overlay/adapter.rs"), "architecture");
        assert!(ours.len() > 30);
        assert_eq!(ours, overlay);
    }

    #[test]
    fn hardware_json_round_trips_with_and_without_driver_version() {
        let mut json = serde_json::json!({
            "gpu": "RTX 3070", "arch": "ampere", "vendorId": 0x10de,
            "vramBytes": 8589934592u64, "logicalCores": 8, "os": "Windows",
            "driver": "572.42",
        });
        let old: Hardware = serde_json::from_value(json.clone()).unwrap();
        assert!(old.driver_version.is_none());
        assert_eq!(serde_json::to_value(old).unwrap(), json);

        json["driverVersion"] = "32.0.15.7242 (NVIDIA 572.42)".into();
        json["additionalAdapters"] = serde_json::json!([
            {"gpu": "Intel Arc", "vramBytes": 0, "driverVersion": "32.0.101.6559"},
            {"gpu": "Other", "vramBytes": 1024},
        ]);
        let current: Hardware = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(current).unwrap(), json);
    }

    #[test]
    fn adapter_names_identify_only_known_families() {
        for (name, arch) in [
            ("GeForce RTX 2080 Ti", "turing"),
            ("card0 NVIDIA GeForce RTX 3070 Laptop GPU", "ampere"),
            ("rtx4060ti", "ada"),
            ("NVIDIA GeForce RTX 5090 D", "blackwell"),
            ("AMD Radeon RX 6700 XT", "rdna2"),
            ("Radeon RX 7900XTX", "rdna3"),
            ("RX 9070 XT", "rdna4"),
            ("Intel(R) Arc(TM) A770 Graphics", "arc"),
            ("Intel Arc B580", "arc"),
            ("Intel UHD Graphics", "unknown"),
            ("GeForce GTX 1660 SUPER", "turing"),
            ("NVIDIA TITAN RTX", "turing"),
            ("Quadro RTX 5000", "turing"),
            ("RTX 2050", "ampere"),
            ("RTX A4000", "ampere"),
            ("RTX A5000", "ampere"),
            ("RTX A6000", "ampere"),
            ("RTX 2000 Ada", "ada"),
            ("NVIDIA RTX 5000 Ada Generation", "ada"),
            (
                "NVIDIA RTX PRO 6000 Blackwell Workstation Edition",
                "blackwell",
            ),
            ("AMD Radeon RX 640", "unknown"),
            ("Radeon RX 640 4GB", "unknown"),
            ("Radeon RX 790", "unknown"),
            ("Radeon RX7900XTX", "rdna3"),
            ("AMD Radeon RX 67000", "unknown"),
            ("AMD Radeon RX 580", "unknown"),
            ("Microsoft Basic Display Adapter", "unknown"),
        ] {
            assert_eq!(architecture(Some(name)), arch, "{name}");
        }
        assert_eq!(architecture(None), "unknown");
    }

    #[test]
    fn neural_rendering_receives_the_adapter_name_and_pci_vendor_even_without_a_driver_version() {
        for (name, vendor) in [
            (Some("NVIDIA GeForce RTX 2060"), Some(0x10de)),
            (Some("NVIDIA GeForce RTX 3070 Laptop GPU"), Some(0x10de)),
            (Some("NVIDIA GeForce RTX 4090 D"), Some(0x10de)),
            (Some("NVIDIA GeForce RTX 5070 Ti"), Some(0x10de)),
            (Some("NVIDIA GeForce GTX 1660"), Some(0x10de)),
            (Some("AMD Radeon RX 7900 XTX"), Some(0x1002)),
            (None, None),
        ] {
            let hardware = Hardware {
                arch: architecture(name),
                gpu: name.map(str::to_owned),
                vendor_id: vendor,
                vram_bytes: None,
                ram_bytes: None,
                display_width: None,
                display_height: None,
                resizable_bar: None,
                logical_cores: 8,
                os: "Windows".into(),
                driver: None,
                driver_version: None,
                additional_adapters: vec![],
                memory_modules: vec![],
            };
            let json = serde_json::to_value(hardware).unwrap();
            assert_eq!(json["gpu"].as_str(), name);
            assert_eq!(json["arch"], architecture(name));
            assert_eq!(json["vendorId"].as_u64(), vendor.map(u64::from));
        }
    }
}
