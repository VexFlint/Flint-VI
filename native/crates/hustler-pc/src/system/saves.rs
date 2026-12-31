// VODKA Continued, 2026-12-29. Match Normal's save admission and shutdown deadline (ad61e457).
// VODKA Continued, 2026-12-29. Serve both game save interfaces through the Native slot store.
// VODKA Continued, 2026-12-29. Admit direct operations before accessing saves.
//! The game's saves on disk ("Saves" in docs/PC_SYSTEM.md): slots of named parts, each change a new folder that is there whole or not at all.
//!
//! `<saves>/<player>/<configuration>/<slot>~<hash of its name>/v<n>/` holds `manifest` (the names), `blobs` (how many) and the parts as `0`,
//! `1`, … What an update leaves alone is linked, not written again. Reads keep every numbered version.
//! Older saves with one file per part are converted on first access.
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CString, c_char, c_void};
use std::io::{Error, ErrorKind, Read as _, Result as Io, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use windows::Win32::Foundation::{E_INVALIDARG, S_OK};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::core::{HRESULT, HSTRING};

use larp_core::patience::{Patience, of_windows};

use super::tasks::{self, Block, Outcome, answer_with, lock, result_in};
use super::{game, put, text, user};

#[allow(dead_code)]
#[path = "../../../../../crates/larp-hle/src/modules/xgamesave/layout.rs"]
mod layout;
#[path = "../../../../../crates/larp-hle/src/modules/xgamesave/legacy.rs"]
mod legacy;
use layout::{BLOB_COUNT as COUNT, MANIFEST, QUOTA as LIMIT, container_dir as slot_folder, file_name as safe};

const fn answer(number: u32) -> HRESULT {
    HRESULT(0x8083_0000_u32.wrapping_add(number) as i32)
}
const BAD_NAME: HRESULT = answer(1);
const NO_ACCESS: HRESULT = answer(2);
const DISK_FULL: HRESULT = answer(3);
const TOO_MUCH_AT_ONCE: HRESULT = answer(5);
const OVER_THE_LIMIT: HRESULT = answer(6);
const NO_ROOM_GIVEN: HRESULT = answer(7);
const NO_SUCH_PART: HRESULT = answer(8);

/// What one update may write.
const AT_ONCE: usize = 16 << 20;

/// How long one thing the game asks for waits until others let go of a file.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });

// ---- In turn -----------------------------------------------------------------------------------------------------------------------------

/// Whoever touches the saves does so in the order it was asked for: a slot read after an update was handed in is read as updated.
#[derive(Default)]
struct Line {
    turns: Mutex<Turns>,
    moved: Condvar,
}

#[derive(Default)]
struct Turns {
    issued: u64,
    finished: u64,
    deadline: Option<Instant>,
}

static LINE: LazyLock<Line> = LazyLock::new(Line::default);

struct Ticket<'a>(&'a Line, u64);
struct Turn<'a>(&'a Line);

impl Line {
    // Even listing, quota queries and reads can convert a legacy slot and retire its originals.
    // Keep the conversion under its caller's ticket, including an update already accepted before close.
    fn ticket(&self) -> Result<Ticket<'_>, HRESULT> {
        let mut turns = lock(&self.turns);
        if turns.deadline.is_some() {
            return Err(HRESULT(tasks::xasync::E_ABORT));
        }
        turns.issued += 1;
        Ok(Ticket(self, turns.issued - 1))
    }

    fn enter(&self) -> Result<Turn<'_>, HRESULT> {
        Ok(self.ticket()?.come())
    }

    /// As in Normal's xgamesave/order.rs, console signals only flush. Repeated shutdowns share one deadline.
    fn drain(&self, at_most: Duration, closing: bool) -> bool {
        let mut turns = lock(&self.turns);
        let through = turns.issued;
        let timeout = if closing {
            let deadline = *turns.deadline.get_or_insert_with(|| Instant::now() + at_most);
            deadline.saturating_duration_since(Instant::now())
        } else {
            at_most
        };
        let (turns, _) = self.moved.wait_timeout_while(turns, timeout, |t| t.finished < through).unwrap_or_else(|e| e.into_inner());
        turns.finished >= through
    }
}

impl<'a> Ticket<'a> {
    fn come(self) -> Turn<'a> {
        let _ready = self.0.moved.wait_while(lock(&self.0.turns), |turns| turns.finished != self.1).unwrap_or_else(|e| e.into_inner());
        Turn(self.0)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        lock(&self.0.turns).finished += 1;
        self.0.moved.notify_all();
    }
}

pub fn settle(at_most: Duration) -> bool {
    LINE.drain(at_most, false)
}

pub(super) fn shutdown(at_most: Duration) -> bool {
    LINE.drain(at_most, true)
}

// ---- On disk -----------------------------------------------------------------------------------------------------------------------------

fn is_slot_folder(file: &str) -> bool {
    file.rsplit_once('~').is_some_and(|(_, hash)| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The number of a version's folder.
fn version(file: &str) -> Option<u64> {
    let digits = file.strip_prefix('v')?;
    (!digits.starts_with('0') && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.parse().ok())?
}

/// The slot's name, the one to show, then those of its parts, each behind its length.
fn manifest<'a>(name: &'a str, shown: &'a str, parts: impl Iterator<Item = &'a str>) -> Vec<u8> {
    let mut out = Vec::new();
    for name in [name, shown].into_iter().chain(parts) {
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
    }
    out
}

fn names_in(mut manifest: &[u8]) -> Option<Vec<String>> {
    let mut names = Vec::new();
    while !manifest.is_empty() {
        let (len, rest) = manifest.split_first_chunk::<4>()?;
        let (name, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
        names.push(String::from_utf8(name.to_vec()).ok()?);
        manifest = rest;
    }
    (names.len() >= 2).then_some(names)
}

/// A slot as it was last written whole.
#[derive(Debug)]
struct Saved {
    folder: PathBuf,
    number: u64,
    /// The highest number a version of it bears, whole or not.
    highest: u64,
    name: String,
    shown: String,
    /// The parts' names and sizes.
    parts: Vec<(String, u64)>,
}

impl Saved {
    fn bytes(&self) -> u64 {
        self.parts.iter().map(|(_, size)| size).sum()
    }
}

/// A file or folder itself: something that leads elsewhere is not a save's. (A file OneDrive looks after is marked as well, but it is itself.)
fn itself(path: &Path) -> Io<Option<std::fs::Metadata>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_symlink() => Err(Error::other(format!("{} leads elsewhere", path.display()))),
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn record(path: &Path) -> Io<Option<Vec<u8>>> {
    Ok(match itself(path)? {
        Some(meta) if meta.is_file() => Some(std::fs::read(path)?),
        _ => None,
    })
}

/// A version's names and sizes, if all of it is there.
fn whole(folder: &Path) -> Io<Option<Saved>> {
    if !itself(folder)?.is_some_and(|meta| meta.is_dir()) {
        return Ok(None);
    }
    let Some(mut names) = record(&folder.join(MANIFEST))?.as_deref().and_then(names_in) else { return Ok(None) };
    let parts = names.split_off(2);
    // (A manifest cut off between two names reads well; the oldest saves have no count.)
    if record(&folder.join(COUNT))?.is_some_and(|count| count != (parts.len() as u32).to_le_bytes()) {
        return Ok(None);
    }
    let (Some(shown), Some(name)) = (names.pop(), names.pop()) else { return Ok(None) };
    let of = slot_folder(Path::new(""), &name);
    if folder.parent().and_then(Path::file_name).zip(of.file_name()).is_none_or(|(is, should)| !is.eq_ignore_ascii_case(should)) {
        return Ok(None);
    }
    let mut sized = Vec::with_capacity(parts.len());
    for (n, part) in parts.into_iter().enumerate() {
        match itself(&folder.join(n.to_string()))? {
            Some(meta) if meta.is_file() => sized.push((part, meta.len())),
            _ => return Ok(None),
        }
    }
    Ok(Some(Saved { folder: folder.to_owned(), number: 0, highest: 0, name, shown, parts: sized }))
}

/// The versions in a slot's folder, the newest first.
fn versions(slot: &Path) -> Io<Vec<u64>> {
    let mut found = Vec::new();
    if itself(slot)?.is_none() {
        return Ok(found);
    }
    match std::fs::read_dir(slot) {
        Ok(entries) => {
            for entry in entries {
                found.extend(version(&entry?.file_name().to_string_lossy()));
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    found.sort_unstable_by(|a, b| b.cmp(a));
    Ok(found)
}

/// The newest version that is whole. An error if there are versions and none is (`InvalidData`): nobody may take the slot for empty then.
fn latest(slot: &Path) -> Io<Option<Saved>> {
    let versions = versions(slot)?;
    for &number in &versions {
        if let Some(saved) = whole(&slot.join(format!("v{number}")))? {
            return Ok(Some(Saved { number, highest: versions[0], ..saved }));
        }
    }
    if versions.is_empty() { Ok(None) } else { Err(Error::new(ErrorKind::InvalidData, "none of its versions is whole")) }
}

/// Called only when there are no numbered versions, even incomplete ones.
fn migrate(root: &Path, name: &str, slot: &Path, patience: &Patience) -> Io<Option<Saved>> {
    let Some(old) = legacy::legacy_dir(root, name)? else { return Ok(None) };
    let migrated = legacy::migrate_files(&old, |shown, blobs| {
        let parts: Vec<_> = blobs.iter().map(|(n, _, data)| (n.as_str(), Part::New(data))).collect();
        commit(slot, 1, name, shown, &parts, patience)
    })?;
    if !migrated {
        return Ok(None);
    }
    let saved = patience.with(|| latest(slot))?.ok_or_else(|| Error::other("missing converted save"))?;
    Ok(Some(saved))
}

/// Retry the entire lookup, checking for a committed version before every conversion attempt.
fn lookup(root: &Path, slot: &Path, name: Option<&str>, patience: &Patience) -> Io<Option<Saved>> {
    patience.with(|| match (latest(slot)?, name) {
        (None, Some(name)) => migrate(root, name, slot, patience),
        (saved, _) => Ok(saved),
    })
}

/// A numbered folder and an older slot may refer to the same Windows path with different casing.
fn folders(root: &Path) -> Io<Vec<(PathBuf, Option<String>)>> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut all = BTreeMap::<String, (PathBuf, Option<String>)>::new();
    for entry in entries {
        let entry = entry?;
        let file = entry.file_name();
        let Some(file) = file.to_str() else { continue };
        if is_slot_folder(file) {
            all.entry(file.to_ascii_lowercase()).or_default().0 = entry.path();
        } else if let Some(name) = layout::legacy_name(file) {
            let slot = slot_folder(root, &name);
            let key = slot.file_name().unwrap().to_string_lossy().to_ascii_lowercase();
            all.entry(key).or_insert((slot, None)).1 = Some(name);
        }
    }
    Ok(all.into_values().collect())
}

/// Every slot that has something in it, by name.
///
/// Whoever gets a list without a slot takes it for empty, and the game offers to save there. So it is an error at first when Windows keeps a slot from
/// being looked at. But the game asks for this list before all it does with saves, and one slot on a bad place of the disk must not take the others
/// along: `known` has those there was an error for already, and they are left out until all of them can be read. ([`write`] does not write to one it
/// cannot look at all the same.)
fn slots(root: &Path, patience: &Patience, known: &Mutex<BTreeSet<PathBuf>>) -> Io<Vec<Saved>> {
    let (mut found, mut first) = (Vec::new(), None);
    let once = Patience::of(Duration::ZERO);
    for (slot, name) in patience.with(|| folders(root))? {
        let left_out = lock(known).contains(&slot);
        let saved = lookup(root, &slot, name.as_deref(), if left_out { &once } else { patience });
        match if left_out { saved.and_then(readable) } else { saved } {
            Ok(saved) => {
                if left_out {
                    lock(known).remove(&slot);
                }
                found.extend(saved);
            }
            Err(e) => {
                tracing::warn!("saves: {}: {e}", slot.display());
                if of_windows(&e) && !left_out {
                    lock(known).insert(slot);
                    first = first.or(Some(e));
                }
            }
        }
    }
    // (Behind all of them: ten with the same trouble are one error.)
    if let Some(e) = first {
        return Err(e);
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// (A look at a slot reads its names, and only asks how large its parts are.)
fn readable(saved: Option<Saved>) -> Io<Option<Saved>> {
    if let Some(slot) = &saved {
        for (n, (_, size)) in slot.parts.iter().enumerate() {
            if part_size(*size).is_err() {
                return Err(Error::new(ErrorKind::InvalidData, "part too large"));
            }
            let mut part = std::fs::File::open(slot.folder.join(n.to_string()))?.take(size + 1);
            if std::io::copy(&mut part, &mut std::io::sink())? != *size {
                return Err(Error::new(ErrorKind::InvalidData, "a part changed while it was read"));
            }
        }
    }
    Ok(saved)
}

/// Those that could not be looked at, or of which the game could not have a part.
static OUT_OF_REACH: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn usage(root: &Path, patience: &Patience) -> (usize, u64) {
    folders(root)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(slot, name)| lookup(root, &slot, name.as_deref(), patience).ok()?)
        .fold((0, 0), |(count, bytes), saved| (count + 1, bytes + saved.bytes()))
}

/// How many bytes all slots have together that can be looked at now.
fn used(root: &Path) -> u64 {
    usage(root, &Patience::of(Duration::ZERO)).1
}

fn failed(what: &str, e: &Error) -> HRESULT {
    tracing::warn!("saves: {what}: {e}");
    if e.kind() == ErrorKind::StorageFull { DISK_FULL } else { NO_ACCESS }
}

pub(super) fn free_on_disk(folder: &Path) -> u64 {
    let mut free = u64::MAX;
    // SAFETY: a path and a place of our own.
    if let Err(e) = unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&mut free), None, None) } {
        tracing::warn!("the room left on {} is not known: {e}", folder.display());
        return u64::MAX;
    }
    free
}

/// Whether the disk of a folder has room for what is kept only to save time. The last of it belongs to the saves, and to Windows.
pub(crate) fn roomy(folder: &Path) -> bool {
    const STAYS: u64 = 4 << 30;
    free_on_disk(folder) >= STAYS
}

fn room_left(root: &Path) -> u64 {
    LIMIT.saturating_sub(used(root)).min(free_on_disk(root))
}

/// A change to a slot: parts with what they hold from now on, or that they go.
type Changes = Vec<(String, Option<Vec<u8>>)>;

enum Part<'a> {
    New(&'a [u8]),
    Kept(PathBuf),
}

/// Of each slot this process has written to: the version there was before that.
static AS_IT_BEGAN: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());

/// Writes a slot's next version beside the one there is, then puts it in its place. What stays is linked.
fn write(root: &Path, name: &str, shown: Option<&str>, changes: &Changes) -> Result<(), HRESULT> {
    let (slot, patience) = (slot_folder(root, name), Patience::of(PATIENCE));
    let (before, highest) = match lookup(root, &slot, Some(name), &patience) {
        Ok(before) => {
            let highest = before.as_ref().map_or(0, |saved| saved.highest);
            (before, highest)
        }
        Err(e) if e.kind() == ErrorKind::InvalidData => {
            if versions(&slot).map_err(|e| failed(name, &e))?.is_empty()
                || legacy::legacy_with_blobs(root, name).map_err(|e| failed(name, &e))?.is_some()
            {
                return Err(NO_ACCESS);
            }
            (None, set_aside(&slot, &patience).map_err(|e| failed(name, &e))?)
        }
        Err(e) => return Err(failed(name, &e)),
    };
    if before.as_ref().is_some_and(|before| before.name != name) {
        return Err(NO_ACCESS);
    }
    let mut parts: Vec<(&str, Part)> = Vec::new();
    let mut goes = 0;
    for (n, (part, size)) in before.iter().flat_map(|before| before.parts.iter().enumerate().map(move |(n, part)| (before.folder.join(n.to_string()), part))) {
        if changes.iter().any(|(changed, _)| changed == part) {
            goes += size;
        } else {
            parts.push((part, Part::Kept(n)));
        }
    }
    // (The last word on a part counts.)
    for (at, (part, now)) in changes.iter().enumerate() {
        if let Some(now) = now
            && !changes[at + 1..].iter().any(|(later, _)| later == part)
        {
            parts.push((part, Part::New(now)));
        }
    }
    parts.sort_by(|a, b| a.0.cmp(b.0));
    let written: usize = parts.iter().map(|(_, part)| if let Part::New(now) = part { now.len() } else { 0 }).sum();
    if written > AT_ONCE {
        return Err(TOO_MUCH_AT_ONCE);
    }
    if written as u64 > LIMIT.saturating_sub(used(root)) + goes {
        return Err(OVER_THE_LIMIT);
    }
    if written as u64 > free_on_disk(root) {
        return Err(DISK_FULL);
    }
    let number = highest.checked_add(1).ok_or(NO_ACCESS)?;
    let shown = shown.or(before.as_ref().map(|before| &*before.shown)).unwrap_or("");
    commit(&slot, number, name, shown, &parts, &patience).map_err(|e| failed(name, &e))?;
    // The versions before it have had their time, but for two: the last one, and the one there was when the game started. If one evening's saves turn out
    // to be of no use, whatever the reason, those of the evening before are still there. (One that cannot go yet goes with the next.)
    let last = before.map_or(0, |before| before.number);
    let began = *lock(&AS_IT_BEGAN).entry(slot.clone()).or_insert(last);
    for old in versions(&slot).unwrap_or_default().into_iter().filter(|&old| old < number && old != last && old != began) {
        let _ = std::fs::remove_dir_all(slot.join(format!("v{old}")));
    }
    Ok(())
}

/// Puts the versions of a slot out of the way when none of them is whole. Nobody deletes them: somebody may still make something of them. The highest
/// number among them.
fn set_aside(slot: &Path, patience: &Patience) -> Io<u64> {
    let all = versions(slot)?;
    for number in &all {
        let of = |more: &str| slot.join(format!("v{number}{more}"));
        patience.with(|| std::fs::rename(of(""), of(".broken")))?;
    }
    tracing::warn!("saves: {}: none of its {} versions is whole: they are set aside, and it begins anew", slot.display(), all.len());
    Ok(all.first().copied().unwrap_or(0))
}

fn commit(slot: &Path, number: u64, name: &str, shown: &str, parts: &[(&str, Part)], patience: &Patience) -> Io<()> {
    let made = slot.join(format!("v{number}.new"));
    patience.with(|| {
        if itself(&made)?.is_some() {
            std::fs::remove_dir_all(&made)?;
        }
        std::fs::create_dir_all(&made)
    })?;
    let write = |file: &str, bytes: &[u8]| {
        let mut file = std::fs::File::create(made.join(file))?;
        file.write_all(bytes)?;
        file.sync_all()
    };
    for (n, (_, part)) in parts.iter().enumerate() {
        let n = n.to_string();
        patience.with(|| match part {
            Part::New(bytes) => write(&n, bytes),
            // (Not every disk has links.)
            Part::Kept(from) => std::fs::hard_link(from, made.join(&n)).or_else(|_| write(&n, &std::fs::read(from)?)),
        })?;
    }
    patience.with(|| write(COUNT, &(parts.len() as u32).to_le_bytes()))?;
    patience.with(|| write(MANIFEST, &manifest(name, shown, parts.iter().map(|(part, _)| *part))))?;
    let version = slot.join(format!("v{number}"));
    patience.with(|| std::fs::rename(&made, &version))?;
    // (Before anything older goes.)
    let there = patience.with(|| whole(&version))?.is_some_and(|there| there.parts.len() == parts.len());
    if there { Ok(()) } else { Err(Error::other("what was written is not there as a whole")) }
}

/// A slot goes at once under another name, then for good.
fn remove(root: &Path, name: &str) -> Result<(), HRESULT> {
    let slot = slot_folder(root, name);
    let patience = Patience::of(PATIENCE);
    let saved = patience.with(|| latest(&slot)).map_err(|e| failed(name, &e))?;
    if saved.as_ref().is_some_and(|saved| saved.name != name) {
        return Err(NO_ACCESS);
    }
    patience.with(|| legacy::quarantine_legacy(root, name, &slot)).map_err(|e| failed(name, &e))?;
    if saved.is_none() {
        return Ok(());
    }
    let gone = slot.with_extension("gone");
    let moved = patience.with(|| {
        let _ = std::fs::remove_dir_all(&gone);
        std::fs::rename(&slot, &gone)
    });
    match moved {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&gone);
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(failed(name, &e)),
    }
}

// As in Normal's XGameSave read checks from borxR, reject an unrepresentable
// part before allocating a buffer or returning any matches to the caller.
fn part_size(bytes: u64) -> Result<u32, HRESULT> {
    u32::try_from(bytes).map_err(|_| NO_ACCESS)
}

/// Parts of a slot with what they hold: those asked for, in that order, or all.
fn read(root: &Path, name: &str, wanted: Option<Vec<String>>) -> Result<Vec<(String, Vec<u8>)>, HRESULT> {
    let (slot, patience) = (slot_folder(root, name), Patience::of(PATIENCE));
    // (The game reads a part of every slot for its list, and gives the list up if it cannot.)
    let failed = |e: Error| {
        if of_windows(&e) {
            lock(&OUT_OF_REACH).insert(slot.clone());
        }
        failed(name, &e)
    };
    let saved = lookup(root, &slot, Some(name), &patience).map_err(&failed)?.ok_or(NO_SUCH_PART)?;
    let wanted: Vec<usize> = match wanted {
        None => (0..saved.parts.len()).collect(),
        Some(names) => {
            let place = |name: &String| saved.parts.iter().position(|(part, _)| part == name);
            names.iter().map(place).collect::<Option<_>>().ok_or(NO_SUCH_PART)?
        }
    };
    for &n in &wanted {
        part_size(saved.parts[n].1)?;
    }
    let read = |n: usize| {
        let (part, size) = &saved.parts[n];
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(*size as usize + 1).map_err(Error::other)?;
        std::fs::File::open(saved.folder.join(n.to_string()))?.take(size + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != *size {
            return Err(Error::new(ErrorKind::InvalidData, "a part changed while it was read"));
        }
        Ok((part.clone(), bytes))
    };
    wanted.into_iter().map(|n| patience.with(|| read(n))).collect::<Io<_>>().map_err(failed)
}

// ---- As the game asks for it -------------------------------------------------------------------------------------------------------------

/// The saves of a player and a configuration, one slot of them, and changes to it.
pub(super) struct Store {
    root: PathBuf,
}
pub(super) struct Slot {
    root: PathBuf,
    name: String,
}
#[derive(Clone)]
pub(super) struct Update {
    root: PathBuf,
    name: String,
    shown: Option<String>,
    changes: Changes,
}

#[repr(C)]
pub(super) struct SlotInfo {
    name: *const c_char,
    shown: *const c_char,
    parts: u32,
    bytes: u64,
    /// Seconds since 1970.
    changed: i64,
    elsewhere_newer: bool,
}
#[repr(C)]
pub(super) struct PartInfo {
    name: *const c_char,
    bytes: u32,
}
/// A part as it is read: behind all of them stand their names and contents.
#[repr(C)]
struct PartRead {
    name: usize,
    bytes: u32,
    padding: u32,
    data: usize,
}

type OfSlot = extern "system" fn(*const SlotInfo, *mut c_void) -> bool;
type OfPart = extern "system" fn(*const PartInfo, *mut c_void) -> bool;

fn give<T>(value: T) -> usize {
    Box::into_raw(Box::new(value)) as usize
}

/// # Safety
/// `handle` is nothing or one of [`give`]'s that has not been closed.
unsafe fn held<'a, T>(handle: *const T) -> Result<&'a T, HRESULT> {
    // SAFETY: by contract.
    unsafe { handle.as_ref() }.ok_or(E_INVALIDARG)
}

/// # Safety
/// As for [`held`]; nobody uses it any more.
unsafe fn close<T>(handle: *mut T) {
    if !handle.is_null() {
        // SAFETY: by contract.
        drop(unsafe { Box::from_raw(handle) });
    }
}

fn c_string(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

/// `folder/folder/file` of letters, digits and a few signs.
fn slot_name(name: *const c_char) -> Result<String, HRESULT> {
    let name = text(name).ok_or(E_INVALIDARG)?;
    let (folders, file) = name.rsplit_once('/').unwrap_or(("", &name));
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let good = name.len() <= 256
        && folders.bytes().all(|b| plain(b) || b == b'/')
        && !file.is_empty()
        && !file.ends_with('.')
        && !file.contains("..")
        && file.bytes().all(|b| plain(b) || b == b'.' || b == b'-');
    if good { Ok(name) } else { Err(BAD_NAME) }
}

pub(super) extern "system" fn open_async(_user: usize, configuration: *const c_char, _on_demand: bool, block: *mut Block) -> HRESULT {
    let open = || {
        let configuration = text(configuration).filter(|name| !name.is_empty()).unwrap_or_else(|| "default".into());
        let root = game().saves.join(format!("{:016X}", user::ID)).join(safe(&configuration));
        let patience = Patience::of(PATIENCE);
        let _turn = LINE.enter()?;
        patience.with(|| std::fs::create_dir_all(&root)).map_err(|e| failed(&configuration, &e))?;
        for entry in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.strip_suffix(".gone").is_some_and(is_slot_folder) {
                // The rest of a slot that was removed.
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        let (slots, bytes) = usage(&root, &patience);
        tracing::info!("saves: {slots} slots, {bytes} bytes, in {}", root.display());
        Ok(Outcome::sized(Store { root }, size_of::<usize>()))
    };
    answer_with(block, open)
}

/// Allocate the caller's handle only when it has space to receive it.
pub(super) extern "system" fn opened(block: *mut Block, out: *mut usize) -> HRESULT {
    let capacity = if out.is_null() { 0 } else { size_of::<usize>() };
    result_in::<Store>(block, capacity).map_or_else(|e| e, |store| put(out, give(store)))
}

pub(super) extern "system" fn close_store(store: *mut Store) {
    // SAFETY: the game's handle, given back.
    unsafe { close(store) }
}
pub(super) extern "system" fn close_slot(slot: *mut Slot) {
    // SAFETY: as above.
    unsafe { close(slot) }
}
pub(super) extern "system" fn close_update(update: *mut Arc<Update>) {
    // SAFETY: as above.
    unsafe { close(update) }
}

pub(super) extern "system" fn room_async(store: *const Store, block: *mut Block) -> HRESULT {
    answer_with(block, || {
        // SAFETY: the game's handle.
        let store = unsafe { held(store) }?;
        let _turn = LINE.enter()?;
        Ok(Outcome::of(room_left(&store.root) as i64))
    })
}
pub(super) extern "system" fn room(block: *mut Block, out: *mut i64) -> HRESULT {
    let capacity = if out.is_null() { 0 } else { size_of::<i64>() };
    result_in::<i64>(block, capacity).map_or_else(|e| e, |bytes| put(out, bytes))
}

pub(super) extern "system" fn remove_async(store: *const Store, name: *const c_char, block: *mut Block) -> HRESULT {
    answer_with(block, || {
        // SAFETY: the game's handle.
        let store = unsafe { held(store) }?;
        let name = slot_name(name)?;
        let _turn = LINE.enter()?;
        let gone = remove(&store.root, &name);
        tracing::info!("saves: {name} removed: {gone:?}");
        gone.map(|()| Outcome::nothing())
    })
}
/// The answer of work that has no more to say.
pub(super) extern "system" fn plain_answer(block: *mut Block) -> HRESULT {
    // Delete and submit have no payload. A different operation can still have
    // a provider handle, quota or read waiting for its own result method.
    let mut bytes = 0;
    let hr = tasks::size(block, &mut bytes);
    if hr.is_ok() && bytes != 0 { E_INVALIDARG } else { hr }
}

fn tell_of(root: &Path, which: Option<&str>, context: *mut c_void, tell: OfSlot) -> HRESULT {
    let about = |saved: Saved| {
        let changed = std::fs::metadata(saved.folder.join(MANIFEST)).and_then(|meta| meta.modified());
        let since = changed.ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).map_or(0, |since| since.as_secs());
        (c_string(&saved.name), c_string(&saved.shown), saved.parts.len(), saved.bytes(), since)
    };
    let found: Vec<_> = {
        let _turn = match LINE.enter() {
            Ok(turn) => turn,
            Err(e) => return e,
        };
        let patience = Patience::of(PATIENCE);
        let slots = match which {
            Some(name) => {
                let slot = slot_folder(root, name);
                let found = lookup(root, &slot, Some(name), &patience);
                found.map(|saved| saved.into_iter().filter(|saved| saved.name == name).collect::<Vec<_>>())
            }
            None => slots(root, &patience, &OUT_OF_REACH),
        };
        match slots {
            Ok(slots) => slots.into_iter().map(about).collect(),
            Err(e) => return failed(which.unwrap_or("which there are"), &e),
        }
    };
    for (name, shown, parts, bytes, since) in &found {
        let info = SlotInfo {
            name: name.as_ptr(),
            shown: shown.as_ptr(),
            parts: *parts as u32,
            bytes: *bytes,
            changed: *since as i64,
            elsewhere_newer: false,
        };
        if !tell(&info, context) {
            break;
        }
    }
    S_OK
}

pub(super) extern "system" fn slot_info(store: *const Store, name: *const c_char, context: *mut c_void, tell: Option<OfSlot>) -> HRESULT {
    // SAFETY: the game's handle.
    let (Ok(store), Some(tell)) = (unsafe { held(store) }, tell) else { return E_INVALIDARG };
    slot_name(name).map_or_else(|e| e, |name| tell_of(&store.root, Some(&name), context, tell))
}

pub(super) extern "system" fn each_slot(store: *const Store, context: *mut c_void, tell: Option<OfSlot>) -> HRESULT {
    // SAFETY: the game's handle.
    let (Ok(store), Some(tell)) = (unsafe { held(store) }, tell) else { return E_INVALIDARG };
    tell_of(&store.root, None, context, tell)
}

pub(super) extern "system" fn slot(store: *const Store, name: *const c_char, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: the game's handle.
    let slot = unsafe { held(store) }.and_then(|store| Ok(Slot { root: store.root.clone(), name: slot_name(name)? }));
    slot.map_or_else(|e| e, |slot| put(out, give(slot)))
}

/// Every part of a slot whose name begins with `begins`.
pub(super) extern "system" fn each_part(slot: *const Slot, begins: *const c_char, context: *mut c_void, tell: Option<OfPart>) -> HRESULT {
    // SAFETY: the game's handle.
    let (Ok(slot), Some(tell)) = (unsafe { held(slot) }, tell) else { return E_INVALIDARG };
    let begins = text(begins).unwrap_or_default();
    let saved = {
        let _turn = match LINE.enter() {
            Ok(turn) => turn,
            Err(e) => return e,
        };
        let folder = slot_folder(&slot.root, &slot.name);
        lookup(&slot.root, &folder, Some(&slot.name), &Patience::of(PATIENCE))
    };
    let parts = match saved {
        Ok(saved) => saved.map_or_else(Vec::new, |saved| saved.parts),
        Err(e) => {
            let _ = failed(&slot.name, &e);
            return S_OK;
        }
    };
    report_parts(&parts, &begins, context, tell)
}

fn report_parts(parts: &[(String, u64)], begins: &str, context: *mut c_void, tell: OfPart) -> HRESULT {
    let matches = parts.iter().filter(|(name, _)| name.starts_with(begins));
    if matches.clone().any(|(_, bytes)| part_size(*bytes).is_err()) {
        return NO_ACCESS;
    }
    for (name, bytes) in matches {
        let bytes = *bytes as u32;
        let name = c_string(name);
        if !tell(&PartInfo { name: name.as_ptr(), bytes }, context) {
            break;
        }
    }
    S_OK
}

/// # Safety
/// `names` is nothing (all parts) or that many texts.
unsafe fn wanted(names: *const *const c_char, count: u32) -> Option<Vec<String>> {
    if names.is_null() {
        return None;
    }
    // SAFETY: by contract.
    let names = unsafe { std::slice::from_raw_parts(names, count as usize) };
    Some(names.iter().map(|&name| text(name).unwrap_or_default()).collect())
}

type Parts = Vec<(String, Vec<u8>)>;

/// The records, then every name with its end and its contents, without gaps: the game reckons the room for them itself.
fn room_for(parts: &Parts) -> usize {
    parts.iter().map(|(name, bytes)| size_of::<PartRead>() + name.len() + 1 + bytes.len()).sum()
}

/// # Safety
/// `size` bytes at `out` are the caller's to give.
unsafe fn lay_out(parts: &Parts, out: *mut u8, size: usize) -> Result<u32, HRESULT> {
    if parts.is_empty() {
        return Ok(0);
    }
    if out.is_null() || size < room_for(parts) {
        return Err(NO_ROOM_GIVEN);
    }
    let mut at = parts.len() * size_of::<PartRead>();
    for (n, (name, bytes)) in parts.iter().enumerate() {
        // SAFETY: within the room reckoned above.
        unsafe {
            let (name_at, data_at) = (out.add(at), out.add(at + name.len() + 1));
            name_at.copy_from_nonoverlapping(name.as_ptr(), name.len());
            name_at.add(name.len()).write(0);
            data_at.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let record = PartRead { name: name_at as usize, bytes: bytes.len() as u32, padding: 0, data: data_at as usize };
            out.cast::<PartRead>().add(n).write_unaligned(record);
        }
        at += name.len() + 1 + bytes.len();
    }
    Ok(parts.len() as u32)
}

/// # Safety
/// As for [`wanted`].
unsafe fn read_now(slot: *const Slot, names: *const *const c_char, count: u32) -> Result<Parts, HRESULT> {
    // SAFETY: the game's handle, and by contract.
    let (slot, names) = unsafe { (held(slot)?, wanted(names, count)) };
    read_slot(&LINE, slot, names)
}

fn read_slot(line: &Line, slot: &Slot, names: Option<Vec<String>>) -> Result<Parts, HRESULT> {
    let _turn = line.enter()?;
    read(&slot.root, &slot.name, names)
}

pub(super) extern "system" fn read_parts(slot: *const Slot, names: *const *const c_char, count: *mut u32, size: usize, out: *mut u8) -> HRESULT {
    if count.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: the caller's count (how many are asked for, then how many there are), names and room.
    let laid = unsafe {
        let asked = count.read();
        read_now(slot, names, asked).and_then(|parts| {
            if out.is_null() { Err(NO_ROOM_GIVEN) } else { lay_out(&parts, out, size) }
        })
    };
    laid.map_or_else(|e| e, |parts| put(count, parts))
}

pub(super) extern "system" fn read_async(slot: *const Slot, names: *const *const c_char, count: u32, block: *mut Block) -> HRESULT {
    answer_with(block, || {
        // SAFETY: the caller's names.
        let parts = unsafe { read_now(slot, names, count) }?;
        let room = room_for(&parts);
        Ok(Outcome::sized(parts, room))
    })
}

pub(super) extern "system" fn parts_read(block: *mut Block, size: usize, out: *mut u8, count: *mut u32) -> HRESULT {
    if count.is_null() {
        return E_INVALIDARG;
    }
    let capacity = if out.is_null() { 0 } else { size };
    let parts = match result_in::<Parts>(block, capacity) {
        Ok(parts) => parts,
        Err(hr) if hr.0 == tasks::xasync::E_NOT_SUFFICIENT_BUFFER => return NO_ROOM_GIVEN,
        Err(hr) => return hr,
    };
    // SAFETY: the caller's room was checked against this result before consumption.
    let laid = unsafe { lay_out(&parts, out, size) };
    laid.map_or_else(|e| e, |parts| put(count, parts))
}

pub(super) extern "system" fn update(slot: *const Slot, shown: *const c_char, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: the game's handle.
    let Ok(slot) = (unsafe { held(slot) }) else { return E_INVALIDARG };
    let update = Update { root: slot.root.clone(), name: slot.name.clone(), shown: text(shown), changes: Vec::new() };
    put(out, give(Arc::new(update)))
}

pub(super) extern "system" fn write_part(update: *mut Arc<Update>, name: *const c_char, data: *const u8, size: usize) -> HRESULT {
    // SAFETY: the game's handle, which one thread uses at a time.
    let (Some(update), Some(name)) = (unsafe { update.as_mut() }, text(name)) else { return E_INVALIDARG };
    if name.is_empty() || (data.is_null() && size > 0) {
        return E_INVALIDARG;
    }
    if size > AT_ONCE {
        return TOO_MUCH_AT_ONCE;
    }
    // SAFETY: the caller's bytes.
    let bytes = if size == 0 { Vec::new() } else { unsafe { std::slice::from_raw_parts(data, size) }.to_vec() };
    Arc::make_mut(update).changes.push((name, Some(bytes)));
    S_OK
}

pub(super) fn delete_part(update: *mut Arc<Update>, name: *const c_char) -> HRESULT {
    // SAFETY: as in write_part, one caller owns the handle. Submitted snapshots stay immutable.
    let (Some(update), Some(name)) = (unsafe { update.as_mut() }, text(name)) else { return E_INVALIDARG };
    if name.is_empty() {
        return E_INVALIDARG;
    }
    Arc::make_mut(update).changes.push((name, None));
    S_OK
}

/// The update goes to disk behind the game's back, in the order it was handed in; from then on nothing can call it off.
pub(super) extern "system" fn write_async(update: *const Arc<Update>, block: *mut Block) -> HRESULT {
    // SAFETY: the game's handle; the update itself is shared, not copied.
    let update = match unsafe { held(update) } {
        Ok(update) => update.clone(),
        Err(e) => return answer_with(block, || Err(e)),
    };
    let call = match tasks::begin(block) {
        Ok(call) => call,
        Err(e) => return e,
    };
    dispatch_write(&LINE, call, update, tasks::on_the_pool);
    S_OK
}

fn dispatch_write(line: &'static Line, call: Arc<tasks::Call>, update: Arc<Update>, submit: impl FnOnce(Box<dyn FnOnce() + Send>)) {
    // Cancellation may already have handed the block back to the caller.
    if !call.take() {
        return;
    }
    let asked = Instant::now();
    let ticket = match line.ticket() {
        Ok(ticket) => ticket,
        Err(error) => return call.finish(Err(error)),
    };
    submit(Box::new(move || {
        let done = {
            let _turn = ticket.come();
            write(&update.root, &update.name, update.shown.as_deref(), &update.changes)
        };
        let bytes: usize = update.changes.iter().filter_map(|(_, bytes)| bytes.as_ref().map(Vec::len)).sum();
        let after = asked.elapsed().as_millis();
        tracing::info!("saves: {}: {} parts, {bytes} bytes, after {after} ms: {done:?}", update.name, update.changes.len());
        call.finish(done.map(|()| Outcome::nothing()));
    }));
}

#[cfg(test)]
mod tests {
    use super::super::tasks::tests::block;
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    /// A folder of the test's own, gone with it.
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Folder {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let folder = std::env::temp_dir().join(format!("hustler-saves-{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed)));
            std::fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn new(name: &str, bytes: &[u8]) -> (String, Option<Vec<u8>>) {
        (name.into(), Some(bytes.to_vec()))
    }
    fn all(root: &Path, name: &str) -> Vec<(String, Vec<u8>)> {
        read(root, name, None).unwrap()
    }
    fn listed(root: &Path) -> Vec<Saved> {
        slots(root, &Patience::of(PATIENCE), &OUT_OF_REACH).unwrap()
    }
    #[test]
    fn shutdown_counts_a_legacy_read_already_in_progress() {
        let folder = Folder::new();
        let old = folder.0.join("slot");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("part"), b"before").unwrap();
        let line = Line::default();
        let reading = line.enter().unwrap();
        assert!(!line.drain(Duration::ZERO, true));
        assert_eq!(all(&folder.0, "slot"), [("part".into(), b"before".to_vec())]);
        assert!(!old.join("part").exists());
        drop(reading);
        assert!(line.drain(Duration::ZERO, true));
    }

    #[test]
    fn shutdown_counts_no_late_legacy_read() {
        let folder = Folder::new();
        let old = folder.0.join("slot");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("part"), b"before").unwrap();
        let line = Line::default();
        assert!(line.drain(Duration::ZERO, true));
        let slot = Slot { root: folder.0.clone(), name: "slot".into() };
        let late = read_slot(&line, &slot, None);
        assert!(old.join("part").is_file());
        assert!(!slot_folder(&folder.0, "slot").exists());
        assert_eq!(late, Err(HRESULT(tasks::xasync::E_ABORT)));
    }

    #[test]
    fn shutdown_keeps_the_admitted_update_and_refuses_the_next_one() {
        use std::ptr::{null, null_mut};
        static ISOLATED: LazyLock<Line> = LazyLock::new(Line::default);
        let folder = Folder::new();
        let old = folder.0.join("slot");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("part"), b"legacy").unwrap();
        let update = |bytes: &[u8]| Arc::new(Update {
            root: folder.0.clone(), name: "slot".into(), shown: None, changes: vec![new("header", bytes)],
        });
        let first = block(null(), null_mut(), None);
        let late = block(null(), null_mut(), None);
        let mut held = None;
        assert!(ISOLATED.drain(Duration::ZERO, false));
        dispatch_write(&ISOLATED, tasks::begin(first).unwrap(), update(b"before"), |job| held = Some(job));
        assert!(!ISOLATED.drain(Duration::ZERO, false));
        assert!(!ISOLATED.drain(Duration::ZERO, true));
        let deadline = lock(&ISOLATED.turns).deadline.unwrap();
        assert!(!ISOLATED.drain(Duration::from_millis(10), true));
        assert_eq!(lock(&ISOLATED.turns).deadline, Some(deadline));
        dispatch_write(&ISOLATED, tasks::begin(late).unwrap(), update(b"after"), |_| panic!("late writer"));
        assert_eq!(tasks::status(late, false).0, tasks::xasync::E_ABORT);
        assert_eq!(tasks::status(first, false).0, tasks::xasync::E_PENDING);
        assert_eq!(lock(&ISOLATED.turns).issued, 1);
        held.unwrap()();
        assert_eq!(tasks::status(first, true), S_OK);
        assert!(ISOLATED.drain(Duration::ZERO, true));
        assert_eq!(all(&folder.0, "slot"), [("header".into(), b"before".to_vec()), ("part".into(), b"legacy".to_vec())]);
        assert!(!old.join("part").exists());
        // SAFETY: both calls are finished, without callbacks.
        unsafe {
            drop(Box::from_raw(first));
            drop(Box::from_raw(late));
        }
    }

    #[test]
    fn console_flush_leaves_the_line_open_and_shutdown_wakes_after_the_last_change() {
        let line = Line::default();
        let first = line.enter().unwrap();
        assert!(!line.drain(Duration::ZERO, false));
        let second = line.ticket().unwrap();
        drop(first);
        let writing = second.come();
        std::thread::scope(|scope| {
            let closing = scope.spawn(|| line.drain(Duration::from_secs(5), true));
            let until = Instant::now() + Duration::from_secs(2);
            while lock(&line.turns).deadline.is_none() {
                assert!(Instant::now() < until);
                std::thread::yield_now();
            }
            assert!(!closing.is_finished());
            assert!(matches!(line.ticket(), Err(e) if e.0 == tasks::xasync::E_ABORT));
            drop(writing);
            assert!(closing.join().unwrap());
        });
    }

    #[test]
    fn refused_delete_and_write_leave_the_slot_intact() {
        use std::ptr::{null, null_mut};
        use tasks::xasync;
        let folder = Folder::new();
        let store = Store { root: folder.0.clone() };
        write(&store.root, "slot", None, &vec![new("header", b"before")]).unwrap();
        let update = Arc::new(Update { root: store.root.clone(), name: "slot".into(), shown: None, changes: vec![new("header", b"after")] });
        let mut queue = null();
        assert_eq!(tasks::create_queue(0, 0, &mut queue), S_OK);
        let at = block(queue, null_mut(), None);
        let (send, recv) = std::sync::mpsc::channel();
        assert_eq!(xasync::pending_with(at, null(), move || {
            recv.recv().unwrap();
            Ok(Vec::new())
        }), 0);
        assert_eq!(remove_async(&store, c"slot".as_ptr(), at).0, xasync::E_ILLEGAL_METHOD_CALL);
        assert_eq!(tasks::status(at, false).0, xasync::E_PENDING);
        send.send(()).unwrap();
        assert_eq!(tasks::status(at, true), S_OK);
        assert_eq!(tasks::end_queue(queue, true, null_mut(), None), S_OK);
        assert_eq!(remove_async(&store, c"slot".as_ptr(), at).0, xasync::E_ABORT);
        assert_eq!(write_async(&update, at).0, xasync::E_ABORT);
        assert_eq!(tasks::status(at, false), S_OK);
        assert_eq!(all(&store.root, "slot"), [("header".into(), b"before".to_vec())]);
        tasks::close_queue(queue);
        // SAFETY: no callbacks and no outstanding operations.
        unsafe { drop(Box::from_raw(at)) };
    }

    #[test]
    fn queue_termination_waits_for_an_admitted_write_and_its_callback() {
        use std::ptr::{null, null_mut};
        use std::sync::mpsc::{channel, RecvTimeoutError};
        static DELIVERED: AtomicU32 = AtomicU32::new(0);
        extern "system" fn done(_: *mut Block) {
            DELIVERED.fetch_add(1, Relaxed);
        }
        let folder = Folder::new();
        let update = Arc::new(Update { root: folder.0.clone(), name: "slot".into(), shown: None, changes: vec![new("header", b"new")] });
        let mut queue = null();
        assert_eq!(tasks::create_queue(0, 0, &mut queue), S_OK);
        let at = block(queue, null_mut(), Some(done));
        let mut write = None;
        dispatch_write(&LINE, tasks::begin(at).unwrap(), update, |job| write = Some(job));
        tasks::cancel(at);
        assert_eq!(tasks::status(at, false).0, tasks::xasync::E_PENDING);
        assert_eq!(tasks::end_queue(queue, false, null_mut(), None), S_OK);
        let (send, recv) = channel();
        let handle = queue as usize;
        let waiter = std::thread::spawn(move || {
            let hr = tasks::end_queue(handle as *const _, true, null_mut(), None);
            send.send((hr, DELIVERED.load(Relaxed))).unwrap();
        });
        let before_write = recv.recv_timeout(Duration::from_millis(50));
        write.unwrap()();
        assert_eq!(before_write, Err(RecvTimeoutError::Timeout));
        assert_eq!(recv.recv_timeout(Duration::from_secs(5)), Ok((S_OK, 1)));
        waiter.join().unwrap();
        assert_eq!(tasks::status(at, true), S_OK);
        assert_eq!(all(&folder.0, "slot"), [("header".into(), b"new".to_vec())]);
        tasks::close_queue(queue);
        // SAFETY: termination waited for the write and its callback.
        unsafe { drop(Box::from_raw(at)) };
    }


    #[test]
    fn the_first_update_keeps_the_rest_of_a_legacy_save() {
        let folder = Folder::new();
        let root = &folder.0;
        let old = root.join("slot%2F1");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join(".display"), "Checkpoint").unwrap();
        std::fs::write(old.join("Save%20Data"), b"progress").unwrap();
        std::fs::write(old.join("header"), b"before").unwrap();
        std::fs::write(old.join("other.bak"), b"untouched").unwrap();
        write(root, "slot/1", None, &vec![new("header", b"after")]).unwrap();
        assert_eq!(all(root, "slot/1"), [("Save Data".into(), b"progress".to_vec()), ("header".into(), b"after".to_vec())]);
        assert_eq!(listed(root)[0].shown, "Checkpoint");
        assert_eq!(std::fs::read(slot_folder(root, "slot/1").join("v1/1")).unwrap(), b"before");
        assert_eq!(std::fs::read(old.join("other.bak")).unwrap(), b"untouched");
        assert!(!old.join("Save%20Data").exists() && !old.join(".display").exists());
    }

    #[test]
    fn a_bad_legacy_part_blocks_a_partial_update() {
        let folder = Folder::new();
        let root = &folder.0;
        let old = root.join("slot");
        std::fs::create_dir_all(old.join("data")).unwrap();
        std::fs::write(old.join("header"), b"before").unwrap();
        assert_eq!(write(root, "slot", None, &vec![new("header", b"after")]), Err(NO_ACCESS));
        assert!(!slot_folder(root, "slot").exists());
        assert_eq!(std::fs::read(old.join("header")).unwrap(), b"before");
    }

    #[test]
    fn discovery_retries_a_failed_conversion_and_uses_exact_names() {
        let folder = Folder::new();
        let root = &folder.0;
        let old = root.join("Slot");
        let slot = slot_folder(root, "Slot");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("part"), b"old").unwrap();
        std::fs::write(old.join(".display"), "Original").unwrap();
        let held = held_open(&old.join("part"), 0);
        write(root, "slot", None, &vec![new("part", b"new")]).unwrap();
        assert!(slots(root, &Patience::of(PATIENCE), &OUT_OF_REACH).is_err());
        assert_eq!(listed(root).len(), 1);
        assert_eq!(write(root, "Slot", None, &vec![new("more", b"partial")]), Err(NO_ACCESS));
        drop(held);
        std::fs::create_dir(&slot).unwrap();
        std::fs::write(slot.join("v1.new"), b"blocked").unwrap();
        assert_eq!(listed(root).len(), 1);
        assert_eq!(std::fs::read(old.join("part")).unwrap(), b"old");
        assert_eq!(std::fs::read(old.join(".display")).unwrap(), b"Original");
        std::fs::remove_file(slot.join("v1.new")).unwrap();
        let found = listed(root);
        assert_eq!(found.len(), 2);
        assert_eq!((&*found[0].name, &*found[0].shown), ("Slot", "Original"));
        assert_eq!(used(root), 6);
        assert_eq!(all(root, "Slot")[0].1, b"old");
        assert_eq!(all(root, "slot")[0].1, b"new");
        assert!(!old.exists());
    }

    #[test]
    fn discovery_waits_for_a_legacy_part_and_counts_a_slot_once() {
        let folder = Folder::new();
        let root = &folder.0;
        let old = root.join("SARC0015");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("part"), b"save").unwrap();
        std::fs::create_dir(root.join("SARC0015~F3AD35E1A05A7DA0")).unwrap();
        let held = held_open(&old.join("part"), 0);
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(held);
        });
        let found = listed(root);
        release.join().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bytes(), 4);
        assert_eq!(used(root), 4);
    }

    #[test]
    fn a_case_variant_of_the_destination_does_not_double_the_quota_used() {
        let folder = Folder::new();
        let root = &folder.0;
        std::fs::create_dir(root.join("SARC0015")).unwrap();
        std::fs::write(root.join("SARC0015/part"), b"save").unwrap();
        std::fs::create_dir(root.join("SARC0015~F3AD35E1A05A7DA0")).unwrap();
        assert_eq!(used(root), 4);
    }

    #[test]
    fn direct_reads_retry_legacy_conversion_without_a_list() {
        extern "system" fn count(_: *const PartInfo, context: *mut c_void) -> bool {
            // SAFETY: this test's number.
            unsafe { *context.cast::<u32>() += 1 };
            true
        }
        for name in ["read", "parts"] {
            let folder = Folder::new();
            let root = &folder.0;
            let old = root.join(name);
            std::fs::create_dir(&old).unwrap();
            std::fs::write(old.join("part"), b"save").unwrap();
            let held = held_open(&old.join("part"), 0);
            assert_eq!(used(root), 0);
            drop(held);
            if name == "parts" {
                let slot = Slot { root: root.clone(), name: name.into() };
                let mut told = 0_u32;
                assert_eq!(each_part(&slot, std::ptr::null(), (&raw mut told).cast(), Some(count)), S_OK);
                assert_eq!(told, 1);
            }
            assert_eq!(all(root, name), [("part".into(), b"save".to_vec())]);
        }
    }

    #[test]
    fn a_torn_version_cannot_hide_a_legacy_slot_behind_a_new_save() {
        let folder = Folder::new();
        let root = &folder.0;
        let old = root.join("slot");
        let slot = slot_folder(root, "slot");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("part"), b"old").unwrap();
        std::fs::create_dir_all(slot.join("v3")).unwrap();
        std::fs::write(slot.join("v3/0"), b"torn").unwrap();
        assert!(listed(root).is_empty());
        assert_eq!(write(root, "slot", None, &vec![new("other", b"partial")]), Err(NO_ACCESS));
        assert_eq!(remove(root, "slot"), Err(NO_ACCESS));
        assert_eq!(versions(&slot).unwrap(), [3]);
        assert_eq!(std::fs::read(slot.join("v3/0")).unwrap(), b"torn");
        assert_eq!(std::fs::read(old.join("part")).unwrap(), b"old");
        std::fs::rename(old.join("part"), old.join("part.bak")).unwrap();
        write(root, "slot", None, &vec![new("other", b"fresh")]).unwrap();
        assert_eq!(std::fs::read(slot.join("v3.broken/0")).unwrap(), b"torn");
        assert_eq!(std::fs::read(old.join("part.bak")).unwrap(), b"old");
        assert_eq!(all(root, "slot")[0].1, b"fresh");
    }

    #[test]
    fn deleting_a_slot_with_older_files_cannot_bring_it_back() {
        let folder = Folder::new();
        let root = &folder.0;
        let old = root.join("slot");
        let slot = slot_folder(root, "slot");
        write(root, "slot", None, &vec![new("part", b"current")]).unwrap();
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("part"), b"old").unwrap();
        std::fs::write(slot.with_extension("legacy"), b"backup").unwrap();
        assert_eq!(listed(root).len(), 1);
        let held = held_open(&old.join("part"), 0);
        assert_eq!(remove(root, "slot"), Err(NO_ACCESS));
        assert_eq!(all(root, "slot")[0].1, b"current");
        drop(held);
        remove(root, "slot").unwrap();
        assert!(listed(root).is_empty());
        assert_eq!(std::fs::read(slot.with_extension("legacy")).unwrap(), b"backup");
        assert_eq!(std::fs::read(slot.with_extension("legacy.1").join("part")).unwrap(), b"old");
        std::fs::create_dir_all(old.join("broken")).unwrap();
        remove(root, "slot").unwrap();
        assert!(slot.with_extension("legacy.2").join("broken").is_dir());
        write(root, "slot", None, &vec![new("next", b"fresh")]).unwrap();
        assert_eq!(all(root, "slot"), [("next".into(), b"fresh".to_vec())]);
    }

    #[test]
    fn legacy_conversion_follows_neither_source_nor_destination_junctions() {
        let folder = Folder::new();
        let root = &folder.0;
        let elsewhere = Folder::new();
        let old = root.join("slot");
        let slot = slot_folder(root, "slot");
        std::fs::write(elsewhere.0.join("part"), b"unrelated").unwrap();
        for link in [&old, &slot] {
            let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link).arg(&elsewhere.0).output().unwrap();
            assert!(made.status.success(), "{made:?}");
            assert!(listed(root).is_empty());
            assert_eq!(write(root, "slot", None, &vec![new("other", b"partial")]), Err(NO_ACCESS));
            assert_eq!(remove(root, "slot"), Err(NO_ACCESS));
            std::fs::remove_dir(link).unwrap();
            assert_eq!(std::fs::read(elsewhere.0.join("part")).unwrap(), b"unrelated");
            assert!(!elsewhere.0.join("v1").exists());
            if link == &old {
                std::fs::create_dir(&old).unwrap();
                std::fs::write(old.join("part"), b"old").unwrap();
            }
        }
        assert_eq!(std::fs::read(old.join("part")).unwrap(), b"old");
    }

    #[test]
    fn a_slot_is_what_was_written_last() {
        let folder = Folder::new();
        let root = &folder.0;
        assert_eq!(read(root, "Player", None), Err(NO_SUCH_PART));
        write(root, "Player", Some("Player One"), &vec![new("b", b"22"), new("a", b"1")]).unwrap();
        assert_eq!(all(root, "Player"), [("a".into(), b"1".to_vec()), ("b".into(), b"22".to_vec())]);
        // One part changes, one goes, one comes; what is said last counts; the name to show stays.
        write(root, "Player", None, &vec![new("c", b"x"), ("a".into(), None), new("c", b"333")]).unwrap();
        assert_eq!(all(root, "Player"), [("b".into(), b"22".to_vec()), ("c".into(), b"333".to_vec())]);
        let [saved] = &listed(root)[..] else { panic!("one slot") };
        assert_eq!((&*saved.name, &*saved.shown, saved.bytes(), saved.number, saved.highest), ("Player", "Player One", 5, 2, 2));
        assert_eq!(read(root, "Player", Some(vec!["c".into()])).unwrap(), [("c".into(), b"333".to_vec())]);
        assert_eq!(read(root, "Player", Some(vec!["a".into()])), Err(NO_SUCH_PART));
        remove(root, "Player").unwrap();
        remove(root, "Player").unwrap();
        assert!(listed(root).is_empty());
        assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
    }

    #[test]
    fn the_last_version_stays_and_the_one_the_game_began_with() {
        let folder = Folder::new();
        let root = &folder.0;
        let slot = slot_folder(root, "Player");
        let save = |n: u8| write(root, "Player", None, &vec![new("one", &[n])]).unwrap();
        // The evening before: this process has not written to the slot yet.
        [1, 2, 3].into_iter().for_each(save);
        assert_eq!(versions(&slot).unwrap(), [3, 2]);
        lock(&AS_IT_BEGAN).remove(&slot);
        // From then on it has the one from before for as long as it runs.
        save(4);
        assert_eq!(versions(&slot).unwrap(), [4, 3]);
        [5, 6, 7].into_iter().for_each(save);
        assert_eq!(versions(&slot).unwrap(), [7, 6, 3]);
        assert_eq!(all(root, "Player"), [("one".into(), vec![7])]);
        // The newest broke: the one before it counts, and the next is higher than both.
        std::fs::remove_file(slot.join("v7/0")).unwrap();
        assert_eq!(all(root, "Player"), [("one".into(), vec![6])]);
        save(8);
        assert_eq!(versions(&slot).unwrap(), [8, 6, 3]);
        assert_eq!(listed(root)[0].bytes(), 1, "only the last one counts for the room there is");
    }

    /// Somebody else has a file open: `others` says with what others may do meanwhile.
    fn held_open(path: &Path, others: u32) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt as _;
        std::fs::File::options().read(true).share_mode(others).open(path).unwrap()
    }

    #[test]
    fn what_somebody_looks_into_for_a_moment_is_waited_for() {
        const ALL: u32 = 7;
        let folder = Folder::new();
        let root = &folder.0;
        let slot = slot_folder(root, "Player");
        write(root, "Player", None, &vec![new("one", b"1"), new("two", b"2")]).unwrap();
        // A scanner has the next version's first file open as soon as it is there, whatever it lets others do. Windows renames no folder then.
        let scanner = {
            let file = slot.join("v2.new/0");
            std::thread::spawn(move || {
                let began = Instant::now();
                while !file.exists() && began.elapsed() < Duration::from_secs(5) {
                    std::hint::spin_loop();
                }
                let held = held_open(&file, ALL);
                std::thread::sleep(Duration::from_millis(400));
                let there = file.exists();
                drop(held);
                there
            })
        };
        write(root, "Player", None, &vec![new("one", b"11")]).unwrap();
        assert!(scanner.join().unwrap(), "it was renamed all the same: the test shows nothing");
        assert_eq!(all(root, "Player"), [("one".into(), b"11".to_vec()), ("two".into(), b"2".to_vec())]);
        // Another one lets nobody read a file for a while: it is not taken for a slot with nothing in it.
        for name in ["manifest", "blobs", "0"] {
            let held = held_open(&slot.join("v2").join(name), 0);
            let ends = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                drop(held);
            });
            assert_eq!((listed(root).len(), all(root, "Player").len()), (1, 2));
            ends.join().unwrap();
        }
    }

    #[test]
    fn a_list_without_a_slot_that_cannot_be_read_is_an_error() {
        extern "system" fn count(_: *const SlotInfo, context: *mut c_void) -> bool {
            // SAFETY: this test's number.
            unsafe { *context.cast::<u32>() += 1 };
            true
        }
        let folder = Folder::new();
        let root = &folder.0;
        for name in ["a", "b", "c"] {
            write(root, name, None, &vec![new("one", b"1")]).unwrap();
        }
        let store = Store { root: root.clone() };
        let list = || {
            let mut told = 0_u32;
            (each_slot(&store, (&raw mut told).cast(), Some(count)), told)
        };
        assert_eq!(list(), (S_OK, 3));
        // One that is broken for good has nothing to go on with, and is left out.
        std::fs::remove_file(slot_folder(root, "c").join("v1/0")).unwrap();
        assert_eq!(list(), (S_OK, 2));
        let held = held_open(&slot_folder(root, "b").join("v1/manifest"), 0);
        let began = Instant::now();
        assert_eq!(list(), (NO_ACCESS, 0));
        assert!(began.elapsed() < PATIENCE + Duration::from_secs(1));
        // It stays so: the others can be played, it costs no time any more, and nobody writes over it.
        let began = Instant::now();
        assert_eq!(list(), (S_OK, 1));
        let told = |name: &std::ffi::CStr| {
            let mut told = 0_u32;
            (slot_info(&store, name.as_ptr(), (&raw mut told).cast(), Some(count)), told)
        };
        assert_eq!((told(c"a"), told(c"nobody")), ((S_OK, 1), (S_OK, 0)));
        assert_eq!(used(root), 1);
        write(root, "a", None, &vec![new("one", b"22")]).unwrap();
        assert!(began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
        assert_eq!(write(root, "b", None, &vec![new("one", b"over it")]), Err(NO_ACCESS));
        drop(held);
        assert_eq!((list(), told(c"b")), ((S_OK, 2), (S_OK, 1)));
        assert_eq!(all(root, "b"), [("one".into(), b"1".to_vec())]);
        // One with a part that cannot be read looks as good as any, until somebody wants to read it.
        let held = held_open(&slot_folder(root, "b").join("v1/0"), 0);
        assert_eq!(list(), (S_OK, 2));
        assert_eq!(read(root, "b", None), Err(NO_ACCESS));
        assert_eq!((list(), list()), ((S_OK, 1), (S_OK, 1)));
        // Several with the same trouble are one error.
        drop(held);
        assert_eq!(list(), (S_OK, 2));
        let held = [("a", "v2"), ("b", "v1")].map(|(slot, version)| held_open(&slot_folder(root, slot).join(version).join(MANIFEST), 0));
        assert_eq!((list(), list()), ((NO_ACCESS, 0), (S_OK, 0)));
        drop(held);
        assert_eq!(list(), (S_OK, 2));
    }

    #[test]
    fn the_files_are_those_of_the_saves_there_are() {
        let folder = Folder::new();
        let root = &folder.0;
        write(root, "SARC0015", Some("SARC0015"), &vec![new("Save Game Header", b"head"), new("Save Game Data", b"data")]).unwrap();
        let slot = root.join("SARC0015~f3ad35e1a05a7da0");
        let version = slot.join("v1");
        assert_eq!(std::fs::read(version.join("0")).unwrap(), b"data");
        assert_eq!(std::fs::read(version.join("1")).unwrap(), b"head");
        assert_eq!(std::fs::read(version.join("blobs")).unwrap(), [2, 0, 0, 0]);
        let manifest = std::fs::read(version.join("manifest")).unwrap();
        assert_eq!(manifest, b"\x08\0\0\0SARC0015\x08\0\0\0SARC0015\x0E\0\0\0Save Game Data\x10\0\0\0Save Game Header");
        assert_eq!(std::fs::read_dir(&version).unwrap().count(), 4);
        // A slot's name in full: folders, signs, length.
        assert_eq!(slot_folder(Path::new(""), "a/b.c").to_str().unwrap().split('~').next(), Some("a%2Fb%2Ec"));
        assert!(slot_folder(Path::new(""), &"x".repeat(200)).to_str().unwrap().len() == 117);
        // Saves of before the count.
        std::fs::remove_file(version.join("blobs")).unwrap();
        assert_eq!(all(root, "SARC0015").len(), 2);
    }

    #[test]
    fn a_broken_version_does_not_stand_in_for_a_whole_one() {
        let folder = Folder::new();
        let root = &folder.0;
        write(root, "test", None, &vec![new("one", b"last good")]).unwrap();
        let slot = slot_folder(root, "test");
        // Cut off, without its part, another slot's, with a wrong count, and half made.
        std::fs::create_dir(slot.join("v2")).unwrap();
        std::fs::write(slot.join("v2/manifest"), b"\x04\0\0\0te").unwrap();
        std::fs::create_dir(slot.join("v3")).unwrap();
        std::fs::write(slot.join("v3/manifest"), manifest("test", "", ["missing"].into_iter())).unwrap();
        assert!(commit(&slot, 4, "another", "", &[("one", Part::New(b"wrong slot"))], &Patience::of(PATIENCE)).is_err());
        commit(&slot, 5, "test", "", &[("one", Part::New(b"wrong count"))], &Patience::of(PATIENCE)).unwrap();
        std::fs::write(slot.join("v5/blobs"), [9, 0, 0, 0]).unwrap();
        std::fs::create_dir(slot.join("v6.new")).unwrap();
        std::fs::write(slot.join("v6.new/0"), b"half").unwrap();
        assert_eq!(all(root, "test"), [("one".into(), b"last good".to_vec())]);
        // Reading leaves everything where it is; the next one is higher than all of them, and then they go.
        assert_eq!(versions(&slot).unwrap(), [5, 4, 3, 2, 1]);
        write(root, "test", None, &vec![new("one", b"next")]).unwrap();
        assert_eq!(versions(&slot).unwrap(), [6, 1]);
        assert_eq!(all(root, "test"), [("one".into(), b"next".to_vec())]);
        // With nothing whole left the slot is not taken for an empty one. What is there stays, out of the way, and the game can save again.
        std::fs::remove_file(slot.join("v6/0")).unwrap();
        std::fs::remove_dir_all(slot.join("v1")).unwrap();
        assert_eq!(read(root, "test", None), Err(NO_ACCESS));
        assert_eq!(versions(&slot).unwrap(), [6]);
        write(root, "test", None, &vec![new("one", b"anew")]).unwrap();
        assert_eq!((versions(&slot).unwrap(), slot.join("v6.broken/manifest").is_file()), (vec![7], true));
        assert_eq!(all(root, "test"), [("one".into(), b"anew".to_vec())]);
    }

    #[test]
    fn what_leads_elsewhere_is_no_save_and_what_onedrive_marks_is_one() {
        let folder = Folder::new();
        let root = &folder.0;
        write(root, "test", None, &vec![new("one", b"1")]).unwrap();
        let version = slot_folder(root, "test").join("v1");
        // (A link needs no rights when it is one of folders.)
        let link = slot_folder(root, "test").join("v2");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&version).output().unwrap();
        assert!(made.status.success() && link.join("manifest").is_file(), "{made:?}");
        let why = latest(&slot_folder(root, "test")).unwrap_err();
        assert!(!of_windows(&why) && why.kind() != ErrorKind::InvalidData, "{why}");
        assert_eq!(write(root, "test", None, &vec![new("one", b"2")]), Err(NO_ACCESS));
        std::fs::remove_dir(&link).unwrap();
        assert_eq!(all(root, "test"), [("one".into(), b"1".to_vec())]);
    }

    #[test]
    fn what_stays_is_linked_and_the_limits_hold() {
        let folder = Folder::new();
        let root = &folder.0;
        write(root, "test", None, &vec![new("big", &[7; 4096]), new("small", b"1")]).unwrap();
        write(root, "test", None, &vec![new("small", b"2")]).unwrap();
        assert_eq!(all(root, "test"), [("big".into(), vec![7; 4096]), ("small".into(), b"2".to_vec())]);
        assert_eq!(room_left(root), (LIMIT - 4097).min(free_on_disk(root)));
        let much = vec![new("much", &vec![0; AT_ONCE + 1])];
        assert_eq!(write(root, "test", None, &much), Err(TOO_MUCH_AT_ONCE));
        assert_eq!(all(root, "test").len(), 2);
        // A full store: files without contents on disk, whose sizes count.
        let full = slot_folder(root, "full");
        commit(&full, 1, "full", "", &[("all", Part::New(b""))], &Patience::of(PATIENCE)).unwrap();
        std::fs::File::options().write(true).open(full.join("v1/0")).unwrap().set_len(LIMIT - 4097).unwrap();
        assert_eq!(write(root, "test", None, &vec![new("small", b"22")]), Err(OVER_THE_LIMIT));
        // What it replaces counts for it.
        assert_eq!(write(root, "test", None, &vec![new("small", b"3")]), Ok(()));
        assert_eq!(room_left(root), 0);
    }

    #[test]
    fn names_the_game_may_not_use() {
        let c = |name: &str| slot_name(c_string(name).as_ptr());
        for good in ["Player", "SARC0015", "a/b/c.d-e", "x_1"] {
            assert_eq!(c(good), Ok(good.into()));
        }
        for bad in ["", "a/", "a b", "../x", "a..b", "a.", "a.b/c", "ä", &"x".repeat(257)] {
            assert_eq!(c(bad), Err(BAD_NAME), "{bad}");
        }
        assert_eq!(slot_name(std::ptr::null()), Err(E_INVALIDARG));
    }

    #[test]
    fn a_save_cancelled_before_dispatch_cannot_finish_a_reused_ui_block() {
        use super::super::tasks::xasync;
        use std::ptr::{null, null_mut};
        let folder = Folder::new();
        let update = Arc::new(Update { root: folder.0.clone(), name: "slot".into(), shown: None, changes: vec![new("header", b"old")] });
        let at = block(null(), null_mut(), None);
        let save = tasks::begin(at).unwrap();
        tasks::cancel(at);
        assert_eq!(tasks::status(at, false).0, xasync::E_ABORT);
        let (release, wait) = std::sync::mpsc::channel();
        assert_eq!(xasync::pending_with(at, null(), move || {
            wait.recv().unwrap();
            Ok(vec![42, 0])
        }), 0);
        let mut submitted = false;
        dispatch_write(&LINE, save, update, |_| submitted = true);
        let pending = tasks::status(at, false);
        release.send(()).unwrap();
        assert_eq!(tasks::status(at, true), S_OK);
        let mut bytes = [0u8; 2];
        assert_eq!(xasync::XAsyncGetResult(at, null(), 2, bytes.as_mut_ptr().cast(), null_mut()), 0);
        assert_eq!(bytes, [42, 0]);
        assert_eq!(pending.0, 0x8000_000Au32 as i32);
        // SAFETY: the UI result has been consumed, with no outstanding callback.
        unsafe { drop(Box::from_raw(at)) };
        assert!(!submitted);
    }

    #[test]
    fn oversized_parts_fail_before_any_callback_and_do_not_affect_other_prefixes() {
        extern "system" fn count(_: *const PartInfo, context: *mut c_void) -> bool {
            // SAFETY: the synchronous caller owns this counter.
            unsafe { *context.cast::<usize>() += 1 };
            true
        }
        let limit = u64::from(u32::MAX);
        assert_eq!(part_size(limit), Ok(u32::MAX));
        assert_eq!(part_size(limit + 1), Err(NO_ACCESS));
        let parts = [("safe".into(), 1), ("duplicate".into(), 2), ("duplicate".into(), limit + 1)];
        let mut seen = 0usize;
        let context = (&raw mut seen).cast();
        assert_eq!(report_parts(&parts, "", context, count), NO_ACCESS);
        assert_eq!(report_parts(&parts, "dup", context, count), NO_ACCESS);
        assert_eq!(seen, 0);
        assert_eq!(report_parts(&parts, "safe", context, count), S_OK);
        assert_eq!(seen, 1);
    }

    #[test]
    fn retry_checks_the_discovered_length_without_accepting_oversized_parts() {
        let folder = Folder::new();
        std::fs::write(folder.0.join("0"), b"abc").unwrap();
        let version = |size| Some(Saved {
            folder: folder.0.clone(), number: 1, highest: 1, name: "slot".into(), shown: "".into(), parts: vec![("data".into(), size)],
        });
        assert!(readable(version(3)).is_ok());
        for length in [2, 4, u64::MAX] {
            assert_eq!(readable(version(length)).unwrap_err().kind(), ErrorKind::InvalidData);
        }
    }

    #[test]
    fn as_the_game_saves_and_loads() {
        let folder = Folder::new();
        let store = give(Store { root: folder.0.clone() }) as *const Store;
        let (name, header, data) = (c_string("SARC0000"), c_string("Save Game Header"), c_string("Save Game Data"));
        let mut handle = 0;
        assert_eq!(slot(store, name.as_ptr(), &mut handle), S_OK);
        let slot_of = handle as *mut Slot;
        // Two saves handed in one after another without waiting; the handle is closed at once.
        let done = [block(std::ptr::null(), std::ptr::null_mut(), None), block(std::ptr::null(), std::ptr::null_mut(), None)];
        for (n, &done) in done.iter().enumerate() {
            assert_eq!(update(slot_of, name.as_ptr(), &mut handle), S_OK);
            let update = handle as *mut Arc<Update>;
            assert_eq!(write_part(update, header.as_ptr(), [n as u8; 8].as_ptr(), 8), S_OK);
            assert_eq!(write_part(update, data.as_ptr(), [n as u8; 100].as_ptr(), 100), S_OK);
            assert_eq!(write_part(update, data.as_ptr(), std::ptr::null(), 100), E_INVALIDARG);
            assert_eq!(write_async(update, done), S_OK);
            close_update(update);
        }
        // Whoever reads now waits for both.
        extern "system" fn note(info: *const PartInfo, context: *mut c_void) -> bool {
            // SAFETY: this test's list, and what it is told of.
            unsafe { (*context.cast::<Vec<(String, u32)>>()).push((text((*info).name).unwrap(), (*info).bytes)) };
            true
        }
        let mut told: Vec<(String, u32)> = Vec::new();
        assert_eq!(each_part(slot_of, std::ptr::null(), (&raw mut told).cast(), Some(note)), S_OK);
        assert_eq!(told, [("Save Game Data".into(), 100), ("Save Game Header".into(), 8)]);
        for done in done {
            assert_eq!(tasks::status(done, true), S_OK);
            assert_eq!(plain_answer(done), S_OK);
        }
        assert!(settle(Duration::from_secs(1)));

        // Read into room the game reckons itself: 24 bytes, the name with its end and the contents of each.
        let room = 24 + 17 + 8 + 24 + 15 + 100;
        let wanted = [header.as_ptr(), data.as_ptr()];
        let mut out = vec![0_u8; room];
        let mut count = 2;
        assert_eq!(read_parts(slot_of, wanted.as_ptr(), &mut count, room - 1, out.as_mut_ptr()), NO_ROOM_GIVEN);
        assert_eq!(read_parts(slot_of, wanted.as_ptr(), &mut count, room, out.as_mut_ptr()), S_OK);
        let check = |out: &[u8]| {
            for (n, (name, bytes)) in [("Save Game Header", 8), ("Save Game Data", 100)].into_iter().enumerate() {
                // SAFETY: a record `lay_out` wrote, and what it leads to.
                unsafe {
                    let part = out.as_ptr().cast::<PartRead>().add(n).read_unaligned();
                    assert_eq!((text(part.name as *const c_char).unwrap(), part.bytes), (name.into(), bytes));
                    assert_eq!(std::slice::from_raw_parts(part.data as *const u8, bytes as usize), vec![1; bytes as usize]);
                }
            }
        };
        assert_eq!(count, 2);
        check(&out);
        // The same behind its back.
        let one = block(std::ptr::null(), std::ptr::null_mut(), None);
        assert_eq!(read_async(slot_of, wanted.as_ptr(), 2, one), S_OK);
        let mut size = 0;
        assert_eq!((tasks::size(one, &mut size), size), (S_OK, room));
        out.fill(0);
        assert_eq!(parts_read(one, room - 1, out.as_mut_ptr(), &mut count), NO_ROOM_GIVEN);
        assert_eq!(parts_read(one, room, out.as_mut_ptr(), &mut count), S_OK);
        check(&out);
        // An empty slot, the room left, and its end.
        assert_eq!(room_async(store, one), S_OK);
        let mut left = 0;
        assert_eq!(super::room(one, &mut left), S_OK);
        assert!(left > 0 && left as u64 <= LIMIT - 108);
        assert_eq!(remove_async(store, name.as_ptr(), one), S_OK);
        assert_eq!(plain_answer(one), S_OK);
        assert_eq!(read_async(slot_of, std::ptr::null(), 0, one), S_OK);
        assert_eq!(plain_answer(one), NO_SUCH_PART);
        close_slot(slot_of);
        close_store(store.cast_mut());
        for block in done.into_iter().chain([one]) {
            // SAFETY: the test's own blocks, all with their answers.
            drop(unsafe { Box::from_raw(block) });
        }
    }

    /// `HUSTLER_TEST_SAVES=<a copy of a configuration's folder>`: each slot written anew has the very files it had. (The oldest had no count of their
    /// parts: that is new then, and right.)
    #[test]
    #[ignore = "needs a copy of saves"]
    fn the_saves_there_are_read_and_written_alike() {
        let from = PathBuf::from(std::env::var_os("HUSTLER_TEST_SAVES").expect("HUSTLER_TEST_SAVES"));
        let folder = Folder::new();
        let slots = listed(&from);
        assert!(!slots.is_empty());
        for saved in slots {
            let changes = all(&from, &saved.name).into_iter().map(|(part, bytes)| (part, Some(bytes))).collect();
            write(&folder.0, &saved.name, Some(&saved.shown), &changes).unwrap();
            let made = latest(&slot_folder(&folder.0, &saved.name)).unwrap().unwrap();
            assert_eq!(made.folder.parent().unwrap().file_name(), saved.folder.parent().unwrap().file_name());
            let files = |of: &Path| {
                let mut files: Vec<_> = std::fs::read_dir(of).unwrap().map(|e| e.unwrap().path()).collect();
                files.sort();
                files.into_iter().map(|f| (f.file_name().unwrap().to_owned(), std::fs::read(f).unwrap())).collect::<Vec<_>>()
            };
            let (mut new, old) = (files(&made.folder), files(&saved.folder));
            let counted = old.iter().any(|(name, _)| name == COUNT);
            if !counted {
                let count = new.iter().position(|(name, _)| name == COUNT).map(|at| new.remove(at).1);
                assert_eq!(count, Some((saved.parts.len() as u32).to_le_bytes().to_vec()), "{}", saved.name);
            }
            assert!(new == old, "{}", saved.name);
            println!("{}: {} parts, {} bytes, alike{}", saved.name, saved.parts.len(), saved.bytes(), if counted { "" } else { ", and counted now" });
        }
    }
}
