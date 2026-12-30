// VODKA Continued, 2026-12-29. Opt-in console masks from Normal's placement.rs (Antigravity base ce75e9b6).
//! Console affinity requests and optional audio thread placement.
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::SystemInformation::{
    GROUP_AFFINITY, GetLogicalProcessorInformationEx, RelationCache, RelationProcessorCore,
};
use windows_sys::Win32::System::Threading::{
    GetActiveProcessorGroupCount, GetCurrentProcess, GetCurrentThread, GetProcessAffinityMask,
    GetThreadGroupAffinity, SetThreadAffinityMask, SetThreadGroupAffinity,
};

#[path = "../../../../../../crates/larp-hle/src/modules/placement/topology.rs"]
mod topology;
use topology::{AudioCores, CONSOLE_PROCESSORS, Mode, Placed};

type Mapping = [u64; CONSOLE_PROCESSORS];

fn mapping(mut cores: Vec<(u8, u64)>, allowed: u64) -> Option<Mapping> {
    for (_, mask) in &mut cores {
        *mask &= allowed;
    }
    let selected = topology::host_cores(&cores).ok()?;
    let mut used = 0;
    for mask in selected {
        if mask & used != 0 {
            return None;
        }
        used |= mask;
    }
    Some(selected)
}

fn allowed() -> Option<u64> {
    let (mut process, mut system) = (0, 0);
    // SAFETY: both masks live for the call. A single group is required for an unambiguous map.
    unsafe {
        if GetActiveProcessorGroupCount() != 1
            || GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) == 0
        {
            return None;
        }
    }
    Some((process & system) as u64)
}

fn descriptions(relation: i32) -> Option<Vec<Vec<u8>>> {
    topology::described(relation as u32, |kind, buffer, len| {
        // SAFETY: the shared reader first queries the size, then supplies an aligned buffer.
        unsafe { GetLogicalProcessorInformationEx(kind as i32, buffer.cast(), len) }
    })
}

fn describe() -> Option<Vec<(u8, u64)>> {
    topology::classed_cores(descriptions(RelationProcessorCore)?).ok()
}

fn parse_mode(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("primary") => Mode::Primary,
        Some("fast" | "auto") => Mode::Fast,
        Some("title") => Mode::Title,
        _ => Mode::Free,
    }
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| parse_mode(std::env::var("LARP_CORES").ok().as_deref()))
}

#[derive(Clone, Copy)]
enum AudioThread {
    Game,
    Decoder,
}

fn audio_mask(
    thread: AudioThread,
    mode: Mode,
    policy: AudioCores,
    selected: impl FnOnce() -> Option<topology::Placement>,
) -> Option<usize> {
    match thread {
        AudioThread::Game if !policy.overrides_title(mode) => return None,
        AudioThread::Decoder if policy == AudioCores::All => return None,
        AudioThread::Decoder
            if policy == AudioCores::Fast && matches!(mode, Mode::Free | Mode::Title) =>
        {
            return None;
        }
        _ => {}
    }
    let selected = selected()?;
    if selected.physical == 0 {
        return None;
    }
    policy.mask(selected)
}

fn place_audio(thread: HANDLE, role: AudioThread) {
    let mode = mode();
    let mask = audio_mask(role, mode, AudioCores::get(), || {
        let allowed = allowed()?;
        let cores = describe()?;
        let caches = descriptions(RelationCache);
        let (preferred, fast) = topology::better(&cores, caches)?;
        Some(topology::select_cores(
            &cores, allowed, preferred, fast, mode,
        ))
    });
    if let Some(mask) = mask {
        // SAFETY: the current decoder or a game thread with a successful priority request.
        if unsafe { SetThreadAffinityMask(thread, mask) } == 0 {
            tracing::debug!("sound: Windows declined the audio thread mask");
        }
    }
}

pub(crate) fn decoder_thread() {
    // SAFETY: only the decoder worker calls this entry, at startup.
    place_audio(unsafe { GetCurrentThread() }, AudioThread::Decoder);
}

pub(super) fn game_audio(thread: HANDLE) {
    place_audio(thread, AudioThread::Game);
}

// Core descriptions are shared. The process's permitted processors can change between requests.
fn current_mapping(
    cores: &OnceLock<Vec<(u8, u64)>>,
    describe: impl FnOnce() -> Option<Vec<(u8, u64)>>,
    allowed: impl FnOnce() -> Option<u64>,
) -> Option<Mapping> {
    let mask = allowed()?;
    if cores.get().is_none() {
        let _ = cores.set(describe()?);
    }
    mapping(cores.get()?.clone(), mask)
}

pub(super) fn request(
    title: bool,
    wish: Option<GROUP_AFFINITY>,
    cores: impl FnOnce() -> Option<Mapping>,
    set: impl FnOnce(Option<GROUP_AFFINITY>) -> i32,
    previous: impl FnOnce() -> i32,
) -> i32 {
    if !title {
        return previous();
    }
    let Some(mut wish) = wish else {
        return set(None);
    };
    match topology::placed(wish.Mask as u64, cores) {
        Placed::Host(mask) if wish.Group == 0 => {
            wish.Mask = mask as usize;
            set(Some(wish))
        }
        Placed::AsItIs => set(Some(wish)),
        Placed::Dropped | Placed::Host(_) => previous(),
    }
}

pub(super) unsafe fn place(
    thread: HANDLE,
    wish: *const GROUP_AFFINITY,
    before: *mut GROUP_AFFINITY,
) -> i32 {
    static CORES: OnceLock<Vec<(u8, u64)>> = OnceLock::new();
    let title = mode() == Mode::Title;
    // SAFETY: a non-null request is readable by the game. Copy it before writing the previous mask.
    let wish = (title && !wish.is_null()).then(|| unsafe { wish.read_unaligned() });
    request(
        title,
        wish,
        || current_mapping(&CORES, describe, allowed),
        |mask| {
            let at = mask.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
            // SAFETY: the request lives through the call and before is the game's optional output.
            unsafe { SetThreadGroupAffinity(thread, at, before) }
        },
        || {
            if before.is_null() {
                return 1;
            }
            // SAFETY: the game supplied space for its thread's previous affinity.
            unsafe { GetThreadGroupAffinity(thread, before) }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoder_placement_requires_an_explicit_mode_including_the_auto_alias() {
        let cores = [(2, 0b11), (2, 0b1100), (0, 0b110000)];
        let decoder = |value| {
            let mode = parse_mode(value);
            audio_mask(AudioThread::Decoder, mode, AudioCores::parse(None), || {
                Some(topology::select_cores(
                    &cores, 0b111110, 0b1111, 0b1111, mode,
                ))
            })
        };
        for value in [
            None,
            Some("free"),
            Some("title"),
            Some("off"),
            Some("unknown"),
        ] {
            assert_eq!(decoder(value), None);
        }
        assert_eq!(decoder(Some(" auto ")), Some(0b1110));
        assert_eq!(decoder(Some("fast")), Some(0b1110));
        assert_eq!(decoder(Some("primary")), Some(0b0110));
    }

    #[test]
    fn audio_choices_respect_console_masks_and_allowed_siblings() {
        let cores = [(2, 0b11), (2, 0b1100), (0, 0b110000)];
        let select = |mode| topology::select_cores(&cores, 0b111110, 0b1111, 0b1111, mode);
        for role in [AudioThread::Game, AudioThread::Decoder] {
            for mode in [Mode::Free, Mode::Fast, Mode::Title, Mode::Primary] {
                assert_eq!(audio_mask(role, mode, AudioCores::All, || panic!()), None);
                assert_eq!(audio_mask(role, mode, AudioCores::Primary, || None), None);
                let mask = audio_mask(role, mode, AudioCores::Primary, || Some(select(mode)));
                let translated = matches!(role, AudioThread::Game) && mode == Mode::Title;
                assert_eq!(mask, (!translated).then_some(0b0110));
                let follow = audio_mask(role, mode, AudioCores::Fast, || Some(select(mode)));
                let expected = match (role, mode) {
                    (AudioThread::Decoder, Mode::Primary) => Some(0b0110),
                    (AudioThread::Decoder, Mode::Fast) => Some(0b1110),
                    _ => None,
                };
                assert_eq!(follow, expected);
            }
        }
    }

    fn wish(mask: usize, group: u16) -> GROUP_AFFINITY {
        GROUP_AFFINITY {
            Mask: mask,
            Group: group,
            Reserved: [0; 3],
        }
    }

    #[test]
    fn mapping_needs_fourteen_distinct_fast_cores_within_the_process_mask() {
        let mut cores: Vec<_> = (0..14).map(|i| (2, 3u64 << (2 * i))).collect();
        cores.push((1, 1 << 29));
        assert_eq!(mapping(cores.clone(), !3), None);
        assert_eq!(mapping(cores.clone(), 0), None);
        let map = mapping(cores.clone(), !1).unwrap();
        assert_eq!(map[0], 2);
        assert_eq!(map[13], 3 << 26);
        cores[1] = cores[0];
        assert_eq!(mapping(cores, u64::MAX), None);
    }

    #[test]
    fn narrowing_and_expanding_permissions_refreshes_the_mapping() {
        let describe = || Some((0..14).map(|i| (1, 1u64 << i)).collect());
        for first in [0x3fff, 0x1fff] {
            let cores = OnceLock::new();
            let initial = current_mapping(&cores, describe, || Some(first));
            assert_eq!(initial.is_some(), first == 0x3fff);
            for allowed in [Some(0x1fff), None, Some(0x3fff)] {
                for bit in [1, 1 << 13] {
                    let result = request(
                        true,
                        Some(wish(bit, 0)),
                        || current_mapping(&cores, || panic!(), || allowed),
                        |mask| {
                            assert_eq!(mask.unwrap().Mask, bit);
                            1
                        },
                        || 0,
                    );
                    assert_eq!(result, i32::from(allowed == Some(0x3fff)));
                }
            }
        }
    }

    #[test]
    fn only_translated_console_requests_change_the_mask() {
        let map = std::array::from_fn(|i| 1u64 << (2 * i));
        let set = |mask: Option<GROUP_AFFINITY>| {
            let mask = mask.unwrap();
            assert_eq!((mask.Mask, mask.Group), (17, 0));
            0
        };
        assert_eq!(
            request(true, Some(wish(5, 0)), || Some(map), set, || panic!()),
            0
        );
        for group in [0, 1] {
            let cores = || (group != 0).then_some(map);
            assert_eq!(
                request(true, Some(wish(1, group)), cores, |_| panic!(), || 7),
                7
            );
        }
        for mask in [0, 1 << 14, usize::MAX] {
            let set = |arg: Option<GROUP_AFFINITY>| {
                assert_eq!(arg.unwrap().Mask, mask);
                4
            };
            assert_eq!(
                request(true, Some(wish(mask, 0)), || panic!(), set, || panic!()),
                4
            );
        }
        assert_eq!(
            request(
                true,
                None,
                || panic!(),
                |mask| i32::from(mask.is_some()),
                || panic!()
            ),
            0
        );
    }
}
