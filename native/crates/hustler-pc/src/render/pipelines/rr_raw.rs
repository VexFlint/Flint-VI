// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from Normal's raw reflection pipeline and trace stage identification.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/src/commit/b2676aa62d760f406d9b7a07502d420ffcee4076/crates/larp-gpu/src/rrraw.rs
// Preserve Ibn-batutta's per-pipeline first bind through Native's Made::set.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/dbd42c796790d4d1c75c2835838881cce6b6c8bf
//! Keep a distinct first bind for each raw compute state. The caller can use
//! these only after every state has been accepted by this particular device.

use super::*;

/// Only the launcher's validation process asks the driver about these optional
/// programs. Old packs, other vendors and ordinary programs remain independent.
pub(crate) fn validate_raw(pack: Pack) {
    let Some(card) = crate::render::card::get() else { return };
    if !card.nvidia || !crate::render::streamline::wanted() || !pack.has_raw_entries() {
        return;
    }
    match check_states(&card.device, Arc::new(pack)) {
        Ok(()) => tracing::info!("PC renderer: validated the five optional raw reflection programs"),
        Err(why) => tracing::warn!("PC renderer: raw reflections unavailable, keeping the original programs: {why}"),
    }
}

pub(in crate::render) fn check_states(device: &ID3D12Device, pack: Arc<Pack>) -> Result<(), String> {
    let pipelines = Pipelines::with_shadows(device, pack, 0, None, false)?;
    let group = pipelines.prepare_raw_reflections()?;
    for hash in crate::render::pack::rr_raw::PROGRAMS {
        if group.get(hash).and_then(|made| made.state()).is_none() {
            return Err(format!("no raw reflection state for {hash:016x}"));
        }
    }
    Ok(())
}

#[derive(Clone)]
pub(in crate::render) struct RawReflections(Vec<Arc<Made>>);

impl Pipelines {
    /// Prepare before changing any title filters. An error leaves the
    /// renderer on its usual programs. This never selects a raw program.
    pub(in crate::render) fn prepare_raw_reflections(&self) -> Result<RawReflections, String> {
        self.shared.raw_reflections.get_or_init(|| RawReflections::prepare(&self.shared)).clone()
    }
}

impl RawReflections {
    fn prepare(shared: &Shared) -> Result<Self, String> {
        let group = shared.pack.raw_reflections()?;
        let mut states = Vec::with_capacity(group.len());
        for sibling in group {
            let hash = sibling.hash;
            let of = Pipeline { compute: Some(hash), mesh: None, vertex: None, pixel: None, graphics: None };
            let first = Shader { stage: Stage::Compute, hash, code: sibling.program.code, bindings: sibling.program.bindings };
            let programs = Programs { first, pixel: Pixel::None, smooth: false };
            let (plan, mut recipe) = shared.for_programs(&of, false, programs)?;
            // The queue and its eviction map use the stock description.
            // Keep both cache names distinct from the stock state.
            let name = compiled::name(recipe.name, &sibling.pair);
            recipe.name = name;
            let (state, _) = recipe.make(&shared.device, &shared.pack, shared.compiled.as_ref())?;
            let made = Made::new(plan, Some(recipe.signature.clone()), recipe.rectangles, Some(recipe), name);
            made.finish(Ok(state));
            states.push(Arc::new(made));
        }
        Ok(Self(states))
    }

    pub(in crate::render) fn get(&self, hash: u64) -> Option<&Arc<Made>> {
        self.0.iter().find(|made| made.compute_hash() == Some(hash))
    }
}

impl Made {
    pub(in crate::render) fn compute_hash(&self) -> Option<u64> {
        let first = &self.recipe.as_ref()?.programs.first;
        (first.stage == Stage::Compute).then_some(first.hash)
    }

    pub(in crate::render) fn trace_draw(&self) -> bool {
        self.recipe.as_ref().is_some_and(|recipe| recipe.programs.trace_draw())
    }
}

impl Programs {
    fn trace_draw(&self) -> bool {
        self.first.stage == Stage::Vertex
            && self.first.hash == 0x66d4_8483_2187_660b
            && matches!(&self.pixel, Pixel::Of(Shader {
                stage: Stage::Pixel | Stage::Quad,
                hash: 0xb0b1_3939_3368_8a5a | 0x791a_92af_b55b_daf6,
                ..
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::bindings::tests::{Data, MESH, PIXEL, VERTEX};
    use crate::render::created::plain;
    use crate::render::pack::tests::pack;

    #[test]
    fn rr_raw_draw_requires_the_trace_vertex_and_a_matching_pixel_program() {
        let vertex = 0x66d4_8483_2187_660b;
        let pixels = [0xb0b1_3939_3368_8a5a, 0x791a_92af_b55b_daf6, 7];
        let mut programs = vec![
            (vertex, 1, 0, Data::of(VERTEX).written(), vec![1]),
            (vertex ^ 1, 1, 0, Data::of(VERTEX).written(), vec![1]),
            (vertex, 4, 0, Data::of(MESH).written(), vec![1]),
        ];
        for pixel in pixels {
            for stage in [0, 2] {
                programs.push((pixel, stage, 0, Data::of(PIXEL).written(), vec![1]));
            }
        }
        let pack = pack("rr_raw_trace", &programs);
        let trace = |vertex, mesh, pixel, quad| {
            let p = Pipeline { compute: None, mesh, vertex, pixel, graphics: Some(plain()) };
            Programs::of(&pack, &p, quad).unwrap().trace_draw()
        };
        for quad in [true, false] {
            for pixel in pixels {
                assert_eq!(trace(Some(vertex), None, Some(pixel), quad), pixel != 7);
                assert!(!trace(Some(vertex ^ 1), None, Some(pixel), quad));
                assert!(!trace(None, Some(vertex), Some(pixel), quad));
            }
            assert!(!trace(Some(vertex), None, None, quad));
        }
    }
}
