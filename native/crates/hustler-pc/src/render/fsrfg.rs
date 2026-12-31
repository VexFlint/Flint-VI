// VODKA Continued, 2026-12-29. Track outstanding FSR contexts for clean exit.
// VODKA Continued, 2026-12-28. Report Sinkleberg's FSR and XeSS generators (#440) alongside DLSS-G in F10.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Manual FSR frame interpolation, following larp-gpu's fsrfg.rs (GPL-3.0). It holds the present thread for half a frame, so it is only what is
//! left where AMD's own swap chain ([`swap`]) cannot have the window. The present thread owns all SDK calls.
pub(super) mod swap;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{Common::*, IDXGISwapChain3};
use windows::core::Interface;

use super::{
    framegen::{self, Inputs},
    fsr::{self, Header, Resource},
    upscale,
};

const FILES: [&str; 2] = ["amd_fidelityfx_loader_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll"];
const CREATE_FRAMEGENERATION: u64 = 0x0002_0001;
const CONFIGURE_FRAMEGENERATION: u64 = 0x0002_0002;
const DISPATCH_FRAMEGENERATION: u64 = 0x0002_0003;
const DISPATCH_FRAMEGENERATION_PREPARE_V2: u64 = 0x0002_000C;
const CREATE_FRAMEGENERATION_VERSION: u64 = 0x0002_000E;
const STATE_UNORDERED_ACCESS: u32 = 1 << 1;
const STATE_COMPUTE_READ: u32 = 1 << 2;

/// `FfxApiCreateContextFramegenerationFlags`.
const MOTION_VECTORS_AT_OUTPUT: u32 = 1 << 1;
const MOTION_VECTORS_JITTERED: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;
const HIGH_DYNAMIC_RANGE: u32 = 1 << 5;

/// `FFX_FRAMEGENERATION_FLAG_NO_SWAPCHAIN_CONTEXT_NOTIFY`.
const NO_SWAP_CHAIN: u32 = 1 << 3;

/// `FFX_FRAMEGENERATION_VERSION`: the headers these descriptions are from
/// (4.0.2).
const HEADERS_VERSION: u32 = (4 << 22) | 2;

/// `FfxApiBackbufferTransferFunction`.
const TRANSFER_SRGB: u32 = 0;
const TRANSFER_PQ: u32 = 1;
const TRANSFER_SCRGB: u32 = 2;

/// `ffxCreateContextDescFrameGeneration`.
#[repr(C)]
struct CreateDesc {
    header: Header,
    flags: u32,
    display: [u32; 2],
    max_render: [u32; 2],
    format: u32,
}

/// `ffxCreateContextDescFrameGenerationVersion`.
#[repr(C)]
struct CreateVersion {
    header: Header,
    version: u32,
}

/// `ffxConfigureDescFrameGeneration`.
#[repr(C)]
struct Configure {
    header: Header,
    swap_chain: *mut c_void,
    present_callback: *const c_void,
    present_callback_context: *mut c_void,
    generation_callback: *const c_void,
    generation_callback_context: *mut c_void,
    enabled: bool,
    allow_async: bool,
    hudless: Resource,
    flags: u32,
    only_generated: bool,
    rect: [i32; 4],
    frame: u64,
}

/// `ffxDispatchDescFrameGenerationPrepareV2`.
#[repr(C)]
struct Prepare {
    header: Header,
    frame: u64,
    flags: u32,
    list: *mut c_void,
    render: [u32; 2],
    jitter: [f32; 2],
    vectors_scale: [f32; 2],
    frame_ms: f32,
    reset: bool,
    near: f32,
    far: f32,
    fov: f32,
    meters: f32,
    depth: Resource,
    vectors: Resource,
    position: [f32; 3],
    up: [f32; 3],
    right: [f32; 3],
    forward: [f32; 3],
}

/// `ffxDispatchDescFrameGeneration`.
#[repr(C)]
struct Generate {
    header: Header,
    list: *mut c_void,
    picture: Resource,
    outputs: [Resource; 4],
    count: u32,
    reset: bool,
    transfer: u32,
    luminance: [f32; 2],
    rect: [i32; 4],
    frame: u64,
}

const _: () = {
    assert!(size_of::<Resource>() == 48);
    assert!(size_of::<CreateDesc>() == 40);
    assert!(size_of::<Configure>() == 144);
    assert!(size_of::<Prepare>() == 232);
    assert!(size_of::<Generate>() == 312);
    assert!(std::mem::offset_of!(Configure, hudless) == 64);
    assert!(std::mem::offset_of!(Configure, frame) == 136);
    assert!(std::mem::offset_of!(Prepare, depth) == 88);
    assert!(std::mem::offset_of!(Generate, outputs) == 72);
    assert!(std::mem::offset_of!(Generate, frame) == 304);
};

struct Api {
    create: fsr::Create,
    destroy: fsr::Destroy,
    query: fsr::Query,
    configure: fsr::Dispatch,
    dispatch: fsr::Dispatch,
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();
static FAILED: AtomicBool = AtomicBool::new(false);
pub(super) fn failed() -> bool {
    FAILED.load(Relaxed)
}

pub(super) fn there() -> bool {
    static INSTALLED: OnceLock<bool> = OnceLock::new();
    !failed() && *INSTALLED.get_or_init(|| upscale::folder("fsr", &FILES).is_some())
}

fn load() -> Result<Api, String> {
    let dir = upscale::folder("fsr", &FILES).ok_or("missing FSR frame generation")?;
    upscale::load(&dir, FILES[1])?;
    let module = upscale::load(&dir, FILES[0])?;
    let get = |name| upscale::export(module, name);
    // SAFETY: pinned Win64 FidelityFX loader, kept for the process.
    unsafe {
        Ok(Api {
            create: std::mem::transmute::<usize, fsr::Create>(get(c"ffxCreateContext")?),
            destroy: std::mem::transmute::<usize, fsr::Destroy>(get(c"ffxDestroyContext")?),
            query: std::mem::transmute::<usize, fsr::Query>(get(c"ffxQuery")?),
            configure: std::mem::transmute::<usize, fsr::Dispatch>(get(c"ffxConfigure")?),
            dispatch: std::mem::transmute::<usize, fsr::Dispatch>(get(c"ffxDispatch")?),
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    size: [u32; 2],
    format: DXGI_FORMAT,
    render: [u32; 2],
    flags: u32,
    /// The window shows HDR10, so the pictures are in its colours.
    pq: bool,
}

/// How the pictures' numbers are to be read, and the darkest and the brightest of them in nits (as `larp-gpu`'s `fsrfg.rs` has it).
fn transfer_and_luminance(format: DXGI_FORMAT, pq: bool) -> (u32, [f32; 2]) {
    match format {
        DXGI_FORMAT_R16G16B16A16_FLOAT => (TRANSFER_SCRGB, [0.0, 80.0]),
        DXGI_FORMAT_R10G10B10A2_UNORM if pq => (TRANSFER_PQ, [0.0, 10000.0]),
        _ => (TRANSFER_SRGB, [0.0; 2]),
    }
}

/// What the runtime prepares a frame from.
fn prepared(list: &ID3D12GraphicsCommandList7, input: &Inputs, view: framegen::View, frame: u64, flags: u32, reset: bool) -> Prepare {
    let [right, up, forward, position] = view.axes();
    let s = input.said;
    Prepare {
        header: Header::new(DISPATCH_FRAMEGENERATION_PREPARE_V2),
        frame,
        flags,
        list: list.as_raw(),
        render: s.render,
        jitter: s.jitter,
        vectors_scale: s.motion_scale.map(|v| if v == 0.0 { 1.0 } else { v }),
        frame_ms: s.frame_ms,
        reset,
        near: s.planes[0],
        far: s.planes[1],
        fov: s.fov,
        // As AMD's sample: the runtime's own unit.
        meters: 0.0,
        depth: fsr::resource(&input.copies.depth, STATE_COMPUTE_READ),
        vectors: fsr::resource(&input.copies.motion, STATE_COMPUTE_READ),
        position,
        up,
        right,
        forward,
    }
}

/// The creation's flags for frames like this one.
fn flags(input: &Inputs, format: DXGI_FORMAT, pq: bool) -> u32 {
    let s = input.said;
    let bright = format == DXGI_FORMAT_R16G16B16A16_FLOAT || (pq && format == DXGI_FORMAT_R10G10B10A2_UNORM);
    (u32::from(s.depth_inverted) * DEPTH_INVERTED)
        | (u32::from(s.motion_jittered) * MOTION_VECTORS_JITTERED)
        | (u32::from(s.motion_size != s.render) * MOTION_VECTORS_AT_OUTPUT)
        | (u32::from(bright) * HIGH_DYNAMIC_RANGE)
}

pub(super) struct Context {
    api: &'static Api,
    handle: *mut c_void,
    key: Key,
    next: u64,
    outputs: Vec<ID3D12Resource>,
    _lifetime: super::teardown::Lifetime<'static>,
}

// SAFETY: used exclusively on the presenting thread under the screen lock.
unsafe impl Send for Context {}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the last flight using it has retired.
        let result = unsafe { (self.api.destroy)(&mut self.handle, std::ptr::null()) };
        if result != 0 {
            super::teardown::GENERATORS.keep();
            tracing::warn!(result, "FSR frame generation destroy failed");
        }
    }
}

impl Context {
    #[cfg(test)]
    pub(super) fn last_output(&self) -> ID3D12Resource {
        self.outputs[(self.next as usize - 1) % 3].clone()
    }

    fn new(device: &ID3D12Device, key: Key) -> Result<Self, String> {
        let lifetime = super::teardown::GENERATORS.begin()?;
        let api = API.get_or_init(load).as_ref().map_err(Clone::clone)?;
        let Key { size, format, render, flags, .. } = key;
        let surface = fsr::surface_format(format);
        if surface == 0 || render.contains(&0) || (0..2).any(|i| render[i] > size[i]) {
            return Err("unsupported FSR frame dimensions or format".into());
        }
        let mut backend = fsr::BackendDx12 { header: Header::new(fsr::CREATE_BACKEND_DX12), device: device.as_raw() };
        let mut version =
            CreateVersion { header: Header { kind: CREATE_FRAMEGENERATION_VERSION, next: &mut backend.header }, version: HEADERS_VERSION };
        let mut desc = CreateDesc {
            header: Header { kind: CREATE_FRAMEGENERATION, next: &mut version.header },
            flags,
            display: size,
            max_render: render,
            format: surface,
        };
        let mut handle = std::ptr::null_mut();
        // SAFETY: all headers live through creation.
        let code = unsafe { (api.create)(&mut handle, &mut desc.header, std::ptr::null()) };
        if code != 0 || handle.is_null() {
            return Err(format!("FSR frame generation creation failed ({code})"));
        }
        let mut q = fsr::ProviderVersion { header: Header::new(fsr::QUERY_GET_PROVIDER_VERSION), id: 0, name: std::ptr::null() };
        // SAFETY: provider owns its terminated name.
        unsafe {
            if (api.query)(&mut handle, &mut q.header) == 0 && !q.name.is_null() {
                let name = std::ffi::CStr::from_ptr(q.name.cast()).to_string_lossy();
                tracing::info!("FSR frame generation provider: {name}");
                #[cfg(test)]
                println!("FSR frame generation provider: {name}");
            }
        }
        Ok(Self { api, handle, key, next: 0, outputs: Vec::new(), _lifetime: lifetime })
    }

    fn generate(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        swap: &IDXGISwapChain3,
        input: &Inputs,
        picture: &ID3D12Resource,
        view: framegen::View,
        reset: bool,
    ) -> Result<ID3D12Resource, String> {
        let api = self.api;
        let frame = self.next;
        let Key { size, format, .. } = self.key;
        let index = frame as usize % 3;
        if self.outputs.len() <= index {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: size[0].into(),
                Height: size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            };
            self.outputs.push(framegen::texture(device, &desc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?);
        }
        // Advance only after allocation. A retry must fill the same ring slot.
        self.next += 1;
        let output = &self.outputs[index];
        let rect = [0, 0, size[0] as i32, size[1] as i32];
        let mut handle = self.handle;
        let configure = Configure {
            header: Header::new(CONFIGURE_FRAMEGENERATION),
            swap_chain: swap.as_raw(),
            present_callback: std::ptr::null(),
            present_callback_context: std::ptr::null_mut(),
            generation_callback: std::ptr::null(),
            generation_callback_context: std::ptr::null_mut(),
            enabled: true,
            allow_async: false,
            hudless: Resource::NONE,
            flags: NO_SWAP_CHAIN,
            only_generated: false,
            rect,
            frame,
        };
        // SAFETY: a context the runtime made and a chain of descriptions that
        // live until the call returns.
        let result = unsafe { (api.configure)(&mut handle, &configure.header) };
        if result != 0 {
            return Err(format!("configuring returned FidelityFX {result}"));
        }
        let prepare = prepared(list, input, view, frame, NO_SWAP_CHAIN, reset);
        // SAFETY: as above; an open list of ours and live textures.
        let result = unsafe { (api.dispatch)(&mut handle, &prepare.header) };
        if result != 0 {
            return Err(format!("the preparation returned FidelityFX {result}"));
        }
        let mut outputs = [Resource::NONE; 4];
        outputs[0] = fsr::resource(output, STATE_UNORDERED_ACCESS);
        let (transfer, luminance) = transfer_and_luminance(format, self.key.pq);
        let generate = Generate {
            header: Header::new(DISPATCH_FRAMEGENERATION),
            list: list.as_raw(),
            picture: fsr::resource(picture, STATE_COMPUTE_READ),
            outputs,
            count: 1,
            reset,
            transfer,
            luminance,
            rect,
            frame,
        };
        // SAFETY: as above.
        let result = unsafe { (api.dispatch)(&mut handle, &generate.header) };
        if result != 0 {
            return Err(format!("the generation returned FidelityFX {result}"));
        }
        Ok(output.clone())
    }
}

pub(super) type Held = Arc<Mutex<Context>>;

#[derive(Default)]
pub(super) struct Generator {
    pub(super) context: Option<Held>,
    primed: bool,
    failures: u8,
}

impl Generator {
    // A successful first dispatch primes the context but only the next
    // continuous pair produces two presents.
    pub(super) fn accepted(&self) -> bool {
        self.primed
    }

    pub(super) fn reset(&mut self) {
        self.primed = false;
    }

    pub(super) fn record(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        swap: &IDXGISwapChain3,
        input: &Inputs,
        picture: &ID3D12Resource,
        size: [u32; 2],
        format: DXGI_FORMAT,
        pq: bool,
    ) -> Option<ID3D12Resource> {
        let primed = std::mem::take(&mut self.primed);
        let view = input.view()?;
        let s = input.said;
        let key = Key { size, format, render: s.render, flags: flags(input, format, pq), pq };
        let new = self.context.as_ref().is_none_or(|c| super::submit::lock(c).key != key);
        let reset = new || !primed || s.reset;
        let mut run = || {
            if new {
                self.context = Some(Arc::new(Mutex::new(Context::new(device, key)?)));
            }
            let mut context = super::submit::lock(self.context.as_ref().unwrap());
            // SAFETY: owned HUD-less target. Restore its state even if an SDK call fails.
            unsafe { framegen::turn(list, picture, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE) };
            let result = context.generate(device, list, swap, input, picture, view, reset);
            unsafe { framegen::turn(list, picture, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE) };
            result
        };
        match run() {
            Ok(output) => {
                self.failures = 0;
                self.primed = true;
                (!reset).then_some(output)
            }
            Err(why) => {
                self.failures += 1;
                if self.failures == 8 {
                    FAILED.store(true, Relaxed);
                    tracing::warn!(why, "FSR frame generation stopped after eight consecutive failures");
                }
                None
            }
        }
    }
}

#[test]
fn only_a_window_in_hdr_has_its_numbers_read_as_pq() {
    let (ten, eight) = (DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM);
    assert_eq!(transfer_and_luminance(ten, true), (TRANSFER_PQ, [0.0, 10000.0]));
    assert_eq!(transfer_and_luminance(ten, false), (TRANSFER_SRGB, [0.0; 2]));
    assert_eq!(transfer_and_luminance(eight, true), (TRANSFER_SRGB, [0.0; 2]));
    assert_eq!(transfer_and_luminance(DXGI_FORMAT_R16G16B16A16_FLOAT, false), (TRANSFER_SCRGB, [0.0, 80.0]));
}
