// SPDX-License-Identifier: GPL-3.0-or-later
//! Raw reflection compute programs, prepared together with their stock
//! versions by shadermaker. Keep the normal lookup and enumeration unchanged.

use super::{Entry, Pack, Program, Stage, USUAL};

pub(in crate::render) use super::index::rr_raw::*;

pub(in crate::render) struct Sibling {
    pub(in crate::render) hash: u64,
    pub(in crate::render) program: Program,
    pub(in crate::render) pair: [u8; 32],
}

fn whole(code: &[u8]) -> bool {
    code.len() >= 32 && code.starts_with(b"DXBC") && code[24..28] == (code.len() as u32).to_le_bytes()
}

impl Pack {
    pub(in crate::render) fn has_raw_entries(&self) -> bool {
        PROGRAMS.iter().any(|&hash| self.entry((hash, Stage::Compute, FORM)).is_some())
    }

    /// Validate every pair before asking the driver for any pipeline. The
    /// usual code and binding plan stay available on every refusal.
    pub(in crate::render) fn raw_reflections(&self) -> Result<Vec<Sibling>, String> {
        if self.custom_programs() {
            return Err("custom programs take priority over raw reflections".into());
        }
        let bindings = |e: &Entry| &self.map.bytes()[e.at..e.at + e.bindings];
        let read = |hash| {
            let stock = self.entry((hash, Stage::Compute, USUAL)).ok_or_else(|| format!("no original compute program {hash:016x}"))?;
            let raw = self.entry((hash, Stage::Compute, FORM)).ok_or_else(|| format!("no raw reflection program {hash:016x} in this pack"))?;
            let (original, code) = (self.code(stock), self.code(raw));
            if !whole(&original) || !whole(&code) || *code == *original {
                return Err(format!("invalid raw reflection program pair {hash:016x}"));
            }
            let pair = pair(hash, bindings(stock), &original, &code);
            if bindings(raw) != pair {
                return Err(format!("raw reflection program {hash:016x} does not match its original code and bindings"));
            }
            let bindings = self.program(hash, Stage::Compute)?.bindings;
            Ok(Sibling { hash, program: Program { code, bindings }, pair })
        };
        PROGRAMS.into_iter().map(read).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::bindings::tests::{COMPUTE, Data, PIXEL};
    use super::super::tests::pack;
    use super::*;
    use std::sync::Arc;

    type Row = (u64, u8, u8, Vec<u8>, Vec<u8>);

    // Synthetic containers for the reader only. The driver never sees these.
    fn entries() -> Vec<Row> {
        let mut rows = Vec::new();
        for (i, hash) in PROGRAMS.into_iter().enumerate() {
            let bindings = Data::of(COMPUTE).with_words(i as u32 + 1).written();
            let mut stock = vec![0; 32];
            stock[..4].copy_from_slice(b"DXBC");
            stock[24..28].copy_from_slice(&32u32.to_le_bytes());
            stock[4] = i as u8;
            let mut raw = stock.clone();
            raw[5] = 1;
            let pair = pair(hash, &bindings, &stock, &raw);
            rows.push((hash, 3, USUAL, bindings, stock));
            rows.push((hash, 3, FORM, pair.to_vec(), raw));
        }
        rows
    }

    #[test]
    fn rr_raw_group_shares_only_the_stock_plan_and_leaves_lookup_alone() {
        let p = pack("rr_raw_group", &entries());
        assert_eq!(p.programs().count(), PROGRAMS.len());
        let all = p.raw_reflections().unwrap();
        assert_eq!(all.len(), PROGRAMS.len());
        for (item, hash) in all.iter().zip(PROGRAMS) {
            let stock = p.program(hash, Stage::Compute).unwrap();
            assert_eq!(hash, item.hash);
            assert!(Arc::ptr_eq(&stock.bindings, &item.program.bindings));
            assert_eq!((stock.code[5], item.program.code[5]), (0, 1));
        }
        assert!(p.with_others(Some("custom".into())).raw_reflections().is_err());
    }

    #[test]
    fn rr_raw_missing_or_ambiguous_group_keeps_every_stock_program() {
        let mut rows = entries();
        rows.retain(|row| row.2 == USUAL);
        for (i, raw) in entries().into_iter().filter(|row| row.2 == FORM).enumerate() {
            let p = pack(&format!("rr_raw_incomplete_{i}"), &rows);
            assert_eq!(p.has_raw_entries(), i != 0);
            assert!(p.raw_reflections().is_err());
            for hash in PROGRAMS {
                assert!(p.find(hash, Stage::Compute).is_some());
            }
            rows.push(raw);
        }
        rows.push(rows.last().unwrap().clone());
        let p = pack("rr_raw_dup", &rows);
        assert!(p.raw_reflections().is_err());
        assert_eq!(p.programs().count(), PROGRAMS.len());
    }

    #[test]
    fn rr_raw_invalid_optional_range_is_never_mapped() {
        use super::super::index::{ENTRY, HEAD, index};
        use super::super::tests::written;

        let mut file = written(&entries());
        let raw = HEAD + ENTRY;
        file[raw + 16..raw + 24].copy_from_slice(&u64::MAX.to_le_bytes());
        let read = index(&file).unwrap();
        assert_eq!(read.iter().filter(|e| e.form == USUAL).count(), PROGRAMS.len());
        assert_eq!(read.iter().filter(|e| e.form == FORM).count(), PROGRAMS.len() - 1);
        file[HEAD + 16..HEAD + 24].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(index(&file).is_err());
    }

    #[test]
    fn rr_raw_rejects_a_mixed_pack_stale_bindings_or_damaged_code() {
        let changes: [fn(&mut [Row]); 8] = [
            |r| r[0].3 = Data::of(COMPUTE).with_words(11).written(),
            |r| r[1].3[0] ^= 1,
            |r| r[0].4[5] ^= 2,
            |r| r[1].4[5] ^= 2,
            |r| r[1].4.truncate(28),
            |r| r[1].1 = 2,
            |r| r[1].0 ^= 1,
            |r| r[1].2 ^= 1,
        ];
        for (i, change) in changes.into_iter().enumerate() {
            let mut rows = entries();
            change(&mut rows);
            let p = pack(&format!("rr_raw_damaged_{i}"), &rows);
            assert!(p.raw_reflections().is_err(), "case {i}");
            assert!(p.find(PROGRAMS[0], Stage::Compute).is_some());
        }
        let mut rows = entries();
        rows[0].3 = Data::of(PIXEL).written();
        rows[1].3 = pair(rows[0].0, &rows[0].3, &rows[0].4, &rows[1].4).to_vec();
        let p = pack("rr_raw_bad_stage", &rows);
        assert!(p.raw_reflections().is_err());
    }

    #[test]
    #[ignore = "requires Direct3D 12 and DXC"]
    fn rr_raw_compute_states_share_the_plan_and_have_distinct_first_binds() {
        use crate::d3d::tests::{device, one_at_a_time};
        use crate::render::desc::Pipeline;
        use crate::render::pipelines::{Pipelines, tests::compiled};

        let _card = one_at_a_time();
        let device = device().expect("Direct3D 12 device");
        let stock = compiled("cs_6_0", "[numthreads(1,1,1)] void main() {}").expect("DXC");
        let raw = compiled("cs_6_0", "[numthreads(2,1,1)] void main() {}").expect("DXC");
        let mut rows = Vec::new();
        for hash in PROGRAMS {
            let bindings = Data::of(COMPUTE).written();
            let pair = pair(hash, &bindings, &stock, &raw);
            rows.push((hash, 3, USUAL, bindings, stock.clone()));
            rows.push((hash, 3, FORM, pair.to_vec(), raw.clone()));
        }
        let p = Arc::new(pack("rr_raw_compute", &rows));
        crate::render::pipelines::check_states(&device, p.clone()).unwrap();
        rows.pop();
        let incomplete = Arc::new(pack("rr_raw_missing_compute", &rows));
        assert!(crate::render::pipelines::check_states(&device, incomplete.clone()).is_err());
        assert_eq!(incomplete.programs().count(), PROGRAMS.len());
        let pipelines = Pipelines::new(&device, p, 1).unwrap();
        let group = pipelines.prepare_raw_reflections().unwrap();
        let again = pipelines.prepare_raw_reflections().unwrap();
        assert!(group.get(0).is_none());
        for hash in PROGRAMS {
            let of = Pipeline { compute: Some(hash), graphics: None, mesh: None, vertex: None, pixel: None };
            let original = pipelines.get(&of, false);
            let raw = group.get(hash).unwrap();
            assert!(raw.state().is_some());
            assert!(original.wait(std::time::Duration::from_secs(10)).is_some());
            assert_eq!(raw.compute_hash(), Some(hash));
            assert!(!raw.trace_draw());
            assert_ne!(original.state(), raw.state());
            assert_eq!(original.signature, raw.signature);
            assert!(Arc::ptr_eq(&original.plan, &raw.plan));
            assert!(!Arc::ptr_eq(&original, raw));
            assert!(Arc::ptr_eq(&original, &pipelines.get(&of, false)));
            assert!(Arc::ptr_eq(raw, again.get(hash).unwrap()));
        }
    }
}
