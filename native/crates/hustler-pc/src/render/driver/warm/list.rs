// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-28. Share read-only launcher observations with scheduled cache checks.
// VODKA Continued, 2026-12-28. Adapted from skuzadev's drivercache.rs (de70ce41, f382d0b4, e22ef919).
//! The System page estimates driver cache usage from files the renderer
//! actually saw mapped. These observations never grant permission to clear them.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use super::View;

const LIST: &str = "driver-cache-files.txt";
const REPARSE_POINT: u32 = 0x400;

pub(in crate::render) fn observe(pipelines: &Path) {
    if !super::adaptive(std::env::var("LARP_DRIVER_CACHE_TRIM").ok().as_deref()) || !super::native_windows() {
        return;
    }
    let Some(dir) = super::cache_dir().filter(|dir| dir.is_absolute() && dir.is_dir()) else { return };
    let resolved = super::final_nt_path(&dir);
    let views = super::find(resolved.as_deref());
    record(&dir, pipelines, &views);
}

pub(super) fn record(dir: &Path, pipelines: &Path, views: &[View]) {
    if let Err(error) = remember(dir, pipelines, views) {
        tracing::debug!(%error, "PC renderer: could not update the driver's shader cache estimate");
    }
}

pub(super) fn made(dir: &Path, name: &str) -> Option<u64> {
    let stem = name.strip_suffix(".nvph")?;
    if stem.is_empty() || !stem.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let meta = fs::symlink_metadata(dir.join(name)).ok()?;
    (meta.is_file() && meta.file_attributes() & REPARSE_POINT == 0).then(|| meta.creation_time())
}

fn remember(dir: &Path, pipelines: &Path, views: &[View]) -> io::Result<()> {
    let list = pipelines.join(LIST);
    let old = match fs::symlink_metadata(&list) {
        Ok(meta) if meta.is_file() && meta.file_attributes() & REPARSE_POINT == 0 => fs::read(&list)?,
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    // A damaged line cannot match a plain ASCII name. Keep the other observations.
    let old = String::from_utf8_lossy(&old);
    let kept = old.lines().filter_map(|line| {
        let (stamp, name) = line.split_once(' ')?;
        let name = name.to_ascii_lowercase();
        let stamp = stamp.parse::<u64>().ok()?;
        (made(dir, &name)? == stamp).then_some((name, stamp))
    });
    let observed = views.iter().filter_map(|view| {
        let name = view.path.rsplit('\\').next()?.to_ascii_lowercase();
        let stamp = made(dir, &name)?;
        Some((name, stamp))
    });
    let files: BTreeMap<_, _> = kept.chain(observed).collect();
    let new: String = files.iter().map(|(name, stamp)| format!("{stamp} {name}\n")).collect();
    if new == old {
        return Ok(());
    }
    // Publish a complete snapshot. Never write through a pre-existing temporary file.
    let part = list.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&part)?;
    let wrote = file.write_all(new.as_bytes());
    drop(file);
    let result = wrote.and_then(|_| fs::rename(&part, list));
    if result.is_err() {
        let _ = fs::remove_file(part);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapped(name: &str) -> View {
        View { base: super::super::PAGE, path: format!(r"\Device\Volume\relocated\{name}"), len: 4 << 20 }
    }

    #[test]
    fn remember_only_observed_files_and_drop_stale_names() {
        let root = crate::render::compiled::tests::folder("observations");
        let dir = root.join("DXCache");
        let pipelines = root.join("pipelines");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir(&pipelines).unwrap();
        let list = pipelines.join(LIST);
        for name in ["a1.nvph", "b2.nvph", "c3.nvph", "other.bin", "bad-name.nvph"] {
            fs::write(dir.join(name), [31]).unwrap();
        }
        fs::write(root.join("outside.nvph"), [8]).unwrap();
        fs::create_dir(dir.join("folder.nvph")).unwrap();
        let line = |name: &str| format!("{} {name}\n", made(&dir, name).unwrap());
        remember(&dir, &pipelines, &[]).unwrap();
        assert!(!list.exists());
        let views = ["A1.NVPH", "a1.nvph", "other.bin", "bad-name.nvph", "folder.nvph", "gone.nvph", "../outside.nvph"].map(mapped);
        remember(&dir, &pipelines, &views).unwrap();
        assert_eq!(fs::read_to_string(&list).unwrap(), line("a1.nvph"));
        let outside = fs::metadata(root.join("outside.nvph")).unwrap().creation_time();
        let mut damaged = format!("{}0 c3.nvph\n{outside} ../outside.nvph\njunk\n", line("a1.nvph")).into_bytes();
        damaged.extend_from_slice(b"0 \xff.nvph\n");
        fs::write(&list, damaged).unwrap();
        remember(&dir, &pipelines, &[mapped("B2.nvph")]).unwrap();
        assert_eq!(fs::read_to_string(&list).unwrap(), line("a1.nvph") + &line("b2.nvph"));
        fs::remove_file(dir.join("a1.nvph")).unwrap();
        remember(&dir, &pipelines, &[]).unwrap();
        assert_eq!(fs::read_to_string(&list).unwrap(), line("b2.nvph"));
        assert_eq!(fs::read(dir.join("b2.nvph")).unwrap(), [31]);
    }

    #[test]
    fn a_busy_temporary_file_leaves_the_previous_list_intact() {
        let root = crate::render::compiled::tests::folder("observations-busy");
        fs::create_dir_all(&root).unwrap();
        let list = root.join(LIST);
        let part = list.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&list, "old").unwrap();
        fs::write(&part, "busy").unwrap();
        assert_eq!(remember(&root, &root, &[]).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(list).unwrap(), "old");
        assert_eq!(fs::read_to_string(part).unwrap(), "busy");
    }
}
