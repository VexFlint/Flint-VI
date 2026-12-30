// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// SPDX-License-Identifier: GPL-3.0-or-later
// Material decode and EnvBRDFApprox2 from larp-gpu/src/rr/convert.rs.
// An sRGB SRV does the diffuse transfer exactly once.
Texture2D<float4> diffuse : register(t0);
Texture2D<float4> specular : register(t1);
Texture2D<float4> normals : register(t2);
Texture2D<float4> rough : register(t3);
Texture2D<float4> noisy : register(t4);
RWTexture2D<float4> diffuseOut : register(u0);
RWTexture2D<float4> specularOut : register(u1);
RWTexture2D<float4> normalsOut : register(u2);
RWTexture2D<float4> colorOut : register(u3);

cbuffer Decode : register(b0) {
    uint width, height, specMode, useOct, roughChannel, gloss;
};

float3 oct24(float3 gba) {
    uint3 b = (uint3)round(saturate(gba) * 255.0);
    uint p = b.x | (b.y << 8) | (b.z << 16);
    float2 e = float2((float)(p & 0xfff), (float)((p >> 12) & 0xfff)) / 2047.5 - 1.0;
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = saturate(-n.z);
    n.x -= n.x >= 0.0 ? t : -t;
    n.y -= n.y >= 0.0 ? t : -t;
    return n;
}

float3 EnvBRDFApprox2(float3 SpecularColor, float alpha, float NoV) {
    NoV = saturate(abs(NoV));
    float4 X;
    X.x = 1.f;
    X.y = NoV;
    X.z = NoV * NoV;
    X.w = NoV * X.z;
    float4 Y;
    Y.x = 1.f;
    Y.y = alpha;
    Y.z = alpha * alpha;
    Y.w = alpha * Y.z;
    float2x2 M1 = float2x2(0.99044f, -1.28514f, 1.29678f, -0.755907f);
    float3x3 M2 = float3x3(1.f, 2.92338f, 59.4188f, 20.3225f, -27.0302f, 222.592f, 121.563f, 626.13f, 316.627f);
    float2x2 M3 = float2x2(0.0365463f, 3.32707f, 9.0632f, -9.04756f);
    float3x3 M4 = float3x3(1.f, 3.59685f, -1.36772f, 9.04401f, -16.3174f, 9.22949f, 5.56589f, 19.7886f, -20.2123f);
    float bias = dot(mul(M1, X.xy), Y.xy) * rcp(dot(mul(M2, X.xyw), Y.xyw));
    float scale = dot(mul(M3, X.xy), Y.xy) * rcp(dot(mul(M4, X.xzw), Y.xyw));
    bias *= saturate(SpecularColor.g * 50);
    return mad(SpecularColor, max(0, scale), max(0, bias));
}

float clean(float c) {
    return isfinite(c) ? clamp(c, 0.0, 65000.0) : 0.0;
}

[RootSignature("DescriptorTable(SRV(t0, numDescriptors=5), UAV(u0, numDescriptors=4)), RootConstants(num32BitConstants=6, b0)")]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 p = id.xy;
    if (p.x >= width || p.y >= height) return;
    float3 c = noisy[p].rgb;
    colorOut[p] = float4(clean(c.r), clean(c.g), clean(c.b), 1.0);
    float4 packed = normals[p];
    float3 a = diffuse[p].rgb;
    float3 s = specular[p].rgb;
    if (!any(packed.rgb) && !any(a) && !any(s)) {
        diffuseOut[p] = float4(0.5, 0.5, 0.5, 1.0);
        specularOut[p] = float4(0.0, 0.0, 0.0, 1.0);
        normalsOut[p] = 0.0;
        return;
    }
    float3 n = useOct ? oct24(packed.gba) : packed.rgb;
    float len2 = dot(n, n);
    n = len2 > 1e-12 ? n * rsqrt(len2) : float3(0, 0, 1);
    float r = saturate(rough[p][roughChannel]);
    if (gloss) r = 1.0 - r;
    if (specMode == 2) {
        // The material mask stores the squared F0 encoding.
        float3 x2 = s * s;
        s = x2 * (2.0 - x2);
    }
    if (specMode != 0) s = EnvBRDFApprox2(s, r * r, 0.5);
    diffuseOut[p] = float4(a, 1.0);
    specularOut[p] = float4(s, 1.0);
    normalsOut[p] = float4(n, r);
}
