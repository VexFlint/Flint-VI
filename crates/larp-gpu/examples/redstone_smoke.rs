//! Step 1 of the AMD Ray Regeneration (FSR Redstone) work, v0.5.1: does AMD's
//! denoiser load and make its reflections context on this host?
//!
//! A standalone program, not part of the game: it makes its own D3D12 device,
//! loads `amd_fidelityfx_loader_dx12.dll` from the folder `LARP_FSR_PATH` names
//! (the denoiser DLL must sit beside it), asks the loader which denoiser
//! versions it offers, and creates ONE context for the indirect specular
//! signal (the reflections, as PengVIn's `setup/rr/denoiser.cpp` does). It
//! dispatches nothing. Its point is to show whether the compute pipelines of
//! the denoiser (WMMA FP8 on RDNA4) are accepted by the D3D12 layer under
//! Proton (vkd3d-proton). Read the vkd3d-proton log beside its output.
//!
//! Off unless `LARP_FSR_RR=1`. Exit code: 0 created, 1 failed, 2 not asked.
//!
//! The API is the public one of the FidelityFX SDK 2.4.0 headers
//! (`ffx_api.h`, `dx12/ffx_api_dx12.h`, `ffx_denoiser.h`); nothing of AMD's is
//! linked.

#[cfg(windows)]
fn main() {
    std::process::exit(imp::run());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("redstone_smoke runs on Windows (or under Proton) only");
    std::process::exit(2);
}

#[cfg(windows)]
mod imp {
    use std::ffi::{CStr, c_void};

    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    use windows::core::Interface;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};

    /// `FFX_API_CREATE_CONTEXT_DESC_TYPE_DENOISER` (`ffx_denoiser.h`): the
    /// effect id 0x0005_0000 and sub id 0x01.
    const CREATE_DENOISER: u64 = 0x0005_0001;
    const CREATE_BACKEND_DX12: u64 = 0x0000_0002;
    const QUERY_GET_VERSIONS: u64 = 4;
    /// `FFX_DENOISER_VERSION`: 1.2.1 as `(major << 22) | (minor << 12) | patch`.
    const DENOISER_VERSION: u32 = (1 << 22) | (2 << 12) | 1;
    /// `FFX_DENOISER_SIGNAL_INDIRECT_SPECULAR`.
    const SIGNAL_INDIRECT_SPECULAR: u32 = 1 << 5;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Header {
        kind: u64,
        next: *mut Header,
    }

    #[repr(C)]
    struct BackendDx12 {
        header: Header,
        device: *mut c_void,
    }

    #[repr(C)]
    struct GetVersions {
        header: Header,
        create_desc_type: u64,
        device: *mut c_void,
        count: *mut u64,
        ids: *mut u64,
        names: *mut *const u8,
    }

    /// `ffxCreateContextDescDenoiser`.
    #[repr(C)]
    struct CreateDenoiser {
        header: Header,
        version: u32,
        max_render_width: u32,
        max_render_height: u32,
        signal_flags: u32,
        checkerboard_signal_flags: u32,
        flags: u32,
    }
    const _: () = assert!(std::mem::size_of::<CreateDenoiser>() == 40);
    const _: () = assert!(std::mem::size_of::<BackendDx12>() == 24);

    type Create = unsafe extern "C" fn(*mut *mut c_void, *mut Header, *const c_void) -> u32;
    type Destroy = unsafe extern "C" fn(*mut *mut c_void, *const c_void) -> u32;
    type Query = unsafe extern "C" fn(*mut *mut c_void, *mut Header) -> u32;

    /// To stdout and, when `LARP_SMOKE_LOG` names a file, appended there too
    /// (Proton does not always hand a console program's stdout back).
    fn say(line: &str) {
        println!("[redstone-smoke] {line}");
        if let Ok(path) = std::env::var("LARP_SMOKE_LOG") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(f, "[redstone-smoke] {line}");
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn export(module: *mut c_void, name: &CStr) -> Result<usize, String> {
        // SAFETY: a loaded module and a terminated name.
        match unsafe { GetProcAddress(module, name.as_ptr().cast()) } {
            Some(f) => Ok(f as usize),
            None => Err(format!("the loader has no {}", name.to_string_lossy())),
        }
    }

    pub fn run() -> i32 {
        if std::env::var("LARP_FSR_RR").as_deref() != Ok("1") {
            say("LARP_FSR_RR=1 not set: nothing to do");
            return 2;
        }
        match smoke() {
            Ok(()) => 0,
            Err(e) => {
                say(&format!("FAILED: {e}"));
                1
            }
        }
    }

    fn smoke() -> Result<(), String> {
        // The adapter, named, so the log says what it ran on.
        // SAFETY: plain DXGI/D3D12 creation calls.
        let (adapter, device) = unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(|e| format!("CreateDXGIFactory1: {e}"))?;
            let adapter = factory.EnumAdapters1(0).map_err(|e| format!("EnumAdapters1(0): {e}"))?;
            let desc = adapter.GetDesc1().map_err(|e| format!("GetDesc1: {e}"))?;
            let name = String::from_utf16_lossy(&desc.Description);
            say(&format!(
                "adapter 0: {} (vendor {:#06x}, device {:#06x})",
                name.trim_end_matches('\0'),
                desc.VendorId,
                desc.DeviceId
            ));
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).map_err(|e| format!("D3D12CreateDevice: {e}"))?;
            (adapter, device.ok_or("D3D12CreateDevice returned no device")?)
        };
        let _ = &adapter;
        say("D3D12 device created");

        let folder = std::env::var("LARP_FSR_PATH")
            .ok()
            .filter(|p| !p.trim().is_empty())
            .ok_or("LARP_FSR_PATH unset (the folder of amd_fidelityfx_loader_dx12.dll and the denoiser)")?;
        let path = format!(r"{}\amd_fidelityfx_loader_dx12.dll", folder.trim_end_matches(['\\', '/']));
        let w = wide(&path);
        // SAFETY: a terminated path; the altered search finds the effect
        // libraries beside the loader.
        let module = unsafe { LoadLibraryExW(w.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        if module.is_null() {
            return Err(format!("no FidelityFX loader at {path}"));
        }
        say(&format!("loaded {path}"));
        // SAFETY: the loader's exports, of these signatures (`ffx_api.h`).
        let (create, destroy, query) = unsafe {
            (
                std::mem::transmute::<usize, Create>(export(module, c"ffxCreateContext")?),
                std::mem::transmute::<usize, Destroy>(export(module, c"ffxDestroyContext")?),
                std::mem::transmute::<usize, Query>(export(module, c"ffxQuery")?),
            )
        };

        // Which denoiser versions does the loader offer? Empty = it never
        // found the provider (a path problem, not a shader one).
        let raw = device.as_raw();
        let mut count = 0u64;
        let mut q = GetVersions {
            header: Header { kind: QUERY_GET_VERSIONS, next: std::ptr::null_mut() },
            create_desc_type: CREATE_DENOISER,
            device: raw,
            count: &mut count,
            ids: std::ptr::null_mut(),
            names: std::ptr::null_mut(),
        };
        // SAFETY: a context-less query that writes the count.
        let r = unsafe { query(std::ptr::null_mut(), &mut q.header) };
        say(&format!("query denoiser versions: code {r}, count {count}"));
        if r != 0 || count == 0 {
            return Err(format!("the loader offers no denoiser (query code {r}, count {count}): provider not found"));
        }
        let mut ids = vec![0u64; count as usize];
        let mut names = vec![std::ptr::null::<u8>(); count as usize];
        q.ids = ids.as_mut_ptr();
        q.names = names.as_mut_ptr();
        // SAFETY: arrays of `count` entries, as the first call said.
        let r = unsafe { query(std::ptr::null_mut(), &mut q.header) };
        if r == 0 {
            for (id, name) in ids.iter().zip(&names) {
                let text = if name.is_null() {
                    "?".to_owned()
                } else {
                    // SAFETY: a terminated string the runtime keeps.
                    unsafe { CStr::from_ptr(name.cast()) }.to_string_lossy().into_owned()
                };
                say(&format!("  denoiser version {id:#x} = {text}"));
            }
        }

        // ONE context: the reflections (indirect specular). Nothing is dispatched.
        let (width, height) = (1920u32, 1080u32);
        let mut backend = BackendDx12 { header: Header { kind: CREATE_BACKEND_DX12, next: std::ptr::null_mut() }, device: raw };
        let mut desc = CreateDenoiser {
            header: Header { kind: CREATE_DENOISER, next: &mut backend.header },
            version: DENOISER_VERSION,
            max_render_width: width,
            max_render_height: height,
            signal_flags: SIGNAL_INDIRECT_SPECULAR,
            checkerboard_signal_flags: 0,
            flags: 0,
        };
        let mut context: *mut c_void = std::ptr::null_mut();
        say(&format!("ffxCreateContext(denoiser, indirect specular, {width}x{height}) ..."));
        let started = std::time::Instant::now();
        // SAFETY: a creation chain of the SDK's layout, with no allocator.
        let r = unsafe { create(&mut context, &mut desc.header, std::ptr::null()) };
        say(&format!("ffxCreateContext returned {r} in {:.2}s, context {:?}", started.elapsed().as_secs_f32(), context));
        if r != 0 || context.is_null() {
            return Err(format!("ffxCreateContext returned {r} (context null: {})", context.is_null()));
        }
        // SAFETY: the context just made.
        let r = unsafe { destroy(&mut context, std::ptr::null()) };
        say(&format!("ffxDestroyContext returned {r}"));
        say("OK: the reflections context was created (no dispatch was made)");
        Ok(())
    }
}
