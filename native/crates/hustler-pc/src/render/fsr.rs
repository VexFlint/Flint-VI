// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! FidelityFX DX12. ABI and DXGI mapping from larp-gpu's ffx.rs and fsr.rs (GPL-3.0).
//! The loader chooses the newest provider supported by the device.
use super::{
    dlss::Given,
    upscale::{export, folder, load},
};
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12GraphicsCommandList7};
use windows::core::Interface;

const FILES: [&str; 2] = ["amd_fidelityfx_loader_dx12.dll", "amd_fidelityfx_upscaler_dx12.dll"];
const CREATE_UPSCALE_VERSION: u64 = 0x0001_000B;
pub(super) const CREATE_BACKEND_DX12: u64 = 2;
const QUERY_GET_VERSIONS: u64 = 4;
pub(super) const QUERY_GET_PROVIDER_VERSION: u64 = 6;

/// `FfxApiResourceDescription`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct ResourceDescription {
    pub kind: u32,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mip_count: u32,
    pub flags: u32,
    pub usage: u32,
}

/// `FfxApiResource`: a resource named in a description.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct Resource {
    pub resource: *mut c_void,
    pub description: ResourceDescription,
    pub state: u32,
}

impl Resource {
    /// None named.
    pub const NONE: Resource = Resource {
        resource: std::ptr::null_mut(),
        description: ResourceDescription {
            kind: 0,
            format: 0,
            width: 0,
            height: 0,
            depth: 0,
            mip_count: 0,
            flags: 0,
            usage: 0,
        },
        state: 0,
    };
}

/// `ffxApiGetSurfaceFormatDX12`: a DXGI format as the runtime names it
/// (0, unknown, for the ones it has none for).
pub(super) fn surface_format(format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT) -> u32 {
    use windows::Win32::Graphics::Dxgi::Common::*;
    match format {
        DXGI_FORMAT_R32G32B32A32_TYPELESS => 1,
        DXGI_FORMAT_R32G32B32A32_UINT => 2,
        DXGI_FORMAT_R32G32B32A32_FLOAT => 3,
        DXGI_FORMAT_R16G16B16A16_FLOAT => 4,
        DXGI_FORMAT_R32G32_FLOAT => 6,
        DXGI_FORMAT_X32_TYPELESS_G8X24_UINT | DXGI_FORMAT_X24_TYPELESS_G8_UINT | DXGI_FORMAT_R8_UINT => 7,
        DXGI_FORMAT_R24G8_TYPELESS | DXGI_FORMAT_D24_UNORM_S8_UINT | DXGI_FORMAT_R24_UNORM_X8_TYPELESS | DXGI_FORMAT_R32_UINT => 8,
        DXGI_FORMAT_R8G8B8A8_TYPELESS => 9,
        DXGI_FORMAT_R8G8B8A8_UNORM => 10,
        DXGI_FORMAT_R8G8B8A8_SNORM => 11,
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => 12,
        DXGI_FORMAT_B8G8R8A8_TYPELESS => 13,
        DXGI_FORMAT_B8G8R8A8_UNORM => 14,
        DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => 15,
        DXGI_FORMAT_R11G11B10_FLOAT => 16,
        DXGI_FORMAT_R10G10B10A2_UNORM => 17,
        DXGI_FORMAT_R16G16_FLOAT => 18,
        DXGI_FORMAT_R16G16_UINT => 19,
        DXGI_FORMAT_R16_FLOAT => 21,
        DXGI_FORMAT_R16_UINT => 22,
        DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_R16_UNORM => 23,
        DXGI_FORMAT_R16_SNORM => 24,
        DXGI_FORMAT_R8_UNORM | DXGI_FORMAT_A8_UNORM => 25,
        DXGI_FORMAT_R8G8_UNORM => 26,
        DXGI_FORMAT_R8G8_UINT => 27,
        DXGI_FORMAT_R32G8X24_TYPELESS
        | DXGI_FORMAT_D32_FLOAT_S8X24_UINT
        | DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS
        | DXGI_FORMAT_D32_FLOAT
        | DXGI_FORMAT_R32_FLOAT => 28,
        DXGI_FORMAT_R9G9B9E5_SHAREDEXP => 29,
        DXGI_FORMAT_R16G16B16A16_TYPELESS => 30,
        DXGI_FORMAT_R32G32_TYPELESS => 31,
        DXGI_FORMAT_R10G10B10A2_TYPELESS => 32,
        DXGI_FORMAT_R16G16_TYPELESS => 33,
        DXGI_FORMAT_R16_TYPELESS => 34,
        DXGI_FORMAT_R8_TYPELESS => 35,
        DXGI_FORMAT_R8G8_TYPELESS => 36,
        DXGI_FORMAT_R32_TYPELESS => 37,
        DXGI_FORMAT_R8_SNORM => 39,
        _ => 0,
    }
}

/// `ffxApiGetResourceDX12`: a texture of the host device in `state`, as a
/// description names it.
pub(super) fn resource(texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource, state: u32) -> Resource {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_RESOURCE_DIMENSION_TEXTURE1D, D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_DIMENSION_TEXTURE3D,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
    };
    use windows::Win32::Graphics::Dxgi::Common::*;
    // SAFETY: a live resource.
    let desc = unsafe { texture.GetDesc() };
    /// `FfxApiResourceUsage`.
    const DEPTH_TARGET: u32 = 1 << 2;
    const STENCIL_TARGET: u32 = 1 << 5;
    const UAV: u32 = 1 << 1;
    let mut usage = match desc.Format {
        DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_D32_FLOAT => DEPTH_TARGET,
        DXGI_FORMAT_D24_UNORM_S8_UINT | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => DEPTH_TARGET | STENCIL_TARGET,
        _ => 0,
    };
    if desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) {
        usage |= UAV;
    }
    // `FfxApiResourceType` (`ffxApiGetResourceDX12`): buffer 0, 1D 1, 2D 2,
    // cube 3 (a 2D texture of six layers), 3D 4.
    let kind = match (desc.Dimension, desc.DepthOrArraySize) {
        (D3D12_RESOURCE_DIMENSION_TEXTURE1D, _) => 1,
        (D3D12_RESOURCE_DIMENSION_TEXTURE2D, 6) => 3,
        (D3D12_RESOURCE_DIMENSION_TEXTURE2D, _) => 2,
        (D3D12_RESOURCE_DIMENSION_TEXTURE3D, _) => 4,
        _ => 0,
    };
    Resource {
        resource: texture.as_raw(),
        description: ResourceDescription {
            kind,
            format: surface_format(desc.Format),
            width: desc.Width as u32,
            height: desc.Height,
            depth: u32::from(desc.DepthOrArraySize),
            mip_count: u32::from(desc.MipLevels),
            flags: 0,
            usage,
        },
        state,
    }
}

/// `ffxApiHeader`: every description starts with one.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct Header {
    pub kind: u64,
    pub next: *mut Header,
}

impl Header {
    pub const fn new(kind: u64) -> Self {
        Self {
            kind,
            next: std::ptr::null_mut(),
        }
    }
}

/// `ffxCreateBackendDX12Desc`: chained to an effect's creation, the device
/// it runs on.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(super) struct BackendDx12 {
    pub header: Header,
    pub device: *mut c_void,
}

/// `ffxQueryDescGetVersions`.
#[repr(C)]
struct GetVersions {
    header: Header,
    create_desc_type: u64,
    device: *mut c_void,
    count: *mut u64,
    ids: *mut u64,
    names: *mut *const u8,
}

/// `ffxQueryGetProviderVersion`.
#[repr(C)]
pub(super) struct ProviderVersion {
    pub header: Header,
    pub id: u64,
    pub name: *const u8,
}

pub(super) type Handle = *mut c_void;
pub(super) type Create = unsafe extern "C" fn(*mut Handle, *mut Header, *const c_void) -> u32;
pub(super) type Destroy = unsafe extern "C" fn(*mut Handle, *const c_void) -> u32;
pub(super) type Query = unsafe extern "C" fn(*mut Handle, *mut Header) -> u32;
pub(super) type Dispatch = unsafe extern "C" fn(*mut Handle, *const Header) -> u32;

/// `ffxCreateContextDescUpscale`.
#[repr(C)]
#[derive(Clone, Copy)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render: [u32; 2],
    max_upscale: [u32; 2],
    message: Option<unsafe extern "C" fn(u32, *const u16)>,
}

/// `ffxCreateContextDescUpscaleVersion`: the version of the headers the
/// descriptions' layout is from.
#[repr(C)]
struct UpscaleVersion {
    header: Header,
    version: u32,
}

/// `ffxDispatchDescUpscale` (its booleans as bytes, as the title writes
/// them).
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct DispatchUpscale {
    pub(super) header: Header,
    pub(super) command_list: *mut c_void,
    /// Colour, depth, motion vectors, exposure, reactive, transparency and
    /// composition, output.
    pub(super) resources: [Resource; 7],
    pub(super) jitter: [f32; 2],
    pub(super) vectors_scale: [f32; 2],
    pub(super) render: [u32; 2],
    pub(super) upscale: [u32; 2],
    pub(super) sharpen: u8,
    pub(super) sharpness: f32,
    pub(super) frame_ms: f32,
    pub(super) pre_exposure: f32,
    pub(super) reset: u8,
    pub(super) planes: [f32; 2],
    pub(super) fov: f32,
    pub(super) meters: f32,
    pub(super) flags: u32,
}

const _: () = {
    assert!(std::mem::size_of::<Header>() == 16);
    assert!(std::mem::size_of::<BackendDx12>() == 24);
    assert!(std::mem::size_of::<ResourceDescription>() == 32);
    assert!(std::mem::offset_of!(Resource, state) == 40);
    assert!(std::mem::offset_of!(CreateUpscale, max_upscale) == 0x1C);
    assert!(std::mem::offset_of!(CreateUpscale, message) == 0x28);
    assert!(std::mem::offset_of!(DispatchUpscale, resources) == 0x18);
    assert!(std::mem::offset_of!(DispatchUpscale, flags) == 0x1AC);
    assert!(std::mem::size_of::<Resource>() == 0x30);
    assert!(std::mem::size_of::<CreateUpscale>() == 0x30);
    assert!(std::mem::offset_of!(DispatchUpscale, jitter) == 0x168);
    assert!(std::mem::offset_of!(DispatchUpscale, sharpness) == 0x18C);
    assert!(std::mem::offset_of!(DispatchUpscale, reset) == 0x198);
    assert!(std::mem::size_of::<DispatchUpscale>() == 0x1B0);
};

/// The version description in the chain of the title's creation, if it has
/// one.
pub(super) fn title_version(desc: *const u8) -> Option<u32> {
    // SAFETY: the title's description, its header first.
    let mut next = unsafe { desc.cast::<Header>().read_unaligned() }.next;
    // (The title chains two: its console backend's and the version.)
    for _ in 0..8 {
        if next.is_null() {
            return None;
        }
        // SAFETY: a description of the title's chain.
        let header = unsafe { next.read_unaligned() };
        if header.kind == CREATE_UPSCALE_VERSION {
            // SAFETY: `ffxCreateContextDescUpscaleVersion`.
            return Some(unsafe { next.cast::<UpscaleVersion>().read_unaligned() }.version);
        }
        next = header.next;
    }
    None
}

pub(super) struct Api {
    pub(super) create: Create,
    pub(super) destroy: Destroy,
    query: Query,
    pub(super) dispatch: Dispatch,
}

static API: OnceLock<Api> = OnceLock::new();
/// Ray Regeneration. The player installs it apart from the rest, so it may be missing.
const DENOISER: &str = "amd_fidelityfx_denoiser_dx12.dll";

/// Its file is in the folder the rest was found in.
pub(super) fn denoiser_there() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| folder("fsr", &[FILES[0], FILES[1], DENOISER]).is_some())
}

pub(super) fn api() -> Option<&'static Api> {
    API.get()
}

impl Api {
    /// The names of the providers the device has for descriptions of this kind.
    pub(super) fn versions(&self, device: &ID3D12Device, kind: u64) -> Vec<String> {
        let mut count = 0u64;
        let mut q = GetVersions {
            header: Header::new(QUERY_GET_VERSIONS),
            create_desc_type: kind,
            device: device.as_raw(),
            count: &mut count,
            ids: std::ptr::null_mut(),
            names: std::ptr::null_mut(),
        };
        // SAFETY: a global query with the live device and a writable count.
        if unsafe { (self.query)(std::ptr::null_mut(), &mut q.header) } != 0 || count == 0 {
            return Vec::new();
        }
        let mut ids = vec![0u64; count as usize];
        let mut names = vec![std::ptr::null::<u8>(); count as usize];
        (q.ids, q.names) = (ids.as_mut_ptr(), names.as_mut_ptr());
        // SAFETY: as above, with room for as many as were said.
        if unsafe { (self.query)(std::ptr::null_mut(), &mut q.header) } != 0 {
            return Vec::new();
        }
        names.truncate(count as usize);
        // SAFETY: terminated names the SDK keeps.
        names.into_iter().filter(|n| !n.is_null()).map(|n| unsafe { std::ffi::CStr::from_ptr(n.cast()) }.to_string_lossy().into_owned()).collect()
    }
}

pub(super) fn there() -> bool {
    API.get().is_some()
}

pub(super) fn installed() -> bool {
    folder("fsr", &FILES).is_some()
}

pub(super) fn prepare(device: &ID3D12Device) -> Result<(), String> {
    if there() {
        return Ok(());
    }
    let Some(dir) = folder("fsr", &FILES) else { return Ok(()) };
    load(&dir, FILES[1])?;
    // The loader only offers what is there when it first looks.
    if dir.join(DENOISER).is_file()
        && let Err(why) = load(&dir, DENOISER)
    {
        tracing::warn!("FSR Ray Regeneration: {why}");
    }
    let module = load(&dir, FILES[0])?;
    // SAFETY: ffx_api.h, Win64. Both modules stay loaded.
    let api = unsafe {
        Api {
            create: std::mem::transmute::<usize, Create>(export(module, c"ffxCreateContext")?),
            destroy: std::mem::transmute::<usize, Destroy>(export(module, c"ffxDestroyContext")?),
            query: std::mem::transmute::<usize, Query>(export(module, c"ffxQuery")?),
            dispatch: std::mem::transmute::<usize, Dispatch>(export(module, c"ffxDispatch")?),
        }
    };
    let mut count = 0;
    let mut q = GetVersions {
        header: Header::new(QUERY_GET_VERSIONS),
        create_desc_type: super::dlss::CREATE_UPSCALE,
        device: device.as_raw(),
        count: &mut count,
        ids: std::ptr::null_mut(),
        names: std::ptr::null_mut(),
    };
    // SAFETY: global count query with the live device and writable count.
    let code = unsafe { (api.query)(std::ptr::null_mut(), &mut q.header) };
    if code != 0 || count == 0 {
        return Err(format!("no FSR provider ({code})"));
    }
    let _ = API.set(api);
    Ok(())
}

pub(super) struct Context {
    api: &'static Api,
    handle: Handle,
}

// SAFETY: the context is used only under its mutex.
unsafe impl Send for Context {}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the last list holding this context is through.
        let code = unsafe { (self.api.destroy)(&mut self.handle, std::ptr::null()) };
        if code != 0 {
            tracing::warn!("FSR destroy failed ({code})");
        }
    }
}

impl Context {
    pub(super) fn new(
        device: &ID3D12Device,
        flags: u32,
        max_render: [u32; 2],
        max_upscale: [u32; 2],
        version: Option<u32>,
    ) -> Result<Self, String> {
        let api = API.get().ok_or("FSR unavailable")?;
        if max_render.contains(&0) || max_upscale.contains(&0) {
            return Err("empty FSR size".into());
        }
        let mut backend = BackendDx12 {
            header: Header::new(CREATE_BACKEND_DX12),
            device: device.as_raw(),
        };
        let mut v = UpscaleVersion {
            header: Header::new(CREATE_UPSCALE_VERSION),
            version: version.unwrap_or_default(),
        };
        if version.is_some() {
            backend.header.next = &mut v.header;
        }
        let mut create = CreateUpscale {
            header: Header {
                kind: super::dlss::CREATE_UPSCALE,
                next: &mut backend.header,
            },
            flags,
            max_render,
            max_upscale,
            message: None,
        };
        let mut handle = std::ptr::null_mut();
        // SAFETY: all descriptions and the out pointer live through creation.
        let code = unsafe { (api.create)(&mut handle, &mut create.header, std::ptr::null()) };
        if code != 0 || handle.is_null() {
            return Err(format!("FSR create failed ({code})"));
        }
        let mut q = ProviderVersion {
            header: Header::new(QUERY_GET_PROVIDER_VERSION),
            id: 0,
            name: std::ptr::null(),
        };
        // SAFETY: provider names are terminated strings owned by the SDK.
        unsafe {
            if (api.query)(&mut handle, &mut q.header) == 0 && !q.name.is_null() {
                let provider = std::ffi::CStr::from_ptr(q.name.cast()).to_string_lossy();
                tracing::info!("FSR provider: {provider}");
                #[cfg(test)]
                println!("FSR provider: {provider}");
            }
        }
        Ok(Self { api, handle })
    }

    pub(super) fn query(&mut self, desc: *const u8, size: usize) -> u32 {
        let mut copy = [0u64; 5];
        // SAFETY: one of the three checked query layouts, with title output pointers.
        // Discard the console extension chain.
        unsafe {
            std::ptr::copy_nonoverlapping(desc, copy.as_mut_ptr().cast(), size);
            copy[1] = 0;
            (self.api.query)(&mut self.handle, copy.as_mut_ptr().cast())
        }
    }

    pub(super) fn dispatch(&mut self, list: &ID3D12GraphicsCommandList7, g: &Given, mut d: DispatchUpscale) -> Result<(), String> {
        d.header.next = std::ptr::null_mut();
        d.command_list = list.as_raw();
        // Home (COMMON) permits shader reads. The recorder moves the output to UAV and back.
        const READ: u32 = 1 << 2;
        const WRITE: u32 = 1 << 1;
        let input = |t| resource(t, READ);
        d.resources = [
            input(g.color),
            input(g.depth),
            input(g.motion),
            g.exposure.map_or(Resource::NONE, input),
            g.reactive.map_or(Resource::NONE, input),
            g.transparency.map_or(Resource::NONE, input),
            resource(g.target(), WRITE),
        ];
        // SAFETY: PC descriptors replace all console pointers. The list keeps the context and textures.
        let code = unsafe { (self.api.dispatch)(&mut self.handle, &d.header) };
        if code == 0 {
            Ok(())
        } else {
            Err(format!("FSR dispatch failed ({code})"))
        }
    }
}
