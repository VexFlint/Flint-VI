//! The pause menu rows of the Flint layer: its settings and Exit Game.
//!
//! Normal and Native build this same file. What differs between them (opening
//! the panel, ending the game, the title's language) is in `super::pause_host`.

// The path holds for both hosts: Native reads this file through a path of its own.
#[path = "pause/resources.rs"]
mod resources;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use larp_loader::{
    LoadedImage,
    callhook::{self, Regs},
    detour,
};

// Series 1.0.2.1: the pause menu's own resources, found by content hash.
const OPEN_LARP_SETTINGS: u32 = 0xb7feaa4a;
const LABEL_KEY: u32 = 0x53860577;
const EXIT_LARP_GAME: u32 = 0x2a52d971;
const EXIT_LABEL_KEY: u32 = 0x70632269;
// The stock pause row's PM_INDX_SET text key, resolved by the game's language.
const SETTINGS_LABEL_KEY: u32 = 0x2226fb22;
static LABELS: Mutex<Vec<std::ffi::CString>> = Mutex::new(Vec::new());
type DestroyReader = unsafe extern "system" fn(*mut u8);
static ORIGINAL_DESTROY: AtomicUsize = AtomicUsize::new(0);
type LookupText = unsafe extern "system" fn(*mut u8, u32, u32) -> *const std::ffi::c_char;
static ORIGINAL_LOOKUP: AtomicUsize = AtomicUsize::new(0);
type ReadStream = unsafe extern "system" fn(*mut u64, *mut u8, u32) -> u32;
static READ_STREAM: OnceLock<ReadStream> = OnceLock::new();
static STREAMS: Mutex<Vec<(Box<[u64; 6]>, Vec<u8>)>> = Mutex::new(Vec::new());
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Installs the action receiver before the title executes.
///
/// # Safety
///
/// The image must be the mapped, relocated Series 1.0.2.1 build. No title
/// thread may use the resources or the script event slot until this returns.
pub unsafe fn install(image: &LoadedImage) -> Result<(), &'static str> {
    let read = image
        .code_address(0x051d_2260)
        .map_err(|_| "invalid RBF stream reader")?;
    // SAFETY: this is the stream's read function on the identified build.
    let read = unsafe { std::mem::transmute::<usize, ReadStream>(read) };
    READ_STREAM
        .set(read)
        .map_err(|_| "pause resource reader already configured")?;
    let destructor = image
        .code_address(0x0164_2120)
        .map_err(|_| "invalid RBF reader destructor")?;
    // SAFETY: the title is stopped and the entry's whole instructions are checked.
    unsafe {
        detour(
            destructor,
            &[0x56, 0x57, 0x48, 0x83, 0xec, 0x28],
            &[],
            destroy_rbf_reader as *const () as usize,
            &ORIGINAL_DESTROY,
        )
    }
    .map_err(|_| "failed to hook RBF reader destructor")?;
    let text = image
        .code_address(0x0375_d280)
        .map_err(|_| "invalid UI text resolver")?;
    // SAFETY: the title is stopped and the original instructions and ABI are known.
    unsafe {
        detour(
            text,
            &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40],
            &[],
            lookup_text as *const () as usize,
            &ORIGINAL_LOOKUP,
        )
    }
    .map_err(|_| "failed to install pause label resolver")?;
    // SAFETY: both verified calls construct the RBF reader before reading
    // its input stream, and the title is still stopped.
    for rva in [0x0406_5888, 0x016b_31e8] {
        let site = image
            .code_address(rva)
            .map_err(|_| "invalid RBF constructor call")?;
        let constructor = image
            .code_address(0x016b_3200)
            .map_err(|_| "invalid RBF constructor")?;
        unsafe { callhook::redirect_call(site, constructor, observe_rbf_stream) }
            .map_err(|_| "failed to trace RBF input stream")?;
    }
    ACTIVE.store(true, Ordering::Release);
    // The pause menu's own open event, through the shared dispatcher.
    super::pause_host::register(takes_event);
    Ok(())
}

unsafe extern "C" fn observe_rbf_stream(regs: *mut Regs) {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: the verified calls pass a live stream as argument two.
    let stream = unsafe { (*regs).rdx as *const [u64; 6] };
    if stream.is_null() {
        return;
    }
    // SAFETY: this prefix of the stream includes the pointer, file offset,
    // buffer cursor, filled length and capacity used by the title reader.
    let fields = unsafe { stream.read_unaligned() };
    let buffer = fields[2] as *const u8;
    let position = fields[4] as u32;
    let size = (fields[4] >> 32) as usize;
    let capacity = fields[5] as u32 as usize;
    if buffer.is_null()
        || fields[3] != 0
        || position != 4
        || size < resources::PREFIX_LEN
        || !(size..=65_536).contains(&capacity)
    {
        return;
    }
    // SAFETY: the title's buffer reports `size` initialized bytes.
    let first = unsafe { std::slice::from_raw_parts(buffer, size) };
    if !first.starts_with(b"RBF0") {
        return;
    }
    let prefix = blake3::hash(&first[..resources::PREFIX_LEN]);
    let Some(resource) = resources::RESOURCES.iter().find(|r| r.matches(prefix)) else {
        return;
    };
    let patched = if let Some(patched) = resource.patched.get() {
        patched
    } else {
        let Some(read) = READ_STREAM.get() else {
            return;
        };
        // Read through a copy of the position and a separate refill buffer.
        // The title passes the stream's explicit byte offset to its backing reader.
        let mut staging = vec![0u8; capacity];
        staging[..size].copy_from_slice(first);
        let mut reader = fields;
        reader[2] = staging.as_mut_ptr() as u64;
        let mut original = vec![0u8; resource.size];
        // SAFETY: the copied stream refers to the same live backing reader,
        // uses our refill buffer and writes within `original`.
        let read_count = unsafe {
            read(
                reader.as_mut_ptr(),
                original.as_mut_ptr().add(position as usize),
                (original.len() - position as usize) as u32,
            )
        };
        if read_count as usize != original.len() - position as usize {
            tracing::warn!("pause menu: incomplete RBF resource read");
            return;
        }
        original[..position as usize].copy_from_slice(b"RBF0");
        let Some(patched) = resource.patch(&original) else {
            tracing::warn!("pause menu: RBF resource failed its content check");
            return;
        };
        tracing::info!(
            bytes = patched.len(),
            "pause menu: patched native RBF resource"
        );
        resource.patched.get_or_init(|| patched)
    };
    // The patched bytes are shared and immutable, so the shadow gets its own
    // copy as the buffer: the title's reader refills through `fields[2]` up to
    // `fields[5]` and writes the cursor and filled length at `fields[4]`, so
    // it must never be handed the shared resource. Filled length and capacity
    // are the patched length, which keeps `size <= capacity` and means a
    // refill can never write past it.
    let mut buffer = patched.to_vec();
    let mut shadow = Box::new(fields);
    shadow[2] = buffer.as_mut_ptr() as u64;
    shadow[4] = ((buffer.len() as u64) << 32) | u64::from(position);
    shadow[5] = buffer.len() as u64;
    // SAFETY: the constructor stores argument two as its input stream.
    unsafe { (*regs).rdx = shadow.as_ptr() as u64 };
    STREAMS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((shadow, buffer));
}

unsafe extern "system" fn destroy_rbf_reader(reader: *mut u8) {
    // SAFETY: the destructor is called with a live reader, whose input stream
    // is the pointer at offset 8.
    let stream = if reader.is_null() {
        0
    } else {
        unsafe { reader.cast::<u64>().add(1).read_unaligned() }
    };
    let original = ORIGINAL_DESTROY.load(Ordering::Acquire);
    // SAFETY: the function the detour displaced, called as the title would.
    unsafe { std::mem::transmute::<usize, DestroyReader>(original)(reader) };
    // The original destructor has finished with the reader; only now can the
    // shadow stream it still points at be dropped.
    release_shadow_stream(stream);
}

fn release_shadow_stream(stream: u64) {
    let mut streams = STREAMS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(index) = streams
        .iter()
        .position(|(shadow, _)| shadow.as_ptr() as u64 == stream)
    {
        streams.swap_remove(index);
    }
}

unsafe extern "system" fn lookup_text(
    cache: *mut u8,
    key: u32,
    policy: u32,
) -> *const std::ffi::c_char {
    if key == EXIT_LABEL_KEY {
        return exit_label();
    }
    // SAFETY: the detour publishes the original trampoline before it patches
    // the entry, and the trampoline has the title's text lookup ABI.
    let original = unsafe {
        std::mem::transmute::<usize, LookupText>(ORIGINAL_LOOKUP.load(Ordering::Acquire))
    };
    // SAFETY: the replacement receives the original three arguments. The
    // stock settings key is valid in the same pause-menu text catalog.
    let stock = unsafe {
        original(
            cache,
            if key == LABEL_KEY {
                SETTINGS_LABEL_KEY
            } else {
                key
            },
            policy,
        )
    };
    if key != LABEL_KEY {
        return stock;
    }
    if stock.is_null() {
        return c"Settings PC".as_ptr();
    }
    // SAFETY: a successful title lookup returns a NUL-terminated string.
    let stock = unsafe { std::ffi::CStr::from_ptr(stock) }.to_bytes();
    localized_label(stock)
}

/// Returns a stable NUL-terminated pointer for `bytes`, caching it in [`LABELS`].
fn cached_label(bytes: &[u8], fallback: &'static std::ffi::CStr) -> *const std::ffi::c_char {
    if bytes.is_empty() {
        return fallback.as_ptr();
    }
    let mut labels = LABELS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(label) = labels.iter().find(|label| label.as_bytes() == bytes) {
        return label.as_ptr();
    }
    // CString owns a separate allocation. Its bytes stay live for the
    // title even when it retains a pointer across language changes.
    let Ok(label) = std::ffi::CString::new(bytes) else {
        return fallback.as_ptr();
    };
    let ptr = label.as_ptr();
    labels.push(label);
    ptr
}

/// The Exit Game label in each language the layer ships (`locales/*.json`,
/// key `pause.exit_game`; a test keeps the two in step).
const EXIT_LABELS: [(&str, &str); 11] = [
    ("de", "Spiel beenden"),
    ("en", "Exit Game"),
    ("es", "Salir del juego"),
    ("fr", "Quitter le jeu"),
    ("it", "Esci dal gioco"),
    ("pl", "Wyjdź z gry"),
    ("pt-BR", "Sair do jogo"),
    ("ru", "Выйти из игры"),
    ("tr", "Oyundan çık"),
    ("zh-CN", "退出游戏"),
    ("zh-TW", "結束遊戲"),
];

/// The Exit Game label for a Windows locale name such as `pt-BR` or
/// `zh-Hant-TW`; English where the language has no entry.
fn exit_text(locale: &str) -> &'static str {
    let lower = locale.trim().replace('_', "-").to_ascii_lowercase();
    let mut parts = lower.split('-');
    let tag = match parts.next().unwrap_or_default() {
        "pt" => "pt-BR",
        "zh" => {
            let region: Vec<&str> = parts.collect();
            if region
                .iter()
                .any(|p| matches!(*p, "tw" | "hk" | "mo" | "hant"))
            {
                "zh-TW"
            } else {
                "zh-CN"
            }
        }
        other => other,
    };
    EXIT_LABELS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(tag))
        .map_or("Exit Game", |&(_, label)| label)
}

/// The locale the title itself reads for its own text language
/// (`LARP_GAME_LANGUAGE`, else the host's user locale).
fn title_locale() -> String {
    let mut buffer = [0u16; 85];
    let written = super::pause_host::locale_name(buffer.as_mut_ptr(), buffer.len() as i32);
    match usize::try_from(written) {
        Ok(len) if len > 1 => String::from_utf16_lossy(&buffer[..len - 1]),
        _ => String::new(),
    }
}

/// The Exit Game pause-menu label for `locale`, as a stable C string.
fn exit_label_for(locale: &str) -> *const std::ffi::c_char {
    cached_label(exit_text(locale).as_bytes(), c"Exit Game")
}

/// The Exit Game pause-menu label, in the language the title is set to.
fn exit_label() -> *const std::ffi::c_char {
    exit_label_for(&title_locale())
}

/// The title's own word for settings, in whatever language it is set to.
fn localized_label(stock: &[u8]) -> *const std::ffi::c_char {
    if stock.is_empty() {
        return c"Settings PC".as_ptr();
    }
    let mut label = stock.to_vec();
    label.extend_from_slice(b" PC");
    cached_label(&label, c"Settings PC")
}

/// Takes the pause menu's own events (`Settings PC` and `Exit Game`); every
/// other event is the title's.
fn takes_event(event: u32) -> bool {
    if !ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    if event == OPEN_LARP_SETTINGS {
        tracing::info!("pause menu: opening Flint settings");
        super::pause_host::open_settings();
        return true;
    }
    if event == EXIT_LARP_GAME {
        tracing::info!("pause menu: exiting game");
        super::pause_host::exit_game("pause menu: exit game");
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    fn joaat_lower(s: &[u8]) -> u32 {
        let mut h = 0u32;
        for &b in s {
            h = h.wrapping_add(u32::from(b.to_ascii_lowercase()));
            h = h.wrapping_add(h << 10);
            h ^= h >> 6;
        }
        h = h.wrapping_add(h << 3);
        h ^= h >> 11;
        h.wrapping_add(h << 15)
    }

    #[test]
    fn pause_event_and_label_hashes_match_rage_joaat() {
        assert_eq!(joaat_lower(b"LARP_OPEN_SETTINGS"), OPEN_LARP_SETTINGS);
        assert_eq!(joaat_lower(b"LARP_PAUSE_SETTINGS"), LABEL_KEY);
        assert_eq!(joaat_lower(b"LARP_EXIT_GAME"), EXIT_LARP_GAME);
        assert_eq!(joaat_lower(b"LARP_PAUSE_EXIT"), EXIT_LABEL_KEY);
    }

    #[test]
    fn pause_label_follows_the_titles_translation() {
        for (stock, expected) in [
            (c"Settings", c"Settings PC"),
            (c"Ajustes", c"Ajustes PC"),
            (c"Paramètres", c"Paramètres PC"),
            (c"設定", c"設定 PC"),
            (c"", c"Settings PC"),
        ] {
            let label = localized_label(stock.to_bytes());
            assert_eq!(unsafe { CStr::from_ptr(label) }, expected);
            assert_eq!(localized_label(stock.to_bytes()), label);
        }
    }

    #[test]
    fn exit_label_is_cached_and_non_empty() {
        let a = exit_label_for("pt-BR");
        let b = exit_label_for("pt-PT");
        assert_eq!(a, b);
        assert_eq!(unsafe { CStr::from_ptr(a) }, c"Sair do jogo");
        assert!(
            !unsafe { CStr::from_ptr(exit_label_for("")) }
                .to_bytes()
                .is_empty()
        );
    }

    #[test]
    fn exit_text_follows_the_title_locale() {
        for (locale, expected) in [
            ("en-US", "Exit Game"),
            ("EN", "Exit Game"),
            ("de-DE", "Spiel beenden"),
            ("es-MX", "Salir del juego"),
            ("fr_CA", "Quitter le jeu"),
            ("it-IT", "Esci dal gioco"),
            ("pl-PL", "Wyjdź z gry"),
            ("pt-BR", "Sair do jogo"),
            ("pt-PT", "Sair do jogo"),
            ("ru-RU", "Выйти из игры"),
            ("tr-TR", "Oyundan çık"),
            ("zh-CN", "退出游戏"),
            ("zh-Hans-CN", "退出游戏"),
            ("zh", "退出游戏"),
            ("zh-TW", "結束遊戲"),
            ("zh-Hant-HK", "結束遊戲"),
            ("ja-JP", "Exit Game"),
            ("", "Exit Game"),
        ] {
            assert_eq!(exit_text(locale), expected, "{locale}");
        }
    }

    #[test]
    fn exit_labels_match_the_locale_files() {
        let files = [
            ("de", include_str!("../../../../locales/de.json")),
            ("en", include_str!("../../../../locales/en.json")),
            ("es", include_str!("../../../../locales/es.json")),
            ("fr", include_str!("../../../../locales/fr.json")),
            ("it", include_str!("../../../../locales/it.json")),
            ("pl", include_str!("../../../../locales/pl.json")),
            ("pt-BR", include_str!("../../../../locales/pt-BR.json")),
            ("ru", include_str!("../../../../locales/ru.json")),
            ("tr", include_str!("../../../../locales/tr.json")),
            ("zh-CN", include_str!("../../../../locales/zh-CN.json")),
            ("zh-TW", include_str!("../../../../locales/zh-TW.json")),
        ];
        assert_eq!(files.len(), EXIT_LABELS.len());
        for (tag, text) in files {
            let value = text
                .split("\"pause.exit_game\"")
                .nth(1)
                .and_then(|rest| rest.split('"').nth(1))
                .unwrap_or_else(|| panic!("{tag}: no pause.exit_game key"));
            let (_, label) = EXIT_LABELS.iter().find(|(known, _)| *known == tag).unwrap();
            assert_eq!(value, *label, "{tag}");
        }
    }

    #[test]
    fn the_shadow_stream_outlives_the_original_destructor() {
        let shadow = Box::new([0u64; 6]);
        let stream = shadow.as_ptr() as u64;
        let buffer = vec![0u8; 16];
        STREAMS.lock().unwrap().push((shadow, buffer));
        // The reader the title passes still holds the shadow pointer while
        // its original destructor runs; cleanup happens only afterwards.
        release_shadow_stream(stream);
        assert!(
            !STREAMS
                .lock()
                .unwrap()
                .iter()
                .any(|(s, _)| s.as_ptr() as u64 == stream)
        );
        release_shadow_stream(stream);
        assert!(STREAMS.lock().unwrap().is_empty());
    }
}
