// SPDX-License-Identifier: GPL-3.0-or-later
// Beer by Foxhound via larp-more-better v0.8.1 and tomk134's port.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/3417f47782d37fdeb4f9b4f8cdd8d323ea3f3957
//! Shared by shadermaker and the Native pack reader. Only the default keep
//! mask has a packed form. Bit 1 with bit 3 is unused by the usual, stripped,
//! direct, native-bind and joined forms. Old readers skip it.

pub(crate) const FORM: u8 = 0x0a;
pub(crate) const VERSION: u8 = 1;
pub(crate) const KEEP: u16 = 0x444;
pub(crate) const OPAQUE: u64 = 0xfd83_93c7_f4e0_e3da;
pub(crate) const WATER: u64 = 0x0494_59e0_c78e_0d50;
pub(crate) const WATER_SSR: u64 = 0x1127_6d0c_8bbe_180a;
pub(crate) const CULL: u64 = 0x03e3_e267_83a5_799b;
pub(crate) const MATERIAL: u64 = 0xf0c9_1b4d_2578_f5bf;
pub(crate) const PROGRAMS: [u64; 5] = [OPAQUE, WATER, WATER_SSR, CULL, MATERIAL];

/// The raw entry uses the stock entry's binding plan, after an exhaustive
/// offline ABI check. Its binding field pairs both DXIL containers with those
/// exact bindings. Mixing parts of two preparations cannot reuse this pair.
pub(crate) fn pair(hash: u64, bindings: &[u8], stock: &[u8], raw: &[u8]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    h.update(b"VODKA Native raw reflections").update(&[VERSION, FORM]);
    h.update(&KEEP.to_le_bytes()).update(&hash.to_le_bytes());
    for bytes in [bindings, stock, raw] {
        h.update(&(bytes.len() as u64).to_le_bytes()).update(bytes);
    }
    *h.finalize().as_bytes()
}
