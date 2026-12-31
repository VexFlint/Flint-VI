// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// SPDX-License-Identifier: GPL-3.0-or-later
// No temporal upscaler. At native resolution this is a texel copy. Only
// the engine's 16-pixel render grid can leave a fractional edge.
Texture2D<float4> scene : register(t0);
RWTexture2D<float4> outputColor : register(u0);
cbuffer Sizes : register(b0) { uint2 renderSize, outputSize; };

[RootSignature("RootConstants(num32BitConstants=4, b0), DescriptorTable(SRV(t0), UAV(u0))")]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= outputSize)) return;
    if (all(renderSize == outputSize)) {
        outputColor[id.xy] = scene.Load(int3(id.xy, 0));
        return;
    }
    float2 at = max(0.0, (id.xy + 0.5) * renderSize / outputSize - 0.5);
    uint2 a = uint2(at), b = min(a + 1, renderSize - 1);
    float2 t = frac(at);
    float4 top = lerp(scene[a], scene[uint2(b.x, a.y)], t.x);
    float4 bottom = lerp(scene[uint2(a.x, b.y)], scene[b], t.x);
    outputColor[id.xy] = lerp(top, bottom, t.y);
}
