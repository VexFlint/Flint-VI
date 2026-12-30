// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! The engine's samplers (`docs/PC_RENDER.md`, "The device").
//!
//! It describes one in the console's words, which name the fields of the card there, and has 16 bytes for it, into which a description of the PC's
//! does not fit. So what is written there is a number: which one of those made so far it is.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;

use super::records::Numbers;

const TAG: u32 = u32::from_le_bytes(*b"smPC");
/// Room for as many as differ. (The engine has 128 at a time.)
const ROOM: usize = 4096;

/// A sampler's record.
pub(super) type Record = [u32; 4];
/// `D3D12_SAMPLER_DESC` as words.
pub(super) type Desc = [u32; 13];

pub(super) struct Samplers {
    numbers: Numbers<Desc>,
    all: bool,
}

impl Samplers {
    pub(super) fn new() -> Samplers {
        Samplers { numbers: Numbers::new(ROOM), all: std::env::var("LARP_ANISO_ALL").is_ok_and(|v| v.trim() == "1") }
    }

    /// What the engine keeps for the sampler it describes. `None`: there is no room for another one.
    pub(super) fn record(&self, described: &[u32; 27]) -> Option<Record> {
        let mode = UpscalerBias::from_number(SHARPNESS.load(Relaxed));
        let d = sharpened(plain(described, mode), (TEXELS.load(Relaxed), self.all));
        let d = super::mip_bias::adjust_beside(d, mode.takes(described));
        // SAFETY: 52 bytes of numbers.
        let words = unsafe { (&raw const d).cast::<Desc>().read() };
        Some([TAG, self.numbers.number(&words)?.into(), 0, 0])
    }

    /// What a record says.
    pub(super) fn read(&self, r: &Record) -> Option<&Desc> {
        (r[0] == TAG).then(|| self.numbers.at(r[1] as usize)).flatten()
    }
}

/// Minimum for newly recorded samplers. Existing records stay immutable.
static TEXELS: AtomicU32 = AtomicU32::new(16);

pub(crate) fn filtering(texels: u32) {
    TEXELS.store(texels.min(16), Relaxed);
}

/// The title writes its upscaling bias into word 12 of material samplers.
/// Read the settings anew when it makes a sampler, including after a reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum UpscalerBias {
    Sharp = 0,
    Soft = 1,
    Off = 2,
}

static SHARPNESS: AtomicU32 = AtomicU32::new(UpscalerBias::Sharp as u32);

pub(crate) fn ask_texture_sharpness(mode: u32) {
    SHARPNESS.store(mode, Relaxed);
}

pub(crate) fn parse_texture_sharpness(word: &str) -> Option<u32> {
    UpscalerBias::parse(word).map(|mode| mode as u32)
}

impl UpscalerBias {
    fn parse(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "sharp" | "1" | "on" | "true" | "yes" => Some(Self::Sharp),
            "soft" => Some(Self::Soft),
            "off" | "0" | "false" | "no" => Some(Self::Off),
            _ => None,
        }
    }

    fn from_number(mode: u32) -> Self {
        match mode {
            1 => Self::Soft,
            2 => Self::Off,
            _ => Self::Sharp,
        }
    }

    fn of(self, secondary: f32) -> f32 {
        if !secondary.is_finite() || self == Self::Off {
            return 0.0;
        }
        // Soften before the signed 1.4 clamp: -2.585 becomes -1.585.
        let taken = if self == Self::Soft && secondary < 0.0 { (secondary + 1.0).min(0.0) } else { secondary };
        taken.clamp(-2.0, 31.0 / 16.0)
    }

    fn takes(self, words: &[u32; 27]) -> bool {
        let secondary = f32::from_bits(words[12]);
        self != Self::Off && secondary.is_finite() && secondary < 0.0
    }
}

/// The engine's description as the PC has it. Its words: flags; how it mixes texels when it magnifies and when it shrinks (0 not, 1 four of them,
/// 2 and 3 the same with several samples), levels (0: there is only the first, 1 not, 2 two of them) and depth; what it makes of the texels (0 their mix,
/// 1 the least, 2 the greatest); how it goes on past the edges, three words; the least and the greatest level and what is added to it (decimals);
/// another such; samples; two words on those; the comparison; the colour past the edges, four words; the rest is the console's.
fn plain(w: &[u32; 27], mode: UpscalerBias) -> D3D12_SAMPLER_DESC {
    const COMPARES: std::ops::RangeInclusive<u32> = 2..=7;
    let number = |i: usize| f32::from_bits(w[i]);
    let primary = if number(11).is_finite() { number(11) } else { 0.0 };
    let secondary = mode.of(number(12));
    // A lone primary keeps its bits, including negative zero, in the record.
    let bias = if secondary == 0.0 { primary } else { primary + secondary };
    let mixes = |f: u32| u32::from(f == 1 || f == 3);
    let several = w[1] >= 2 || w[2] >= 2;
    // (There the instruction says that it compares, and the sampler only how. Here a sampler that compares is another one.)
    let makes = match w[5] {
        1 => 2,
        2 => 3,
        _ => u32::from(COMPARES.contains(&w[16])),
    };
    let filter = if several { 0x55 } else { mixes(w[2]) << 4 | mixes(w[1]) << 2 | u32::from(w[3] == 2) };
    let past = |i: usize| D3D12_TEXTURE_ADDRESS_MODE(w[i] as i32);
    D3D12_SAMPLER_DESC {
        Filter: D3D12_FILTER((makes << 7 | filter) as i32),
        AddressU: past(6),
        AddressV: past(7),
        AddressW: past(8),
        MipLODBias: bias.clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX),
        MaxAnisotropy: if several { w[13].clamp(1, 16) } else { 1 },
        ComparisonFunc: D3D12_COMPARISON_FUNC(w[16].max(1) as i32),
        BorderColor: [17, 18, 19, 20].map(number),
        MinLOD: number(9),
        MaxLOD: number(if w[3] == 0 { 9 } else { 10 }),
    }
}

/// The picture setting of every game on the PC: surfaces seen at a slant are read with up to `texels` samples. (Not where a sampler compares, or takes
/// the least or greatest, or reads one level alone: those are for calculations.)
fn sharpened(mut d: D3D12_SAMPLER_DESC, (texels, all): (u32, bool)) -> D3D12_SAMPLER_DESC {
    let filter = d.Filter.0;
    let looks = filter >> 7 == 0 && d.ComparisonFunc.0 <= 1 && d.MinLOD < d.MaxLOD;
    let (several, two_levels) = (filter & 0x40 != 0, filter & 0x15 == 0x15);
    if texels >= 2 && looks && (several || two_levels && all) {
        d.Filter = D3D12_FILTER_ANISOTROPIC;
        d.MaxAnisotropy = d.MaxAnisotropy.max(texels).min(16);
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::mip_bias;
    use crate::render::testgpu::{Gpu, committed};
    use crate::render::textures::as_desc;
    use larp_game::settings::{MIP_BIAS_AUTO, MIP_BIAS_AUTO_SOFT};
    use windows::Win32::Graphics::Dxgi::Common::*;

    struct Restore;

    impl Drop for Restore {
        fn drop(&mut self) {
            ask_texture_sharpness(0);
            filtering(16);
            mip_bias::ask(0.0);
            mip_bias::set_scale(None);
        }
    }

    fn recorded(all: &Samplers, w: &[u32; 27]) -> D3D12_SAMPLER_DESC {
        as_desc(all.read(&all.record(w).unwrap()).unwrap())
    }

    fn described(filters: [u32; 3], makes: u32, compares: u32) -> [u32; 27] {
        let mut w = [0; 27];
        w[1..4].copy_from_slice(&filters);
        (w[5], w[16]) = (makes, compares);
        w[6..9].copy_from_slice(&[1, 2, 3]);
        (w[9], w[10], w[11], w[13]) = (0, 8f32.to_bits(), (-0.5f32).to_bits(), 1);
        w[17..21].copy_from_slice(&[1f32, 0.5, 0.25, 1.0].map(f32::to_bits));
        w
    }

    #[test]
    fn material_samplers_keep_the_upscaler_bias_by_default() {
        let _card_test = crate::d3d::tests::one_at_a_time();
        let all = Samplers::new();
        let mut w = described([1, 1, 2], 0, 0);
        w[11] = 0;
        for bias in [0.0f32, -2.0] {
            w[12] = bias.to_bits();
            let d = recorded(&all, &w);
            assert_eq!(d.MipLODBias, bias);
        }
    }

    #[test]
    fn the_secondary_word_is_softened_before_it_is_clamped() {
        use UpscalerBias::*;
        let mut w = described([1, 1, 2], 0, 0);
        for (secondary, sharp, soft) in [
            (-1.585f32, -1.585, -0.585), (-2.0, -2.0, -1.0), (-2.585, -2.0, -1.585), (-0.25, -0.25, 0.0),
            (0.0, 0.0, 0.0), (0.75, 0.75, 0.75), (2.0, 1.9375, 1.9375),
            (f32::NAN, 0.0, 0.0), (f32::INFINITY, 0.0, 0.0), (f32::NEG_INFINITY, 0.0, 0.0),
        ] {
            w[12] = secondary.to_bits();
            for (mode, added) in [(Sharp, sharp), (Soft, soft), (Off, 0.0)] {
                assert!((plain(&w, mode).MipLODBias - (-0.5 + added)).abs() < 1e-6, "{mode:?} {secondary}");
                assert_eq!(mode.takes(&w), mode != Off && secondary.is_finite() && secondary < 0.0);
            }
        }
        w[11] = (-0.0f32).to_bits();
        w[12] = 0;
        assert_eq!(plain(&w, Sharp).MipLODBias.to_bits(), w[11]);
        w[12] = (-1.0f32).to_bits();
        for primary in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            w[11] = primary.to_bits();
            assert_eq!(plain(&w, Sharp).MipLODBias, -1.0);
        }
        w[11] = D3D12_MIP_LOD_BIAS_MIN.to_bits();
        assert_eq!(plain(&w, Sharp).MipLODBias, D3D12_MIP_LOD_BIAS_MIN);
        w[11] = D3D12_MIP_LOD_BIAS_MAX.to_bits();
        w[12] = 1.0f32.to_bits();
        assert_eq!(plain(&w, Sharp).MipLODBias, D3D12_MIP_LOD_BIAS_MAX);
    }

    #[test]
    fn new_records_take_live_settings_and_keep_explicit_anisotropy() {
        let _card_test = crate::d3d::tests::one_at_a_time();
        let _restore = Restore;
        let mut all = Samplers { numbers: Numbers::new(32), all: false };
        let mut w = described([3, 3, 2], 0, 0);
        w[13] = 4;
        let first = all.record(&w).unwrap();
        filtering(0);
        assert_eq!(recorded(&all, &w).MaxAnisotropy, 4);
        let original: D3D12_SAMPLER_DESC = as_desc(all.read(&first).unwrap());
        assert_eq!(original.MaxAnisotropy, 16, "a record already in use stays as it was");
        filtering(8);
        all.all = true;
        assert_eq!(recorded(&all, &w).MaxAnisotropy, 8);
        assert_eq!(recorded(&all, &described([1, 1, 2], 0, 0)).MaxAnisotropy, 8);
        filtering(16);
        filtering(0);
        all.all = false;
        assert_eq!(recorded(&all, &w).MaxAnisotropy, 4);

        w[12] = (-2.0f32).to_bits();
        mip_bias::set_scale(Some(0.5));
        for (mode, automatic) in [(MIP_BIAS_AUTO, -2.0), (MIP_BIAS_AUTO_SOFT, -1.0)] {
            mip_bias::ask(mode);
            for (setting, expected) in [(0, -2.5), (1, -1.5), (2, -0.5 + automatic)] {
                ask_texture_sharpness(setting);
                assert_eq!(recorded(&all, &w).MipLODBias, expected);
            }
        }
        ask_texture_sharpness(0);
        mip_bias::ask(-0.35);
        assert_eq!(recorded(&all, &w).MipLODBias, -2.85);
    }

    #[test]
    fn a_sampler_is_the_same_on_the_pc() {
        let filter = |filters, makes, compares| plain(&described(filters, makes, compares), UpscalerBias::Sharp).Filter;
        assert_eq!(filter([0, 0, 1], 0, 0), D3D12_FILTER_MIN_MAG_MIP_POINT);
        assert_eq!(filter([1, 1, 2], 0, 0), D3D12_FILTER_MIN_MAG_MIP_LINEAR);
        assert_eq!(filter([1, 0, 1], 0, 0), D3D12_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT);
        assert_eq!(filter([1, 1, 1], 0, 4), D3D12_FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT);
        assert_eq!(filter([1, 1, 1], 0, 8), D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT, "always is no comparison");
        assert_eq!(filter([1, 1, 2], 1, 0), D3D12_FILTER_MINIMUM_MIN_MAG_MIP_LINEAR);
        assert_eq!(filter([0, 0, 1], 2, 0), D3D12_FILTER_MAXIMUM_MIN_MAG_MIP_POINT);
        assert_eq!(filter([3, 3, 2], 0, 0), D3D12_FILTER_ANISOTROPIC);
        let d = plain(&described([3, 3, 2], 0, 0), UpscalerBias::Sharp);
        assert_eq!((d.AddressU.0, d.AddressV.0, d.AddressW.0, d.MaxAnisotropy, d.ComparisonFunc.0), (1, 2, 3, 1, 1));
        assert_eq!((d.MipLODBias, d.MinLOD, d.MaxLOD, d.BorderColor), (-0.5, 0.0, 8.0, [1.0, 0.5, 0.25, 1.0]));
        assert_eq!(plain(&described([1, 1, 0], 0, 0), UpscalerBias::Sharp).MaxLOD, 0.0, "only the first level");
    }

    #[test]
    fn slanted_surfaces_are_read_with_more_texels() {
        let of = |filters, makes, compares, finer| {
            let d = sharpened(plain(&described(filters, makes, compares), UpscalerBias::Sharp), finer);
            (d.Filter, d.MaxAnisotropy)
        };
        assert_eq!(of([3, 3, 2], 0, 0, (16, false)), (D3D12_FILTER_ANISOTROPIC, 16));
        assert_eq!(of([3, 3, 2], 0, 0, (0, false)), (D3D12_FILTER_ANISOTROPIC, 1));
        assert_eq!(of([1, 1, 2], 0, 0, (16, false)), (D3D12_FILTER_MIN_MAG_MIP_LINEAR, 1));
        assert_eq!(of([1, 1, 2], 0, 0, (8, true)), (D3D12_FILTER_ANISOTROPIC, 8));
        assert_eq!(of([1, 1, 2], 0, 4, (8, true)), (D3D12_FILTER_COMPARISON_MIN_MAG_MIP_LINEAR, 1));
        assert_eq!(of([3, 3, 2], 2, 0, (8, true)), (D3D12_FILTER_MAXIMUM_ANISOTROPIC, 1));
        assert_eq!(of([3, 3, 0], 0, 0, (8, true)), (D3D12_FILTER_ANISOTROPIC, 1), "one level");
    }

    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    fn coloured_mips(gpu: &Gpu) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 4,
            Height: 4,
            DepthOrArraySize: 1,
            MipLevels: 3,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let mut texture: Option<ID3D12Resource> = None;
        // SAFETY: a new texture and its three upload footprints.
        let mut rows = [D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); 3];
        let mut bytes = 0;
        unsafe {
            gpu.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut texture).unwrap();
            gpu.device.GetCopyableFootprints(&desc, 0, 3, 0, Some(rows.as_mut_ptr()), None, None, Some(&mut bytes));
        }
        let texture = texture.unwrap();
        let upload = committed(&gpu.device, D3D12_HEAP_TYPE_UPLOAD, bytes, D3D12_RESOURCE_FLAG_NONE);
        let base = crate::d3d::tests::mapped(&upload).unwrap() as *mut u8;
        let place = |resource: &ID3D12Resource, kind, what| D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: the copy borrows each resource through completion.
            pResource: unsafe { std::mem::transmute_copy(resource) },
            Type: kind,
            Anonymous: what,
        };
        // SAFETY: write only the texels inside each footprint. Both resources
        // live until the copies and the transition have finished.
        gpu.run(|list| unsafe {
            for (mip, (layout, colour)) in rows.into_iter().zip([GREEN, RED, BLUE]).enumerate() {
                let f = layout.Footprint;
                for y in 0..f.Height {
                    let row = base.add(layout.Offset as usize + (y * f.RowPitch) as usize);
                    for x in 0..f.Width {
                        row.cast::<[u8; 4]>().add(x as usize).write(colour);
                    }
                }
                let from = place(&upload, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: layout });
                let to = place(&texture, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: mip as u32 });
                list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            }
            list.ResourceBarrier(&[crate::d3d::tests::transition(&texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
        });
        texture
    }

    #[test]
    fn the_card_reads_the_mip_chosen_by_the_recorded_sampler() {
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory4};
        const CODE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/sampler_mips.dxil"));
        let _card_test = crate::d3d::tests::one_at_a_time();
        let Some(gpu) = Gpu::get() else {
            eprintln!("No D3D12 device for the sampler readback");
            return;
        };
        let _restore = Restore;
        let device = &gpu.device;
        let texture = coloured_mips(&gpu);
        let result = committed(device, D3D12_HEAP_TYPE_DEFAULT, 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        let all = Samplers::new();
        let mut w = described([1, 1, 2], 0, 0);
        w[10] = 12.0f32.to_bits();
        w[11] = 0;
        mip_bias::set_scale(Some(0.5));
        // SAFETY: the shader supplies its root signature. Each dispatch has
        // completed before we replace the sampler or read the four bytes.
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
            let adapter: IDXGIAdapter1 = factory.EnumAdapterByLuid(device.GetAdapterLuid()).unwrap();
            let name = adapter.GetDesc1().unwrap().Description;
            eprintln!("Sampler readback on {}", String::from_utf16_lossy(&name).trim_end_matches('\0'));
            let root: ID3D12RootSignature = device.CreateRootSignature(0, CODE).unwrap();
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: CODE.as_ptr().cast(), BytecodeLength: CODE.len() },
                ..Default::default()
            };
            let pipeline: ID3D12PipelineState = device.CreateComputePipelineState(&desc).unwrap();
            let heap = |kind| -> ID3D12DescriptorHeap {
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind, NumDescriptors: 1, Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, NodeMask: 0,
                }).unwrap()
            };
            let views = heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let samplers = heap(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER);
            device.CreateShaderResourceView(&texture, None, views.GetCPUDescriptorHandleForHeapStart());
            for (mode, secondary, extra, expected) in [
                (UpscalerBias::Sharp, -2.0f32, 0.0, GREEN),
                (UpscalerBias::Soft, -2.0, 0.0, RED),
                (UpscalerBias::Off, -2.0, 0.0, BLUE),
                (UpscalerBias::Sharp, 0.0, MIP_BIAS_AUTO, GREEN),
                (UpscalerBias::Sharp, 0.0, -1.0, RED),
            ] {
                ask_texture_sharpness(mode as u32);
                mip_bias::ask(extra);
                w[12] = secondary.to_bits();
                let d = recorded(&all, &w);
                device.CreateSampler(&d, samplers.GetCPUDescriptorHandleForHeapStart());
                gpu.run(|list| {
                    list.SetComputeRootSignature(&root);
                    list.SetPipelineState(&pipeline);
                    list.SetDescriptorHeaps(&[Some(views.clone()), Some(samplers.clone())]);
                    list.SetComputeRootDescriptorTable(0, views.GetGPUDescriptorHandleForHeapStart());
                    list.SetComputeRootDescriptorTable(1, samplers.GetGPUDescriptorHandleForHeapStart());
                    list.SetComputeRootUnorderedAccessView(2, result.GetGPUVirtualAddress());
                    list.Dispatch(1, 1, 1);
                });
                let rgba = gpu.read_buffer(&result, 0, 4);
                let extra = if extra == MIP_BIAS_AUTO { "auto".to_owned() } else { extra.to_string() };
                eprintln!("{mode:?}, word 12 = {secondary}, extra = {extra}, bias = {}: {rgba:?}", d.MipLODBias);
                assert_eq!(rgba, expected);
            }
        }
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }

    #[test]
    fn filtering_changes_new_records_only() {
        let all = Samplers::new();
        let input = described([3, 3, 2], 0, 0);
        filtering(4);
        let first = all.record(&input).unwrap();
        filtering(16);
        let second = all.record(&input).unwrap();
        let old: D3D12_SAMPLER_DESC = as_desc(all.read(&first).unwrap());
        let new: D3D12_SAMPLER_DESC = as_desc(all.read(&second).unwrap());
        assert_eq!((old.MaxAnisotropy, new.MaxAnisotropy), (4, 16));
    }

    #[test]
    fn a_record_says_which_sampler_it_is() {
        let _card_test = crate::d3d::tests::one_at_a_time();
        let all = Samplers { numbers: Numbers::new(2), all: false };
        let (a, b) = (described([1, 1, 2], 0, 0), described([0, 0, 1], 0, 0));
        let (first, second) = (all.record(&a).unwrap(), all.record(&b).unwrap());
        assert_ne!(first, second);
        assert_eq!(all.record(&a), Some(first));
        let d: D3D12_SAMPLER_DESC = as_desc(all.read(&second).unwrap());
        assert_eq!((d.Filter, d.MaxLOD), (D3D12_FILTER_MIN_MAG_MIP_POINT, 8.0));
        assert!(all.record(&described([3, 3, 2], 0, 0)).is_none(), "there is no room");
        assert!(all.read(&[0; 4]).is_none() && all.read(&[TAG, 7, 0, 0]).is_none());
    }
}
