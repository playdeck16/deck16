// SPDX-License-Identifier: GPL-3.0-only

//! Moving files on Windows, where others look at them.
//!
//! The virus scanner of Windows opens every file that was just written, and
//! while it reads one nobody can give the file another name. It lets go
//! after a moment, or after most of a minute when several games are unpacked
//! at the same time. An installation moves thousands of files it has just
//! unpacked, and one of them is always being looked at: Unreal Tournament
//! 2004 stopped at one of its textures that way.

use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long is waited after the first time. Each wait is longer than the one
/// before.
const WAIT: Duration = Duration::from_millis(40);
const LONGEST_WAIT: Duration = Duration::from_secs(1);
/// How long it is tried. Whoever is only being looked at gets more time than
/// what Windows denies, which can also mean that it is not allowed at all.
const IN_USE: Duration = Duration::from_secs(120);
const DENIED: Duration = Duration::from_secs(12);

/// Another program has the file open: "access denied", "in use" and "partly
/// locked", as Windows numbers them.
fn is_looked_at(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// How long a move that failed this way is worth another try. A folder with a
/// file in it that is looked at counts as denied, not as in use.
fn worth_trying(error: &io::Error, from: &Path) -> Duration {
    if !is_looked_at(error) {
        Duration::ZERO
    } else if error.raw_os_error() == Some(5) && !from.is_dir() {
        DENIED
    } else {
        IN_USE
    }
}

/// Windows also denies it when the file to be replaced is write-protected, as
/// everything that came from a CD is.
#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)]
fn let_replace(there: &Path) {
    if let Ok(found) = fs::metadata(there) {
        let mut open = found.permissions();
        if found.is_file() && open.readonly() {
            open.set_readonly(false);
            let _ = fs::set_permissions(there, open);
        }
    }
}

/// Gives a file or a folder another name, like [`fs::rename`].
pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    let start = Instant::now();
    let mut tried = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) if start.elapsed() < worth_trying(&error, from) => {
                tried += 1;
                #[cfg(windows)]
                let_replace(to);
                std::thread::sleep((WAIT * tried).min(LONGEST_WAIT));
            }
            done => return done,
        }
    }
}

/// How often a folder is tried, about three seconds in all.
const TRIES_FOLDER: u32 = 12;

/// Removes a folder with all that is in it, like [`fs::remove_dir_all`]. What
/// was unpacked only for a look stayed behind on Windows else, while it was
/// being looked at there.
pub fn remove_dir_all(folder: impl AsRef<Path>) -> io::Result<()> {
    let folder = folder.as_ref();
    // The folder of a file on its way out counts as not empty for a moment.
    let still_full = |error: &io::Error| cfg!(windows) && error.raw_os_error() == Some(145);
    let mut tried = 0;
    loop {
        match fs::remove_dir_all(folder) {
            Err(error) if tried < TRIES_FOLDER && (is_looked_at(&error) || still_full(&error)) => {
                tried += 1;
                std::thread::sleep(WAIT * tried);
            }
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_somebody_looks_at_is_moved_once_it_is_free() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("a"), folder.path().join("b"));
        fs::write(&from, "text").unwrap();
        #[cfg(windows)]
        let looks = {
            use std::os::windows::fs::OpenOptionsExt;
            // Others may read it, nobody may move it.
            let open = fs::OpenOptions::new().read(true).share_mode(1).open(&from);
            let open = open.unwrap();
            assert!(fs::rename(&from, &to).is_err());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                drop(open);
            })
        };
        rename(&from, &to).unwrap();
        #[cfg(windows)]
        looks.join().unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), "text");
        assert!(rename(&from, &to).is_err());
    }

    #[test]
    fn what_is_in_use_gets_more_time_than_what_is_denied() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a");
        fs::write(&file, "text").unwrap();
        let time = |code, from: &Path| worth_trying(&io::Error::from_raw_os_error(code), from);
        assert_eq!(time(2, &file), Duration::ZERO);
        if cfg!(windows) {
            assert_eq!(time(32, &file), IN_USE);
            assert_eq!(time(5, &file), DENIED);
            assert_eq!(time(5, folder.path()), IN_USE);
        } else {
            assert_eq!(time(5, folder.path()), Duration::ZERO);
        }
    }

    #[test]
    fn a_folder_somebody_looks_into_goes_once_it_is_free() {
        let folder = tempfile::tempdir().unwrap();
        let work = folder.path().join("work");
        fs::create_dir_all(work.join("deep")).unwrap();
        fs::write(work.join("deep/a.zip"), "text").unwrap();
        #[cfg(windows)]
        let looks = {
            use std::os::windows::fs::OpenOptionsExt;
            let file = work.join("deep/a.zip");
            let open = fs::OpenOptions::new().read(true).share_mode(1).open(file);
            let open = open.unwrap();
            assert!(fs::remove_dir_all(&work).is_err());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                drop(open);
            })
        };
        remove_dir_all(&work).unwrap();
        #[cfg(windows)]
        looks.join().unwrap();
        assert!(!work.exists());
        assert!(remove_dir_all(&work).is_err());
    }
}
