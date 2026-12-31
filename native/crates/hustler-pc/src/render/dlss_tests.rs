// VODKA Continued, 2026-12-28. Share skuzadev's DLSS mode, adapter and exposure choices (a7faaf53, 90aeb8ff, 01a10509).
// VODKA Continued, 2026-12-28. Verify Sinkleberg's Native sharpening (#454) with FSR and XeSS.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// VODKA Continued, 2026-12-26. Isolate tests sharing the renderer device and counters.
//! DLSS on the card, through the recorder: a picture of one colour comes out as that colour, at the output's size.
use super::sheet::fill;
use super::*;
use crate::render::{dlss, rr, sharpen};
use crate::render::textures::Tex;

#[path = "raw_tests.rs"]
mod raw_tests;

/// The middle texel of a texture of four halves, which is at home.
fn middle(d: &Desk, tex: &ID3D12Resource, [width, height]: [u32; 2]) -> [f32; 4] {
    let row = (width * 8).next_multiple_of(256);
    let bytes = u64::from(row) * u64::from(height);
    let to = crate::render::testgpu::committed(&d.gpu.device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_NONE);
    let mut from = D3D12_TEXTURE_COPY_LOCATION { pResource: unsafe { std::mem::transmute_copy(tex) }, ..Default::default() };
    from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    let mut into = D3D12_TEXTURE_COPY_LOCATION { pResource: unsafe { std::mem::transmute_copy(&to) }, ..Default::default() };
    into.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    into.Anonymous.PlacedFootprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
        Offset: 0,
        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(10), Width: width, Height: height, Depth: 1, RowPitch: row },
    };
    // SAFETY: a copy of a whole texture into a buffer that has the room.
    d.gpu.run(|list| unsafe { list.CopyTextureRegion(&into, 0, 0, 0, &from, None) });
    let at = u64::from(row) * u64::from(height / 2) + u64::from(width / 2) * 8;
    let half = |b: &[u8]| {
        let h = u16::from_le_bytes([b[0], b[1]]);
        let (e, m) = (i32::from(h >> 10 & 31), f32::from(h & 1023));
        if e == 31 { return f32::NAN; }
        let v = if e == 0 { m / 1024.0 * 2f32.powi(-14) } else { (1.0 + m / 1024.0) * 2f32.powi(e - 15) };
        if h >> 15 == 1 { -v } else { v }
    };
    let got = d.gpu.read_buffer(&to, at, 8);
    std::array::from_fn(|i| half(&got[2 * i..]))
}

#[test]
#[ignore = "wants NVIDIA's model (LARP_DLSS_PATH)"]
fn a_plain_picture_comes_out_plain_and_larger() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(mut d) = Desk::new("dlss", &[], &[]) else { panic!("no card") };
    println!("{}", dlss::ready(&d.gpu.device).expect("DLSS"));
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let dlaa = dlss::native_available().then_some(([1664, 936], [1664, 936], 5));
    for (index, (render, output, quality)) in [
        ([1280, 720], [1920, 1080], 2),
        ([2560, 1440], [3840, 2160], 2),
        ([1120, 624], [1920, 1080], 1),
        ([960, 544], [1920, 1080], 0),
        ([640, 368], [1920, 1080], 3),
        ([1280, 720], [3840, 2160], 3),
        ([1472, 832], [1920, 1080], 2),
    ].into_iter().chain(dlaa).enumerate() {
        dlss::tests::simulate_dlss(true);
        let base = 0xa000 + index * 0x100;
        let want = [0.5, 0.25, 0.125, 1.0];
        let these = [
            (shape(render, 10, TARGET), want),
            (shape(render, 40, DEPTH), [0.25, 0.0, 0.0, 0.0]),
            (shape(render, 34, TARGET), [0.0; 4]),
            (shape(output, 10, UNORDERED | TARGET), [0.0; 4]),
            (shape([1, 1], 41, TARGET), [1.0; 4]),
        ];
        let textures: Vec<Arc<Tex>> = these.iter().enumerate().map(|(i, (s, _))| d.r.textures.of(base + 0x10 * i, s).expect("a texture")).collect();
        // The engine can allocate the full output for a Quality dispatch.
        let context = dlss::tests::begins(output);
        // SAFETY: the context's thread.
        unsafe {
            let mut rec = std::mem::replace(&mut d.rec, Recorder::new(d.r.clone(), d.ctx, false, Arc::default()).unwrap());
            assert!(rec.aside(&textures, |list| textures.iter().zip(&these).for_each(|(t, (_, value))| fill(&d, list, t, *value))));
            for frame in 0..8 {
                sharpen::ask(if frame == 0 { 0.0 } else { 0.5 });
                sharpen::ask_mode(frame % 3);
                let mut result = Err("nothing was recorded".to_owned());
                // Lose one exposure sample, then bring the texture back.
                let manual = render == [1280, 720] && quality == 2;
                let exposure = if manual && frame != 2 { base + 0x40 } else { 0 };
                rec.upscale([base, base + 0x10, base + 0x20, exposure, 0, 0, base + 0x30], None, |list, given| {
                    assert_eq!(given.exposure.is_some(), exposure != 0);
                    given.prepare(output, true);
                    result = dlss::tests::picture(context, list, given, [render, output], false);
                    assert_eq!(given.sharpen.is_some(), frame != 0);
                })
                .unwrap();
                result.unwrap();
                dlss::tests::check_sr_mode(context, quality, render, frame, manual);
                // Read one settled picture per filter through the normal output.
                if frame >= 5 {
                    let got = middle(&d, &textures[3].resource, output);
                    println!("{render:?} to {output:?}, {:?}: {got:?}, of {want:?}", sharpen::mode());
                    assert!(got.iter().zip(&want).take(3).all(|(g, w)| (g - w).abs() < 0.03), "{got:?}");
                }
            }
            rec.end();
            d.rec = rec;
        }
        dlss::tests::finish(context);
    }
    dlss::tests::simulate_dlss(false);
    sharpen::ask(0.0);
    sharpen::ask_mode(0);
    sharpen::trim_disabled();
    d.quiet();
}

#[test]
fn fsr_gpu_readback() { vendor_readback(&[true]); }

#[test]
fn xess_gpu_readback() { vendor_readback(&[false]); }

#[test]
fn switching_gpu_readback() { vendor_readback(&[true, false, true]); }

fn vendor_readback(sequence: &[bool]) {
    use crate::render::{fsr, xess};
    let name = match sequence { [true] => "fsr", [false] => "xess", _ => "switching" };
    if (sequence.contains(&true) && !fsr::installed()) || (sequence.contains(&false) && !xess::installed()) {
        println!("{name} skipped, runtime absent");
        return;
    }
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(mut d) = Desk::new(name, &[], &[]) else { panic!("no D3D12 test device") };
    if std::env::var("HUSTLER_D3D_DEBUG").as_deref() == Ok("1") {
        d.gpu.device.cast::<ID3D12InfoQueue>().expect("D3D12 debug layer required");
    }
    // SAFETY: use the adapter of the actual test device, even on multi-GPU machines.
    unsafe {
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory4, IDXGIAdapter1};
        let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
        let adapter: IDXGIAdapter1 = factory.EnumAdapterByLuid(d.gpu.device.GetAdapterLuid()).unwrap();
        let desc = adapter.GetDesc1().unwrap();
        println!("{name} on {}", String::from_utf16_lossy(&desc.Description).trim_end_matches('\0'));
    }
    let (render, output) = ([1280, 720], [1920, 1080]);
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let base = 0xb000;
    let want = [0.5, 0.25, 0.125, 1.0];
    let these = [
        (shape(render, 10, TARGET), want),
        (shape(render, 40, DEPTH), [0.25, 0.0, 0.0, 0.0]),
        (shape(render, 34, TARGET), [0.0; 4]),
        (shape(output, 10, UNORDERED | TARGET), [0.0; 4]),
        (shape(render, 61, TARGET), [0.0; 4]),
        (shape(render, 61, TARGET), [0.0; 4]),
    ];
    let textures: Vec<Arc<Tex>> = these.iter().enumerate().map(|(i, (s, _))| d.r.textures.of(base + 0x10 * i, s).unwrap()).collect();
    let mut rec = std::mem::replace(&mut d.rec, Recorder::new(d.r.clone(), d.ctx, false, Arc::default()).unwrap());
    // SAFETY: owned recorder on its context thread. AtOnce waits for each list.
    unsafe {
        assert!(rec.aside(&textures, |list| textures.iter().zip(&these).for_each(|(t, (_, value))| fill(&d, list, t, *value))));
    }
    d.quiet();
    // These preferences are global. The device guard also serializes the
    // other settings tests that write them. Restore even on a failed readback.
    struct Restore(f32, sharpen::Mode);
    impl Drop for Restore {
        fn drop(&mut self) {
            sharpen::ask(f64::from(self.0));
            sharpen::ask_mode(self.1 as u32);
            sharpen::trim_disabled();
        }
    }
    let _restore = Restore(sharpen::strength(), sharpen::mode());
    let mut vendor = dlss::tests::Vendor::new(&d.gpu.device, render, output);
    let missing = d.m.take(0x100);
    for (turn, &amd) in sequence.iter().enumerate() {
        let name = if amd { "FSR" } else { "XeSS" };
        // Clear the previous result so a missed dispatch cannot pass on an old pixel.
        unsafe {
            assert!(rec.aside(&textures[3..4], |list| fill(&d, list, &textures[3], [0.0; 4])));
        }
        d.quiet();
        vendor.switch(amd, turn as u64);
        // Settle without a filter, switch each one on in turn, then
        // switch back off without rebuilding the upscaling context.
        for i in 0..8 {
            let mode = match i {
                4 => Some(sharpen::Mode::Rcas),
                5 => Some(sharpen::Mode::Cas),
                6 => Some(sharpen::Mode::Nis),
                _ => None,
            };
            // A missed vendor write must fail even when the filter reuses
            // its scratch texture. Give every filter distinct input pixels.
            let expected = match mode {
                Some(sharpen::Mode::Rcas) => [0.125, 0.5, 0.25, 1.0],
                Some(sharpen::Mode::Cas) => [0.25, 0.125, 0.5, 1.0],
                Some(sharpen::Mode::Nis) => [0.5, 0.125, 0.25, 1.0],
                None => want,
            };
            if i >= 4 {
                // SAFETY: the preceding readback waited for these textures.
                unsafe {
                    assert!(rec.aside(&textures[..4], |list| {
                        fill(&d, list, &textures[0], expected);
                        fill(&d, list, &textures[3], [0.0; 4]);
                    }));
                }
                d.quiet();
            }
            sharpen::ask_mode(mode.unwrap_or(sharpen::Mode::Rcas) as u32);
            sharpen::ask(if mode.is_some() { 0.5 } else { 0.0 });
            sharpen::trim_disabled();
            // A nonresident optional texture is treated as absent.
            let masks = if amd && i >= 2 { [base + 0x40, base + 0x50] } else { [0; 2] };
            let exposure = if i == 1 { missing } else { 0 };
            let mut result = Err("nothing was recorded".to_owned());
            // SAFETY: recorder and textures remain live through execution.
            unsafe {
                rec.upscale([base, base + 0x10, base + 0x20, exposure, masks[0], masks[1], base + 0x30], None, |list, given| {
                    // Vendor::new uses FFX_HDR. Follow the production
                    // dispatch through the scratch target and Recorder.
                    given.prepare(output, true);
                    assert_eq!(given.sharpen.is_some(), mode.is_some(), "{name} {mode:?}");
                    if let Some(expected) = mode {
                        assert_eq!(sharpen::mode(), expected);
                        assert_ne!(given.target(), given.output);
                    } else {
                        assert_eq!(given.target(), given.output);
                    }
                    result = vendor.picture(list, given, i);
                }).unwrap();
            }
            result.unwrap();
            if i >= 3 {
                let got = middle(&d, &textures[3].resource, output);
                println!("{name} {render:?} to {output:?} filter {mode:?}: {got:?}");
                assert!(got.iter().zip(&expected).take(3).all(|(g, w)| (g - w).abs() < 0.05),
                    "{name} {mode:?}: {got:?}, expected {expected:?}");
            }
        }
        let complaints = d.gpu.complaints();
        assert!(complaints.is_empty(), "{}", complaints.join(" | "));
    }
    drop(vendor);
    let complaints = d.gpu.complaints();
    let debug = if d.gpu.device.cast::<ID3D12InfoQueue>().is_ok() { "active" } else { "unavailable" };
    println!("{name} debug queue {debug}, {} complaints", complaints.len());
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

// A real MRT bind. Slot zero is typeless storage seen through an sRGB RTV.
struct Scene {
    objects: [usize; 7],
    targets: [usize; 6],
    views: [usize; 6],
    depth: usize,
    render: [u32; 2],
    output: [u32; 2],
}

fn shape([w, h]: [u32; 2], format: u32, flags: u32) -> [u32; 14] {
    [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0]
}

impl Scene {
    fn new(d: &mut Desk, render: [u32; 2], output: [u32; 2]) -> Self {
        let make = |size, format, flags| {
            let desc = shape(size, format, flags);
            let object = api::plain(desc, 0);
            d.r.textures.of(object, &desc).unwrap();
            object
        };
        let objects = [make(render, 10, TARGET), make(render, 40, DEPTH), make(render, 34, TARGET), 0, 0, 0, make(output, 10, UNORDERED | TARGET)];
        let targets = [27, 28, 28, 28, 34, 28].map(|f| make(render, f, TARGET));
        let views = targets.map(|t| d.onto(0, t, false, (t == targets[0]).then_some([29, 4, 0, 0, 0, 0])));
        let depth = d.onto(0, objects[1], true, None);
        Self { objects, targets, views, depth, render, output }
    }

    fn paint(&self, d: &Desk, sky: bool, color: [f32; 4]) {
        let [color_id, depth, motion, _, _, _, output] = self.objects;
        d.gpu.run(|list| {
            let clear = |id, value| fill(d, list, &d.r.textures.get(id).unwrap(), value);
            clear(color_id, color);
            clear(depth, [0.25, 0.0, 0.0, 0.0]);
            clear(motion, [0.0; 4]);
            clear(output, [0.0; 4]);
            // Little-endian oct24, x = 3072, y = 2048.
            let material = |bytes: [u8; 4]| if sky { [0.0; 4] } else { bytes.map(|b| f32::from(b) / 255.0) };
            clear(self.targets[1], material([64, 0, 12, 128]));
            clear(self.targets[2], material([128, 64, 0, 255]));
        });
        // Upload actual encoded bytes to avoid a compensating sRGB clear.
        let [width, height] = self.render;
        let pitch = (width * 4).next_multiple_of(256);
        let count = (height * pitch) as usize;
        let upload = crate::render::testgpu::committed(&d.gpu.device, D3D12_HEAP_TYPE_UPLOAD, count as u64, D3D12_RESOURCE_FLAG_NONE);
        let albedo = d.r.textures.get(self.targets[0]).unwrap();
        // SAFETY: the mapped allocation covers the padded rows. The copy runs to completion.
        unsafe {
            let mut ptr = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut ptr)).unwrap();
            ptr.cast::<u8>().write_bytes(if sky { 0 } else { 128 }, count);
            upload.Unmap(0, None);
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&upload), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT_R8G8B8A8_UNORM, Width: width, Height: height, Depth: 1, RowPitch: pitch },
                } },
            };
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&albedo.resource), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, ..Default::default()
            };
            d.gpu.run(|list| list.CopyTextureRegion(&to, 0, 0, 0, &from, None));
        }
    }

    fn bind(&self, d: &mut Desk, depth: bool) {
        d.set(at::TARGET_COUNT, 6u32);
        d.set(at::TARGETS, self.views);
        d.set(at::DEPTH, if depth { self.depth } else { 0 });
        // SAFETY: the test owns the context and all seven views.
        unsafe {
            assert!(d.rec.begin());
            d.rec.bind_targets().unwrap();
            d.rec.tracker.emit(&d.rec.list());
            d.rec.worked = true;
            d.rec.end();
        }
    }

    fn guides(&self, d: &mut Desk, size: [u32; 2]) -> Option<Arc<rr::Guides>> {
        let mut guides = None;
        // SAFETY: a live test context and its own objects.
        unsafe { d.rec.upscale(self.objects, Some(rr::Request { size, output: self.output, reset: false, jitter: [0.0; 2] }), |_, given| guides = given.guides.clone()) }.unwrap();
        guides
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        dlss::choose_rr(None);
        for object in self.objects.into_iter().chain(self.targets).filter(|&o| o != 0) {
            assert_eq!(crate::render::objects::tests::call!(object, 0x10), 0);
        }
    }
}

fn nvidia(d: &Desk) -> bool {
    use windows::Win32::Graphics::Dxgi::*;
    // SAFETY: the adapter belongs to the device that will actually execute the lists.
    let adapter = unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
        factory.EnumAdapterByLuid::<IDXGIAdapter1>(d.gpu.device.GetAdapterLuid()).unwrap().GetDesc1().unwrap()
    };
    println!("RR device {}, debug queue {}", String::from_utf16_lossy(&adapter.Description).trim_end_matches('\0'),
        d.gpu.device.cast::<ID3D12InfoQueue>().is_ok());
    adapter.VendorId == 0x10de
}

#[test]
fn rr_guides_read_back_material_sky_and_sanitized_hdr() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(mut d) = Desk::new("rr_guides", &[], &[]) else { return };
    nvidia(&d);
    let size = [643, 361];
    let scene = Scene::new(&mut d, size, [960, 540]);
    dlss::choose_rr(Some(1.0));
    scene.paint(&d, false, [f32::NAN, f32::INFINITY, 3.5, 1.0]);
    scene.bind(&mut d, false);
    assert!(scene.guides(&mut d, size).is_none());
    scene.bind(&mut d, true);
    assert!(scene.guides(&mut d, [640, 360]).is_none());
    let first = scene.guides(&mut d, size).expect("matching G-buffer");
    let values = first.resources.each_ref().map(|t| middle(&d, t, size));
    println!("RR guide readback {values:?}");
    let expected = [
        [0.21586, 0.21586, 0.21586, 1.0],
        [0.292289, 0.086493, 0.007636, 1.0],
        [0.7078, 0.000345, 0.7064, 1.0 - 64.0 / 255.0],
        [0.0, 0.0, 3.5, 1.0],
    ];
    for (got, want) in values.into_iter().zip(expected) {
        assert!(got.into_iter().zip(want).all(|(g, w)| (g - w).abs() < 0.002), "{got:?} vs {want:?}");
    }
    scene.paint(&d, true, [f32::NEG_INFINITY, -1.0, 65504.0, 1.0]);
    let sky = scene.guides(&mut d, size).unwrap();
    assert!(Arc::ptr_eq(&first, &sky));
    let [a, s, n, c] = sky.resources.each_ref().map(|t| middle(&d, t, size));
    assert_eq!([a, s, n], [[0.5, 0.5, 0.5, 1.0], [0.0, 0.0, 0.0, 1.0], [0.0; 4]]);
    assert_eq!([c[0], c[1], c[3]], [0.0, 0.0, 1.0]);
    assert!((c[2] - 65000.0).abs() <= 32.0);
    // The old Arc is deliberately still alive when its object address is reused.
    let object = scene.targets[1];
    let old = d.r.textures.get(object).unwrap();
    d.r.textures.let_go(object, 0);
    let new = d.r.textures.of(object, &shape(size, 28, TARGET)).unwrap();
    assert_ne!(old.id, new.id);
    assert!(scene.guides(&mut d, size).is_none());

    let small = Scene::new(&mut d, [639, 360], [960, 540]);
    small.bind(&mut d, true);
    assert!(small.guides(&mut d, small.render).is_none());
    let resized = Scene::new(&mut d, [640, 360], [960, 540]);
    resized.paint(&d, false, [1.0; 4]);
    resized.bind(&mut d, true);
    let second = resized.guides(&mut d, resized.render).unwrap();
    assert!(!Arc::ptr_eq(&first, &second));
    assert_eq!(middle(&d, &second.resources[3], resized.render), [1.0; 4]);
    d.quiet();
}

#[test]
fn rr_ngx_switches_history_on_fallback_and_live_toggle() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    if !dlss::rr_runtime_present(&dlss::folder()) {
        println!("Skipping NGX RR without nvngx_dlssd.dll");
        return;
    }
    // NGX is process-global and keeps device allocations after the last evaluation. Don't
    // occupy addresses that the renderer's fixed-address memory tests need in this process.
    const CHILD: &str = "HUSTLER_TEST_RR_NGX";
    if std::env::var_os(CHILD).is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "render::recorder::tests::dlss_tests::rr_ngx_switches_history_on_fallback_and_live_toggle", "--nocapture"])
            .env(CHILD, "1").env("LARP_PC_DLSS", "1").env_remove("LARP_RR").env_remove("LARP_RR_GBUFFER")
            .output().unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        println!("{stdout}");
        assert!(result.status.success() && stdout.contains("1 passed"), "{}", String::from_utf8_lossy(&result.stderr));
        return;
    }
    let Some(mut d) = Desk::new("rr_ngx", &[], &[]) else { return };
    if !nvidia(&d) { return; }
    let dir = std::env::temp_dir().join(format!("hustler-rr-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let ini = dir.join("settings.ini");
    std::fs::write(&ini, "ray_reconstruction = on\nray_reconstruction_preset = auto\n").unwrap();
    crate::settings::load(ini.clone());
    std::fs::remove_file(ini).unwrap();
    std::fs::remove_dir(dir).unwrap();
    dlss::ready(&d.gpu.device).expect("DLSS with the installed models");
    assert!(crate::settings::shown().iter().any(|o| o.def.key == "ray_reconstruction"));
    assert!(dlss::rr_on(), "NGX must advertise feature 13");
    let scene = Scene::new(&mut d, [1280, 720], [1920, 1080]);
    scene.paint(&d, false, [0.5, 0.25, 0.125, 1.0]);
    let context = dlss::tests::begins(scene.render);
    let step = |d: &mut Desk, rr, reset, cut| {
        let mut result = Err("no recording".to_owned());
        let request = dlss::rr_on().then_some(rr::Request { size: scene.render, output: scene.output, reset: cut, jitter: [0.0; 2] });
        // SAFETY: the test context is live and this thread owns the list.
        unsafe {
            d.rec.upscale(scene.objects, request, |list, given| {
                result = dlss::tests::picture(context, list, given, [scene.render, scene.output], cut);
            }).unwrap();
        }
        result.unwrap();
        let actual = dlss::tests::last_picture(context);
        println!("NGX (RR, Reset) = {actual:?}");
        assert_eq!(actual, (rr, reset));
        let out = d.r.textures.get(scene.objects[6]).unwrap();
        let pixel = middle(d, &out.resource, scene.output);
        assert!(pixel[..3].iter().all(|c| c.is_finite() && *c > 0.0), "{pixel:?}");
    };
    step(&mut d, false, 1, false);
    scene.bind(&mut d, true);
    step(&mut d, true, 1, true);
    step(&mut d, true, 0, false);
    step(&mut d, true, 1, true);
    for _ in 0..4 { d.r.frame(); }
    step(&mut d, true, 0, false);
    d.r.frame();
    step(&mut d, false, 1, false);
    step(&mut d, false, 0, false);
    scene.bind(&mut d, true);
    step(&mut d, true, 1, false);
    d.r.frame();
    step(&mut d, false, 1, true);
    step(&mut d, false, 0, false);
    scene.bind(&mut d, true);
    step(&mut d, true, 1, false);
    crate::settings::try_out("ray_reconstruction", "off").unwrap();
    step(&mut d, false, 1, false);
    crate::settings::try_out("ray_reconstruction", "on").unwrap();
    scene.bind(&mut d, true);
    step(&mut d, true, 1, false);
    dlss::tests::finish(context);
    d.quiet();
}
