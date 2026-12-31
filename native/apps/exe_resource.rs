// Flint, 2026-12-31. The icon and version of Native's own programs.
//! For the build scripts beside it: the Flint icon, and what the program is, for Explorer and the Task Manager.
use std::path::{Path, PathBuf};

#[allow(dead_code, reason = "Native's generated program uses the rest")]
#[path = "../../apps/larp/build_support/exe_icon.rs"]
mod exe_icon;

/// `description`: what the Task Manager calls it. `kinds`: Cargo's names for what is linked with it (`bins`, `cdylib`).
pub fn embed(description: &str, kinds: &[&str]) {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).unwrap();
    let (icon, manifest) = (repo.join("launcher/src-tauri/icons/icon.ico"), repo.join("apps/larp/Cargo.toml"));
    for file in [&icon, &manifest, &repo.join("apps/larp/build_support/exe_icon.rs"), &repo.join("native/apps/exe_resource.rs")] {
        println!("cargo:rerun-if-changed={}", file.display());
    }
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let ico = std::fs::read(&icon).unwrap_or_else(|e| panic!("{}: {e}", icon.display()));
    let text = std::fs::read_to_string(&manifest).unwrap_or_else(|e| panic!("{}: {e}", manifest.display()));
    let version = text.lines().find_map(|l| l.strip_prefix("version = ")).expect("Flint's version").trim().trim_matches('"');
    let strings = [
        ("CompanyName", "Flint"),
        ("FileDescription", description),
        ("FileVersion", version),
        ("LegalCopyright", "Flint, based on Hustler, VODKA by skuza and contributors and Vodka Continued, GPL-3.0-or-later"),
        ("ProductName", "Flint"),
        ("ProductVersion", version),
    ];
    let res = exe_icon::resource(&ico).and_then(|res| exe_icon::with_version(res, version, &strings)).expect("the icon and version");
    let to = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("flint.res");
    std::fs::write(&to, res).unwrap_or_else(|e| panic!("{}: {e}", to.display()));
    for kind in kinds {
        println!("cargo:rustc-link-arg-{kind}={}", to.display());
    }
}
