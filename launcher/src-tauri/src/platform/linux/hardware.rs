//! Read-only fallback for native Linux. List every DRM card because its index
//! cannot tell us which one Wine selected. Kernel versions are not Mesa versions.
use crate::hardware::Hardware;
use std::{fs, path::Path};

#[cfg(target_os = "linux")]
use super::bus;
// Windows includes this file directly for the DRM fixture tests.
#[cfg(all(windows, test))]
#[path = "bus.rs"]
mod bus;

#[derive(Default)]
pub(super) struct Inventory {
    pub(super) count: usize,
    has_nvidia: bool,
    buses: Vec<bus::Adapter>,
}

impl Inventory {
    pub(super) fn bus_check(&self) -> Option<crate::pcsetup::Check> {
        bus::check(&self.buses)
    }
}

// Generic amdgpu PCI IDs can cover several products. Match the PCI revision
// against the host's libdrm table when sysfs has no marketing name.
fn amd_model(root: &Path, device: &Path, id: &str) -> Option<String> {
    if let Ok(name) = fs::read_to_string(device.join("product_name"))
        && name.contains("RX")
    {
        return Some(name.trim().to_owned());
    }
    let hex = |s: &str| u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok();
    let revision = hex(&fs::read_to_string(device.join("revision")).ok()?)?;
    let ids = fs::read_to_string(root.join("usr/share/libdrm/amdgpu.ids")).ok()?;
    ids.lines().find_map(|line| {
        let mut fields = line.splitn(3, ',').map(str::trim);
        if fields.next()?.eq_ignore_ascii_case(id) && hex(fields.next()?)? == revision {
            return Some(fields.next()?.to_owned());
        }
        None
    })
}

/// Only a positive northbridge voltage label identifies an AMD APU.
/// Missing or unreadable hwmon data keeps the selection ambiguous.
fn is_amd_apu(device: &Path) -> bool {
    let Ok(entries) = fs::read_dir(device.join("hwmon")) else {
        return false;
    };
    entries.flatten().any(|entry| {
        fs::read_to_string(entry.path().join("in1_label"))
            .is_ok_and(|label| label.trim().eq_ignore_ascii_case("vddnb"))
    })
}

fn is_discrete(device: &Path, vendor: u32, slot: &str) -> bool {
    match vendor {
        0x8086 => !slot.ends_with("00:02.0"),
        0x1002 => !is_amd_apu(device),
        _ => true,
    }
}

struct Card {
    /// With the number of the card, and its PCI ID if it has no name.
    label: String,
    /// What the architecture is read from: never the name of an AMD card.
    arch_label: String,
    name: Option<String>,
    kernel: String,
    version: Option<String>,
    vendor: u32,
    vram: Option<usize>,
    discrete: bool,
}

fn describe(hardware: &mut Hardware, root: &Path, nvidia: &str) -> Inventory {
    let mut inventory = Inventory::default();
    if let Ok(os) = fs::read_to_string(root.join("etc/os-release"))
        && let Some(name) = os
            .lines()
            .find_map(|line| line.strip_prefix("PRETTY_NAME="))
    {
        hardware.os = name.trim_matches('"').to_owned();
    }
    let Ok(entries) = fs::read_dir(root.join("sys/class/drm")) else {
        return inventory;
    };
    let mut cards = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name
            .strip_prefix("card")
            .is_some_and(|s| s.parse::<u32>().is_ok())
        {
            continue;
        }
        let device = entry.path().join("device");
        let Ok(info) = fs::read_to_string(device.join("uevent")) else {
            continue;
        };
        let field = |key: &str| info.lines().find_map(|line| line.strip_prefix(key));
        let Some(pci) = field("PCI_ID=") else {
            continue;
        };
        let Some((vendor, id)) = pci.split_once(':') else {
            continue;
        };
        if ![vendor, id]
            .iter()
            .all(|v| v.len() == 4 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        let Ok(vendor) = u32::from_str_radix(vendor, 16) else {
            continue;
        };
        inventory.has_nvidia |= vendor == 0x10de;
        let driver = field("DRIVER=").unwrap_or("unknown");
        let version = fs::read_to_string(device.join("driver/module/version")).unwrap_or_default();
        let slot = field("PCI_SLOT_NAME=").unwrap_or_default();
        let gpu = nvidia.lines().find_map(|line| {
            let mut fields = line.split(',').map(str::trim);
            let address = fields.next()?;
            if vendor != 0x10de
                || slot.is_empty()
                || !address
                    .trim_start_matches('0')
                    .eq_ignore_ascii_case(slot.trim_start_matches('0'))
            {
                return None;
            }
            Some((
                fields.next()?,
                fields
                    .next()?
                    .parse::<usize>()
                    .ok()?
                    .checked_mul(1024 * 1024)?,
            ))
        });
        let vram = gpu
            .map(|(_, v)| v)
            .or_else(|| {
                fs::read_to_string(device.join("mem_info_vram_total"))
                    .ok()?
                    .trim()
                    .parse()
                    .ok()
            })
            .filter(|v| *v > 0);
        let amd = if vendor == 0x1002 {
            amd_model(root, &device, id)
        } else {
            None
        };
        let model = gpu.map(|(name, _)| name).or(amd.as_deref());
        inventory
            .buses
            .extend(bus::adapter(&device, vendor, model, vram, &name));
        // The AMD model name (sysfs or libdrm) is only for display: the
        // architecture keeps coming from the PCI form, because it drives
        // architecture-dependent launch settings.
        let arch_label = gpu.map_or_else(
            || format!("{name} PCI {pci}"),
            |(label, _)| format!("{name} {label}"),
        );
        let label = match (gpu, amd.as_deref()) {
            (None, Some(model)) => format!("{name} {model}"),
            _ => arch_label.clone(),
        };
        cards.push(Card {
            label,
            arch_label,
            name: model.map(str::to_owned),
            kernel: format!("{name} kernel {driver} {}", version.trim())
                .trim_end()
                .to_owned(),
            // NVIDIA's module has the version of the whole driver. The other modules come with
            // the kernel, and their users know the version of Mesa, which is not here.
            version: (vendor == 0x10de && version.trim().starts_with(|c: char| c.is_ascii_digit()))
                .then(|| version.trim().to_owned()),
            vendor,
            vram,
            discrete: is_discrete(&device, vendor, slot),
        });
    }
    inventory.count = cards.len();
    // The guest renders on the only card, or on the only discrete one. Two or
    // more discrete cards stay unselected (see the AMD+NVIDIA test).
    cards.sort_by(|a, b| a.label.cmp(&b.label));
    let discrete: Vec<_> = (0..cards.len()).filter(|&i| cards[i].discrete).collect();
    let selected = match (cards.len(), discrete.as_slice()) {
        (1, _) => Some(0),
        (_, &[one]) => Some(one),
        _ => None,
    };
    if cards.is_empty() {
        return inventory;
    }
    hardware.driver = Some(cards.iter().map(|c| c.kernel.as_str()).collect::<Vec<_>>().join(", "));
    let Some(selected) = selected else {
        hardware.gpu = Some(cards.iter().map(|c| c.label.as_str()).collect::<Vec<_>>().join(", "));
        return inventory;
    };
    // Named as on Windows: the card in use by itself, and the others beside it.
    let card = cards.remove(selected);
    hardware.arch = crate::hardware::architecture(Some(&card.arch_label));
    hardware.vendor_id = Some(card.vendor);
    hardware.vram_bytes = card.vram;
    hardware.driver_version = card.version;
    hardware.gpu = Some(card.name.unwrap_or(card.label));
    hardware.additional_adapters = cards
        .into_iter()
        .map(|c| crate::hardware::AdditionalAdapter {
            gpu: c.name.unwrap_or(c.label),
            vram_bytes: c.vram.unwrap_or(0),
            driver_version: c.version,
        })
        .collect();
    inventory
}

/// MemTotal of /proc/meminfo, given in KiB.
fn total_ram(meminfo: &str) -> Option<u64> {
    let line = meminfo.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
    line.split_whitespace().next()?.parse::<u64>().ok()?.checked_mul(1024)
}

#[test]
fn total_ram_reads_only_memtotal() {
    assert_eq!(total_ram("MemFree: 1 kB\nMemTotal:       16 kB\n"), Some(16 << 10));
    assert_eq!(total_ram("MemTotal: many kB"), None);
    assert_eq!(total_ram(""), None);
}

fn empty_hardware() -> Hardware {
    Hardware {
        arch: "unknown".into(),
        gpu: None,
        vendor_id: None,
        vram_bytes: None,
        ram_bytes: None,
        display_width: None,
        display_height: None,
        resizable_bar: None,
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os: std::env::consts::OS.to_owned(),
        driver: None,
        driver_version: None,
        additional_adapters: vec![],
        memory_modules: Vec::new(),
    }
}

#[test]
fn linux_facts_skip_connectors_and_exclude_unrelated_device_fields() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut hw = empty_hardware();
    describe(&mut hw, root, "");
    assert!(hw.gpu.is_none());
    fs::create_dir(root.join("etc")).unwrap();
    fs::write(root.join("etc/os-release"), "PRETTY_NAME=\"Test Linux\"\n").unwrap();
    for name in ["card0", "card1", "card0-HDMI-A-1"] {
        let device = root.join("sys/class/drm").join(name).join("device");
        fs::create_dir_all(device.join("driver/module")).unwrap();
        fs::write(
            device.join("uevent"),
            "DRIVER=test\nPCI_ID=1002:1234\nSERIAL=private\n",
        )
        .unwrap();
        fs::write(device.join("driver/module/version"), "1.2.3\n").unwrap();
    }
    describe(&mut hw, root, "");
    assert_eq!(hw.os, "Test Linux");
    assert_eq!(hw.gpu.unwrap(), "card0 PCI 1002:1234, card1 PCI 1002:1234");
    assert_eq!(
        hw.driver.unwrap(),
        "card0 kernel test 1.2.3, card1 kernel test 1.2.3"
    );
}

/// A suspended laptop GPU has to wake before nvidia-smi answers: an RTX 5060
/// Laptop took 1.8 to 2.5 s, against 20 ms awake. The result is cached until
/// the launcher closes, so giving up early leaves the card unknown for the
/// whole session.
#[cfg(target_os = "linux")]
const NVIDIA_SMI_WAIT: std::time::Duration = std::time::Duration::from_secs(6);

/// What `cmd` prints if it succeeds within `limit`. It is stopped after that.
#[cfg(target_os = "linux")]
fn output_within(cmd: &mut std::process::Command, limit: std::time::Duration) -> Option<String> {
    let mut child = cmd.stdout(std::process::Stdio::piped()).spawn().ok()?;
    let deadline = std::time::Instant::now() + limit;
    while matches!(child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let _ = child.kill();
    }
    let out = child.wait_with_output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn probe_adapters(root: &Path, query: impl FnOnce() -> Option<String>) -> (Hardware, Inventory) {
    let scan = |rows: &str| {
        let mut hardware = empty_hardware();
        let inventory = describe(&mut hardware, root, rows);
        (hardware, inventory)
    };
    let first = scan("");
    // Cards can appear or disappear while the query runs. Keep each scan intact.
    if first.1.has_nvidia && let Some(rows) = query() {
        return scan(&rows);
    }
    first
}

#[cfg(test)]
mod rescans {
    use super::*;

    const ROWS: &str = "00000000:01:00.0, Alpha, 2048\n00000000:02:00.0, Beta, 4096";

    fn add_card(root: &Path, index: usize) {
        let device = root.join(format!("sys/class/drm/card{index}/device"));
        fs::create_dir_all(device.join("driver/module")).unwrap();
        fs::write(
            device.join("uevent"),
            format!("DRIVER=test\nPCI_ID=10DE:1234\nPCI_SLOT_NAME=0000:0{}:00.0\n", index + 1),
        )
        .unwrap();
        fs::write(device.join("driver/module/version"), "1.2.3\n").unwrap();
        fs::write(device.join("mem_info_vram_total"), "1073741824").unwrap();
    }

    fn assert_unselected(hw: &Hardware) {
        assert_eq!(hw.arch, "unknown");
        assert_eq!(hw.vendor_id, None);
        assert_eq!(hw.vram_bytes, None);
        assert_eq!(hw.driver_version, None);
        assert!(hw.additional_adapters.is_empty());
    }

    #[test]
    fn second_discrete_card_clears_selection() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        add_card(root, 0);
        let (hw, inventory) = probe_adapters(root, || {
            add_card(root, 1);
            Some(ROWS.into())
        });
        assert_eq!(inventory.count, 2);
        assert_eq!(hw.gpu.as_deref(), Some("card0 Alpha, card1 Beta"));
        assert_eq!(
            hw.driver.as_deref(),
            Some("card0 kernel test 1.2.3, card1 kernel test 1.2.3")
        );
        assert_unselected(&hw);
    }

    #[test]
    fn removing_all_cards_clears_the_snapshot() {
        for count in [1, 2] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path();
            for index in 0..count {
                add_card(root, index);
            }
            let (hw, inventory) = probe_adapters(root, || {
                for index in 0..count {
                    fs::remove_dir_all(root.join(format!("sys/class/drm/card{index}"))).unwrap();
                }
                Some(ROWS.into())
            });
            assert_eq!(inventory.count, 0);
            assert!(!inventory.has_nvidia);
            assert!(inventory.buses.is_empty());
            assert_eq!(hw.gpu, None);
            assert_eq!(hw.driver, None);
            assert_unselected(&hw);
        }
    }

    #[test]
    fn single_card_uses_query_memory_and_module_version() {
        let temp = tempfile::tempdir().unwrap();
        add_card(temp.path(), 0);
        let (hw, inventory) = probe_adapters(temp.path(), || Some(ROWS.into()));
        assert_eq!(inventory.count, 1);
        assert_eq!(hw.gpu.as_deref(), Some("Alpha"));
        assert_eq!(hw.vendor_id, Some(0x10de));
        assert_eq!(hw.vram_bytes, Some(2048 * 1024 * 1024));
        assert_eq!(hw.driver_version.as_deref(), Some("1.2.3"));
        assert_eq!(hw.driver.as_deref(), Some("card0 kernel test 1.2.3"));
    }

    #[test]
    fn failed_query_keeps_the_first_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        add_card(root, 0);
        let (hw, inventory) = probe_adapters(root, || {
            add_card(root, 1);
            None
        });
        assert_eq!(inventory.count, 1);
        assert_eq!(hw.gpu.as_deref(), Some("card0 PCI 10DE:1234"));
        assert_eq!(hw.vendor_id, Some(0x10de));
        assert_eq!(hw.vram_bytes, Some(1073741824));
        assert_eq!(hw.driver_version.as_deref(), Some("1.2.3"));
    }
}

#[cfg(target_os = "linux")]
fn probe() -> (Hardware, Inventory) {
    let (mut hardware, inventory) = probe_adapters(Path::new("/"), || {
        let mut cmd = std::process::Command::new("/usr/bin/nvidia-smi");
        cmd.args([
            "--query-gpu=pci.bus_id,name,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .stderr(std::process::Stdio::null());
        output_within(&mut cmd, NVIDIA_SMI_WAIT)
    });
    hardware.ram_bytes = fs::read_to_string("/proc/meminfo").ok().as_deref().and_then(total_ram);
    if let Ok(kernel) = fs::read_to_string("/proc/sys/kernel/osrelease") {
        hardware
            .os
            .push_str(&format!(" (kernel {})", kernel.trim()));
    }
    (hardware, inventory)
}

#[cfg(target_os = "linux")]
pub(super) fn cached() -> &'static (Hardware, Inventory) {
    static CACHE: std::sync::OnceLock<(Hardware, Inventory)> = std::sync::OnceLock::new();
    CACHE.get_or_init(probe)
}
#[cfg(target_os = "linux")]
pub fn detect() -> Hardware {
    cached().0.clone()
}

#[cfg(target_os = "linux")]
#[test]
fn a_waking_card_is_read_and_a_hung_query_is_stopped() {
    let script = |s: &str| {
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", s]);
        cmd
    };
    let row = "00000000:01:00.0, NVIDIA GeForce RTX 5060 Laptop GPU, 8151\n";
    // Longer than the 750 ms that missed suspended cards.
    let waking = output_within(&mut script(&format!("sleep 1; printf '{row}'")), NVIDIA_SMI_WAIT);
    assert_eq!(waking.as_deref(), Some(row));

    let start = std::time::Instant::now();
    let limit = std::time::Duration::from_millis(100);
    assert_eq!(output_within(&mut script("exec sleep 30"), limit), None);
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(output_within(&mut script("echo partial; exit 9"), NVIDIA_SMI_WAIT), None);
}

#[test]
fn vram_is_correlated_by_pci_address() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("sys/class/drm/card1/device");
    fs::create_dir_all(&d).unwrap();
    fs::write(
        d.join("uevent"),
        "PCI_ID=10DE:1234\nPCI_SLOT_NAME=0000:04:00.0\n",
    )
    .unwrap();
    let mut h = empty_hardware();
    assert_eq!(
        describe(
            &mut h,
            t.path(),
            "00000000:01:00.0, Other, 1024\n00000000:04:00.0, Card, 4096"
        )
        .count,
        1
    );
    assert_eq!(h.vram_bytes, Some(4096 * 1024 * 1024));
    assert!(h.gpu.unwrap().contains("Card"));
}

#[test]
fn mixed_cards_keep_bus_reports_separate_and_guest_unselected() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let amd = root.join("sys/class/drm/card1/device");
    let nv = root.join("sys/class/drm/card0/device");
    let drm = root.join("usr/share/libdrm");
    for d in [&amd, &nv, &drm] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(amd.join("uevent"), "PCI_ID=1002:73BF\n").unwrap();
    fs::write(amd.join("revision"), "0xc3\n").unwrap();
    fs::write(
        drm.join("amdgpu.ids"),
        "# test\n73BF, C2, Other\n73BF,\tC3,\tAMD Radeon RX 6800\n",
    )
    .unwrap();
    fs::write(amd.join("mem_info_vram_total"), "17179869184").unwrap();
    fs::write(amd.join("resource"), "0x100000000 0x10fffffff 0x14220c\n").unwrap();
    let mut single = empty_hardware();
    assert!(describe(&mut single, root, "").bus_check().is_some());
    // The libdrm name is shown; the architecture still comes from the PCI form.
    assert_eq!(single.gpu.as_deref(), Some("AMD Radeon RX 6800"));
    assert_eq!(single.arch, "unknown");
    fs::write(
        nv.join("uevent"),
        "PCI_ID=10DE:1234\nPCI_SLOT_NAME=0000:04:00.0\n",
    )
    .unwrap();
    fs::write(nv.join("current_link_width"), "8").unwrap();
    fs::write(nv.join("max_link_width"), "8").unwrap();
    let mut hw = empty_hardware();
    assert!(describe(&mut hw, root, "").has_nvidia);
    let inventory = describe(
        &mut hw,
        root,
        "00000000:04:00.0, NVIDIA GeForce RTX 3070, 8192",
    );
    let check = inventory.bus_check().unwrap();
    assert_eq!(inventory.count, 2);
    assert_eq!(check.status, crate::pcsetup::Status::Warn);
    assert!(
        check.detail.contains(
            "card0 NVIDIA GeForce RTX 3070: PCIe x8 (max x8), CPU-visible VRAM BAR unknown"
        )
    );
    assert!(check.detail.contains(
        "card1 AMD Radeon RX 6800: PCIe unknown (max unknown), CPU-visible VRAM BAR 256 MiB"
    ));
    assert!(check.detail.contains("Guest selection unverified"));
    assert!(hw.vendor_id.is_none() && hw.vram_bytes.is_none());
    assert_eq!(hw.arch, "unknown");
}

#[test]
fn amd_card_shows_its_libdrm_name_when_sysfs_has_none() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let card = root.join("sys/class/drm/card1/device");
    let drm = root.join("usr/share/libdrm");
    for d in [&card, &drm] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(card.join("uevent"), "PCI_ID=1002:7550\n").unwrap();
    fs::write(card.join("product_name"), "").unwrap();
    fs::write(card.join("revision"), "0xc0\n").unwrap();
    fs::write(
        drm.join("amdgpu.ids"),
        "7550,\tC0,\tAMD Radeon RX 9070 XT\n7550,\tC3,\tAMD Radeon RX 9070\n",
    )
    .unwrap();
    let mut hw = empty_hardware();
    describe(&mut hw, root, "");
    assert_eq!(hw.gpu.as_deref(), Some("AMD Radeon RX 9070 XT"));
    assert_eq!(hw.vendor_id, Some(0x1002));
    // Unchanged: the architecture is still read from the PCI form.
    assert_eq!(hw.arch, "unknown");

    // Without a libdrm match the PCI form stays.
    fs::write(card.join("revision"), "0xff\n").unwrap();
    let mut hw = empty_hardware();
    describe(&mut hw, root, "");
    assert_eq!(hw.gpu.as_deref(), Some("card1 PCI 1002:7550"));
}

#[test]
fn the_only_discrete_card_is_selected_beside_an_igpu() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    for (card, uevent) in [
        ("card1", "PCI_ID=8086:4680\nPCI_SLOT_NAME=0000:00:02.0\n"),
        ("card2", "PCI_ID=10DE:2216\nPCI_SLOT_NAME=0000:01:00.0\n"),
    ] {
        let d = root.join("sys/class/drm").join(card).join("device");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("uevent"), uevent).unwrap();
    }
    let mut hw = empty_hardware();
    describe(&mut hw, root, "00000000:01:00.0, NVIDIA GeForce RTX 3080, 10240");
    assert_eq!(hw.vendor_id, Some(0x10de));
    // Only that one is shown as the card in use.
    assert_eq!(hw.gpu.as_deref(), Some("NVIDIA GeForce RTX 3080"));
    let others: Vec<_> = hw.additional_adapters.iter().map(|a| a.gpu.as_str()).collect();
    assert_eq!(others, ["card1 PCI 8086:4680"]);
    assert_eq!(hw.arch, "ampere");
    assert_eq!(hw.vram_bytes, Some(10240 * 1024 * 1024));
    // A second NVIDIA card makes the choice ambiguous again.
    let d = root.join("sys/class/drm/card3/device");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("uevent"), "PCI_ID=10DE:2216\nPCI_SLOT_NAME=0000:02:00.0\n").unwrap();
    let mut hw = empty_hardware();
    describe(&mut hw, root, "");
    assert!(hw.vendor_id.is_none());
    assert_eq!(hw.arch, "unknown");
}

#[test]
fn selection_across_igpu_and_dgpu_combinations() {
    const IGPU: &str = "8086:4680 0000:00:02.0";
    const ARC: &str = "8086:56A0 0000:03:00.0";
    const AMD: &str = "1002:73BF 0000:04:00.0";
    const NV: &str = "10DE:2216 0000:01:00.0";
    const NV2: &str = "10DE:2504 0000:02:00.0";
    for (cards, want) in [
        (&[IGPU][..], Some(0x8086)),
        (&[IGPU, NV], Some(0x10de)),
        (&[IGPU, AMD], Some(0x1002)),
        (&[IGPU, ARC], Some(0x8086)),
        (&[IGPU, ARC, NV], None),
        (&[AMD, NV], None),
        (&[NV, NV2], None),
        (&[IGPU, NV, NV2], None),
    ] {
        let t = tempfile::tempdir().unwrap();
        for (i, card) in cards.iter().enumerate() {
            let (id, slot) = card.split_once(' ').unwrap();
            let d = t.path().join(format!("sys/class/drm/card{i}/device"));
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("uevent"), format!("PCI_ID={id}\nPCI_SLOT_NAME={slot}\n")).unwrap();
        }
        let mut hw = empty_hardware();
        describe(&mut hw, t.path(), "");
        assert_eq!(hw.vendor_id, want, "{cards:?}");
    }
}

#[test]
fn only_a_positive_apu_label_excludes_amd_from_discrete_selection() {
    for vendor in [0x10de, 0x1002] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let drm = root.join("sys/class/drm");
        let apu = drm.join("card0/device");
        let card = drm.join("card1/device");
        fs::create_dir_all(&apu).unwrap();
        fs::create_dir_all(&card).unwrap();
        fs::write(apu.join("uevent"), "PCI_ID=1002:164E\n").unwrap();
        fs::write(card.join("uevent"), format!("PCI_ID={vendor:04X}:1234\n")).unwrap();
        fs::write(card.join("mem_info_vram_total"), "8589934592").unwrap();
        let mut hw = empty_hardware();
        describe(&mut hw, root, "");
        assert_eq!(hw.vendor_id, None);
        let sensor = apu.join("hwmon/hwmon3");
        fs::create_dir_all(&sensor).unwrap();
        fs::write(sensor.join("in1_label"), "vddgfx\n").unwrap();
        describe(&mut hw, root, "");
        assert_eq!(hw.vendor_id, None);
        fs::write(sensor.join("in1_label"), "vddnb\n").unwrap();
        assert_eq!(describe(&mut hw, root, "").count, 2);
        assert_eq!(hw.vendor_id, Some(vendor));
        assert_eq!(hw.vram_bytes, Some(8589934592));
    }
}

/// A laptop as in issue 2: Intel graphics with the display, and an RTX 4060 for games.
#[test]
fn the_driver_version_is_that_of_the_card_in_use() {
    let t = tempfile::tempdir().unwrap();
    let drm = t.path().join("sys/class/drm");
    for (card, uevent, module) in [
        ("card1", "DRIVER=i915\nPCI_ID=8086:46A6\nPCI_SLOT_NAME=0000:00:02.0\n", None),
        ("card2", "DRIVER=nvidia\nPCI_ID=10DE:28E0\nPCI_SLOT_NAME=0000:01:00.0\n", Some("620.85.02\n")),
    ] {
        let d = drm.join(card).join("device");
        fs::create_dir_all(d.join("driver/module")).unwrap();
        fs::write(d.join("uevent"), uevent).unwrap();
        if let Some(version) = module {
            fs::write(d.join("driver/module/version"), version).unwrap();
        }
    }
    // Also before nvidia-smi answers, or without it.
    for (rows, name) in [
        ("", "card2 PCI 10DE:28E0"),
        ("00000000:01:00.0, NVIDIA GeForce RTX 4060 Laptop GPU, 8188", "NVIDIA GeForce RTX 4060 Laptop GPU"),
    ] {
        let mut hw = empty_hardware();
        describe(&mut hw, t.path(), rows);
        assert_eq!((hw.gpu.as_deref(), hw.driver_version.as_deref()), (Some(name), Some("620.85.02")));
        assert_eq!(hw.additional_adapters.len(), 1);
        assert!(hw.additional_adapters[0].driver_version.is_none());
        assert_eq!(hw.driver.as_deref(), Some("card1 kernel i915, card2 kernel nvidia 620.85.02"));
    }
    // A module of the kernel has no version that anyone knows a driver by.
    fs::write(drm.join("card1/device/driver/module/version"), "1.6.0\n").unwrap();
    fs::remove_dir_all(drm.join("card2")).unwrap();
    let mut hw = empty_hardware();
    describe(&mut hw, t.path(), "");
    assert_eq!((hw.vendor_id, hw.driver_version), (Some(0x8086), None));
}
