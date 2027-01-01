// SPDX-License-Identifier: GPL-3.0-or-later
// Flint, 2027-01-01. From crates/larp-gpu/src/rr/fsr.rs. Change both together.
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

[RootSignature("RootConstants(num32BitConstants=4, b0), DescriptorTable(SRV(t0, numDescriptors=5), UAV(u0, numDescriptors=1))")]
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
