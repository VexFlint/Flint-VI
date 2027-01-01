// SPDX-License-Identifier: GPL-3.0-or-later
// Flint, 2027-01-01. AMD Ray Regeneration for Native, after crates/larp-gpu/src/draw.rs.
//! Finds what AMD's denoiser needs in what the title has bound for its own filter of reflections, and records the pass in front of it.
use super::raw_capture::Capture;
use super::*;
use crate::render::rr::amd::{self, Camera, Inputs, part_of};

// The filter's entries, in dwords as [`super::raw_capture`] has them.
const LENS: (u8, u32) = (1, 8);
const HITS: (u8, u32) = (1, 16);
const RAYS: (u8, u32) = (1, 32);
const DEPTH: (u8, u32) = (1, 56);
const RADIANCE: (u8, u32) = (1, 64);
const VIEW: (u8, u32) = (1, 88);
/// The filter does not read it: it is the picture's own, in the table all passes share.
const MOTION: (u8, u32) = (0, 528);

impl Recorder {
    /// Denoises the reflections the filter `hash` is about to read. `true`: commands were recorded, and the list's compute state is not ours.
    ///
    /// # Safety
    /// See [`Self::begin`]; the arguments of the dispatch were just set.
    pub(super) unsafe fn regenerate(&mut self, pipe: Pipe, made: &Made, hash: u64) -> bool {
        let r = self.shared();
        let frame = r.ends.all();
        // SAFETY: the caller's.
        let found = unsafe { self.reflections(pipe, made, hash, frame) };
        let Some(found) = found.transpose() else { return false };
        let of = match found {
            Ok(of) => of,
            Err(why) => {
                r.rr.amd.told(frame, Err(why));
                return false;
            }
        };
        let list = self.list();
        for tex in of.textures() {
            self.tracker.visit(tex, Range::whole(tex));
        }
        self.tracker.memory();
        self.tracker.emit(&list);
        let first = self.ring_slots(amd::DESCRIPTORS);
        let done = r.rr.amd.record(&r.device, &r.views, &list, first, &of);
        for tex in of.textures() {
            self.tracker.after_visit(tex, Range::whole(tex));
        }
        self.tracker.memory();
        // Other heaps were set meanwhile: nothing of either pipe's arguments is left.
        self.state = 0;
        self.sets.iter_mut().for_each(|set| set.anew(0));
        self.worked = true;
        let keep = &mut self.open.as_mut().expect("a list is open").raw().keep;
        keep.extend(of.textures().map(|tex| Box::new(tex.clone()) as Box<dyn Send + Sync>));
        r.rr.amd.told(frame, done.map(|held| keep.push(held)));
        true
    }

    /// `Ok(None)`: this frame's were denoised already.
    unsafe fn reflections(&mut self, pipe: Pipe, made: &Made, hash: u64, frame: u64) -> Result<Option<Inputs>, String> {
        let r = self.shared();
        // SAFETY: the caller's.
        let mut bound = unsafe { Capture::sized(self, pipe, made, [0; 2]) }.ok_or("the filter has no tables")?;
        let radiance = bound.entry(RADIANCE).and_then(|says| bound.shown(says, false)).ok_or("the reflections are not found")?;
        let lens = bound.words::<{ Camera::LENS }>(LENS).ok_or("the lens constants are not found")?;
        let view = bound.words::<{ Camera::VIEW }>(VIEW).ok_or("the view constants are not found")?;
        if !r.rr.amd.claims(frame, radiance.object, hash, &[&lens[..], &view[..]].concat()) {
            return Ok(None);
        }
        let camera = Camera::of(frame, &lens, &view)?;
        let size = [radiance.tex.title.width as u32, radiance.tex.title.height];
        let writable = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 as u32;
        // (11-11-10 floats, which the last pass writes back into.)
        if radiance.tex.format != 26 || radiance.view[0] != 26 || radiance.tex.flags & writable == 0 {
            return Err(format!("the reflections have format {}", radiance.tex.format));
        }
        if !part_of(camera.full, size) {
            return Err(format!("reflections of {size:?} in a picture of {:?}", camera.full));
        }
        let mut find = |name: &str, entry, size, format| {
            let found = bound.entry(entry).and_then(|says| bound.shown(says, false));
            found.filter(|s| s.matches(size, &[format])).ok_or_else(|| format!("the {name} of the reflections is not found"))
        };
        let hits = find("distance", HITS, size, 34)?;
        let depth = find("depth", DEPTH, size, 41)?;
        let rays = find("ray texture", RAYS, size, 42)?;
        let motion = find("motion", MOTION, camera.full, 34)?;
        let [specular, normals] = r.rr.materials(&r.textures, camera.full, frame).ok_or("the picture's materials are not found")?;
        Ok(Some(Inputs { camera, radiance, hits, depth, motion, rays, normals, specular }))
    }
}
