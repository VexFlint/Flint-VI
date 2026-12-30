// VODKA Continued, 2026-12-28. Beer by Foxhound via larp-more-better v0.8.1.
// Adapted from crates/larp-gpu/src/rrraw for Native. See native/NOTICE.md.
// SPDX-License-Identifier: GPL-3.0-or-later
//! Isolated D3D12 fixture. It does not arm the title or invoke NGX.
use super::*;
use crate::render::dlss::raw::Frame;
use crate::render::rr::raw::{self, Camera, Glass, Passes, Produced, Surface, Trace, Water};

fn camera(jitter: f32) -> Camera {
    let mut words = [0f32; 120];
    for index in [0, 5, 10, 15, 16, 21, 32, 37, 42, 47] {
        words[index] = 1.0;
    }
    words[24] = jitter;
    words[27] = -1.0;
    words[30] = 0.1;
    let bytes = std::array::from_fn(|i| words[i / 4].to_le_bytes()[i % 4]);
    Camera::decode(&bytes).unwrap()
}

#[test]
#[ignore = "requires an isolated D3D12 device"]
fn raw_trace_samples_the_graphics_clock_at_execution() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let gpu = crate::render::testgpu::Gpu::get().expect("D3D12 device");
    let passes = Passes::new(&gpu.device).expect("raw PSOs");
    let mut snapshots = Vec::new();
    for _ in 0..2 {
        gpu.run(|list| {
            let sample = || passes.stamp(&gpu.device, list, &camera(0.0), [640, 360]).unwrap();
            snapshots.push(sample());
            passes.next_frame(list);
            snapshots.push(sample());
        });
    }
    for (snapshot, id) in snapshots.iter().zip([0u32, 1, 1, 2]) {
        let trace = gpu.read_buffer(snapshot, 0, 20);
        assert_eq!(&trace[..4], &id.to_le_bytes());
        assert_eq!(&trace[4..8], &1u32.to_le_bytes());
        assert_eq!(&trace[16..20], &id.to_le_bytes());
    }
}

fn mismatch(result: &ID3D12Resource) -> u32 {
    let mut data = std::ptr::null_mut();
    let read = D3D12_RANGE { Begin: 0, End: 4 };
    // SAFETY: Gpu::run waited for this result's fence before returning.
    unsafe {
        result
            .Map(0, Some(&read), Some(&mut data))
            .expect("stamp readback");
        assert!(!data.is_null());
        let value = data.cast::<u32>().read_unaligned();
        result.Unmap(0, Some(&D3D12_RANGE::default()));
        value
    }
}

fn first_byte_at_center(gpu: &Gpu, texture: &ID3D12Resource, [w, h]: [u32; 2]) -> u8 {
    let dest = crate::render::testgpu::committed(
        &gpu.device,
        D3D12_HEAP_TYPE_READBACK,
        256,
        D3D12_RESOURCE_FLAG_NONE,
    );
    let (x, y) = (w / 2, h / 2);
    let area = D3D12_BOX {
        left: x,
        top: y,
        front: 0,
        right: x + 1,
        bottom: y + 1,
        back: 1,
    };
    // SAFETY: borrow both resources until the isolated queue finishes.
    // One texel goes to a padded readback row.
    unsafe {
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(texture),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            ..Default::default()
        };
        let into = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&dest),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: texture.GetDesc().Format,
                        Width: 1,
                        Height: 1,
                        Depth: 1,
                        RowPitch: 256,
                    },
                },
            },
        };
        gpu.run(|list| list.CopyTextureRegion(&into, 0, 0, 0, &from, Some(&area)));
        let mut data = std::ptr::null_mut();
        dest.Map(0, Some(&D3D12_RANGE { Begin: 0, End: 1 }), Some(&mut data))
            .unwrap();
        assert!(!data.is_null());
        let byte = data.cast::<u8>().read();
        dest.Unmap(0, Some(&D3D12_RANGE::default()));
        byte
    }
}

#[test]
#[ignore = "requires an isolated D3D12 device"]
fn an_in_place_indirect_cull_can_be_resolved_before_the_fence() {
    use super::super::sheet::fill_texture;
    let _card_test = crate::d3d::tests::one_at_a_time();
    let gpu = Gpu::get().expect("D3D12 device");
    let device = &gpu.device;
    let textures = Textures::new(device).unwrap();
    let passes = Passes::new(device).unwrap();
    let size = [32, 32];
    let shape = shape(size, 42, TARGET | UNORDERED);
    let make = || {
        let id = api::plain(shape, 0);
        Surface::checked(id, textures.of(id, &shape).unwrap(), None, true).unwrap()
    };
    let source = make();
    let after = make();
    let args = crate::render::testgpu::committed(
        device, D3D12_HEAP_TYPE_DEFAULT, 24, D3D12_RESOURCE_FLAG_NONE,
    );
    let bytes: Vec<_> = [0u32, 1, 1, 1, 1, 1].into_iter().flat_map(u32::to_le_bytes).collect();
    gpu.write_buffer(&args, 0, &bytes);
    for (offset, expected) in [(0, 3), (12, 9)] {
        let state = raw::State::default();
        let frame = Frame::now(5);
        let mut flight = dlss::raw::Flight::default();
        let mut resolved = None;
        gpu.run(|list| {
            fill_texture(device, list, &source.tex, [3.0; 4]);
            fill_texture(device, list, &after.tex, [9.0; 4]);
            let no_copy = |_: Surface| panic!("copy before verifying producer");
            state.cull(frame, size, &flight.ticket, false, Some(source.clone()), no_copy).unwrap();
            state.note(frame, size, |seen| {
                seen.rays.set(None, Some(Produced {
                    ticket: flight.ticket.clone(),
                    data: raw::Rays { source: source.clone(), culled: None },
                }));
            });
            let other = Arc::new(dlss::raw::Ticket::default());
            assert!(state.cull(frame, size, &other, true, Some(source.clone()), no_copy).is_err());
            assert!(state.cull(frame, size, &flight.ticket, false, Some(after.clone()), no_copy).is_err());
            let gate = passes.predicate(device, list, &args, offset).unwrap();
            let common = D3D12_RESOURCE_STATE_COMMON;
            let dst = D3D12_RESOURCE_STATE_COPY_DEST;
            let src = D3D12_RESOURCE_STATE_COPY_SOURCE;
            raw::transition(list, &source.tex.resource, common, dst);
            raw::transition(list, &after.tex.resource, common, src);
            gate.when_nonempty(list, || {
                // SAFETY: both resources have the same shape and live through the fence.
                unsafe { list.CopyResource(&source.tex.resource, &after.tex.resource) }
            });
            raw::transition(list, &source.tex.resource, dst, common);
            raw::transition(list, &after.tex.resource, src, common);
            state.cull(frame, size, &flight.ticket, false, Some(source.clone()), |s| s.snapshot(device, list).ok()).unwrap();
            let rays = state.take_rays(frame, size, None).unwrap().unwrap();
            assert!(rays.ordered(&flight.ticket, false));
            assert_eq!(gate.ticket.ran(), None);
            resolved = rays.data.culled;
            flight.predicates.push(gate);
        });
        flight.complete();
        assert_eq!(flight.predicates[0].ticket.ran(), Some(offset != 0));
        assert_eq!(first_byte_at_center(&gpu, &after.tex.resource, size), 9);
        assert_eq!(first_byte_at_center(&gpu, &source.tex.resource, size), expected);
        assert_eq!(first_byte_at_center(&gpu, &resolved.unwrap().resource, size), expected);
    }
    for surface in [source, after] {
        assert_eq!(crate::render::objects::tests::call!(surface.object, 0x10), 0);
    }
}

#[test]
#[ignore = "requires an isolated D3D12 device"]
fn raw_guides_preserve_depth_and_reject_mismatched_gpu_stamps() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    use super::super::sheet::fill_texture;
    let gpu = Gpu::get().expect("D3D12 device");
    let device = &gpu.device;
    let space = Arc::new(Space::new(device).expect("space"));
    let textures = Arc::new(Textures::new(device).expect("textures"));
    let tables = Arc::new(space.near(WORDS + 16 * PIECE).expect("tables"));
    let files = Files::new(device).expect("files");
    let views = Views::new(device, space, textures.clone(), tables, files).expect("views");
    let first = Views::ring_slot(views.blocks.take(), 0);
    let size = [643, 361];
    let base = raw::empty_guides(device, size);
    let passes = Passes::new(device).expect("raw PSOs");
    let targets = [34, 42, 28, 41, 17, 61, 61, 40].map(|format| {
        let shape = shape(size, format, if format == 40 { DEPTH } else { TARGET });
        let id = api::plain(shape, 0);
        (id, textures.of(id, &shape).expect("surface"))
    });
    gpu.run(|list| {
        for (i, (_, texture)) in targets.iter().enumerate() {
            let level = match i {
                5 | 7 => 0.25,
                6 => 0.75,
                _ => 0.0,
            };
            fill_texture(device, list, texture, [level; 4]);
        }
    });
    let depth_id = targets[7].0;
    let depth = textures.get(depth_id).unwrap();
    let scene_depth = Surface::checked(depth_id, depth.clone(), None, false).expect("scene depth");
    for (sample_jitter, crossed_present, early, expected) in
        [(0.0, false, false, 0), (0.25, false, false, 1), (0.0, true, false, 1), (0.0, false, true, 0)]
    {
        let mut converted = None;
        gpu.run(|list| {
            // SAFETY: the heaps and all reserved descriptors live through this fence.
            unsafe { list.SetDescriptorHeaps(&views.heaps()) };
            let ticket = Arc::new(dlss::raw::Ticket::default());
            let frame = Frame::now(2);
            let context = raw::Context { device, views: &views, frame };
            let snapshot = |index: usize| {
                let (object, tex) = &targets[index];
                Surface::checked(*object, tex.clone(), None, false)
                    .unwrap()
                    .snapshot(device, list)
                    .unwrap()
            };
            let distance = snapshot(0);
            let owners = snapshot(1);
            let water = Water {
                surface: snapshot(2),
                depth: snapshot(3),
                hit: distance.clone(),
                bias: 0.0,
            };
            let glass = Glass {
                layer: snapshot(4),
                hit: distance.clone(),
                owners: owners.clone(),
            };
            let stamp = passes.stamp(device, list, &camera(sample_jitter), size).unwrap();
            if crossed_present {
                passes.next_frame(list);
            }
            let trace = Trace {
                depth: scene_depth.clone(),
                camera: camera(0.0),
                distance,
                owners: owners.clone(),
                stamp,
            };
            let state = raw::State::default();
            state.note(Frame::now(if early { 1 } else { 2 }), size, |seen| {
                seen.traces.push(Produced {
                    ticket: ticket.clone(),
                    data: trace,
                });
            });
            state.note(frame, size, |seen| {
                seen.energy.set(None, Some(ticket.clone()));
                seen.material.set(None, Some(ticket.clone()));
                seen.owners.set(None, Some(Produced {
                    ticket: ticket.clone(),
                    data: owners,
                }));
                seen.water.set(None, Some(Produced {
                    ticket: ticket.clone(),
                    data: water,
                }));
                seen.glass.set(None, Some(Produced {
                    ticket: ticket.clone(),
                    data: glass,
                }));
            });
            let request = rr::Request {
                size,
                output: [960, 540],
                reset: false,
                jitter: [0.0; 2],
            };
            let convert = |request, depth| {
                state.convert(
                    &passes,
                    &context,
                    list,
                    first,
                    request,
                    depth,
                    [
                        Some(&targets[5].1),
                        (expected == 0).then_some(&targets[6].1),
                    ],
                    &base,
                    &ticket,
                )
            };
            assert!(
                convert(
                    rr::Request {
                        jitter: [1.0, 0.0],
                        ..request
                    },
                    &depth
                )
                .is_err()
            );
            assert!(convert(request, &targets[3].1).is_err());
            converted = Some(convert(request, &depth).unwrap());
        });
        let guides = converted.unwrap();
        let guide = guides.raw.as_ref().unwrap();
        assert_eq!(mismatch(&guide.mismatch), expected);
        // SAFETY: the returned guide retains its own typed mask.
        assert_eq!(unsafe { guide.reactive.GetDesc() }.Format.0, 61);
        assert_eq!(
            first_byte_at_center(&gpu, &guide.reactive, size),
            if expected == 0 { 191 } else { 64 }
        );
        assert!(
            guide
                .matrices
                .iter()
                .flatten()
                .flatten()
                .all(|v| v.is_finite())
        );
        assert!(!guide.evaluated.load(std::sync::atomic::Ordering::Acquire));
        let warnings = gpu.complaints();
        assert!(warnings.is_empty(), "{}", warnings.join(" | "));
    }
    for (object, _) in targets {
        assert_eq!(crate::render::objects::tests::call!(object, 0x10), 0);
    }
}
