//! AMD Ray Regeneration (FSR Redstone) reflections denoiser behind `LARP_FSR_RR=1`
//! (v0.5.2 Step 3A: indirect specular reflections only, in-place into `T1[8]`).
//!
//! Runs before the title's `SpatialFilter_Std` (`63381c3250b287fa`) / `SpatialFilter`
//! (`ff6fdf23ce0b9048`) once per `(frame, T1[8] resource)`:
//! 1. `prepare` (`cs_5_1`) packs `T1[8]` + `T1[2]` hit distance into `noisy` (`RGBA16F`),
//!    `T1[7]` linear depth (`R32F`), `T0[66]` motion vectors + `dz` (`RGBA16F`), and
//!    `gbuffer::latest_for(full)` `oct24` normals + roughness (`RGBA16F`) and decoded
//!    specular albedo (`RGBA16F`).
//! 2. `ffxDispatch` (`FFX_DENOISER_SIGNAL_INDIRECT_SPECULAR`) writes `filtered` (`RGBA16F`)
//!    at the real `T1[8]` dimensions read from `GetDesc()`.
//! 3. `compose` (`cs_5_1`) blends `clamp(filtered, low, high)` back into `T1[8]` in-place
//!    (preserving mirror pixels `roughness <= 0.18`, skipping untraced/`z == 0`/non-finite).
//!
//! Silent fallback on any error or missing input: logs once and leaves the title pass
//! untouched. Requires RDNA 4 and `amd_fidelityfx_denoiser_dx12.dll` beside
//! `amd_fidelityfx_loader_dx12.dll` in `LARP_FSR_PATH`.

use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::ffx::{self, Header, Resource};
use crate::host::HostList;

pub(crate) const REFLECTION_FILTER_HASHES: [&str; 2] = ["63381c3250b287fa", "ff6fdf23ce0b9048"];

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

const GROUP: u32 = 8;
const PREPARE_CONSTANTS: u32 = 24;
const PREPARE_SRVS: u32 = 7;
const PREPARE_UAVS: u32 = 5;
const COMPOSE_CONSTANTS: u32 = 4;
const COMPOSE_SRVS: u32 = 5;
const COMPOSE_UAVS: u32 = 1;
const VIEWS_PER_SLOT: u32 = PREPARE_SRVS + PREPARE_UAVS + COMPOSE_SRVS + COMPOSE_UAVS;
const RING_SLOTS: usize = 6;
const RING_MOST: usize = 48;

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

#[repr(C)]
struct DenoiserSignal {
    input: Resource,
    output: Resource,
    checkerboard_origin: u32,
}

#[repr(C)]
struct DispatchIndirectSpecular {
    header: Header,
    signal: DenoiserSignal,
}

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
    assert!(std::mem::size_of::<DispatchIndirectSpecular>() == 120);
    assert!(std::mem::offset_of!(DispatchIndirectSpecular, signal) == 16);
    assert!(
        std::mem::offset_of!(DispatchIndirectSpecular, signal)
            + std::mem::offset_of!(DenoiserSignal, output)
            == 64
    );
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

// Root signatures are built in Rust without `[RootSignature(...)]` because
// Wine's `vkd3d-shader` drops embedded root signatures.
const PREPARE_HLSL: &str = r#"
cbuffer Constants : register(b0) {
    uint refl_w;
    uint refl_h;
    uint full_w;
    uint full_h;
    float scale_x;
    float scale_y;
    float reset_flag;
    float _pad;
    float4 previous_z;
    float4 camera_right;
    float4 camera_up;
    float4 camera_forward;
};

Texture2D<float4> radiance_in : register(t0);
Texture2D<float4> hit_in : register(t1);
Texture2D<float> depth_in : register(t2);
Texture2D<float4> motion_in : register(t3);
Texture2D<float4> normal_gloss_in : register(t4);
Texture2D<float4> specular_in : register(t5);
Texture2D<uint> rays_in : register(t6);

RWTexture2D<float> linear_depth_uav : register(u0);
RWTexture2D<float4> motion_vectors_uav : register(u1);
RWTexture2D<float4> normals_uav : register(u2);
RWTexture2D<float4> specular_albedo_uav : register(u3);
RWTexture2D<float4> noisy_uav : register(u4);

static const uint UNTRACED = 1u << 29;

float2 oct_normal(uint ray) {
    return float2((float)(ray & 4095u), (float)((ray >> 12) & 4095u)) / 4095.0;
}

int2 source_pixel(int2 p, uint ray, float z) {
    if ((ray & UNTRACED) == 0u || ray == 0xffffffffu) {
        return p;
    }
    static const int2 offsets[4] = {
        int2(-1, 0),
        int2(1, 0),
        int2(0, -1),
        int2(0, 1)
    };
    int2 best = int2(-1, -1);
    float best_err = 0.02;
    int2 max_p = int2((int)refl_w - 1, (int)refl_h - 1);
    [unroll]
    for (int i = 0; i < 4; ++i) {
        int2 q = clamp(p + offsets[i], int2(0, 0), max_p);
        uint cand = rays_in.Load(int3(q, 0));
        if ((cand & UNTRACED) != 0u) {
            continue;
        }
        float delta = abs(depth_in.Load(int3(q, 0)) - z) / max(z, 0.01);
        float2 diff = oct_normal(cand) - oct_normal(ray);
        float score = delta + dot(diff, diff);
        if (score < best_err) {
            best_err = score;
            best = q;
        }
    }
    return best;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= refl_w || id.y >= refl_h) {
        return;
    }
    int2 p = (int2)id.xy;
    uint ray = rays_in.Load(int3(p, 0));
    uint2 step_sz = max(uint2(full_w, full_h) / max(uint2(refl_w, refl_h), uint2(1u, 1u)), uint2(1u, 1u));
    uint2 sub = uint2((ray >> 24) & 1u, (ray >> 25) & 1u) * min(step_sz - 1u, uint2(1u, 1u));
    int2 q = (int2)min(id.xy * step_sz + sub, uint2(full_w - 1u, full_h - 1u));

    float2 inv_full = 1.0 / float2((float)full_w, (float)full_h);
    float z = depth_in.Load(int3(p, 0));
    float2 xy = (((float2)q + 0.5) * inv_full * 2.0 - 1.0) * float2(1.0, -1.0) * float2(scale_x, scale_y);
    float dz = dot(previous_z, float4(xy * z, z, 1.0)) - z;
    float2 mv = motion_in.Load(int3(q, 0)).xy * inv_full;

    float4 material = normal_gloss_in.Load(int3(q, 0));
    uint3 bytes = (uint3)round(saturate(material.gba) * 255.0);
    uint bits = bytes.x | (bytes.y << 8) | (bytes.z << 16);
    float2 oct = float2((float)(bits & 4095u), (float)((bits >> 12) & 4095u)) / 4095.0;

    float roughness = saturate(1.0 - material.r);
    float3 encoded = specular_in.Load(int3(q, 0)).rgb;
    float3 sq = encoded * encoded;
    float3 view_ray = normalize(xy.x * camera_right.xyz + xy.y * camera_up.xyz + camera_forward.xyz);
    float n_dot_v = dot(normalize(oct24(material.gba)), -view_ray);
    float3 spec_albedo = EnvBRDFApprox2(sq * (2.0 - sq), roughness * roughness, n_dot_v);

    int2 src = source_pixel(p, ray, z);
    bool valid = (ray != 0xffffffffu) && (src.x >= 0) && (z > 0.01) && (z < 5000.0);
    if (!valid) {
        src = p;
    }
    float dist = hit_in.Load(int3(src, 0)).x;
    float3 color = radiance_in.Load(int3(src, 0)).rgb;
    if (!valid || !all(isfinite(color)) || !isfinite(dz) || abs(dz) >= 65504.0 || !all(isfinite(mv)) || !all(abs(mv) < 65504.0)) {
        z = 0.0;
        mv = float2(0.0, 0.0);
        dz = 0.0;
        color = float3(0.0, 0.0, 0.0);
        dist = 0.0;
    }

    float3 guide = float3(oct, roughness);
    float4 signal = float4(color, (isfinite(dist) && dist >= 0.0 && dist < 65504.0) ? dist : 65504.0);

    bool traced = (ray & UNTRACED) == 0u;
    bool stable = (z > 0.0) && (roughness <= 0.18) && all(abs(mv) < 0.25 * inv_full);
    float age = (stable && traced) ? 1.0 : 0.0;
    if (stable && reset_flag == 0.0) {
        float prev_age = motion_vectors_uav[p].w;
        float prev_depth = linear_depth_uav[p];
        float3 delta = normals_uav[p].xyz - guide;
        if (prev_age > 0.0 && abs(prev_depth - (z + dz)) < 0.01 * z && dot(delta, delta) < 0.001) {
            float4 prior = noisy_uav[p];
            if (!traced && prev_age == 1.0) {
                signal = prior;
                age = 2.0;
            } else if (traced && abs(signal.w - prior.w) <= 0.25 * max(max(signal.w, prior.w), 0.01)) {
                float3 change = abs(signal.rgb - prior.rgb);
                float3 peak = max(signal.rgb, prior.rgb);
                float err = max(change.r, max(change.g, change.b)) / (0.012 + max(peak.r, max(peak.g, peak.b)));
                signal.rgb = lerp(signal.rgb, prior.rgb, 0.68 * (1.0 - smoothstep(0.4, 1.0, err)));
            }
        }
    }

    linear_depth_uav[p] = z;
    motion_vectors_uav[p] = float4(mv, dz, age);
    normals_uav[p] = float4(guide, 0.0);
    specular_albedo_uav[p] = float4(spec_albedo, 1.0);
    noisy_uav[p] = signal;
}
"#;

/// [`PREPARE_HLSL`] with the helpers it shares with DLSS Ray Reconstruction.
fn prepare_hlsl() -> String {
    format!("{}{PREPARE_HLSL}", super::convert::MATERIAL_HLSL)
}

const COMPOSE_HLSL: &str = r#"
cbuffer Constants : register(b0) {
    uint refl_w;
    uint refl_h;
    uint _p0;
    uint _p1;
};

Texture2D<float4> filtered_in : register(t0);
Texture2D<float4> noisy_in : register(t1);
Texture2D<float4> normals_in : register(t2);
Texture2D<uint> rays_in : register(t3);
Texture2D<float> depth_in : register(t4);

RWTexture2D<float4> radiance_out : register(u0);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= refl_w || id.y >= refl_h) {
        return;
    }
    int2 p = (int2)id.xy;
    if ((rays_in.Load(int3(p, 0)) & (1u << 29)) != 0u) {
        return;
    }
    float3 guide = normals_in.Load(int3(p, 0)).xyz;
    float z = depth_in.Load(int3(p, 0));
    if (z == 0.0) {
        return;
    }
    float3 source = noisy_in.Load(int3(p, 0)).rgb;
    if (guide.z <= 0.18) {
        radiance_out[p] = float4(source, 1.0);
        return;
    }
    float3 clean = filtered_in.Load(int3(p, 0)).rgb;
    if (!all(isfinite(clean))) {
        return;
    }
    float3 low = source;
    float3 high = source;
    static const int2 offsets[4] = {
        int2(-1, 0),
        int2(1, 0),
        int2(0, -1),
        int2(0, 1)
    };
    int2 max_p = int2((int)refl_w - 1, (int)refl_h - 1);
    [unroll]
    for (int i = 0; i < 4; ++i) {
        int2 q = clamp(p + offsets[i], int2(0, 0), max_p);
        if (abs(depth_in.Load(int3(q, 0)) - z) > 0.02 * z) {
            continue;
        }
        float3 delta = normals_in.Load(int3(q, 0)).xyz - guide;
        if (dot(delta, delta) > 0.01) {
            continue;
        }
        float3 sample_color = noisy_in.Load(int3(q, 0)).rgb;
        low = min(low, sample_color);
        high = max(high, sample_color);
    }
    float3 result = lerp(source, clamp(clean, low, high), smoothstep(0.18, 0.52, guide.z));
    radiance_out[p] = float4(result, 1.0);
}
"#;

pub(crate) fn is_reflection_filter_hash(hash: &str) -> bool {
    REFLECTION_FILTER_HASHES.contains(&hash)
}

fn ranges_for(srvs: u32, uavs: u32) -> [D3D12_DESCRIPTOR_RANGE; 2] {
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: at,
    };
    [
        range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, srvs, 0),
        range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, uavs, srvs),
    ]
}

fn params_for(constants: u32, ranges: &[D3D12_DESCRIPTOR_RANGE; 2]) -> [D3D12_ROOT_PARAMETER; 2] {
    [
        crate::host::root_param_constants(0, constants),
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
    ]
}

struct PassPipeline {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
}

impl PassPipeline {
    fn new(device: &ID3D12Device, hlsl: &str, constants: u32, srvs: u32, uavs: u32) -> Result<Self, String> {
        let code = crate::host::compile(hlsl, windows::core::s!("main"), windows::core::s!("cs_5_1"))
            .map_err(|e| format!("HLSL compile: {e}"))?;
        let ranges = ranges_for(srvs, uavs);
        let root = crate::host::root_signature_from_params(device, &params_for(constants, &ranges))
            .map_err(|e| format!("root signature: {e}"))?;
        // SAFETY: compiled DXBC blob and live root signature.
        let pso: ID3D12PipelineState = unsafe {
            device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })
        }
        .map_err(|e| format!("CreateComputePipelineState: {e}"))?;
        Ok(Self { root, pso })
    }
}

struct Pipelines {
    prepare: PassPipeline,
    compose: PassPipeline,
}

// SAFETY: D3D12 root signatures and pipeline states are free-threaded.
unsafe impl Send for Pipelines {}
// SAFETY: as above.
unsafe impl Sync for Pipelines {}

fn pipelines(device: &ID3D12Device) -> Result<&'static Pipelines, String> {
    static PIPELINES: OnceLock<Result<Pipelines, String>> = OnceLock::new();
    PIPELINES
        .get_or_init(|| {
            Ok(Pipelines {
                prepare: PassPipeline::new(device, &prepare_hlsl(), PREPARE_CONSTANTS, PREPARE_SRVS, PREPARE_UAVS)?,
                compose: PassPipeline::new(device, COMPOSE_HLSL, COMPOSE_CONSTANTS, COMPOSE_SRVS, COMPOSE_UAVS)?,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

struct Ring {
    heap: ID3D12DescriptorHeap,
    tokens: Vec<Arc<()>>,
    next: usize,
}

impl Ring {
    fn new(heap: ID3D12DescriptorHeap, slots: usize) -> Self {
        Self { heap, tokens: (0..slots).map(|_| Arc::new(())).collect(), next: 0 }
    }

    fn take(&mut self) -> Option<(usize, Arc<()>)> {
        let len = self.tokens.len();
        let slot = (0..len).map(|i| (self.next + i) % len).find(|&s| Arc::strong_count(&self.tokens[s]) == 1)?;
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        self.next = (slot + 1) % len;
        Some((slot, self.tokens[slot].clone()))
    }
}

struct HeldRing(Option<Ring>);
// SAFETY: D3D12 descriptor heaps are free-threaded; accessed under `RING` mutex.
unsafe impl Send for HeldRing {}
static RING: Mutex<HeldRing> = Mutex::new(HeldRing(None));

fn view_heap(device: &ID3D12Device, descriptors: u32) -> windows::core::Result<ID3D12DescriptorHeap> {
    // SAFETY: valid shader-visible CBV/SRV/UAV heap creation.
    unsafe {
        device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: descriptors,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            ..Default::default()
        })
    }
}

fn views_slot(list: &HostList, device: &ID3D12Device) -> Result<(ID3D12DescriptorHeap, usize), String> {
    let mut ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = ring.0.as_mut()
        && let Some((slot, token)) = r.take()
    {
        list.hold(Box::new(token));
        return Ok((r.heap.clone(), slot));
    }
    let slots = ring.0.as_ref().map_or(RING_SLOTS, |r| r.tokens.len() * 2);
    if slots <= RING_MOST {
        let heap = view_heap(device, VIEWS_PER_SLOT * slots as u32)
            .map_err(|e| format!("CreateDescriptorHeap: {e}"))?;
        let r = ring.0.insert(Ring::new(heap, slots));
        if let Some((slot, token)) = r.take() {
            list.hold(Box::new(token));
            return Ok((r.heap.clone(), slot));
        }
    }
    let heap = view_heap(device, VIEWS_PER_SLOT).map_err(|e| format!("CreateDescriptorHeap: {e}"))?;
    Ok((heap, 0))
}

const DEFAULT_HEAP: D3D12_HEAP_PROPERTIES = D3D12_HEAP_PROPERTIES {
    Type: D3D12_HEAP_TYPE_DEFAULT,
    CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_UNKNOWN,
    MemoryPoolPreference: D3D12_MEMORY_POOL_UNKNOWN,
    CreationNodeMask: 0,
    VisibleNodeMask: 0,
};

fn create_uav_texture(
    device: &ID3D12Device,
    size: [u32; 2],
    format: DXGI_FORMAT,
) -> Result<ID3D12Resource, String> {
    let mut texture: Option<ID3D12Resource> = None;
    // SAFETY: valid default-heap 2D texture in `NON_PIXEL_SHADER_RESOURCE` state.
    unsafe {
        device.CreateCommittedResource(
            &DEFAULT_HEAP,
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(size[0]),
                Height: size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            },
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
            None,
            &mut texture,
        )
    }
    .map_err(|e| format!("CreateCommittedResource ({}x{}, {:?}): {e}", size[0], size[1], format))?;
    let texture = texture.ok_or_else(|| "CreateCommittedResource returned no texture".to_owned())?;
    crate::hostmem::committed(crate::hostmem::Pool::RayReconstruction, &DEFAULT_HEAP, &texture);
    Ok(texture)
}

fn legacy_transition(
    resource: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            // SAFETY: borrows `resource` for the duration of `ResourceBarrier`.
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

struct DenoiserContext {
    handle: ffx::Context,
    size: [u32; 2],
    linear_depth: ID3D12Resource,
    motion_vectors: ID3D12Resource,
    normals: ID3D12Resource,
    specular_albedo: ID3D12Resource,
    noisy: ID3D12Resource,
    filtered: ID3D12Resource,
}

// SAFETY: FidelityFX context and D3D12 resources are guarded by `STATE` mutex,
// and lists hold `Arc<DenoiserContext>` until retirement.
unsafe impl Send for DenoiserContext {}
// SAFETY: as above.
unsafe impl Sync for DenoiserContext {}

impl Drop for DenoiserContext {
    fn drop(&mut self) {
        if self.handle.is_null() {
            return;
        }
        let Some(api) = ffx::api() else {
            return;
        };
        // SAFETY: `self.handle` was created by `api.create` and no in-flight list references it.
        let rc = unsafe { (api.destroy)(&mut self.handle, std::ptr::null()) };
        if rc != ffx::OK {
            tracing::warn!(rc, "FSR Ray Regeneration: ffxDestroyContext failed");
        }
    }
}

impl DenoiserContext {
    fn create(device: &ID3D12Device, size: [u32; 2]) -> Result<Self, String> {
        let api = ffx::api().ok_or("FidelityFX runtime unavailable")?;
        if ffx::device_removed() {
            return Err("host device removed".to_owned());
        }
        // The textures first: one that fails must not leave a context behind.
        let linear_depth = create_uav_texture(device, size, DXGI_FORMAT_R32_FLOAT)?;
        let motion_vectors = create_uav_texture(device, size, DXGI_FORMAT_R16G16B16A16_FLOAT)?;
        let normals = create_uav_texture(device, size, DXGI_FORMAT_R16G16B16A16_FLOAT)?;
        let specular_albedo = create_uav_texture(device, size, DXGI_FORMAT_R16G16B16A16_FLOAT)?;
        let noisy = create_uav_texture(device, size, DXGI_FORMAT_R16G16B16A16_FLOAT)?;
        let filtered = create_uav_texture(device, size, DXGI_FORMAT_R16G16B16A16_FLOAT)?;

        let mut backend = ffx::backend().ok_or("no host device")?;
        let mut desc = CreateDenoiser {
            header: Header { kind: CREATE_DENOISER, next: &mut backend.header },
            version: DENOISER_VERSION,
            max_render_width: size[0],
            max_render_height: size[1],
            signal_flags: SIGNAL_INDIRECT_SPECULAR,
            checkerboard_signal_flags: 0,
            flags: 0,
        };
        let mut handle: ffx::Context = std::ptr::null_mut();
        // SAFETY: valid SDK creation chain, no custom allocator.
        let rc = unsafe { (api.create)(&mut handle, &mut desc.header, std::ptr::null()) };
        if rc != ffx::OK || handle.is_null() {
            return Err(format!("ffxCreateContext(INDIRECT_SPECULAR, {}x{}) failed ({rc})", size[0], size[1]));
        }

        tracing::info!(?size, "FSR Ray Regeneration: indirect specular context created");
        Ok(Self {
            handle,
            size,
            linear_depth,
            motion_vectors,
            normals,
            specular_albedo,
            noisy,
            filtered,
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Camera {
    frame: u64,
    position: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    forward: [f32; 3],
    scale: [f32; 2],
    near: f32,
    far: f32,
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Camera {
    fn from_cbvs(
        frame: u64,
        proj_words: &[u32],
        view_words: &[u32],
    ) -> Result<(Self, [u32; 2], [f32; 3]), &'static str> {
        if proj_words.len() < 19 {
            return Err("T1[1] projection CBV too short");
        }
        let cb: [f32; 19] = std::array::from_fn(|i| f32::from_bits(proj_words[i]));
        if !cb[0..=14].iter().chain(&cb[17..=18]).all(|v| v.is_finite()) {
            return Err("T1[1] projection CBV has non-finite values");
        }
        if !(cb[0] > 0.0 && cb[1] > 0.0 && cb[13] > 0.0 && cb[14] > cb[13]) {
            return Err("T1[1] projection CBV planes/fov invalid");
        }
        let (fw, fh) = (cb[17] as u32, cb[18] as u32);
        if fw == 0 || fh == 0 || cb[17] != fw as f32 || cb[18] != fh as f32 {
            return Err("T1[1] projection CBV render size invalid");
        }
        let view = super::View::of_constants(view_words).ok_or("T1[11] view CBV invalid")?;
        let right = [view.view_to_world[0][0], view.view_to_world[0][1], view.view_to_world[0][2]];
        let up = [view.view_to_world[1][0], view.view_to_world[1][1], view.view_to_world[1][2]];
        let forward = [-view.view_to_world[2][0], -view.view_to_world[2][1], -view.view_to_world[2][2]];
        let ray = [cb[6], cb[9], cb[12]];
        Ok((
            Self {
                frame,
                position: view.position,
                right,
                up,
                forward,
                scale: [cb[0], cb[1]],
                near: cb[13],
                far: cb[14],
            },
            [fw, fh],
            ray,
        ))
    }

    fn follows(&self, prev: &Self) -> bool {
        let gap_ok = self.frame.checked_sub(prev.frame).is_some_and(|g| g <= 2);
        if !gap_ok {
            return false;
        }
        let delta = [
            prev.position[0] - self.position[0],
            prev.position[1] - self.position[1],
            prev.position[2] - self.position[2],
        ];
        (self.near / prev.near - 1.0).abs() < 0.01
            && (self.far / prev.far - 1.0).abs() < 0.01
            && dot3(delta, delta) < 25.0
            && dot3(prev.forward, self.forward) > 0.94
            && dot3(prev.up, self.up) > 0.94
            && (0..2).all(|i| (self.scale[i] / prev.scale[i] - 1.0).abs() < 0.05)
    }

    /// Left-handed row-vector world-to-view (`+X=right, +Y=up, +Z=forward`) and
    /// reverse-Z projection matching `ffxDispatchDescDenoiser`.
    fn matrices(&self) -> ([[f32; 4]; 4], [[f32; 4]; 4]) {
        let r = self.right;
        let u = self.up;
        let f = self.forward;
        let p = self.position;
        let view = [
            [r[0], u[0], f[0], 0.0],
            [r[1], u[1], f[1], 0.0],
            [r[2], u[2], f[2], 0.0],
            [-dot3(p, r), -dot3(p, u), -dot3(p, f), 1.0],
        ];
        let xs = 1.0 / self.scale[0];
        let ys = 1.0 / self.scale[1];
        let a = self.near / (self.near - self.far);
        let b = -self.far * self.near / (self.near - self.far);
        let proj = [
            [xs, 0.0, 0.0, 0.0],
            [0.0, ys, 0.0, 0.0],
            [0.0, 0.0, a, 1.0],
            [0.0, 0.0, b, 0.0],
        ];
        (view, proj)
    }
}

struct State {
    ctx: Option<Arc<DenoiserContext>>,
    frame_index: u32,
    prev_camera: Option<Camera>,
}

static STATE: Mutex<State> = Mutex::new(State { ctx: None, frame_index: 0, prev_camera: None });
/// Whether [`STATE`] holds a context, read without its lock.
static CONTEXT_HELD: AtomicBool = AtomicBool::new(false);
static PASSES: Mutex<Vec<Pass>> = Mutex::new(Vec::new());
static PERMANENT_OFF: AtomicBool = AtomicBool::new(false);
static RUNTIME_READY: OnceLock<Result<(), String>> = OnceLock::new();
static LAST_DISABLE_REASON: Mutex<Option<String>> = Mutex::new(None);
static LOGGED_WARNINGS: std::sync::LazyLock<Mutex<HashSet<String>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashSet::new()));

static INTERVAL_CANDIDATES: AtomicU64 = AtomicU64::new(0);
static INTERVAL_APPLIED: AtomicU64 = AtomicU64::new(0);
static TOTAL_CANDIDATES: AtomicU64 = AtomicU64::new(0);
static TOTAL_APPLIED: AtomicU64 = AtomicU64::new(0);
/// The present count at the last reflection pass seen and the last denoised.
static LAST_CANDIDATE: AtomicU64 = AtomicU64::new(0);
static LAST_APPLIED: AtomicU64 = AtomicU64::new(0);
static LAST_SKIP: Mutex<String> = Mutex::new(String::new());
/// How many presented frames the F10 status looks back.
const STATUS_FRAMES: u64 = 60;
static COVERAGE_TIMER: Mutex<Option<Instant>> = Mutex::new(None);

fn warn_once(reason: &str) {
    let mut logged = LOGGED_WARNINGS.lock().unwrap_or_else(|e| e.into_inner());
    if logged.len() < 32 && logged.insert(reason.to_owned()) {
        tracing::warn!("FSR Ray Regeneration: {reason}; falling back silently to title denoiser");
    }
}

fn disable_permanently(reason: &str) {
    {
        let mut last = LAST_DISABLE_REASON.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_none() {
            *last = Some(reason.to_owned());
        }
    }
    // Not through `warn_once`: its cap must not hide the one line that matters.
    if !PERMANENT_OFF.swap(true, Relaxed) {
        tracing::warn!("FSR Ray Regeneration: {reason}; the title's denoiser is used for the rest of this run");
    }
}

pub(super) fn status() -> String {
    if PERMANENT_OFF.load(Relaxed) {
        let why = LAST_DISABLE_REASON
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| "disabled".to_owned());
        return format!("Fell back to title denoiser ({why}).");
    }
    if !super::fsr_rr_active() {
        return "Off (using the game's built-in denoisers).".to_owned();
    }
    let now = crate::queue::presented();
    let recent = |last: &AtomicU64| {
        let at = last.load(Relaxed);
        at != 0 && now.saturating_sub(at) <= STATUS_FRAMES
    };
    status_text(
        recent(&LAST_APPLIED),
        recent(&LAST_CANDIDATE),
        TOTAL_APPLIED.load(Relaxed),
        &LAST_SKIP.lock().unwrap_or_else(|e| e.into_inner()),
    )
}

fn status_text(applied: bool, candidate: bool, total: u64, why: &str) -> String {
    if applied {
        format!("Active (reflections: {total} frames denoised).")
    } else if candidate {
        format!("On, but using the game's denoiser ({why}).")
    } else {
        "On (waiting for ray-traced reflection pass).".to_owned()
    }
}

fn ensure_runtime() -> Result<(), &'static str> {
    if PERMANENT_OFF.load(Relaxed) {
        return Err("disabled");
    }
    let res = RUNTIME_READY.get_or_init(|| {
        if !crate::vendor::rdna4() {
            return Err("requires AMD RDNA 4 GPU".to_owned());
        }
        ffx::prepare().map_err(|e| format!("FidelityFX loader unavailable: {e}"))?;
        let versions = ffx::versions(CREATE_DENOISER);
        if versions.is_empty() {
            return Err("amd_fidelityfx_denoiser_dx12.dll missing or offers no denoiser on this device".to_owned());
        }
        let names: Vec<_> = versions.into_iter().map(|(_, n)| n).collect();
        tracing::info!(versions = %names.join(", "), "FSR Ray Regeneration: runtime ready");
        Ok(())
    });
    match res {
        Ok(()) => Ok(()),
        Err(why) => {
            disable_permanently(why);
            Err("disabled")
        }
    }
}

/// The last title frame denoised on one `T1[8]` texture.
struct Pass {
    resource: usize,
    count: u64,
    camera: Vec<u32>,
    filters: Vec<String>,
}

/// Whether this filter dispatch is the first of its title frame on `resource`.
/// The present count alone cannot tell: the title records ahead of its present
/// call, so two frames can share a count and one frame can straddle two. The
/// camera constants name the frame (the projection jitter moves every frame);
/// where they repeat, the same filter coming again after a present does.
fn claim_pass(passes: &mut Vec<Pass>, count: u64, resource: usize, filter: &str, camera: &[u32]) -> bool {
    if let Some(last) = passes.iter_mut().find(|p| p.resource == resource) {
        let seen = last.filters.iter().any(|f| f == filter);
        if last.camera == camera && (count == last.count || (count == last.count + 1 && !seen)) {
            if !seen {
                last.filters.push(filter.to_owned());
            }
            return false;
        }
    }
    // Textures the title no longer filters: their addresses may be reused.
    passes.retain(|p| p.resource != resource && count.saturating_sub(p.count) <= 2);
    passes.push(Pass { resource, count, camera: camera.to_vec(), filters: vec![filter.to_owned()] });
    true
}

fn note_coverage(applied: bool) {
    let now = crate::queue::presented().max(1);
    LAST_CANDIDATE.store(now, Relaxed);
    if applied {
        LAST_APPLIED.store(now, Relaxed);
    }
    INTERVAL_CANDIDATES.fetch_add(1, Relaxed);
    TOTAL_CANDIDATES.fetch_add(1, Relaxed);
    if applied {
        INTERVAL_APPLIED.fetch_add(1, Relaxed);
        TOTAL_APPLIED.fetch_add(1, Relaxed);
    }
    if let Ok(mut timer) = COVERAGE_TIMER.try_lock() {
        let now = Instant::now();
        let last = timer.get_or_insert(now);
        if now.duration_since(*last) >= Duration::from_secs(5) {
            *last = now;
            let cand = INTERVAL_CANDIDATES.swap(0, Relaxed);
            let app = INTERVAL_APPLIED.swap(0, Relaxed);
            let tot_cand = TOTAL_CANDIDATES.load(Relaxed);
            let tot_app = TOTAL_APPLIED.load(Relaxed);
            tracing::info!(
                applied = app,
                candidates = cand,
                total_applied = tot_app,
                total_candidates = tot_cand,
                "FSR Ray Regeneration: reflections coverage (~5s)"
            );
        }
    }
}

fn resolve_tex<'a>(
    list: &HostList,
    addr: usize,
    name: &str,
    held: &mut Vec<crate::resource::Held>,
) -> Result<&'a ID3D12Resource, String> {
    let pinned = crate::resource::held_texture(addr).ok_or_else(|| format!("{name} released"))?;
    let this = pinned.get();
    held.push(pinned);
    let tex = crate::dlss::input_resource(list, this).ok_or_else(|| format!("{name} has no host copy"))?;
    list.keep(tex);
    Ok(tex)
}

fn compatible_format(actual: DXGI_FORMAT, wanted: DXGI_FORMAT) -> bool {
    if actual == wanted {
        return true;
    }
    matches!(
        (actual, wanted),
        (DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_UNORM)
            | (DXGI_FORMAT_R16G16_TYPELESS, DXGI_FORMAT_R16G16_FLOAT)
            | (DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_FLOAT | DXGI_FORMAT_R32_UINT)
    )
}

fn create_srv(device: &ID3D12Device, res: &ID3D12Resource, format: DXGI_FORMAT, cpu: D3D12_CPU_DESCRIPTOR_HANDLE) {
    let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() },
        },
    };
    // SAFETY: live resource and valid CPU descriptor handle in our ring heap.
    unsafe { device.CreateShaderResourceView(res, Some(&desc), cpu) };
}

fn create_uav(device: &ID3D12Device, res: &ID3D12Resource, format: DXGI_FORMAT, cpu: D3D12_CPU_DESCRIPTOR_HANDLE) {
    let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV::default() },
    };
    // SAFETY: live resource with ALLOW_UNORDERED_ACCESS and valid CPU descriptor handle.
    unsafe { device.CreateUnorderedAccessView(res, None, Some(&desc), cpu) };
}

pub(crate) struct Slots {
    pub radiance: usize,
    pub hit: Option<usize>,
    pub depth: Option<usize>,
    pub rays: Option<usize>,
    pub motion: Option<usize>,
}

#[derive(Clone, Copy)]
struct Outcome {
    recorded: bool,
    applied: bool,
}

/// After a frame that was not denoised the history is a frame too old for the
/// title's one-frame motion vectors: the next one starts from a reset.
pub(crate) fn forget_history() {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.prev_camera = None;
    state.frame_index = 0;
}

/// Frees the context and its textures once the option is off or given up. Lists still in
/// flight hold their own reference, so the last one to retire destroys it.
pub(crate) fn release_if_held() {
    if !CONTEXT_HELD.load(Relaxed) {
        return;
    }
    let ctx = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        state.frame_index = 0;
        state.prev_camera = None;
        CONTEXT_HELD.store(false, Relaxed);
        state.ctx.take()
    };
    if ctx.is_some() {
        tracing::info!("FSR Ray Regeneration: context released");
    }
}

/// Attempts to denoise indirect specular reflections (`T1[8]`) in-place before
/// the title's `SpatialFilter*` pass. Returns `true` if GPU commands were recorded
/// onto `list` (so caller must invalidate cached compute/heap state).
pub(crate) fn try_denoise_reflections(
    list: &HostList,
    filter: &str,
    slots: Slots,
    proj_words: &[u32],
    view_words: &[u32],
) -> bool {
    let frame = crate::queue::presented() + 1;
    let camera = [proj_words, view_words].concat();
    if !claim_pass(&mut PASSES.lock().unwrap_or_else(|e| e.into_inner()), frame, slots.radiance, filter, &camera) {
        return false;
    }
    if ensure_runtime().is_err() {
        // Off for the rest of the run: nothing will use the context again.
        release_if_held();
        note_coverage(false);
        return false;
    }
    if ffx::device_removed() {
        disable_permanently("host device removed");
        note_coverage(false);
        return false;
    }
    match run_denoise(list, frame, &slots, proj_words, view_words) {
        Ok(outcome) => {
            note_coverage(outcome.applied);
            outcome.recorded
        }
        Err(why) => {
            warn_once(&why);
            *LAST_SKIP.lock().unwrap_or_else(|e| e.into_inner()) = why;
            forget_history();
            note_coverage(false);
            false
        }
    }
}

fn run_denoise(
    list: &HostList,
    frame: u64,
    slots: &Slots,
    proj_words: &[u32],
    view_words: &[u32],
) -> Result<Outcome, String> {
    let Some(host) = crate::host::host() else {
        return Err("host device unavailable".to_owned());
    };
    let (camera, full_size, ray_center) =
        Camera::from_cbvs(frame, proj_words, view_words).map_err(|e| e.to_owned())?;

    let mut held = Vec::with_capacity(7);
    let radiance_tex = resolve_tex(list, slots.radiance, "T1[8] radiance", &mut held)?;
    // SAFETY: live D3D12 resource pinned via `held`.
    let rad_desc = unsafe { radiance_tex.GetDesc() };
    if rad_desc.Format != DXGI_FORMAT_R11G11B10_FLOAT
        || !rad_desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
    {
        return Err(format!(
            "T1[8] unexpected format/flags (fmt={}, uav={})",
            rad_desc.Format.0,
            rad_desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
        ));
    }
    let refl_w = u32::try_from(rad_desc.Width).map_err(|_| "T1[8] width overflow".to_owned())?;
    let refl_h = rad_desc.Height;
    if refl_w == 0 || refl_h == 0 {
        return Err("T1[8] zero dimensions".to_owned());
    }
    let refl_size = [refl_w, refl_h];
    if full_size[0] < refl_w
        || full_size[1] < refl_h
        || !full_size[0].is_multiple_of(refl_w)
        || !full_size[1].is_multiple_of(refl_h)
    {
        return Err(format!(
            "reflection size {refl_w}x{refl_h} incompatible with full size {}x{}",
            full_size[0], full_size[1]
        ));
    }

    let hit_addr = slots.hit.ok_or("T1[2] hit distance slot missing")?;
    let depth_addr = slots.depth.ok_or("T1[7] linear depth slot missing")?;
    let rays_addr = slots.rays.ok_or("T1[4] ray word slot missing")?;
    let motion_addr = slots.motion.ok_or("T0[66] motion vectors slot missing")?;
    let hit_tex = resolve_tex(list, hit_addr, "T1[2] hit distance", &mut held)?;
    let depth_tex = resolve_tex(list, depth_addr, "T1[7] linear depth", &mut held)?;
    let rays_tex = resolve_tex(list, rays_addr, "T1[4] ray word", &mut held)?;
    let motion_tex = resolve_tex(list, motion_addr, "T0[66] motion vectors", &mut held)?;

    let check_tex = |tex: &ID3D12Resource, want_size: [u32; 2], want_fmt: DXGI_FORMAT, label: &str| -> Result<(), String> {
        // SAFETY: live D3D12 resource.
        let d = unsafe { tex.GetDesc() };
        if d.Width != u64::from(want_size[0]) || d.Height != want_size[1] || !compatible_format(d.Format, want_fmt) {
            return Err(format!(
                "{label} mismatch: got {}x{} fmt={}, expected {}x{} fmt={}",
                d.Width, d.Height, d.Format.0, want_size[0], want_size[1], want_fmt.0
            ));
        }
        Ok(())
    };
    check_tex(hit_tex, refl_size, DXGI_FORMAT_R16G16_FLOAT, "T1[2] hit")?;
    check_tex(depth_tex, refl_size, DXGI_FORMAT_R32_FLOAT, "T1[7] depth")?;
    check_tex(rays_tex, refl_size, DXGI_FORMAT_R32_UINT, "T1[4] rays")?;
    check_tex(motion_tex, full_size, DXGI_FORMAT_R16G16_FLOAT, "T0[66] MV")?;

    let gb = super::gbuffer::latest_for(full_size).ok_or_else(|| {
        format!("G-buffer {}x{} not yet observed", full_size[0], full_size[1])
    })?;
    let limit = super::fresh_frames();
    if !frame.saturating_sub(limit).le(&gb.frame) || gb.frame > frame {
        return Err(format!("G-buffer not bound in the last {limit} frames"));
    }
    let (norm_slot, spec_slot) = match super::map() {
        Some(Ok(m)) => (m.normals, m.specular),
        _ => (1, 2),
    };
    let gb_norm_addr = *gb.slots.get(norm_slot).ok_or("G-buffer normals slot missing")?;
    let gb_spec_addr = *gb.slots.get(spec_slot).ok_or("G-buffer specular slot missing")?;
    let norm_tex = resolve_tex(list, gb_norm_addr, "G-buffer normals", &mut held)?;
    let spec_tex = resolve_tex(list, gb_spec_addr, "G-buffer specular", &mut held)?;
    check_tex(norm_tex, full_size, DXGI_FORMAT_R8G8B8A8_UNORM, "G-buffer normals")?;
    check_tex(spec_tex, full_size, DXGI_FORMAT_R8G8B8A8_UNORM, "G-buffer specular")?;

    let pipes = match pipelines(&host.device) {
        Ok(p) => p,
        Err(why) => {
            disable_permanently(&why);
            return Ok(Outcome { recorded: false, applied: false });
        }
    };

    let (heap, slot) = views_slot(list, &host.device)?;
    list.keep(&heap);

    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let recreated = state.ctx.as_ref().is_none_or(|c| c.size != refl_size);
    if recreated {
        state.ctx = None;
        state.frame_index = 0;
        state.prev_camera = None;
        match DenoiserContext::create(&host.device, refl_size) {
            Ok(ctx) => {
                state.ctx = Some(Arc::new(ctx));
                CONTEXT_HELD.store(true, Relaxed);
            }
            Err(why) => {
                disable_permanently(&why);
                return Ok(Outcome { recorded: false, applied: false });
            }
        }
    }
    let ctx = Arc::clone(state.ctx.as_ref().unwrap());
    let prev = state.prev_camera.filter(|p| camera.follows(p));
    let reset = prev.is_none() || state.frame_index == 0;
    let prev_cam = prev.unwrap_or(camera);
    let camera_delta = [
        prev_cam.position[0] - camera.position[0],
        prev_cam.position[1] - camera.position[1],
        prev_cam.position[2] - camera.position[2],
    ];
    let z_prev = prev_cam.forward;
    let previous_z = [
        dot3(camera.right, z_prev),
        dot3(camera.up, z_prev),
        dot3(camera.forward, z_prev),
        -dot3(camera_delta, z_prev),
    ];
    let jitter = [
        -dot3(ray_center, camera.right) * refl_w as f32 * 0.5 / camera.scale[0],
        dot3(ray_center, camera.up) * refl_h as f32 * 0.5 / camera.scale[1],
    ];
    if !jitter.iter().all(|v| v.is_finite()) {
        return Err("non-finite jitter".to_owned());
    }
    let (view_mtx, proj_mtx) = camera.matrices();
    let frame_index = state.frame_index;

    // Keep context and internal textures alive until the command list finishes.
    list.hold(Box::new(Arc::clone(&ctx)));
    for tex in [
        &ctx.linear_depth,
        &ctx.motion_vectors,
        &ctx.normals,
        &ctx.specular_albedo,
        &ctx.noisy,
        &ctx.filtered,
    ] {
        list.keep(tex);
    }

    // Write all 18 descriptors (12 for prepare, 6 for compose) into our ring slot.
    // SAFETY: `heap` is live and `slot` is exclusively owned until `list` retires.
    let (prepare_table, compose_table) = unsafe {
        let step = host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        let base_idx = slot * VIEWS_PER_SLOT as usize;
        let cpu_start = heap.GetCPUDescriptorHandleForHeapStart().ptr;
        let gpu_start = heap.GetGPUDescriptorHandleForHeapStart().ptr;
        let cpu_at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu_start + (base_idx + i) * step };
        let gpu_at = |i: usize| D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu_start + ((base_idx + i) * step) as u64 };

        // prepare SRVs (t0..t6)
        create_srv(&host.device, radiance_tex, DXGI_FORMAT_R11G11B10_FLOAT, cpu_at(0));
        create_srv(&host.device, hit_tex, DXGI_FORMAT_R16G16_FLOAT, cpu_at(1));
        create_srv(&host.device, depth_tex, DXGI_FORMAT_R32_FLOAT, cpu_at(2));
        create_srv(&host.device, motion_tex, DXGI_FORMAT_R16G16_FLOAT, cpu_at(3));
        create_srv(&host.device, norm_tex, DXGI_FORMAT_R8G8B8A8_UNORM, cpu_at(4));
        create_srv(&host.device, spec_tex, DXGI_FORMAT_R8G8B8A8_UNORM, cpu_at(5));
        create_srv(&host.device, rays_tex, DXGI_FORMAT_R32_UINT, cpu_at(6));
        // prepare UAVs (u0..u4)
        create_uav(&host.device, &ctx.linear_depth, DXGI_FORMAT_R32_FLOAT, cpu_at(7));
        create_uav(&host.device, &ctx.motion_vectors, DXGI_FORMAT_R16G16B16A16_FLOAT, cpu_at(8));
        create_uav(&host.device, &ctx.normals, DXGI_FORMAT_R16G16B16A16_FLOAT, cpu_at(9));
        create_uav(&host.device, &ctx.specular_albedo, DXGI_FORMAT_R16G16B16A16_FLOAT, cpu_at(10));
        create_uav(&host.device, &ctx.noisy, DXGI_FORMAT_R16G16B16A16_FLOAT, cpu_at(11));

        // compose SRVs (t0..t4)
        create_srv(&host.device, &ctx.filtered, DXGI_FORMAT_R16G16B16A16_FLOAT, cpu_at(12));
        create_srv(&host.device, &ctx.noisy, DXGI_FORMAT_R16G16B16A16_FLOAT, cpu_at(13));
        create_srv(&host.device, &ctx.normals, DXGI_FORMAT_R16G16B16A16_FLOAT, cpu_at(14));
        create_srv(&host.device, rays_tex, DXGI_FORMAT_R32_UINT, cpu_at(15));
        // The prepared depth, not the title's: `prepare` marks a rejected pixel
        // with z = 0, and `compose` must leave the title's radiance there.
        create_srv(&host.device, &ctx.linear_depth, DXGI_FORMAT_R32_FLOAT, cpu_at(16));
        // compose UAV (u0)
        create_uav(&host.device, radiance_tex, DXGI_FORMAT_R11G11B10_FLOAT, cpu_at(17));

        (gpu_at(0), gpu_at(12))
    };

    // Flush any pending title barriers so title inputs are in GENERIC_READ.
    list.flush_pending_barriers();
    list.note_gpu_work();

    let prep_constants: [u32; PREPARE_CONSTANTS as usize] = [
        refl_w,
        refl_h,
        full_size[0],
        full_size[1],
        camera.scale[0].to_bits(),
        camera.scale[1].to_bits(),
        if reset { 1.0_f32 } else { 0.0_f32 }.to_bits(),
        0,
        previous_z[0].to_bits(),
        previous_z[1].to_bits(),
        previous_z[2].to_bits(),
        previous_z[3].to_bits(),
        camera.right[0].to_bits(),
        camera.right[1].to_bits(),
        camera.right[2].to_bits(),
        0,
        camera.up[0].to_bits(),
        camera.up[1].to_bits(),
        camera.up[2].to_bits(),
        0,
        camera.forward[0].to_bits(),
        camera.forward[1].to_bits(),
        camera.forward[2].to_bits(),
        0,
    ];

    // 1. Transition our 5 prepare targets: NON_PIXEL_SHADER_RESOURCE -> UNORDERED_ACCESS, dispatch prepare.
    let to_uav = [
        legacy_transition(&ctx.linear_depth, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        legacy_transition(&ctx.motion_vectors, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        legacy_transition(&ctx.normals, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        legacy_transition(&ctx.specular_albedo, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
        legacy_transition(&ctx.noisy, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
    ];
    let groups_x = refl_w.div_ceil(GROUP);
    let groups_y = refl_h.div_ceil(GROUP);
    // SAFETY: open command list, live resources, valid ring descriptor heap and PSO.
    unsafe {
        list.list.ResourceBarrier(&to_uav);
        list.list.SetDescriptorHeaps(&[Some(heap.clone())]);
        list.list.SetComputeRootSignature(&pipes.prepare.root);
        list.list.SetPipelineState(&pipes.prepare.pso);
        list.list.SetComputeRoot32BitConstants(0, PREPARE_CONSTANTS, prep_constants.as_ptr().cast(), 0);
        list.list.SetComputeRootDescriptorTable(1, prepare_table);
        list.list.Dispatch(groups_x, groups_y, 1);
    }

    // 2. Transition 5 inputs UAV -> NON_PIXEL_SHADER_RESOURCE and filtered NON_PIXEL_SHADER_RESOURCE -> UAV.
    let to_ffx = [
        legacy_transition(&ctx.linear_depth, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
        legacy_transition(&ctx.motion_vectors, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
        legacy_transition(&ctx.normals, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
        legacy_transition(&ctx.specular_albedo, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
        legacy_transition(&ctx.noisy, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
        legacy_transition(&ctx.filtered, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
    ];
    // SAFETY: open command list and live internal resources.
    unsafe { list.list.ResourceBarrier(&to_ffx) };

    let mut indirect_specular = DispatchIndirectSpecular {
        header: Header { kind: DISPATCH_INDIRECT_SPECULAR, next: std::ptr::null_mut() },
        signal: DenoiserSignal {
            input: ffx::resource(&ctx.noisy, ffx::STATE_COMPUTE_READ),
            output: ffx::resource(&ctx.filtered, ffx::STATE_UNORDERED_ACCESS),
            checkerboard_origin: 0,
        },
    };
    let dispatch_desc = DispatchDenoiser {
        header: Header { kind: DISPATCH_DENOISER, next: &mut indirect_specular.header },
        command_list: list.list.as_raw(),
        linear_depth: ffx::resource(&ctx.linear_depth, ffx::STATE_COMPUTE_READ),
        motion_vectors: ffx::resource(&ctx.motion_vectors, ffx::STATE_COMPUTE_READ),
        normals: ffx::resource(&ctx.normals, ffx::STATE_COMPUTE_READ),
        specular_albedo: ffx::resource(&ctx.specular_albedo, ffx::STATE_COMPUTE_READ),
        diffuse_albedo: Resource::NONE,
        motion_vector_scale: [1.0, 1.0, 1.0],
        jitter_offsets: jitter,
        camera_position_delta: camera_delta,
        view: view_mtx,
        projection: proj_mtx,
        linear_depth_bounds: [0.01, 5000.0],
        render_size: refl_size,
        frame_index,
        flags: DISPATCH_NON_ENCODED_ALBEDO | if reset { DISPATCH_RESET } else { 0 },
    };

    let api = ffx::api().ok_or("FidelityFX runtime unavailable")?;
    let mut handle = ctx.handle;
    // SAFETY: `handle` is valid under `STATE` lock, `list` is open, resources match declared states.
    let rc = unsafe { (api.dispatch)(&mut handle, &dispatch_desc.header) };

    // Always restore `filtered` back to NON_PIXEL_SHADER_RESOURCE, even on failure.
    let filtered_to_srv = [legacy_transition(
        &ctx.filtered,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
    )];
    // SAFETY: open command list and live `filtered` texture.
    unsafe { list.list.ResourceBarrier(&filtered_to_srv) };

    if rc != ffx::OK {
        state.prev_camera = None;
        state.frame_index = 0;
        disable_permanently(&format!("ffxDispatch(INDIRECT_SPECULAR) failed ({rc})"));
        // Even though compose did not run, prepare + ffxDispatch already wrote to `list`.
        return Ok(Outcome { recorded: true, applied: false });
    }

    // 3. Transition T1[8] (title texture, Enhanced Barriers) 0x40 -> 0x8, dispatch compose, restore 0x8 -> 0x40.
    const TITLE_SRV: u32 = 0x40;
    const TITLE_UAV: u32 = 0x8;
    crate::barriers::title_transition(list, slots.radiance, u32::MAX, TITLE_SRV, TITLE_UAV);
    list.flush_pending_barriers();

    let comp_constants: [u32; COMPOSE_CONSTANTS as usize] = [refl_w, refl_h, 0, 0];
    // SAFETY: open command list, live resources, valid ring descriptor heap and PSO.
    unsafe {
        list.list.SetDescriptorHeaps(&[Some(heap)]);
        list.list.SetComputeRootSignature(&pipes.compose.root);
        list.list.SetPipelineState(&pipes.compose.pso);
        list.list.SetComputeRoot32BitConstants(0, COMPOSE_CONSTANTS, comp_constants.as_ptr().cast(), 0);
        list.list.SetComputeRootDescriptorTable(1, compose_table);
        list.list.Dispatch(groups_x, groups_y, 1);
    }

    crate::barriers::title_transition(list, slots.radiance, u32::MAX, TITLE_UAV, TITLE_SRV);
    list.flush_pending_barriers();

    // Update frame index & camera history only after full success.
    state.frame_index = state.frame_index.wrapping_add(1);
    state.prev_camera = Some(camera);
    Ok(Outcome { recorded: true, applied: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_and_compose_hlsl_compile_under_cs_5_1() {
        let prep = crate::host::compile(&prepare_hlsl(), windows::core::s!("main"), windows::core::s!("cs_5_1"))
            .expect("FSR RR prepare HLSL must compile under cs_5_1");
        let comp = crate::host::compile(COMPOSE_HLSL, windows::core::s!("main"), windows::core::s!("cs_5_1"))
            .expect("FSR RR compose HLSL must compile under cs_5_1");
        assert!(!prep.is_empty() && !comp.is_empty());
    }

    #[test]
    fn root_signatures_match_shaders_and_serialize() {
        for (name, hlsl, constants, srvs, uavs) in [
            ("prepare", PREPARE_HLSL, PREPARE_CONSTANTS, PREPARE_SRVS, PREPARE_UAVS),
            ("compose", COMPOSE_HLSL, COMPOSE_CONSTANTS, COMPOSE_SRVS, COMPOSE_UAVS),
        ] {
            assert!(!hlsl.contains("RootSignature"), "{name} must not embed [RootSignature]");
            for t in 0..srvs {
                assert_eq!(hlsl.matches(&format!("register(t{t})")).count(), 1, "{name} t{t}");
            }
            assert!(!hlsl.contains(&format!("register(t{srvs})")), "{name} extra t");
            for u in 0..uavs {
                assert_eq!(hlsl.matches(&format!("register(u{u})")).count(), 1, "{name} u{u}");
            }
            assert!(!hlsl.contains(&format!("register(u{uavs})")), "{name} extra u");

            let ranges = ranges_for(srvs, uavs);
            let params = params_for(constants, &ranges);
            let desc = D3D12_ROOT_SIGNATURE_DESC {
                NumParameters: params.len() as u32,
                pParameters: params.as_ptr(),
                ..Default::default()
            };
            let mut blob = None;
            // SAFETY: `desc` points at live `params` and `ranges`.
            unsafe { D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None) }
                .unwrap_or_else(|e| panic!("{name} root signature serialization failed: {e}"));
            assert!(blob.is_some());
        }
        assert_eq!(PREPARE_SRVS + PREPARE_UAVS + COMPOSE_SRVS + COMPOSE_UAVS, VIEWS_PER_SLOT);
    }

    #[test]
    fn camera_from_logged_frame_2235_cbvs_yields_valid_matrices() {
        // Real CBV words captured from maponly-play.log frame 2235 (63381c3250b287fa).
        let mut proj = [0u32; 19];
        proj[0] = 0x3eda_740d; // 0.4267
        proj[1] = 0x3e75_c28e; // 0.2400
        proj[6] = 0x3f43_bc2b; // 0.7646
        proj[9] = 0xbf23_da7a; // -0.6401
        proj[12] = 0xbd9b_1a0b; // -0.0757
        proj[13] = 0x3e19_999a; // 0.15
        proj[14] = 0x461c_4000; // 10000.0
        proj[17] = 0x4520_0000; // 2560.0
        proj[18] = 0x44b4_0000; // 1440.0

        let mut view = [0u32; 51];
        // Rotation (words 0..16)
        view[0] = 0xbf24_5349;
        view[1] = 0x3d6d_dcaf;
        view[2] = 0xbf43_bc2b;
        view[4] = 0xbf44_4c7d;
        view[5] = 0xbd47_1e20;
        view[6] = 0x3f23_da7a;
        view[8] = 0x3445_ab0e;
        view[9] = 0x3f7f_43c9;
        view[10] = 0x3d9b_1a0b;
        view[15] = 0x3f80_0000;
        // Scale
        view[16] = 0x4016_0001;
        view[21] = 0x4085_5556;
        // Inverse rotation (transpose of above)
        view[32] = view[0];
        view[33] = view[4];
        view[34] = view[8];
        view[36] = view[1];
        view[37] = view[5];
        view[38] = view[9];
        view[40] = view[2];
        view[41] = view[6];
        view[42] = view[10];
        view[47] = 0x3f80_0000;
        // World position
        view[48] = 0x4514_d261;
        view[49] = 0x45ab_ad50;
        view[50] = 0xc10d_3f7d;

        let (cam, full, ray) = Camera::from_cbvs(2235, &proj, &view).expect("valid frame 2235 CBVs");
        assert_eq!(full, [2560, 1440]);
        assert!((cam.near - 0.15).abs() < 1e-5 && (cam.far - 10000.0).abs() < 1e-2);
        let (v, p) = cam.matrices();
        // Position maps to origin in view space; +forward maps to +Z.
        let mut origin = [0.0f32; 4];
        let fwd_pt = [
            cam.position[0] + cam.forward[0],
            cam.position[1] + cam.forward[1],
            cam.position[2] + cam.forward[2],
            1.0f32,
        ];
        let mut fwd_view = [0.0f32; 4];
        for c in 0..4 {
            origin[c] = cam.position[0] * v[0][c] + cam.position[1] * v[1][c] + cam.position[2] * v[2][c] + v[3][c];
            fwd_view[c] = fwd_pt[0] * v[0][c] + fwd_pt[1] * v[1][c] + fwd_pt[2] * v[2][c] + v[3][c];
        }
        assert!(origin[0].abs() < 1e-3 && origin[1].abs() < 1e-3 && origin[2].abs() < 1e-3);
        assert!(fwd_view[0].abs() < 1e-3 && fwd_view[1].abs() < 1e-3 && (fwd_view[2] - 1.0).abs() < 1e-3);

        // Reverse-Z projection: z = near -> z_ndc = 1.0, z = far -> z_ndc = 0.0.
        let z_near_clip = cam.near * p[2][2] + p[3][2];
        let w_near = cam.near * p[2][3] + p[3][3];
        assert!(((z_near_clip / w_near) - 1.0).abs() < 1e-4);
        let z_far_clip = cam.far * p[2][2] + p[3][2];
        let w_far = cam.far * p[2][3] + p[3][3];
        assert!((z_far_clip / w_far).abs() < 1e-4);

        let jitter_x = -dot3(ray, cam.right) * 1280.0 * 0.5 / cam.scale[0];
        let jitter_y = dot3(ray, cam.up) * 720.0 * 0.5 / cam.scale[1];
        assert!(jitter_x.abs() < 1e-3 && jitter_y.abs() < 1e-3);
    }

    #[test]
    fn camera_follows_rejects_cuts_and_frame_gaps() {
        let base = Camera {
            frame: 100,
            position: [10.0, 20.0, 30.0],
            right: [1.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
            forward: [0.0, 1.0, 0.0],
            scale: [0.42, 0.24],
            near: 0.15,
            far: 10000.0,
        };
        assert!(Camera { frame: 101, position: [10.5, 20.0, 30.0], ..base }.follows(&base));
        assert!(Camera { frame: 102, ..base }.follows(&base));
        assert!(!Camera { frame: 103, ..base }.follows(&base));
        assert!(!Camera { frame: 99, ..base }.follows(&base));
        assert!(!Camera { frame: 101, position: [16.0, 20.0, 30.0], ..base }.follows(&base));
        assert!(!Camera { frame: 101, forward: [0.0, -1.0, 0.0], ..base }.follows(&base));
        assert!(!Camera { frame: 101, scale: [0.50, 0.24], ..base }.follows(&base));
    }

    #[test]
    fn a_title_frame_is_claimed_once_whatever_the_present_count_does() {
        const STD: &str = REFLECTION_FILTER_HASHES[0];
        const OTHER: &str = REFLECTION_FILTER_HASHES[1];
        let mut passes = Vec::new();
        let mut claim = |count, resource, filter, camera: u32| claim_pass(&mut passes, count, resource, filter, &[camera]);
        assert!(claim(500, 0xA, STD, 1));
        assert!(!claim(500, 0xA, OTHER, 1), "the frame's second filter");
        assert!(claim(500, 0xA, STD, 2), "the next frame, recorded before the present");
        assert!(!claim(501, 0xA, OTHER, 2), "the same frame after the present");
        assert!(claim(502, 0xA, STD, 2), "a still camera without jitter: the filter comes again");
        assert!(!claim(502, 0xA, OTHER, 2));
        assert!(claim(502, 0xB, STD, 2), "another texture");
        assert!(claim(503, 0xA, OTHER, 2), "a still camera with one filter a frame");
    }

    #[test]
    fn status_tells_a_rejected_pass_from_a_missing_one() {
        assert!(status_text(true, true, 7, "").starts_with("Active (reflections: 7"));
        assert!(status_text(false, true, 7, "G-buffer missing").contains("game's denoiser (G-buffer missing)"));
        assert!(status_text(false, false, 7, "old").starts_with("On (waiting"));
    }
}
