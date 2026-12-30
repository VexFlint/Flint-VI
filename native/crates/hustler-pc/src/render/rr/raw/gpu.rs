// VODKA Continued, 2026-12-28. Beer by Foxhound via larp-more-better v0.8.1.
// Adapted from crates/larp-gpu/src/rrraw for Native. See native/NOTICE.md.
// SPDX-License-Identifier: GPL-3.0-or-later
//! The same passes and register order as Normal's rrraw::energy, distance,
//! layers and guides. All private inputs survive on their producer and
//! consumer lists even when a different view replaces the CPU cache entry.
use super::*;
use crate::render::decode::{BufferView, Form};
use crate::render::pack::rr_raw::KEEP;
use crate::render::sheet;

const GLASS_AT: u32 = 8 + 9;
// Keep the fifth glass UAV slot reserved so the mask table stays at its original offset.
const MASK_AT: u32 = GLASS_AT + 4 + 5;
pub(in crate::render) const DESCRIPTORS: u32 = MASK_AT + 4;

pub(in crate::render) enum Source {
    Opaque {
        rays: Frozen,
        scales: u64,
        frame: u64,
    },
    Layer {
        water: bool,
    },
}

impl Passes {
    pub fn resolve(
        &self,
        views: &Views,
        list: &List,
        first: u32,
        [w, h]: Size,
        reads: &[Surface],
        outputs: &[Surface; 2],
        source: &Source,
    ) -> Result<()> {
        let texture = |i, surface: &Surface| {
            views
                .texture(first + i, &surface.tex.resource, Some(&surface.view), false)
        };
        let distinct = outputs[0].tex.id != outputs[1].tex.id;
        let (pass, words, tile, slot) = match source {
            Source::Opaque {
                rays,
                scales,
                frame,
            } => {
                let [samples, material, exposure] = reads else {
                    return Err("Missing raw energy inputs.");
                };
                texture(0, samples);
                rays.bind(views, first + 1);
                texture(2, material);
                texture(3, exposure);
                let raw = |address, count| BufferView {
                    unordered: false,
                    form: Form::Raw,
                    address,
                    count,
                    shift: 0,
                    stride: 1,
                };
                if !views.buffer(first + 4, &raw(*scales, 2))
                    || !views.buffer(first + 5, &raw(*frame, 0x194 / 4))
                {
                    return Err("The raw energy constants have no GPU backing.");
                }
                // The compiled siblings and the color passes must use one mask.
                // The boot default (4) keeps all samples at their original rate.
                let code = KEEP & 7;
                let flags = 3
                    | (u32::from(matches!(code, 5 | 6)) << 2)
                    | (u32::from(code == 7) << 3)
                    | (u32::from(distinct) << 5);
                let rate = if (1..=3).contains(&code) {
                    4.0 / f32::from(code)
                } else {
                    1.0
                };
                let words = [
                    flags,
                    0,
                    0,
                    0,
                    0,
                    0,
                    4,
                    0.1f32.to_bits(),
                    rate.to_bits(),
                    w,
                    h,
                    0,
                ];
                (&self.energy, words, 16, 6)
            }
            Source::Layer { water } => {
                let [samples, owners] = reads else {
                    return Err("Missing layer samples or owners.");
                };
                texture(0, samples);
                texture(1, owners);
                let mut words = [0; 12];
                let code = (KEEP >> if *water { 8 } else { 4 }) & 7;
                words[..4].copy_from_slice(&[
                    w,
                    h,
                    u32::from(code),
                    u32::from(*water) | (u32::from(distinct) << 2),
                ]);
                (&self.layers, words, 8, 2)
            }
        };
        for (i, target) in outputs.iter().enumerate() {
            views.texture(
                first + slot + i as u32,
                &target.tex.resource,
                Some(&target.view),
                true,
            );
        }
        let targets = outputs.each_ref().map(|s| &s.tex.resource);
        let write = |begin| {
            if distinct {
                layouts::writable(list, &targets, begin);
            } else {
                layouts::writable(list, &[targets[0]], begin);
            }
        };
        write(true);
        let count = if matches!(source, Source::Opaque { .. }) {
            12
        } else {
            4
        };
        run(pass, views, list, first, &words[..count], [w, h], tile);
        write(false);
        Ok(())
    }
}

fn reserve(device: &ID3D12Device, count: u64) -> Result<Resource> {
    sheet::buffer(device, count * 4, D3D12_HEAP_TYPE_DEFAULT)
        .map_err(|_| "Cannot allocate the raw trace constants.")
}

fn write<const N: usize>(list: &List, buffer: &Resource, data: [u32; N]) {
    transition(
        list,
        buffer,
        D3D12_RESOURCE_STATE_COMMON,
        D3D12_RESOURCE_STATE_COPY_DEST,
    );
    // SAFETY: each write addresses a distinct dword of a buffer in COPY_DEST.
    unsafe {
        let base = buffer.GetGPUVirtualAddress();
        let writes: [_; N] = std::array::from_fn(|i| D3D12_WRITEBUFFERIMMEDIATE_PARAMETER {
            Dest: base + (4 * i) as u64,
            Value: data[i],
        });
        list.WriteBufferImmediate(N as u32, writes.as_ptr(), None);
    }
    transition(
        list,
        buffer,
        D3D12_RESOURCE_STATE_COPY_DEST,
        D3D12_RESOURCE_STATE_COMMON,
    );
}

impl Passes {
    // Only the graphics queue touches this clock. Like Normal's hit::mark_boot_on,
    // sample it when the trace executes, even if recording ran a frame ahead.
    pub fn next_frame(&self, list: &List) {
        let next = self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        write(list, &self.clock, [next]);
    }

    pub fn stamp(&self, device: &ID3D12Device, list: &List, camera: &Camera, size: Size) -> Result<Resource> {
        let mut payload = [0; 21];
        let [x, y] = camera.pixels(size).map(f32::to_bits);
        payload[1..4].copy_from_slice(&[1, x, y]);
        payload[5..17].copy_from_slice(&camera.words());
        payload[17] = camera.depth_bias();
        let stamp = reserve(device, payload.len() as u64)?;
        write(list, &stamp, payload);
        let common = D3D12_RESOURCE_STATE_COMMON;
        let src = D3D12_RESOURCE_STATE_COPY_SOURCE;
        let dst = D3D12_RESOURCE_STATE_COPY_DEST;
        transition(list, &self.clock, common, src);
        transition(list, &stamp, common, dst);
        // SAFETY: the clock holds a dword and the private stamp holds 21.
        // The boot distance shader checks both ends of the trace header.
        unsafe {
            list.CopyBufferRegion(&stamp, 0, &self.clock, 0, 4);
            list.CopyBufferRegion(&stamp, 16, &self.clock, 0, 4);
        }
        transition(list, &stamp, dst, common);
        transition(list, &self.clock, src, common);
        Ok(stamp)
    }
}

struct Inputs {
    trace: Trace,
    water: Option<(Water, Frozen)>,
    glass: Option<Glass>,
}

pub(super) struct Lease {
    _inputs: Inputs,
    _clock: Resource,
    _bias: Option<Resource>,
    _mismatch: Resource,
    _masks: [Option<Arc<Tex>>; 2],
}

impl State {
    fn inputs(
        &self,
        depth: &Arc<Tex>,
        request: Request,
        now: Frame,
        consumer: &Ticket,
    ) -> Result<Inputs> {
        let frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
        let (_, _, seen) = frames
            .iter()
            .find(|(f, s, _)| *f == now && *s == request.size)
            .ok_or("No raw reflection producers for this frame.")?;
        if ![seen.material.get()?, seen.energy.get()?]
            .into_iter()
            .all(|t| t.is_some_and(|t| t.precedes(consumer, false)))
        {
            return Err("The raw material and energy passes have not reached the graphics queue.");
        }
        // Like Normal's boot_trace_camera, allow recording just ahead of a
        // present. The distance pass still checks the actual GPU clock.
        let trace = frames
            .iter()
            .filter(|(frame, size, _)| now.accepts(*frame) && *size == request.size)
            .filter_map(|(frame, _, view)| {
                view.traces.iter().rev().find(|t| {
                    Arc::ptr_eq(&t.data.depth.tex, depth)
                        && t.data.camera.matches(request.size, request.jitter)
                        && t.ordered(consumer, false)
                }).map(|trace| (frame.present, trace))
            })
            .max_by_key(|(present, _)| *present)
            .map(|(_, trace)| trace)
            .ok_or("No raw trace matches the current depth, jitter and queue.")?;
        let water = match (seen.water.get()?, seen.owners.get()?) {
            (Some(water), Some(owners))
                if water.ordered(consumer, false) && owners.ordered(consumer, false) =>
            {
                Some((water.data.clone(), owners.data.clone()))
            }
            (None, None) => None,
            _ => return Err("The raw water surface and owners are incomplete."),
        };
        let glass = match seen.glass.get()? {
            Some(layer) if layer.ordered(consumer, false) => Some(layer.data.clone()),
            Some(_) => return Err("The glass layer has not reached the graphics queue."),
            None => None,
        };
        Ok(Inputs {
            trace: trace.data.clone(),
            water,
            glass,
        })
    }

    pub fn convert(
        &self,
        passes: &Passes,
        r: &Context<'_>,
        list: &List,
        first: u32,
        request: Request,
        depth: &Arc<Tex>,
        masks: [Option<&Arc<Tex>>; 2],
        base: &Guides,
        consumer: &Ticket,
    ) -> Result<Arc<Guides>> {
        let frame = r.frame;
        let [w, h] = request.size;
        if request.size != base.size || request.size.contains(&0) {
            return Err("The converted guide extent does not match this view.");
        }
        let inputs = self.inputs(depth, request, frame, consumer)?;
        let trace = &inputs.trace;
        if !trace.depth.current(&r.views.textures) {
            return Err("The raw trace depth was recycled.");
        }
        let camera = trace.camera;
        let matrices = camera.matrices().ok_or("The raw camera is invalid.")?;
        let mask_view = |texture: Option<&Arc<Tex>>| -> Result<Option<[u32; 10]>> {
            let Some(t) = texture else { return Ok(None) };
            if !super::super::flat(t)
                || t.title.width < u64::from(w)
                || t.title.height < h
                || t.id == depth.id
            {
                return Err("The raw reactive mask does not match the current view.");
            }
            let format = match t.format {
                60 => 61,
                f @ (41 | 54 | 56 | 61) => f,
                _ => return Err("Unsupported raw reactive mask format."),
            };
            Ok(Some(srv(format)))
        };
        let views = [mask_view(masks[0])?, mask_view(masks[1])?];
        let reactive = texture(r.device, request.size, DXGI_FORMAT_R8_UNORM, true)?;
        let hit = texture(r.device, request.size, DXGI_FORMAT_R16_FLOAT, true)?;
        let mismatch = sheet::buffer(r.device, 4, D3D12_HEAP_TYPE_DEFAULT)
            .map_err(|_| "No GPU stamp result.")?;
        let read = sheet::buffer(r.device, 4, D3D12_HEAP_TYPE_READBACK)
            .map_err(|_| "No stamp readback.")?;
        let clock = passes.clock.clone();
        let bias = inputs
            .water
            .as_ref()
            .map(|_| reserve(r.device, 1))
            .transpose()?;
        // Reserve everything before recording the first command. A later
        // allocation failure would otherwise retire already referenced buffers.
        if let (Some((water, _)), Some(bias)) = (&inputs.water, &bias) {
            // Water can outlive the title's original frame constant buffer.
            write(list, bias, [water.bias.to_bits()]);
        }

        let [diffuse, specular, normals, _] = &base.resources;
        let depth = &depth.resource;
        let depth_view = srv(trace.depth.view[0]);
        let bind_buffer = |at, resource: &Resource, count| {
            // D3D12_BUFFER_SRV is aligned to eight bytes inside the SRV union.
            let view = [
                39,
                1,
                D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                0,
                0,
                0,
                count,
                0,
                D3D12_BUFFER_SRV_FLAG_RAW.0 as u32,
                0,
            ];
            r.views.texture(at, resource, Some(&view), false);
        };
        let bind_output = |at, target: &Resource| r.views.texture(at, target, None, true);
        r.views.texture(first, normals, None, false);
        trace.distance.bind(r.views, first + 1);
        trace.owners.bind(r.views, first + 2);
        r.views.texture(first + 3, depth, Some(&depth_view), false);
        bind_buffer(first + 4, &trace.stamp, 21);
        bind_buffer(first + 5, &clock, 1);
        bind_output(first + 6, &hit);
        // Typed RWBuffer<uint>, one element. This is a UAV, not a raw SRV.
        r.views.texture(
            first + 7,
            &mismatch,
            Some(&[42, 1, 0, 0, 1, 0, 0, 0, 0, 0]),
            true,
        );

        let mut distances = [0; 20];
        distances[..4].copy_from_slice(&[w, h, w | (1 << 31), h]);
        distances[4..16].copy_from_slice(&camera.words());
        distances[16] = camera.depth_bias();
        distances[17..19].copy_from_slice(&request.jitter.map(f32::to_bits));
        distances[19] = frame.present as u32;
        layouts::writable(list, &[&hit], true);
        transition(
            list,
            &mismatch,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        );
        transition(list, &clock, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        run(
            &passes.distance,
            r.views,
            list,
            first,
            &distances,
            request.size,
            8,
        );
        transition(list, &clock, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COMMON);
        transition(
            list,
            &mismatch,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        // SAFETY: the shared distance pass wrote one dword. The readback
        // belongs to this list and is mapped only once its fence completes.
        unsafe { list.CopyBufferRegion(&read, 0, &mismatch, 0, 4) };
        layouts::writable(list, &[&hit], false);
        if let (Some((water, owners)), Some(bias)) = (&inputs.water, &bias) {
            let at = first + 8;
            water.surface.bind(r.views, at);
            water.depth.bind(r.views, at + 1);
            r.views.texture(at + 2, depth, Some(&depth_view), false);
            water.hit.bind(r.views, at + 3);
            owners.bind(r.views, at + 4);
            bind_buffer(at + 5, bias, 1);
            let targets = [specular, normals, &hit];
            for (i, target) in targets.iter().enumerate() {
                bind_output(at + 6 + i as u32, target);
            }
            let mut args = [0; 18];
            args[..2].copy_from_slice(&request.size);
            args[4..16].copy_from_slice(&camera.words());
            args[15] = 3; // GPU bias at byte zero and a validated owner texture.
            args[16..].copy_from_slice(&request.size);
            layouts::writable(list, &targets, true);
            run(&passes.water, r.views, list, at, &args, request.size, 8);
            layouts::writable(list, &targets, false);
        }
        if let Some(glass) = &inputs.glass {
            let at = first + GLASS_AT;
            glass.layer.bind(r.views, at);
            r.views.texture(at + 1, depth, Some(&depth_view), false);
            glass.hit.bind(r.views, at + 2);
            glass.owners.bind(r.views, at + 3);
            // Native has no raw specular motion pass. Diffuse occupies u3.
            let targets = [specular, normals, &hit, diffuse];
            for (i, target) in targets.iter().enumerate() {
                bind_output(at + 4 + i as u32, target);
            }
            let mut args = [0; 20];
            args[..4].copy_from_slice(&[w, h, w, h]);
            args[4..16].copy_from_slice(&camera.words());
            args[16] = 1;
            layouts::writable(list, &targets, true);
            run(&passes.glass, r.views, list, at, &args, request.size, 8);
            layouts::writable(list, &targets, false);
        }
        let at = first + MASK_AT;
        r.views.texture(at, &base.resources[3], None, false);
        for (i, (texture, view)) in masks.iter().zip(&views).enumerate() {
            let slot = at + i as u32 + 1;
            if let (Some(texture), Some(view)) = (texture, view) {
                r.views.texture(slot, &texture.resource, Some(view), false);
            } else {
                r.views.null(slot, 4);
            }
        }
        bind_output(at + 3, &reactive);
        let args = [
            w,
            h,
            u32::from(masks[0].is_some()),
            u32::from(masks[1].is_some()),
        ];
        layouts::writable(list, &[&reactive], true);
        run(&passes.mask, r.views, list, at, &args, request.size, 8);
        layouts::writable(list, &[&reactive], false);
        let lease = Lease {
            _inputs: inputs,
            _clock: clock,
            _bias: bias,
            _mismatch: mismatch,
            _masks: masks.map(|t| t.cloned()),
        };
        let raw = Guide {
            hit,
            matrices,
            reactive,
            frame,
            mismatch: read,
            evaluated: Default::default(),
            _lease: lease,
        };
        Ok(Arc::new(Guides {
            size: base.size,
            resources: base.resources.clone(),
            raw: Some(raw),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::Interface;

    #[test]
    fn glass_root_table_ends_before_the_reactive_mask() {
        let code = include_bytes!(concat!(env!("OUT_DIR"), "/rr_raw_glass.dxil"));
        let mut reader: Option<ID3D12VersionedRootSignatureDeserializer> = None;
        // SAFETY: the embedded shader and reader outlive the description. Check the
        // parameter type and counts before accessing the table and both ranges.
        unsafe {
            D3D12CreateVersionedRootSignatureDeserializer(
                code.as_ptr().cast(),
                code.len(),
                &ID3D12VersionedRootSignatureDeserializer::IID,
                (&raw mut reader).cast(),
            ).unwrap();
            let reader = reader.unwrap();
            let root = reader.GetRootSignatureDescAtVersion(D3D_ROOT_SIGNATURE_VERSION_1_1).unwrap();
            let desc = &(*root).Anonymous.Desc_1_1;
            assert_eq!(desc.NumParameters, 2);
            let table = &*desc.pParameters.add(1);
            assert_eq!(table.ParameterType, D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE);
            let ranges = table.Anonymous.DescriptorTable;
            assert_eq!(ranges.NumDescriptorRanges, 2);
            let reads = &*ranges.pDescriptorRanges;
            let writes = &*ranges.pDescriptorRanges.add(1);
            assert_eq!(reads.RangeType, D3D12_DESCRIPTOR_RANGE_TYPE_SRV);
            assert_eq!(writes.RangeType, D3D12_DESCRIPTOR_RANGE_TYPE_UAV);
            assert_eq!((reads.NumDescriptors, writes.NumDescriptors), (4, 4));
            let next = GLASS_AT + reads.NumDescriptors + writes.NumDescriptors;
            assert_eq!(next, 25);
            assert_eq!(next + 1, MASK_AT);
            assert_eq!((GLASS_AT, MASK_AT, DESCRIPTORS), (17, 26, 30));
        }
    }
}
