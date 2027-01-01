// SPDX-License-Identifier: GPL-3.0-or-later
// Flint, 2027-01-01. AMD Ray Regeneration for Native, after crates/larp-gpu/src/rr/fsr.rs.
use super::*;

/// The filter's constants as the other engine logged them in the game.
fn logged() -> ([u32; Camera::LENS], [u32; Camera::VIEW]) {
    let mut lens = [0; Camera::LENS];
    for (i, word) in [
        (0, 0x3eda_740d), (1, 0x3e75_c28e), (6, 0x3f43_bc2b), (9, 0xbf23_da7a), (12, 0xbd9b_1a0b), (13, 0x3e19_999a), (14, 0x461c_4000),
        (17, 0x4520_0000), (18, 0x44b4_0000),
    ] {
        lens[i] = word;
    }
    let mut view = [0; Camera::VIEW];
    for (i, word) in [
        (0, 0xbf24_5349), (1, 0x3d6d_dcaf), (2, 0xbf43_bc2b), (4, 0xbf44_4c7d), (5, 0xbd47_1e20), (6, 0x3f23_da7a), (8, 0x3445_ab0e),
        (9, 0x3f7f_43c9), (10, 0x3d9b_1a0b), (15, 0x3f80_0000), (16, 0x4016_0001), (21, 0x4085_5556), (47, 0x3f80_0000), (48, 0x4514_d261),
        (49, 0x45ab_ad50), (50, 0xc10d_3f7d),
    ] {
        view[i] = word;
    }
    for (i, j) in (0..3).flat_map(|i| (0..3).map(move |j| (i, j))) {
        view[32 + 4 * i + j] = view[4 * j + i];
    }
    (lens, view)
}

#[test]
fn a_logged_camera_gives_matrices_that_fit_it() {
    let (lens, view) = logged();
    let c = Camera::of(2235, &lens, &view).expect("a camera");
    assert_eq!(c.full, [2560, 1440]);
    assert!((c.near - 0.15).abs() < 1e-5 && (c.far - 10000.0).abs() < 1e-2);
    let [v, p] = c.matrices();
    let seen = |at: [f32; 3]| -> [f32; 3] { std::array::from_fn(|n| at[0] * v[0][n] + at[1] * v[1][n] + at[2] * v[2][n] + v[3][n]) };
    let ahead: [f32; 3] = std::array::from_fn(|i| c.position[i] + c.forward[i]);
    for (at, want) in [(c.position, [0.0; 3]), (ahead, [0.0, 0.0, 1.0])] {
        assert!(seen(at).iter().zip(want).all(|(a, b)| (a - b).abs() < 2e-3), "{:?}", seen(at));
    }
    for (z, want) in [(c.near, 1.0), (c.far, 0.0)] {
        assert!(((z * p[2][2] + p[3][2]) / (z * p[2][3]) - want).abs() < 1e-4);
    }
    assert!(c.jitter([1280, 720]).iter().all(|j| j.abs() < 1e-3));
}

#[test]
fn constants_that_are_no_camera_are_refused() {
    let (lens, view) = logged();
    let with = |words: &[u32], at: usize, v: f32| {
        let mut w = words.to_vec();
        w[at] = v.to_bits();
        w
    };
    let lens_of = |w: Vec<u32>| Camera::of(1, &w.try_into().unwrap(), &view).is_err();
    let view_of = |w: Vec<u32>| Camera::of(1, &lens, &w.try_into().unwrap()).is_err();
    assert!(lens_of(with(&lens, 0, 0.0)) && lens_of(with(&lens, 14, 0.1)) && lens_of(with(&lens, 17, f32::NAN)) && lens_of(with(&lens, 18, 720.5)));
    assert!(view_of(with(&view, 0, 3.0)) && view_of(with(&view, 33, 0.9)) && view_of(with(&view, 15, 0.0)) && view_of(with(&view, 49, f32::INFINITY)));
    assert!(part_of([2560, 1440], [1280, 720]) && part_of([1920, 1080], [1920, 1080]));
    assert!(!part_of([2560, 1440], [1000, 720]) && !part_of([1280, 720], [2560, 1440]) && !part_of([1280, 720], [0, 720]));
}

#[test]
fn history_ends_at_cuts_and_gaps() {
    let (lens, view) = logged();
    let base = Camera::of(100, &lens, &view).unwrap();
    let moved = |by: f32| std::array::from_fn(|i| base.position[i] + if i == 0 { by } else { 0.0 });
    assert!(Camera { frame: 101, position: moved(0.5), ..base }.follows(&base));
    assert!(Camera { frame: 102, ..base }.follows(&base));
    for cut in [
        Camera { frame: 103, ..base },
        Camera { frame: 99, ..base },
        Camera { frame: 101, position: moved(6.0), ..base },
        Camera { frame: 101, forward: base.forward.map(|n| -n), ..base },
        Camera { frame: 101, scale: [0.5, 0.24], ..base },
    ] {
        assert!(!cut.follows(&base), "{cut:?}");
    }
}

#[test]
fn a_frame_is_denoised_once_whatever_the_count_of_frames_does() {
    let [std, other] = FILTERS;
    let mut passes = Vec::new();
    let mut claim = |count, texture, filter, camera: u32| first_of_frame(&mut passes, count, texture, filter, &[camera]);
    assert!(claim(500, 0xA, std, 1));
    assert!(!claim(500, 0xA, other, 1), "the frame's second filter");
    assert!(claim(500, 0xA, std, 2), "the next frame, recorded ahead");
    assert!(!claim(501, 0xA, other, 2), "the same frame, counted on meanwhile");
    assert!(claim(502, 0xA, std, 2), "a still camera without jitter");
    assert!(!claim(502, 0xA, other, 2));
    assert!(claim(502, 0xB, std, 2), "another texture");
    assert!(claim(503, 0xA, other, 2), "a still camera with one filter a frame");
}

#[test]
fn the_panel_says_what_is_missing_and_what_runs() {
    assert_eq!(missing_of(true, true), None);
    assert!(missing_of(true, false).unwrap().contains("launcher") && missing_of(false, true).unwrap().contains("RX 9000"));
    assert_eq!(missing_of(false, false), missing_of(false, true));
    assert!(status_of(true, true, "old").starts_with("Active"));
    assert!(status_of(false, true, "no depth").contains("no depth"));
    assert!(status_of(false, false, "old").contains("Waiting"));
    assert!([(0x1002, 0x7550), (0x1002, 0x7551), (0x1002, 0x7590)].iter().all(|&(v, d)| crate::render::card::rdna4(v, d)));
    assert!(!crate::render::card::rdna4(0x1002, 0x744c) && !crate::render::card::rdna4(0x10de, 0x7550));
}

#[test]
fn what_failed_for_another_size_does_not_count() {
    let mut run = Run::default();
    let ends = |run: &Run| while run.making.as_ref().is_some_and(|(_, t)| !t.is_finished()) { std::thread::yield_now() };
    assert!(run.context([8, 8], || Err("too large".into())).unwrap().is_none());
    ends(&run);
    assert!(run.context([4, 4], || Err("no".into())).unwrap().is_none(), "the other size begins");
    ends(&run);
    assert_eq!(run.context([4, 4], || unreachable!()).err().as_deref(), Some("no"));
    assert!(run.context([4, 4], || panic!("on purpose")).unwrap().is_none());
    ends(&run);
    assert!(run.context([4, 4], || unreachable!()).err().unwrap().contains("broke off"));
}

/// `LARP_FSR_PATH`: the folder with AMD's four libraries.
#[test]
#[ignore = "needs a Radeon RX 9000 and AMD's libraries"]
fn amd_takes_the_noise_out_of_reflections() {
    use crate::render::files::Files;
    use crate::render::space::Space;
    use crate::render::{recorder::tests::sheet::fill_texture, resources::tests as api, textures::Textures};
    use crate::render::{testgpu::{self, Gpu}};
    let _card_test = crate::d3d::tests::one_at_a_time();
    let gpu = Gpu::get().expect("a card");
    let device = &gpu.device;
    fsr::prepare(device).expect("AMD's libraries");
    assert!(!fsr::api().expect("the loader").versions(device, CREATE_DENOISER).is_empty(), "no denoiser");
    let space = Arc::new(Space::new(device).expect("space"));
    let textures = Arc::new(Textures::new(device).expect("textures"));
    let tables = Arc::new(space.near(crate::render::views::WORDS + 16 * (64 << 10)).expect("tables"));
    let views = Views::new(device, space, textures.clone(), tables, Files::new(device).expect("files")).expect("views");

    let (size, full) = ([640u32, 360u32], [1280u32, 720u32]);
    let (target, unordered) = (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET.0 as u32, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 as u32);
    let make = |[w, h]: [u32; 2], format: u32, flags: u32| {
        let shape = [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0];
        let id = api::plain(shape, 0);
        Surface::checked(id, textures.of(id, &shape).expect("a texture"), None, false).expect("a view")
    };
    let plain = |s: &Surface| (s.tex.clone(), s.view);
    let [radiance, hits, depth, rays] = [(26, target | unordered), (34, target), (41, target), (42, target)].map(|(f, flags)| make(size, f, flags));
    let [motion, normals, specular] = [34, 28, 28].map(|f| make(full, f, target));
    gpu.run(|list| {
        // (Gloss first, then the normal: one that looks at the eye, at a rough wall ten metres ahead.)
        for (s, value) in [(&hits, [5.0; 4]), (&depth, [10.0; 4]), (&rays, [0.0; 4]), (&motion, [0.0; 4]), (&normals, [0.3, 0.5, 0.5, 0.5]), (&specular, [0.5; 4])] {
            fill_texture(device, list, &s.tex, value);
        }
    });
    let (mut lens, mut view) = ([0f32; Camera::LENS], [0f32; Camera::VIEW]);
    for (i, v) in [(0, 1.0), (1, 0.5625), (12, -1.0), (13, 0.15), (14, 10000.0), (17, full[0] as f32), (18, full[1] as f32)] {
        lens[i] = v;
    }
    for i in [0, 5, 10, 15, 32, 37, 42, 47] {
        view[i] = 1.0;
    }

    // Half of the texels are black, half of them 2: in the middle 1.
    let pitch = (size[0] * 4).next_multiple_of(256);
    let bytes = u64::from(pitch * size[1]);
    let mut seed = 1u32;
    let mut noise = || -> Vec<u8> {
        (0..bytes / 4).flat_map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (if seed >> 31 == 0 { 0u32 } else { 0x400 | 0x400 << 11 | 0x200 << 22 }).to_le_bytes()
        }).collect()
    };
    let up = testgpu::committed(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_NONE);
    let down = testgpu::committed(device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_NONE);
    let copy = |buffer: &ID3D12Resource, back: bool| {
        // SAFETY: a texture and a buffer with room for it, both there until the list has run.
        unsafe {
            let texture = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&radiance.tex.resource),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                ..Default::default()
            };
            let rows = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(buffer),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT_R11G11B10_FLOAT, Width: size[0], Height: size[1], Depth: 1, RowPitch: pitch },
                    },
                },
            };
            let (from, to) = if back { (texture, rows) } else { (rows, texture) };
            gpu.run(|list| list.CopyTextureRegion(&to, 0, 0, 0, &from, None));
        }
    };
    // Mean and variance of red in the middle of the picture.
    let spread = |bytes: &[u8]| {
        let red = |x: u32, y: u32| {
            let at = (y * pitch + x * 4) as usize;
            let word = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) & 0x7ff;
            let (e, m) = (word >> 6, (word & 63) as f32 / 64.0);
            if e == 0 { m / 16384.0 } else { (1.0 + m) * 2f32.powi(e as i32 - 15) }
        };
        let all: Vec<f32> = (40..320).flat_map(|y| (40..600).map(move |x| (x, y))).map(|(x, y)| red(x, y)).collect();
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        (mean, all.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / all.len() as f32)
    };

    // It is made beside the game: until then no frame waits for it, and the picture stays as it was.
    let state = State::default();
    let (began, mut longest, mut ready) = (Instant::now(), Duration::ZERO, false);
    while !ready {
        assert!(began.elapsed() < Duration::from_secs(60), "the denoiser does not get ready");
        let camera = Camera::of(0, &lens.map(f32::to_bits), &view.map(f32::to_bits)).expect("a camera");
        let of = Inputs {
            camera, radiance: radiance.clone(), hits: hits.clone(), depth: depth.clone(), motion: motion.clone(), rays: rays.clone(),
            normals: plain(&normals), specular: plain(&specular),
        };
        let first = Views::ring_slot(views.blocks.take(), 0);
        let mut held = None;
        gpu.run(|list| {
            // SAFETY: as below.
            unsafe { list.SetDescriptorHeaps(&views.heaps()) };
            let asked = Instant::now();
            match state.record(device, &views, list, first, &of) {
                Ok(kept) => (held, ready) = (Some(kept), true),
                Err(why) => assert!(why.contains("being prepared"), "{why}"),
            }
            longest = longest.max(asked.elapsed());
        });
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("ready after {:?}, the longest wait of a frame {longest:?}", began.elapsed());
    assert!(longest < Duration::from_millis(50), "a frame waited {longest:?}");
    let (mut before, mut after) = ((0.0, 0.0), (0.0, 0.0));
    let mut kept = Vec::new();
    for frame in 1..=24u64 {
        let texels = noise();
        gpu.write_buffer(&up, 0, &texels);
        copy(&up, false);
        let camera = Camera::of(frame, &lens.map(f32::to_bits), &view.map(f32::to_bits)).expect("a camera");
        let of = Inputs {
            camera, radiance: radiance.clone(), hits: hits.clone(), depth: depth.clone(), motion: motion.clone(), rays: rays.clone(),
            normals: plain(&normals), specular: plain(&specular),
        };
        let first = Views::ring_slot(views.blocks.take(), 0);
        gpu.run(|list| {
            // SAFETY: the renderer's heaps, there until the list has run.
            unsafe { list.SetDescriptorHeaps(&views.heaps()) };
            kept.push(state.record(device, &views, list, first, &of).expect("recorded"));
        });
        if frame == 24 {
            copy(&down, true);
            (before, after) = (spread(&texels), spread(&gpu.read_buffer(&down, 0, bytes)));
        }
    }
    println!("mean and variance before {before:?}, after {after:?}");
    for said in gpu.complaints() {
        println!("D3D12: {said}");
    }
    assert!(OFF.get().is_none(), "{:?}", OFF.get());
    assert!((after.0 - before.0).abs() < 0.15, "the light changed: {before:?} {after:?}");
    assert!(after.1 < before.1 * 0.25, "the noise stayed: {before:?} {after:?}");
}
