// VODKA Continued, 2026-12-28. Beer by Foxhound via larp-more-better v0.8.1.
// Adapted from crates/larp-gpu/src/rrraw for Native. See native/NOTICE.md.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/src/commit/b2676aa62d760f406d9b7a07502d420ffcee4076/crates/larp-gpu/src/rrraw.rs
// SPDX-License-Identifier: GPL-3.0-or-later
//! Decode the title's actual descriptor records immediately after binding.
//! Never rely on a title object's address once its resource has been retired.
use super::*;
use crate::render::dlss::raw::{
    ALPHA_RESOLVE, COMPUTE_TRACE, Frame, RESOLVE, Ticket, WATER_RESOLVE,
};
use crate::render::pack::rr_raw::{CULL, MATERIAL, OPAQUE, WATER, WATER_SSR};
use crate::render::rr::raw::{
    self as guides, Camera, Frozen, Glass, Produced, Rays, Surface, Trace, Water,
};

type Slot = (u8, u32);
const FRAME: Slot = (0, 1032);
const DEPTH: Slot = (0, 752);
const RAYS: Slot = (1, 136);
const CULL_RAYS: Slot = (1, 72);
const DRAWN: [Slot; 3] = [(1, 8), (1, 32), (1, 96)];
const COMPUTED: [Slot; 3] = [(1, 16), (1, 32), (1, 88)];
const OWNER: Slot = (1, 40);

fn packed_outputs<T: Clone>(outputs: [Option<T>; 2], layer: bool) -> Result<[T; 2], &'static str> {
    match outputs {
        [Some(a), Some(b)] => Ok([a, b]),
        [Some(one), None] | [None, Some(one)] if layer => Ok([one.clone(), one]),
        _ => Err("Missing packed reflection output."),
    }
}

#[test]
fn a_layer_can_write_one_or_two_packed_outputs() {
    for pair in [[Some(8), None], [None, Some(8)]] {
        assert_eq!(packed_outputs(pair, true), Ok([8, 8]));
        assert!(packed_outputs(pair, false).is_err());
    }
    for layer in [false, true] {
        assert!(packed_outputs::<u8>([None, None], layer).is_err());
        assert_eq!(packed_outputs([Some(7), Some(7)], layer), Ok([7, 7]));
        assert_eq!(packed_outputs([Some(7), Some(8)], layer), Ok([7, 8]));
    }
}

pub(super) fn observed(hash: u64) -> bool {
    matches!(
        hash,
        OPAQUE
            | CULL
            | MATERIAL
            | RESOLVE
            | WATER
            | WATER_SSR
            | WATER_RESOLVE
            | ALPHA_RESOLVE
            | COMPUTE_TRACE
    )
}

pub(super) struct Capture<'a> {
    pub(super) rec: &'a mut Recorder,
    roots: Roots,
    made: &'a Made,
    compute: bool,
    frame: Frame,
    size: [u32; 2],
    list: Arc<Ticket>,
}

impl Recorder {
    /// # Safety
    /// A live engine context, just after binding the specified program.
    pub(super) unsafe fn raw_draw(&mut self, made: &Made) {
        // SAFETY: the caller still owns the draw and its bound tables.
        let Some(mut capture) = (unsafe { Capture::new(self, Pipe::Graphics, made) }) else {
            return;
        };
        let Some([x, y, w, h, ..]) = capture.rec.fixed.viewport.map(|v| v.map(f32::from_bits))
        else {
            return;
        };
        if [x, y] == [0.0; 2] && [w, h] == capture.size.map(|v| v as f32) {
            capture.trace(DRAWN);
        }
    }

    /// # Safety
    /// As for raw_draw, with compute or async roots.
    pub(super) unsafe fn raw_dispatch(
        &mut self,
        pipe: Pipe,
        made: &Made,
        hash: u64,
        condition: Option<&Arc<Ticket>>,
    ) {
        // SAFETY: the dispatch was recorded with these roots and descriptors.
        let Some(mut capture) = (unsafe { Capture::new(self, pipe, made) }) else {
            return;
        };
        if let Err(reason) = capture.dispatch(hash, condition) {
            if let Some(ticket) = condition {
                capture.rec.open.as_mut().unwrap().raw().refused(capture.frame, ticket, reason);
            } else {
                crate::settings::stand_down_raw(reason);
            }
        }
    }
}

impl<'a> Capture<'a> {
    unsafe fn new(rec: &'a mut Recorder, pipe: Pipe, made: &'a Made) -> Option<Self> {
        // SAFETY: the caller's.
        unsafe { Self::sized(rec, pipe, made, raw::size()?) }
    }

    pub(super) unsafe fn sized(rec: &'a mut Recorder, pipe: Pipe, made: &'a Made, size: [u32; 2]) -> Option<Self> {
        let frame = Frame::now(rec.r.ends.all());
        // SAFETY: this context and its root layout are live until the intercepted call returns.
        let roots = unsafe { pipe.roots(rec.ctx) }?;
        let list = rec.open.as_mut()?.raw().ticket.clone();
        Some(Self {
            rec,
            roots,
            made,
            compute: pipe != Pipe::Graphics,
            frame,
            size,
            list,
        })
    }

    fn slot(&mut self, (slot, dwords): Slot, writable: Option<bool>) -> Option<Says> {
        // Normal identifies entries by dword offset. Native's tables contain
        // one 32-byte record per entry. A lookup must belong to this ABI.
        if dwords % 8 != 0 {
            return None;
        }
        let entry = dwords / 8;
        let used = self.made.plan.stages.iter().any(|stage| {
            if let Some(write) = writable {
                let runs = if write { &stage.uavs } else { &stage.srvs };
                runs.iter()
                    .flat_map(|run| &run.views)
                    .any(|(_, v)| (v.slot, v.entry) == (slot, entry))
            } else {
                stage
                    .cbvs
                    .iter()
                    .any(|v| (v.slot, v.entry) == (slot, entry))
            }
        });
        if used { self.entry((slot, dwords)) } else { None }
    }

    /// What is bound there, whether or not this program reads it. Of a place no
    /// program vouches for, the caller checks the size and the format.
    pub(super) fn entry(&mut self, (slot, dwords): Slot) -> Option<Says> {
        let record = self.record((slot, dwords))?;
        // SAFETY: a non-null, live record provided by the engine's root layout.
        unsafe { self.rec.r.views.read(record) }
    }

    pub(super) fn record(&mut self, (slot, dwords): Slot) -> Option<u64> {
        let entry = dwords / 8;
        let table = self.roots.table_at(slot)?;
        // SAFETY: Capture borrows the just-bound tables for this whole call.
        let record = unsafe { self.rec.cell(usize::from(self.compute), table, entry) }.record;
        (record != 0).then_some(record)
    }

    fn surface(
        &mut self,
        slot: Slot,
        write: bool,
        size: [u32; 2],
        formats: &[u32],
    ) -> Option<Surface> {
        let bound = self.slot(slot, Some(write))?;
        self.shown(bound, write).filter(|view| view.matches(size, formats))
    }

    /// The texture a record is of, as it shows it.
    pub(super) fn shown(&mut self, bound: Says, write: bool) -> Option<Surface> {
        let textures = &self.rec.r.textures;
        let (object, shape, desc) = match bound {
            Says::Shader { resource, desc } if !write => {
                let What::Texture { desc: shape, .. } = resource.what()? else {
                    return None;
                };
                (resource.object, shape, desc)
            }
            Says::Unordered { resource, desc } if write => {
                let What::Texture { desc: shape, .. } = resource.what()? else {
                    return None;
                };
                (resource.object, shape, desc)
            }
            Says::Placed {
                unordered,
                resource,
                desc,
            } if unordered == write => {
                if resource[0] == D3D12_RESOURCE_DIMENSION_BUFFER.0 as u32 {
                    return None;
                }
                let address = self.rec.r.space.title_address(u64::from(desc[10]) | (u64::from(desc[11]) << 32));
                let target = textures.target_at(address);
                let copy = textures.copied_at(address);
                if matches!((target, copy), (Some(a), Some(b)) if a != b) {
                    return None;
                }
                // What is there now says itself what it is, as for the title's own views. By the record's word, which can be an
                // older one, [`Textures::fitting`] would take a live texture for another and let it go.
                let object = target.or(copy)?;
                let Some(What::Texture { desc: shape, .. }) = resources::what(object) else { return None };
                (object, shape, Some(desc[..10].try_into().ok()?))
            }
            _ => return None,
        };
        let tex = textures.fitting(object, &shape)?;
        Surface::checked(object, tex, desc, write)
    }

    /// The first words of the bytes bound there, constants or not.
    pub(super) fn words<const N: usize>(&mut self, slot: Slot) -> Option<[u32; N]> {
        let record = self.record(slot)?;
        // SAFETY: a live record of the engine's.
        let (address, len) = unsafe { self.rec.r.views.bytes_shown(record) }?;
        let mut words = [0; N];
        let bytes = size_of_val(&words) as u64;
        // SAFETY: bytes bound to this dispatch, copied into room for as many.
        (address != 0 && len >= bytes && unsafe { self.rec.r.space.read(address, words.as_mut_ptr().cast(), bytes) }).then_some(words)
    }

    fn buffer(&mut self, slot: Slot, len: u32) -> Option<u64> {
        let Says::Constant { address, size } = self.slot(slot, None)? else {
            return None;
        };
        let space = &self.rec.r.space;
        let address = space.title_address(address);
        (address != 0
            && address & 15 == 0
            && size >= len
            && address.checked_add(u64::from(len)).is_some()
            && space.room(address) >= u64::from(len)
            && space.backed(address, u64::from(len)))
        .then_some(address)
    }

    fn constants<const N: usize>(&mut self, slot: Slot) -> Option<[u8; N]> {
        let address = self.buffer(slot, N.try_into().ok()?)?;
        let mut data = [0; N];
        // SAFETY: this is a bound constant block belonging to the current
        // invocation, copied while its records are stable into N bytes.
        unsafe { self.rec.r.space.read(address, data.as_mut_ptr(), N as u64) }.then_some(data)
    }

    fn freeze(&mut self, surface: Surface) -> Option<Frozen> {
        let list = self.rec.list();
        let range = Range::whole(&surface.tex);
        self.rec.tracker.visit(&surface.tex, range);
        self.rec.tracker.memory();
        self.rec.tracker.emit(&list);
        let frozen = surface.snapshot(&self.rec.r.device, &list);
        self.rec.tracker.after_visit(&surface.tex, range);
        let frozen = frozen.ok()?;
        // The cache can be evicted by a resize or new capture before this
        // producer executes. Keep both ends of the copy on the list itself.
        self.rec
            .open
            .as_mut()?
            .raw()
            .keep
            .push(Box::new((surface.tex, frozen.clone())));
        Some(frozen)
    }

    fn trace(&mut self, [hit, words, camera]: [Slot; 3]) -> Option<()> {
        if self.rec.compute_queue {
            return None;
        }
        let depth = self.surface(DEPTH, false, self.size, &[21, 41])?;
        let camera = Camera::decode(&self.constants(camera)?)?;
        let distance = self.surface(hit, false, self.size, &[34])?;
        let owners = self.surface(words, false, self.size, &[42])?;
        let distance = self.freeze(distance)?;
        let owners = self.freeze(owners)?;
        let stamp = raw::passes()?.stamp(
            &self.rec.r.device,
            &self.rec.list(),
            &camera,
            self.size,
        )
        .ok()?;
        let data = Trace {
            depth,
            camera,
            distance,
            owners,
            stamp,
        };
        self.rec
            .open
            .as_mut()?
            .raw()
            .keep
            .push(Box::new(data.clone()));
        let producer = Produced {
            ticket: self.list.clone(),
            data,
        };
        self.rec.r.rr.raw.note(self.frame, self.size, |seen| {
            if seen.traces.len() >= 8 {
                seen.traces.remove(0);
            }
            seen.traces.push(producer);
        });
        Some(())
    }

    fn water(&mut self) -> Option<Water> {
        let surface = self.surface((1, 72), false, self.size, &[28])?;
        let depth = self.surface((1, 24), false, self.size, &[41])?;
        let hit = self.surface((1, 120), true, self.size, &[34])?;
        let constants = self.constants::<0x268>(FRAME)?;
        let bias = f32::from_le_bytes(constants[0x264..].try_into().ok()?);
        if !bias.is_finite() {
            return None;
        }
        Some(Water {
            surface: self.freeze(surface)?,
            depth: self.freeze(depth)?,
            hit: self.freeze(hit)?,
            bias,
        })
    }

    fn glass(&mut self, owners: Surface) -> Option<Glass> {
        let layer = self.surface((0, 936), false, self.size, &[17])?;
        let hit = self.surface((1, 16), false, self.size, &[34])?;
        Some(Glass {
            layer: self.freeze(layer)?,
            hit: self.freeze(hit)?,
            owners: self.freeze(owners)?,
        })
    }

    fn dispatch(&mut self, hash: u64, condition: Option<&Arc<Ticket>>) -> Result<(), &'static str> {
        let frame = self.frame;
        let size = self.size;
        // Inputs precede this command on the list. Only its output depends on
        // the indirect dispatch count, which is known after the queue fence.
        let ticket = condition.unwrap_or(&self.list).clone();
        let r = self.rec.shared();
        match hash {
            OPAQUE => {
                self.rec.open.as_mut().unwrap().raw().opaque.push((frame, ticket.clone()));
                let source = self
                    .surface(RAYS, true, size, &[42])
                    .ok_or("The opaque ray output is missing.")?;
                r.rr.raw.note(frame, size, |seen| {
                    seen.rays.set(condition, Some(Produced {
                        ticket,
                        data: Rays {
                            source,
                            culled: None,
                        },
                    }))
                });
            }
            CULL => {
                let source = self.surface(CULL_RAYS, true, size, &[42]);
                let list = self.list.clone();
                r.rr.raw.cull(frame, size, &list, self.rec.compute_queue, source, |s| self.freeze(s))?;
            }
            MATERIAL => {
                r.rr.raw
                    .note(frame, size, |seen| seen.material.set(condition, Some(ticket)))
            }
            COMPUTE_TRACE => {
                self.trace(COMPUTED);
            }
            RESOLVE => {
                let rays =
                    r.rr.raw
                        .take_rays(frame, size, condition)?
                        .ok_or("The raw resolve has no opaque prepass.")?;
                if !rays.ordered(&self.list, self.rec.compute_queue) {
                    return Err("The ray producer has not reached the resolve queue.");
                }
                let rays = match rays.data.culled {
                    Some(frozen) => frozen,
                    None if rays.data.source.current(&r.textures) => self
                        .freeze(rays.data.source)
                        .ok_or("The opaque rays could not be retained.")?,
                    None => return Err("The ray texture was recycled before the resolve."),
                };
                self.resolve(Some(rays), false)?;
                r.rr.raw
                    .note(frame, size, |seen| seen.energy.set(condition, Some(ticket)));
            }
            WATER | WATER_SSR => {
                let water = self.water().map(|data| Produced { ticket, data });
                r.rr.raw.note(frame, size, |seen| seen.water.set(condition, water));
            }
            WATER_RESOLVE | ALPHA_RESOLVE => {
                let water = hash == WATER_RESOLVE;
                let owner = self
                    .surface(OWNER, false, size, &[42])
                    .ok_or("The reflection layer owners are missing.")?;
                if water {
                    let owners = self.freeze(owner).map(|data| Produced { ticket, data });
                    r.rr.raw.note(frame, size, |seen| seen.owners.set(condition, owners));
                } else {
                    let glass = self.glass(owner).map(|data| Produced { ticket, data });
                    r.rr.raw.note(frame, size, |seen| seen.glass.set(condition, glass));
                }
                self.resolve(None, water)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn resolve(&mut self, rays: Option<Frozen>, water: bool) -> Result<(), &'static str> {
        let size = self.size;
        let passes = raw::passes().ok_or("The raw guide pipelines are unavailable.")?;
        let (samples, out_a, out_b) = if rays.is_some() {
            (48, 120, 136)
        } else {
            (72, 80, 88)
        };
        let formats: &[u32] = if rays.is_some() { &[26] } else { &[26, 10, 2] };
        let mut reads = vec![
            self.surface((1, samples), false, size, formats)
                .ok_or("Missing raw reflection samples.")?,
        ];
        let outputs = packed_outputs(
            [out_a, out_b].map(|slot| self.surface((1, slot), true, size, &[42])),
            rays.is_none(),
        )?;
        let source = if let Some(rays) = rays {
            reads.push(
                self.surface((1, 96), false, size, &[26, 28, 29, 10, 2])
                    .ok_or("Missing reflection material.")?,
            );
            reads.push(
                self.surface((0, 688), false, [1, 1], &[2, 10, 16, 26, 34, 41, 54])
                    .ok_or("Missing reflection exposure.")?,
            );
            let scales = self.buffer((0, 176), 8).ok_or("Missing energy scales.")?;
            let frame = self
                .buffer(FRAME, 0x194)
                .ok_or("Missing reflection frame constants.")?;
            guides::Source::Opaque {
                rays,
                scales,
                frame,
            }
        } else {
            reads.push(
                self.surface(OWNER, false, size, &[42])
                    .ok_or("Missing layer owners.")?,
            );
            guides::Source::Layer { water }
        };
        if reads
            .iter()
            .any(|s| outputs.iter().any(|out| s.tex.id == out.tex.id))
        {
            return Err("A reflection output aliases an input.");
        }
        let list = self.rec.list();
        let count = if outputs[0].tex.id == outputs[1].tex.id { 1 } else { 2 };
        for input in reads.iter().chain(&outputs[..count]) {
            self.rec.tracker.visit(&input.tex, Range::whole(&input.tex));
        }
        self.rec.tracker.memory();
        self.rec.tracker.emit(&list);
        let first = self.rec.ring_slots(8);
        let result = passes.resolve(&self.rec.r.views, &list, first, size, &reads, &outputs, &source);
        for input in reads.iter().chain(&outputs[..count]) {
            self.rec
                .tracker
                .after_visit(&input.tex, Range::whole(&input.tex));
        }
        self.rec.tracker.memory();
        self.rec.sets[1].anew(0);
        self.rec.state = 0;
        self.rec
            .open
            .as_mut()
            .unwrap()
            .raw()
            .keep
            .push(Box::new((reads, outputs, source)));
        result
    }
}
