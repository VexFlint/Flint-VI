// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! XeSS SR, with the ABI and preset mapping from larp-gpu's xess.rs (GPL-3.0).
use super::{
    dlss::Given,
    fsr::DispatchUpscale,
    upscale::{export, folder, load},
};
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12GraphicsCommandList7};
use windows::core::Interface;

const DLL: &str = "libxess.dll";
type Optimal = unsafe extern "C" fn(Handle, *const [u32; 2], i32, *mut [u32; 2], *mut [u32; 2], *mut [u32; 2]) -> i32;
type Handle = *mut c_void;

/// `xess_version_t`.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Version {
    major: u16,
    minor: u16,
    patch: u16,
    reserved: u16,
}

/// `xess_d3d12_init_params_t` (packed to 8, as `repr(C)` lays it out).
#[repr(C)]
struct InitParams {
    output: [u32; 2],
    quality: i32,
    flags: u32,
    creation_node_mask: u32,
    visible_node_mask: u32,
    temp_buffer_heap: *mut c_void,
    buffer_heap_offset: u64,
    temp_texture_heap: *mut c_void,
    texture_heap_offset: u64,
    pipeline_library: *mut c_void,
}

/// `xess_d3d12_execute_params_t`.
#[repr(C)]
struct ExecuteParams {
    color: *mut c_void,
    velocity: *mut c_void,
    depth: *mut c_void,
    exposure_scale: *mut c_void,
    responsive_mask: *mut c_void,
    output: *mut c_void,
    jitter: [f32; 2],
    exposure: f32,
    reset_history: u32,
    input: [u32; 2],
    color_base: [u32; 2],
    velocity_base: [u32; 2],
    depth_base: [u32; 2],
    responsive_mask_base: [u32; 2],
    reserved0: [u32; 2],
    output_base: [u32; 2],
    descriptor_heap: *mut c_void,
    descriptor_heap_offset: u32,
}

const _: () = {
    assert!(std::mem::size_of::<Version>() == 8);
    assert!(std::mem::size_of::<InitParams>() == 64);
    assert!(std::mem::offset_of!(InitParams, temp_buffer_heap) == 24);
    assert!(std::mem::offset_of!(ExecuteParams, jitter) == 48);
    assert!(std::mem::offset_of!(ExecuteParams, input) == 64);
    assert!(std::mem::offset_of!(ExecuteParams, descriptor_heap) == 120);
    assert!(std::mem::size_of::<ExecuteParams>() == 136);
};

/// `xess_result_t`: success, and the warnings (above 0) that are not
/// failures.
const SUCCESS: i32 = 0;

/// `xess_init_flags_t`.
const HIGH_RES_MV: u32 = 1 << 0;
const INVERTED_DEPTH: u32 = 1 << 1;
const EXPOSURE_SCALE_TEXTURE: u32 = 1 << 2;
const LDR_INPUT_COLOR: u32 = 1 << 6;
const JITTERED_MV: u32 = 1 << 7;
const ENABLE_AUTOEXPOSURE: u32 = 1 << 8;

/// `FFX_UPSCALE_ENABLE_*` create flags of the title's description.
const FFX_HDR: u32 = 1 << 0;
const FFX_DISPLAY_RESOLUTION_MV: u32 = 1 << 1;
const FFX_MV_JITTERED: u32 = 1 << 2;
const FFX_DEPTH_INVERTED: u32 = 1 << 3;
const FFX_AUTO_EXPOSURE: u32 = 1 << 5;

type GetVersion = unsafe extern "C" fn(*mut Version) -> i32;
type CreateContext = unsafe extern "C" fn(device: *mut c_void, context: *mut Handle) -> i32;
type BuildPipelines = unsafe extern "C" fn(Handle, library: *mut c_void, blocking: bool, flags: u32) -> i32;
type Init = unsafe extern "C" fn(Handle, *const InitParams) -> i32;
type Execute = unsafe extern "C" fn(Handle, list: *mut c_void, *const ExecuteParams) -> i32;
type DestroyContext = unsafe extern "C" fn(Handle) -> i32;
type SetPair = unsafe extern "C" fn(Handle, f32, f32) -> i32;
type SetOne = unsafe extern "C" fn(Handle, f32) -> i32;
/// The runtime's exports.
struct Api {
    create: CreateContext,
    build: BuildPipelines,
    init: Init,
    execute: Execute,
    destroy: DestroyContext,
    velocity_scale: SetPair,
    exposure_multiplier: SetOne,
    jitter_scale: SetPair,
    optimal: Optimal,
}

static API: OnceLock<Api> = OnceLock::new();

/// `xess_quality_settings_t` for a ratio of output to render size: the
/// preset whose range of input sizes (`xess_sr_developer_guide`, "Dynamic
/// Input Resolution", XeSS 1.3 and later) holds it, the tightest first.
fn preset(ratio: f32) -> (i32, &'static str) {
    match ratio {
        r if r <= 1.01 => (106, "native anti-aliasing"),
        r if r <= 1.51 => (104, "ultra quality"),
        r if r <= 1.71 => (103, "quality"),
        r if r <= 2.01 => (102, "balanced"),
        r if r <= 2.31 => (101, "performance"),
        _ => (100, "ultra performance"),
    }
}

/// The init flags for the title's create flags, with or without the
/// title's exposure texture.
fn init_flags(ffx_flags: u32, exposure_texture: bool) -> u32 {
    let mut flags = 0;
    if ffx_flags & FFX_HDR == 0 {
        flags |= LDR_INPUT_COLOR;
    }
    if ffx_flags & FFX_DISPLAY_RESOLUTION_MV != 0 {
        flags |= HIGH_RES_MV;
    }
    if ffx_flags & FFX_MV_JITTERED != 0 {
        flags |= JITTERED_MV;
    }
    if ffx_flags & FFX_DEPTH_INVERTED != 0 {
        flags |= INVERTED_DEPTH;
    }
    if exposure_texture && ffx_flags & FFX_AUTO_EXPOSURE == 0 {
        flags |= EXPOSURE_SCALE_TEXTURE;
    } else {
        flags |= ENABLE_AUTOEXPOSURE;
    }
    flags
}

fn check(call: &str, code: i32) -> Result<(), String> {
    if code < SUCCESS {
        Err(format!("XeSS {call} failed ({code})"))
    } else {
        Ok(())
    }
}

pub(super) fn installed() -> bool {
    folder("xess", &[DLL]).is_some()
}
pub(super) fn there() -> bool {
    API.get().is_some()
}

pub(super) fn prepare(device: &ID3D12Device) -> Result<(), String> {
    if there() {
        return Ok(());
    }
    let Some(dir) = folder("xess", &[DLL]) else { return Ok(()) };
    let module = load(&dir, DLL)?;
    let mut version = Version::default();
    // SAFETY: signatures from xess.h and xess_d3d12.h. The module stays loaded.
    let api = unsafe {
        let get = std::mem::transmute::<usize, GetVersion>(export(module, c"xessGetVersion")?);
        check("version", get(&mut version))?;
        Api {
            create: std::mem::transmute::<usize, CreateContext>(export(module, c"xessD3D12CreateContext")?),
            destroy: std::mem::transmute::<usize, DestroyContext>(export(module, c"xessDestroyContext")?),
            build: std::mem::transmute::<usize, BuildPipelines>(export(module, c"xessD3D12BuildPipelines")?),
            init: std::mem::transmute::<usize, Init>(export(module, c"xessD3D12Init")?),
            execute: std::mem::transmute::<usize, Execute>(export(module, c"xessD3D12Execute")?),
            velocity_scale: std::mem::transmute::<usize, SetPair>(export(module, c"xessSetVelocityScale")?),
            jitter_scale: std::mem::transmute::<usize, SetPair>(export(module, c"xessSetJitterScale")?),
            exposure_multiplier: std::mem::transmute::<usize, SetOne>(export(module, c"xessSetExposureMultiplier")?),
            optimal: std::mem::transmute::<usize, Optimal>(export(module, c"xessGetOptimalInputResolution")?),
        }
    };
    // Let XeSS test the actual adapter, including the cross-vendor path.
    let handle = create(&api, device)?;
    // SAFETY: an unused probe context.
    check("probe destroy", unsafe { (api.destroy)(handle) })?;
    tracing::info!("XeSS SR {}.{}.{} available", version.major, version.minor, version.patch);
    #[cfg(test)]
    println!("XeSS SR library {}.{}.{}", version.major, version.minor, version.patch);
    let _ = API.set(api);
    Ok(())
}

fn create(api: &Api, device: &ID3D12Device) -> Result<Handle, String> {
    let mut handle = std::ptr::null_mut();
    // SAFETY: live D3D12 device, writable out pointer.
    check("create", unsafe { (api.create)(device.as_raw(), &mut handle) })?;
    if handle.is_null() {
        Err("XeSS returned no context".into())
    } else {
        Ok(handle)
    }
}

pub(super) struct Context {
    api: &'static Api,
    handle: Handle,
    flags: u32,
    output: [u32; 2],
    range: [[u32; 2]; 2],
}

// SAFETY: all access is serialized under a mutex.
unsafe impl Send for Context {}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the last outstanding list has released its share.
        if let Err(why) = check("destroy", unsafe { (self.api.destroy)(self.handle) }) {
            tracing::warn!("{why}");
        }
    }
}

impl Context {
    pub(super) fn new(device: &ID3D12Device, title_flags: u32, exposure: bool, render: [u32; 2], output: [u32; 2]) -> Result<Self, String> {
        let api = API.get().ok_or("XeSS unavailable")?;
        let handle = create(api, device)?;
        let flags = init_flags(title_flags, exposure);
        let mut ctx = Self {
            api,
            handle,
            flags,
            output,
            range: [[0; 2]; 2],
        };
        let ratio = (output[0] as f32 / render[0] as f32).max(output[1] as f32 / render[1] as f32);
        let (preferred, _) = preset(ratio);
        let mut optimal = [0; 2];
        let mut quality = preferred;
        // Grid rounding can move a dimension just outside the preset's supported interval.
        // SAFETY: a live context with caller-owned sizes, followed by matching build and init flags.
        unsafe {
            for candidate in std::iter::once(preferred).chain((100..=106).rev().filter(|q| *q != preferred)) {
                let [min, max] = &mut ctx.range;
                check("input range", (api.optimal)(handle, &output, candidate, &mut optimal, min, max))?;
                if ctx.fits(render, output) {
                    quality = candidate;
                    break;
                }
            }
            if !ctx.fits(render, output) {
                return Err(format!("XeSS input outside supported range {render:?} to {output:?}"));
            }
            let params = InitParams {
                output,
                quality,
                flags,
                creation_node_mask: 1,
                visible_node_mask: 1,
                temp_buffer_heap: std::ptr::null_mut(),
                buffer_heap_offset: 0,
                temp_texture_heap: std::ptr::null_mut(),
                texture_heap_offset: 0,
                pipeline_library: std::ptr::null_mut(),
            };
            check("build", (api.build)(handle, std::ptr::null_mut(), true, flags))?;
            check("init", (api.init)(handle, &params))?;
            check("jitter scale", (api.jitter_scale)(handle, 1.0, 1.0))?;
        }
        tracing::info!("XeSS {render:?} to {output:?}, preset {quality}, optimal {optimal:?}");
        Ok(ctx)
    }

    fn fits(&self, render: [u32; 2], output: [u32; 2]) -> bool {
        output == self.output && (0..2).all(|i| (self.range[0][i]..=self.range[1][i]).contains(&render[i]))
    }

    pub(super) fn matches(&self, flags: u32, exposure: bool, d: &DispatchUpscale) -> bool {
        self.flags == init_flags(flags, exposure) && self.fits(d.render, d.upscale)
    }

    pub(super) fn dispatch(&mut self, list: &ID3D12GraphicsCommandList7, g: &Given, d: DispatchUpscale) -> Result<(), String> {
        let [x, y] = d.vectors_scale.map(|s| if s == 0.0 { 1.0 } else { s });
        let multiplier = if d.pre_exposure.is_finite() && d.pre_exposure > 0.0 {
            d.pre_exposure.recip()
        } else {
            1.0
        };
        let exposure_scale = if self.flags & EXPOSURE_SCALE_TEXTURE != 0 {
            g.exposure.ok_or("missing XeSS exposure")?.as_raw()
        } else {
            std::ptr::null_mut()
        };
        let params = ExecuteParams {
            color: g.color.as_raw(),
            velocity: g.motion.as_raw(),
            depth: g.depth.as_raw(),
            exposure_scale,
            responsive_mask: std::ptr::null_mut(),
            output: g.target().as_raw(),
            jitter: d.jitter,
            exposure: 1.0,
            reset_history: u32::from(d.reset != 0),
            input: d.render,
            color_base: [0; 2],
            velocity_base: [0; 2],
            depth_base: [0; 2],
            responsive_mask_base: [0; 2],
            reserved0: [0; 2],
            output_base: [0; 2],
            descriptor_heap: std::ptr::null_mut(),
            descriptor_heap_offset: 0,
        };
        // SAFETY: initialized context, live resources and isolated open list.
        unsafe {
            check("velocity scale", (self.api.velocity_scale)(self.handle, x, y))?;
            check("exposure multiplier", (self.api.exposure_multiplier)(self.handle, multiplier))?;
            check("execute", (self.api.execute)(self.handle, list.as_raw(), &params))
        }
    }
}
