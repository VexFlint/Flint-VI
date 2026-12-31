// VODKA Continued, 2026-12-28. Beer by Foxhound via larp-more-better v0.8.1. See native/NOTICE.md.
// SPDX-License-Identifier: GPL-3.0-or-later
#ifdef GLASS_REFLECTOR
#define RS "RootConstants(num32BitConstants=20, b0), DescriptorTable(SRV(t0, numDescriptors=4), UAV(u0, numDescriptors=5))"
#else
#define RS "RootConstants(num32BitConstants=20, b0), DescriptorTable(SRV(t0, numDescriptors=4), UAV(u0, numDescriptors=4))"
#endif
#define RAW_GATE
#include "../../../../crates/larp-gpu/src/rrraw/guides/surface.hlsl"
#include "../../../../crates/larp-gpu/src/rrraw/guides/glass.hlsl"
