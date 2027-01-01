//! A save that another program holds for a moment is not a save that fails.
//!
//! A virus scanner, the search indexer or a backup opens files as they appear. Windows answers then that a file is in use or may not be
//! touched, and the title was told that its save could not be written, or read. What is refused that way is tried again, up to about five
//! seconds in all; and a leftover `v<N>.new` that somebody still holds open is gone around instead of ending the save.
//!
//! The waits and what counts as passing are after Shiraz 2.6 and 3.9 (2archiver), the folder that is gone around after LarpCity 4ba40b1ec by
//! way of Shiraz 4.1, all GPL-3.0-or-later. Written for Satella on 2027-01-01.

use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long is waited before each new try, in milliseconds.
const WAITS: &[u64] =
    if cfg!(test) { &[1, 2, 5, 10] } else { &[10, 20, 40, 80, 160, 320, 500, 500, 500, 500, 500, 500, 500, 500] };
/// So many names are tried for the folder of one version.
const NAMES: u64 = 16;

/// Whether what Windows said can be over in a moment: a scanner at the file (5, 32, 33), a mapped section (1224), a drive that wakes up
/// (21), no memory just then. Not: nothing is there (2, 3), or the disk is full (39, 112).
fn passes(e: &Error) -> bool {
    e.raw_os_error().is_some_and(|code| !matches!(code, 2 | 3 | 39 | 112))
        || matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::TimedOut)
}

/// `io`, again while what it fails at can be over in a moment.
pub(super) fn patient<T>(what: &str, mut io: impl FnMut() -> Result<T>) -> Result<T> {
    let mut tries = 0;
    loop {
        match io() {
            Ok(value) => {
                if tries > 0 {
                    tracing::info!(tries, "game save: {what} went through once the file was free");
                }
                return Ok(value);
            }
            Err(e) if passes(&e) && tries < WAITS.len() => {
                if tries == 0 {
                    tracing::info!("game save: {what} waits for a file another program holds ({e})");
                }
                std::thread::sleep(Duration::from_millis(WAITS[tries]));
                tries += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

/// A new, empty folder for version `number` on its way. One left over that cannot go is passed by: nothing is ever written into an old one,
/// whose files may be links into the last save. (What lies there goes when the container is looked at again.)
pub(super) fn staging(dir: &Path, number: u64) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let mut last: Error = ErrorKind::AlreadyExists.into();
    for n in 0..NAMES {
        let staged = dir.join(format!("v{}.new", number.saturating_add(n)));
        let held = std::fs::remove_dir_all(&staged).err().filter(|e| e.kind() != ErrorKind::NotFound);
        match std::fs::create_dir(&staged) {
            Ok(()) => return Ok(staged),
            // ("Access denied" is what Windows says of a folder that goes once its last holder lets go.)
            Err(e) if matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::PermissionDenied) => last = held.unwrap_or(e),
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_in_use_is_tried_again_and_a_missing_one_is_not() {
        for code in [5, 32, 33, 1224] {
            let mut left = 3;
            let got = patient("a test", || {
                left -= 1;
                if left > 0 { Err(Error::from_raw_os_error(code)) } else { Ok(7) }
            });
            assert_eq!((got.unwrap(), left), (7, 0), "{code}");
        }
        for code in [2, 3, 39, 112] {
            let mut tries = 0;
            let got: Result<()> = patient("a test", || {
                tries += 1;
                Err(Error::from_raw_os_error(code))
            });
            assert_eq!((got.unwrap_err().raw_os_error(), tries), (Some(code), 1));
        }
        let mut tries = 0;
        let got: Result<()> = patient("a test", || {
            tries += 1;
            Err(Error::from_raw_os_error(32))
        });
        assert_eq!((got.unwrap_err().raw_os_error(), tries), (Some(32), WAITS.len() + 1), "not for ever");
    }

    /// A leftover whose file is open and may not be deleted, as a scanner or a backup holds it: the save is made, beside it.
    #[cfg(windows)]
    #[test]
    fn a_leftover_that_is_held_open_does_not_lose_the_save() {
        use super::super::{Source, commit, container_dir, current_named, test_root};
        use std::os::windows::fs::OpenOptionsExt;
        let root = test_root("held");
        let dir = container_dir(&root, "test");
        commit(&dir, 1, "test", "", &[("checkpoint", Source::Data(b"first"))]).unwrap();
        let left = dir.join("v2.new");
        std::fs::create_dir(&left).unwrap();
        std::fs::write(left.join("0"), b"half a save").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(left.join("0")).unwrap();
        commit(&dir, 2, "test", "", &[("checkpoint", Source::Data(b"second"))]).unwrap();
        assert_eq!(std::fs::read(left.join("0")).unwrap(), b"half a save", "what is held was not written into");
        let now = current_named(&dir, "test").unwrap().unwrap();
        assert_eq!((now.highest, std::fs::read(now.blob(0)).unwrap()), (2, b"second".to_vec()));
        drop(held);
        // Looked at again, the leftover goes.
        current_named(&dir, "test").unwrap().unwrap();
        assert!(!left.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The last step of a save while somebody reads in its folder: it waits for them.
    #[cfg(windows)]
    #[test]
    fn a_rename_waits_for_who_holds_a_file_of_the_folder() {
        use super::super::test_root;
        use std::os::windows::fs::OpenOptionsExt;
        let root = test_root("rename");
        let (from, to) = (root.join("v1.new"), root.join("v1"));
        std::fs::create_dir(&from).unwrap();
        std::fs::write(from.join("0"), b"data").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(from.join("0")).unwrap();
        assert!(std::fs::rename(&from, &to).is_err(), "what the title was told before");
        let lets_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(4));
            drop(held);
        });
        patient("a test", || std::fs::rename(&from, &to)).unwrap();
        lets_go.join().unwrap();
        assert_eq!(std::fs::read(to.join("0")).unwrap(), b"data");
        std::fs::remove_dir_all(root).unwrap();
    }
}
