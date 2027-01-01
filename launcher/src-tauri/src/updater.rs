use std::{
    cmp::Ordering,
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use reqwest::{Url, blocking::Client, redirect::Policy};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tempfile::NamedTempFile;
use zip::ZipArchive;

use crate::config::Config;

mod history;
mod install;
pub use history::previous_releases;

pub const REPO: &str = "VexFlint/Flint-VI";

/// Read the release stamp without executing the configured runtime.
pub(crate) fn installed_build_id(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_RELEASE_MEMBER {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_RELEASE_MEMBER + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != meta.len() {
        return None;
    }
    let stamp = history::build_stamp(&bytes).ok()?;
    Some(std::str::from_utf8(stamp).ok()?.trim_end_matches(';').to_owned())
}

/// Where releases are published (GitHub only for Flint-VI).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    GitHub,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Source::GitHub => "GitHub",
        }
    }

    fn api(self) -> &'static str {
        match self {
            Source::GitHub => "https://api.github.com/repos/VexFlint/Flint-VI/releases",
        }
    }

    fn page(self) -> String {
        match self {
            Source::GitHub => format!("https://github.com/{REPO}/releases"),
        }
    }
}
pub const ARCHIVE_FLAVOR: &str = if cfg!(target_os = "linux") {
    "linux-proton"
} else {
    "windows"
};
pub const CHECKSUMS_NAME: &str = "SHA256SUMS.txt";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn asset_name(tag: &str) -> String {
    format!("Flint-VI-{tag}-{ARCHIVE_FLAVOR}.zip")
}

const MAX_RELEASE_ZIP: u64 = 256 * 1024 * 1024;
/// Everything in the archive, unpacked: the runtimes and the native renderer pass 256 MiB.
const MAX_RELEASE_UNPACKED: u64 = 1024 * 1024 * 1024;
const MAX_RELEASE_MEMBER: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_name: String,
    pub release_url: String,
    pub notes: String,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
    pub checksums_url: Option<String>,
    /// Which release host this came from ("GitHub" or "git.gtahub.st").
    pub source: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub stage: String,
    pub message: String,
    pub bytes: u64,
    pub total: Option<u64>,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    name: Option<String>,
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: String,
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => compare_prerelease(&self.pre, &other.pre),
            })
    }
}

/// Orders two non-empty pre-release strings by SemVer 2.0.0 rule 11.4:
/// dot-separated identifiers are compared left to right, numeric identifiers
/// compare by value (so `beta.2 < beta.10`), numeric identifiers sort below
/// alphanumeric ones, alphanumeric identifiers compare in ASCII order, and
/// when one list is a prefix of the other the shorter list sorts first
/// (`alpha < alpha.1`).
fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut left = a.split('.');
    let mut right = b.split('.');
    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = compare_identifier(x, y);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

fn compare_identifier(a: &str, b: &str) -> Ordering {
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    match (numeric(a), numeric(b)) {
        (true, true) => {
            // Compare by value without parsing, so arbitrarily long numbers
            // cannot overflow. Leading zeros are not valid SemVer, but if a
            // tag has them they are ignored for the value and only break ties,
            // which keeps `Ord` consistent with the derived `Eq`.
            let x = a.trim_start_matches('0');
            let y = b.trim_start_matches('0');
            x.len()
                .cmp(&y.len())
                .then_with(|| x.cmp(y))
                .then_with(|| a.cmp(b))
        }
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    // Build metadata (`+...`) carries no precedence in SemVer, so drop it.
    let stripped = stripped.split_once('+').map_or(stripped, |(v, _)| v);
    let (core, pre) = match stripped.split_once('-') {
        Some((c, p)) => (c, p.to_owned()),
        None => (stripped, String::new()),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    compare_versions(current, latest) == Some(Ordering::Less)
}

pub(crate) fn compare_versions(current: &str, latest: &str) -> Option<Ordering> {
    Some(parse_semver(current)?.cmp(&parse_semver(latest)?))
}

fn parse_checksum(contents: &str, filename: &str) -> Option<String> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next().unwrap_or("").trim_start_matches('*');
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && (name.eq_ignore_ascii_case(filename)
                || Path::new(name)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(filename)))
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn allowed_update_url(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| release_source(&url).is_some())
}

fn release_source(url: &Url) -> Option<Source> {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    match url.host_str()? {
        "api.github.com"
        | "github.com"
        | "objects.githubusercontent.com"
        | "release-assets.githubusercontent.com"
        | "uploads.github.com" => Some(Source::GitHub),
        _ => None,
    }
}

fn allowed_response_url(url: &Url) -> bool {
    release_source(url).is_some()
}

fn allowed_redirect(previous: &[Url], next: &Url) -> bool {
    // The first entry is the original request. Keep reqwest's ten-hop limit.
    if previous.len() > 10 {
        return false;
    }
    if let Some(source) = release_source(next) {
        return previous.last().and_then(release_source) == Some(source);
    }
    false
}

fn http_client(timeout: Duration) -> Result<Client> {
    Client::builder()
        .https_only(true)
        .referer(false)
        .redirect(Policy::custom(|attempt| {
            if allowed_redirect(attempt.previous(), attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("Refusing unexpected or excessive release redirect")
            }
        }))
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .user_agent(format!("Flint-Launcher/{CURRENT_VERSION}"))
        .build()
        .context("Creating HTTP client for updater")
}

/// The old launcher can still be running when the new one starts. Retry
/// cleanup on the next launch, without treating arbitrary .old files as ours.
pub fn cleanup_old_launcher() {
    if let Ok(exe) = std::env::current_exe() {
        cleanup_backup(&append_suffix(&exe, ".old"));
    }
}

fn cleanup_backup(path: &Path) {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.is_file()
        && meta.len() <= MAX_RELEASE_MEMBER
        && let Ok(bytes) = fs::read(path)
        && history::launcher_backup(&bytes)
    {
        let _ = fs::remove_file(path);
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// The latest release from VexFlint/Flint-VI on GitHub.
pub fn check() -> Result<UpdateInfo> {
    check_source(Source::GitHub)
        .map_err(|github| anyhow!("Could not check for updates on GitHub: {github:#}"))
}

fn check_source(source: Source) -> Result<UpdateInfo> {
    history::release(source, None)
}

fn emit_progress(app: &AppHandle, stage: &str, message: impl Into<String>, bytes: u64, total: Option<u64>) {
    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            stage: stage.to_owned(),
            message: message.into(),
            bytes,
            total,
        },
    );
}

// Only for idempotent GETs before a response body or file transaction exists.
fn retry_interrupted_get<T, E: std::error::Error + 'static>(
    send: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    retry_interrupted_get_with(send, std::thread::sleep)
}

fn retry_interrupted_get_with<T, E: std::error::Error + 'static>(
    mut send: impl FnMut() -> Result<T, E>,
    wait: impl FnOnce(Duration),
) -> Result<T, E> {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset};
    let error = match send() {
        Ok(response) => return Ok(response),
        Err(error) => error,
    };
    let mut cause: &(dyn std::error::Error + 'static) = &error;
    loop {
        if let Some(io) = cause.downcast_ref::<std::io::Error>()
            && matches!(io.kind(), BrokenPipe | ConnectionAborted | ConnectionReset)
        {
            // Back off once, then leave any further failure to the source fallback.
            wait(Duration::from_millis(250));
            return send();
        }
        let Some(next) = cause.source() else {
            return Err(error);
        };
        cause = next;
    }
}

fn download_verified_zip(
    app: &AppHandle,
    client: &Client,
    info: &UpdateInfo,
    dir: &Path,
) -> Result<NamedTempFile> {
    let zip_name = asset_name(&format!("v{}", info.latest_version));
    let asset_url = info
        .asset_url
        .as_deref()
        .with_context(|| format!("Release is missing {zip_name}"))?;
    ensure!(
        allowed_update_url(asset_url),
        "Refusing download from an unknown host"
    );

    let checksums_url = info
        .checksums_url
        .as_deref()
        .context("Release is missing SHA256SUMS.txt — cannot verify update integrity")?;
    ensure!(
        allowed_update_url(checksums_url),
        "Refusing checksums from an unknown host"
    );

    emit_progress(
        app,
        "checking",
        format!("Fetching checksums for v{}…", info.latest_version),
        0,
        info.asset_size,
    );
    let sums_resp = retry_interrupted_get(|| client.get(checksums_url).send())
        .context("Downloading SHA256SUMS.txt")?;
    ensure!(
        sums_resp.status().is_success(),
        "SHA256SUMS.txt download returned HTTP {}",
        sums_resp.status()
    );
    let sums_text = history::response_text(sums_resp, 64 * 1024).context("Reading SHA256SUMS.txt")?;
    let expected_hash = parse_checksum(&sums_text, &zip_name)
        .with_context(|| format!("SHA256SUMS.txt did not contain a SHA-256 entry for {zip_name}"))?;

    emit_progress(
        app,
        "downloading",
        format!("Downloading Flint v{}…", info.latest_version),
        0,
        info.asset_size,
    );
    let mut response = retry_interrupted_get(|| client.get(asset_url).send())
        .with_context(|| format!("Downloading {zip_name}"))?;
    ensure!(
        response.status().is_success(),
        "Update download returned HTTP {}",
        response.status()
    );
    ensure!(allowed_response_url(response.url()), "Unexpected download host");
    let total = response.content_length().or(info.asset_size);
    if let Some(len) = total {
        ensure!(len <= MAX_RELEASE_ZIP, "Update archive exceeds size limit");
    }

    let mut temp = NamedTempFile::new_in(dir)
        .or_else(|_| NamedTempFile::new())
        .context("Creating temporary download file")?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let mut last_emit = Instant::now();
    loop {
        let n = response
            .read(&mut buffer)
            .context("Reading update archive")?;
        if n == 0 {
            break;
        }
        downloaded += n as u64;
        ensure!(
            downloaded <= MAX_RELEASE_ZIP,
            "Update archive exceeded size limit"
        );
        hasher.update(&buffer[..n]);
        temp.write_all(&buffer[..n])
            .context("Writing update archive")?;
        if last_emit.elapsed() >= Duration::from_millis(100) {
            emit_progress(
                app,
                "downloading",
                format!("Downloading Flint v{}…", info.latest_version),
                downloaded,
                total,
            );
            last_emit = Instant::now();
        }
    }
    if let Some(expected) = info.asset_size {
        ensure!(downloaded == expected, "Release size differs from the published metadata");
    }
    temp.flush().context("Flushing update archive")?;
    temp.as_file_mut().seek(SeekFrom::Start(0))?;

    emit_progress(
        app,
        "verifying",
        "Verifying SHA-256 checksum…",
        downloaded,
        total,
    );
    verify_checksum(hasher, &zip_name, &expected_hash)?;
    Ok(temp)
}

fn verify_checksum(hasher: Sha256, zip_name: &str, expected_hash: &str) -> Result<()> {
    let actual_hash = format!("{:x}", hasher.finalize());
    ensure!(
        actual_hash.eq_ignore_ascii_case(expected_hash),
        "SHA-256 mismatch for {zip_name}: expected {expected_hash}, got {actual_hash}"
    );
    Ok(())
}

// Restrict shader-pack extraction to an explicit safe allowlist of current and
// planned plain-text declaration extensions (never a denylist that could miss
// shell-handled formats like .msc/.sct/.msix). shader_inventory also requires
// a nonempty, matching DXIL in the same ZIP.
fn update_shader_name(name: &str) -> bool {
    let Some(ext) = crate::pcsetup::shaders::shader_extension(name) else {
        return false;
    };
    !name.bytes().any(|b| b.is_ascii_uppercase())
        && matches!(
            ext,
            "dxil"
                | "views"
                | "interface"
                | "cbvs"
                | "srvs"
                | "tsrvs"
                | "tuavs"
                | "uavs"
                | "samplers"
                | "roots"
                | "bindings"
                | "meta"
                | "manifest"
                | "json"
                | "toml"
                | "txt"
                | "cfg"
        )
}

/// Strip the outer `Flint-VI-v<ver>-{windows,linux-proton}/` folder carried by
/// official release ZIPs while keeping flat archive paths unchanged.
fn strip_release_prefix_str(trimmed: &str) -> &str {
    if let Some((first, rest)) = trimmed.split_once('/')
        && !rest.is_empty()
        && let Some(mid) = first.strip_prefix("Flint-VI-v")
        && let Some(ver) = mid
            .strip_suffix("-windows")
            .or_else(|| mid.strip_suffix("-linux-proton"))
        && !ver.is_empty()
        && ver
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return rest;
    }
    trimmed
}

fn valid_shader_subpath<'a>(mut iter: impl Iterator<Item = Component<'a>>) -> bool {
    let Some(file) = iter.next().and_then(|c| c.as_os_str().to_str()) else {
        return false;
    };
    if file == "nvidia-od" {
        let Some(nested) = iter.next().and_then(|c| c.as_os_str().to_str()) else {
            return false;
        };
        if Path::new(crate::pcsetup::SHADOW_OD).file_name() != Some(nested.as_ref()) {
            return false;
        }
    } else if !update_shader_name(file) {
        return false;
    }
    iter.next().is_none()
}

/// The native renderer's folder, beside the core in a release that carries it:
/// its programs and what has to be said of them.
const NATIVE_FILES: [&str; 9] = [
    "flint-native.exe", "flint-program.exe", "flint_game.dll", "flint-shadermaker.exe", "flint-packtool.exe",
    "README.md", "NOTICE.md", "CREDITS.md", "THIRD-PARTY-LICENSES.txt",
];

fn valid_native_subpath<'a>(mut iter: impl Iterator<Item = Component<'a>>) -> bool {
    iter.next()
        .and_then(|c| c.as_os_str().to_str())
        .is_some_and(|name| NATIVE_FILES.contains(&name))
        && iter.next().is_none()
}

/// Relative path allowed to be extracted from a Flint release archive.
/// Never touches `data/`, `cache/`, optional user runtime DLL folders (`bin/dlss`,
/// `bin/streamline`, `bin/D3D12`, `bin/mfg`), `launcher-config.json`, or game files.
fn allowed_release_entry(raw: &str) -> Option<PathBuf> {
    let normalized = raw.replace('\\', "/");
    let trimmed = strip_release_prefix_str(normalized.trim_start_matches("./"));
    if trimmed.is_empty() || trimmed.ends_with('/') {
        return None;
    }
    let path = Path::new(trimmed);
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_str()?;
                if s.is_empty()
                    || s.ends_with([' ', '.'])
                    || s.contains(':')
                    || s.bytes().any(|b| b < 0x20)
                {
                    return None;
                }
                clean.push(part);
            }
            _ => return None,
        }
    }
    let mut iter = clean.components();
    let first = iter.next()?.as_os_str().to_str()?;
    let second = iter.next();
    match (first, second) {
        (
            "Flint-Launcher.exe"
            | "flint-launcher"
            | "flint-vi.exe"
            | "vodka.exe"
            | "larp.exe"
            | "vodka-launcher.exe"
            | "LICENSE"
            | "README.md"
            | "THIRD-PARTY-NOTICES.md"
            | "ABOUT.md"
            | "VERSION"
            | "CHANGELOG.md",
            None,
        ) => Some(clean),
        ("bin", Some(sub)) => match sub.as_os_str().to_str()? {
            "flint-vi.exe" | "SDL3.dll" | "sdl3-license.txt" if iter.next().is_none() => {
                Some(clean)
            }
            "fsr"
                if matches!(
                    iter.next()?.as_os_str().to_str()?,
                    "amd_fidelityfx_loader_dx12.dll"
                        | "amd_fidelityfx_upscaler_dx12.dll"
                        | "amd_fidelityfx_framegeneration_dx12.dll"
                        | "LICENSE.md"
                ) && iter.next().is_none() =>
            {
                Some(clean)
            }
            // Releases name the folder so that v0.6.0, which has the same files, skips it (release.yml).
            "xess" | "XeSS"
                if matches!(
                    iter.next()?.as_os_str().to_str()?,
                    "libxess.dll"
                        | "libxess_fg.dll"
                        | "libxell.dll"
                        | "LICENSE.txt"
                        | "third-party-programs.txt"
                ) && iter.next().is_none() =>
            {
                Some(clean)
            }
            "shader-replace" if valid_shader_subpath(iter) => Some(clean),
            "native" if valid_native_subpath(clean.components().skip(2)) => Some(clean),
            _ => None,
        },
        ("linux", Some(file))
            if iter.next().is_none()
                && matches!(
                    file.as_os_str().to_str()?,
                    "setup.sh"
                        | "run.sh"
                        | "common.sh"
                        | "bench.sh"
                        | "update.sh"
                        | "screensaver-inhibit.py"
                        | "config.example.env"
                        | "README.md"
                ) =>
        {
            Some(clean)
        }
        // Release documentation: Markdown only, at any depth.
        ("docs", Some(_)) if clean.extension().is_some_and(|ext| ext == "md") => Some(clean),
        ("scripts", Some(file)) if file.as_os_str() == "get-runtimes.ps1" && iter.next().is_none() => {
            Some(clean)
        }
        ("licenses", Some(file))
            if iter.next().is_none()
                && matches!(
                    file.as_os_str().to_str()?,
                    "AMD-FidelityFX-LICENSE.md"
                        | "Archivo-OFL.txt"
                        | "D3D12MA-LICENSE.txt"
                        | "D3D12MA-NOTICES.txt"
                        | "Intel-XeSS-LICENSE.txt"
                        | "Intel-XeSS-third-party-programs.txt"
                        | "NIS-LICENSE.txt"
                        | "Outfit-OFL.txt"
                        | "SDL3-zlib-LICENSE.txt"
                        | "VI-Ultrawide-CREDITS.txt"
                        | "libdeflate-COPYING.txt"
                        | "opus-COPYING.txt"
                ) =>
        {
            Some(clean)
        }
        ("native", Some(_)) if valid_native_subpath(clean.components().skip(1)) => Some(clean),
        ("shader-replace", Some(_)) if valid_shader_subpath(clean.components().skip(1)) => {
            Some(clean)
        }
        _ => None,
    }
}

// Inspect the incoming release, never the running launcher's list: rollback
// and forward updates legitimately have different shader sets. Do not let
// the extraction allowlist silently discard a new kind of declaration.
fn shader_inventory(file: File) -> Result<BTreeSet<PathBuf>> {
    let mut archive = ZipArchive::new(file)?;
    let mut names = BTreeSet::new();
    let mut prefix_seen: Option<&'static str> = None;
    for i in 0..archive.len() {
        let member = archive.by_index_raw(i)?;
        let name = member.name().context("Reading the name of a ZIP entry")?.into_owned();
        let normalized = name.replace('\\', "/");
        let inner = strip_release_prefix_str(normalized.trim_start_matches("./"));
        let shader_prefix = if inner.starts_with("bin/shader-replace/") {
            "bin/shader-replace"
        } else if inner.starts_with("shader-replace/") {
            "shader-replace"
        } else {
            continue;
        };
        if member.is_dir() {
            continue;
        }
        ensure!(
            prefix_seen.is_none_or(|prev| prev == shader_prefix),
            "Conflicting shader-replace directories in archive"
        );
        prefix_seen = Some(shader_prefix);
        let path = allowed_release_entry(&name).with_context(|| {
            format!("Unsupported shader file {inner}. Extract the complete release manually.")
        })?;
        let rel = path.strip_prefix(shader_prefix)?;
        ensure!(
            member.size() != 0 && inner == inner.to_ascii_lowercase(),
            "Invalid shader file {inner}"
        );
        names.insert(rel.to_owned());
    }
    ensure!(!names.is_empty(), "Release is missing shader-replace");
    for name in &names {
        let dxil = Path::new(name.file_name().context("Missing shader name")?).with_extension("dxil");
        ensure!(names.contains(&dxil), "Orphaned shader file {}", name.display());
    }
    Ok(names)
}

// The installation journal has already retired known release files. Move
// remaining pack-shaped files from other versions/forks out of the search
// path, including a no-longer-shipped -Od variant. Keep unknown user files
// recoverable. Failure here or in restart also rolls back the outer journal.
fn restart_with_clean_pack(
    root: &Path,
    incoming: &BTreeSet<PathBuf>,
    restart: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let dir = if root.join("bin/shader-replace").is_dir() {
        root.join("bin/shader-replace")
    } else {
        root.join("shader-replace")
    };
    let mut stale = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let rel = PathBuf::from(entry.file_name());
        let lower = rel.to_string_lossy().to_ascii_lowercase();
        if !incoming.contains(Path::new(&lower))
            && (crate::pcsetup::release_shader_name(&lower)
                || rel.to_str().is_some_and(update_shader_name)
                || lower == ".shader-pack-version")
            && entry.file_type()?.is_file()
        {
            stale.push(rel);
        }
    }
    let od = Path::new(crate::pcsetup::SHADOW_OD);
    if !incoming.contains(od) {
        let parent = dir.join("nvidia-od");
        if parent.try_exists()? {
            let meta = fs::symlink_metadata(&parent)?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(meta.file_attributes() & 0x400 == 0, "Linked nvidia-od directory");
            }
            ensure!(meta.is_dir(), "Invalid nvidia-od directory");
            if dir.join(od).try_exists()? && fs::symlink_metadata(dir.join(od))?.is_file() {
                stale.push(od.to_owned());
            }
        }
    }
    if stale.is_empty() {
        return restart();
    }
    let backup = tempfile::Builder::new()
        .prefix("flint-previous-shaders-")
        .tempdir_in(root)?;
    if stale.iter().any(|p| p == od) {
        fs::create_dir(backup.path().join("nvidia-od"))?;
    }
    let mut moved = Vec::new();
    let result = (|| {
        for rel in &stale {
            fs::rename(dir.join(rel), backup.path().join(rel))
                .with_context(|| format!("Moving stale shader {}", rel.display()))?;
            moved.push(rel);
        }
        restart()
    })();
    if let Err(error) = result {
        let mut failed = false;
        for rel in moved.into_iter().rev() {
            let saved = backup.path().join(rel);
            // Never overwrite an intervening file during recovery.
            if install::move_to_vacant(&saved, &dir.join(rel)).is_err() {
                failed = true;
            }
        }
        if failed {
            bail!("{error:#}. Previous shaders retained in {}", backup.keep().display());
        }
        return Err(error);
    }
    let _ = backup.keep();
    Ok(())
}

#[cfg(test)]
fn apply_archive(archive_file: File, install_dir: &Path) -> Result<(Option<Vec<u8>>, bool)> {
    let package = install::unpack(archive_file, None)?;
    install::apply(package, install_dir, None, |_| Ok(()))
}

// Claim either shutdown or the file transaction under one lock. A separate
// "busy" flag checked only by CloseRequested would race a finishing download.
// The UI thread never waits while the installer is modifying/restoring files.
#[derive(Default)]
struct CloseGate(std::sync::Mutex<bool>);

impl CloseGate {
    fn busy(&self) -> bool {
        matches!(self.0.try_lock(), Err(std::sync::TryLockError::WouldBlock))
    }

    fn begin_close(&self) -> bool {
        match self.0.try_lock() {
            Ok(mut closing) => {
                *closing = true;
                true
            }
            Err(std::sync::TryLockError::WouldBlock) => false,
            Err(std::sync::TryLockError::Poisoned(_)) => true,
        }
    }

    fn begin_install(&self) -> Result<std::sync::MutexGuard<'_, bool>> {
        let closing = self.0.try_lock().map_err(|_| anyhow!("Another update is in progress"))?;
        ensure!(!*closing, "Flint is closing");
        Ok(closing)
    }
}

static CLOSE_GATE: CloseGate = CloseGate(std::sync::Mutex::new(false));

pub(crate) fn begin_file_transaction() -> Result<std::sync::MutexGuard<'static, bool>> {
    CLOSE_GATE.begin_install()
}

pub fn busy() -> bool {
    CLOSE_GATE.busy()
}

pub fn begin_close() -> bool {
    CLOSE_GATE.begin_close()
}

pub(super) fn install_root_from_core(exe: &Path) -> Option<PathBuf> {
    let parent = exe.parent().filter(|dir| dir.is_absolute() && dir.is_dir())?;
    if exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("flint-vi.exe"))
        && parent
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
        && let Some(outer) = parent.parent().filter(|dir| dir.is_absolute() && dir.is_dir())
    {
        return Some(outer.to_owned());
    }
    Some(parent.to_owned())
}

// Forward validation and portable relaunch adapted from pLexiiCoGrapher's #1394.
struct UpdateTarget<'a> {
    base: &'a Path,
    current: &'a Path,
    selected: &'a Path,
    rollback: bool,
}

impl UpdateTarget<'_> {
    fn root(&self) -> Result<PathBuf> {
        let dir = if self.rollback {
            install::rollback_root(self.base, self.current, self.selected)?
        } else if self.selected.as_os_str().is_empty() {
            self.current
                .parent()
                .filter(|dir| dir.is_absolute() && dir.is_dir())
                .context("Could not determine Flint install directory")?
                .to_owned()
        } else {
            ensure!(
                self.selected.file_name().is_some_and(|name| {
                    name.eq_ignore_ascii_case("flint-vi.exe")
                        || name.eq_ignore_ascii_case("vodka.exe")
                        || name.eq_ignore_ascii_case("larp.exe")
                }),
                "Select the Flint executable (flint-vi.exe)"
            );
            crate::config::validate_path("larpExe", self.selected)?;
            install_root_from_core(self.selected)
                .context("Could not determine Flint install directory")?
        };
        Ok(dir.canonicalize()?)
    }

    fn apply(
        &self,
        original_root: &Path,
        package: install::Package,
        launch: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        // Recheck the runner and any saved rollback selection after download.
        // A junction may now resolve to a different, equally valid install.
        ensure!(
            self.root()? == original_root,
            "Could not determine Flint install directory"
        );
        // A different user's portable launcher or an active game/runtime task
        // can hold locks on <root>, the running launcher's folder, or <root>/bin.
        let _installation = crate::instance::lock_install_pair(original_root, self.current)?;
        let bin_dir = original_root.join("bin");
        let _bin_lock = if bin_dir.is_dir()
            && !same_file::is_same_file(&bin_dir, original_root).unwrap_or(false)
            && self.current.parent().is_none_or(|launcher_dir| {
                !same_file::is_same_file(&bin_dir, launcher_dir).unwrap_or(false)
            }) {
            Some(crate::instance::lock_install(&bin_dir)?)
        } else {
            None
        };
        install::apply(package, original_root, Some(self.current), |_| {
            // The journal replaces this exact executable too. Relaunch it so
            // portable paths and renamed launchers retain their .old cleanup.
            // Only its bootstrap may migrate legacy settings.
            launch(self.current)
        })?;
        Ok(())
    }
}

fn download_with_fallback<T>(
    info: UpdateInfo,
    mut download: impl FnMut(&UpdateInfo) -> Result<T>,
) -> Result<(UpdateInfo, T)> {
    let package = download(&info)?;
    Ok((info, package))
}

/// Resolve the selected tag again. Only the official release hosts determine what to install.
pub fn install_and_restart(app: &AppHandle, base: &Path, core_exe: &Path, version: Option<&str>) -> Result<UpdateInfo> {
    let info = match version {
        Some(tag) => history::rollback(tag)?,
        None => check()?,
    };
    if version.is_none() && !info.update_available {
        bail!("Flint v{} is already up to date", info.current_version);
    }

    let current_exe = std::env::current_exe().context("Locating current launcher executable")?;
    let target = UpdateTarget {
        base,
        current: &current_exe,
        selected: core_exe,
        rollback: version.is_some(),
    };
    let install_dir = target.root()?;

    let client = http_client(Duration::from_secs(300))?;
    let download = |info: &UpdateInfo| -> Result<(install::Package, BTreeSet<PathBuf>)> {
        let temp = download_verified_zip(app, &client, info, &install_dir)?;
        let shaders = shader_inventory(temp.reopen()?)?;
        let archive = temp.reopen().context("Reopening downloaded update archive")?;
        let package = install::unpack(archive, version)?;
        package.verify(&format!("v{}", info.latest_version))?;
        Ok((package, shaders))
    };
    let (info, (package, shaders)) = download_with_fallback(info, download)?;

    let transaction = begin_file_transaction()?;
    emit_progress(
        app,
        "installing",
        format!("Installing Flint v{}…", info.latest_version),
        0,
        None,
    );
    crate::save_import::before_update(base, &info.latest_version)
        .context("Backing up saves before installing the update")?;
    target.apply(&install_dir, package, |exe| {
        emit_progress(
            app,
            "restarting",
            format!("Installed v{} - restarting Flint...", info.latest_version),
            0,
            None,
        );
        restart_with_clean_pack(&install_dir, &shaders, || crate::instance::restart(app, exe))
    })?;
    drop(transaction);
    app.exit(0);
    Ok(info)
}

#[cfg(test)]
mod tests {
    #[test]
    fn github_download_rejects_checksum_mismatch() {
        let page = Source::GitHub.page();
        let zip_name = asset_name("v0.5.0");
        let release = UpdateInfo {
            current_version: "0.4.5".into(),
            latest_version: "0.5.0".into(),
            update_available: true,
            release_name: "v0.5.0".into(),
            release_url: format!("{page}/tag/v0.5.0"),
            notes: "notes".into(),
            asset_url: Some(format!("{page}/download/v0.5.0/{zip_name}")),
            asset_size: Some(1234),
            checksums_url: Some(format!("{page}/download/v0.5.0/{CHECKSUMS_NAME}")),
            source: Source::GitHub.name().into(),
        };
        let error = download_with_fallback(release, |_info| {
            let sums = format!("{:x}  {zip_name}", Sha256::digest(b"github archive"));
            let expected = parse_checksum(&sums, &zip_name).unwrap();
            verify_checksum(
                Sha256::new_with_prefix(b"tampered archive"),
                &zip_name,
                &expected,
            )
        })
        .unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("SHA-256 mismatch"));
    }

    #[test]
    fn retry_only_broken_download_connections_once() {
        use std::io::{Error, ErrorKind};
        for (kind, expected) in [
            (ErrorKind::ConnectionReset, 2),
            (ErrorKind::ConnectionAborted, 2),
            (ErrorKind::BrokenPipe, 2),
            (ErrorKind::TimedOut, 1),
            (ErrorKind::PermissionDenied, 1),
            (ErrorKind::ConnectionRefused, 1),
            (ErrorKind::UnexpectedEof, 1),
            (ErrorKind::InvalidData, 1),
        ] {
            let mut calls = 0;
            let mut waits = Vec::new();
            let result = retry_interrupted_get_with(
                || {
                    calls += 1;
                    Err::<(), _>(Error::from(kind))
                },
                |delay| waits.push(delay),
            );
            assert_eq!(result.unwrap_err().kind(), kind);
            assert_eq!(calls, expected);
            assert_eq!(waits, vec![Duration::from_millis(250); expected - 1]);
        }
    }

    #[test]
    fn interrupted_get_returns_the_second_result_without_retrying_again() {
        use std::io::{Error, ErrorKind};
        for second in [Ok(42), Err(ErrorKind::BrokenPipe)] {
            let mut attempts = [Err(ErrorKind::ConnectionReset), second].into_iter();
            let result = retry_interrupted_get_with(
                || attempts.next().unwrap().map_err(Error::from),
                |_| {},
            );
            assert_eq!(result.map_err(|e| e.kind()), second);
            assert_eq!(attempts.len(), 0);
        }
        // HTTP errors arrive as responses. Status and body handling stay outside the retry.
        for status in [200, 403, 503] {
            let response = retry_interrupted_get_with(
                || Ok::<_, Error>(status),
                |_| panic!("unexpected backoff"),
            );
            assert_eq!(response.unwrap(), status);
        }
    }

    #[test]
    fn retry_finds_a_broken_connection_below_wrapping_errors() {
        // reqwest reports a reset as its own error with the io::Error further down the
        // source chain (reqwest -> hyper -> io), so only walking the chain finds it.
        #[derive(Debug)]
        struct Wrapped(Box<dyn std::error::Error + 'static>);
        impl std::fmt::Display for Wrapped {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("error sending request")
            }
        }
        impl std::error::Error for Wrapped {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(self.0.as_ref())
            }
        }
        use std::io::{Error, ErrorKind};
        let nested = |kind| Wrapped(Box::new(Wrapped(Box::new(Error::from(kind)))));
        for (kind, expected) in [(ErrorKind::ConnectionReset, 2), (ErrorKind::TimedOut, 1)] {
            let mut calls = 0;
            let result = retry_interrupted_get(|| {
                calls += 1;
                Err::<(), _>(nested(kind))
            });
            assert!(result.is_err());
            assert_eq!(calls, expected, "{kind:?}");
        }
    }

    #[test]
    fn cleanup_leaves_unrelated_backups_and_runners_untouched() {
        let folder = tempfile::tempdir().unwrap();
        let old = folder.path().join("vodka-launcher.exe.old");
        let runner = b"MZ...VODKA-BUILD-ID:123456789abc-20261212000000;";
        for data in [b"manual backup".as_slice(), runner.as_slice()] {
            fs::write(&old, data).unwrap();
            cleanup_backup(&old);
            assert_eq!(fs::read(&old).unwrap(), data);
        }
        fs::write(&old, [runner.as_slice(), b"launcher-config.json"].concat()).unwrap();
        cleanup_backup(&old);
        assert!(!old.exists());
    }

    #[test]
    fn closing_during_a_download_prevents_late_installation() {
        let gate = CloseGate::default();
        assert!(gate.begin_close());
        assert!(gate.begin_install().is_err());
    }

    #[test]
    fn non_latching_busy_check_leaves_updates_available_after_cancelled_close() {
        let gate = CloseGate::default();
        assert!(!gate.busy());
        // Simulates CloseRequested checking busy() before JS vetoes and flush fails:
        // subsequent file transactions (update/save import) must still succeed.
        let guard = gate.begin_install().unwrap();
        assert!(gate.busy());
        drop(guard);
        assert!(!gate.busy());
        assert!(gate.begin_close());
    }

    #[test]
    fn close_is_blocked_through_install_and_restore_but_released_on_error() {
        let gate = CloseGate::default();
        let failed = (|| -> Result<()> {
            let _guard = gate.begin_install()?;
            assert!(!gate.begin_close());
            assert!(gate.begin_install().is_err());
            assert!(!gate.begin_close());
            bail!("install failure")
        })();
        assert!(failed.is_err());
        assert!(gate.begin_close());
    }

    #[test]
    fn portable_zip_only_updates_known_linux_helpers() {
        for name in ["setup.sh", "run.sh", "common.sh", "README.md"] {
            assert!(super::allowed_release_entry(&format!("linux/{name}")).is_some());
        }
        for path in ["linux/build.sh", "linux/local.env", "linux/run.sh/extra", "linux/../run.sh"] {
            assert!(super::allowed_release_entry(path).is_none());
        }
    }

    #[test]
    fn release_allowlist_accepts_only_named_licenses_in_the_licenses_folder() {
        for name in ["Archivo-OFL.txt", "Outfit-OFL.txt", "NIS-LICENSE.txt"] {
            assert!(allowed_release_entry(&format!("licenses/{name}")).is_some());
            assert!(allowed_release_entry(&format!("licenses/{name}.bak")).is_none());
            assert!(allowed_release_entry(&format!("licenses/extra/{name}")).is_none());
            assert!(allowed_release_entry(name).is_none());
        }
        assert!(allowed_release_entry("licenses/unknown.txt").is_none());
    }

    #[test]
    fn release_allowlist_excludes_win32_aliases() {
        for path in [
            "vodka.exe.",
            "vodka-launcher.exe ",
            "scripts/get-runtimes.ps1:stream",
            "scripts./get-runtimes.ps1",
            "scripts/get-runtimes.ps1.",
            "scripts/NUL",
            "licenses/CONOUT$",
            "scripts/COM1.txt",
            "scripts/.. /vodka.exe",
            "shader-replace/0123456789abcdef.pixel.dxil ",
            "shader-replace/LPT9.dxil",
            "shader-replace/0123456789abcdef.pixel.dxil::$DATA",
            "shader-replace/nvidia-od./191ecaed66eea3b1.compute.dxil",
        ] {
            assert!(allowed_release_entry(path).is_none(), "{path:?}");
        }
        assert!(allowed_release_entry(r".\scripts\get-runtimes.ps1").is_some());
    }

    use super::*;
    use zip::write::SimpleFileOptions;

    fn update_package() -> install::Package {
        let mut zip = zip::ZipWriter::new(tempfile::tempfile().unwrap());
        for name in ["vodka.exe", "vodka-launcher.exe"] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"replacement").unwrap();
        }
        install::unpack(zip.finish().unwrap(), None).unwrap()
    }

    #[test]
    fn update_target_rejects_invalid_or_changed_runners_before_writes() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let current = base.join("launcher.exe");
        let runner = base.join("vodka.exe");
        let other = base.join("other");
        fs::create_dir(&other).unwrap();
        fs::write(&current, b"launcher").unwrap();
        fs::write(&runner, b"original").unwrap();
        fs::write(other.join("game.exe"), b"unrelated").unwrap();
        let target = UpdateTarget { base, current: &current, selected: &runner, rollback: false };
        for path in [
            other.clone(),
            other.join("game.exe"),
            other.join("larp.exe"),
            "vodka.exe".into(),
        ] {
            assert!(UpdateTarget { selected: &path, ..target }.root().is_err());
        }
        let root = target.root().unwrap();
        assert_eq!(root, base.canonicalize().unwrap());
        // A valid runner in a different directory cannot authorize the original destination.
        let changed = other.join("vodka.exe");
        fs::write(&changed, b"other").unwrap();
        let redirected = UpdateTarget { selected: &changed, ..target };
        assert!(redirected.apply(&root, update_package(), |_| panic!()).is_err());
        // Even an unchanged directory loses rollback authorization if the
        // saved external selection disappears while downloading.
        let config = base.join("launcher-config.json");
        let saved = serde_json::json!({"paths": {"larpExe": changed}});
        fs::write(&config, saved.to_string()).unwrap();
        let rollback = UpdateTarget { rollback: true, ..redirected };
        let external = rollback.root().unwrap();
        fs::remove_file(&config).unwrap();
        assert!(rollback.apply(&external, update_package(), |_| panic!()).is_err());
        assert_eq!(fs::read(&changed).unwrap(), b"other");
        assert_eq!(fs::read(&runner).unwrap(), b"original");
        fs::remove_file(&runner).unwrap();
        assert!(target.apply(&root, update_package(), |_| panic!()).is_err());
        assert!(!runner.exists());
        fs::create_dir(&runner).unwrap();
        assert!(target.root().is_err());
        assert_eq!(fs::read(&current).unwrap(), b"launcher");
        assert!(!base.join("vodka-launcher.exe").exists());
    }

    #[test]
    fn shared_install_cannot_be_replaced_while_either_directory_is_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let current = base.join("launcher.exe");
        let runtime = base.join("runtime");
        fs::create_dir(&runtime).unwrap();
        let core = runtime.join("vodka.exe");
        fs::write(&current, b"launcher").unwrap();
        fs::write(&core, b"core").unwrap();
        let target = UpdateTarget { base, current: &current, selected: &core, rollback: false };
        let root = target.root().unwrap();
        for busy in [base, runtime.as_path()] {
            let _playing = crate::instance::lock_install(busy).unwrap();
            let error = target.apply(&root, update_package(), |_| panic!("restarted")).unwrap_err();
            assert!(error.to_string().contains("already in use"));
            assert_eq!(fs::read(&current).unwrap(), b"launcher");
            assert_eq!(fs::read(&core).unwrap(), b"core");
        }
        target.apply(&root, update_package(), |_| {
            assert!(crate::instance::lock_install(base).is_err());
            assert!(crate::instance::lock_install(&runtime).is_err());
            Ok(())
        }).unwrap();
        assert!(crate::instance::lock_install(&runtime).is_ok());
    }

    #[test]
    fn update_target_empty_selection_keeps_renamed_launcher_on_update_and_rollback() {
        for rollback in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let base = dir.path();
            let current = base.join("renamed.exe");
            fs::write(&current, b"launcher").unwrap();
            if rollback {
                fs::write(base.join("vodka.exe"), b"original").unwrap();
            }
            let target = UpdateTarget { base, current: &current, selected: Path::new(""), rollback };
            let root = target.root().unwrap();
            target.apply(&root, update_package(), |exe| {
                assert_eq!(exe, current);
                assert_eq!(fs::read(append_suffix(exe, ".old")).unwrap(), b"launcher");
                assert_eq!(fs::read(exe).unwrap(), b"replacement");
                Ok(())
            }).unwrap();
            assert_eq!(fs::read(base.join("vodka.exe")).unwrap(), b"replacement");
            assert_eq!(fs::read(base.join("vodka-launcher.exe")).unwrap(), b"replacement");
            assert!(!base.join("launcher-config.json").exists());
        }
    }

    #[test]
    fn update_target_portable_restart_leaves_legacy_config_to_bootstrap() {
        for saved in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let base = dir.path();
            let current = base.join("portable.exe");
            let config = base.join("launcher-config.json");
            let runner = base.join("separate/larp.exe");
            let core = runner.with_file_name("vodka.exe");
            let launcher = runner.with_file_name("vodka-launcher.exe");
            fs::create_dir(base.join("separate")).unwrap();
            fs::write(&runner, b"legacy").unwrap();
            fs::write(&current, b"portable").unwrap();
            fs::write(&launcher, b"old launcher").unwrap();
            let mut before = b"\xef\xbb\xbf".to_vec();
            serde_json::to_writer(&mut before, &serde_json::json!({
                "paths": {"larpExe": runner}, "futureSetting": true
            })).unwrap();
            if saved {
                fs::write(&config, &before).unwrap();
            }
            let unchanged = || {
                if saved {
                    assert_eq!(fs::read(&config).unwrap(), before);
                } else {
                    assert!(!config.try_exists().unwrap());
                }
            };
            let target = UpdateTarget { base, current: &current, selected: &runner, rollback: false };
            let root = target.root().unwrap();
            let restart = |exe: &Path| {
                assert_eq!(exe, current);
                assert_eq!(fs::read(exe).unwrap(), b"replacement");
                assert_eq!(fs::read(&core).unwrap(), b"replacement");
                unchanged();
                bail!("synthetic launch failure")
            };
            let error = target.apply(&root, update_package(), restart).unwrap_err();
            assert_eq!(error.to_string(), "synthetic launch failure");
            unchanged();
            assert!(!core.exists());
            assert_eq!(fs::read(&runner).unwrap(), b"legacy");
            assert_eq!(fs::read(&current).unwrap(), b"portable");
            assert_eq!(fs::read(&launcher).unwrap(), b"old launcher");
            assert!(!append_suffix(&current, ".old").exists());
            target.apply(&root, update_package(), |exe| {
                assert_eq!(exe, current);
                Ok(())
            }).unwrap();
            unchanged();
        }
    }

    #[test]
    fn semver_ordering_handles_v_prefix_and_prereleases() {
        assert!(is_newer("0.1.1", "0.2.0"));
        assert!(is_newer("0.1.1", "v0.2.0"));
        assert!(is_newer("0.2.9", "0.2.10"));
        assert!(is_newer("0.2.0-beta.1", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(!is_newer("0.2.0", "0.2.0-rc.1"));
        assert!(!is_newer("0.2.0", "not-a-version"));
    }

    #[test]
    fn prerelease_numbers_compare_by_value() {
        assert!(is_newer("0.6.0-beta.2", "0.6.0-beta.10"));
        assert!(!is_newer("0.6.0-beta.10", "0.6.0-beta.2"));
        assert!(is_newer("0.6.0-rc.9", "0.6.0-rc.11"));
        assert!(is_newer("1.0.0-1", "1.0.0-2"));
        assert!(is_newer("1.0.0-9", "1.0.0-10"));
        assert!(!is_newer("0.6.0-beta.10", "0.6.0-beta.10"));
        // Longer than u64 can hold: still compared by value, no overflow.
        assert!(is_newer(
            "1.0.0-alpha.99999999999999999999998",
            "1.0.0-alpha.99999999999999999999999"
        ));
    }

    #[test]
    fn prerelease_ordering_follows_semver_spec_example() {
        // The precedence chain from SemVer 2.0.0, section 11.4.
        let chain = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
        ];
        for (i, older) in chain.iter().enumerate() {
            for newer in &chain[i + 1..] {
                assert!(
                    is_newer(older, newer),
                    "{newer} should be newer than {older}"
                );
                assert!(
                    !is_newer(newer, older),
                    "{older} should not be newer than {newer}"
                );
            }
        }
    }

    #[test]
    fn build_metadata_is_ignored_for_ordering() {
        assert!(!is_newer("0.6.0", "0.6.0+build.5"));
        assert!(!is_newer("0.6.0+build.5", "0.6.0"));
        assert!(is_newer("0.6.0-beta.2+abc", "0.6.0-beta.10+abc"));
        assert!(is_newer("0.5.5+win64", "v0.6.0"));
    }

    #[test]
    fn parses_sha256sums_lines() {
        let zip_name = asset_name("v0.5.3");
        let hash = "6d8e088e9e26c112fccf49f4655b974637f537947412da59fe8942ec71a720ae";
        let text = format!("# release sums\n{hash}  {zip_name}\n");
        assert_eq!(parse_checksum(&text, &zip_name).as_deref(), Some(hash));
        let star = format!("{} *dist/{zip_name}\n", hash.to_uppercase());
        assert_eq!(parse_checksum(&star, &zip_name).as_deref(), Some(hash));
        assert_eq!(parse_checksum(&format!("badhash  {zip_name}"), &zip_name), None);
    }

    #[test]
    fn incomplete_release_does_not_touch_installed_files() {
        for (core, launcher) in [
            (None, Some("launcher")),
            (Some(""), Some("launcher")),
            (Some("new"), Some("")),
            (Some("new"), None),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let exe = dir.path().join("vodka.exe");
            let readme = dir.path().join("README.md");
            fs::write(&exe, b"installed").unwrap();
            fs::write(&readme, b"original").unwrap();
            let zip = tempfile::tempfile().unwrap();
            let mut writer = zip::ZipWriter::new(zip);
            let options = SimpleFileOptions::default();
            writer.start_file("README.md", options).unwrap();
            writer.write_all(b"update").unwrap();
            if let Some(bytes) = launcher {
                writer.start_file("vodka-launcher.exe", options).unwrap();
                writer.write_all(bytes.as_bytes()).unwrap();
            }
            if let Some(bytes) = core {
                writer.start_file("vodka.exe", options).unwrap();
                writer.write_all(bytes.as_bytes()).unwrap();
            }
            assert!(apply_archive(writer.finish().unwrap(), dir.path()).is_err());
            assert_eq!(fs::read(&exe).unwrap(), b"installed");
            assert_eq!(fs::read(&readme).unwrap(), b"original");
        }
    }

    #[test]
    fn corrupt_late_zip_member_leaves_the_installed_release_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let core = dir.path().join("vodka.exe");
        fs::write(&core, b"installed").unwrap();
        let mut writer = zip::ZipWriter::new(tempfile::tempfile().unwrap());
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for name in [
            "vodka.exe",
            "vodka-launcher.exe",
            "scripts/get-runtimes.ps1",
        ] {
            writer.start_file(name, options).unwrap();
            writer.write_all(b"complete").unwrap();
        }
        let mut zip = ZipArchive::new(writer.finish().unwrap()).unwrap();
        let offset = zip.by_index(2).unwrap().data_start().unwrap();
        let mut file = zip.into_inner();
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(b"partial").unwrap();
        let err = apply_archive(file, dir.path()).unwrap_err();
        assert!(err.to_string().contains("get-runtimes.ps1"));
        assert_eq!(fs::read(core).unwrap(), b"installed");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn legacy_core_archive_still_installs() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = zip::ZipWriter::new(tempfile::tempfile().unwrap());
        writer.start_file("larp.exe", SimpleFileOptions::default()).unwrap();
        writer.write_all(b"legacy").unwrap();
        let (launcher, migrated) = apply_archive(writer.finish().unwrap(), dir.path()).unwrap();
        assert!(launcher.is_none() && !migrated);
        assert_eq!(fs::read(dir.path().join("larp.exe")).unwrap(), b"legacy");
    }

    #[test]
    fn incoming_inventory_rejects_orphaned_empty_and_unsupported_shader_members() {
        let inventory = |names: &[&str], bytes: &[u8]| {
            let mut zip = zip::ZipWriter::new(tempfile::tempfile().unwrap());
            for name in names {
                zip.start_file(format!("shader-replace/{name}"), SimpleFileOptions::default()).unwrap();
                zip.write_all(bytes).unwrap();
            }
            shader_inventory(zip.finish().unwrap())
        };
        let shader = "191ecaed66eea3b1.compute.dxil";
        let sidecar = "191ecaed66eea3b1.compute.views";
        let od = crate::pcsetup::SHADOW_OD;
        assert!(inventory(&[], b"").is_err());
        assert!(inventory(&[shader], b"").is_err());
        assert!(inventory(&[sidecar], b"view").is_err());
        assert!(inventory(&[od], b"guard").is_err());
        assert!(inventory(&[shader, "191ecaed66eea3b1.compute.new"], b"data").is_err());
        let future = "191ecaed66eea3b1.compute.samplers";
        assert!(inventory(&[future], b"data").is_err());
        assert!(inventory(&[shader, "191ecaed66eea3b1.pixel.meta"], b"data").is_err());
        assert_eq!(inventory(&[shader, future], b"data").unwrap().len(), 2);
        assert_eq!(inventory(&[od, sidecar, shader], b"data").unwrap().len(), 3);
    }

    #[test]
    fn future_sidecars_keep_the_strict_audit_and_reject_unsafe_names() {
        assert!(!crate::pcsetup::release_shader_name("0123456789abcdef.compute.meta"));
        for ext in [
            "bak", "tmp", "old", "new", "exe", "dll", "bat", "cmd", "lnk", "vbs", "scr",
            "com", "msi", "pif", "reg", "sh", "py", "js", "ps1", "hlsl", "dxil.bak",
            "a", "abcdefghijklm", "meta2", "Meta", "meta ", "meta::$DATA", "méta",
        ] {
            let path = format!("shader-replace/0123456789abcdef.compute.{ext}");
            assert!(allowed_release_entry(&path).is_none(), "{path}");
        }
        for name in [
            "0123456789ABCDEF.compute.meta", "0123456789abcdef.unknown.meta",
            "custom.compute.meta", "../0123456789abcdef.compute.meta",
            "nvidia-od/0123456789abcdef.compute.meta",
        ] {
            assert!(allowed_release_entry(&format!("shader-replace/{name}")).is_none(), "{name}");
        }
    }

    #[test]
    fn future_sidecars_install_roll_back_and_retire_with_the_incoming_pack() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let current = root.join("vodka-launcher.exe");
        fs::write(&current, b"launcher").unwrap();
        let shader = "shader-replace/0123456789abcdef.compute.dxil";
        let sidecar = "shader-replace/0123456789abcdef.compute.meta";
        let apply = |include: bool, fail: bool| {
            let mut zip = zip::ZipWriter::new(tempfile::tempfile().unwrap());
            for name in ["vodka-launcher.exe", "vodka.exe", shader]
                .into_iter()
                .chain(include.then_some(sidecar))
            {
                zip.start_file(name, SimpleFileOptions::default()).unwrap();
                zip.write_all(name.as_bytes()).unwrap();
            }
            let file = zip.finish().unwrap();
            let inventory = shader_inventory(file.try_clone().unwrap()).unwrap();
            let package = install::unpack(file, None).unwrap();
            install::apply(package, root, Some(&current), |_| {
                restart_with_clean_pack(root, &inventory, || {
                    assert_eq!(root.join(sidecar).exists(), include);
                    ensure!(!fail, "restart failed");
                    Ok(())
                })
            })
        };
        assert!(apply(true, true).unwrap_err().to_string().contains("restart failed"));
        assert!(!root.join(sidecar).exists());
        apply(true, false).unwrap();
        assert_eq!(fs::read(root.join(sidecar)).unwrap(), sidecar.as_bytes());
        fs::remove_file(append_suffix(&current, ".old")).unwrap();
        assert!(apply(false, true).unwrap_err().to_string().contains("restart failed"));
        assert_eq!(fs::read(root.join(sidecar)).unwrap(), sidecar.as_bytes());
        apply(false, false).unwrap();
        assert!(!root.join(sidecar).exists());
        assert!(root.join(shader).is_file());
    }

    #[test]
    fn restart_failure_restores_mixed_pack_then_retry_quarantines_only_stale_members() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let dir = root.join("shader-replace");
        fs::create_dir_all(dir.join("nvidia-od")).unwrap();
        let stale = [
            "0123456789abcdef.pixel.dxil",
            "0123456789abcdef.pixel.views",
            "2dc364df5d3278b8.compute.srvs",
            crate::pcsetup::SHADOW_OD,
            ".shader-pack-version",
        ];
        let current = root.join("vodka-launcher.exe");
        let new = "2dc364df5d3278b8.compute.dxil";
        for name in stale.into_iter().chain([new, "custom.dxil", "notes.txt"]) {
            fs::write(dir.join(name), name).unwrap();
        }
        fs::write(&current, b"original launcher").unwrap();
        fs::write(root.join("vodka.exe"), b"original core").unwrap();
        let attempt = |fail: bool| {
            let mut zip = zip::ZipWriter::new(tempfile::tempfile().unwrap());
            for name in ["vodka-launcher.exe", "vodka.exe", &format!("shader-replace/{new}")] {
                zip.start_file(name, SimpleFileOptions::default()).unwrap();
                zip.write_all(b"new").unwrap();
            }
            let file = zip.finish().unwrap();
            let inventory = shader_inventory(file.try_clone().unwrap()).unwrap();
            let package = install::unpack(file, None).unwrap();
            install::apply(package, root, Some(&current), |_| {
                restart_with_clean_pack(root, &inventory, || {
                    assert_eq!(fs::read(dir.join(new))?, b"new");
                    assert!(stale.iter().all(|name| !dir.join(name).exists()));
                    ensure!(!fail, "restart failed");
                    Ok(())
                })
            })
        };
        assert!(attempt(true).unwrap_err().to_string().contains("restart failed"));
        for name in stale.into_iter().chain([new]) {
            assert_eq!(fs::read(dir.join(name)).unwrap(), name.as_bytes());
        }
        assert_eq!(fs::read(root.join("vodka.exe")).unwrap(), b"original core");
        attempt(false).unwrap();
        assert!(stale.iter().all(|name| !dir.join(name).exists()));
        for name in ["custom.dxil", "notes.txt"] {
            assert_eq!(fs::read(dir.join(name)).unwrap(), name.as_bytes());
        }
        let backup = fs::read_dir(root).unwrap().flatten().find(|e| {
            e.file_name().to_string_lossy().starts_with("flint-previous-shaders-")
        }).unwrap();
        assert_eq!(fs::read(backup.path().join(stale[0])).unwrap(), stale[0].as_bytes());
    }

    #[test]
    fn the_xess_folder_is_updated_under_the_name_that_v060_skips_too() {
        for path in ["bin/xess/libxess.dll", "bin/XeSS/libxess.dll", "bin/XeSS/LICENSE.txt"] {
            assert_eq!(allowed_release_entry(path), Some(PathBuf::from(path)));
        }
        assert_eq!(allowed_release_entry("bin/XeSS/other.dll"), None);
        let workflow = include_str!("../../../.github/workflows/release.yml");
        assert!(workflow.contains("dist-runtimes/xess \"dist/Flint-VI-${TAG}-windows/bin/XeSS\""));
    }

    #[test]
    fn the_native_folder_is_updated_beside_either_core_and_nothing_else_in_it() {
        for folder in ["native", "bin/native"] {
            for name in NATIVE_FILES {
                let path = format!("{folder}/{name}");
                assert_eq!(allowed_release_entry(&path), Some(PathBuf::from(&path)));
            }
            for other in ["larp.exe", "data/x", "vodka-native.exe", "flint-program.exe/x", "../flint-program.exe", "", "render.pack"] {
                let path = format!("{folder}/{other}");
                assert_eq!(allowed_release_entry(&path), None, "{path}");
            }
            assert_eq!(allowed_release_entry(folder), None);
        }
    }

    #[test]
    fn other_projects_cannot_supply_updates() {
        assert!(allowed_update_url(Source::GitHub.api()));
        for origin in [
            "https://git.gtahub.st/ClemEsBot1/vodka-continued/releases",
            "https://git.gtahub.st/api/v1/repos/ClemEsBot1/vodka-continued/releases",
            "https://lucia.st/git/ClemEsBot1/vodka-continued/",
            "https://git.vodka.build", "https://download.vodka.build", "https://codefloe.com",
        ] {
            assert!(!allowed_update_url(origin), "{origin}");
            assert!(!allowed_redirect(&[url(Source::GitHub.api())], &url(origin)), "{origin}");
        }
    }

    #[test]
    fn release_docs_and_scripts_are_refreshed_but_user_files_are_not() {
        let allowed = |rel: &str| {
            allowed_release_entry(&format!("Flint-VI-v0.5.3-{ARCHIVE_FLAVOR}/{rel}"))
        };
        for rel in ["docs/TODO.md", "docs/development/testing.md"] {
            assert_eq!(allowed(rel).as_deref(), Some(Path::new(rel)), "{rel}");
        }
        for rel in [
            "docs/launchers/Install-Flint-VI.bat",
            "docs/../launcher-config.json",
            "docs/../../evil.md",
            "data/save.md",
            "bin/dlss/nvngx_dlss.dll",
            "launcher-config.json",
        ] {
            assert_eq!(allowed(rel), None, "{rel}");
        }
    }

    #[test]
    fn flint_vi_nested_release_zip_updates_root_and_bin_while_preserving_user_runtimes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let bin = root.join("bin");
        let shaders = bin.join("shader-replace");
        let fsr = bin.join("fsr");
        let dlss = bin.join("dlss");
        fs::create_dir_all(&shaders).unwrap();
        fs::create_dir_all(&fsr).unwrap();
        fs::create_dir_all(&dlss).unwrap();
        fs::create_dir_all(root.join("linux")).unwrap();

        let launcher_name = if cfg!(target_os = "linux") {
            "flint-launcher"
        } else {
            "Flint-Launcher.exe"
        };
        let current = root.join(launcher_name);
        let core = bin.join("flint-vi.exe");
        fs::write(&current, b"old launcher").unwrap();
        fs::write(&core, b"old core").unwrap();
        fs::write(fsr.join("amd_fidelityfx_denoiser_dx12.dll"), b"redstone").unwrap();
        fs::write(dlss.join("nvngx_dlss.dll"), b"dlss").unwrap();
        fs::write(shaders.join("adc5c689b0552cc2.mesh.dxil"), b"retired").unwrap();

        let target = UpdateTarget {
            base: root,
            current: &current,
            selected: &core,
            rollback: false,
        };
        let resolved_root = target.root().unwrap();
        assert_eq!(resolved_root, root.canonicalize().unwrap());

        let prefix = format!("Flint-VI-v0.5.3-{ARCHIVE_FLAVOR}");
        let mut zw = zip::ZipWriter::new(tempfile::tempfile().unwrap());
        let opts = SimpleFileOptions::default();
        for (rel, data) in [
            (launcher_name, b"new launcher".as_slice()),
            ("bin/flint-vi.exe", b"new flint core"),
            ("bin/fsr/amd_fidelityfx_loader_dx12.dll", b"new loader"),
            ("bin/shader-replace/0123456789abcdef.pixel.dxil", b"new shader"),
            ("linux/run.sh", b"#!/usr/bin/env bash\n"),
            ("VERSION", b"v0.5.3\n"),
        ] {
            zw.start_file(format!("{prefix}/{rel}"), opts).unwrap();
            zw.write_all(data).unwrap();
        }
        let zip_file = zw.finish().unwrap();
        let inventory = shader_inventory(zip_file.try_clone().unwrap()).unwrap();
        assert!(inventory.contains(Path::new("0123456789abcdef.pixel.dxil")));

        // An active lock on <root>/bin must block the update before touching files.
        {
            let _playing = crate::instance::lock_install(&bin).unwrap();
            let pkg = install::unpack(zip_file.try_clone().unwrap(), None).unwrap();
            let err = target.apply(&resolved_root, pkg, |_| panic!("restarted")).unwrap_err();
            assert!(err.to_string().contains("already in use"));
            assert_eq!(fs::read(&core).unwrap(), b"old core");
        }

        let pkg = install::unpack(zip_file, None).unwrap();
        target
            .apply(&resolved_root, pkg, |exe| {
                assert_eq!(exe, current);
                restart_with_clean_pack(&resolved_root, &inventory, || Ok(()))
            })
            .unwrap();

        assert_eq!(fs::read(&current).unwrap(), b"new launcher");
        assert_eq!(fs::read(&core).unwrap(), b"new flint core");
        assert_eq!(
            fs::read(fsr.join("amd_fidelityfx_loader_dx12.dll")).unwrap(),
            b"new loader"
        );
        // User-downloaded optional runtimes stay untouched.
        assert_eq!(
            fs::read(fsr.join("amd_fidelityfx_denoiser_dx12.dll")).unwrap(),
            b"redstone"
        );
        assert_eq!(fs::read(dlss.join("nvngx_dlss.dll")).unwrap(), b"dlss");
        assert!(!shaders.join("adc5c689b0552cc2.mesh.dxil").exists());
        assert_eq!(
            fs::read(shaders.join("0123456789abcdef.pixel.dxil")).unwrap(),
            b"new shader"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&current).unwrap().permissions().mode() & 0o777, 0o755);
            assert_eq!(
                fs::metadata(root.join("linux/run.sh")).unwrap().permissions().mode() & 0o777,
                0o755
            );
        }
    }

    #[test]
    fn promoted_sidecars_install_restore_on_failure_and_retire_on_downgrade() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let stem = "shader-replace/2dc364df5d3278b8.compute";
        let sidecars = ["cbvs", "srvs", "tsrvs", "tuavs"].map(|ext| format!("{stem}.{ext}"));
        let package = |promoted: bool| {
            let mut zip = zip::ZipWriter::new(tempfile::tempfile().unwrap());
            let mut add = |name: &str| {
                zip.start_file(name, SimpleFileOptions::default()).unwrap();
                zip.write_all(name.as_bytes()).unwrap();
            };
            add("vodka.exe");
            add("vodka-launcher.exe");
            add(&format!("{stem}.dxil"));
            if promoted {
                for name in &sidecars {
                    assert!(allowed_release_entry(name).is_some());
                    assert!(allowed_release_entry(&format!("{name}.bak")).is_none());
                    add(name);
                }
            }
            install::unpack(zip.finish().unwrap(), None).unwrap()
        };
        install::apply(package(true), root, None, |_| Ok(())).unwrap();
        for name in &sidecars {
            assert_eq!(fs::read(root.join(name)).unwrap(), name.as_bytes());
        }
        let current = root.join("vodka-launcher.exe");
        fs::write(&current, b"running launcher").unwrap();
        let failed = install::apply(package(false), root, Some(&current), |_| {
            assert!(sidecars.iter().all(|name| !root.join(name).exists()));
            anyhow::bail!("restart failed")
        });
        assert!(failed.unwrap_err().to_string().contains("restart failed"));
        for name in &sidecars {
            assert_eq!(fs::read(root.join(name)).unwrap(), name.as_bytes());
        }
        install::apply(package(false), root, None, |_| Ok(())).unwrap();
        assert!(sidecars.iter().all(|name| !root.join(name).exists()));
        assert!(root.join(format!("{stem}.dxil")).is_file());
    }

    #[test]
    fn archive_extraction_updates_release_files_and_preserves_user_data() {
        let dir = tempfile::tempdir().unwrap();
        let shaders = dir.path().join("shader-replace");
        fs::create_dir(&shaders).unwrap();
        let retired = ["adc5c689b0552cc2.mesh.dxil", "adc5c689b0552cc2.mesh.views", "adc5c689b0552cc2.mesh.interface"];
        let custom = ["notes.txt", "custom.dxil", "0123456789abcdef.pixel.dxil.bak", "not-a-valid-hash.pixel.dxil"];
        for name in retired.into_iter().chain(custom) {
            fs::write(shaders.join(name), b"old").unwrap();
        }
        let data_dir = dir.path().join("data");
        fs::create_dir_all(&data_dir).unwrap();
        let save_file = data_dir.join("settings.ini");
        fs::write(&save_file, b"heat_haze=off\n").unwrap();

        let zip_path = dir.path().join("release.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            zw.start_file("vodka.exe", opts).unwrap();
            zw.write_all(b"NEW-VODKA-CORE").unwrap();
            zw.start_file("vodka-launcher.exe", opts).unwrap();
            zw.write_all(b"NEW-LAUNCHER").unwrap();
            zw.start_file("shader-replace/0123456789abcdef.pixel.dxil", opts)
                .unwrap();
            zw.write_all(b"SHADER").unwrap();
            // Disallowed entries (traversal and user data) must be ignored.
            zw.start_file("../escape.txt", opts).unwrap();
            zw.write_all(b"NOPE").unwrap();
            zw.start_file("data/settings.ini", opts).unwrap();
            zw.write_all(b"OVERWRITE").unwrap();
            zw.finish().unwrap();
        }

        let (launcher, installed_vodka) =
            apply_archive(File::open(&zip_path).unwrap(), dir.path()).unwrap();
        assert!(installed_vodka);
        assert_eq!(launcher.as_deref(), Some(b"NEW-LAUNCHER".as_slice()));
        assert_eq!(fs::read(dir.path().join("vodka.exe")).unwrap(), b"NEW-VODKA-CORE");
        assert_eq!(
            fs::read(dir.path().join("shader-replace/0123456789abcdef.pixel.dxil")).unwrap(),
            b"SHADER"
        );
        // User data untouched!
        for name in custom {
            assert_eq!(fs::read(shaders.join(name)).unwrap(), b"old", "{name}");
        }
        for name in retired {
            assert!(!shaders.join(name).exists(), "{name}");
        }
        assert_eq!(fs::read(&save_file).unwrap(), b"heat_haze=off\n");
        assert!(!dir.path().parent().unwrap().join("escape.txt").exists());
    }

    #[test]
    fn allowed_github_hosts_rejects_untrusted_urls() {
        assert!(allowed_update_url(
            "https://github.com/VexFlint/Flint-VI/releases/download/v0.5.0/Flint-VI-v0.5.0-windows.zip"
        ));
        assert!(allowed_update_url(
            "https://objects.githubusercontent.com/abc/Flint-VI-v0.5.0-windows.zip"
        ));
        assert!(!allowed_update_url("http://github.com/VexFlint/Flint-VI"));
        assert!(!allowed_update_url(
            "https://git.gtahub.st/attachments/0b5a598c-ceb8-453a-b96b-795148bcf850"
        ));
        assert!(!allowed_update_url("https://git.gtahub.st.evil.example/x.zip"));
        assert!(!allowed_update_url("https://evil.example.com/vodka-win64.zip"));
    }

    fn url(value: &str) -> Url {
        Url::parse(value).unwrap()
    }

    #[test]
    fn github_redirects_check_each_hop_and_stop_at_ten() {
        let github = url(
            "https://github.com/VexFlint/Flint-VI/releases/download/v0.5.0/Flint-VI-v0.5.0-windows.zip",
        );
        let cdn = url("https://release-assets.githubusercontent.com/asset?sig=test");
        assert!(allowed_redirect(std::slice::from_ref(&github), &cdn));
        assert!(allowed_redirect(&vec![github.clone(); 10], &cdn));
        assert!(!allowed_redirect(&vec![github.clone(); 11], &cdn));
        let previous = [github, cdn];
        for target in [
            "http://objects.githubusercontent.com/asset",
            "https://objects.githubusercontent.com.evil.example/asset",
            "https://user:pass@github.com/asset",
            "https://evil.example/asset",
            "https://lucia.st/git/skuza/vodka/v0.7.7/16108/SHA256SUMS.txt",
        ] {
            assert!(!allowed_redirect(&previous, &url(target)), "{target}");
            assert!(!allowed_response_url(&url(target)), "{target}");
        }
        assert!(allowed_redirect(
            &previous,
            &url("https://objects.githubusercontent.com/asset")
        ));
    }
}
