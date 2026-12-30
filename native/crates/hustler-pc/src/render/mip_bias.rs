// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Extra bias for dynamic samplers (texture_bias, LARP_MIP_BIAS). Automatic
//! modes fill in the upscaler bias only where the title did not supply it.
//! A number shifts even a material sampler that already took word 12.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

use larp_game::settings::{MIP_BIAS_AUTO, MIP_BIAS_AUTO_SOFT};
use windows::Win32::Graphics::Direct3D12::*;

static ASKED: AtomicU64 = AtomicU64::new(0);
static RATIO: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Off,
    Auto,
    AutoSoft,
    Offset(f32),
}

pub(crate) fn ask(value: f64) {
    ASKED.store(value.to_bits(), Relaxed);
}

fn mode() -> Mode {
    match f64::from_bits(ASKED.load(Relaxed)) {
        MIP_BIAS_AUTO => Mode::Auto,
        MIP_BIAS_AUTO_SOFT => Mode::AutoSoft,
        0.0 => Mode::Off,
        v if (-16.0..=16.0).contains(&v) => Mode::Offset(v as f32),
        _ => Mode::Off,
    }
}

/// Render width over output width, or none while DLSS is off.
pub(super) fn set_scale(ratio: Option<f32>) {
    RATIO.store(
        ratio
            .filter(|r| r.is_finite() && *r > 0.0)
            .map_or(0, f32::to_bits),
        Relaxed,
    );
}

pub(super) fn render_ratio() -> f32 {
    f32::from_bits(RATIO.load(Relaxed))
}

fn offset(mode: Mode, ratio: f32) -> f32 {
    let v = match mode {
        Mode::Off => 0.0,
        Mode::Offset(v) => v,
        _ if !ratio.is_finite() || ratio <= 0.0 => 0.0,
        Mode::Auto => ratio.log2() - 1.0,
        Mode::AutoSoft => ratio.log2(),
    };
    if v.is_finite() {
        v.clamp(-16.0, 16.0)
    } else {
        0.0
    }
}

fn offset_beside(mode: Mode, ratio: f32, biased: bool) -> f32 {
    match mode {
        Mode::Auto | Mode::AutoSoft if biased => 0.0,
        _ => offset(mode, ratio),
    }
}

fn apply(mut desc: D3D12_SAMPLER_DESC, offset: f32) -> D3D12_SAMPLER_DESC {
    // Filter names comparison and min/max reduction. A plain sampler can
    // have an unused ComparisonFunc. Keep flat ranges and point reads too.
    let filter = desc.Filter.0;
    let reduction = (filter >> 7) & 3;
    if offset == 0.0
        || reduction != 0
        || desc.MinLOD >= desc.MaxLOD
        || (filter & 0x40 == 0 && filter & 0x14 == 0)
    {
        return desc;
    }
    let bias = if desc.MipLODBias.is_nan() {
        0.0
    } else {
        desc.MipLODBias
    };
    desc.MipLODBias = (bias + offset).clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX);
    desc
}

pub(super) fn adjust_beside(desc: D3D12_SAMPLER_DESC, biased: bool) -> D3D12_SAMPLER_DESC {
    apply(desc, offset_beside(mode(), render_ratio(), biased))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_automatic_offsets_need_a_scale_and_no_bias_from_the_title() {
        for ratio in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(offset(Mode::Auto, ratio), 0.0);
            assert_eq!(offset(Mode::AutoSoft, ratio), 0.0);
        }
        for (ratio, sharp) in [
            (0.5, -2.0),
            (2.0 / 3.0, -1.5849625),
            (1.0 / 3.0, -2.5849625),
            (1.0, -1.0),
        ] {
            for (mode, want) in [(Mode::Auto, sharp), (Mode::AutoSoft, sharp + 1.0)] {
                assert!((offset_beside(mode, ratio, false) - want).abs() < 1e-6);
                assert_eq!(offset_beside(mode, ratio, true), 0.0);
            }
        }
        for biased in [true, false] {
            assert_eq!(offset_beside(Mode::Off, 0.5, biased), 0.0);
            assert_eq!(offset_beside(Mode::Offset(-0.35), 0.0, biased), -0.35);
        }
    }

    #[test]
    fn only_mip_filtered_colour_reads_get_the_extra_offset() {
        let d = D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            ComparisonFunc: D3D12_COMPARISON_FUNC_ALWAYS,
            MipLODBias: -0.5,
            MaxLOD: 12.0,
            ..Default::default()
        };
        for filter in [
            D3D12_FILTER_COMPARISON_MIN_MAG_MIP_LINEAR,
            D3D12_FILTER_MINIMUM_MIN_MAG_MIP_LINEAR,
            D3D12_FILTER_MAXIMUM_ANISOTROPIC,
            D3D12_FILTER_MIN_MAG_MIP_POINT,
            D3D12_FILTER_MIN_MAG_POINT_MIP_LINEAR,
        ] {
            let kept = D3D12_SAMPLER_DESC {
                Filter: filter,
                ..d
            };
            assert_eq!(apply(kept, -1.0), kept);
        }
        for max in [0.0, -1.0] {
            let flat = D3D12_SAMPLER_DESC { MaxLOD: max, ..d };
            assert_eq!(apply(flat, -1.0), flat);
        }
        assert_eq!(apply(d, 0.0), d);
        assert_eq!(apply(d, -1.0).MipLODBias, -1.5);
        let aniso = D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER_ANISOTROPIC,
            ..d
        };
        assert_eq!(apply(aniso, 0.25).MipLODBias, -0.25);
        let positive = D3D12_SAMPLER_DESC {
            MipLODBias: 1.0,
            ..d
        };
        assert_eq!(apply(d, -16.0).MipLODBias, D3D12_MIP_LOD_BIAS_MIN);
        assert_eq!(apply(positive, 16.0).MipLODBias, D3D12_MIP_LOD_BIAS_MAX);
    }
}
