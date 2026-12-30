// VODKA Continued, 2026-12-28. Report Sinkleberg's FSR and XeSS generators (#440) alongside DLSS-G in F10.
// VODKA Continued, 2026-12-28. Allow higher DLSS-G rates only within Streamline's reported limit.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
// VODKA Continued, 2026-12-26. Check frame generation in a focused test window.
// VODKA Continued, 2026-12-26. Apply frame generation Off at present.
// VODKA Continued, 2026-12-26. Isolate tests sharing the renderer device and counters.
//! Frame generation and Reflex on the card, with a window on the screen for some seconds: how many frames it shows for each of ours.
use std::cell::Cell;
use std::sync::atomic::Ordering::*;
use std::time::Duration;

use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, DispatchMessageW, GetForegroundWindow, MSG, PM_REMOVE, PeekMessageW, PostQuitMessage, TranslateMessage, WM_QUIT, WS_VISIBLE,
};

use super::*;
use crate::render::{card, framegen, reflex, streamline};

// Screen takes a function pointer. Give it only the popup created on this test thread.
thread_local! {
    static POPUP: Cell<Option<HWND>> = const { Cell::new(None) };
}

struct Popup(HWND);

impl Popup {
    fn open([width, height]: [u32; 2]) -> Self {
        // SAFETY: the system's STATIC class, on the thread that pumps and destroys the window.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("frame generation test"),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                width as i32,
                height as i32,
                None,
                None,
                None,
                None,
            )
        }
        .expect("create frame generation test window");
        POPUP.set(Some(window));
        Self(window)
    }

    fn focused(&self) -> bool {
        // SAFETY: a writable message and the current thread's queue. Bound work per frame even under continuous input.
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..128 {
                if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                if msg.message == WM_QUIT {
                    PostQuitMessage(msg.wParam.0 as i32);
                    panic!("quit during frame generation test");
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            assert!(window::lives(self.0.0 as usize), "frame generation test window closed");
            GetForegroundWindow() == self.0
        }
    }

    fn wait_for_focus(&self) {
        let start = Instant::now();
        while !self.focused() {
            assert!(start.elapsed() < Duration::from_secs(5), "focus the frame generation test window to allow interpolation");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        POPUP.set(None);
        // SAFETY: this thread owns the window and has already dropped the screen.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn matches_output(requested: u32, accepted: u32, shown: u32) -> bool {
    (1..=requested).contains(&accepted) && shown == accepted + 1
}

#[test]
fn generation_requires_the_accepted_extra_frames() {
    assert!(matches_output(5, 5, 6));
    assert!(!matches_output(5, 4, 6));
    assert!(matches_output(2, 2, 3));
    assert!(matches_output(2, 1, 2));
    assert!(!matches_output(2, 0, 1));
    assert!(!matches_output(2, 2, 1));
    assert!(!matches_output(2, 1, 3));
    assert!(!matches_output(2, 3, 4));
}

/// Fills a target that is at home with one colour, in a list that is open.
unsafe fn clear(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, tex: &Tex, format: i32, colour: [f32; 4], rect: Option<RECT>) {
    unsafe {
        let heap: ID3D12DescriptorHeap =
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() }).unwrap();
        let at = heap.GetCPUDescriptorHandleForHeapStart();
        let desc = D3D12_RENDER_TARGET_VIEW_DESC { Format: DXGI_FORMAT(format), ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D, ..Default::default() };
        device.CreateRenderTargetView(&tex.resource, Some(&desc), at);
        framegen::turn(list, &tex.resource, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_RENDER_TARGET);
        list.ClearRenderTargetView(at, &colour, rect.as_ref().map(std::slice::from_ref));
        framegen::turn(list, &tex.resource, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COMMON);
    }
}

extern "system" fn updates(_: usize) -> usize {
    framegen_turns();
    std::thread::sleep(Duration::from_millis(12));
    7
}
fn framegen_turns() {
    reflex::built();
}
extern "system" fn begins(token: u64) -> u64 {
    token
}

#[test]
#[ignore = "keep the test window focused, requires LARP_PC_STREAMLINE=1 and NVIDIA's files"]
fn the_window_shows_more_frames_than_there_are() {
    check_generated_output(2, false);
}

#[test]
#[ignore = "run separately on a focused RTX 50 display with the 6x Streamline runtime"]
fn the_window_sustains_six_on_a_capable_runtime() {
    check_generated_output(5, true);
}

fn check_generated_output(extra: u32, require_six: bool) {
    let _card_test = crate::d3d::tests::one_at_a_time();
    crate::render::dlss::tests::simulate_dlss(true);
    streamline::generate(Some(f64::from(extra)));
    card::make().unwrap();
    assert!(framegen::on(), "{:?}", streamline::offered());
    let c = card::get().unwrap();
    let gpu = Gpu { device: c.device.clone(), queue: c.graphics.clone() };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let (size, render) = ([1920u32, 1080], [1280u32, 720]);
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let (scene, over) = (0x100usize, 0x200usize);
    let picture = textures.of(scene, &shape(size, 28, 5)).unwrap();
    let interface = textures.of(over, &shape(size, 28, 5)).unwrap();
    let depth = textures.of(0x300, &shape(render, 40, 2)).unwrap();
    let motion = textures.of(0x400, &shape(render, 34, 5)).unwrap();
    let popup = Popup::open(size);
    popup.wait_for_focus();
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(Never), |_| POPUP.get().map(|w| w.0 as usize), |_| Vec::new()).unwrap();
    reflex::TICKS.store(updates as *const () as usize, Release);
    reflex::POSTS.store(begins as *const () as usize, Release);
    let began = Instant::now();
    let mut n = 0;
    let mut stable = 0u64;
    while began.elapsed() < Duration::from_secs(6) {
        assert!(popup.focused(), "frame generation test window lost focus");
        n += 1;
        assert_eq!(reflex::tick(1), 7);
        reflex::posted(0);
        reflex::submits();
        let mut copies = None;
        gpu.run(|list| unsafe {
            let x = (n * 8 % 1600) as i32;
            clear(&gpu.device, list, &picture, 28, [0.1, 0.2, 0.3, 1.0], None);
            clear(&gpu.device, list, &picture, 28, [0.9, 0.6, 0.1, 1.0], Some(RECT { left: x, top: 400, right: x + 200, bottom: 600 }));
            clear(&gpu.device, list, &interface, 28, [0.0; 4], None);
            clear(&gpu.device, list, &interface, 28, [0.0, 0.5, 0.0, 1.0], Some(RECT { left: 40, top: 40, right: 240, bottom: 100 }));
            clear(&gpu.device, list, &motion, 34, [-8.0 / 1.5, 0.0, 0.0, 0.0], None);
            copies = Some(framegen::copies(list, &depth.resource, &motion.resource).unwrap());
        });
        let said = framegen::Said {
            frame_ms: 16.0,
            render,
            motion_size: render,
            motion_scale: [1.0, 1.0],
            jitter: [0.0; 2],
            reset: n == 1,
            planes: [1000.0, 0.1],
            fov: 1.0,
            depth_inverted: true,
            motion_jittered: false,
        };
        framegen::went(*framegen::recorded(copies.unwrap(), said));
        let planes = [plane(&scene, 0), plane(&over, 0)];
        let before = streamline::sampled_presents();
        // SAFETY: pictures of the test's, there for the call.
        unsafe { screen.show(2, planes.as_ptr()) };
        if require_six && began.elapsed() >= Duration::from_secs(3) {
            assert_eq!(streamline::sampled_presents(), before + 1, "missing fresh present sample");
            assert_eq!(streamline::generating(), 5);
            assert_eq!(streamline::shown_each(), 6);
            stable += 1;
        }
    }
    if require_six {
        assert!(stable >= 30, "too few consecutive 6x presents: {stable}");
        println!("{stable} base frames and {} reported presents after warm-up", stable * 6);
    }
    println!("{n} frames in {:.1} s\n{}\n{}\n{}", began.elapsed().as_secs_f64(), framegen::line().unwrap(), reflex::line().unwrap(), screen.line());
    // SAFETY: a plain query.
    unsafe { gpu.device.GetDeviceRemovedReason() }.unwrap();
    assert!(popup.focused(), "frame generation test window lost focus");
    let shown = streamline::shown_each();
    let (requested, accepted) = (streamline::count(), streamline::generating());
    println!("last frame requested {requested} extra, accepted {accepted} extra, showed {shown} total");
    assert!(matches_output(requested, accepted, shown), "requested {requested} extra, accepted {accepted} extra, showed {shown} total");

    // Like the live F10 switch, stop recording inputs. The previous options must
    // still be turned off at the next present, before any new depth or motion.
    streamline::generate(Some(0.0));
    assert!(!framegen::on());
    for _ in 0..2 {
        assert!(popup.focused(), "frame generation test window lost focus");
        assert_eq!(reflex::tick(1), 7);
        reflex::posted(0);
        reflex::submits();
        let planes = [plane(&scene, 0), plane(&over, 0)];
        // SAFETY: the same live test pictures.
        unsafe { screen.show(2, planes.as_ptr()) };
        assert_eq!(streamline::generating(), 0);
        assert_eq!(streamline::shown_each(), 0);
    }
    // SAFETY: a plain query.
    unsafe { gpu.device.GetDeviceRemovedReason() }.unwrap();
    streamline::generate(None);
    crate::render::dlss::tests::simulate_dlss(false);
}

const OUTPUT: [u32; 2] = [1920, 1080];
const RENDER: [u32; 2] = [1280, 720];
const STEP: i32 = 12;

struct Scene {
    sets: framegen::Sets,
    picture: Arc<Tex>,
    overlay: Arc<Tex>,
    depth: Arc<Tex>,
    motion: Arc<Tex>,
}

impl Scene {
    fn new(gpu: &Gpu, textures: &Textures, output: [u32; 2]) -> Self {
        let make = |id, [w, h]: [u32; 2], format| {
            textures.of(id, &[3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, 5, 0]).unwrap()
        };
        let scene = Self {
            sets: framegen::Sets::default(),
            picture: make(0x100, output, 28),
            overlay: make(0x200, output, 28),
            depth: make(0x300, RENDER, 41),
            motion: make(0x400, RENDER, 34),
        };
        // SAFETY: GPU.run waits for the clears to finish before copying the inputs.
        gpu.run(|list| unsafe {
            clear(&gpu.device, list, &scene.overlay, 28, [0.0; 4], None);
            clear(&gpu.device, list, &scene.overlay, 28, [0.0, 1.0, 0.0, 1.0], Some(RECT { left: 20, top: 20, right: 100, bottom: 100 }));
            clear(&gpu.device, list, &scene.depth, 41, [0.4; 4], None);
            let motion = -STEP as f32 * RENDER[0] as f32 / output[0] as f32;
            clear(&gpu.device, list, &scene.motion, 34, [motion, 0.0, 0.0, 0.0], None);
        });
        scene
    }

    fn next(&mut self, gpu: &Gpu, n: u32) -> framegen::Inputs {
        let mut copies = None;
        let left = 600 + STEP * n as i32;
        gpu.run(|list| unsafe {
            clear(&gpu.device, list, &self.picture, 28, [0.0, 0.0, 0.0, 1.0], None);
            let rect = RECT { left, top: 400, right: left + 240, bottom: 640 };
            clear(&gpu.device, list, &self.picture, 28, [0.9, 0.5, 0.1, 1.0], Some(rect));
            copies = Some(framegen::copy_into(&mut self.sets, &gpu.device, list, &self.depth.resource, &self.motion.resource).unwrap());
        });
        framegen::Inputs::synthetic(copies.unwrap(), framegen::Said {
            render: RENDER, motion_size: RENDER, motion_scale: [1.0; 2], jitter: [0.0; 2],
            frame_ms: 16.67, reset: n == 0, planes: [1000.0, 0.1], fov: 60f32.to_radians(),
            depth_inverted: true, motion_jittered: false,
        })
    }
}

fn adapter(gpu: &Gpu) -> String {
    // SAFETY: query the adapter of this device.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
        let adapter: IDXGIAdapter1 = factory.EnumAdapterByLuid(gpu.device.GetAdapterLuid()).unwrap();
        let desc = adapter.GetDesc1().unwrap();
        let name = String::from_utf16_lossy(&desc.Description).trim_end_matches('\0').to_owned();
        let debug = gpu.device.cast::<ID3D12InfoQueue>().is_ok();
        println!("Frame generation on {name}, debug queue {debug}");
        if std::env::var("HUSTLER_D3D_DEBUG").as_deref() == Ok("1") {
            assert!(debug, "D3D12 debug layer required");
        }
        name
    }
}

#[test]
fn fsr_framegen_gpu_readback() {
    if !fsrfg::there() {
        println!("FSR FG skipped, runtime absent");
        return;
    }
    let _serial = crate::d3d::tests::one_at_a_time();
    let gpu = Gpu::get().expect("D3D12");
    adapter(&gpu);
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let mut scene = Scene::new(&gpu, &textures, OUTPUT);
    let every = Every::default();
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures, Box::new(every.clone()), hidden, |_| Vec::new()).unwrap();
    let mut state = lock(&screen.0);
    let planes = [plane(&0x100, 0), plane(&0x200, 0)];
    for n in 0..2 {
        state.show_with(&planes, Some(Generator::Fsr), Some(scene.next(&gpu, n)), Owner::Plain).unwrap();
        assert_eq!(framegen::shown_for_one(), (n > 0).then_some(2.0));
        let last = framegen::last_output().unwrap();
        assert_eq!(last.name, "FSR");
        let g = last.frames;
        assert_eq!((g.limit, g.accepted, g.shown), (2, 2, n + 1));
    }
    let window = state.chain.as_ref().unwrap().window;
    state.air.settle(&gpu.queue).unwrap();
    let output = lock(state.fsr.context.as_ref().unwrap()).last_output();
    let mut read = None;
    // SAFETY: the present has finished sampling the interpolated output.
    gpu.run(|list| unsafe {
        framegen::turn(list, &output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        read = Some(read_back(&gpu.device, list, &output).unwrap());
        framegen::turn(list, &output, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    });
    let (data, desc) = read.unwrap();
    assert_eq!([desc.Width, desc.Height], OUTPUT);
    let shot = Shot { size: OUTPUT, rows: mapped(&data).unwrap(), pitch: desc.RowPitch as usize, format: desc.Format, white: 0.0 };
    let pixel = eight(at(&shot, 720, 500)).map(|c| c as f32 / 255.0);
    let edge = (590..630).find(|&x| eight(at(&shot, x, 500))[0] > 128).unwrap();
    println!("FSR interpolated RGB {pixel:?}, moving edge at {edge}");
    assert!((601..612).contains(&edge), "expected an intermediate edge, got {edge}");
    assert!(pixel.iter().all(|c| c.is_finite() && *c > 0.02) && pixel[0] > 0.6);
    assert_eq!(eight(at(&shot, 40, 40)), [0; 3], "HUD leaked into interpolation");
    let shots = lock(&every.0);
    assert_eq!(shots.len(), 2);
    assert_eq!(eight(at(&shots[1], 40, 40)), [0, 255, 0]);
    assert_eq!(eight(at(&shots[1], 605, 500)), [0; 3], "capture was not the real frame");
    drop(shots);
    // Drop a present while the context is primed. Even without a camera
    // reset, the first picture after the gap cannot interpolate across it.
    drop(state);
    // SAFETY: zero planes means the engine supplies no array.
    unsafe { screen.show(0, std::ptr::null()) };
    assert_eq!(framegen::last_output(), Some(framegen::Output::NONE));
    let mut state = lock(&screen.0);
    for (n, expected) in [(2, 1), (3, 2)] {
        state.show_with(&planes[..1], Some(Generator::Fsr), Some(scene.next(&gpu, n)), Owner::Plain).unwrap();
        let sample = framegen::last_output().unwrap();
        assert_eq!(sample.name, "FSR");
        assert_eq!((sample.frames.accepted, sample.frames.shown), (2, expected));
    }
    // A menu cuts history. Both the first frame back and a reset show just one picture.
    state.show_with(&planes, Some(Generator::Fsr), None, Owner::Plain).unwrap();
    assert_eq!(framegen::last_output(), Some(framegen::Output::NONE));
    for (n, shown) in [(4, None), (5, Some(2.0)), (0, None)] {
        state.show_with(&planes[..1], Some(Generator::Fsr), Some(scene.next(&gpu, n)), Owner::Plain).unwrap();
        assert_eq!(framegen::shown_for_one(), shown);
    }
    drop(state);
    drop(screen);
    unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(HWND(window as _)).unwrap() };
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{complaints:?}");
}

#[test]
fn xess_framegen_gpu_readback() {
    if !xefg::there() {
        println!("XeSS FG skipped, runtime absent");
        return;
    }
    let _serial = crate::d3d::tests::one_at_a_time();
    let gpu = Gpu::get().expect("D3D12");
    let name = adapter(&gpu);
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let mut scene = Scene::new(&gpu, &textures, OUTPUT);
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures, Box::new(Never), hidden, |_| Vec::new()).unwrap();
    let mut state = lock(&screen.0);
    let planes = [plane(&0x100, 0), plane(&0x200, 0)];
    // First switch a plain, already presenting chain to Intel's proxy.
    let first = scene.next(&gpu, 0);
    state.show_with(&planes, None, Some(first), Owner::Plain).unwrap();
    let mut generated = [false; 3];
    for n in 0..17 {
        let off = n == 5;
        let menu = n == 11;
        let inputs = (!menu).then(|| scene.next(&gpu, n));
        let generator = (!off).then_some(Generator::Xess(3));
        state.show_with(&planes[..1 + n as usize % 2], generator, inputs, Owner::Intel).unwrap();
        let x = state.chain.as_ref().unwrap().intel.as_ref().expect("real XeFG proxy");
        if n == 0 { println!("XeSS FG offered {}x", x.offered); }
        if !name.contains("Intel") { assert_eq!(x.offered, 2); }
        assert_eq!(x.enabled, !off && !menu);
        let last = framegen::last_output().unwrap();
        if x.enabled {
            assert_eq!(last.name, "XeSS");
            assert_eq!(last.frames.limit, x.offered);
            assert_eq!(last.frames.accepted, x.offered.min(4));
            assert_eq!(last.frames.shown.max(1), framegen::shown_for_one().unwrap_or(1.0) as u32);
        } else {
            assert_eq!(last, framegen::Output::NONE);
        }
        if off || menu {
            assert_eq!(framegen::shown_for_one(), None);
        } else if let Some(each) = framegen::shown_for_one() {
            assert_eq!(each, x.offered.min(4) as f32);
            generated[n as usize / 6] = true;
        }
    }
    state.air.settle(&gpu.queue).unwrap();
    let chain = state.chain.as_mut().unwrap();
    let window = chain.window;
    assert_eq!(chain.size, OUTPUT);
    chain.change(&gpu.device, RENDER, DXGI_FORMAT_R8G8B8A8_UNORM).unwrap();
    assert_eq!(framegen::last_output(), Some(framegen::Output::NONE));
    assert_eq!(chain.targets.len(), BUFFERS as usize);
    // show_with sizes the chain from the picture. Replace both planes so the next present keeps the new size.
    scene = Scene::new(&gpu, &state.textures, RENDER);
    for n in 17..21 {
        state.show_with(&planes, Some(Generator::Xess(1)), Some(scene.next(&gpu, n)), Owner::Intel).unwrap();
        assert_eq!(state.chain.as_ref().unwrap().size, RENDER);
    }
    let resized = framegen::shown_for_one();
    let mut invalid = scene.next(&gpu, 21);
    invalid = framegen::Inputs::synthetic(invalid.copies, framegen::Said { fov: f32::NAN, ..invalid.said });
    state.show_with(&planes, Some(Generator::Xess(1)), Some(invalid), Owner::Intel).unwrap();
    assert!(!state.chain.as_ref().unwrap().intel.as_ref().unwrap().enabled);
    assert_eq!(framegen::last_output(), Some(framegen::Output::NONE));
    state.show_with(&planes, None, None, Owner::Plain).unwrap();
    assert!(!xefg::presents());
    drop(state);
    drop(screen);
    unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(HWND(window as _)).unwrap() };
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{complaints:?}");
    assert_eq!((generated, resized), ([true; 3], Some(2.0)), "XeSS generation at startup, after Off, after menu and the final rate after resize");
}

#[test]
fn fsr_framegen_keeps_hdr_colours_gpu_readback() {
    if !fsrfg::there() {
        return;
    }
    let _serial = crate::d3d::tests::one_at_a_time();
    let gpu = Gpu::get().expect("D3D12");
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            hdr::enable(false);
            hdr::set_white(None);
        }
    }
    let _reset = Reset;
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let mut scene = Scene::new(&gpu, &textures, OUTPUT);
    let every = Every::default();
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures, Box::new(every.clone()), hidden, |_| Vec::new()).unwrap();
    // A picture made for a screen in HDR goes in as it is, an ordinary one (a menu) is brought there once, not twice.
    for (colours, on) in [(BRIGHT, true), (0, true), (BRIGHT, false), (0, false)] {
        hdr::enable(on);
        hdr::set_white(Some(200.0));
        let mut state = lock(&screen.0);
        for n in 0..3 {
            state.show_with(&[plane(&0x100, colours)], Some(Generator::Fsr), Some(scene.next(&gpu, n)), Owner::Plain).unwrap();
            assert_eq!(framegen::shown_for_one(), (n > 0).then_some(2.0));
        }
        state.air.settle(&gpu.queue).unwrap();
        let output = lock(state.fsr.context.as_ref().unwrap()).last_output();
        let white = state.chain.as_ref().unwrap().white;
        drop(state);
        let mut read = None;
        // SAFETY: the present has finished sampling the interpolated output.
        gpu.run(|list| unsafe {
            framegen::turn(list, &output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            read = Some(read_back(&gpu.device, list, &output).unwrap());
            framegen::turn(list, &output, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        });
        let (data, desc) = read.unwrap();
        let generated = Shot { size: OUTPUT, rows: mapped(&data).unwrap(), pitch: desc.RowPitch as usize, format: desc.Format, white };
        let shots = lock(&every.0);
        let real = shots.last().unwrap();
        let colour = |s: &Shot| {
            let texel = at(s, 720, 500);
            if s.format == DXGI_FORMAT_R10G10B10A2_UNORM { ten(texel).map(|c| c as f32 / 1023.0) } else { eight(texel).map(|c| c as f32 / 255.0) }
        };
        let (is, want) = (colour(&generated), colour(real));
        println!("bright picture {}, white {white}: generated {is:?}, real {want:?}", colours == BRIGHT);
        assert_eq!(generated.format, real.format);
        assert!((0..3).all(|i| (is[i] - want[i]).abs() < 0.03), "{is:?} for {want:?}");
    }
}

/// AMD's swap chain, every step a run takes.
#[test]
fn fsr_swap_chain_gpu() {
    if !fsrfg::there() {
        println!("FSR FG skipped, runtime absent");
        return;
    }
    let _serial = crate::d3d::tests::one_at_a_time();
    let gpu = Gpu::get().expect("D3D12");
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let mut scene = Scene::new(&gpu, &textures, OUTPUT);
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures, Box::new(Never), hidden, |_| Vec::new()).unwrap();
    let mut state = lock(&screen.0);
    let planes = [plane(&0x100, 0), plane(&0x200, 0)];
    // A window that already shows pictures changes over.
    state.show_with(&planes, None, None, Owner::Plain).unwrap();
    let mut n = 0;
    for (on, menu, resize) in [(true, false, true), (true, true, false), (true, false, false), (false, false, false), (true, false, false)] {
        let mut most = 0.0f32;
        let mut before = 0;
        // SAFETY: a plain query of a live chain.
        let presents = |state: &State| unsafe { state.chain.as_ref().unwrap().swap.GetLastPresentCount() }.unwrap_or(0);
        for i in 0..40 {
            let inputs = (!menu).then(|| scene.next(&gpu, n));
            let generator = on.then_some(Generator::Fsr);
            state.show_with(&planes[..1 + n as usize % 2], generator, inputs, Owner::Amd).unwrap();
            assert!(state.chain.as_ref().unwrap().amd.is_some(), "AMD's swap chain");
            if i == 0 { before = presents(&state); }
            most = most.max(framegen::shown_for_one().unwrap_or(1.0));
            std::thread::sleep(Duration::from_millis(15));
            n += 1;
        }
        println!("on {on}, menu {menu}: {most} shown for one; {} presents for 39", presents(&state) - before);
        assert_eq!(most, if on && !menu { 2.0 } else { 1.0 });
        if resize {
            state.air.settle(&gpu.queue).unwrap();
            state.chain.as_mut().unwrap().change(&gpu.device, RENDER, DXGI_FORMAT_R8G8B8A8_UNORM).unwrap();
        }
    }
    // A screen in HDR: another format of the same chain, whose numbers are read as PQ.
    hdr::enable(true);
    for _ in 0..20 {
        let inputs = Some(scene.next(&gpu, n));
        state.show_with(&[plane(&0x100, BRIGHT)], Some(Generator::Fsr), inputs, Owner::Amd).unwrap();
        n += 1;
    }
    let chain = state.chain.as_ref().unwrap();
    println!("in HDR: white {}, {:?} shown for one", chain.white, framegen::shown_for_one());
    assert_eq!((chain.format, framegen::shown_for_one()), (DXGI_FORMAT_R10G10B10A2_UNORM, Some(2.0)));
    hdr::enable(false);
    let window = state.chain.as_ref().unwrap().window;
    state.show_with(&planes, None, None, Owner::Plain).unwrap();
    assert!(!fsrfg::swap::presents());
    drop(state);
    drop(screen);
    // SAFETY: plain queries, and this test's own window.
    unsafe {
        gpu.device.GetDeviceRemovedReason().unwrap();
        windows::Win32::UI::WindowsAndMessaging::DestroyWindow(HWND(window as _)).unwrap();
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{complaints:?}");
}

/// A pause the runtime refuses is asked for again, and nothing its presents may still read goes before it says that they are over.
#[test]
fn fsr_swap_chain_keeps_what_it_could_not_wait_for_gpu() {
    use fsrfg::swap::faults::{PAUSE, WAIT};
    if !fsrfg::there() {
        println!("FSR FG skipped, runtime absent");
        return;
    }
    let _serial = crate::d3d::tests::one_at_a_time();
    let gpu = Gpu::get().expect("D3D12");
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let mut scene = Scene::new(&gpu, &textures, OUTPUT);
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures, Box::new(Never), hidden, |_| Vec::new()).unwrap();
    let mut state = lock(&screen.0);
    let planes = [plane(&0x100, 0)];
    let mut n = 0;
    let mut show = |state: &mut State, on: bool, owner: Owner| {
        n += 1;
        let inputs = Some(scene.next(&gpu, n));
        state.show_with(&planes, on.then_some(Generator::Fsr), inputs, owner)
    };
    fn amd(state: &mut State) -> &mut fsrfg::swap::Running {
        state.chain.as_mut().unwrap().amd.as_mut().unwrap()
    }
    for _ in 0..5 { show(&mut state, true, Owner::Amd).unwrap(); }
    let held = amd(&mut state).holds();
    assert!(held.0 && held.1 > 0 && amd(&mut state).enabled);
    amd(&mut state).can_fail();

    PAUSE.store(true, Relaxed);
    for _ in 0..3 {
        show(&mut state, false, Owner::Amd).unwrap();
        assert!(amd(&mut state).enabled, "a refused pause is no pause");
    }
    // Neither another size nor another owner of the window may take anything from it now.
    state.air.settle(&gpu.queue).unwrap();
    let size = state.chain.as_ref().unwrap().size;
    for fault in [&PAUSE, &WAIT] {
        PAUSE.store(false, Relaxed);
        fault.store(true, Relaxed);
        let chain = state.chain.as_mut().unwrap();
        assert!(chain.change(&gpu.device, RENDER, DXGI_FORMAT_R8G8B8A8_UNORM).is_err());
        assert_eq!((chain.size, chain.targets.len()), (size, BUFFERS as usize));
        assert_eq!(amd(&mut state).holds(), held);
        assert!(show(&mut state, false, Owner::Plain).is_err());
        assert_eq!(amd(&mut state).holds(), held);
        assert!(fsrfg::swap::presents());
    }
    // The window goes on showing pictures, and generates again.
    for _ in 0..5 { show(&mut state, true, Owner::Amd).unwrap(); }
    assert_eq!(framegen::shown_for_one(), Some(2.0));

    WAIT.store(false, Relaxed);
    show(&mut state, false, Owner::Amd).unwrap();
    assert!(!amd(&mut state).enabled);
    state.air.settle(&gpu.queue).unwrap();
    state.chain.as_mut().unwrap().change(&gpu.device, RENDER, DXGI_FORMAT_R8G8B8A8_UNORM).unwrap();
    assert_eq!(amd(&mut state).holds(), (false, 0));
    show(&mut state, true, Owner::Amd).unwrap();
    let window = state.chain.as_ref().unwrap().window;
    show(&mut state, false, Owner::Plain).unwrap();
    assert!(!fsrfg::swap::presents());
    drop(state);
    drop(screen);
    // SAFETY: plain queries, and this test's own window.
    unsafe {
        gpu.device.GetDeviceRemovedReason().unwrap();
        windows::Win32::UI::WindowsAndMessaging::DestroyWindow(HWND(window as _)).unwrap();
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{complaints:?}");
}

/// Between two frames the engine waits for the present. By hand that holds it for half a frame, AMD's swap chain shows both on a thread of its own.
#[test]
fn fsr_swap_chain_does_not_hold_the_present_gpu() {
    if !fsrfg::there() {
        println!("FSR FG skipped, runtime absent");
        return;
    }
    let _serial = crate::d3d::tests::one_at_a_time();
    let gpu = Gpu::get().expect("D3D12");
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let mut scene = Scene::new(&gpu, &textures, OUTPUT);
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures, Box::new(Never), hidden, |_| Vec::new()).unwrap();
    let mut state = lock(&screen.0);
    let took = [Owner::Plain, Owner::Amd].map(|owner| {
        let mut all: Vec<Duration> = (0..60)
            .map(|n| {
                let inputs = scene.next(&gpu, n);
                std::thread::sleep(Duration::from_millis(17));
                let began = Instant::now();
                state.show_with(&[plane(&0x100, 0)], Some(Generator::Fsr), Some(inputs), owner).unwrap();
                began.elapsed()
            })
            .collect();
        assert_eq!(framegen::shown_for_one(), Some(2.0), "{owner:?}");
        all.sort();
        all[30].as_secs_f64() * 1e3
    });
    println!("a present holds for {:.2} ms by hand and {:.2} ms with AMD's swap chain", took[0], took[1]);
    let window = state.chain.as_ref().unwrap().window;
    state.show_with(&[plane(&0x100, 0)], None, None, Owner::Plain).unwrap();
    drop(state);
    drop(screen);
    // SAFETY: this test's own window.
    unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(HWND(window as _)).unwrap() };
    // (By hand it is half of the 16.67 ms every frame here says it took.)
    assert!(took[1] < took[0] / 2.0, "{took:?}");
}
