//! Step 1 of the AMD Ray Regeneration (FSR Redstone) work, v0.5.2: does AMD's
//! denoiser load, create its reflections context, and dispatch one frame on
//! this host?
//!
//! A standalone program, not part of the game: it makes its own D3D12 device,
//! command queue/allocator/list, and minimal synthetic input textures, loads
//! `amd_fidelityfx_loader_dx12.dll` from the folder `LARP_FSR_PATH` names
//! (the denoiser DLL must sit beside it), asks the loader which denoiser
//! versions it offers, creates ONE context for the indirect specular signal
//! (reflections), records ONE `ffxDispatch`, executes the list, and waits for
//! the GPU fence. Its point is to show whether the compute pipelines of the
//! denoiser (WMMA FP8 on RDNA4) are accepted and compiled by vkd3d-proton
//! without shader compilation errors. Read the vkd3d-proton log beside its
//! output.
//!
//! Off unless `LARP_FSR_RR=1`. Exit code: 0 dispatch + GPU wait OK, 1 failed,
//! 2 not asked.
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
    use std::mem::ManuallyDrop;

    use larp_gpu::ffx::{self, Header, Resource};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_DESC, D3D12_FENCE_FLAG_NONE, D3D12_HEAP_FLAG_NONE,
        D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_TYPE_UPLOAD, D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
        D3D12_RESOURCE_BARRIER, D3D12_RESOURCE_BARRIER_0, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
        D3D12_RESOURCE_BARRIER_FLAG_NONE, D3D12_RESOURCE_BARRIER_TYPE_TRANSITION, D3D12_RESOURCE_DESC,
        D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST,
        D3D12_RESOURCE_STATE_GENERIC_READ, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATES, D3D12_RESOURCE_TRANSITION_BARRIER,
        D3D12_TEXTURE_COPY_LOCATION, D3D12_TEXTURE_COPY_LOCATION_0, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_LAYOUT_ROW_MAJOR, D3D12_TEXTURE_LAYOUT_UNKNOWN,
        D3D12CreateDevice, ID3D12CommandAllocator, ID3D12CommandQueue, ID3D12Device, ID3D12Fence,
        ID3D12GraphicsCommandList, ID3D12Resource,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
    use windows::core::Interface;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};

    /// `FFX_API_CREATE_CONTEXT_DESC_TYPE_DENOISER` (`ffx_denoiser.h`).
    const CREATE_DENOISER: u64 = 0x0005_0001;
    /// `FFX_API_DISPATCH_DESC_TYPE_DENOISER` (`ffx_denoiser.h`).
    const DISPATCH_DENOISER: u64 = 0x0005_0041;
    /// `FFX_API_DISPATCH_DESC_TYPE_DENOISER_INDIRECT_SPECULAR` (`ffx_denoiser.h`).
    const DISPATCH_INDIRECT_SPECULAR: u64 = 0x0005_0048;
    /// `FFX_DENOISER_VERSION`: 1.2.1 as `(major << 22) | (minor << 12) | patch`.
    const DENOISER_VERSION: u32 = (1 << 22) | (2 << 12) | 1;
    /// `FFX_DENOISER_SIGNAL_INDIRECT_SPECULAR`.
    const SIGNAL_INDIRECT_SPECULAR: u32 = 1 << 5;
    /// `FFX_DENOISER_DISPATCH_RESET` and `FFX_DENOISER_DISPATCH_NON_ENCODED_ALBEDO`.
    const DISPATCH_RESET: u32 = 1 << 0;
    const DISPATCH_NON_ENCODED_ALBEDO: u32 = 1 << 1;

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

    /// `FfxApiDenoiserSignal`.
    #[repr(C)]
    struct DenoiserSignal {
        input: Resource,
        output: Resource,
        checkerboard_origin: u32,
    }

    /// `ffxDispatchDescDenoiserIndirectSpecular`.
    #[repr(C)]
    struct DispatchIndirectSpecular {
        header: Header,
        signal: DenoiserSignal,
    }

    /// `ffxDispatchDescDenoiser`.
    #[repr(C)]
    struct DispatchDenoiser {
        header: Header,
        command_list: *mut c_void,
        linear_depth: Resource,
        motion_vectors: Resource,
        normals: Resource,
        specular_albedo: Resource,
        diffuse_albedo: Resource,
        motion_vector_scale: [f32; 3],
        jitter_offsets: [f32; 2],
        camera_position_delta: [f32; 3],
        view: [[f32; 4]; 4],
        projection: [[f32; 4]; 4],
        linear_depth_bounds: [f32; 2],
        render_size: [u32; 2],
        frame_index: u32,
        flags: u32,
    }

    const _: () = {
        assert!(std::mem::size_of::<CreateDenoiser>() == 40);
        assert!(std::mem::size_of::<BackendDx12>() == 24);
        assert!(std::mem::size_of::<DispatchIndirectSpecular>() == 120);
        assert!(std::mem::offset_of!(DispatchIndirectSpecular, signal) == 16);
        assert!(std::mem::offset_of!(DispatchIndirectSpecular, signal) + std::mem::offset_of!(DenoiserSignal, output) == 64);
        assert!(
            std::mem::offset_of!(DispatchIndirectSpecular, signal)
                + std::mem::offset_of!(DenoiserSignal, checkerboard_origin)
                == 112
        );
        assert!(std::mem::size_of::<DispatchDenoiser>() == 448);
        assert!(std::mem::offset_of!(DispatchDenoiser, linear_depth) == 24);
        assert!(std::mem::offset_of!(DispatchDenoiser, view) == 296);
        assert!(std::mem::offset_of!(DispatchDenoiser, render_size) == 432);
        assert!(std::mem::offset_of!(DispatchDenoiser, flags) == 444);
    };

    type Create = unsafe extern "C" fn(*mut *mut c_void, *mut Header, *const c_void) -> u32;
    type Destroy = unsafe extern "C" fn(*mut *mut c_void, *const c_void) -> u32;
    type Query = unsafe extern "C" fn(*mut *mut c_void, *mut Header) -> u32;
    type Dispatch = unsafe extern "C" fn(*mut *mut c_void, *const Header) -> u32;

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

    fn transition(
        resource: &ID3D12Resource,
        before: D3D12_RESOURCE_STATES,
        after: D3D12_RESOURCE_STATES,
    ) -> D3D12_RESOURCE_BARRIER {
        D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                // SAFETY: `pResource` borrows `resource` for the duration of `ResourceBarrier`.
                Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    pResource: unsafe { std::mem::transmute_copy(resource) },
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: before,
                    StateAfter: after,
                }),
            },
        }
    }

    fn create_and_fill_texture(
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
        mut fill_pixel: impl FnMut(u32, u32, &mut [u8]),
    ) -> Result<(ID3D12Resource, ID3D12Resource), String> {
        let bpp: usize = match format {
            DXGI_FORMAT_R32_FLOAT => 4,
            DXGI_FORMAT_R16G16B16A16_FLOAT => 8,
            _ => return Err(format!("unsupported test texture format: {:?}", format)),
        };
        let tex_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width as u64,
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let default_heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let mut tex: Option<ID3D12Resource> = None;
        // SAFETY: valid heap and resource descriptors.
        unsafe {
            device.CreateCommittedResource(
                &default_heap,
                D3D12_HEAP_FLAG_NONE,
                &tex_desc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut tex,
            )
        }
        .map_err(|e| format!("CreateCommittedResource (texture): {e}"))?;
        let tex = tex.ok_or("CreateCommittedResource returned no texture")?;

        let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total_bytes = 0u64;
        // SAFETY: `tex_desc` describes a single subresource 2D texture.
        unsafe {
            device.GetCopyableFootprints(&tex_desc, 0, 1, 0, Some(&mut footprint), None, None, Some(&mut total_bytes));
        }

        let upload_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: total_bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_NONE,
            ..Default::default()
        };
        let upload_heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
        let mut upload: Option<ID3D12Resource> = None;
        // SAFETY: valid upload buffer description.
        unsafe {
            device.CreateCommittedResource(
                &upload_heap,
                D3D12_HEAP_FLAG_NONE,
                &upload_desc,
                D3D12_RESOURCE_STATE_GENERIC_READ,
                None,
                &mut upload,
            )
        }
        .map_err(|e| format!("CreateCommittedResource (upload): {e}"))?;
        let upload = upload.ok_or("CreateCommittedResource returned no upload buffer")?;

        let mut mapped: *mut c_void = std::ptr::null_mut();
        // SAFETY: mapping the upload buffer for CPU write, then unmapping before GPU copy.
        unsafe {
            upload.Map(0, None, Some(&mut mapped)).map_err(|e| format!("upload Map: {e}"))?;
            let slice = std::slice::from_raw_parts_mut(mapped.cast::<u8>(), total_bytes as usize);
            slice.fill(0);
            let row_pitch = footprint.Footprint.RowPitch as usize;
            let base = footprint.Offset as usize;
            for y in 0..height {
                let row = &mut slice[base + y as usize * row_pitch..base + y as usize * row_pitch + width as usize * bpp];
                for x in 0..width {
                    let px = &mut row[x as usize * bpp..(x as usize + 1) * bpp];
                    fill_pixel(x, y, px);
                }
            }
            upload.Unmap(0, None);
        }

        // SAFETY: `tex` and `upload` are live resources; `list` is open in recording state.
        unsafe {
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&tex),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&upload),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
            };
            list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }

        Ok((tex, upload))
    }

    fn write_f16x4(dst: &mut [u8], vals: [u16; 4]) {
        for (i, v) in vals.into_iter().enumerate() {
            dst[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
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
        let (create, destroy, query, dispatch_fn) = unsafe {
            (
                std::mem::transmute::<usize, Create>(export(module, c"ffxCreateContext")?),
                std::mem::transmute::<usize, Destroy>(export(module, c"ffxDestroyContext")?),
                std::mem::transmute::<usize, Query>(export(module, c"ffxQuery")?),
                std::mem::transmute::<usize, Dispatch>(export(module, c"ffxDispatch")?),
            )
        };

        // Which denoiser versions does the loader offer? Empty = it never
        // found the provider (a path problem, not a shader one).
        let raw = device.as_raw();
        let mut count = 0u64;
        let mut q = GetVersions {
            header: Header { kind: ffx::QUERY_GET_VERSIONS, next: std::ptr::null_mut() },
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

        let (width, height) = (1280u32, 720u32);
        let mut backend = BackendDx12 { header: Header { kind: ffx::CREATE_BACKEND_DX12, next: std::ptr::null_mut() }, device: raw };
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

        // Create command queue, allocator, list, and synthetic input/output textures.
        let queue: ID3D12CommandQueue = unsafe {
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })
        }
        .map_err(|e| format!("CreateCommandQueue: {e}"))?;
        let allocator: ID3D12CommandAllocator = unsafe { device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT) }
            .map_err(|e| format!("CreateCommandAllocator: {e}"))?;
        let list: ID3D12GraphicsCommandList =
            unsafe { device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None) }
                .map_err(|e| format!("CreateCommandList: {e}"))?;

        let (linear_depth, up_depth) =
            create_and_fill_texture(&device, &list, width, height, DXGI_FORMAT_R32_FLOAT, |_, _, px| {
                px.copy_from_slice(&10.0_f32.to_le_bytes());
            })?;
        let (motion_vectors, up_mv) =
            create_and_fill_texture(&device, &list, width, height, DXGI_FORMAT_R16G16B16A16_FLOAT, |_, _, px| {
                write_f16x4(px, [0, 0, 0, 0]);
            })?;
        let (normals, up_normals) =
            create_and_fill_texture(&device, &list, width, height, DXGI_FORMAT_R16G16B16A16_FLOAT, |_, _, px| {
                // Octahedral normal (0.5, 0.5), roughness 0.5, material type 0.0.
                write_f16x4(px, [0x3800, 0x3800, 0x3800, 0x0000]);
            })?;
        let (specular_albedo, up_spec_albedo) =
            create_and_fill_texture(&device, &list, width, height, DXGI_FORMAT_R16G16B16A16_FLOAT, |_, _, px| {
                // 0.0625 RGB, 1.0 A.
                write_f16x4(px, [0x2C00, 0x2C00, 0x2C00, 0x3C00]);
            })?;
        let (noisy_spec, up_noisy) =
            create_and_fill_texture(&device, &list, width, height, DXGI_FORMAT_R16G16B16A16_FLOAT, |x, y, px| {
                const SAMPLES: [u16; 4] = [0x3000, 0x3400, 0x3800, 0x3C00]; // 0.125, 0.25, 0.5, 1.0
                let v = SAMPLES[((x ^ y) & 3) as usize];
                write_f16x4(px, [v, v, v, 0x3C00]);
            })?;
        let (denoised_spec, up_denoised) =
            create_and_fill_texture(&device, &list, width, height, DXGI_FORMAT_R16G16B16A16_FLOAT, |_, _, px| {
                write_f16x4(px, [0, 0, 0, 0]);
            })?;
        let _keep_uploads = (up_depth, up_mv, up_normals, up_spec_albedo, up_noisy, up_denoised);

        // Transition inputs to NON_PIXEL_SHADER_RESOURCE and output to UNORDERED_ACCESS.
        let barriers = [
            transition(&linear_depth, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            transition(&motion_vectors, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            transition(&normals, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            transition(&specular_albedo, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            transition(&noisy_spec, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            transition(&denoised_spec, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        ];
        // SAFETY: `list` is open and all resources in `barriers` are live.
        unsafe { list.ResourceBarrier(&barriers) };

        let mut indirect_specular = DispatchIndirectSpecular {
            header: Header { kind: DISPATCH_INDIRECT_SPECULAR, next: std::ptr::null_mut() },
            signal: DenoiserSignal {
                input: ffx::resource(&noisy_spec, ffx::STATE_COMPUTE_READ),
                output: ffx::resource(&denoised_spec, ffx::STATE_UNORDERED_ACCESS),
                checkerboard_origin: 0,
            },
        };

        let aspect = width as f32 / height as f32;
        let fy = 1.0_f32 / (30.0_f32.to_radians()).tan();
        let fx = fy / aspect;
        let (near, far) = (0.1_f32, 5000.0_f32);
        let q_z = far / (far - near);

        let dispatch_desc = DispatchDenoiser {
            header: Header { kind: DISPATCH_DENOISER, next: &mut indirect_specular.header },
            command_list: list.as_raw(),
            linear_depth: ffx::resource(&linear_depth, ffx::STATE_COMPUTE_READ),
            motion_vectors: ffx::resource(&motion_vectors, ffx::STATE_COMPUTE_READ),
            normals: ffx::resource(&normals, ffx::STATE_COMPUTE_READ),
            specular_albedo: ffx::resource(&specular_albedo, ffx::STATE_COMPUTE_READ),
            diffuse_albedo: Resource::NONE,
            motion_vector_scale: [1.0, 1.0, 1.0],
            jitter_offsets: [0.0, 0.0],
            camera_position_delta: [0.0, 0.0, 0.0],
            view: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
            projection: [
                [fx, 0.0, 0.0, 0.0],
                [0.0, fy, 0.0, 0.0],
                [0.0, 0.0, q_z, 1.0],
                [0.0, 0.0, -near * q_z, 0.0],
            ],
            linear_depth_bounds: [0.01, 5000.0],
            render_size: [width, height],
            frame_index: 0,
            flags: DISPATCH_RESET | DISPATCH_NON_ENCODED_ALBEDO,
        };

        say(&format!("ffxDispatch(denoiser, indirect specular, {width}x{height}) ..."));
        let dispatch_started = std::time::Instant::now();
        // SAFETY: `context` is valid, `dispatch_desc` matches `ffx_denoiser.h`, and `list` is open.
        let dispatch_rc = unsafe { dispatch_fn(&mut context, &dispatch_desc.header) };
        say(&format!(
            "ffxDispatch returned {dispatch_rc} in {:.2}s",
            dispatch_started.elapsed().as_secs_f32()
        ));

        let mut gpu_err: Option<String> = None;
        if dispatch_rc == 0 {
            let final_barrier = [transition(
                &denoised_spec,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COMMON,
            )];
            // SAFETY: `list` is open and `denoised_spec` is live.
            unsafe { list.ResourceBarrier(&final_barrier) };
            // SAFETY: closing and executing the recorded list, then waiting on a fence.
            unsafe {
                if let Err(e) = list.Close() {
                    gpu_err = Some(format!("list.Close: {e}"));
                } else {
                    queue.ExecuteCommandLists(&[Some(list.cast().map_err(|e| format!("list.cast: {e}"))?)]);
                    let fence: ID3D12Fence =
                        device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(|e| format!("CreateFence: {e}"))?;
                    let event = CreateEventW(None, false, false, None).map_err(|e| format!("CreateEventW: {e}"))?;
                    let wait_started = std::time::Instant::now();
                    if let Err(e) = queue.Signal(&fence, 1) {
                        gpu_err = Some(format!("queue.Signal: {e}"));
                    } else if let Err(e) = fence.SetEventOnCompletion(1, event) {
                        gpu_err = Some(format!("SetEventOnCompletion: {e}"));
                    } else {
                        WaitForSingleObject(event, INFINITE);
                        say(&format!("GPU fence completed in {:.2}s", wait_started.elapsed().as_secs_f32()));
                    }
                    let _ = CloseHandle(event);
                }
            }
        } else {
            // SAFETY: close the unused list cleanly.
            let _ = unsafe { list.Close() };
        }

        // SAFETY: `context` was created above and GPU work (if submitted) has finished.
        let destroy_rc = unsafe { destroy(&mut context, std::ptr::null()) };
        say(&format!("ffxDestroyContext returned {destroy_rc}"));

        if dispatch_rc != 0 {
            return Err(format!("ffxDispatch returned {dispatch_rc}"));
        }
        if let Some(err) = gpu_err {
            return Err(err);
        }
        if destroy_rc != 0 {
            return Err(format!("ffxDestroyContext returned {destroy_rc}"));
        }
        say("OK: indirect specular denoiser dispatched and finished on GPU");
        Ok(())
    }
}
