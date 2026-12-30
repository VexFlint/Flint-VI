// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from Normal's pipeline/rr_raw.rs, Beer by Foxhound via larp-more-better v0.8.1.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/src/commit/b2676aa62d760f406d9b7a07502d420ffcee4076/crates/larp-gpu/src/pipeline/rr_raw.rs
//! Make a second compute program for the original root signature. A different
//! ABI, a missing instruction or a failed translation leaves the original alone.

use larp_shader::emit::{self, HostShader, RrRaw, Strips};
use larp_shader::{Container, DxilProgram, FourCC, HwStage, ShaderKind};

use super::{COMPUTE, Made, Result, raw_format};

/// Exclude only code and diagnostic counts. A new field on HostShader must
/// be classified here before it can share the stock binding plan.
fn abi_difference(stock: &HostShader, raw: &HostShader) -> Option<&'static str> {
    macro_rules! bindings {
        ($($field:ident),+ $(,)?) => {
            let HostShader { dxil: _, half_accesses: _, lds_meetings: _, constant_reads: _, $($field),+ } = stock;
            $(if $field != &raw.$field { return Some(stringify!($field)); })+
        };
    }
    bindings!(
        stage, user_data, samplers, static_samplers, root_cbvs, root_srvs, root_uavs,
        root_indexed_views, half_views, slot_views, promoted_cbvs, promoted_srvs,
        promoted_table_srvs, promoted_bundle, promoted_samplers, promoted_table_uavs,
        raw_uav_shift_base, packed_shifts, direct_tables,
    );
    None
}

fn check_dxil(code: &[u8]) -> Result<()> {
    let c = Container::parse(code).map_err(|e| e.to_string())?;
    if c.size != code.len() || c.digest != emit::container_digest(code) {
        return Err("invalid DXIL container length or checksum".into());
    }
    let part = c.part(FourCC::DXIL).ok_or("missing DXIL part")?;
    let program = DxilProgram::parse(part.data).map_err(|e| e.to_string())?;
    if program.kind != ShaderKind::Compute || !program.is_standard_layout() {
        return Err("expected a PC compute shader".into());
    }
    Ok(())
}

pub(super) fn make(hash: u64, container: &[u8], stock: &HostShader, mark: [u8; 16], bindings: &[u8]) -> Result<Made> {
    if stock.stage != HwStage::Cs || !emit::rr_raw(hash) || blake3::hash(container).as_bytes()[..8] != hash.to_be_bytes() {
        return Err("the original program does not match this raw reflection pass".into());
    }
    check_dxil(&stock.dxil)?;
    let translate = || {
        emit::with_postfx_strips(Strips::default(), || {
            emit::with_direct_tables(false, || emit::translate_rr_raw(container, RrRaw { keep: raw_format::KEEP }))
        })
        .map_err(|e| e.to_string())
    };
    let mut raw = translate()?;
    if abi_difference(stock, &raw).is_some() {
        // The original may have exhausted the D3D12 root budget and retried
        // without promotion. Only accept that retry on an exact ABI match.
        raw = emit::with_promote_cbvs_disabled(translate)?;
        if let Some(field) = abi_difference(stock, &raw) {
            return Err(format!("the raw program has different {field}"));
        }
    }
    check_dxil(&raw.dxil)?;
    if stock.dxil == raw.dxil {
        return Err("raw reflection instructions did not change the program".into());
    }
    let pair = raw_format::pair(hash, bindings, &stock.dxil, &raw.dxil);
    Ok(Made { hash, stage: COMPUTE, form: raw_format::FORM, mark, bindings: pair.to_vec(), code: raw.dxil })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shader() -> HostShader {
        HostShader {
            stage: HwStage::Cs,
            dxil: vec![1],
            user_data: vec![],
            samplers: vec![],
            static_samplers: vec![],
            root_cbvs: vec![2],
            root_srvs: vec![3],
            root_uavs: vec![4],
            root_indexed_views: vec![],
            half_views: vec![(0, 1)],
            half_accesses: 1,
            lds_meetings: [0, 0],
            constant_reads: vec![],
            slot_views: vec![(0, 1)],
            promoted_cbvs: vec![],
            promoted_srvs: vec![],
            promoted_table_srvs: vec![],
            promoted_bundle: 0,
            promoted_samplers: vec![],
            promoted_table_uavs: vec![],
            raw_uav_shift_base: 0,
            packed_shifts: false,
            direct_tables: false,
        }
    }

    #[test]
    fn rr_raw_form_has_the_five_normal_passes_and_default_keep() {
        assert_eq!(raw_format::PROGRAMS, emit::RR_RAW);
        assert_eq!(raw_format::KEEP, RrRaw::default().keep);
        for lean in [false, true] {
            use crate::native_pack::Form;
            assert_ne!(raw_format::FORM, Form::joined(lean).number());
            for direct in [false, true] {
                for mask in 0..16 {
                    let strips = Strips { vignette: mask & 1 != 0, gradient: mask & 2 != 0, dof: mask & 4 != 0, heat_haze: mask & 8 != 0 };
                    assert_ne!(raw_format::FORM, Form::with(lean, direct, strips).number());
                    assert_ne!(raw_format::FORM, Form::native_bind(strips).number());
                }
            }
        }
    }

    #[test]
    fn rr_raw_reuses_only_the_same_binding_abi() {
        let stock = shader();
        let mut raw = stock.clone();
        raw.dxil.push(2);
        raw.half_accesses += 1;
        raw.lds_meetings[1] += 1;
        raw.constant_reads.push((0, 2, 3, 4));
        assert_eq!(abi_difference(&stock, &raw), None);
        macro_rules! refused {
            ($field:ident, $value:expr) => {{
                let mut changed = raw.clone();
                changed.$field = $value;
                assert_eq!(abi_difference(&stock, &changed), Some(stringify!($field)));
            }};
        }
        refused!(stage, HwStage::Ps);
        refused!(root_cbvs, vec![3]);
        refused!(root_srvs, vec![]);
        refused!(root_uavs, vec![1]);
        refused!(slot_views, vec![]);
        refused!(half_views, vec![]);
        refused!(promoted_srvs, vec![(1, 2, 3, 4)]);
        refused!(promoted_table_srvs, vec![(1, 2, 3, 4)]);
        refused!(promoted_bundle, 1);
        refused!(promoted_samplers, vec![(1, 2, 3, 4)]);
        refused!(promoted_table_uavs, vec![(1, 2, 3, 4)]);
        refused!(packed_shifts, true);
        refused!(raw_uav_shift_base, 1);
        refused!(direct_tables, true);
    }

    #[test]
    fn rr_raw_does_not_translate_an_unrecognized_container() {
        assert!(make(raw_format::OPAQUE, b"DXBC", &shader(), [0; 16], b"bindings").is_err());
        assert!(check_dxil(b"DXBC").is_err());
        assert!(check_dxil(&[0; 32]).is_err());
    }

    #[test]
    fn rr_raw_pair_survives_writing_and_joining_pack_parts() {
        use crate::native_pack::Pack;
        use crate::packmake::{join, plain, write};

        let hash = raw_format::WATER;
        let stock = Made {
            hash, stage: COMPUTE, form: plain().number(), mark: [3; 16],
            bindings: b"stock bindings".to_vec(), code: b"DXBC stock".to_vec(),
        };
        let code = b"DXBC raw".to_vec();
        let pair = raw_format::pair(hash, &stock.bindings, &stock.code, &code);
        let raw = Made { form: raw_format::FORM, bindings: pair.to_vec(), code, ..stock.clone() };
        let [part, out] = ["part", "out"].map(|name| std::env::temp_dir().join(format!("rr_raw_{name}_{}.pack", std::process::id())));
        write(&part, vec![raw.clone(), stock.clone()]).unwrap();
        assert_eq!(join(&out, std::slice::from_ref(&part)), Ok(2));
        let p = Pack::open(&out).unwrap().unwrap();
        assert_eq!(p.usual().collect::<Vec<_>>(), vec![(hash, COMPUTE)]);
        for expected in [stock, raw] {
            let key = p.keys().find(|k| k.2.number() == expected.form).unwrap();
            assert_eq!(p.face(key).unwrap(), expected.bindings);
            assert_eq!(p.code(key).unwrap(), expected.code);
        }
        drop(p);
        for path in [part, out] {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    #[ignore = "needs a private five-program corpus and an NVIDIA device"]
    fn rr_raw_nvidia_pack_has_all_five_distinct_siblings() {
        use crate::packmake::{programs, settings};

        let dir = std::path::PathBuf::from(std::env::var_os("LARP_CORPUS_DXBC_DIR").expect("title corpus"));
        let files = raw_format::PROGRAMS.map(|hash| std::fs::read(dir.join(format!("{hash:016x}.dxbc"))).unwrap());
        let inputs = raw_format::PROGRAMS.into_iter().zip(files.iter().map(Vec::as_slice)).collect::<Vec<_>>();
        settings().unwrap();
        assert!(emit::host_nvidia());
        let (made, counts) = programs(&inputs, 2, &|| {});
        assert_eq!(counts.get("raw reflections"), Some(&5), "{counts:?}");
        for hash in raw_format::PROGRAMS {
            let find = |form| made.iter().find(|m| m.hash == hash && m.stage == COMPUTE && m.form == form).unwrap();
            let stock = find(0);
            let raw = find(raw_format::FORM);
            assert_eq!(raw.mark, stock.mark);
            assert_ne!(raw.code, stock.code);
            assert_eq!(raw.bindings, raw_format::pair(hash, &stock.bindings, &stock.code, &raw.code));
        }
    }
}
