// VODKA Continued, 2026-12-28. Adapt ClemEsBot1's shared F9 panel and advice (a0c9b4d9, 0f4c4eb4).
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// VODKA Continued, 2026-12-26. Skip the monitor lookup when waiting for a refresh.
// VODKA Continued, 2026-12-26. Isolate tests sharing the renderer device and counters.
//! What the window shows, read back from its buffers, for a window nobody sees.
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WS_POPUP};
use windows::core::w;

use super::super::testgpu::{Gpu, committed};
use super::*;

#[test]
fn a_pending_warp_slot_requires_proven_completion_even_after_waking() {
    for (after, ok) in [(41, false), (42, true), (43, true), (u64::MAX, false)] {
        let mut readings = [40, after].into_iter();
        let mut waits = 0;
        let proof = wait_for_present(42, || readings.next().unwrap(), || {
            waits += 1;
            Ok(())
        });
        assert_eq!(proof.is_ok(), ok);
        assert_eq!(waits, 1);
        assert!(readings.next().is_none());
    }
    assert!(wait_for_present(42, || u64::MAX, || unreachable!()).is_err());
    assert!(wait_for_present(42, || 42, || unreachable!()).is_ok());
    let mut readings = [40].into_iter();
    assert!(wait_for_present(42, || readings.next().unwrap(), || Err("signal lost".into())).is_err());
}

/// Keeps what the window shows of every frame.
#[derive(Clone, Default)]
struct Every(Arc<Mutex<Vec<Shot>>>);

impl Shots for Every {
    fn wants(&self, _: u64) -> bool {
        true
    }
    fn take(&self, _: u64, shot: Shot) {
        lock(&self.0).push(shot);
    }
}

struct Never;

impl Shots for Never {
    fn wants(&self, _: u64) -> bool {
        false
    }
    fn take(&self, _: u64, _: Shot) {
        unreachable!()
    }
}

fn hidden([width, height]: [u32; 2]) -> Option<usize> {
    // SAFETY: a plain creation, with a class of the system's.
    unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_POPUP, 0, 0, width as i32, height as i32, None, None, None, None) }
        .ok()
        .map(|w| w.0 as usize)
}

/// A texture of the engine's object `object` with these texels of four bytes.
fn texture(gpu: &Gpu, all: &Textures, object: usize, [width, height]: [u32; 2], format: u32, texel: impl Fn(u32, u32) -> u32) -> Arc<Tex> {
    let tex = all.of(object, &[3, 0, 0, 0, width, 0, height, 1 | 1 << 16, format, 1, 0, 0, 5, 0]).unwrap();
    fill(gpu, &tex.resource, [width, height], format, |x, y| texel(x, y).to_le_bytes());
    tex
}

fn fill<const N: usize>(gpu: &Gpu, into: &ID3D12Resource, [width, height]: [u32; 2], format: u32, texel: impl Fn(u32, u32) -> [u8; N]) {
    let pitch = (width * N as u32).next_multiple_of(256);
    let from = committed(&gpu.device, D3D12_HEAP_TYPE_UPLOAD, u64::from(pitch * height), D3D12_RESOURCE_FLAG_NONE);
    let place = |r: &ID3D12Resource, kind, what| D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer nobody releases.
        pResource: unsafe { std::mem::transmute_copy(r) },
        Type: kind,
        Anonymous: what,
    };
    // SAFETY: rows inside the buffer, a copy of all of them, run before the buffer goes.
    unsafe {
        let mut p = std::ptr::null_mut();
        from.Map(0, None, Some(&mut p)).unwrap();
        for y in 0..height {
            for x in 0..width {
                p.cast::<u8>().add((pitch * y) as usize).cast::<[u8; N]>().add(x as usize).write(texel(x, y));
            }
        }
        let rows = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: 0,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT(format as i32), Width: width, Height: height, Depth: 1, RowPitch: pitch },
        };
        let to = place(into, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 });
        let of = place(&from, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: rows });
        gpu.run(|l| l.CopyTextureRegion(&to, 0, 0, 0, &of, None));
    }
}

/// Panels over pictures of 16 x 8, new ones with every fourth picture; none over others. (Pixels are drawn four at a time: the first one's edges go
/// through such fours.)
fn panels(size: [u32; 2]) -> Vec<Arc<Pane>> {
    static ASKED: Mutex<(u32, Vec<Arc<Pane>>)> = Mutex::new((0, Vec::new()));
    if size != [16, 8] {
        return Vec::new();
    }
    let (n, now) = &mut *lock(&ASKED);
    if n.is_multiple_of(4) {
        *now = vec![Arc::new(panel([3, 1], [5, 3], *n)), Arc::new(panel([12, 6], [8, 8], *n))];
    }
    *n += 1;
    // (The first two pictures have none.)
    if *n > 2 { now.clone() } else { Vec::new() }
}

/// A panel whose texels cover nothing, half, all.
fn panel(at: [u32; 2], size: [u32; 2], n: u32) -> Pane {
    let texels = (0..size[0] * size[1]).map(|i| [0, 0x8020_4060, 0xff00_0000 | (n & 63) << 18 | i][i as usize % 3]).collect();
    Pane { at, size, texels }
}

fn plane(object: &usize, colours: u32) -> Plane {
    Plane { token: 0, count: 1, resources: object, part: [0; 2], colours, rest: [0; 7] }
}

fn at(s: &Shot, x: u32, y: u32) -> u32 {
    let i = s.pitch * y as usize + 4 * x as usize;
    u32::from_le_bytes(s.rows[i..i + 4].try_into().unwrap())
}

/// Colours eight bits each, red first.
fn eight(c: u32) -> [i32; 3] {
    [c & 255, c >> 8 & 255, c >> 16 & 255].map(|c| c as i32)
}

fn ten(c: u32) -> [i32; 3] {
    [c & 1023, c >> 10 & 1023, c >> 20 & 1023].map(|c| c as i32)
}

fn near(a: [i32; 3], b: [i32; 3], by: i32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by)
}

#[test]
fn the_window_shows_the_picture_and_the_interface_over_it() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let every = Every::default();
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(every.clone()), hidden, panels).unwrap();
    // (The present draws on the queue itself: what fills the textures has to be there first, as the engine's lists are.)
    let (scene, over, large, unknown) = (0x100usize, 0x200usize, 0x300usize, 0x400usize);
    let picture = |x: u32, y: u32| 0xff00_0000 | x * 15 | y * 30 << 8 | (x ^ y) * 9 << 16;
    // Nothing, half of a colour, all of one.
    let interface = |x: u32, _: u32| [0, 0x8000_4020, 0xff30_60c0, 0][x as usize % 4];
    let _held = [
        texture(&gpu, &textures, scene, [16, 8], 28, picture),
        texture(&gpu, &textures, over, [16, 8], 29, interface),
        texture(&gpu, &textures, large, [32, 24], 24, |x, y| 3 << 30 | x * 33 | y * 40 << 10 | 1023 << 20),
    ];
    // SAFETY: pictures of the test's, there for the calls.
    let show = |planes: &[Plane]| unsafe { screen.show(planes.len() as u32, planes.as_ptr()) };
    show(&[plane(&scene, 0), plane(&over, 0)]);
    show(&[plane(&scene, 0)]);
    show(&[plane(&large, 0)]);
    show(&[plane(&unknown, 0)]);
    show(&[]);
    let shots = lock(&every.0);
    let kinds: Vec<_> = shots.iter().map(|s| (s.size, s.format, s.white)).collect();
    let (eights, tens) = (DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R10G10B10A2_UNORM);
    assert_eq!(kinds, [([16, 8], eights, 0.0), ([16, 8], eights, 0.0), ([32, 24], tens, 0.0)], "{}", screen.line());
    for (x, y) in (0..16).flat_map(|x| (0..8).map(move |y| (x, y))) {
        let (under, i) = (eight(picture(x, y)), interface(x, y));
        let left = 1.0 - f64::from(i >> 24) / 255.0;
        let mut want = under;
        want.iter_mut().zip(eight(i)).for_each(|(u, i)| *u = (f64::from(*u) * left).round() as i32 + i);
        assert!(near(eight(at(&shots[0], x, y)), want, 1), "{x} {y}: {:x?} for {want:x?}", at(&shots[0], x, y));
        assert_eq!(at(&shots[1], x, y), picture(x, y), "{x} {y}");
    }
    assert_eq!(ten(at(&shots[2], 31, 23)), [31 * 33, 23 * 40, 1023]);
    // As a picture of eight bits a colour.
    let rows = plain(&shots[2]).unwrap();
    let i = shots[2].pitch * 23 + 4 * 31;
    assert_eq!(rows[i..i + 4], [255, (23.0 * 40.0 / 1023.0 * 255.0f64).round() as u8, 255, 255]);
    drop(shots);
    // Panels of ours lie over both, texel for texel, each picture with its own; what goes beyond the picture is not seen.
    for _ in 0..12 {
        show(&[plane(&scene, 0), plane(&over, 0)]);
    }
    let shots = lock(&every.0);
    for (i, shot) in shots.iter().enumerate().skip(3) {
        // (That many pictures of this size came before: two, and those of this loop.)
        let n = (i as u32 - 1) / 4 * 4;
        for (x, y) in (0..16).flat_map(|x| (0..8).map(move |y| (x, y))) {
            let mut want = eight(at(&shots[0], x, y));
            for (from, size) in [([3, 1], [5, 3]), ([12, 6], [8, 8])] {
                let Some([px, py]) = x.checked_sub(from[0]).zip(y.checked_sub(from[1])).map(|(x, y)| [x, y]).filter(|p| p[0] < size[0] && p[1] < size[1]) else { continue };
                let t = panel(from, size, n).texels[(py * size[0] + px) as usize];
                let left = 1.0 - f64::from(t >> 24) / 255.0;
                let over = [t >> 16 & 255, t >> 8 & 255, t & 255].map(|c| c as i32);
                want.iter_mut().zip(over).for_each(|(w, o)| *w = (f64::from(*w) * left).round() as i32 + o);
            }
            assert!(near(eight(at(shot, x, y)), want, 1), "picture {i}, {x} {y}: {:x} for {want:x?}", at(shot, x, y));
        }
    }
    let sheets = lock(&screen.0).sheets.len();
    assert!(sheets <= 2 * IN_THE_AIR, "{sheets} sheets");
    let line = screen.line();
    assert!(line.contains("15 frames shown, 13 with something laid over") && line.contains("16x8 of format 28"), "{line}");
    assert!(line.contains("nothing was drawn into its picture\": 1"), "{line}");
    let said = gpu.complaints();
    assert!(said.is_empty(), "{}", said.join(" | "));
}

#[test]
fn presents_go_round_with_few_lists_and_let_go_of_what_they_showed() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(Never), hidden, |_| Vec::new()).unwrap();
    let (first, second) = (0x100usize, 0x200usize);
    let one = texture(&gpu, &textures, first, [64, 32], 28, |x, y| x * y);
    let two = texture(&gpu, &textures, second, [64, 32], 28, |x, _| x);
    let before = (Arc::strong_count(&one), Arc::strong_count(&two));
    // SAFETY: as above.
    let show = |object: &usize| unsafe { screen.show(1, &raw const *Box::leak(Box::new(plane(object, 0)))) };
    show(&first);
    assert_eq!(Arc::strong_count(&one), before.0 + 1, "the list still reads it, as far as anybody knows");
    for _ in 0..4 * IN_THE_AIR {
        show(&second);
    }
    let s = &mut *lock(&screen.0);
    assert!(s.air.all.len() <= IN_THE_AIR && s.shown == 4 * IN_THE_AIR as u64 + 1, "{} lists, {:?}", s.air.all.len(), s.whys);
    s.air.settle(&s.queue).unwrap();
    assert!(Arc::strong_count(&two) <= before.1 + IN_THE_AIR);
    assert_eq!(Arc::strong_count(&one), before.0, "its list ran, and was used again");
    let said = gpu.complaints();
    assert!(said.is_empty(), "{}", said.join(" | "));
}

/// A present that fails after its list was opened, or as that closes, costs one picture: those after it are shown.
#[test]
fn a_present_that_failed_half_way_is_not_the_last() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(Never), hidden, |_| Vec::new()).unwrap();
    let object = 0x100usize;
    let _held = texture(&gpu, &textures, object, [64, 32], 28, |x, y| x * y);
    let present = plane(&object, 0);
    // SAFETY: a picture of the test's, there for the calls.
    let show = || unsafe { screen.show(1, &raw const present) };
    show();
    for n in 0..2 * IN_THE_AIR {
        {
            // What was there when it failed: an open list nobody sent.
            let s = &mut *lock(&screen.0);
            s.air.open(&gpu.device).unwrap_or_else(|why| panic!("after {n}: {why}"));
        }
        show();
    }
    let said = gpu.complaints();
    assert!(said.is_empty(), "{}", said.join(" | "));
    // (Longer than all lists: nobody may wait for a present the card never got.)
    for n in 0..2 * IN_THE_AIR {
        let s = &mut *lock(&screen.0);
        let i = s.air.open(&gpu.device).unwrap_or_else(|why| panic!("after {n}: {why}"));
        // SAFETY: an open list. (It closes only once.)
        unsafe { s.air.all[i].list.Close() }.unwrap();
        assert!(s.air.fly(i, &s.queue).is_err());
    }
    show();
    let s = lock(&screen.0);
    assert_eq!(s.shown, 2 * IN_THE_AIR as u64 + 2, "{:?}", s.whys);
}

/// Buffers that could not be had in another size are asked for again.
#[test]
fn a_window_that_could_not_change_its_size_tries_again() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(Never), hidden, |_| Vec::new()).unwrap();
    let (small, large) = (0x100usize, 0x200usize);
    let _held = [texture(&gpu, &textures, small, [16, 8], 28, |x, _| x), texture(&gpu, &textures, large, [32, 24], 28, |x, _| x)];
    // SAFETY: as above.
    let show = |object: &usize| unsafe { screen.show(1, &raw const *Box::leak(Box::new(plane(object, 0)))) };
    show(&small);
    // (DXGI gives no others while somebody has one of these.)
    let kept = lock(&screen.0).chain.as_ref().map(|c| c.targets[0].0.clone());
    show(&large);
    if lock(&screen.0).shown != 1 {
        show(&small);
        assert_eq!(lock(&screen.0).shown, 1);
    }
    drop(kept);
    show(&small);
    show(&large);
    let s = lock(&screen.0);
    let chain = s.chain.as_ref().unwrap();
    assert_eq!((s.shown, chain.size, chain.targets.len()), (if s.whys.is_empty() { 4 } else { 3 }, [32, 24], BUFFERS as usize), "{:?}", s.whys);
}

const SIZE: [u32; 2] = [16, 4];

/// Draw small pictures into a target of the given format, without a window.
fn draw_to(gpu: &Gpu, format: DXGI_FORMAT) -> impl FnMut(f32, &Tex, bool, Option<&Tex>) -> Shot + '_ {
    fn part(t: &Tex, bright: bool) -> Part<'_> {
        Part { texture: &t.resource, format: DXGI_FORMAT(t.format as i32), bright }
    }

    let mut pass = Pass::new(&gpu.device).unwrap();
    // SAFETY: a target of the test's with its view; lists run before anything goes.
    move |white, under, bright, over| unsafe {
        let desc = D3D12_RESOURCE_DESC1 {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: SIZE[0].into(),
            Height: SIZE[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        let device: ID3D12Device10 = gpu.device.cast().unwrap();
        let mut target: Option<ID3D12Resource> = None;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        device
            .CreateCommittedResource3(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_BARRIER_LAYOUT_RENDER_TARGET, None, None, None, &mut target)
            .unwrap();
        let target = target.unwrap();
        let views = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() };
        let views: ID3D12DescriptorHeap = gpu.device.CreateDescriptorHeap(&views).unwrap();
        let view = views.GetCPUDescriptorHandleForHeapStart();
        gpu.device.CreateRenderTargetView(&target, None, view);
        let mut read = None;
        gpu.run(|l| {
            let mut laid = Laid::new(part(under, bright), white);
            laid.over = over.map(|o| part(o, false));
            pass.draw(&gpu.device, l, 0, view, SIZE, format, &laid).unwrap();
            barrier(l, &target, Use::Target, Use::CopiedFrom);
            read = Some(read_back(&gpu.device, l, &target).unwrap());
        });
        let (bytes, rows) = read.unwrap();
        Shot { size: SIZE, format, pitch: rows.RowPitch as usize, rows: mapped(&bytes).unwrap(), white }
    }
}

struct ResetLight;

impl Drop for ResetLight {
    fn drop(&mut self) {
        set_color_filter(None);
        set_exposure_ev(None);
    }
}

#[test]
fn scene_adjustments_preserve_the_interface_in_sdr_and_pq() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let _reset = ResetLight;
    let Some(gpu) = Gpu::get() else { return };
    // SAFETY: identify the actual test device by its adapter LUID.
    let desc = unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
        factory.EnumAdapterByLuid::<IDXGIAdapter1>(gpu.device.GetAdapterLuid()).unwrap().GetDesc1().unwrap()
    };
    eprintln!("Presentation adapter: {}", String::from_utf16_lossy(&desc.Description).trim_end_matches('\0'));
    let textures = Textures::new(&gpu.device).unwrap();
    let ui = texture(&gpu, &textures, 0x200, SIZE, 28, |x, _| if x == 2 { 0xff50_a0b0 } else { 0 });
    for hdr in [false, true] {
        let (format, white, unpack) = if hdr {
            (DXGI_FORMAT_R10G10B10A2_UNORM, 200.0, ten as fn(u32) -> [i32; 3])
        } else {
            (DXGI_FORMAT_R8G8B8A8_UNORM, 0.0, eight as fn(u32) -> [i32; 3])
        };
        let scene = |x: u32, _: u32| match (hdr, x) {
            (false, 0) => 0xff78_bec8,
            (false, _) => 0xff8c_8c8c,
            (true, 0) => 3 << 30 | 480 << 20 | 550 << 10 | 580,
            (true, _) => 3 << 30 | 520 << 20 | 520 << 10 | 520,
        };
        let under = texture(&gpu, &textures, 0x100 + hdr as usize, SIZE, format.0 as u32, scene);
        let mut draw = draw_to(&gpu, format);
        let mut render = |filter, ev, covered: bool| {
            set_color_filter(Some(filter));
            set_exposure_ev(Some(ev));
            draw(white, &under, hdr, covered.then_some(&ui))
        };
        let baseline = render(0.0, 0.0, true);
        let opaque = at(&baseline, 2, 0);
        assert_ne!(opaque, scene(2, 0));
        for y in 0..SIZE[1] {
            for x in 0..SIZE[0] {
                if x != 2 {
                    assert_eq!(at(&baseline, x, y), scene(x, y));
                }
            }
        }
        let half = render(0.5, 0.0, true);
        assert_eq!(at(&half, 0, 0), at(&render(50.0, 0.0, true), 0, 0));
        let filtered = render(100.0, 0.0, true);
        let warm = unpack(at(&filtered, 0, 0));
        assert!(unpack(scene(0, 0))[2] < unpack(at(&half, 0, 0))[2] && unpack(at(&half, 0, 0))[2] < warm[2]);
        assert_eq!(warm, if hdr { [579, 549, 505] } else { [199, 189, 134] });
        assert_eq!(at(&filtered, 1, 0), scene(1, 0));
        assert_eq!(at(&filtered, 2, 0), opaque);
        eprintln!("White {white}: {:?} -> {warm:?}, grey {:?}, UI {:?}", unpack(scene(0, 0)), unpack(at(&filtered, 1, 0)), unpack(opaque));
        // Reference codes for half and twice the decoded light of sRGB 140/255 or ST 2084 520/1023.
        for (ev, expected) in [(-1.0, if hdr { 451 } else { 101 }), (1.0, if hdr { 593 } else { 192 })] {
            let shot = render(0.0, ev, true);
            let grey = unpack(at(&shot, 1, 0));
            assert_eq!(grey, [expected; 3]);
            assert_eq!(at(&shot, 2, 0), opaque);
            let both = render(100.0, ev, true);
            assert_ne!(at(&both, 0, 0), at(&shot, 0, 0));
            assert_eq!(at(&both, 2, 0), opaque);
            let bare = render(100.0, ev, false);
            assert_eq!(at(&both, 0, 0), at(&bare, 0, 0));
            eprintln!("White {white}, {ev:+} EV: {grey:?}, both {:?}, UI {:?}", unpack(at(&both, 0, 0)), unpack(at(&both, 2, 0)));
        }
        let reset = render(0.0, 0.0, true);
        for y in 0..SIZE[1] {
            for x in 0..SIZE[0] {
                assert_eq!(at(&reset, x, y), at(&baseline, x, y));
            }
        }
    }
    let said = gpu.complaints();
    assert!(said.is_empty(), "{}", said.join(" | "));
}

#[test]
fn scene_exposure_decodes_sdr_unorm_but_leaves_float_inputs_linear() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let _reset = ResetLight;
    let Some(gpu) = Gpu::get() else { return };
    let textures = Textures::new(&gpu.device).unwrap();
    let bgra = texture(&gpu, &textures, 0x100, SIZE, 87, |_, _| 0xff8c_8c8c);
    let sdr10 = texture(&gpu, &textures, 0x200, SIZE, 24, |_, _| 3 << 30 | 520 << 20 | 520 << 10 | 520);
    let float = textures.of(0x300, &[3, 0, 0, 0, SIZE[0], 0, SIZE[1], 1 | 1 << 16, 10, 1, 0, 0, 5, 0]).unwrap();
    // Half floats: 0.125, 0.25, 0.5 and 1.0.
    let pixel = 0x3c00_3800_3400_3000_u64;
    fill(&gpu, &float.resource, SIZE, 10, |_, _| pixel.to_le_bytes());
    let mut draw = draw_to(&gpu, DXGI_FORMAT_R16G16B16A16_FLOAT);
    let rgba = |s: Shot| u64::from_le_bytes(s.rows[..8].try_into().unwrap());
    assert_eq!(rgba(draw(0.0, &float, false, None)), pixel);
    set_exposure_ev(Some(1.0));
    let doubled = rgba(draw(0.0, &float, false, None));
    assert_eq!(doubled, 0x3c00_3c00_3800_3400);
    let b = draw_to(&gpu, DXGI_FORMAT_B8G8R8A8_UNORM)(0.0, &bgra, false, None);
    let t = draw_to(&gpu, DXGI_FORMAT_R10G10B10A2_UNORM)(0.0, &sdr10, false, None);
    assert_eq!(eight(at(&b, 0, 0)), [192; 3]);
    assert_eq!(ten(at(&t, 0, 0)), [713; 3]);
    eprintln!("+1 EV: RGBA16F {doubled:016x}, BGRA8 {:?}, SDR10 {:?}", eight(at(&b, 0, 0)), ten(at(&t, 0, 0)));
    let said = gpu.complaints();
    assert!(said.is_empty(), "{}", said.join(" | "));
}

/// On a screen in HDR: the engine's picture is made for it, the interface is not.
#[test]
fn an_interface_for_an_ordinary_screen_is_brought_to_a_bright_one() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R10G10B10A2_UNORM;
    let textures = Textures::new(&gpu.device).unwrap();
    let scene = |x: u32, y: u32| 3 << 30 | x * 60 | y * 200 << 10 | 700 << 20;
    // White, grey, colours; one that covers half of what is under it, one that is not there.
    let colours = [0xffff_ffffu32, 0xff80_8080, 0xff10_90e0, 0xffff_0000, 0x8040_2010, 0];
    let under = texture(&gpu, &textures, 0x100, SIZE, 24, scene);
    let over = texture(&gpu, &textures, 0x200, SIZE, 28, |x, _| *colours.get(x as usize).unwrap_or(&0));
    let mut drawn = draw_to(&gpu, FORMAT);
    // 100 nits are 0.50808 of the scale, in every colour.
    let shot = drawn(100.0, &under, true, Some(&over));
    assert_eq!(ten(at(&shot, 0, 0)), [520; 3], "white");
    // Seen as an ordinary screen shows it, the interface has its own colours again, and the picture is as it was where nothing covers it.
    let seen = plain(&shot).unwrap();
    for (x, c) in colours.iter().enumerate().take(4) {
        let there = u32::from_le_bytes(seen[4 * x..4 * x + 4].try_into().unwrap());
        assert!(near(eight(there), eight(*c), 2), "{x}: {there:x} for {c:x}");
    }
    for y in 0..4 {
        assert_eq!(at(&shot, 5, y) & 0x3fff_ffff, scene(5, y) & 0x3fff_ffff);
        assert_eq!(at(&shot, 15, y) & 0x3fff_ffff, scene(15, y) & 0x3fff_ffff);
    }
    // Half a colour over half of what is under it: what it would be alone, as much of it as covers.
    let nits = |c: f64| {
        let p = (c / 10000.0).powf(0.1593017578125);
        ((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p)).powf(78.84375)
    };
    let covers = 128.0 / 255.0;
    let l = [0x10, 0x20, 0x40].map(|c| (f64::from(c) / 128.0).powf(2.2));
    let wide = [[0.6274039, 0.3292830, 0.0433131], [0.0690973, 0.9195404, 0.0113623], [0.0163914, 0.0880133, 0.8955953]]
        .map(|m| m.iter().zip(l).map(|(m, l)| m * l).sum::<f64>());
    let under_it = ten(scene(4, 2));
    let want: [i32; 3] =
        std::array::from_fn(|i| (nits(wide[i] * 100.0) * covers * 1023.0 + f64::from(under_it[i]) * (1.0 - covers)).round() as i32);
    assert!(near(ten(at(&shot, 4, 2)), want, 2), "{:?} for {want:?}", ten(at(&shot, 4, 2)));
    // A picture that is not made for such a screen (its menus while it starts) is brought there as well.
    let shot = drawn(300.0, &over, false, None);
    assert!(near(ten(at(&shot, 0, 0)), [636; 3], 2));
    let shot = drawn(100.0, &over, false, None);
    assert_eq!(ten(at(&shot, 0, 0)), [520; 3]);
    // PQ still coming after a refusal must be decoded before an SDR present.
    let shot = drawn(0.0, &under, true, None);
    let pq = ten(scene(7, 3)).map(|c| f64::from(c) / 1023.0);
    let expected = dimmed(pq, 150.0).map(|c| (c * 1023.0).round() as i32);
    assert!(near(ten(at(&shot, 7, 3)), expected, 2));
    // An ordinary picture goes through as it is.
    let shot = drawn(0.0, &under, false, None);
    assert_eq!(at(&shot, 7, 3), scene(7, 3));
    let said = gpu.complaints();
    assert!(said.is_empty(), "{}", said.join(" | "));
}

#[test]
fn a_picture_that_waits_for_the_screen_never_goes_past_it() {
    assert_eq!(presented(0, || true), (0, DXGI_PRESENT_ALLOW_TEARING));
    assert_eq!(presented(0, || false), (0, DXGI_PRESENT(0)));
    for n in 1..=4 {
        assert_eq!(presented(n, || panic!("the monitor cannot affect this present")), (n, DXGI_PRESENT(0)));
    }
}

#[test]
fn hdr_window_follows_the_display_and_live_paper_white() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            hdr::enable(false);
            hdr::set_white(None);
        }
    }
    let _reset = Reset;
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let every = Every::default();
    let pane = |_| vec![Arc::new(Pane { at: [0, 0], size: [2, 2], texels: vec![0xffffffff; 4] })];
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(every.clone()), hidden, pane).unwrap();
    let (scene, menu) = (0x100usize, 0x200usize);
    let _held = [
        texture(&gpu, &textures, scene, [16, 8], 24, |_, _| 0xc0000000),
        texture(&gpu, &textures, menu, [16, 8], 28, |_, _| 0xffffffff),
    ];
    let show = |object, space| {
        // SAFETY: the test holds both textures and the plane points to a live object number.
        unsafe { screen.show(1, &plane(&object, space)) };
        lock(&every.0).pop().unwrap_or_else(|| panic!("{}", screen.line()))
    };
    hdr::enable(true);
    hdr::set_white(Some(100.0));
    let first = show(scene, BRIGHT);
    let window = lock(&screen.0).chain.as_ref().unwrap().window;
    let available = hdr::on_display(window).unwrap().is_some();
    eprintln!("D3D12 hidden window: Windows HDR = {available}, active white = {}", first.white);
    assert_eq!(first.white, if available { 100.0 } else { 0.0 });
    hdr::set_white(Some(300.0));
    let next = show(scene, BRIGHT);
    assert_eq!(next.white, if available { 300.0 } else { 0.0 });
    if available {
        assert!(near(ten(at(&first, 0, 0)), [520; 3], 2));
        assert!(near(ten(at(&next, 0, 0)), [636; 3], 2));
    }
    let eight = show(menu, 0);
    assert_eq!((eight.format, eight.white), (DXGI_FORMAT_R8G8B8A8_UNORM, 0.0));
    let promoted = show(menu, BRIGHT);
    assert_eq!((promoted.format, promoted.white), (DXGI_FORMAT_R10G10B10A2_UNORM, next.white));
    hdr::enable(false);
    let off = show(scene, BRIGHT);
    assert_eq!(off.white, 0.0);
    assert_eq!(ten(at(&off, 0, 0)), [1023; 3]);
    let said = gpu.complaints();
    assert!(said.is_empty(), "{}", said.join(" | "));
}

#[path = "framegen_tests.rs"]
mod framegen;

/// Run inside the isolated NGX hardware test, with a real swap chain and
/// deterministic late input. The one-pixel HUD and panel must not shift.
pub(in crate::render) fn check_warp(gpu: &Gpu, size: [u32; 2], mut sample: impl FnMut()) {
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let every = Every::default();
    let pane = |_: [u32; 2]| vec![Arc::new(Pane { at: [300, 100], size: [1, 1], texels: vec![0xffff_ffff] })];
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(every.clone()), hidden, pane).unwrap();
    let (scene, ui) = (0x100usize, 0x200usize);
    let _under = texture(gpu, &textures, scene, size, 28, |x, _| if x < size[0] / 2 { 0xff10_1010 } else { 0xfff0_f0f0 });
    let _over = texture(gpu, &textures, ui, size, 28, |x, _| if x == 400 { 0xff00_ff00 } else { 0 });
    let planes = [plane(&scene, 0), plane(&ui, 0)];
    for n in [2, 1] {
        sample();
        // SAFETY: live test textures and the indicated number of planes.
        unsafe { screen.show(n, planes.as_ptr()) };
    }
    let shots = lock(&every.0);
    assert_eq!(shots.len(), 2, "{}", screen.line());
    let edge = |s: &Shot| (500..size[0]).find(|&x| at(s, x, 200) & 255 > 128).unwrap();
    let (warped, single) = (edge(&shots[0]), edge(&shots[1]));
    println!("Screen: warped x={warped}, single plane x={single}");
    assert_eq!(single, size[0] / 2);
    assert!((3..=20).contains(&(single as i32 - warped as i32)));
    assert_eq!(eight(at(&shots[0], 400, 200)), [0, 255, 0]);
    for x in [399, 401] {
        assert_eq!(eight(at(&shots[0], x, 200)), [16; 3]);
    }
    for shot in shots.iter() {
        assert_eq!(eight(at(shot, 300, 100)), [255; 3]);
        assert_eq!(eight(at(shot, 299, 100)), [16; 3]);
        assert_eq!(eight(at(shot, 301, 100)), [16; 3]);
    }
    assert_eq!(framewarp::status(), Some(larp_overlay::perf::FrameWarp::Note { text: "Off without UI plane".into(), problem: false }));
}
