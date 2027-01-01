// VODKA Continued, 2026-12-28. Apply the desktop's NVIDIA package policy to Play native (ciborg900 #448).
// VODKA Continued, 2026-12-28. Check standalone generation choices against the installed SDK.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! The files of others that the port needs, fetched from those who make them (`MAKE.cmd`): Microsoft's Direct3D runtime,
//! NVIDIA's DLSS and Streamline, AMD FSR and Intel XeSS. None of them comes with the port. Only the packages below are fetched, over https and from these
//! addresses, and a file is put in its place only if it is, byte for byte, the one the port was tested with.

use std::io::Write;
use std::path::Path;

use windows_sys::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest,
};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

use crate::{Result, at, put};

/// A file out of a package: its name there, where it goes below `bin`, and the SHA-256 of what it must be.
struct Wanted(&'static str, &'static str, &'static str);

impl Wanted {
    /// A license: nothing runs without the others, everything without these.
    fn is_text(&self) -> bool {
        self.1.ends_with(".txt")
    }
}

struct Package {
    /// What `MAKE.cmd` calls it.
    name: &'static str,
    says: &'static str,
    host: &'static str,
    source: Source,
    files: &'static [Wanted],
}

// Installed separately by the launcher, outside the Streamline archive.
const DLSS_RR: (&str, &str) = (
    "dlss/nvngx_dlssd.dll",
    "b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee",
);

/// Ray Regeneration for Radeon RX 9000: a download of its own in the launcher, from the same commit as the "amd" package.
const FSR_RR: (&str, &str) = (
    "fsr/amd_fidelityfx_denoiser_dx12.dll",
    "4ca5182d5c8a855441e0c82673716e4776f9afcfadfdb4225d2fc6113b0f853c",
);

enum Source {
    Archive(&'static str, Option<&'static str>),
    Files(&'static str),
}

const PACKAGES: [Package; 4] = [
    Package {
        name: "amd",
        says: "AMD FidelityFX 2.4.0",
        host: "github.com",
        source: Source::Files("/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin"),
        files: &[
            Wanted("amd_fidelityfx_loader_dx12.dll", "fsr/amd_fidelityfx_loader_dx12.dll", "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb"),
            Wanted("amd_fidelityfx_upscaler_dx12.dll", "fsr/amd_fidelityfx_upscaler_dx12.dll", "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace"),
            Wanted("amd_fidelityfx_framegeneration_dx12.dll", "fsr/amd_fidelityfx_framegeneration_dx12.dll", "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6"),
        ],
    },
    Package {
        name: "intel",
        says: "Intel XeSS 3.0.2",
        host: "github.com",
        source: Source::Archive("/intel/xess/releases/download/v3.0.2/XeSS_SDK_3.0.2.zip", Some("88b8a373f30e33f3558a77a93e634f11b8132fc3047ea1a8edeead32b8471990")),
        files: &[
            Wanted("bin/libxess.dll", "xess/libxess.dll", "251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7"),
            Wanted("bin/libxess_fg.dll", "xess/libxess_fg.dll", "ec5e0c65e075570c6ede72618bb666d0be0c2e10b2ea9762c0fe8cb8e375ab27"),
            Wanted("bin/libxell.dll", "xess/libxell.dll", "d2030dcd694fda8f2ec7e044b13e6db8f0b56d4ba9113a5efad334e3f3ded8c7"),
            Wanted("LICENSE.txt", "xess/LICENSE.txt", "784be42c39a4a4d03cf85d88e15e59d75828fca773ce45b8dbfffbd7eaf208df"),
        ],
    },
    Package {
        name: "direct3d",
        says: "Microsoft's Direct3D 12 runtime 1.620.2 (34 MB)",
        host: "www.nuget.org",
        source: Source::Archive("/api/v2/package/Microsoft.Direct3D.D3D12/1.620.2", None),
        files: &[
            Wanted("build/native/bin/x64/D3D12Core.dll", "D3D12/D3D12Core.dll", "70a6d47d335b4a15180544c01a35b84474522a369dc582d85fe057313a3aeaa0"),
            Wanted("LICENSE.txt", "D3D12/LICENSE.txt", "c30b054818f141f016901bbb6260069bed3bdb0ee30bbad52f389258ec1a50af"),
        ],
    },
    Package {
        name: "nvidia",
        says: "NVIDIA's DLSS, frame generation and Reflex: Streamline 2.14.16 (263 MB)",
        host: "github.com",
        source: Source::Archive("/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip", None),
        files: &[
            // (DLSS itself is asked without Streamline: of that only frame generation and Reflex are loaded, `streamline.rs`.)
            Wanted("bin/x64/nvngx_dlss.dll", "dlss/nvngx_dlss.dll", "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e"),
            Wanted("bin/x64/nvngx_dlssg.dll", "streamline/nvngx_dlssg.dll", "8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7"),
            Wanted("bin/x64/sl.common.dll", "streamline/sl.common.dll", "38eea3b4209afc455636ea372b5933d65fcc13becec6c84d101dcfc4d8648f75"),
            Wanted("bin/x64/sl.dlss_g.dll", "streamline/sl.dlss_g.dll", "3ed9538df724993bea8a050195a6a78b9c8c8a566d5b05ade477aab3c390e90f"),
            Wanted("bin/x64/sl.interposer.dll", "streamline/sl.interposer.dll", "b1d7395aebd7b9722841d64dcf7433680020b6a8e421f851c16d5ba0c2182edf"),
            Wanted("bin/x64/sl.pcl.dll", "streamline/sl.pcl.dll", "5698c38e722318681f215c9fe68e45b9bedd51378acc699d8eee26e961e57770"),
            Wanted("bin/x64/sl.reflex.dll", "streamline/sl.reflex.dll", "443577e869352436ff7ec8f4d9c90418d3e95368436ce219261e0f4f07a38122"),
            Wanted("bin/x64/nvngx_dlss.license.txt", "streamline/nvngx_dlss.license.txt", "3027f23ca5a46dd9cb8183fbd522983a86f64d7daac5982912bf9f214671f294"),
            Wanted("bin/x64/reflex.license.txt", "streamline/reflex.license.txt", "ebf83c07fb3b2939908c3795d887afde3161c89a28ba391724efc784ce1bdabe"),
            Wanted("license.txt", "streamline/license.txt", "7b6f23e7d6f3ad6292f9308d2b42cdc3d82ae4e9b2abb55f230279d83bedd43d"),
        ],
    },
];

fn package(name: &str) -> Result<&'static Package> {
    PACKAGES.iter().find(|p| p.name == name).ok_or_else(|| format!("There is no package {name}."))
}

fn sha256(data: &[u8]) -> String {
    let mut out = [0u8; 32];
    let Ok(len) = u32::try_from(data.len()) else { return String::new() };
    // SAFETY: the input and the output are as long as said; the handle is one of Windows' own that needs no opening.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, data.as_ptr(), len, out.as_mut_ptr(), 32) };
    if status != 0 {
        return String::new();
    }
    out.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether all of package `name` is below `bin`. The Direct3D runtime has to be the very one: `flint-vi-native.exe` says which it wants, and Windows
/// starts no other. Require the reviewed versions for the optional runtime files too.
pub fn there(bin: &Path, name: &str) -> Result<bool> {
    // The optional helpers are installed by scripts/get-runtimes.ps1. Do
    // not implicitly download, copy or load one just because it is present.
    let files = installed_files(name)?;
    Ok(files.iter().all(|w| {
        let Ok(file) = std::fs::File::open(bin.join(w.1)) else {
            return name != "dlss-int8" && w.is_text();
        };
        verified(file, w.2)
    }))
}

fn installed_files(name: &str) -> Result<&'static [Wanted]> {
    Ok(match name {
        "mfg" => &[
            Wanted("", "mfg/MFGUnlocker.dll", "9e2173a119684b0352f3390cd762905239ffcc23ad52b1011949700c5d1e8fa7"),
        ],
        "dlss-int8" => &[
            Wanted("", "dlss-int8/dlssg_sm86.dll", "898190fe1521027cd6b3a2a881a2558a993be7dbf9c94ec90c6128e36f634a56"),
            Wanted("", "dlss-int8/dlssg_sm86/backend/sm86_backend.dll", "2e73ff16db16cf75bd9aecfdbe918520c112db4595572602bab0be311e472fdb"),
            Wanted("", "dlss-int8/dlssg_sm86/kernels/fg_kernels.dll", "1b98a185873edefbfac0fbc2874b1da85289b84c963d340f87c7cc5e7eaff7b3"),
            Wanted("", "dlss-int8/dlssg_sm86/runtime/nvngx_dlssg.dll", "cadee1aa6db3907babdc3285da2aebc4553d92b89c38ba3eae8abd8bba1bea72"),
            Wanted("", "dlss-int8/dlssg_sm86/sr/nvngx_dlss.dll", "858ccff96360c3098db9264cd6f13d04a027e09b6ce7ad5bbc297570e824b4f2"),
            Wanted("", "dlss-int8/dlssg_sm86/sr/sr_kernels.dll", "da77fb2ee39137145545511b68a179c85942b32615ddc615dcc4807a9c48801c"),
            Wanted("", "dlss-int8/dlssg_sm86/rr/nvngx_dlssd.dll", "8be37e0da7a04852a84e45315f7d231ca59a3c3c71f6b4ea9680e883966b3cbf"),
            Wanted("", "dlss-int8/dlssg_sm86/rr/rr_kernels.dll", "66450c1e516c8341323adb95eb4b872b8165ee6bec0edc0c7919368c94d4cc7a"),
            Wanted("", "dlss-int8/THIRD_PARTY_NOTICES.txt", "4963071aad4988b4b2323a35eb36ae0fbb23faba3d50be03cf0d85313f5206b9"),
        ],
        _ => package(name)?.files,
    })
}

// The largest pinned runtime file is under 80 MiB. Limit both the initial
// allocation and the read in case an installed file grows during validation.
const MAX_RUNTIME_BYTES: u64 = 128 << 20;

fn verified(file: std::fs::File, expected: &str) -> bool {
    verified_bytes(file, expected).is_some()
}

fn verified_bytes(file: std::fs::File, expected: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let info = file.metadata().ok()?;
    if !info.is_file() || !runtime_size(info.len()) {
        return None;
    }
    let mut data = Vec::new();
    data.try_reserve_exact(info.len() as usize + 1).ok()?;
    file.take(info.len() + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 == info.len() && sha256(&data) == expected).then_some(data)
}

fn runtime_size(len: u64) -> bool {
    (1..=MAX_RUNTIME_BYTES).contains(&len)
}

// Optional local installs only. The unsigned compatibility model must never
// be staged in a directory that NGX searches.
const NR: [(&str, &str); 2] = [
    ("dlss/nvngx_dlssnr.dll", "2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f"),
    ("dlss-nr-compat/nvngx_dlssnr.dll", "cdfa6c1ec784867182164c7836f324f087b5c9f374d0c9fe46f54999feabf3ed"),
];

fn stage_optional(source: &Path, bin: &Path, relative: &str, digest: &str) -> Result<()> {
    let Ok(bytes) = std::fs::read(source.join(relative)) else { return Ok(()) };
    if bytes.len() > u32::MAX as usize || sha256(&bytes) != digest {
        return Ok(());
    }
    let to = bin.join(relative);
    std::fs::create_dir_all(to.parent().expect("package subdirectory")).map_err(at(&to))?;
    put(&to, |new| std::fs::write(new, &bytes).map_err(at(new)))
}

/// Play can add just Ray Reconstruction or Ray Regeneration to an already verified generation.
pub fn stage(source: &Path, bin: &Path, name: &str) -> Result<()> {
    let files = if matches!(name, "dlss-rr" | "fsr-rr") { &[][..] } else { installed_files(name)? };
    stage_files(source, bin, name, files, if matches!(name, "amd" | "fsr-rr") { FSR_RR } else { DLSS_RR })
}

fn stage_files(source: &Path, bin: &Path, name: &str, files: &[Wanted], rr: (&str, &str)) -> Result<()> {
    // Optional separate runtime, pinned to the launcher's Latewarp 310.7 package.
    const WARP: Wanted = Wanted("", "dlss/nvngx_latewarp.dll", "4cd075c1602458f731480db39c8c84965fb15c36e77c5ecc3304a6c199a893d2");
    let optional = (name == "nvidia" && source.join(WARP.1).try_exists().map_err(at(source))?).then_some(&WARP);
    for Wanted(_, relative, digest) in files.iter().chain(optional) {
        let path = source.join(relative);
        // (An installation of VODKA's keeps some licenses elsewhere, or none beside files the player fetched.)
        if name != "dlss-int8" && relative.ends_with(".txt") && !path.exists() {
            continue;
        }
        stage_file(&path, &bin.join(relative), digest)?;
    }
    if matches!(name, "nvidia" | "dlss-rr" | "amd" | "fsr-rr") {
        let path = source.join(rr.0);
        if path.is_file() && stage_file(&path, &bin.join(rr.0), rr.1).is_err() {
            eprintln!("Warning: could not verify or stage {}. Skipping it.", rr.0);
        }
    }
    if name == "nvidia" {
        for (relative, digest) in NR {
            stage_optional(source, bin, relative, digest)?;
        }
    }
    Ok(())
}

fn stage_file(path: &Path, to: &Path, digest: &str) -> Result<()> {
    let file = std::fs::File::open(path).map_err(at(path))?;
    let bytes = verified_bytes(file, digest).ok_or_else(|| format!("{} is not the pinned file", path.display()))?;
    std::fs::create_dir_all(to.parent().expect("package subdirectory")).map_err(at(to))?;
    put(to, |new| std::fs::write(new, &bytes).map_err(at(new)))
}

/// Fetches package `name` and puts its files below `bin`. A file with one of their names that is another one is kept as `<name>.before`.
pub fn fetch(bin: &Path, name: &str) -> Result<()> {
    let package = package(name)?;
    if there(bin, name)? && package.files.iter().all(|w| bin.join(w.1).is_file()) {
        println!("  {}: there already", package.says);
        return Ok(());
    }
    println!("  {}", package.says);
    let download = |path: &str| {
        println!("    from https://{}{path}", package.host);
        get(package.host, path)
    };
    enum Download {
        Archive(Vec<u8>),
        Files(&'static str),
    }
    let source = match package.source {
        Source::Archive(path, pin) => {
            let data = download(path)?;
            if pin.is_some_and(|expected| sha256(&data) != expected) {
                return Err(format!("{path} is not the pinned archive."));
            }
            Download::Archive(data)
        }
        Source::Files(base) => Download::Files(base),
    };
    // All of them are looked at before the first is written.
    let mut files = Vec::new();
    for Wanted(from, to, sha) in package.files {
        let one = match &source {
            Download::Archive(data) => unzip(data, from).ok_or_else(|| format!("{from} is not in what came from {}.", package.host))?,
            Download::Files(base) => download(&format!("{base}/{from}"))?,
        };
        if sha256(&one) != *sha {
            return Err(format!("{from} from {} is not the file it should be. Nothing was changed.", package.host));
        }
        files.push((bin.join(to), one));
    }
    for (to, one) in files {
        std::fs::create_dir_all(to.parent().expect("a folder below bin")).map_err(at(&to))?;
        if let Ok(old) = std::fs::read(&to) {
            if old == one {
                continue;
            }
            let mut before = to.clone().into_os_string();
            before.push(".before");
            std::fs::rename(&to, &before).map_err(at(&to))?;
        }
        put(&to, |new| std::fs::write(new, &one).map_err(at(new)))?;
    }
    println!("    done, every file checked");
    Ok(())
}

/// One of Windows' handles for a request, closed with it.
struct Handle(*mut std::ffi::c_void);
impl Handle {
    fn of(raw: *mut std::ffi::c_void) -> Result<Handle> {
        if raw.is_null() { Err(last()) } else { Ok(Handle(raw)) }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle of WinHTTP's that nobody else closes.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn last() -> String {
    format!("The download did not work (Windows says {}). Is this PC online?", std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// `https://<host><path>`, whole. (Windows' own client: its certificates and its proxy, and it follows no way from https to http.)
fn get(host: &str, path: &str) -> Result<Vec<u8>> {
    let ok = |done: i32| if done == 0 { Err(last()) } else { Ok(()) };
    let (agent, host, get, path) = (wide("shadermaker"), wide(host), wide("GET"), wide(path));
    // SAFETY: every text ends in a nought and lives through its call, every handle until the end, and buffers are as long as said.
    unsafe {
        let session = Handle::of(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0))?;
        let connection = Handle::of(WinHttpConnect(session.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = Handle::of(WinHttpOpenRequest(connection.0, get.as_ptr(), path.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        ok(WinHttpSendRequest(request.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0))?;
        ok(WinHttpReceiveResponse(request.0, std::ptr::null_mut()))?;
        let number = |what: u32| {
            let (mut value, mut size) = (0u32, 4u32);
            let done = WinHttpQueryHeaders(request.0, what | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), (&raw mut value).cast(), &mut size, std::ptr::null_mut());
            (done != 0).then_some(value)
        };
        match number(WINHTTP_QUERY_STATUS_CODE) {
            Some(200) => {}
            other => return Err(format!("The download did not work: the server answered {}.", other.unwrap_or(0))),
        }
        let size = number(WINHTTP_QUERY_CONTENT_LENGTH).unwrap_or(0) as usize;
        let mut data = Vec::with_capacity(size.min(1 << 30));
        let mut piece = vec![0u8; 1 << 20];
        let mut said = 0;
        loop {
            let mut n = 0u32;
            ok(WinHttpReadData(request.0, piece.as_mut_ptr().cast(), piece.len() as u32, &mut n))?;
            if n == 0 {
                break;
            }
            data.extend_from_slice(&piece[..n as usize]);
            if data.len() >> 20 != said {
                said = data.len() >> 20;
                print!("\r    {said} of {} MB   ", size >> 20);
                let _ = std::io::stdout().flush();
            }
        }
        println!();
        if size != 0 && data.len() != size {
            return Err("The download broke off. Start again.".to_owned());
        }
        Ok(data)
    }
}

/// The file `name` of the zip archive `data`.
fn unzip(data: &[u8], name: &str) -> Option<Vec<u8>> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize);
    let u32_at = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize);
    // The list stands at the end, and behind it where it begins.
    let end = memchr::memmem::rfind(data, b"PK\x05\x06")?;
    let (count, mut at) = (u16_at(end + 10)?, u32_at(end + 16)?);
    for _ in 0..count {
        if data.get(at..at + 4)? != b"PK\x01\x02" {
            return None;
        }
        let (how, packed, size) = (u16_at(at + 10)?, u32_at(at + 20)?, u32_at(at + 24)?);
        let (names, extra, comment, head) = (u16_at(at + 28)?, u16_at(at + 30)?, u16_at(at + 32)?, u32_at(at + 42)?);
        if data.get(at + 46..at + 46 + names)? == name.as_bytes() {
            let from = head + 30 + u16_at(head + 26)? + u16_at(head + 28)?;
            let packed = data.get(from..from.checked_add(packed)?)?;
            if how == 0 {
                return Some(packed.to_vec());
            }
            if how != 8 || size > 1 << 30 {
                return None;
            }
            let mut out = vec![0; size];
            let mut state = zlib_rs::Inflate::new(false, 15);
            let status = state.decompress(packed, &mut out, zlib_rs::InflateFlush::Finish).ok()?;
            return (status == zlib_rs::Status::StreamEnd && state.total_out() as usize == size).then_some(out);
        }
        at += 46 + names + extra + comment;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_packages_stage_both_upscaling_and_generation() {
        let libraries = |name| package(name).unwrap().files.iter().filter(|w| !w.is_text()).map(|w| w.1).collect::<Vec<_>>();
        assert_eq!(libraries("amd"), [
            "fsr/amd_fidelityfx_loader_dx12.dll", "fsr/amd_fidelityfx_upscaler_dx12.dll", "fsr/amd_fidelityfx_framegeneration_dx12.dll",
        ]);
        assert_eq!(libraries("intel"), ["xess/libxess.dll", "xess/libxess_fg.dll", "xess/libxell.dll"]);
    }

    #[test]
    fn nvidia_stages_only_verified_optional_ray_reconstruction() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("shadermaker-rr-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let sdk = root.join("sdk");
        let bin = root.join("generation");
        fs::create_dir_all(sdk.join("dlss")).unwrap();
        let sr = "dlss/nvngx_dlss.dll";
        let files = [Wanted("", sr, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")];
        fs::write(sdk.join(sr), b"abc").unwrap();
        let rr = DLSS_RR.0;
        let pin = sha256(b"verified fixture");
        let stage_nvidia = || stage_files(&sdk, &bin, "nvidia", &files, (rr, &pin)).unwrap();

        stage_nvidia();
        assert!(!bin.join(rr).exists());
        fs::write(sdk.join(rr), b"unverified").unwrap();
        stage_nvidia();
        assert!(!bin.join(rr).exists());
        assert_eq!(fs::read(bin.join(sr)).unwrap(), b"abc");
        fs::write(sdk.join(rr), b"verified fixture").unwrap();
        stage_nvidia();
        assert_eq!(fs::read(bin.join(rr)).unwrap(), b"verified fixture");
        assert!(!bin.join(rr).with_extension("new").exists());

        fs::write(sdk.join(rr), b"unverified").unwrap();
        stage(&sdk, &bin, "dlss-rr").unwrap();
        assert_eq!(fs::read(bin.join(rr)).unwrap(), b"verified fixture");
        fs::write(sdk.join(sr), b"unverified").unwrap();
        assert!(stage_files(&sdk, &bin, "nvidia", &files, DLSS_RR).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn amd_stages_ray_regeneration_only_when_it_is_there_and_verified() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("shadermaker-fsr-rr-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let (sdk, bin) = (root.join("sdk"), root.join("generation"));
        fs::create_dir_all(sdk.join("fsr")).unwrap();
        let pin = sha256(b"verified fixture");
        for name in ["amd", "fsr-rr"] {
            let stage_it = || stage_files(&sdk, &bin, name, &[], (FSR_RR.0, &pin)).unwrap();
            stage_it();
            assert!(!bin.join(FSR_RR.0).exists());
            fs::write(sdk.join(FSR_RR.0), b"unverified").unwrap();
            stage_it();
            assert!(!bin.join(FSR_RR.0).exists());
            // The real pin does not take the fixture either.
            fs::write(sdk.join(FSR_RR.0), b"verified fixture").unwrap();
            stage(&sdk, &bin, "fsr-rr").unwrap();
            assert!(!bin.join(FSR_RR.0).exists());
            stage_it();
            assert_eq!(fs::read(bin.join(FSR_RR.0)).unwrap(), b"verified fixture");
            fs::remove_file(bin.join(FSR_RR.0)).unwrap();
            fs::remove_file(sdk.join(FSR_RR.0)).unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn optional_models_are_pinned_and_stay_in_their_own_directories() {
        let root = std::env::temp_dir().join(format!("nr-stage-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        let bin = root.join("bin");
        for (relative, digest) in NR {
            stage_optional(&root, &bin, relative, digest).unwrap();
            assert!(!bin.join(relative).exists());
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, relative.as_bytes()).unwrap();
            stage_optional(&root, &bin, relative, digest).unwrap();
            assert!(!bin.join(relative).exists());
            stage_optional(&root, &bin, relative, &sha256(relative.as_bytes())).unwrap();
        }
        for (relative, _) in NR {
            assert_eq!(std::fs::read(bin.join(relative)).unwrap(), relative.as_bytes());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn runtime_files_are_bounded_before_reading_or_hashing() {
        assert!(!runtime_size(0));
        assert!(runtime_size(1));
        assert!(runtime_size(MAX_RUNTIME_BYTES));
        assert!(!runtime_size(MAX_RUNTIME_BYTES + 1));
        assert!(!runtime_size(u64::from(u32::MAX) + 1));
        assert!(!runtime_size(u64::MAX));
    }

    #[test]
    fn a_file_is_known_by_its_sha256() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn a_file_comes_out_of_an_archive_whole_or_not_at_all() {
        // Two files: `a` as it is, `b` deflated ("hello hello hello hello").
        let packed = [0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x57, 0xC8, 0x40, 0x27, 0x01];
        let (mut zip, mut list): (Vec<u8>, Vec<u8>) = Default::default();
        for (name, how, body, size) in [("a", 0u16, &b"as it is"[..], 8u32), ("b", 8, &packed[..], 23)] {
            let head = zip.len() as u32;
            zip.extend(b"PK\x03\x04");
            zip.extend([0; 22]);
            zip.extend([1, 0, 0, 0]);
            zip.extend(name.bytes());
            zip.extend(body);
            list.extend(b"PK\x01\x02");
            list.extend([0; 6]);
            list.extend(how.to_le_bytes());
            list.extend([0; 8]);
            list.extend((body.len() as u32).to_le_bytes());
            list.extend(size.to_le_bytes());
            list.extend([1, 0]);
            list.extend([0; 12]);
            list.extend(head.to_le_bytes());
            list.extend(name.bytes());
        }
        let at = zip.len() as u32;
        zip.extend(&list);
        zip.extend(b"PK\x05\x06");
        zip.extend([0; 6]);
        zip.extend([2, 0]);
        zip.extend((list.len() as u32).to_le_bytes());
        zip.extend(at.to_le_bytes());
        zip.extend([0; 2]);
        assert_eq!(unzip(&zip, "a").unwrap(), b"as it is");
        assert_eq!(unzip(&zip, "b").unwrap(), b"hello hello hello hello");
        assert!(unzip(&zip, "c").is_none());
        assert!(unzip(&zip[..zip.len() - 30], "a").is_none());
        assert!(unzip(b"PK", "a").is_none());
    }
}
