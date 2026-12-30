// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// Same transfer functions, encode and resolve as the original renderer.
// DXC embeds both passes in one shader. Params.g_mode selects the pass.
#include "../../../../crates/larp-gpu/src/transfer.hlsl"
#include "../../../../crates/larp-gpu/src/dlss/nr/shader.hlsl"
