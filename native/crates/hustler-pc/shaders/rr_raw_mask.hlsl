// VODKA Continued, 2026-12-28. Normal's RR bias mask, after larp-more-better v0.8.1.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/src/commit/b2676aa62d760f406d9b7a07502d420ffcee4076/crates/larp-gpu/src/rr/convert.rs
// SPDX-License-Identifier: GPL-3.0-or-later
cbuffer Constants : register(b0) { uint2 size; uint title; uint glass; };
Texture2D<float4> clean : register(t0);
Texture2D<float> reactive : register(t1);
Texture2D<float> transparency : register(t2);
RWTexture2D<unorm float> mask : register(u0);

// The preceding RR conversion already clamped non-finite and negative color.
float luma(int2 p) {
    return dot(clean[p].rgb, float3(0.2126, 0.7152, 0.0722));
}

float spark(int2 p) {
    float here = luma(p);
    if (here <= 4.0) return 0.0;
    float sum = 0.0;
    float count = 0.0;
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            int2 q = p + int2(x, y);
            if ((x == 0 && y == 0) || any(q < 0) || any(q >= int2(size))) continue;
            sum += luma(q);
            count += 1.0;
        }
    }
    float contrast = saturate((here / max(sum / max(count, 1.0), 0.25) - 2.5) / 1.5);
    return saturate((here - 4.0) / 12.0) * 0.85 * contrast;
}

[RootSignature("RootConstants(num32BitConstants=4, b0), DescriptorTable(SRV(t0, numDescriptors=3), UAV(u0))")]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) return;
    float bias = title != 0 ? saturate(reactive[id.xy]) : spark(int2(id.xy));
    if (glass != 0) bias = max(bias, saturate(transparency[id.xy]));
    mask[id.xy] = bias;
}
