// VODKA Continued, 2026-12-28. Port Neural Rendering controls by amazedturnip via skuzadev to Sinkleberg's #445.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Exercise the installed feature, including GPU output and explicit teardown.
use super::*;
use crate::render::{
    dlss,
    testgpu::{self, Gpu},
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory4};
use windows::core::Interface;

const SIZE: [u32; 2] = [1280, 720];
const COLOR: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

fn texture(gpu: &Gpu, format: DXGI_FORMAT, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: SIZE[0].into(),
        Height: SIZE[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    framegen::texture(&gpu.device, &desc, state).unwrap()
}

fn location(
    resource: &ID3D12Resource,
    buffer: Option<(DXGI_FORMAT, u32)>,
) -> D3D12_TEXTURE_COPY_LOCATION {
    // SAFETY: the caller keeps both resources alive through execution. The
    // widths below give 256-byte aligned pitches for both formats.
    let mut loc = D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(resource) },
        ..Default::default()
    };
    if let Some((format, pitch)) = buffer {
        loc.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        loc.Anonymous.PlacedFootprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: 0,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                Format: format,
                Width: SIZE[0],
                Height: SIZE[1],
                Depth: 1,
                RowPitch: pitch,
            },
        };
    } else {
        loc.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    }
    loc
}

fn upload(gpu: &Gpu, format: DXGI_FORMAT, bytes: &[u8]) -> ID3D12Resource {
    let dst = texture(gpu, format, D3D12_RESOURCE_STATE_COPY_DEST);
    let src = testgpu::committed(
        &gpu.device,
        D3D12_HEAP_TYPE_UPLOAD,
        bytes.len() as u64,
        D3D12_RESOURCE_FLAG_NONE,
    );
    // SAFETY: full resource uploads, mapped only before execution.
    unsafe {
        let mut mapped = std::ptr::null_mut();
        src.Map(0, None, Some(&mut mapped)).unwrap();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.cast(), bytes.len());
        src.Unmap(0, None);
        gpu.run(|list| {
            let pitch = bytes.len() as u32 / SIZE[1];
            list.CopyTextureRegion(
                &location(&dst, None),
                0,
                0,
                0,
                &location(&src, Some((format, pitch))),
                None,
            );
            list.ResourceBarrier(&[transition(&dst, D3D12_RESOURCE_STATE_COPY_DEST, READ)]);
        });
    }
    dst
}

fn landmark(dst: &ID3D12Resource) -> i32 {
    // SAFETY: the copy fence passed in Gpu::run. Check every channel for
    // half-float infinity or NaN before reading the center scanline.
    unsafe {
        let mut mapped = std::ptr::null_mut();
        dst.Map(0, None, Some(&mut mapped)).unwrap();
        let [width, height] = SIZE.map(|x| x as usize);
        let pixels = std::slice::from_raw_parts(mapped.cast::<[u16; 4]>(), width * height);
        assert!(
            pixels.iter().flatten().all(|h| h & 0x7c00 != 0x7c00),
            "nonfinite output"
        );
        let row = &pixels[width * (height / 2)..][..width];
        assert!((0x2800..0x3800).contains(&row[width / 4][0]));
        assert!((0x3800..=0x4000).contains(&row[3 * width / 4][0]));
        let x = row
            .iter()
            .enumerate()
            .skip(width / 4)
            .find(|(_, rgba)| rgba[0] >= 0x3800)
            .unwrap()
            .0;
        dst.Unmap(0, None);
        x as i32
    }
}

#[test]
fn feature_15_moves_the_landmark() {
    if !installed() {
        eprintln!("skipped: nvngx_latewarp.dll not installed");
        return;
    }
    let _guard = crate::d3d::tests::one_at_a_time();
    // Keep process-global NGX, the chosen upscaler and the debug layer
    // independent of the other device and settings tests.
    const CHILD: &str = "HUSTLER_TEST_LATEWARP";
    if std::env::var_os(CHILD).is_none() {
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "render::framewarp::gpu_tests::feature_15_moves_the_landmark",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("LARP_PC_DLSS", "0")
            .env("LARP_FRAME_WARP_INPUT_DELAY_MS", "0")
            .env("LARP_FRAME_WARP_MAX_DEG", "1.9")
            .env("LARP_FRAME_WARP_EDGE_PAD", "96")
            .env("HUSTLER_D3D_DEBUG", "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&run.stdout);
        println!("{log}");
        assert!(
            run.status.success()
                && log.contains("1 passed")
                && log.contains("Feature 15: identity"),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        return;
    }
    let gpu = Gpu::get().expect("D3D12");
    // SAFETY: query the adapter of this device, not the first adapter by name.
    let desc = unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
        let adapter: IDXGIAdapter1 = factory
            .EnumAdapterByLuid(gpu.device.GetAdapterLuid())
            .unwrap();
        adapter.GetDesc1().unwrap()
    };
    println!(
        "adapter: {}",
        String::from_utf16_lossy(&desc.Description).trim_end_matches('\0')
    );
    assert_eq!(desc.VendorId, 0x10de);
    let _ = now_ns();
    enable(true);
    dlss::choose(Some(0.0));
    println!(
        "{}; debug queue: {}",
        dlss::initialize(&gpu.device, true).expect("NGX"),
        gpu.device.cast::<ID3D12InfoQueue>().is_ok()
    );
    assert!(!dlss::there());
    let [width, height] = SIZE;
    let count = width * height;
    let pixels: Vec<u8> = (0..count)
        .flat_map(|i| {
            let c: u16 = if i % width < width / 2 {
                0x3000
            } else {
                0x3c00
            };
            [c, c, c, 0x3c00].into_iter().flat_map(u16::to_le_bytes)
        })
        .collect();
    let color = upload(&gpu, COLOR, &pixels);
    let depth = upload(
        &gpu,
        DXGI_FORMAT_R32_FLOAT,
        &0.25f32.to_le_bytes().repeat(count as usize),
    );
    let out = texture(&gpu, COLOR, WRITE);
    let dst = testgpu::committed(
        &gpu.device,
        D3D12_HEAP_TYPE_READBACK,
        u64::from(count) * 8,
        D3D12_RESOURCE_FLAG_NONE,
    );
    let mut ngx = NgxLatewarpState::new().expect("NGX parameter allocation");
    let view = tests::test_view([0.0; 3], 0.0, 0.0);
    let [still, turned] = [0.0_f64, 1.2].map(|yaw| {
        let next = tests::test_view([0.0; 3], yaw.to_radians(), 0.0);
        gpu.run(|list| {
            assert!(
                ngx.evaluate(
                    list,
                    &color,
                    &depth,
                    &out,
                    SIZE,
                    SIZE,
                    true,
                    yaw == 0.0,
                    &next,
                    &view
                ),
                "Feature 15 yaw {yaw}"
            );
            // SAFETY: complete texture and matching footprint, both live through the fence.
            unsafe {
                list.ResourceBarrier(&[transition(&out, WRITE, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                list.CopyTextureRegion(
                    &location(&dst, Some((COLOR, width * 8))),
                    0,
                    0,
                    0,
                    &location(&out, None),
                    None,
                );
                list.ResourceBarrier(&[transition(&out, D3D12_RESOURCE_STATE_COPY_SOURCE, WRITE)]);
            }
        });
        landmark(&dst)
    });
    // Exercise two simultaneously resident presentation slots, the mirrored
    // crop and the same analytic field used with generation.
    let mut slots = [Slot::default(), Slot::default()];
    let inputs = WarpFrameInputs {
        view,
        consumed: ConsumedInput::default(),
        depth: depth.clone(),
        depth_size: SIZE,
        depth_inverted: true,
        reset: false,
        scale: [1.0; 2],
    };
    let next = tests::test_view([0.0; 3], 1.2_f64.to_radians(), 0.0);
    gpu.run(|list| unsafe {
        list.ResourceBarrier(&[transition(&color, READ, D3D12_RESOURCE_STATE_COMMON)]);
    });
    // The same scene reaches the presenter without a super sampling model.
    let resolve = dlss::resolve::Pass::new(&gpu.device).unwrap();
    let native = texture(&gpu, COLOR, WRITE);
    let given = dlss::Given {
        keep: None, copies: None, scene: None, guides: None, sharpen: None, reactive: None, transparency: None, device: &gpu.device,
        color: &color,
        output: &native,
        depth: &depth,
        motion: &depth,
        exposure: None,
    };
    gpu.run(|list| {
        resolve
            .record(&gpu.device, list, &given, SIZE, SIZE)
            .unwrap();
        // SAFETY: native has been written by the resolve and returns home.
        unsafe { list.ResourceBarrier(&[transition(&native, WRITE, D3D12_RESOURCE_STATE_COMMON)]) };
    });
    for (slot, pad) in slots.iter_mut().zip([0, 96]) {
        // The direct path reads NR's output state. The margin path
        // still checks the engine scene at its original COMMON state.
        let state = if pad == 0 { D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE } else { D3D12_RESOURCE_STATE_COMMON };
        field::Field::ensure(&mut slot.field, &gpu.device, SIZE).unwrap();
        gpu.run(|list| {
            assert!(
                slot.field
                    .as_ref()
                    .unwrap()
                    .record(list, &view, &next, inputs.scale)
            );
            if pad == 0 {
                // SAFETY: the synthetic texture is in COMMON after resolve.
                unsafe { list.ResourceBarrier(&[transition(&native, D3D12_RESOURCE_STATE_COMMON, state)]) };
            }
            let scene = slot
                .evaluate(&gpu.device, None, list, &native, state, COLOR, SIZE, &inputs, &next, pad)
                .expect("presenter warp");
            // SAFETY: matching footprint and output, live through the fence.
            unsafe {
                let rest = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
                if pad == 0 {
                    list.ResourceBarrier(&[transition(&native, state, D3D12_RESOURCE_STATE_COMMON)]);
                }
                list.ResourceBarrier(&[transition(&scene, rest, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                list.CopyTextureRegion(
                    &location(&dst, Some((COLOR, width * 8))),
                    0,
                    0,
                    0,
                    &location(&scene, None),
                    None,
                );
                list.ResourceBarrier(&[transition(&scene, D3D12_RESOURCE_STATE_COPY_SOURCE, rest)]);
            }
        });
        let x = landmark(&dst);
        println!("presenter margin={pad}: x={x}");
        assert!((x - turned).abs() <= 1);
        assert_eq!(slot.ngx.is_none(), pad > 0, "padded path must actually run");
    }
    drop(slots);
    assert!(ngx.release(), "ReleaseFeature and DestroyParameters");
    println!(
        "Feature 15: identity x={still}, yaw 1.2 deg x={turned}, shift={} px, released",
        turned - still
    );
    assert!((still - width as i32 / 2).abs() <= 1);
    let expected = 1.2_f64.to_radians().tan() * f64::from(width) * 0.5;
    assert!((f64::from(still - turned) - expected).abs() < 2.0);
    // Provide a newer validated view after the frame's latch. This exercises
    // prediction, actual Air ownership, composition, and single-plane gating.
    crate::render::screen::tests::check_warp(&gpu, SIZE, || {
        let mut c = snapshot_consumed();
        c.frame_ns = c.frame_ns.saturating_sub(1_000_000);
        let before = ConsumedInput {
            frame_ns: c.frame_ns.saturating_sub(16_000_000),
            ..c
        };
        let later = ConsumedInput {
            frame_ns: c.frame_ns + 1,
            mouse_x: 1,
            ..c
        };
        {
            let mut tracker = POSE.lock().unwrap();
            tracker.missed_present();
            tracker.prev_view = Some(view);
            tracker.prev_consumed = Some(before);
        }
        framegen::went(framegen::synthetic(&depth, SIZE, view, c));
        publish_view(Some(next), later);
    });
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{complaints:#?}");
}
