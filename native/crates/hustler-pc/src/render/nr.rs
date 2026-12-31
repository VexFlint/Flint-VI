// VODKA Continued, 2026-12-28. Use the last Neural Rendering evaluation for performance advice.
// VODKA Continued, 2026-12-27. Adapt Normal's live tuning and chained evaluation
// by amazedturnip via skuzadev, on Sinkleberg's Native integration (#445).
// https://git.gtahub.st/ClemEsBot1/vodka-continued/src/commit/b2676aa62d760f406d9b7a07502d420ffcee4076/crates/larp-gpu/src/dlss/nr.rs
// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! DLSS 5 Neural Rendering of the scene before frame generation and UI.
#![warn(dead_code)]
#[path = "nr_runtime.rs"]
mod runtime;
use super::{Map, ngx, succeeded};
use crate::render::framegen::{self, Inputs, SETS, turn};
pub(super) use runtime::{Models, discover};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

const NGX_FEATURE_NEURAL_RENDERING: i32 = 18;
const GIVE_UP_AFTER: u32 = 8;
const PROXY_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
const SHOW: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;

static ENABLED: AtomicBool = AtomicBool::new(false);
static SCALE: AtomicU32 = AtomicU32::new(1f32.to_bits());
static STOPPED: AtomicBool = AtomicBool::new(false);

// Normal's eight F10 controls. Each value has already passed the file/menu
// choice check. Keep only validated values here, including -1 for auto skin.
struct Controls {
    passes: AtomicU32,
    style: AtomicU32,
    strength: AtomicU32,
    detail: AtomicU32,
    tone: AtomicU32,
    skin: AtomicU32,
    mask: AtomicBool,
    preset: AtomicU32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Model {
    passes: u32,
    preset: u32,
    detail: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Tuning {
    model: Model,
    style: u32,
    strength: f32,
    tone: f32,
    skin: f32,
    mask: bool,
}

impl Controls {
    const fn new() -> Self {
        Self {
            passes: AtomicU32::new(1),
            style: AtomicU32::new(1),
            strength: AtomicU32::new(1f32.to_bits()),
            detail: AtomicU32::new(1f32.to_bits()),
            tone: AtomicU32::new(0),
            skin: AtomicU32::new((-1f32).to_bits()),
            mask: AtomicBool::new(true),
            preset: AtomicU32::new(0),
        }
    }

    fn set(&self, key: &str, value: Option<f64>) {
        let Some(def) = larp_game::normal::SETTINGS.iter().find(|s| s.key == key) else {
            return;
        };
        let Some(choice) = value
            .filter(|v| v.is_finite())
            .and_then(|v| def.choices.iter().find(|c| (c.value - v).abs() < 1e-6))
            .or_else(|| {
                def.choices
                    .iter()
                    .find(|c| Some(c.text) == def.target.layer_default())
            })
        else {
            return;
        };
        let n = choice.value as u32;
        let bits = (choice.value as f32).to_bits();
        use larp_game::normal::Target::*;
        match def.target {
            NeuralRenderingPasses => self.passes.store(n, Relaxed),
            NeuralRenderingStyle => self.style.store(n, Relaxed),
            NeuralRenderingStrength => self.strength.store(bits, Relaxed),
            NeuralRenderingDetail => self.detail.store(bits, Relaxed),
            NeuralRenderingLocalTone => self.tone.store(bits, Relaxed),
            NeuralRenderingSkinDetail => self.skin.store(bits, Relaxed),
            NeuralRenderingAutoMask => self.mask.store(n != 0, Relaxed),
            NeuralRenderingPreset => self.preset.store(n, Relaxed),
            _ => {}
        }
    }

    fn read(&self) -> Tuning {
        let number = |a: &AtomicU32| f32::from_bits(a.load(Relaxed));
        Tuning {
            model: Model {
                passes: self.passes.load(Relaxed),
                preset: self.preset.load(Relaxed),
                detail: number(&self.detail),
            },
            style: self.style.load(Relaxed),
            strength: number(&self.strength),
            tone: number(&self.tone),
            skin: number(&self.skin),
            mask: self.mask.load(Relaxed),
        }
    }
}

static CONTROLS: Controls = Controls::new();
// F10 needs a coherent snapshot of the last evaluation, including
// the option values that actually reached the model on that frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Report {
    #[default]
    Waiting,
    Paused(u32),
    Applied {
        scale: f32,
        tuning: Tuning,
        passes: u32,
    },
}

static REPORT: Mutex<Report> = Mutex::new(Report::Waiting);

fn publish(value: Report) {
    *REPORT.lock().unwrap_or_else(|e| e.into_inner()) = value;
}

impl Report {
    fn applied(self) -> bool {
        matches!(self, Self::Applied { .. })
    }

    fn line(self, scale: f32, requested: Tuning) -> String {
        match self {
            Self::Waiting => "Waiting for depth and motion vectors from DLSS, FSR or XeSS.".into(),
            Self::Paused(required) => {
                format!("Paused for GPU memory. Waiting for {required} stable frames.")
            }
            Self::Applied {
                scale: applied,
                tuning,
                passes,
            } => {
                let state = if scale == applied && tuning == requested {
                    "Active"
                } else {
                    "Updating"
                };
                let style = match tuning.style {
                    0 => "standard",
                    2 => "cinematic",
                    _ => "natural",
                };
                let preset = match tuning.model.preset {
                    1 => "A",
                    2 => "B",
                    _ => "auto",
                };
                let asked = tuning.model.passes;
                let count = if passes < asked {
                    format!("{passes}x ({asked}x set)")
                } else {
                    format!("{passes}x")
                };
                format!(
                    "{state}: {:.0}% resolution, {count}, {style}, {preset}, {:.0}% strength.",
                    applied * 100.0,
                    tuning.strength * 100.0
                )
            }
        }
    }
}

pub(crate) fn configure(key: &str, value: Option<f64>) {
    CONTROLS.set(key, value);
}

pub(crate) fn applied() -> bool {
    active() && REPORT.lock().unwrap_or_else(|e| e.into_inner()).applied()
}

pub(crate) fn status() -> String {
    if STOPPED.load(Relaxed) {
        return "Neural Rendering stopped. See the play log. Restart to retry.".into();
    }
    if !ENABLED.load(Relaxed) {
        return String::new();
    }
    let model = ngx().map(|ngx| ngx.nr.as_ref().map(|m| m.blocked()).map_err(|why| *why));
    if let Some(reason) = inactive_reason(model, upscaling()) {
        return reason.into();
    }
    let snapshot = *REPORT.lock().unwrap_or_else(|e| e.into_inner());
    snapshot.line(f32::from_bits(SCALE.load(Relaxed)), CONTROLS.read())
}

// Model discovery is independent of DLSS Super Resolution. FSR and
// XeSS can also provide guides. An idle upscaler needs a different remedy.
fn inactive_reason(model: Option<Result<bool, &'static str>>, upscaling: bool) -> Option<&'static str> {
    match model {
        Some(Err(reason)) => Some(reason),
        Some(Ok(true)) => Some("This frame generation mode conflicts with Neural Rendering."),
        _ if !upscaling => Some("Enable DLSS, FSR or XeSS upscaling to use Neural Rendering."),
        None => Some("Neural Rendering needs NVIDIA support and a compatible model."),
        Some(Ok(false)) => None,
    }
}

pub(crate) fn choose(on: bool) {
    if ENABLED.swap(on, Relaxed) != on {
        publish(Report::Waiting);
    }
}

fn selected_scale(value: Option<f64>) -> f32 {
    let Some(v) = value.filter(|n| n.is_finite()) else {
        return 1.0;
    };
    // Normal chooses the larger of two equally close scales.
    [1.0f32, 0.75, 0.5, 0.25]
        .into_iter()
        .min_by(|&a, &b| (a - v as f32).abs().total_cmp(&(b - v as f32).abs()))
        .unwrap_or(1.0)
}

pub(crate) fn choose_scale(scale: Option<f64>) {
    SCALE.store(selected_scale(scale).to_bits(), Relaxed);
}

// Warp can supply depth and motion at native resolution when an
// upscaler was requested but never became active. Those are not NR guides.
fn upscaling() -> bool {
    !super::switched_off() && super::active()
}

pub(in crate::render) fn active() -> bool {
    ENABLED.load(Relaxed)
        && upscaling()
        && !STOPPED.load(Relaxed)
        && ngx().is_some_and(|ngx| ngx.nr.as_ref().is_ok_and(|models| !models.blocked()))
}

/// The model's working size for a picture of `size` at `scale`: even, and
/// at least 64 pixels a side (the picture's own size at a scale of 1).
fn work_size(size: [u32; 2], scale: f32) -> [u32; 2] {
    if scale >= 1.0 {
        return size;
    }
    let side = |v: u32| (((v as f32 * scale).round() as u32) & !1).clamp(64.min(v), v);
    [side(size[0]), side(size[1])]
}

/// A motion vector scale as the upscalers take it: 0 says none, which is 1.
fn scale_or_one(v: f32) -> f32 {
    if v == 0.0 { 1.0 } else { v }
}

/// The part of a guide texture the frame uses, within the texture: the
/// whole texture where the frame did not say (a size of 0).
fn guide_region(used: [u32; 2], texture: [u32; 2]) -> [u32; 2] {
    [
        if used[0] == 0 {
            texture[0]
        } else {
            used[0].min(texture[0])
        },
        if used[1] == 0 {
            texture[1]
        } else {
            used[1].min(texture[1])
        },
    ]
}

/// Root signature and compute pipeline for the embedded shader, with two tables per set.
struct Pass {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
}

/// The shader's constants, as its `Params`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Constants {
    mode: u32,
    hdr: u32,
    src_srgb: u32,
    same_size: u32,
    src: [u32; 2],
    work: [u32; 2],
    white: f32,
    max_ratio: f32,
    mix: f32,
    pad: f32,
}

const CONSTANT_WORDS: u32 = (size_of::<Constants>() / 4) as u32;
const _: () = assert!(CONSTANT_WORDS == 12);

/// Descriptors a frame takes: three views read and one written, for each
/// of the two passes.
const VIEWS_PER_FRAME: u32 = 8;

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Pass, String> {
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 3,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 3,
            },
        ];
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: CONSTANT_WORDS,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let code = include_bytes!(concat!(env!("OUT_DIR"), "/nr.dxil"));
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        // SAFETY: the descriptions point at live parameters, ranges, sampler
        // and code; the blob's bytes are used before it is dropped.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                .map_err(|e| format!("its root signature was refused ({e})"))?;
            let blob = blob.ok_or("no root signature blob")?;
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            let root: ID3D12RootSignature = device
                .CreateRootSignature(0, bytes)
                .map_err(|e| format!("its root signature was not made ({e})"))?;
            let pipeline: ID3D12PipelineState = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .map_err(|e| format!("its pipeline was not made ({e})"))?;
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: VIEWS_PER_FRAME * SETS as u32,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .map_err(|e| format!("its descriptor heap was not made ({e})"))?;
            Ok(Pass {
                device: device.clone(),
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                root,
                pipeline,
                views,
            })
        }
    }

    /// Records one dispatch over `groups_of` pixels into `list`: `read` as
    /// t0 to t2 (none: a null view), `target` as u0, with `constants`.
    /// Descriptors from `slot` on are written: no list still to run may
    /// use them.
    ///
    /// # Safety
    /// An open list of ours; the resources live and in the states the
    /// views ask for until the list has run.
    unsafe fn dispatch(
        &self,
        list: &ID3D12GraphicsCommandList,
        slot: u32,
        read: [Option<(&ID3D12Resource, DXGI_FORMAT)>; 3],
        target: (&ID3D12Resource, DXGI_FORMAT),
        constants: &Constants,
        groups_of: [u32; 2],
    ) {
        let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: self.cpu + ((slot + at) * self.step) as usize,
        };
        let srv = |format: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        // SAFETY: the caller's.
        unsafe {
            for (at, view) in read.iter().enumerate() {
                let at = cpu(at as u32);
                match view {
                    Some((resource, format)) => {
                        self.device
                            .CreateShaderResourceView(*resource, Some(&srv(*format)), at)
                    }
                    None => self.device.CreateShaderResourceView(
                        None::<&ID3D12Resource>,
                        Some(&srv(PROXY_FORMAT)),
                        at,
                    ),
                }
            }
            let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: target.1,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_UAV {
                        MipSlice: 0,
                        PlaneSlice: 0,
                    },
                },
            };
            self.device.CreateUnorderedAccessView(
                target.0,
                None::<&ID3D12Resource>,
                Some(&uav),
                cpu(3),
            );
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRoot32BitConstants(0, CONSTANT_WORDS, (&raw const *constants).cast(), 0);
            list.SetComputeRootDescriptorTable(
                1,
                D3D12_GPU_DESCRIPTOR_HANDLE {
                    ptr: self.gpu + u64::from(slot * self.step),
                },
            );
            list.Dispatch(groups_of[0].div_ceil(8), groups_of[1].div_ceil(8), 1);
        }
    }
}

/// Match Normal's dedicated-memory gate and per-pass estimate from
/// launcher/src/vram-model.json. Unlike Normal, Native retains SETS copies
/// of the work/output textures and reserves 768 MiB for streaming.
fn affordable(
    dedicated: u64,
    memory: Option<[u64; 2]>,
    size: [u32; 2],
    work: [u32; 2],
    requested: u32,
) -> u32 {
    let Some([used, budget]) = memory else {
        return 1;
    };
    if dedicated <= 8 << 30 || requested <= 1 {
        return 1;
    }
    let feature = feature_bytes(work);
    let surfaces = pixels(size)
        .saturating_add(pixels(work).saturating_mul(3))
        .saturating_mul(4 * SETS as u64);
    (2..=requested.min(3))
        .rev()
        .find(|&n| {
            let peak = used
                .saturating_add(surfaces)
                .saturating_add(feature.saturating_mul(u64::from(n)));
            !crate::render::card::low_memory(peak, budget)
        })
        .unwrap_or(1)
}

fn pixels([w, h]: [u32; 2]) -> u64 {
    u64::from(w) * u64::from(h)
}

fn feature_bytes(work: [u32; 2]) -> u64 {
    (260 + (160.0 * pixels(work) as f64 / 2_073_600.0).round() as u64).saturating_mul(1 << 20)
}

// Normal waits for 300 stable frames after a memory pause and backs off
// on a relapse within 600 frames. Native reserves a set per flight.
const STABLE: u32 = 300;

#[derive(Default)]
struct Pressure {
    required: u32,
    good: u32,
    retry: Option<(u64, u32)>,
    limit: Option<(u32, u32)>,
}

impl Pressure {
    fn allowed(&mut self, asked: u32) -> u32 {
        if let Some((previous, cap)) = self.limit {
            if previous == asked {
                return cap;
            }
            self.limit = None;
        }
        asked
    }

    fn observe(&mut self, frame: u64, short: bool, ready: bool) -> bool {
        if short && self.required == 0 {
            self.required = match self.retry {
                Some((at, waited)) if frame.saturating_sub(at) < 600 => {
                    (waited * 2).min(STABLE * 32)
                }
                _ => STABLE,
            };
        }
        if self.required == 0 {
            return true;
        }
        self.good = if !short && ready { self.good + 1 } else { 0 };
        if self.good < self.required {
            return false;
        }
        self.retry = Some((frame, self.required));
        self.required = 0;
        self.good = 0;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Selection {
    scale: f32,
    model: Model,
}

#[derive(Default)]
struct SelectionDelay {
    applied: Option<Selection>,
    pending: Option<(Selection, Instant)>,
}

impl SelectionDelay {
    // Let repeated F10 changes settle before replacing the temporal histories.
    fn update(&mut self, selected: Selection, now: Instant) -> Selection {
        match (self.applied, self.pending) {
            (None, _) => self.applied = Some(selected),
            (Some(current), _) if selected == current => self.pending = None,
            (_, Some((value, since))) if selected == value => {
                if now.duration_since(since) >= Duration::from_millis(250) {
                    self.applied = Some(selected);
                    self.pending = None;
                }
            }
            _ => self.pending = Some((selected, now)),
        }
        self.applied.unwrap()
    }
}

impl Tuning {
    fn set(self, map: &Map) {
        map.set_f32(c"DLSSNR.Intensity", 1.0);
        map.set_u32(c"DLSSNR.Style", self.style);
        map.set_f32(c"DLSSNR.LocalStructureStrength", self.model.detail);
        map.set_f32(c"DLSSNR.LocalToneStrength", self.tone);
        map.set_f32(c"DLSSNR.SkinStructureStrength", self.skin);
        map.set_u32(c"DLSSNR.UseAutoMask", u32::from(self.mask));
    }
}

fn configure_creation(map: &Map, [width, height]: [u32; 2], tuning: Tuning) {
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", width);
    map.set_u32(c"DLSSNR.Height", height);
    map.set_u32(c"CreationNodeMask", 1);
    map.set_u32(c"VisibilityNodeMask", 1);
    map.set_u32(c"DLSSNR.Hint.Render.Preset", tuning.model.preset);
    tuning.set(map);
    map.set_u32(c"DLSSNR.UICorrection", 1);
    for name in [
        c"DLSSNR.ControlMask",
        c"DLSSNR.UI",
        c"DLSSNR.UIAlpha",
        c"DLSSNR.Backbuffer",
    ] {
        map.set_resource(name, std::ptr::null_mut());
    }
    for name in [
        c"DLSSNR.UISubrectBaseX",
        c"DLSSNR.UISubrectBaseY",
        c"DLSSNR.UISubrectWidth",
        c"DLSSNR.UISubrectHeight",
        c"DLSSNR.UIAlphaSubrectBaseX",
        c"DLSSNR.UIAlphaSubrectBaseY",
        c"DLSSNR.UIAlphaSubrectWidth",
        c"DLSSNR.UIAlphaSubrectHeight",
        c"DLSSNR.BackbufferSubrectBaseX",
        c"DLSSNR.BackbufferSubrectBaseY",
        c"DLSSNR.BackbufferSubrectWidth",
        c"DLSSNR.BackbufferSubrectHeight",
    ] {
        map.set_u32(name, 0);
    }
}

struct Frame<'a> {
    color: &'a ID3D12Resource,
    output: &'a ID3D12Resource,
    inputs: &'a Inputs,
    size: [u32; 2],
    reset: bool,
}

/// What the model reads at an evaluation: the frame's resources, the part
/// of each it uses, and how its guides are encoded.
fn set_evaluation(map: &Map, frame: &Frame, tuning: Tuning) {
    let Frame {
        color,
        output,
        inputs,
        size,
        reset,
    } = frame;
    map.set_resource(c"DLSSNR.Color", color.as_raw());
    map.set_resource(c"DLSSNR.Depth", inputs.copies.depth.as_raw());
    map.set_resource(c"DLSSNR.MVec", inputs.copies.motion.as_raw());
    map.set_resource(c"DLSSNR.Output", output.as_raw());
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", size[0]);
    map.set_u32(c"DLSSNR.Height", size[1]);
    map.set_u32(
        c"DLSSNR.DepthInverted",
        u32::from(inputs.said.depth_inverted),
    );
    map.set_u32(c"DLSSNR.Reset", u32::from(*reset));
    let extent = |texture: &ID3D12Resource| {
        // SAFETY: a live resource.
        let desc = unsafe { texture.GetDesc() };
        [desc.Width as u32, desc.Height]
    };
    let depth = guide_region(inputs.said.render, extent(&inputs.copies.depth));
    let vectors = guide_region(inputs.said.motion_size, extent(&inputs.copies.motion));
    for (base_x, base_y, width, height, region) in [
        (
            c"DLSSNR.ColorSubrectBaseX",
            c"DLSSNR.ColorSubrectBaseY",
            c"DLSSNR.ColorSubrectWidth",
            c"DLSSNR.ColorSubrectHeight",
            *size,
        ),
        (
            c"DLSSNR.OutputSubrectBaseX",
            c"DLSSNR.OutputSubrectBaseY",
            c"DLSSNR.OutputSubrectWidth",
            c"DLSSNR.OutputSubrectHeight",
            *size,
        ),
        (
            c"DLSSNR.DepthSubrectBaseX",
            c"DLSSNR.DepthSubrectBaseY",
            c"DLSSNR.DepthSubrectWidth",
            c"DLSSNR.DepthSubrectHeight",
            depth,
        ),
        (
            c"DLSSNR.MVecSubrectBaseX",
            c"DLSSNR.MVecSubrectBaseY",
            c"DLSSNR.MVecSubrectWidth",
            c"DLSSNR.MVecSubrectHeight",
            vectors,
        ),
    ] {
        map.set_u32(base_x, 0);
        map.set_u32(base_y, 0);
        map.set_u32(width, region[0]);
        map.set_u32(height, region[1]);
    }
    // The title's own encoding, as its upscaler is told it.
    map.set_f32(
        c"DLSSNR.MVecScaleX",
        scale_or_one(inputs.said.motion_scale[0]),
    );
    map.set_f32(
        c"DLSSNR.MVecScaleY",
        scale_or_one(inputs.said.motion_scale[1]),
    );
    tuning.set(map);
}

fn texture(
    device: &ID3D12Device,
    [w, h]: [u32; 2],
    format: DXGI_FORMAT,
    state: D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: w.into(),
        Height: h,
        Format: format,
        MipLevels: 1,
        DepthOrArraySize: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: if state == D3D12_RESOURCE_STATE_COMMON {
            D3D12_RESOURCE_FLAG_NONE
        } else {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        },
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let mut made = None;
    // SAFETY: plain texture creation, one subresource.
    unsafe {
        device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)
    }
    .map_err(crate::d3d::err("a neural rendering texture"))?;
    made.ok_or_else(|| "No neural rendering texture".into())
}

#[derive(PartialEq, Eq, Clone, Copy)]
struct Shape {
    size: [u32; 2],
    work: [u32; 2],
    format: DXGI_FORMAT,
    hdr: bool,
}

impl Shape {
    fn fits(self, memory: Option<[u64; 2]>, resuming: bool) -> bool {
        let Some([used, budget]) = memory else {
            return false;
        };
        let surfaces = pixels(self.size)
            .saturating_add(pixels(self.work).saturating_mul(2))
            .saturating_mul(4 * SETS as u64);
        let required = if resuming {
            surfaces.max(feature_bytes(self.work))
        } else {
            surfaces
        };
        budget.saturating_sub(used) >= required
    }

    fn of(
        source: &ID3D12Resource,
        size: [u32; 2],
        format: DXGI_FORMAT,
        hdr: bool,
        scale: f32,
    ) -> Option<Self> {
        // SAFETY: live scene texture, as described to the compositor.
        let desc = unsafe { source.GetDesc() };
        if !matches!(
            format,
            DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R10G10B10A2_UNORM
        ) || (hdr && format != DXGI_FORMAT_R10G10B10A2_UNORM)
            || desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
            || desc.Width != u64::from(size[0])
            || desc.Height != size[1]
            || size.iter().any(|&v| v < 64)
            || desc.MipLevels != 1
            || desc.DepthOrArraySize != 1
            || desc.SampleDesc.Count != 1
            || desc
                .Flags
                .contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
        {
            return None;
        }
        Some(Self {
            size,
            work: work_size(size, scale),
            format,
            hdr,
        })
    }

    // BGRA typed UAV stores are optional. The compositor samples logical RGBA.
    fn store(self) -> DXGI_FORMAT {
        if self.format == DXGI_FORMAT_B8G8R8A8_UNORM {
            PROXY_FORMAT
        } else {
            self.format
        }
    }

    fn constants(self, strength: f32) -> Constants {
        Constants {
            hdr: self.hdr.into(),
            same_size: (self.size == self.work).into(),
            src: self.size,
            work: self.work,
            white: crate::render::hdr::paper_white(),
            max_ratio: 2.0,
            mix: strength,
            ..Default::default()
        }
    }
}

struct Set {
    slot: u32,
    shape: Shape,
    proxy: ID3D12Resource,
    model: ID3D12Resource,
    ping: Option<ID3D12Resource>,
    resolved: ID3D12Resource,
}

impl Set {
    fn new(device: &ID3D12Device, shape: Shape, index: usize) -> Result<Self, String> {
        Ok(Self {
            slot: index as u32 * VIEWS_PER_FRAME,
            shape,
            proxy: texture(device, shape.work, PROXY_FORMAT, READ)?,
            model: texture(device, shape.work, PROXY_FORMAT, WRITE)?,
            ping: None,
            resolved: texture(device, shape.size, shape.store(), SHOW)?,
        })
    }

    // The source stays in the engine's COMMON layout, just as for the screen draw.
    fn encode(
        &self,
        pass: &Pass,
        list: &ID3D12GraphicsCommandList7,
        source: &ID3D12Resource,
        constants: &Constants,
    ) {
        // SAFETY: this set and both tables are exclusive until the flight retires.
        unsafe {
            turn(list, &self.proxy, READ, WRITE);
            pass.dispatch(
                list,
                self.slot,
                [Some((source, self.shape.format)), None, None],
                (&self.proxy, PROXY_FORMAT),
                constants,
                self.shape.work,
            );
            turn(list, &self.proxy, WRITE, READ);
        }
    }

    /// The original proxy is immutable. A second pass reads model, writes ping.
    /// A third reads ping, writes model. Restore both even on a mid-chain error.
    fn chain(
        &self,
        list: &ID3D12GraphicsCommandList7,
        count: usize,
        mut run: impl FnMut(usize, &ID3D12Resource, &ID3D12Resource) -> u32,
    ) -> Result<&ID3D12Resource, (usize, u32)> {
        debug_assert!((1..=3).contains(&count));
        let mut color = &self.proxy;
        for i in 0..count {
            let output = if i % 2 == 0 {
                &self.model
            } else {
                self.ping.as_ref().expect("stacking has an extra surface")
            };
            if i != 0 {
                // SAFETY: this slot belongs exclusively to the current list.
                unsafe { turn(list, color, WRITE, READ) };
            }
            let code = run(i, color, output);
            if i != 0 {
                // SAFETY: balances the transition immediately above.
                unsafe { turn(list, color, READ, WRITE) };
            }
            if !succeeded(code) {
                return Err((i, code));
            }
            color = output;
        }
        Ok(color)
    }

    fn resolve(
        &self,
        pass: &Pass,
        list: &ID3D12GraphicsCommandList7,
        source: &ID3D12Resource,
        output: &ID3D12Resource,
        constants: Constants,
    ) {
        // SAFETY: NGX returns the model output in UAV state. Bind the entire
        // pipeline again and leave the result ready for both graphics draws.
        unsafe {
            turn(list, output, WRITE, READ);
            turn(list, &self.resolved, SHOW, WRITE);
            pass.dispatch(
                list,
                self.slot + 4,
                [
                    Some((source, self.shape.format)),
                    Some((&self.proxy, PROXY_FORMAT)),
                    Some((output, PROXY_FORMAT)),
                ],
                (&self.resolved, self.shape.store()),
                &Constants {
                    mode: 1,
                    ..constants
                },
                self.shape.size,
            );
            turn(list, &self.resolved, WRITE, SHOW);
            turn(list, output, READ, WRITE);
        }
    }
}

struct Run {
    // Each pass needs its own temporal history. Never feed the model's output
    // back into the same feature, or overwrite the proxy used for HDR resolve.
    features: Vec<runtime::Feature>,
    requested: Model,
    pass: Pass,
    sets: Vec<Arc<Set>>,
}

// Held by the submitting Flight, including lists on which create or evaluate failed.
#[derive(Clone)]
pub(in crate::render) struct Held {
    // Drop the slot reference before the run can become uniquely owned.
    _set: Option<Arc<Set>>,
    _copies: Arc<framegen::Copies>,
    _run: Arc<Run>,
}

#[derive(Default)]
pub(in crate::render) struct State {
    selection: SelectionDelay,
    pressure: Pressure,
    frame: u64,
    run: Option<Arc<Run>>,
    backend: std::sync::Weak<runtime::Backend>,
    retiring: std::sync::Weak<Run>,
    creating: bool,
    // A failed optional pass can still be referenced by its creation list.
    // Shrink only after every flight has released this run.
    keep: Option<usize>,
    next: usize,
    gap: bool,
    failures: u32,
}

type Output = (ID3D12Resource, DXGI_FORMAT);

impl State {
    fn evaluated(failures: &mut u32, code: u32) -> Result<bool, String> {
        if succeeded(code) {
            *failures = 0;
            return Ok(true);
        }
        *failures += 1;
        if code == runtime::OUT_OF_DATE || *failures >= GIVE_UP_AFTER {
            return Err(format!(
                "Feature 18 refused {failures} evaluations (last {code:#x})"
            ));
        }
        Ok(false)
    }

    pub(in crate::render) fn discard(&mut self) {
        if let Some(run) = self.run.take() {
            self.retiring = Arc::downgrade(&run);
            publish(Report::Waiting);
        }
        self.keep = None;
        self.gap = true;
    }

    fn missing_guides(&mut self, short: bool, passes: u32) {
        self.gap = true;
        self.pressure.good = 0;
        if short && let Some(run) = &self.run {
            if run.features.len() > 1 {
                self.pressure.limit = Some((passes, 1));
            }
            // No evaluation will arrive to trim this stack. Retire the
            // entire run, keeping outstanding flights alive through Held.
            self.pressure.observe(self.frame, true, false);
            self.discard();
        }
        publish(if self.pressure.required > 0 {
            Report::Paused(self.pressure.required)
        } else {
            Report::Waiting
        });
    }

    pub(in crate::render) fn present(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        source: &ID3D12Resource,
        size: [u32; 2],
        format: DXGI_FORMAT,
        hdr: bool,
        inputs: Option<&Inputs>,
        held: &mut Option<Held>,
    ) -> Option<Output> {
        self.frame = self.frame.saturating_add(1);
        if !active() {
            if self.selection.applied.is_some() {
                publish(Report::Waiting);
            }
            self.selection = SelectionDelay::default();
            self.pressure.good = 0;
            self.discard();
            return None;
        }
        let mut tuning = CONTROLS.read();
        let selection = self.selection.update(
            Selection {
                model: tuning.model,
                scale: f32::from_bits(SCALE.load(Relaxed)),
            },
            Instant::now(),
        );
        tuning.model = selection.model;
        let shape = inputs.and_then(|_| Shape::of(source, size, format, hdr, selection.scale));
        let (Some(inputs), Some(shape)) = (inputs, shape) else {
            self.missing_guides(crate::render::card::short(), tuning.model.passes);
            return None;
        };
        match self.record(
            device,
            list,
            source,
            shape,
            inputs,
            held,
            tuning,
            selection.scale,
        ) {
            Ok(result) => result,
            Err(why) => {
                if !STOPPED.swap(true, Relaxed) {
                    tracing::warn!("DLSS NR disabled for this session: {why}");
                }
                self.discard();
                None
            }
        }
    }

    fn record(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        source: &ID3D12Resource,
        shape: Shape,
        inputs: &Inputs,
        held: &mut Option<Held>,
        tuning: Tuning,
        scale: f32,
    ) -> Result<Option<Output>, String> {
        use crate::render::card;
        if let Some(run) = &self.run
            && (run.sets[0].shape != shape || run.requested != tuning.model)
        {
            self.discard();
        }
        // Drop optional passes before pausing the whole model. Only look
        // up the DXGI budget on creation, under pressure or during recovery.
        let short = card::short();
        let shedding = short && self.run.as_ref().is_some_and(|r| r.features.len() > 1);
        if shedding {
            self.keep = Some(1);
            self.pressure.limit = Some((tuning.model.passes, 1));
        }
        let memory = if self.run.is_none() || short {
            card::memory_used()
        } else {
            None
        };
        let starting = self.run.is_none() && self.retiring.strong_count() == 0;
        let too_large = starting && card::get().is_some() && !shape.fits(memory, false);
        let over = short && memory.is_some_and(|[used, budget]| used > budget);
        if !shedding
            && !self.pressure.observe(
                self.frame,
                over || too_large,
                starting && shape.fits(memory, true),
            )
        {
            self.discard();
            publish(Report::Paused(self.pressure.required));
            return Ok(None);
        }
        if self.run.is_none() {
            publish(Report::Waiting);
            // A resize, quick Off/On or preset change must not double the live
            // model allocation while old presents still own their resources.
            if self.retiring.strong_count() != 0 {
                return Ok(None);
            }
            let backend = match self.backend.upgrade() {
                Some(session) => session,
                None => Arc::new(runtime::Backend::open(device)?),
            };
            self.backend = Arc::downgrade(&backend);
            let pass = Pass::new(device)?;
            let mut target = 1;
            let allowed = self.pressure.allowed(tuning.model.passes);
            if allowed > 1 && !short {
                target = affordable(
                    card::get().map_or(0, |card| card.memory),
                    memory,
                    shape.size,
                    shape.work,
                    allowed,
                );
            }
            let mut sets = (0..SETS)
                .map(|index| Set::new(device, shape, index))
                .collect::<Result<Vec<_>, _>>()?;
            if target > 1 {
                for set in &mut sets {
                    match texture(device, shape.work, PROXY_FORMAT, WRITE) {
                        Ok(ping) => set.ping = Some(ping),
                        Err(why) => {
                            tracing::warn!(
                                "DLSS NR using one pass, extra surface unavailable: {why}"
                            );
                            target = 1;
                            break;
                        }
                    }
                }
            }
            // Prepare all maps before recording any commands. Even a failed
            // create can leave references in the submitted command list.
            let mut features = Vec::with_capacity(target as usize);
            for i in 0..target {
                match runtime::Feature::prepare(&backend, |map| {
                    configure_creation(map, shape.work, tuning)
                }) {
                    Ok(feature) => features.push(feature),
                    Err(why) if i == 0 => return Err(why.into()),
                    Err(why) => {
                        tracing::warn!(i, "DLSS NR optional pass unavailable: {why}");
                        break;
                    }
                }
            }
            if features.len() < target as usize || target < tuning.model.passes {
                self.pressure.limit = Some((tuning.model.passes, features.len() as u32));
            }
            if features.len() == 1 {
                for set in &mut sets {
                    set.ping = None;
                }
            }
            let mut failed = None;
            for (i, feature) in features.iter_mut().enumerate() {
                let code = feature.create(list);
                if !succeeded(code) || !feature.created() {
                    failed = Some((i, code));
                    break;
                }
            }
            let sets = sets.into_iter().map(Arc::new).collect();
            let run = Arc::new(Run {
                features,
                requested: tuning.model,
                pass,
                sets,
            });
            *held = Some(Held {
                _run: run.clone(),
                _copies: inputs.copies.clone(),
                _set: None,
            });
            if let Some((i, code)) = failed {
                if i == 0 {
                    return Err(format!("Feature 18 creation failed ({code:#x})"));
                }
                tracing::warn!(i, "DLSS NR optional pass creation failed ({code:#x})");
                self.keep = Some(i);
            }
            self.run = Some(run);
            self.creating = true;
            self.gap = true;
            return Ok(None);
        }
        let run = self.run.as_mut().expect("created above");
        if let Some(keep) = self.keep {
            let Some(unique) = Arc::get_mut(run) else {
                publish(Report::Waiting);
                self.gap = true;
                return Ok(None);
            };
            unique.features.truncate(keep);
            self.pressure.limit = Some((tuning.model.passes, keep as u32));
            if keep == 1 {
                for set in &mut unique.sets {
                    Arc::get_mut(set)
                        .expect("a flight holds both run and set")
                        .ping = None;
                }
            }
            self.keep = None;
            self.gap = true;
        }
        // Wait for creation without blocking a present. A busy ring likewise
        // skips a frame instead of overwriting an in-flight descriptor table.
        if self.creating && Arc::strong_count(run) > 1 {
            return Ok(None);
        }
        self.creating = false;
        let Some(index) = (0..SETS)
            .map(|i| (self.next + i) % SETS)
            .find(|&i| Arc::strong_count(&run.sets[i]) == 1)
        else {
            publish(Report::Waiting);
            self.gap = true;
            return Ok(None);
        };
        self.next = (index + 1) % SETS;
        let set = &run.sets[index];
        *held = Some(Held {
            _run: run.clone(),
            _copies: inputs.copies.clone(),
            _set: Some(set.clone()),
        });
        let constants = shape.constants(tuning.strength);
        set.encode(&run.pass, list, source, &constants);
        let result = set.chain(list, run.features.len(), |i, color, output| {
            let frame = Frame {
                color,
                output,
                inputs,
                size: shape.work,
                reset: inputs.said.reset || self.gap,
            };
            run.features[i].evaluate(list, |map| set_evaluation(map, &frame, tuning))
        });
        let color = match result {
            Ok(color) => color,
            Err((i, code)) => {
                publish(Report::Waiting);
                self.gap = true;
                if i != 0 && code != runtime::OUT_OF_DATE {
                    tracing::warn!(
                        i,
                        "DLSS NR optional pass failed ({code:#x}), keeping the working passes"
                    );
                    self.keep = Some(i);
                } else {
                    Self::evaluated(&mut self.failures, code)?;
                }
                return Ok(None);
            }
        };
        self.failures = 0;
        self.gap = false;
        set.resolve(&run.pass, list, source, color, constants);
        publish(Report::Applied {
            scale,
            tuning,
            passes: run.features.len() as u32,
        });
        Ok(Some((set.resolved.clone(), shape.store())))
    }
}

#[cfg(test)]
#[path = "nr_tests.rs"]
mod tests;
