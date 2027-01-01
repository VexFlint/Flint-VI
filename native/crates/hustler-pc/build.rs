// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's smooth lamp shadows (83340ca1, e4df26cc) to Native.
// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// SPDX-License-Identifier: GPL-3.0-or-later
// Rebuild Hustler's helper shaders from the recipes in shaders/*.hlsl.
// These are independent of the player's offline render.pack.
use std::env;
use std::path::PathBuf;
use std::process::Command;

const SHADERS: &[(&str, &str, &str)] = &[
    // VODKA Continued, 2026-12-27. Normal's soft shadow filter with Native's atlas format.
    (
        "../../../../shaders/smooth/b1eb5db361c10621.compute.hlsl",
        "smooth_lamps.dxil",
        "-T cs_6_6 -E main -HV 2021 -O3 -Qstrip_reflect -D VODKA_NATIVE_PACKED_SHADOW_ATLAS=1",
    ),
    ("nr.hlsl", "nr.dxil", "-T cs_6_0 -E main"),
    ("quad_mask.hlsl", "quad_mask.dxil", "-T ps_6_0 -E main"),
    ("rays.hlsl", "rays_triangles.dxil", "-T cs_6_6 -E triangles"),
    ("rays.hlsl", "rays_corners.dxil", "-T cs_6_6 -E corners"),
    ("rays.hlsl", "rays_positions.dxil", "-T cs_6_6 -E positions"),
    ("rays.hlsl", "rays_instances.dxil", "-T cs_6_6 -E instances"),
    ("rectangles.hlsl", "rectangles.dxil", "-T gs_6_0 -E main"),
    (
        "rectangles.hlsl",
        "rectangles_c4_t2.dxil",
        "-T gs_6_0 -E main -D COLOUR=float4 -D FIRST=float2",
    ),
    (
        "rectangles.hlsl",
        "rectangles_t2.dxil",
        "-T gs_6_0 -E main -D FIRST=float2",
    ),
    (
        "rectangles.hlsl",
        "rectangles_t4.dxil",
        "-T gs_6_0 -E main -D FIRST=float4",
    ),
    (
        "rectangles.hlsl",
        "rectangles_t4_t4.dxil",
        "-T gs_6_0 -E main -D FIRST=float4 -D SECOND=float4",
    ),
    (
        "sampler_places.hlsl",
        "sampler_places.dxil",
        "-T cs_6_0 -E main",
    ),
    ("rr_guides.hlsl", "rr_guides.dxil", "-T cs_6_0 -E main -Gis"),
    ("rr_amd_prepare.hlsl", "rr_amd_prepare.dxil", "-T cs_6_0 -E main -HV 2018 -Gis"),
    ("rr_amd_compose.hlsl", "rr_amd_compose.dxil", "-T cs_6_0 -E main -HV 2018 -Gis"),
    ("rr_raw_energy.hlsl", "rr_raw_energy.dxil", "-T cs_6_0 -E main -HV 2018 -Gis"),
    ("rr_raw_distance.hlsl", "rr_raw_distance.dxil", "-T cs_6_0 -E main -HV 2018 -Gis"),
    ("rr_raw_layers.hlsl", "rr_raw_layers.dxil", "-T cs_6_0 -E main -HV 2018 -Gis"),
    ("rr_raw_water.hlsl", "rr_raw_water.dxil", "-T cs_6_0 -E main -HV 2018 -Gis"),
    ("rr_raw_glass.hlsl", "rr_raw_glass.dxil", "-T cs_6_0 -E main -HV 2018 -Gis"),
    ("rr_raw_indirect.hlsl", "rr_raw_indirect.dxil", "-T cs_6_0 -E main -HV 2018 -rootsig-define RR_COUNT"),
    ("rr_raw_mask.hlsl", "rr_raw_mask.dxil", "-T cs_6_0 -E main -Gis"),
    (
        "sampler_mips.hlsl",
        "sampler_mips.dxil",
        "-T cs_6_0 -E main",
    ),
    ("screen.hlsl", "screen_corner.dxil", "-T vs_6_6 -E corner"),
    ("screen.hlsl", "screen_texel.dxil", "-T ps_6_6 -E texel"),
    ("screen.hlsl", "screen_pane.dxil", "-T ps_6_6 -E pane"),
    ("sheet.hlsl", "sheet_range.dxil", "-T cs_6_6 -E range"),
    ("sheet.hlsl", "sheet_tile.dxil", "-T cs_6_6 -E tile"),
    (
        "sharpen.hlsl",
        "rcas.dxil",
        "-T cs_6_0 -E main -rootsig-define SHARPEN_ROOT",
    ),
    (
        "sharpen.hlsl",
        "rcas_hdr.dxil",
        "-T cs_6_0 -E main -rootsig-define SHARPEN_ROOT -D SHARPEN_HDR=1",
    ),
    (
        "sharpen.hlsl",
        "rcas_tile.dxil",
        "-T cs_6_0 -E main -rootsig-define SHARPEN_ROOT -D SHARPEN_HDR=1 -D SHARPEN_RCAS_TILE=1",
    ),
    (
        "sharpen.hlsl",
        "cas.dxil",
        "-T cs_6_0 -E main -rootsig-define SHARPEN_ROOT -D SHARPEN_CAS=1",
    ),
    (
        "sharpen.hlsl",
        "cas_hdr.dxil",
        "-T cs_6_0 -E main -rootsig-define SHARPEN_ROOT -D SHARPEN_CAS=1 -D SHARPEN_HDR=1",
    ),
    (
        "nis.hlsl",
        "nis.dxil",
        "-T cs_6_0 -E main -rootsig-define SHARPEN_ROOT -D NIS_HDR_MODE=0",
    ),
    (
        "nis.hlsl",
        "nis_hdr.dxil",
        "-T cs_6_0 -E main -rootsig-define SHARPEN_ROOT -D NIS_HDR_MODE=1",
    ),
    ("warp_resolve.hlsl", "warp_resolve.dxil", "-T cs_6_0 -E main"),
    ("warp_margin.hlsl", "warp_margin.dxil", "-T cs_6_0 -E main"),
    ("warp_field.hlsl", "warp_field.dxil", "-T cs_6_0 -E main"),
    ("wake.hlsl", "wake.dxil", "-T cs_6_0 -E main"),
];

fn main() {
    let manifest = "../../../apps/larp/Cargo.toml";
    println!("cargo:rerun-if-changed={manifest}");
    let text = std::fs::read_to_string(manifest).expect("Normal package manifest");
    let version = text.lines().take_while(|l| !l.starts_with("[["))
        .find_map(|l| l.strip_prefix("version = ")).expect("Normal package version");
    println!("cargo:rustc-env=VODKA_MENU_VERSION={}", version.trim().trim_matches('"'));
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let dxc = env::var_os("DXC").unwrap_or_else(|| "dxc".into());
    println!("cargo:rerun-if-env-changed=DXC");
    println!("cargo:rerun-if-changed=shaders");
    println!("cargo:rerun-if-changed=../../../shaders/smooth/b1eb5db361c10621.compute.hlsl");
    println!("cargo:rerun-if-changed=../../../crates/larp-gpu/src/nis");
    println!("cargo:rerun-if-changed=../../../crates/larp-gpu/src/transfer.hlsl");
    println!("cargo:rerun-if-changed=../../../crates/larp-gpu/src/dlss/nr/shader.hlsl");
    println!("cargo:rerun-if-changed=../../../crates/larp-gpu/src/rrraw");
    // A different compiler can change DXIL even when the recipe is identical.
    if std::path::Path::new(&dxc).is_absolute() {
        println!("cargo:rerun-if-changed={}", dxc.to_string_lossy());
    } else {
        println!("cargo:rerun-if-env-changed=PATH");
    }
    for &(input, output, options) in SHADERS {
        let status = Command::new(&dxc)
            .args(options.split_ascii_whitespace())
            .arg("-Fo")
            .arg(out.join(output))
            .arg(PathBuf::from("shaders").join(input))
            .status()
            .expect("Install the DirectX Shader Compiler or set DXC to its executable");
        assert!(
            status.success(),
            "DXC failed to compile {output} from {input}"
        );
    }
}
