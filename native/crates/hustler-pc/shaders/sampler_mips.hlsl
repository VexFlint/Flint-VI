// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// SPDX-License-Identifier: GPL-3.0-or-later
// Test only. On a 4x4 texture these gradients select mip 2 before bias.
Texture2D<float4> levels : register(t0);
SamplerState dynamicSampler : register(s0);
RWByteAddressBuffer result : register(u0);

[RootSignature("DescriptorTable(SRV(t0)), DescriptorTable(Sampler(s0)), UAV(u0)")]
[numthreads(1, 1, 1)]
void main() {
    float4 colour = levels.SampleGrad(dynamicSampler, float2(0.5, 0.5), float2(1, 0), float2(0, 1));
    uint4 rgba = uint4(round(saturate(colour) * 255.0));
    result.Store(0, rgba.x | (rgba.y << 8) | (rgba.z << 16) | (rgba.w << 24));
}
