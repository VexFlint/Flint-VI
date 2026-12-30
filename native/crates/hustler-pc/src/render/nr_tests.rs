// VODKA Continued, 2026-12-28. Check when the performance advisor can report Neural Rendering.
// VODKA Continued, 2026-12-27. Cover live Neural Rendering settings and multi-pass limits.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
use super::*;
use crate::render::{
    screen,
    testgpu::{self, Gpu},
};

fn upload(
    gpu: &Gpu,
    tex: &ID3D12Resource,
    state: D3D12_RESOURCE_STATES,
    pixel: impl Fn(u32, u32) -> u32,
) {
    // SAFETY: single-subresource, four-byte texels and a whole row per aligned pitch.
    unsafe {
        let desc = tex.GetDesc();
        let pitch = (desc.Width as u32 * 4).next_multiple_of(256);
        let buffer = testgpu::committed(
            &gpu.device,
            D3D12_HEAP_TYPE_UPLOAD,
            u64::from(pitch) * u64::from(desc.Height),
            D3D12_RESOURCE_FLAG_NONE,
        );
        let mut p = std::ptr::null_mut();
        buffer.Map(0, None, Some(&mut p)).unwrap();
        for y in 0..desc.Height {
            let row = p.cast::<u32>().add((y * (pitch / 4)) as usize);
            for x in 0..desc.Width as u32 {
                row.add(x as usize).write(pixel(x, y));
            }
        }
        buffer.Unmap(0, None);
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&buffer),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: desc.Format,
                        Width: desc.Width as u32,
                        Height: desc.Height,
                        Depth: 1,
                        RowPitch: pitch,
                    },
                },
            },
        };
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(tex),
            ..Default::default()
        };
        gpu.run(|list| {
            turn(list, tex, state, D3D12_RESOURCE_STATE_COPY_DEST);
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            turn(list, tex, D3D12_RESOURCE_STATE_COPY_DEST, state);
        });
    }
}

fn read(gpu: &Gpu, tex: &ID3D12Resource, state: D3D12_RESOURCE_STATES) -> Vec<u32> {
    let mut result = None;
    // SAFETY: keep the readback buffer through completion, then strip row padding.
    gpu.run(|list| unsafe {
        turn(list, tex, state, D3D12_RESOURCE_STATE_COPY_SOURCE);
        result = Some(screen::read_back(&gpu.device, list, tex).unwrap());
        turn(list, tex, D3D12_RESOURCE_STATE_COPY_SOURCE, state);
    });
    let (buffer, footprint) = result.unwrap();
    screen::mapped(&buffer)
        .unwrap()
        .chunks(footprint.RowPitch as usize)
        .flat_map(|row| row[..footprint.Width as usize * 4].chunks_exact(4))
        .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
        .collect()
}

#[test]
fn failure_limit_counts_only_consecutive_refusals() {
    let mut failures = 0;
    for _ in 0..7 {
        assert_eq!(State::evaluated(&mut failures, 0xbad0_0001), Ok(false));
    }
    assert_eq!(State::evaluated(&mut failures, 1), Ok(true));
    assert_eq!(failures, 0);
    for _ in 0..7 {
        assert_eq!(State::evaluated(&mut failures, 0xbad0_0001), Ok(false));
    }
    assert!(State::evaluated(&mut failures, 0xbad0_0001).is_err());
    assert!(State::evaluated(&mut 0, runtime::OUT_OF_DATE).is_err());
}

#[test]
fn feature_18() {
    let _card = crate::d3d::tests::one_at_a_time();
    if !super::super::model_dirs()
        .iter()
        .any(|d| std::path::Path::new(d).join("nvngx_dlssnr.dll").is_file())
    {
        eprintln!("Skipping Feature 18: signed model absent");
        return;
    }
    // NGX and its model remain loaded for the process lifetime. Isolate
    // them from the renderer's fixed-address and upscaler reset tests.
    const CHILD: &str = "HUSTLER_TEST_FEATURE_18";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::feature_18")
            .split_once("::")
            .unwrap()
            .1;
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        eprint!("{}", String::from_utf8_lossy(&child.stderr));
        let stdout = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && stdout.contains("1 passed"),
            "{stdout}"
        );
        return;
    }
    let Some(gpu) = Gpu::get() else { return };
    let device = &gpu.device;
    if !runtime::blackwell(device) {
        eprintln!("Skipping the signed Feature 18 test on a non-Blackwell adapter");
        return;
    }
    super::super::ready(device).unwrap();
    let size = [1920, 1080];
    let render = [1280, 720];
    let source = texture(device, size, PROXY_FORMAT, D3D12_RESOURCE_STATE_COMMON).unwrap();
    let depth = texture(device, render, DXGI_FORMAT_R32_FLOAT, READ).unwrap();
    let motion = texture(device, render, DXGI_FORMAT_R16G16_FLOAT, READ).unwrap();
    upload(&gpu, &source, D3D12_RESOURCE_STATE_COMMON, |x, y| {
        u32::from_le_bytes([
            (48 + x * 144 / size[0]) as u8,
            (64 + y * 128 / size[1]) as u8,
            128,
            193,
        ])
    });
    upload(&gpu, &depth, READ, |_, _| 0.5f32.to_bits());
    upload(&gpu, &motion, READ, |_, _| 0);
    let inputs = Inputs::test(
        depth,
        motion,
        framegen::Said {
            frame_ms: 16.0,
            render,
            motion_size: render,
            motion_scale: [1.0; 2],
            jitter: [0.0; 2],
            reset: false,
            planes: [0.1, 1000.0],
            fov: 1.0,
            depth_inverted: true,
            motion_jittered: false,
        },
    );
    let released = runtime::RELEASED.load(Relaxed);
    let mut state = State::default();
    choose(true);
    // The fixture supplies DLSS guides without running an upscaling pass.
    super::super::tests::simulate_dlss(true);
    assert!(active());
    for scale in [1.0, 0.5] {
        choose_scale(Some(scale));
        let work = work_size(size, scale as f32);
        // Settle this scale before checking the creation and in-flight lifetimes.
        state.selection.update(
            Selection {
                scale: scale as f32,
                model: CONTROLS.read().model,
            },
            Instant::now() - Duration::from_millis(251),
        );
        let mut record = |guides| {
            let mut held = None;
            let mut output = None;
            gpu.run(|list| {
                output = state.present(
                    device,
                    list,
                    &source,
                    size,
                    PROXY_FORMAT,
                    false,
                    guides,
                    &mut held,
                );
            });
            (output, held)
        };
        let (output, creation) = record(Some(&inputs));
        assert!(output.is_none() && creation.is_some());
        // A creation list still owned by Air must not be evaluated yet.
        assert!(record(Some(&inputs)).1.is_none());
        drop(creation);
        assert!(record(None).1.is_none());
        let mut flights = Vec::new();
        for _ in 0..SETS {
            let (output, held) = record(Some(&inputs));
            let (resolved, _) = output.expect("Feature 18 evaluation");
            assert_ne!(resolved, source);
            assert!(flights.iter().all(|(other, _)| other != &resolved));
            flights.push((resolved, held.unwrap()));
        }
        // Simulate four pending flights. Only the retired slot may be written.
        assert!(record(Some(&inputs)).1.is_none());
        // FSR's real draw owns the same slot after the generated flip retires.
        let second_flight = flights[1].1.clone();
        let (retired, held) = flights.remove(1);
        drop(held);
        assert!(record(Some(&inputs)).1.is_none());
        drop(second_flight);
        let (output, held) = record(Some(&inputs));
        let (resolved, _) = output.unwrap();
        assert_eq!(resolved, retired);
        let held = held.unwrap();
        assert!(matches!(
            state.backend.upgrade().as_deref(),
            Some(runtime::Backend::SignedNgx(_))
        ));
        let set = held._set.as_ref().unwrap();
        assert_eq!(set.shape.work, work);
        let model = read(&gpu, &set.model, WRITE);
        let pixels = read(&gpu, &resolved, SHOW);
        for (name, data, width) in [("model", &model, work[0]), ("resolved", &pixels, size[0])] {
            let center = data[data.len() / 2 + width as usize / 2].to_le_bytes();
            eprintln!("NGX Feature 18 {work:?} {name} center {center:?}");
            assert!(
                center[..3]
                    .iter()
                    .all(|&v| (1..255).contains(&v) && (f32::from(v) / 255.0).is_finite())
            );
            assert!(data.iter().any(|&p| p & 0xff > 100) && data.iter().any(|&p| p & 0xff < 100));
        }
        assert!(pixels.iter().all(|&p| p >> 24 == 193));
        assert!(state.run.is_some());
        if scale == 0.5 {
            state.missing_guides(true, 1);
            assert!(state.run.is_none());
            assert_eq!(state.pressure.required, STABLE);
            assert!(state.retiring.upgrade().is_some());
        }
    }
    choose(false);
    super::super::tests::simulate_dlss(false);
    choose_scale(None);
    state.discard();
    assert!(state.backend.upgrade().is_none());
    assert_eq!(runtime::RELEASED.load(Relaxed) - released, 2);
    eprintln!("Feature 18: both handles released successfully");
    let issues = gpu.complaints();
    assert!(issues.is_empty(), "{issues:?}");
}

fn pq(nits: f64) -> u32 {
    let v = (nits / 10_000.0).powf(0.1593017578125);
    (1023.0 * ((0.8359375 + 18.8515625 * v) / (1.0 + 18.6875 * v)).powf(78.84375)).round() as u32
}

fn linear(v: u8) -> f64 {
    let v = f64::from(v) / 255.0;
    if v < 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(v: f64) -> u8 {
    let e = if v < 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (e * 255.0).round() as u8
}

fn channels(p: u32, bits: u32) -> [u32; 4] {
    let mask = (1 << bits) - 1;
    [
        p & mask,
        (p >> bits) & mask,
        (p >> (2 * bits)) & mask,
        p >> (3 * bits),
    ]
}

#[test]
fn encode_resolve_identity_and_ratios() {
    let _card = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [256, 128];
    let pass = Pass::new(&gpu.device).unwrap();
    for (format, hdr) in [
        (PROXY_FORMAT, false),
        (DXGI_FORMAT_B8G8R8A8_UNORM, false),
        (DXGI_FORMAT_R10G10B10A2_UNORM, false),
        (DXGI_FORMAT_R10G10B10A2_UNORM, true),
    ] {
        let ten = format == DXGI_FORMAT_R10G10B10A2_UNORM;
        let bits = if ten { 10 } else { 8 };
        let source = texture(&gpu.device, size, format, D3D12_RESOURCE_STATE_COMMON).unwrap();
        let original = |x: u32, y: u32| {
            if ten {
                // An HDR highlight, saturated BT.2020 and an alternating pair for downsampling.
                let [r, g, b] = match x / 64 {
                    0 => [pq(60.0); 3],
                    1 => [pq(2500.0); 3],
                    2 => [pq(500.0), pq(10.0), pq(12.0)],
                    _ => [if (x + y) % 2 == 0 { 350 } else { 600 }; 3],
                };
                r | g << 10 | b << 20 | 2 << 30
            } else {
                let v = if x < 192 {
                    128
                } else if (x + y) % 2 == 0 {
                    32
                } else {
                    192
                };
                u32::from_le_bytes([v, v, v, 137])
            }
        };
        upload(&gpu, &source, D3D12_RESOURCE_STATE_COMMON, original);
        for scale in [1.0, 0.75, 0.5, 0.25] {
            let shape = Shape::of(&source, size, format, hdr, scale).unwrap();
            let set = Set::new(&gpu.device, shape, 0).unwrap();
            gpu.run(|list| {
                set.encode(&pass, list, &source, &shape.constants(1.0));
                // SAFETY: same shape and format, both at their rest states.
                unsafe {
                    turn(list, &set.proxy, READ, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    turn(list, &set.model, WRITE, D3D12_RESOURCE_STATE_COPY_DEST);
                    list.CopyResource(&set.model, &set.proxy);
                    turn(list, &set.model, D3D12_RESOURCE_STATE_COPY_DEST, WRITE);
                    turn(list, &set.proxy, D3D12_RESOURCE_STATE_COPY_SOURCE, READ);
                }
                set.resolve(&pass, list, &source, &set.model, shape.constants(1.0));
            });
            let proxy = read(&gpu, &set.proxy, READ);
            let identity = read(&gpu, &set.resolved, SHOW);
            for (i, pixel) in identity.into_iter().enumerate() {
                let want = channels(original(i as u32 % size[0], i as u32 / size[0]), bits);
                let got = channels(pixel, bits);
                assert_eq!(want[3], got[3]);
                assert!(
                    (0..3).all(|c| got[c].abs_diff(want[c]) <= 2),
                    "{scale} {hdr} {i}: {got:?} vs {want:?}"
                );
            }
            if !ten && scale == 0.5 {
                let expected = srgb((linear(32) + linear(192)) / 2.0);
                assert!((proxy[120] as u8).abs_diff(expected) <= 1);
            }
            let given = if hdr {
                [255, 255, 255, 255]
            } else {
                [160, 96, 128, 255]
            };
            upload(&gpu, &set.model, WRITE, |_, _| u32::from_le_bytes(given));
            gpu.run(|list| set.resolve(&pass, list, &source, &set.model, shape.constants(1.0)));
            let changed = read(&gpu, &set.resolved, SHOW);
            let got = channels(changed[32], bits);
            let shown = proxy[0].to_le_bytes();
            if hdr {
                let white = f64::from(shape.constants(1.0).white);
                let peak = 60.0 / white;
                assert!(shown[0].abs_diff(srgb(peak / (1.0 + peak * peak).sqrt())) <= 1);
                let ratio = (peak + 0.05) * 1.05 / (linear(shown[0]) + 0.05) - 0.05;
                let expected = pq(white * ratio.min(peak * 2.0 + 0.02));
                assert!(
                    (0..3).all(|c| got[c].abs_diff(expected) <= 2),
                    "{got:?} vs {expected}"
                );
                let highlight = channels(changed[96], bits)[0];
                assert!((pq(2400.0)..pq(3000.0)).contains(&highlight), "{highlight}");
            } else {
                let max = (1 << bits) - 1;
                for c in 0..3 {
                    let expected = (f64::from(given[c]) * f64::from(max) / 255.0).round() as u32;
                    assert!(got[c].abs_diff(expected) <= 3, "{got:?} vs {expected}");
                }
            }
            if !ten {
                // g_mix is applied in linear light, never directly to sRGB bytes.
                gpu.run(|list| set.resolve(&pass, list, &source, &set.model, shape.constants(0.4)));
                let blended = read(&gpu, &set.resolved, SHOW)[32].to_le_bytes();
                for c in 0..3 {
                    let expected = srgb(0.6 * linear(128) + 0.4 * linear(given[c]));
                    assert!(
                        blended[c].abs_diff(expected) <= 2,
                        "channel {c} at scale {scale}"
                    );
                }
                assert_eq!(blended[3], 137);
            }
            eprintln!(
                "DXIL {format:?} HDR={hdr} scale={scale} identity, alpha and transfer passed"
            );
        }
    }
    let issues = gpu.complaints();
    assert!(issues.is_empty(), "{issues:?}");
}

/// Exercise the exact resource transitions without a model, runtime, or game.
/// A failed evaluation must return both intermediates to UAV state for reuse.
#[test]
fn chained_surfaces_restore_after_success_and_failure() {
    let _card = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [64, 64];
    let shape = Shape {
        size,
        work: size,
        format: PROXY_FORMAT,
        hdr: false,
    };
    let mut set = Set::new(&gpu.device, shape, 0).unwrap();
    set.ping = Some(texture(&gpu.device, size, PROXY_FORMAT, WRITE).unwrap());
    let expected = |x: u32, y: u32| 0xff00_0000 | x | (y << 8);
    upload(&gpu, &set.proxy, READ, expected);
    let ping = set.ping.as_ref().unwrap();
    for count in 1..=3 {
        for fail in (0..count).map(Some).chain([None]) {
            let mut result = None;
            gpu.run(|list| {
                result = Some(set.chain(list, count, |i, src, dst| {
                    assert_eq!(src, [&set.proxy, &set.model, ping][i]);
                    assert_eq!(dst, [&set.model, ping, &set.model][i]);
                    if fail == Some(i) {
                        return 0xbad0_0001;
                    }
                    // SAFETY: equal single-subresource textures with compatible formats.
                    unsafe {
                        turn(list, src, READ, D3D12_RESOURCE_STATE_COPY_SOURCE);
                        turn(list, dst, WRITE, D3D12_RESOURCE_STATE_COPY_DEST);
                        list.CopyResource(dst, src);
                        turn(list, dst, D3D12_RESOURCE_STATE_COPY_DEST, WRITE);
                        turn(list, src, D3D12_RESOURCE_STATE_COPY_SOURCE, READ);
                    }
                    1
                }));
            });
            if let Some(i) = fail {
                assert_eq!(result.unwrap(), Err((i, 0xbad0_0001)));
            } else {
                let final_texture = result.unwrap().unwrap();
                assert_eq!(final_texture, if count == 2 { ping } else { &set.model });
                assert_eq!(read(&gpu, final_texture, WRITE)[65], expected(1, 1));
            }
            assert_eq!(read(&gpu, &set.proxy, READ)[65], expected(1, 1));
        }
    }
    let issues = gpu.complaints();
    assert!(issues.is_empty(), "{issues:?}");
}

#[test]
fn normal_controls_reach_the_model_and_live_values_reset_independently() {
    let controls = Controls::new();
    let defaults = controls.read();
    assert_eq!(
        defaults,
        Tuning {
            model: Model {
                passes: 1,
                preset: 0,
                detail: 1.0
            },
            style: 1,
            strength: 1.0,
            tone: 0.0,
            skin: -1.0,
            mask: true,
        }
    );
    let pairs = [
        ("neural_rendering_style", 0.0),
        ("neural_rendering_strength", 0.6),
        ("neural_rendering_local_tone", 0.75),
        ("neural_rendering_skin_detail", 0.0),
        ("neural_rendering_auto_mask", 0.0),
        ("neural_rendering_detail", 0.25),
        ("neural_rendering_preset", 2.0),
        ("neural_rendering_passes", 3.0),
    ];
    for &(key, value) in &pairs[..5] {
        controls.set(key, Some(value));
        assert_eq!(
            controls.read().model,
            defaults.model,
            "{key} must not rebuild the temporal history"
        );
    }
    for &(key, value) in &pairs[5..] {
        let before = controls.read().model;
        controls.set(key, Some(value));
        assert_ne!(
            controls.read().model,
            before,
            "{key} must rebuild the temporal history"
        );
    }
    assert_eq!(
        controls.read(),
        Tuning {
            model: Model {
                passes: 3,
                preset: 2,
                detail: 0.25
            },
            style: 0,
            strength: 0.6,
            tone: 0.75,
            skin: 0.0,
            mask: false,
        }
    );
    controls.set("neural_rendering_skin_detail", None);
    assert_eq!(
        (controls.read().skin, controls.read().model.detail),
        (-1.0, 0.25)
    );
    for (key, _) in pairs {
        controls.set(key, None);
        let def = larp_game::normal::SETTINGS
            .iter()
            .find(|d| d.key == key)
            .unwrap();
        for choice in def.choices {
            controls.set(key, Some(choice.value));
            let t = controls.read();
            let applied = match key {
                "neural_rendering_passes" => t.model.passes as f32,
                "neural_rendering_preset" => t.model.preset as f32,
                "neural_rendering_detail" => t.model.detail,
                "neural_rendering_style" => t.style as f32,
                "neural_rendering_strength" => t.strength,
                "neural_rendering_local_tone" => t.tone,
                "neural_rendering_skin_detail" => t.skin,
                "neural_rendering_auto_mask" => u32::from(t.mask) as f32,
                _ => unreachable!(),
            };
            assert_eq!(applied, choice.value as f32, "{key} = {}", choice.text);
        }
        controls.set(key, Some(f64::NAN));
    }
    assert_eq!(controls.read(), defaults);
}

#[test]
fn quarter_scale_uses_both_dimensions_and_ties_favour_detail() {
    for (value, expected) in [
        (0.25, 0.25),
        (0.375, 0.5),
        (0.625, 0.75),
        (0.875, 1.0),
        (f64::NAN, 1.0),
    ] {
        assert_eq!(selected_scale(Some(value)), expected);
    }
    assert_eq!(selected_scale(None), 1.0);
    assert_eq!(
        work_size([1920, 1080], selected_scale(Some(0.25))),
        [480, 270]
    );
    assert_eq!(work_size([256, 128], 0.25), [64, 64]);
}

#[test]
fn extra_histories_require_more_than_eight_gib_and_headroom_for_every_flight() {
    let size = [1920, 1080];
    let want = |card, free| affordable(card, Some([0, free]), size, size, 3);
    assert_eq!(want(8 << 30, 6 << 30), 1);
    assert_eq!(want(12 << 30, 1280 << 20), 1);
    assert_eq!(want(12 << 30, 1800 << 20), 2);
    assert_eq!(want(12 << 30, 2300 << 20), 3);
    assert_eq!(affordable(12 << 30, None, size, size, 2), 1);
    assert_eq!(
        affordable(12 << 30, Some([7 << 30, 6 << 30]), size, size, 3),
        1
    );
    assert_eq!(affordable(12 << 30, Some([0, 6 << 30]), size, size, 1), 1);
    assert_eq!(
        affordable(12 << 30, Some([0, 1800 << 20]), size, [480, 270], 3),
        3
    );
}

#[test]
fn recovery_needs_consecutive_ready_frames_and_backs_off_on_relapse() {
    let mut p = Pressure::default();
    assert!(p.observe(0, false, false));
    assert!(!p.observe(1, true, false));
    assert_eq!(p.required, 300);
    for frame in 2..301 {
        assert!(!p.observe(frame, false, true));
    }
    assert!(!p.observe(301, false, false));
    assert_eq!(p.good, 0);
    let mut at = 301;
    for expected in [300, 600, 1200, 2400, 4800, 9600, 9600] {
        if at > 301 {
            at += 599;
            assert!(!p.observe(at, true, false));
        }
        assert_eq!(p.required, expected);
        for i in 1..=expected {
            at += 1;
            assert_eq!(p.observe(at, false, true), i == expected);
        }
    }
    assert!(!p.observe(at + 600, true, false));
    assert_eq!(p.required, 300);
}

#[test]
fn pass_cap_survives_teardown_until_the_user_changes_the_request() {
    let mut state = State::default();
    state.pressure.limit = Some((3, 1));
    state.discard();
    assert_eq!(state.pressure.allowed(3), 1);
    assert_eq!(state.pressure.allowed(2), 2);
    assert_eq!(state.pressure.allowed(3), 3);
}

#[test]
fn resume_needs_space_for_the_model_and_all_native_flights() {
    let shape = Shape {
        size: [1920, 1080],
        work: [960, 540],
        format: PROXY_FORMAT,
        hdr: false,
    };
    let surfaces = (1920 * 1080 + 2 * 960 * 540) * 4 * SETS as u64;
    let model = feature_bytes(shape.work);
    assert!(model > surfaces);
    for resuming in [false, true] {
        let required = if resuming { model } else { surfaces };
        assert!(!shape.fits(None, resuming));
        assert!(!shape.fits(Some([100, 99]), resuming));
        assert!(!shape.fits(Some([100, 99 + required]), resuming));
        assert!(shape.fits(Some([100, 100 + required]), resuming));
    }
}

#[test]
fn repeated_model_edits_wait_for_the_last_choice_and_cancel_on_reversal() {
    let model = Controls::new().read().model;
    let original = Selection { scale: 1.0, model };
    let half = Selection { scale: 0.5, model };
    let changed = Selection {
        model: Model { passes: 3, ..model },
        ..half
    };
    let mut delay = SelectionDelay::default();
    let start = Instant::now();
    let mut select = |value, ms| delay.update(value, start + Duration::from_millis(ms));
    assert_eq!(select(original, 0), original);
    assert_eq!(select(half, 1), original);
    assert_eq!(select(original, 235), original);
    assert_eq!(select(half, 401), original);
    assert_eq!(select(changed, 600), original);
    assert_eq!(select(changed, 849), original);
    assert_eq!(select(changed, 850), changed);
}

#[test]
fn status_reports_the_evaluated_settings_during_rebuilds_and_pass_reductions() {
    let mut tuning = Controls::new().read();
    tuning.model.passes = 3;
    let report = Report::Applied {
        scale: 0.25,
        tuning,
        passes: 1,
    };
    assert!(report.applied());
    assert!(!Report::Paused(600).applied());
    assert!(!Report::Waiting.applied());
    assert_eq!(
        report.line(0.25, tuning),
        "Active: 25% resolution, 1x (3x set), natural, auto, 100% strength."
    );
    assert!(report.line(0.5, tuning).starts_with("Updating: 25%"));
    tuning.model.preset = 2;
    assert!(report.line(0.25, tuning).starts_with("Updating: 25%"));
    assert!(
        Report::Paused(600)
            .line(0.5, tuning)
            .contains("600 stable frames")
    );
    assert!(
        Report::Waiting
            .line(0.5, tuning)
            .contains("depth and motion")
    );
}

#[test]
fn model_status_distinguishes_missing_guides_and_unavailable_support() {
    let model = Some(Ok(false));
    assert!(inactive_reason(model, false).unwrap().contains("upscaling"));
    assert!(inactive_reason(None, false).unwrap().contains("upscaling"));
    assert_eq!(inactive_reason(model, true), None);
    assert!(inactive_reason(None, true).unwrap().contains("model"));
    assert!(inactive_reason(Some(Ok(true)), true).unwrap().contains("frame generation"));
    assert_eq!(inactive_reason(Some(Err("model failure")), true), Some("model failure"));
}

#[test]
fn warp_only_capture_is_not_an_active_upscaler() {
    use super::super::{ASKED, AUTO, DLSS, FSR, NATIVE_CAPTURE, TAKEN, XESS};
    let _card = crate::d3d::tests::one_at_a_time();
    let asked = ASKED.swap(AUTO, Relaxed);
    let taken = TAKEN.swap(NATIVE_CAPTURE, Relaxed);
    let warp_only = upscaling();
    let supported = [DLSS, FSR, XESS].map(|provider| {
        TAKEN.store(u64::from(provider) << 32 | u64::from(1f32.to_bits()), Relaxed);
        upscaling()
    });
    ASKED.store(0, Relaxed);
    let off = upscaling();
    TAKEN.store(taken, Relaxed);
    ASKED.store(asked, Relaxed);
    assert!(!warp_only && !off);
    assert_eq!(supported, [true; 3]);
}
