// VODKA Continued, 2026-12-28. Share the desktop launcher's installed VISE checks with standalone Native.
// Flint-VI, 2026-12-31. Kept here only: Flint's launcher has no VISE page.
//! Read-only checks for an existing installation. Neither launcher runs a mod here.

use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};

pub(super) fn safe_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|rest| {
                matches!(
                    rest,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

#[cfg(windows)]
pub(super) fn is_reparse_point(attributes: u32) -> bool {
    attributes & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT, including junctions
}

// symlink_metadata also sees dangling links, which must never count as free names.
pub(crate) fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("Checking {}", path.display())),
    };
    #[cfg(windows)]
    let linked = {
        use std::os::windows::fs::MetadataExt;
        is_reparse_point(meta.file_attributes())
    };
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    ensure!(
        !linked,
        "Linked paths cannot be managed: {}",
        path.display()
    );
    Ok(Some(meta))
}

/// Check each ancestor before descending. Missing directories are allowed only for
/// the fixed default folder and safe relative VISE folders, which Open can create.
pub(super) fn check_dir(dir: &Path) -> Result<bool> {
    ensure!(
        dir.is_absolute() && dir.parent().is_some(),
        "Choose a local folder, not a drive root"
    );
    #[cfg(windows)]
    ensure!(
        matches!(dir.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_))),
        "Choose a local drive path"
    );
    for part in dir.components() {
        match part {
            Component::Prefix(_) | Component::RootDir => (),
            Component::Normal(name) if name.to_str().is_some_and(safe_name) => (),
            _ => bail!("Unsafe folder path: {}", dir.display()),
        }
    }
    let ancestors: Vec<_> = dir.ancestors().collect();
    for path in ancestors.into_iter().rev() {
        let Some(meta) = metadata(path)? else {
            return Ok(false);
        };
        ensure!(meta.is_dir(), "{} is not a directory", path.display());
    }
    Ok(true)
}

pub(super) const PROXY: &str = "xinput1_4.dll";
pub(super) const PROXY_OFF: &str = "xinput1_4.dll.off";
pub(super) const PROXY_DISABLED: &str = "xinput1_4.dll.disabled";

pub(super) fn read_optional(path: &Path, limit: u64) -> Result<Option<Vec<u8>>> {
    let Some(meta) = metadata(path)? else {
        return Ok(None);
    };
    ensure!(
        meta.is_file() && meta.len() <= limit,
        "Invalid or oversized {}",
        path.display()
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "Oversized {}", path.display());
    Ok(Some(bytes))
}

fn verify_proxy(dir: &Path, path: &Path) -> Result<String> {
    // The Windows installer only tracks names, which outlive a replacement DLL.
    // Identify the actual adapter via its bootstrap export lookup and environment
    // flag (VISE adapters/xinput1_4/proxy.cpp), without executing it.
    let bytes = read_optional(path, 16 * 1024 * 1024)?.context("VISE proxy is missing")?;
    let bootstrap = b"vise_core_bootstrap\0";
    let flag: Vec<u8> = "VISE_XINPUT_NO_BOOTSTRAP\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    ensure!(
        bytes.starts_with(b"MZ")
            && bytes.windows(bootstrap.len()).any(|s| s == bootstrap)
            && bytes.windows(flag.len()).any(|s| s == flag),
        "Cannot verify {} as the VISE proxy. It was left untouched.",
        path.display()
    );
    for (file, schema) in [
        (".vise-install-manifest.json", "vise.installer_manifest.v1"),
        (".vise-manage-manifest.json", "vise.manage-manifest.v1"),
        (".vise-stage-manifest.json", "vise.stage-manifest.v1"),
    ] {
        let Some(json) = read_optional(&dir.join(file), 4 * 1024 * 1024)? else {
            continue;
        };
        let manifest: serde_json::Value =
            serde_json::from_slice(&json).with_context(|| format!("Reading {file}"))?;
        ensure!(
            manifest["schema"] == schema,
            "Unexpected VISE manifest format in {file}"
        );
        if schema == "vise.installer_manifest.v1" {
            let tracked = manifest["installed_files"]
                .as_array()
                .context("Missing VISE installer file list")?;
            ensure!(
                tracked
                    .iter()
                    .any(|p| p.as_str().is_some_and(|p| p.eq_ignore_ascii_case(PROXY))),
                "The VISE installer does not claim this proxy"
            );
            continue;
        }
        let files = manifest["files"]
            .as_array()
            .context("Missing VISE file list")?;
        let expected = files
            .iter()
            .find(|entry| {
                entry["path"]
                    .as_str()
                    .is_some_and(|p| p.eq_ignore_ascii_case(PROXY))
            })
            .and_then(|entry| entry["sha256"].as_str())
            .context("Missing VISE proxy hash")?;
        ensure!(
            expected.eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(&bytes))),
            "VISE proxy differs from {file}"
        );
    }
    // Hash the exact bytes that passed identification and manifest checks.
    Ok(format!("{:X}", Sha256::digest(&bytes)))
}

pub(super) fn verified_proxy(dir: &Path) -> Result<(PathBuf, String)> {
    let mut found = None;
    for name in [PROXY, PROXY_OFF, PROXY_DISABLED] {
        let path = dir.join(name);
        if metadata(&path)?.is_some() {
            ensure!(
                found.is_none(),
                "Multiple xinput1_4 proxies are present. Resolve the conflict first."
            );
            found = Some(path);
        }
    }
    let path = found.context("VISE proxy is missing")?;
    let identity = verify_proxy(dir, &path)?;
    Ok((path, identity))
}

/// Native play runs outside the installation, so its process cannot
/// discover this adapter beside the executable. Permit only the active,
/// verified VISE proxy, never another local XInput replacement.
pub(crate) fn native_vise_identity(dir: &Path) -> Option<String> {
    let core = dir.join("vise_core.dll");
    if !metadata(&core).ok()??.is_file() {
        return None;
    }
    let (path, proxy_hash) = verified_proxy(dir).ok()?;
    if path != dir.join(PROXY) {
        return None;
    }
    let mut hasher = Sha256::new();
    io::copy(&mut fs::File::open(core).ok()?, &mut hasher).ok()?;
    Some(format!("{proxy_hash}:{:X}", hasher.finalize()))
}
