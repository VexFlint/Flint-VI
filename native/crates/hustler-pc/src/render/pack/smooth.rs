// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Adapt ClemEsBot1's lamp filter to Native's packed atlas.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/e4df26ccbb859945d445fec2b624ca47445b9bf4
//! The smooth form uses the same two descriptor tables as the title's
//! full-resolution denoiser. Never use its DXIL under a promoted signature.
//! Native keeps the packed visibility and age in both atlases, including
//! history, so the lighting-only conversion in Normal's shader is disabled.
use super::*;

pub(super) const HASH: u64 = 0xb1eb_5db3_61c1_0621;
pub(super) const CODE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/smooth_lamps.dxil"));

const CUSTOM: u8 = 1;
const REFUSED: u8 = 2;
static WARNING: AtomicU8 = AtomicU8::new(0);

pub(crate) fn shadow_warning() -> Option<&'static str> {
    match WARNING.load(Ordering::Relaxed) {
        CUSTOM => Some("Custom shaders take priority. The built-in lamp filter is off."),
        REFUSED => Some("The smooth lamp filter was unavailable at startup. The original shader is active."),
        _ => None,
    }
}

/// The translator can promote every entry of either table to an individual
/// binding. In either case, insist on the same title slots as the original
/// program before using the unpromoted view of those tables.
fn compatible(b: &Bindings) -> bool {
    let table = |slot| {
        b.words.iter().any(|(_, src)| matches!(src, Source::Table { slot: s, .. } if *s == slot))
            || b.cbvs.iter().any(|v| v.slot == slot)
            || b.raw_srvs.iter().any(|v| v.slot == slot)
            || b.srvs.iter().chain(&b.uavs).any(|(_, v)| v.slot == slot)
    };
    b.stage == Stage::Compute && table(0) && table(1)
        && b.words.iter().any(|(_, src)| *src == Source::FirstGroupX)
        && b.halves.is_empty() && b.structures.is_empty()
}

/// The filter reads table 0 at 0x300, 0xdc0, 0x1240 and 0x1640,
/// and table 1 from 0 to 0x140. Slots are addressed through t252.
/// Raw views use t253, so neither table carries packed shifts. Short
/// constant addresses refer to the arena view as in the original shader.
static INPUTS: LazyLock<Arc<Bindings>> = LazyLock::new(|| Arc::new(Bindings {
    stage: Stage::Compute,
    words: vec![
        (4, Source::Table { slot: 0, packed: false }),
        (5, Source::Table { slot: 1, packed: false }),
        (7, Source::FirstGroupX),
    ],
    system: true,
    static_samplers: Vec::new(),
    root_cbvs: Vec::new(),
    root_srvs: Vec::new(),
    root_uavs: Vec::new(),
    cbvs: Vec::new(),
    raw_srvs: Vec::new(),
    structures: Vec::new(),
    srvs: Vec::new(),
    bundle: 0,
    uavs: Vec::new(),
    samplers: Vec::new(),
    halves: Vec::new(),
    // These words must be heap indices. The recorder bounds-checks
    // each table and brings textures in before the compute dispatch.
    // Leave the four arena-capable buffer reads in their short form.
    slot_entries: vec![(0, 110), (0, 146), (1, 1), (1, 2), (1, 3), (1, 4), (1, 5), (1, 6), (1, 7), (1, 8), (1, 9)],
}));

pub(super) fn select(programs: &mut Programs) -> Result<(), String> {
    let first = &mut programs.first;
    if first.hash != HASH || first.stage != Stage::Compute || !matches!(programs.pixel, Pixel::None)
        || !compatible(&first.bindings)
    {
        return Err("incompatible lamp shadow program".into());
    }
    first.bindings = INPUTS.clone();
    programs.smooth = true;
    Ok(())
}

/// The binding plan is immutable once exposed to the recorder. Validate
/// the complete pipeline at startup, before any plans can escape. If the
/// device rejects it, keep the pack's original code AND original bindings.
pub(super) fn prepare(shared: &Shared, enabled: bool) -> Option<(ID3D12PipelineState, bool)> {
    WARNING.store(0, Ordering::Relaxed);
    if !enabled || !shared.pack.has(HASH, Stage::Compute) {
        return None;
    }
    if shared.pack.custom_programs() {
        WARNING.store(CUSTOM, Ordering::Relaxed);
        return None;
    }
    let make = || -> Result<_, String> {
        let of = Pipeline { compute: Some(HASH), mesh: None, vertex: None, pixel: None, graphics: None };
        let mut programs = Programs::of(&shared.pack, &of, false)?;
        select(&mut programs)?;
        let (_, recipe) = shared.for_programs(&of, false, programs)?;
        recipe.make(&shared.device, &shared.pack, shared.compiled.as_ref())
    };
    match make() {
        Ok(state) => {
            tracing::info!("PC renderer: smooth lamp shadows enabled");
            Some(state)
        }
        Err(why) => {
            tracing::warn!("PC renderer: keeping original lamp shadows: {why}");
            WARNING.store(REFUSED, Ordering::Relaxed);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires D3D12, DXC and wave size 32"]
    fn the_device_keeps_original_and_smooth_programs_separate() {
        use crate::d3d::tests::{complaints, device, one_at_a_time};
        use crate::render::{bindings::tests::{COMPUTE, Data, TABLE}, compiled::{self, tests::folder}, pack::tests::pack};
        let _card_test = one_at_a_time();
        let device = device().expect("D3D12 device");
        let original = super::super::tests::compiled("cs_6_0", "[numthreads(1,1,1)] void main() {}").expect("DXC");
        let at = folder("smooth-lamps");
        let of = Pipeline { compute: Some(HASH), mesh: None, vertex: None, pixel: None, graphics: None };
        let run = |on: bool, custom: bool, complete: bool| {
            let mut data = Data {
                words: vec![[4, 0, TABLE, 0], [5, 1, TABLE, 0], [7, 0, 6 + 0x104, 0]],
                ..Data::of(COMPUTE)
            };
            if !complete {
                data.words.pop();
            }
            let pack = pack("smooth", &[(HASH, 3, 0, data.written(), original.clone())]);
            let pack = Arc::new(pack.with_others(custom.then(|| at.clone())));
            let files = Compiled::open(&at, compiled::card(&device).unwrap()).unwrap();
            let pipelines = Pipelines::with_shadows(&device, pack.clone(), 1, Some(files), on).unwrap();
            let (_, recipe) = pipelines.shared.recipe(&of, false).unwrap();
            let (first, _) = recipe.programs.code(&pack).unwrap();
            let active = on && !custom && complete;
            assert_eq!(Arc::ptr_eq(&recipe.programs.first.bindings, &INPUTS), active, "{:?}", shadow_warning());
            assert!(&*first == if active { CODE } else { &original });
            assert!(pipelines.get(&of, false).wait(Duration::from_secs(20)).is_some());
            let stats = pipelines.stats();
            assert_eq!(stats.made, 1);
            stats.from_disk
        };
        assert_eq!(run(false, false, true), 0);
        assert_eq!(run(true, false, true), 0);
        assert_eq!(run(true, false, true), 1);
        assert_eq!(run(false, false, true), 1);
        assert_eq!(run(true, true, true), 1);
        assert_eq!(WARNING.load(Ordering::Relaxed), CUSTOM);
        run(false, false, true);
        assert_eq!(shadow_warning(), None);
        run(true, false, false);
        assert_eq!(WARNING.load(Ordering::Relaxed), REFUSED);
        assert_eq!(run(true, false, true), 1);
        assert_eq!(shadow_warning(), None);
        let errors = complaints(&device);
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn filter_and_signature_agree_on_the_native_descriptor_layout() {
        assert_eq!(&CODE[..4], b"DXBC");
        assert_eq!(u32::from_le_bytes(CODE[24..28].try_into().unwrap()) as usize, CODE.len());
        assert_eq!(mark(CODE).len(), 16);
        assert_eq!(crate::render::views::ARENA, 606_783);
        assert_eq!(crate::render::views::SLOTS, 1_000_000);
        assert_eq!(INPUTS.word_count(), 8);
        let signature = rootsig::build(&[(Stage::Compute, &INPUTS)], false).unwrap();
        assert!(signature.plan.system.is_some());
        assert_eq!(signature.plan.stages.len(), 1);
        let entries = [(0, 3520 / 32), (0, 4672 / 32)].into_iter().chain((1..=9).map(|i| (1, i)));
        assert!(signature.plan.slot_entries.into_iter().eq(entries));
        assert!(compatible(&INPUTS));
    }

    #[test]
    fn unrelated_stages_and_incomplete_tables_keep_the_packed_program() {
        let mut b = (**INPUTS).clone();
        b.stage = Stage::Pixel;
        assert!(!compatible(&b));
        for index in 0..3 {
            let mut b = (**INPUTS).clone();
            b.words.remove(index);
            assert!(!compatible(&b));
        }
    }
}
