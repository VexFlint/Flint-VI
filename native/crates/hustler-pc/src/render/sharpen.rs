// VODKA Continued, 2026-12-28. Keep Native image quality preferences editable and report the last recorded upscaling pass.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// SPDX-License-Identifier: GPL-3.0-or-later
//! Zero-copy sharpening of DLSS output. The graphics queue runs each evaluation
//! and its filter together. Scratch starts and ends in UAV layout on that queue.
//! The list and then its submission batch own each descriptor pair until the
//! batch fence completes, even when the cache is trimmed or resized.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, Weak};

use crate::d3d::err;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Rcas,
    Cas,
    Nis,
}

static ASKED: AtomicU32 = AtomicU32::new(0);
static MODE: AtomicU32 = AtomicU32::new(0);
static TRIM_DISABLED: AtomicBool = AtomicBool::new(false);
static GIVEN_UP: [OnceLock<String>; 3] = [const { OnceLock::new() }; 3];
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

#[derive(Default)]
struct Cache {
    pass: Option<Pass>,
    // Retry on a different output, or after the player switches sharpening off.
    failed: [Option<D3D12_RESOURCE_DESC>; SHADERS.len()],
}

pub(crate) fn ask(value: f64) {
    let s = if value.is_finite() && value > 0.0 {
        value.min(1.0) as f32
    } else {
        0.0
    };
    if ASKED.swap(s.to_bits(), AcqRel) != 0 && s == 0.0 {
        TRIM_DISABLED.store(true, Release);
    }
}

pub(crate) fn ask_mode(value: u32) {
    MODE.store(value, Relaxed);
}

pub(crate) fn mode() -> Mode {
    match MODE.load(Relaxed) {
        1 => Mode::Cas,
        2 => Mode::Nis,
        _ => Mode::Rcas,
    }
}

pub(crate) fn strength() -> f32 {
    f32::from_bits(ASKED.load(Acquire))
}

fn active() -> bool {
    strength() > 0.0
}

pub(super) fn trim_disabled() {
    if TRIM_DISABLED.load(Relaxed) && TRIM_DISABLED.swap(false, AcqRel) {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if !active() {
            cache.failed.fill(None);
            if let Some(pass) = &mut cache.pass {
                pass.scratch = None;
            }
        }
    }
}

// NVIDIA Image Scaling SDK 1.0.3 (MIT, nis/LICENSE.txt), sharpen only.
// Each 32x32 tile is shared by four wave32 or two wave64 groups of lanes.
const NIS_BLOCK: u32 = 32;

/// `NISConfig` (`NIS_Config.h`), the shader's constants in their order
/// (read by the shader alone, from the bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct NisConfig {
    detect_ratio: f32,
    detect_thres: f32,
    min_contrast_ratio: f32,
    ratio_norm: f32,
    contrast_boost: f32,
    eps: f32,
    sharp_start_y: f32,
    sharp_scale_y: f32,
    sharp_strength_min: f32,
    sharp_strength_scale: f32,
    sharp_limit_min: f32,
    sharp_limit_scale: f32,
    scale: [f32; 2],
    dst_norm: [f32; 2],
    src_norm: [f32; 2],
    input_viewport: [u32; 4],
    output_viewport: [u32; 4],
    reserved: [f32; 2],
}

/// The constants' 32-bit values.
const NIS_CONSTANTS: u32 = (size_of::<NisConfig>() / 4) as u32;
const _: () = assert!(NIS_CONSTANTS == 28);

/// `NVSharpenUpdateConfig` (`NIS_Config.h`) for the whole of a `width` x
/// `height` texture, sharpness `sharpness`, linear HDR (`hdr`) or SDR.
fn nis_config(sharpness: f32, width: u32, height: u32, hdr: bool) -> NisConfig {
    let slider = sharpness.clamp(0.0, 1.0) - 0.5;
    // Different scales below and above the middle: 0 sharpens nothing, 1
    // not too much.
    let (max_scale, min_scale, limit_scale) = if slider >= 0.0 {
        (1.25, 1.25, 1.25)
    } else {
        (1.75, 1.0, 1.0)
    };
    let (detect_thres, min_contrast, max_contrast, start_y, end_y) = if hdr {
        (32.0 / 1024.0, 1.5, 5.0, 0.3, 0.5)
    } else {
        (64.0 / 1024.0, 2.0, 10.0, 0.45, 0.9)
    };
    let (strength_min, strength_max, limit_min, limit_max) = if hdr {
        (
            (0.4 + slider * min_scale * 1.1f32).max(0.0),
            2.2 + slider * max_scale * 1.8,
            (0.10 + slider * limit_scale * 0.28f32).max(0.06),
            0.6 + slider * limit_scale * 0.6,
        )
    } else {
        (
            (0.4 + slider * min_scale * 1.2f32).max(0.0),
            1.6 + slider * max_scale * 1.8,
            (0.14 + slider * limit_scale * 0.32f32).max(0.1),
            0.5 + slider * limit_scale * 0.6,
        )
    };
    let norm = [1.0 / width as f32, 1.0 / height as f32];
    NisConfig {
        detect_ratio: 2.0 * 1127.0 / 1024.0,
        detect_thres,
        min_contrast_ratio: min_contrast,
        ratio_norm: 1.0 / (max_contrast - min_contrast),
        contrast_boost: 1.0,
        eps: 1.0 / 255.0,
        sharp_start_y: start_y,
        sharp_scale_y: 1.0 / (end_y - start_y),
        sharp_strength_min: strength_min,
        sharp_strength_scale: strength_max - strength_min,
        sharp_limit_min: limit_min,
        sharp_limit_scale: limit_max - limit_min,
        scale: [1.0, 1.0],
        dst_norm: norm,
        src_norm: norm,
        input_viewport: [0, 0, width, height],
        output_viewport: [0, 0, width, height],
        reserved: [0.0; 2],
    }
}

#[derive(Clone, Copy)]
struct Filter {
    mode: Mode,
    hdr: bool,
    tile: bool,
    strength: f32,
}

impl Filter {
    fn index(self) -> usize {
        if self.mode == Mode::Rcas && self.hdr && self.tile {
            6
        } else {
            self.mode as usize * 2 + usize::from(self.hdr)
        }
    }
}

const SHADERS: [&[u8]; 7] = [
    include_bytes!(concat!(env!("OUT_DIR"), "/rcas.dxil")),
    include_bytes!(concat!(env!("OUT_DIR"), "/rcas_hdr.dxil")),
    include_bytes!(concat!(env!("OUT_DIR"), "/cas.dxil")),
    include_bytes!(concat!(env!("OUT_DIR"), "/cas_hdr.dxil")),
    include_bytes!(concat!(env!("OUT_DIR"), "/nis.dxil")),
    include_bytes!(concat!(env!("OUT_DIR"), "/nis_hdr.dxil")),
    include_bytes!(concat!(env!("OUT_DIR"), "/rcas_tile.dxil")),
];

struct Pipeline {
    root: ID3D12RootSignature,
    state: ID3D12PipelineState,
}

impl Pipeline {
    fn new(device: &ID3D12Device, code: &[u8]) -> Result<Self, String> {
        // SAFETY: DXC embedded the signature in this shader. The description
        // borrows the root and static bytecode for the creation call.
        unsafe {
            let root: ID3D12RootSignature = device
                .CreateRootSignature(0, code)
                .map_err(err("sharpening root signature"))?;
            let state = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .map_err(err("sharpening pipeline"))?;
            Ok(Self { root, state })
        }
    }
}

fn typed(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => {
            DXGI_FORMAT_R16G16B16A16_FLOAT
        }
        DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM => DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_R10G10B10A2_TYPELESS | DXGI_FORMAT_R10G10B10A2_UNORM => {
            DXGI_FORMAT_R10G10B10A2_UNORM
        }
        DXGI_FORMAT_R11G11B10_FLOAT => format,
        _ => return None,
    })
}

/// Whether shaders on the host can sample or load from `format` and store to it through
/// a typed unordered access view.
fn usable(device: &ID3D12Device, format: DXGI_FORMAT, mode: Mode) -> bool {
    let read = if mode == Mode::Nis {
        D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE
    } else {
        D3D12_FORMAT_SUPPORT1_SHADER_LOAD
    };
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: format,
        ..Default::default()
    };
    // SAFETY: a plain query into a struct of its size.
    let asked = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT,
            (&raw mut support).cast(),
            size_of_val(&support) as u32,
        )
    };
    asked.is_ok()
        && support.Support1.0 & read.0 != 0
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0
        && support.Support2.0 & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0
}

struct Scratch {
    size: [u32; 2],
    format: DXGI_FORMAT,
    checked: Mode,
    texture: ID3D12Resource,
}

fn texture(
    device: &ID3D12Device,
    [width, height]: [u32; 2],
    format: DXGI_FORMAT,
) -> Result<ID3D12Resource, String> {
    use windows::core::Interface;
    let device10: ID3D12Device10 = device.cast().map_err(err("enhanced barriers"))?;
    let desc = D3D12_RESOURCE_DESC1 {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width.into(),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let mut made = None;
    // SAFETY: a single-mip typed texture in enhanced-barrier UAV layout for NGX and the sharpening SRV.
    unsafe {
        device10.CreateCommittedResource3(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &desc,
            D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS,
            None,
            None::<&ID3D12ProtectedResourceSession>,
            None,
            &mut made,
        )
    }
    .map_err(err("sharpening scratch"))?;
    made.ok_or_else(|| "no sharpening texture".into())
}

const PAIRS: usize = 32;

struct Pass {
    heap: ID3D12DescriptorHeap,
    step: u32,
    next: usize,
    slots: [Weak<Flight>; PAIRS],
    pipelines: [Option<Arc<Pipeline>>; SHADERS.len()],
    scratch: Option<Scratch>,
}

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Self, String> {
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        // SAFETY: two consecutive views for each flight.
        let (heap, step) = unsafe {
            let heap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: 2 * PAIRS as u32,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    ..Default::default()
                })
                .map_err(err("sharpening views"))?;
            (heap, device.GetDescriptorHandleIncrementSize(kind))
        };
        Ok(Self {
            heap,
            step,
            next: 0,
            slots: Default::default(),
            pipelines: Default::default(),
            scratch: None,
        })
    }

    fn source(
        &mut self,
        device: &ID3D12Device,
        size: [u32; 2],
        format: DXGI_FORMAT,
        mode: Mode,
    ) -> Result<ID3D12Resource, String> {
        let same = self
            .scratch
            .as_mut()
            .filter(|s| s.size == size && s.format == format);
        if same.as_ref().is_none_or(|s| s.checked != mode) && !usable(device, format, mode) {
            return Err(format!("unsupported views for {format:?}"));
        }
        if let Some(s) = same {
            s.checked = mode;
            return Ok(s.texture.clone());
        }
        let texture = texture(device, size, format)?;
        self.scratch = Some(Scratch {
            size,
            format,
            checked: mode,
            texture: texture.clone(),
        });
        Ok(texture)
    }

    fn prepare(
        &mut self,
        device: &ID3D12Device,
        output: &ID3D12Resource,
        d: D3D12_RESOURCE_DESC,
        filter: Filter,
    ) -> Result<Option<Arc<Flight>>, String> {
        if d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
            || d.SampleDesc.Count != 1
            || d.DepthOrArraySize != 1
            || !d.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
        {
            return Err("the output is not a writable 2D texture".into());
        }
        let size = [d.Width as u32, d.Height];
        let format =
            typed(d.Format).ok_or_else(|| format!("unsupported output format {:?}", d.Format))?;
        // A full ring is transient. Send this frame straight to the output.
        let Some(slot) = (0..PAIRS)
            .map(|i| (self.next + i) % PAIRS)
            .find(|&i| self.slots[i].strong_count() == 0)
        else {
            return Ok(None);
        };
        let index = filter.index();
        let src = self.source(device, size, format, filter.mode)?;
        let pipeline = &mut self.pipelines[index];
        if pipeline.is_none() {
            *pipeline = Some(Arc::new(Pipeline::new(device, SHADERS[index])?));
        }
        let read = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        let write = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_UAV::default(),
            },
        };
        let offset = 2 * slot as u32 * self.step;
        // SAFETY: exclusive pass lock and no live flight for this pair.
        let table = unsafe {
            let start = self.heap.GetCPUDescriptorHandleForHeapStart().ptr + offset as usize;
            device.CreateShaderResourceView(
                &src,
                Some(&read),
                D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start },
            );
            device.CreateUnorderedAccessView(
                output,
                None::<&ID3D12Resource>,
                Some(&write),
                D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: start + self.step as usize,
                },
            );
            D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: self.heap.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(offset),
            }
        };
        let flight = Arc::new(Flight {
            src,
            _output: output.clone(),
            heap: self.heap.clone(),
            table,
            pipeline: pipeline.as_ref().unwrap().clone(),
            size,
            filter,
        });
        self.slots[slot] = Arc::downgrade(&flight);
        self.next = (slot + 1) % PAIRS;
        Ok(Some(flight))
    }
}

pub(super) fn prepare_dlss_target(
    device: &ID3D12Device,
    output: &ID3D12Resource,
    size: [u32; 2],
    hdr: bool,
) -> Option<Arc<Flight>> {
    if !active() {
        return None;
    }
    let mode = mode();
    // SAFETY: the recorder holds the output. A partial viewport would
    // sample unwritten scratch pixels, so let NGX handle it directly.
    let desc = unsafe { output.GetDesc() };
    if (desc.Width, desc.Height) != (u64::from(size[0]), size[1]) {
        return None;
    }
    static TILE: OnceLock<bool> = OnceLock::new();
    let tile = hdr
        && mode == Mode::Rcas
        && *TILE.get_or_init(|| {
            larp_core::switch::word(
                "LARP_SHARPEN_RCAS_TILE",
                &["1", "on", "true", "yes", "0", "off", "false", "no"],
            )
            .is_some_and(|s| matches!(s, "1" | "on" | "true" | "yes"))
        });
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let filter = Filter {
        mode,
        hdr,
        tile,
        strength: strength(),
    };
    let index = filter.index();
    if filter.strength == 0.0 || cache.failed[index] == Some(desc) {
        return None;
    }
    let mut prepare = || {
        if cache.pass.is_none() {
            cache.pass = Some(Pass::new(device)?);
        }
        cache
            .pass
            .as_mut()
            .unwrap()
            .prepare(device, output, desc, filter)
    };
    match prepare() {
        Ok(flight) => {
            cache.failed[index] = None;
            flight
        }
        Err(why) => {
            cache.failed[index] = Some(desc);
            GIVEN_UP[mode as usize].get_or_init(|| {
                tracing::warn!(?mode, "skipping sharpening for this output: {why}");
                why
            });
            None
        }
    }
}

pub(crate) struct Flight {
    pub(super) src: ID3D12Resource,
    _output: ID3D12Resource,
    heap: ID3D12DescriptorHeap,
    table: D3D12_GPU_DESCRIPTOR_HANDLE,
    pipeline: Arc<Pipeline>,
    size: [u32; 2],
    filter: Filter,
}

impl Flight {
    pub(super) fn mode(&self) -> Mode {
        self.filter.mode
    }

    /// Recorder::upscale holds the output in UAV layout across this whole call.
    pub(super) fn record(&self, list: &ID3D12GraphicsCommandList7) {
        let [w, h] = self.size;
        let Filter {
            mode,
            hdr,
            strength,
            ..
        } = self.filter;
        let params = [w, h, strength.to_bits(), 0];
        let config;
        let (words, data, block) = if mode == Mode::Nis {
            config = nis_config(strength, w, h, hdr);
            (NIS_CONSTANTS, std::ptr::from_ref(&config).cast(), NIS_BLOCK)
        } else {
            (4, params.as_ptr().cast(), 8)
        };
        let uav = (
            D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS,
            D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
            D3D12_BARRIER_SYNC_ALL,
        );
        let srv = (
            D3D12_BARRIER_LAYOUT_SHADER_RESOURCE,
            D3D12_BARRIER_ACCESS_SHADER_RESOURCE,
            D3D12_BARRIER_SYNC_COMPUTE_SHADING,
        );
        transition(list, &self.src, uav, srv);
        // SAFETY: an isolated graphics list. This flight keeps both textures,
        // the descriptor table and its pipeline alive through submission.
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&self.pipeline.root);
            list.SetPipelineState(&self.pipeline.state);
            list.SetComputeRoot32BitConstants(0, words, data, 0);
            list.SetComputeRootDescriptorTable(1, self.table);
            list.Dispatch(w.div_ceil(block), h.div_ceil(block), 1);
        }
        transition(list, &self.src, srv, uav);
    }
}

type Usage = (
    D3D12_BARRIER_LAYOUT,
    D3D12_BARRIER_ACCESS,
    D3D12_BARRIER_SYNC,
);

fn transition(
    list: &ID3D12GraphicsCommandList7,
    resource: &ID3D12Resource,
    from: Usage,
    to: Usage,
) {
    // SAFETY: the barrier borrows the live texture only for this call.
    unsafe {
        let barrier = D3D12_TEXTURE_BARRIER {
            SyncBefore: from.2,
            SyncAfter: to.2,
            AccessBefore: from.1,
            AccessAfter: to.1,
            LayoutBefore: from.0,
            LayoutAfter: to.0,
            pResource: std::mem::transmute_copy(resource),
            Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE {
                IndexOrFirstMipLevel: u32::MAX,
                ..Default::default()
            },
            Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
        };
        list.Barrier(&[D3D12_BARRIER_GROUP {
            Type: D3D12_BARRIER_TYPE_TEXTURE,
            NumBarriers: 1,
            Anonymous: D3D12_BARRIER_GROUP_0 {
                pTextureBarriers: &barrier,
            },
        }]);
    }
}

#[cfg(test)]
mod tests;
