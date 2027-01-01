// SPDX-License-Identifier: GPL-3.0-or-later
// Flint, 2027-01-01. From crates/larp-gpu/src/rr/fsr.rs. Change both together.
#include "rr_material.hlsli"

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

[RootSignature("RootConstants(num32BitConstants=24, b0), DescriptorTable(SRV(t0, numDescriptors=7), UAV(u0, numDescriptors=5))")]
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
