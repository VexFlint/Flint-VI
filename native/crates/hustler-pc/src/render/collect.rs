// VODKA Continued, 2026-12-27. Wait for replacement collectors and report their exit status.
// VODKA Continued, 2026-12-27. Let desktop Stop cancel the first-run prompt.
//! The first start (`docs/PC_RENDER.md`, "The first start").
//!
//! What is compiled before play comes from a list of what the engine creates ([`super::met`]), and nobody has one but the engine itself: it names three
//! quarters of it in its first seconds, and the rest when it loads the world. So a first start opens the game once for that alone, in a process of its own
//! ([`before_all`]). The player goes through the menu as in any new game. As soon as the engine has named everything, that process ends itself
//! ([`until_all_is_named`]), everything is compiled ([`super::prepare`]), and then the game opens to be played. What was chosen in the menu is kept: it has the
//! player's own folder.
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use super::met::Met;
use super::start::{Places, folder, known};
use super::{created, frames, prepare};
use crate::panels::waiting::{self, Wish};
use crate::title;

/// For the process that is there for the list.
const COLLECTS: &str = "HUSTLER_COLLECTS";
/// Says that the list is whole, and for which build of the game.
const WHOLE: &str = "collected.txt";
/// The engine creates some 60,000 before its menu and some 84,000 with a world.
const MANY: u64 = 70_000;
/// Nothing new for so long: that was all of it. (It creates those of the world within three seconds.)
const QUIET: Duration = Duration::from_secs(4);
const LOOK: Duration = Duration::from_millis(250);
/// By then the game's own window is over the one that was there before it.
const COVERED: Duration = Duration::from_secs(8);

/// This process is there for the list alone.
pub fn only_collects() -> bool {
    static IS: OnceLock<bool> = OnceLock::new();
    *IS.get_or_init(|| std::env::var_os(COLLECTS).is_some())
}

/// What the engine creates has just been collected, and the player waits.
static JUST: AtomicBool = AtomicBool::new(false);
pub(super) fn just_collected() -> bool {
    JUST.load(Relaxed)
}

/// Everything is named, and this process is about to end: nobody has to wait for a pipeline any more.
static NAMED: AtomicBool = AtomicBool::new(false);
pub(super) fn all_is_named() -> bool {
    NAMED.load(Relaxed)
}

/// What is to come of this start.
#[derive(Debug, PartialEq, Eq)]
pub enum Then {
    GoesOn,
    /// The player closed a window: that was it for now.
    Ends,
    /// The interactive collector is itself a game run. Preserve its final device failure.
    DeviceLost(u32),
}

fn collected(status: ExitStatus) -> Result<Then, String> {
    if status.success() {
        return Ok(Then::GoesOn);
    }
    match status.code().map(|code| code as u32) {
        Some(code @ (0x887A_0005 | 0x887A_0006 | 0x887A_0007)) => Ok(Then::DeviceLost(code)),
        _ => Err(format!("pipeline collection ended with {status}. Check the log and retry.")),
    }
}

/// Whether the lists know all the engine creates.
fn is_whole(folder: &Path, lists: &[PathBuf]) -> bool {
    std::fs::read_to_string(folder.join(WHOLE)).is_ok_and(|of| of.trim() == title::BUILD)
        || lists.iter().filter_map(|list| Some(created::count(&std::fs::read(list).ok()?))).any(|n| n >= MANY)
}

/// Before anything of the game's is there: on a first start it opens once, so that the engine says what is to be compiled.
pub fn before_all(places: &Places) -> Result<Then, String> {
    let Some(folder) = folder(places).filter(|_| prepare::looks()) else { return Ok(Then::GoesOn) };
    if is_whole(&folder, &known(places)) {
        return Ok(Then::GoesOn);
    }
    tracing::info!("PC renderer: nobody knows yet what the engine creates here: the game opens once to say so, and is prepared behind that");
    if waiting::open_first() {
        while waiting::wish() == Wish::Wait && !crate::start::desktop::stopped() {
            std::thread::sleep(Duration::from_millis(50));
        }
        if waiting::wish() == Wish::End || crate::start::desktop::stopped() {
            waiting::over();
            return Ok(Then::Ends);
        }
        waiting::begins();
    }
    let ended = collect(std::env::var_os(crate::system::restart::KEY).is_some(), std::env::args_os().skip(1));
    waiting::over();
    let status = ended.map_err(|why| format!("pipeline collection failed: {why}"))?;
    let result = collected(status)?;
    if result != Then::GoesOn {
        return Ok(result);
    }
    if !is_whole(&folder, &[]) {
        return Ok(Then::Ends);
    }
    JUST.store(true, Relaxed);
    tracing::info!("PC renderer: the engine has said what it creates");
    Ok(Then::GoesOn)
}

// A collector restart belongs to the waiting game. Give it its own request
// so it can never replace the main game or bypass the collection checks.
fn collect(supervised: bool, initial: impl IntoIterator<Item = std::ffi::OsString>) -> std::io::Result<ExitStatus> {
    use std::os::windows::process::CommandExt;
    let program = std::env::current_exe()?;
    let mut initial = Some(initial);
    let mut command = |arguments: Option<&str>| {
        let mut cmd = Command::new(&program);
        cmd.env(COLLECTS, "1");
        match arguments {
            None => cmd.args(initial.take().unwrap()),
            Some(args) => cmd.raw_arg(args),
        };
        cmd
    };
    let run = |mut cmd: Command| until_it_ends(cmd.spawn()?);
    if supervised { crate::system::restart::supervise(command, run) } else { run(command(None)) }
}

fn until_it_ends(mut game: Child) -> std::io::Result<ExitStatus> {
    // SAFETY: a plain call: that process may come to the front.
    unsafe { AllowSetForegroundWindow(game.id()) };
    let mut began = Some(Instant::now());
    loop {
        if let Some(ended) = game.try_wait()? {
            return Ok(ended);
        }
        if began.is_some_and(|b| b.elapsed() >= COVERED) {
            began = None;
            waiting::over();
        }
        std::thread::sleep(LOOK);
    }
}

/// When nothing new has come for a while, that was all: behind the world's, or once there is a world.
#[derive(Default)]
struct Named {
    created: u64,
    since: Option<Instant>,
}

impl Named {
    /// `world`: it is drawn.
    fn all(&mut self, created: u64, world: bool, now: Instant) -> bool {
        if created != self.created || self.since.is_none() {
            (self.created, self.since) = (created, Some(now));
        }
        (created >= MANY || world && created > 0) && self.since.is_some_and(|since| now - since >= QUIET)
    }
}

/// In the process that is there for the list: ends it when the list is whole and on disk.
pub(super) fn until_all_is_named(met: &Met, folder: &Path) {
    let mut named = Named::default();
    loop {
        std::thread::sleep(LOOK);
        let all = named.all(met.created(), frames::world_drawn(), Instant::now());
        if met.created() >= MANY {
            NAMED.store(true, Relaxed);
        }
        if all && met.is_written() {
            break;
        }
    }
    if let Err(why) = std::fs::write(folder.join(WHOLE), title::BUILD) {
        tracing::warn!("PC renderer: {}: {why}", folder.display());
    }
    tracing::info!("PC renderer: that is all the engine creates: {}", met.line());
    crate::system::end("everything is known that is to be prepared; it opens again behind that");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collector_requests_a_replacement() {
        if only_collects() && let Ok(id) = std::env::var(crate::system::restart::KEY) {
            crate::system::restart::send(&id, "--exact render::collect::tests::replacement_collector_fails").unwrap();
            std::process::exit(crate::system::restart::EXIT as i32);
        }
    }

    #[test]
    fn replacement_collector_fails() {
        if only_collects() && std::env::var_os(crate::system::restart::KEY).is_some() {
            std::process::exit(23);
        }
    }

    #[test]
    fn wait_for_the_last_collector() {
        let status = collect(true, ["--exact".into(), "render::collect::tests::collector_requests_a_replacement".into()]).unwrap();
        assert_eq!(status.code(), Some(23));
        assert!(collected(status).is_err());
    }

    #[test]
    fn replace_with_a_lost_device() {
        if only_collects() && let Ok(id) = std::env::var(crate::system::restart::KEY) {
            crate::system::restart::send(&id, "--exact render::collect::tests::collector_loses_device").unwrap();
            std::process::exit(crate::system::restart::EXIT as i32);
        }
    }

    #[test]
    fn collector_loses_device() {
        if only_collects() && std::env::var_os(crate::system::restart::KEY).is_some() {
            std::process::exit(0x887A_0005_u32 as i32);
        }
    }

    #[test]
    fn a_device_failure_reaches_the_launcher_after_collection_or_replacement() {
        use std::os::windows::process::ExitStatusExt;
        for name in ["collector_loses_device", "replace_with_a_lost_device"] {
            let action = format!("render::collect::tests::{name}");
            let status = collect(true, ["--exact".into(), action.into()]).unwrap();
            assert_eq!(collected(status), Ok(Then::DeviceLost(0x887A_0005)));
        }
        for code in [0x887A_0005, 0x887A_0006, 0x887A_0007] {
            assert_eq!(collected(ExitStatus::from_raw(code)), Ok(Then::DeviceLost(code)));
        }
        assert_eq!(collected(ExitStatus::from_raw(0)), Ok(Then::GoesOn));
        assert!(collected(ExitStatus::from_raw(0xC000_0005)).is_err());
    }

    #[test]
    fn the_worlds_are_waited_for_and_then_a_silence() {
        let (mut named, began) = (Named::default(), Instant::now());
        let mut at = |created, world, seconds| named.all(created, world, began + Duration::from_secs(seconds));
        // The menu may stand there for as long as somebody likes.
        assert!(!at(60_699, false, 3) && !at(60_699, false, 900));
        assert!(!at(84_184, false, 901) && !at(84_184, false, 904));
        assert!(!at(84_190, false, 905) && !at(84_190, false, 908));
        assert!(at(84_190, false, 909));
        // Another console's settings, with fewer of them.
        let (mut named, began) = (Named::default(), Instant::now());
        assert!(!named.all(50_000, true, began));
        assert!(named.all(50_000, true, began + QUIET));
        assert!(!Named::default().all(0, true, began));
    }

    #[test]
    fn a_list_is_whole_by_its_length_or_by_what_was_written_down() {
        let folder = std::env::temp_dir().join(format!("hustler-collect-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let list = folder.join("created.bin");
        let of = |n: usize| [&created::TAG[..], &[1, 0, 0, 0, 0].repeat(n)].concat();
        assert!(!is_whole(&folder, std::slice::from_ref(&list)));
        std::fs::write(&list, of(60_699)).unwrap();
        assert!(!is_whole(&folder, std::slice::from_ref(&list)));
        std::fs::write(&list, of(84_000)).unwrap();
        assert!(is_whole(&folder, std::slice::from_ref(&list)));
        std::fs::remove_file(&list).unwrap();
        std::fs::write(folder.join(WHOLE), "another build").unwrap();
        assert!(!is_whole(&folder, &[]));
        std::fs::write(folder.join(WHOLE), title::BUILD).unwrap();
        assert!(is_whole(&folder, &[]));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
