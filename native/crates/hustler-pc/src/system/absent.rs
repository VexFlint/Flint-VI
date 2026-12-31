// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! What stands where the game's program asks for functions that nobody has here (docs/PC_SYSTEM.md, "What nobody has"): the console's library for
//! requests over the network, AMD's for its upscaler on the console, and single functions of others. Optional XMem imports have their own
//! return types and are answered separately.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use larp_pe::ImageInfo;

use super::imports;

/// Libraries of which nothing is needed.
const LIBRARIES: [&str; 2] = ["libHttpClient.GDK.dll", "amd_fidelityfx_loader_xbox.dll"];
/// Single functions: what files, structures for rays and memory did with those is done in the engine's place.
const FUNCTIONS: [(&str, &str); 4] = [
    ("XCRDAPI.dll", "DStorageGetFactory"),
    ("XboxBvhBuilder.dll", "?BuildRaytracingAccelerationStructureBatched2X@"),
    ("XboxBvhBuilder.dll", "?CopyRaytracingAccelerationStructure@"),
    ("XboxBvhBuilder.dll", "?RehydrateRaytracingAccelerationStructureBatched2X@"),
];

/// The slots of AMD's upscaler, answered by the selected PC backend.
pub(super) fn upscaler(info: &ImageInfo) -> Vec<(u32, usize)> {
    let ours = |(slot, symbol): (u32, _)| Some((slot, crate::render::dlss::instead(&format!("{symbol}"))?));
    imports::of_library(info, LIBRARIES[1]).filter_map(|(slot, symbol)| ours((slot, symbol.to_string()))).collect()
}

/// The slots of all these, each with something to call.
pub(super) fn places(info: &ImageInfo) -> Result<Vec<(u32, usize)>, String> {
    let mut slots = Vec::new();
    let mut names = Vec::new();
    let mut take = |library: &str, wanted: &dyn Fn(&str) -> bool| {
        for (slot, symbol) in imports::of_library(info, library).filter(|(_, symbol)| wanted(&symbol.to_string())) {
            slots.push(slot);
            names.push(format!("{library}!{symbol}"));
        }
    };
    for library in LIBRARIES {
        take(library, &|name| crate::render::dlss::instead(name).is_none());
    }
    for (library, begins) in FUNCTIONS {
        take(library, &|name| name.starts_with(begins));
    }
    let mut places: Vec<_> = slots.into_iter().zip(instead(names)?).collect();
    places.extend(super::media::places(info));
    for (slot, symbol) in imports::of_library(info, "xmem.dll") {
        if let Some(address) = super::xmem::optional(&symbol.to_string()) {
            places.push((slot, address));
        }
    }
    Ok(places)
}

/// How many there can be.
const MOST: usize = 100;
static NAMES: OnceLock<Vec<String>> = OnceLock::new();

extern "system" fn absent<const N: usize>() -> i32 {
    const NOT_THERE: i32 = 0x8000_4001_u32 as i32;
    static SAID: [AtomicBool; MOST] = [const { AtomicBool::new(false) }; MOST];
    if !SAID[N].swap(true, Relaxed) {
        let name = NAMES.get().and_then(|names| names.get(N)).map_or("a function", |name| name);
        tracing::warn!("the game calls {name}, which there is none of");
    }
    NOT_THERE
}

/// One function for each number.
macro_rules! each {
    ($($ten:literal)*) => {
        [$(
            absent::<{ $ten * 10 }>, absent::<{ $ten * 10 + 1 }>, absent::<{ $ten * 10 + 2 }>, absent::<{ $ten * 10 + 3 }>, absent::<{ $ten * 10 + 4 }>,
            absent::<{ $ten * 10 + 5 }>, absent::<{ $ten * 10 + 6 }>, absent::<{ $ten * 10 + 7 }>, absent::<{ $ten * 10 + 8 }>, absent::<{ $ten * 10 + 9 }>,
        )*]
    };
}
static ABSENT: [extern "system" fn() -> i32; MOST] = each!(0 1 2 3 4 5 6 7 8 9);

/// What to call instead of each of these.
fn instead(names: Vec<String>) -> Result<Vec<usize>, String> {
    if names.len() > MOST {
        return Err(format!("{} functions that nobody has are more than expected: {}", names.len(), names.join(", ")));
    }
    let instead = ABSENT[..names.len()].iter().map(|&absent| absent as *const () as usize).collect();
    let _ = NAMES.set(names);
    Ok(instead)
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_pe::{ImportEntry, ImportModule, ImportSymbol};

    fn memory_imports(names: &[&str]) -> ImageInfo {
        let entries = names.iter().enumerate().map(|(i, &name)| ImportEntry {
            symbol: ImportSymbol::Name { hint: 0, name: name.into() },
            iat_slot_rva: i as u32 * 8,
        }).collect();
        ImageInfo {
            imports: vec![ImportModule { dll: "XMem.DLL".into(), entries }],
            ..Default::default()
        }
    }

    #[test]
    fn the_media_import_uses_the_typed_local_resolver() {
        let mut info = memory_imports(&["MFCreateSourceResolver", "MFCreateSourceResolverOther", "MFStartup"]);
        info.imports[0].dll = "MFPlat.DLL".into();
        let slots = places(&info).unwrap();
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].0, 0);
        assert_eq!(slots[0].1, super::super::media::factory());
        // SAFETY: the exact source resolver import takes an output pointer. Null must fail before any host access.
        let create: extern "system" fn(*mut *mut super::super::media::Resolver) -> i32 = unsafe { std::mem::transmute(slots[0].1) };
        assert_eq!(create(std::ptr::null_mut()), 0x8000_4003_u32 as i32);
    }

    #[test]
    fn retail_memory_has_no_tools_even_when_only_that_query_is_imported() {
        let slots = places(&memory_imports(&["XMemNothing", "XMemIsToolsMemAvailable", "XMemAlloc"])).unwrap();
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].0, 8);
        // SAFETY: XMemIsToolsMemAvailable takes no arguments and returns a BOOL.
        let tools: extern "system" fn() -> i32 = unsafe { std::mem::transmute(slots[0].1) };
        assert_eq!(tools(), 0);
        assert!(places(&ImageInfo::default()).unwrap().is_empty());
    }

    #[test]
    fn each_has_one_of_its_own_that_fails() {
        let names: Vec<String> = (0..MOST).map(|i| format!("library!function{i}")).collect();
        let mut at = instead(names).unwrap();
        assert_eq!(absent::<7>(), 0x8000_4001_u32 as i32);
        assert_eq!(at.len(), MOST);
        at.sort_unstable();
        at.dedup();
        assert_eq!(at.len(), MOST);
        assert!(instead(vec![String::new(); MOST + 1]).is_err());
    }
}
