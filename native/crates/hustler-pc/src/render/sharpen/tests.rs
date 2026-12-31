// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::render::testgpu::{Gpu, committed};
use windows::Win32::Graphics::Dxgi::*;

#[test]
fn settings_and_config() {
    let _guard = crate::d3d::tests::one_at_a_time();
    for off in [-1.0, -0.0, f64::NAN, f64::INFINITY, f64::MIN_POSITIVE] {
        ask(2.0);
        assert_eq!(strength(), 1.0);
        ask(off);
        assert!(!active());
        assert!(TRIM_DISABLED.load(Acquire));
        trim_disabled();
        assert!(!TRIM_DISABLED.load(Acquire));
    }
    for (n, want) in [
        (1, Mode::Cas),
        (2, Mode::Nis),
        (99, Mode::Rcas),
        (0, Mode::Rcas),
    ] {
        ask_mode(n);
        assert_eq!(mode(), want);
    }
    for hdr in [false, true] {
        let cfg = nis_config(0.5, 1919, 1079, hdr);
        assert_eq!(cfg.input_viewport, [0, 0, 1919, 1079]);
        assert_eq!(cfg.output_viewport, cfg.input_viewport);
        assert_eq!(cfg.scale, [1.0; 2]);
        assert_eq!(cfg.src_norm, [1.0 / 1919.0, 1.0 / 1079.0]);
        assert_eq!(cfg.src_norm, cfg.dst_norm);
        assert_eq!(
            cfg.detect_thres,
            if hdr { 32.0 / 1024.0 } else { 64.0 / 1024.0 }
        );
        assert_eq!(cfg.sharp_strength_min, 0.4);
        assert!(nis_config(1.0, 1, 1, hdr).sharp_strength_min > cfg.sharp_strength_min);
        for mode in [Mode::Rcas, Mode::Cas, Mode::Nis] {
            let direct = Filter {
                mode,
                hdr,
                tile: false,
                strength: 0.5,
            };
            assert_eq!(
                Filter {
                    tile: true,
                    ..direct
                }
                .index()
                    != direct.index(),
                hdr && mode == Mode::Rcas
            );
        }
    }
}

#[test]
fn views_require_concrete_color_formats() {
    for (raw, view) in [
        (DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_UNORM),
        (
            DXGI_FORMAT_R10G10B10A2_TYPELESS,
            DXGI_FORMAT_R10G10B10A2_UNORM,
        ),
        (
            DXGI_FORMAT_R16G16B16A16_TYPELESS,
            DXGI_FORMAT_R16G16B16A16_FLOAT,
        ),
        (DXGI_FORMAT_R11G11B10_FLOAT, DXGI_FORMAT_R11G11B10_FLOAT),
    ] {
        assert_eq!(typed(raw), Some(view));
        assert_eq!(typed(view), Some(view));
    }
    for unsupported in [
        DXGI_FORMAT_D32_FLOAT,
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
        DXGI_FORMAT_R16G16B16A16_UINT,
    ] {
        assert_eq!(typed(unsupported), None);
    }
}

const W: usize = 41;
const H: usize = 35;
const SIZE: [u32; 2] = [W as u32, H as u32];
type Pixel = [f32; 4];

// An antialiased step across x=7/8, a second edge across y=7/8, and
// isolated highlights near a partial 32x32 block. Vary alpha independently.
fn pattern(x: usize, y: usize, bright: bool) -> Pixel {
    let v = match x {
        0..=6 => 0.25,
        7 => 0.34375,
        8 => 0.5625,
        _ => 0.65625,
    };
    let v = if y >= 8 && x < 16 { v + 0.125 } else { v };
    let [r, g, b] = if bright && (30..=34).contains(&x) && (29..=33).contains(&y) {
        let peak = match x {
            30 => 4.0,
            31 => 8.0,
            32 => 24.0,
            _ => 32.0,
        };
        [peak, peak * 0.5, peak * 0.125]
    } else if bright && (x, y) == (W - 1, H - 1) {
        [65504.0, 64.0, 8.0]
    } else {
        [v; 3]
    };
    [r, g, b, ((x + y) % 4 + 1) as f32 * 0.25]
}

fn encode(format: DXGI_FORMAT, p: Pixel) -> Vec<u8> {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM => p.map(|v| (v * 255.0).round() as u8).to_vec(),
        DXGI_FORMAT_R10G10B10A2_UNORM => {
            let [r, g, b, a] = p.map(|v| (v * 1023.0).round() as u32);
            (r | g << 10 | b << 20 | (a >> 8) << 30)
                .to_le_bytes()
                .to_vec()
        }
        // All input components are exactly representable, normal and positive.
        DXGI_FORMAT_R16G16B16A16_FLOAT => p
            .into_iter()
            .flat_map(|v| (((v.to_bits() >> 13) - (112 << 10)) as u16).to_le_bytes())
            .collect(),
        _ => unreachable!(),
    }
}

fn decode(format: DXGI_FORMAT, b: &[u8]) -> Pixel {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM => std::array::from_fn(|i| f32::from(b[i]) / 255.0),
        DXGI_FORMAT_R10G10B10A2_UNORM => {
            let v = u32::from_le_bytes(b.try_into().unwrap());
            std::array::from_fn(|i| {
                if i == 3 {
                    (v >> 30) as f32 / 3.0
                } else {
                    ((v >> (10 * i)) & 1023) as f32 / 1023.0
                }
            })
        }
        DXGI_FORMAT_R16G16B16A16_FLOAT => std::array::from_fn(|i| {
            let h = u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
            let (e, m) = ((h >> 10) & 31, h & 1023);
            assert_ne!(e, 31, "non-finite half {h:#x}");
            let v = if e == 0 {
                f32::from(m) * 2f32.powi(-24)
            } else {
                (1.0 + f32::from(m) / 1024.0) * 2f32.powi(i32::from(e) - 15)
            };
            if h >> 15 == 0 { v } else { -v }
        }),
        _ => unreachable!(),
    }
}

fn run(gpu: &Gpu, pass: &mut Pass, format: DXGI_FORMAT, filter: Filter) -> Vec<u8> {
    let half = format == DXGI_FORMAT_R16G16B16A16_FLOAT;
    let bytes = if half { 8 } else { 4 };
    let pitch = (W * bytes).next_multiple_of(256);
    let len = H * pitch;
    let mut data = vec![0u8; len];
    for y in 0..H {
        for x in 0..W {
            let at = y * pitch + x * bytes;
            data[at..at + bytes]
                .copy_from_slice(&encode(format, pattern(x, y, half && filter.hdr)));
        }
    }
    let device = &gpu.device;
    let dst = texture(device, SIZE, format).unwrap();
    // SAFETY: the output is live for the whole test.
    let desc = unsafe { dst.GetDesc() };
    let flight = pass.prepare(device, &dst, desc, filter).unwrap().unwrap();
    let buffer = |kind| committed(device, kind, len as u64, D3D12_RESOURCE_FLAG_NONE);
    let upload = buffer(D3D12_HEAP_TYPE_UPLOAD);
    let read = buffer(D3D12_HEAP_TYPE_READBACK);
    let location = |resource: &ID3D12Resource, buffer: bool| {
        // SAFETY: all four resources outlive the copies and the fence.
        let mut loc = D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(resource) },
            ..Default::default()
        };
        if buffer {
            loc.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            loc.Anonymous.PlacedFootprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: format,
                    Width: SIZE[0],
                    Height: SIZE[1],
                    Depth: 1,
                    RowPitch: pitch as u32,
                },
            };
        }
        loc
    };
    let uav = (
        D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS,
        D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
        D3D12_BARRIER_SYNC_ALL,
    );
    let copy_in = (
        D3D12_BARRIER_LAYOUT_COPY_DEST,
        D3D12_BARRIER_ACCESS_COPY_DEST,
        D3D12_BARRIER_SYNC_COPY,
    );
    let copy_out = (
        D3D12_BARRIER_LAYOUT_COPY_SOURCE,
        D3D12_BARRIER_ACCESS_COPY_SOURCE,
        D3D12_BARRIER_SYNC_COPY,
    );
    // SAFETY: row-aligned footprints fit both buffers. The GPU completes before mapping readback.
    let result = unsafe {
        let mut ptr = std::ptr::null_mut();
        upload.Map(0, None, Some(&mut ptr)).unwrap();
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), len);
        upload.Unmap(0, None);
        gpu.run(|list| {
            transition(list, &flight.src, uav, copy_in);
            list.CopyTextureRegion(
                &location(&flight.src, false),
                0,
                0,
                0,
                &location(&upload, true),
                None,
            );
            transition(list, &flight.src, copy_in, uav);
            flight.record(list);
            transition(list, &dst, uav, copy_out);
            list.CopyTextureRegion(
                &location(&read, true),
                0,
                0,
                0,
                &location(&dst, false),
                None,
            );
        });
        read.Map(0, None, Some(&mut ptr)).unwrap();
        let result = std::slice::from_raw_parts(ptr.cast::<u8>(), len)
            .chunks_exact(pitch)
            .flat_map(|row| row[..W * bytes].iter().copied())
            .collect::<Vec<_>>();
        read.Unmap(0, None);
        result
    };
    let source = |x: usize, y: usize| {
        let at = y * pitch + x * bytes;
        decode(format, &data[at..at + bytes])
    };
    let got = |x: usize, y: usize| {
        let at = (y * W + x) * bytes;
        decode(format, &result[at..at + bytes])
    };
    let case = format!(
        "{format:?}, shader {}, strength {}",
        filter.index(),
        filter.strength
    );
    let before = source(8, 4)[0] - source(7, 4)[0];
    let after = got(8, 4)[0] - got(7, 4)[0];
    println!("{case}: step {before:.6} -> {after:.6}");
    assert!(after > before, "{case}: no contrast gain");
    let tolerance = if format == DXGI_FORMAT_R8G8B8A8_UNORM {
        1.0 / 255.0
    } else {
        1.0 / 1023.0
    };
    for y in 0..H {
        for x in 0..W {
            let input = source(x, y);
            let out = got(x, y);
            assert_eq!(input[3], out[3], "{case}: alpha at {x},{y}");
            let mut peak = 0.0f32;
            for j in y.saturating_sub(1)..=(y + 1).min(H - 1) {
                for i in x.saturating_sub(1)..=(x + 1).min(W - 1) {
                    for &c in &source(i, j)[..3] {
                        peak = peak.max(c);
                    }
                }
            }
            let limit = if filter.hdr {
                (peak * 1.25 + 0.25).min(65504.0)
            } else {
                1.0
            };
            for c in 0..3 {
                assert!(
                    (0.0..=limit).contains(&out[c]),
                    "{case}: {x},{y} {out:?} exceeds {limit}"
                );
                if (19..=26).contains(&x) || (x <= 3 && y <= 4) {
                    assert!(
                        (out[c] - input[c]).abs() <= tolerance,
                        "{case}: flat {x},{y} {input:?} -> {out:?}"
                    );
                }
            }
        }
    }
    if half && filter.hdr {
        assert!(got(32, 31)[0] > 10.0, "{case}: lost highlight");
    }
    result
}

#[test]
fn all_seven_pipelines_sharpen_on_the_card() {
    let _guard = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else {
        eprintln!("No D3D12 device");
        return;
    };
    // SAFETY: identify the actual D3D12 device by its adapter LUID.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
        let card: IDXGIAdapter1 = factory
            .EnumAdapterByLuid(gpu.device.GetAdapterLuid())
            .unwrap();
        let desc = card.GetDesc1().unwrap();
        println!(
            "D3D12 adapter: {}",
            String::from_utf16_lossy(&desc.Description).trim_end_matches('\0')
        );
    }
    let mut pass = Pass::new(&gpu.device).unwrap();
    for format in [
        DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R16G16B16A16_FLOAT,
    ] {
        for strength in [0.5, 1.0] {
            for mode in [Mode::Rcas, Mode::Cas, Mode::Nis] {
                for hdr in [false, true] {
                    let filter = Filter {
                        mode,
                        hdr,
                        tile: false,
                        strength,
                    };
                    let direct = run(&gpu, &mut pass, format, filter);
                    if mode == Mode::Rcas && hdr {
                        let tiled = run(
                            &gpu,
                            &mut pass,
                            format,
                            Filter {
                                tile: true,
                                ..filter
                            },
                        );
                        assert_eq!(
                            direct, tiled,
                            "direct/tiled mismatch, including partial groups"
                        );
                    }
                }
            }
        }
    }
    assert!(pass.pipelines.iter().all(Option::is_some));
    assert_eq!(gpu.complaints(), Vec::<String>::new());
}

#[test]
fn scratch_and_views_follow_the_batch_fence() {
    use crate::render::{
        mapper::Mapper,
        recorder::Lists,
        submit::{Order, Submission, Word},
    };
    let _guard = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let device = &gpu.device;
    let queue = Submission::new(device, gpu.queue.clone(), Mapper::new(device).unwrap()).unwrap();
    let dst = texture(device, SIZE, DXGI_FORMAT_R16G16B16A16_TYPELESS).unwrap();
    let prepare = || prepare_dlss_target(device, &dst, SIZE, true);
    ask(0.0);
    assert!(prepare().is_none());
    ask_mode(0);
    ask(0.5);
    let bad = texture(device, SIZE, DXGI_FORMAT_R32_UINT).unwrap();
    assert!(prepare_dlss_target(device, &bad, SIZE, true).is_none());
    assert!(prepare_dlss_target(device, &dst, [1, 1], true).is_none());
    let first = prepare().expect("recover from an unsupported format");
    let weak = Arc::downgrade(&first);
    let slot = first.table.ptr;
    let mut open = queue.open(false).unwrap();
    open.sharpen = Some(first);
    // A rapid off/on before present must keep the existing scratch.
    ask(0.0);
    ask(1.0);
    trim_disabled();
    let next = prepare().unwrap();
    assert_eq!(open.sharpen.as_ref().unwrap().src, next.src);
    // Resize and then disable while the first list is still being recorded.
    let small = texture(device, [7, 9], DXGI_FORMAT_R8G8B8A8_UNORM).unwrap();
    let replacement = prepare_dlss_target(device, &small, [7, 9], false).unwrap();
    assert_ne!(replacement.src, next.src);
    drop((replacement, next));
    ask(0.0);
    trim_disabled();
    assert!(
        CACHE
            .lock()
            .unwrap()
            .pass
            .as_ref()
            .unwrap()
            .scratch
            .is_none()
    );
    let flight = open.sharpen.as_ref().unwrap();
    assert_eq!(flight.filter.strength, 0.5);
    flight.record(&open.list);
    // SAFETY: a fresh direct list with the captured resources still attached.
    unsafe { open.list.Close().unwrap() };
    queue.go(0, vec![Order::Run(open)]);
    let done = Arc::new(Word::default());
    queue.signal(0, &done, 1);
    assert!(weak.upgrade().is_some());
    ask(0.2);
    let held: Vec<_> = (1..PAIRS).map(|_| prepare().unwrap()).collect();
    assert!(held.iter().all(|f| f.table.ptr != slot));
    assert!(prepare().is_none(), "a full ring must bypass the filter");
    // A later fence on the same queue proves completion. Only land releases
    // the batch, so no timing assumption is needed for the checks above.
    gpu.run(|_| {});
    queue.land();
    assert_eq!(done.now(), 1);
    assert!(weak.upgrade().is_none());
    assert_eq!(prepare().unwrap().table.ptr, slot);
    drop(held);
    ask(0.0);
    trim_disabled();
    *CACHE.lock().unwrap() = Cache::default();
    assert_eq!(gpu.complaints(), Vec::<String>::new());
}
