//! Renaming a folder of saves that another program reads at that moment.
//!
//! From Suspect (`xgamesave.rs`, GPL-3.0-or-later); Flint keeps the path out of the log.

use std::path::Path;

/// How long a save or a delete waits, at most, for another program to close what it has open in the folder.
///
/// The thread that waits keeps its turn, not the queue's lock: a submit still joins the queue at once, while
/// every read, query and delete behind it waits too, on the title's own threads (its watchdog gives them
/// 30 s). The exit gives the saves of that queue 3 s, so a wait must stay well below that.
const HELD_LIMIT: std::time::Duration = std::time::Duration::from_secs(1);

/// Whether another program may be what keeps a folder from being renamed: a file in it is open, however
/// it is shared (access denied), or the folder itself is, without sharing deletion (sharing violation).
/// A target that is in the way and not empty (145) is no such thing, and no wait would move it.
fn is_held(e: &std::io::Error) -> bool {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    cfg!(windows) && matches!(e.raw_os_error(), Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION))
}

/// Renames a folder of saves. A virus scan or a backup may be reading a file in it, a new one above all, so a
/// refused rename is tried again, after 1 ms and then twice as long each time up to 50 ms, for up to
/// [`HELD_LIMIT`]; past it, or for any other reason, the error is the rename's own.
pub(super) fn rename_held(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let mut wait = Duration::from_millis(1);
    let mut held = false;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if is_held(&e) && start.elapsed() < HELD_LIMIT => {
                held = true;
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_millis(50));
            }
            done => {
                if held && done.is_ok() {
                    let ms = start.elapsed().as_millis() as u64;
                    tracing::info!(ms, "game save: waited for another program to close a file");
                }
                return done;
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::super::{Container, S_OK, Source, Update, commit, container_dir, legacy_tests::Fixture, read};
    use super::*;

    /// Commits version `number` while another program reads its first file: opened, shared in every way, as
    /// soon as it is there, and closed after `hold` or once the commit is over. Gives the commit's result, how
    /// long it took, and how long after its start the file was closed.
    fn commit_while_read(
        dir: &Path,
        number: u64,
        data: &[u8],
        hold: std::time::Duration,
    ) -> (std::io::Result<()>, std::time::Duration, std::time::Duration) {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        use std::time::{Duration, Instant};
        let staged = dir.join(format!("v{number}.new"));
        // What an earlier try left is not the new file.
        let _ = std::fs::remove_dir_all(&staged);
        let file = staged.join("0");
        let (held, over) = (AtomicBool::new(false), AtomicBool::new(false));
        std::thread::scope(|threads| {
            let reader = threads.spawn(|| {
                let open = loop {
                    match std::fs::File::open(&file) {
                        Ok(open) => break Some(open),
                        Err(_) if over.load(SeqCst) => break None,
                        Err(_) => {}
                    }
                };
                if open.is_some() {
                    held.store(true, SeqCst);
                    let since = Instant::now();
                    while !over.load(SeqCst) && since.elapsed() < hold {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
                drop(open);
                Instant::now()
            });
            // A commit the reader came too late for says nothing: made again.
            let first = Instant::now();
            let (start, result, took) = loop {
                let _ = std::fs::remove_dir_all(dir.join(format!("v{number}")));
                let start = Instant::now();
                let result = commit(dir, number, "slot", "", &[("checkpoint", Source::Data(data))]);
                let took = start.elapsed();
                if held.load(SeqCst) || result.is_err() || first.elapsed() > Duration::from_secs(60) {
                    break (start, result, took);
                }
            };
            over.store(true, SeqCst);
            let closed = reader.join().unwrap().saturating_duration_since(start);
            assert!(held.load(SeqCst) || result.is_err(), "the reader never got hold of the new file");
            (result, took, closed)
        })
    }

    #[test]
    fn a_new_file_open_elsewhere_for_a_moment_does_not_cost_the_save() {
        let fixture = Fixture::new();
        let root = fixture.0.clone();
        let c = Container { dir: container_dir(&root, "slot"), name: "slot".into() };
        // A machine so busy that the file stays open past the limit says nothing: made again.
        let saved = (0..5).find_map(|_| {
            let (result, _, closed) = commit_while_read(&c.dir, 1, b"new", std::time::Duration::from_millis(200));
            (result.is_ok() || closed < HELD_LIMIT).then_some(result)
        });
        saved.expect("the file was never closed in time").unwrap();
        assert!(!c.dir.join("v1.new").exists());
        assert_eq!(read(&c, None).unwrap(), vec![("checkpoint".into(), b"new".to_vec())]);
    }

    #[test]
    fn a_new_file_that_stays_open_fails_the_save_and_keeps_the_last_one() {
        let fixture = Fixture::new();
        let root = fixture.0.clone();
        let c = Container { dir: container_dir(&root, "slot"), name: "slot".into() };
        commit(&c.dir, 1, "slot", "", &[("checkpoint", Source::Data(b"old"))]).unwrap();
        let (refused, took, _) = commit_while_read(&c.dir, 2, b"new", std::time::Duration::MAX);
        let refused = refused.unwrap_err();
        assert!(took >= HELD_LIMIT, "{took:?}");
        assert_eq!(refused.raw_os_error(), Some(5), "{refused}"); // ERROR_ACCESS_DENIED
        assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(read(&c, None).unwrap(), vec![("checkpoint".into(), b"old".to_vec())]);
        // The next save finds nothing in its way.
        let update = Update { dir: c.dir.clone(), name: c.name.clone(), display: None,
            changes: vec![("checkpoint".into(), Some(b"next".to_vec()))] };
        assert_eq!(update.submit(), S_OK);
        assert_eq!(read(&c, None).unwrap(), vec![("checkpoint".into(), b"next".to_vec())]);
    }

    #[test]
    fn a_rename_waits_only_for_a_folder_in_use_and_only_for_a_moment() {
        use std::time::{Duration, Instant};
        for (code, held) in [(5, true), (32, true), (2, false), (3, false), (112, false), (145, false)] {
            assert_eq!(is_held(&std::io::Error::from_raw_os_error(code)), held, "{code}");
        }
        let fixture = Fixture::new();
        let root = fixture.0.clone();
        let (from, to) = (root.join("v1.new"), root.join("v1"));
        // How a rename is refused, and after how long. A machine that stalls says nothing of a wait: of a few
        // tries, the first one within `limit` counts.
        let refused = |limit: Duration| {
            let timed = (0..5).find_map(|_| {
                let start = Instant::now();
                let error = rename_held(&from, &to).unwrap_err();
                let took = start.elapsed();
                (took < limit).then_some((error, took))
            });
            timed.unwrap_or_else(|| panic!("no refusal within {limit:?}"))
        };
        // Nothing to rename: at once.
        assert_eq!(refused(HELD_LIMIT).0.kind(), std::io::ErrorKind::NotFound);
        // A file in the folder open: the whole wait, which ends well inside the 3 s of the exit, with the error
        // a plain rename gives.
        std::fs::create_dir(&from).unwrap();
        let open = std::fs::File::create(from.join("0")).unwrap();
        let plain = std::fs::rename(&from, &to).unwrap_err();
        assert_eq!(plain.raw_os_error(), Some(5)); // ERROR_ACCESS_DENIED
        let (error, took) = refused(Duration::from_secs(3));
        assert!(took >= HELD_LIMIT, "{took:?}");
        assert_eq!((error.raw_os_error(), error.kind()), (plain.raw_os_error(), plain.kind()));
        drop(open);
        rename_held(&from, &to).unwrap();
        // A target in the way that is not empty: at once, however long one waits it stays.
        std::fs::create_dir(&from).unwrap();
        assert_eq!(refused(HELD_LIMIT).0.raw_os_error(), Some(145)); // ERROR_DIR_NOT_EMPTY
    }
}
