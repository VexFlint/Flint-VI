// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// NVIDIA Image Scaling SDK 1.0.3, MIT. See the included SDK's LICENSE.txt.
#define SHARPEN_ROOT "RootConstants(num32BitConstants=28, b0), DescriptorTable(SRV(t0), UAV(u0)), " \
    "StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_LINEAR, addressU=TEXTURE_ADDRESS_CLAMP, " \
    "addressV=TEXTURE_ADDRESS_CLAMP, addressW=TEXTURE_ADDRESS_CLAMP)"
#define NIS_SCALER 0
#define NIS_VIEWPORT_SUPPORT 1
#define NIS_BLOCK_WIDTH 32
#define NIS_BLOCK_HEIGHT 32
#define NIS_THREAD_GROUP_SIZE 128
#define NIS_CLAMP_OUTPUT (!NIS_HDR_MODE)
#define NIS_LIMIT_RADIANCE 1
#include "../../../../crates/larp-gpu/src/nis/NIS_Main.hlsl"
