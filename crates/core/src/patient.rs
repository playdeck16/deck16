// SPDX-License-Identifier: GPL-3.0-only

//! Moving files on Windows, where others look at them.
//!
//! The virus scanner of Windows opens every file that was just written, and
//! while it reads one nobody can give the file another name. It lets go after
//! a moment. An installation moves thousands of files it has just unpacked,
//! and one of them is always being looked at.
//!
//! What a program started by Deck16 was given open is another matter: that
//! can take half an hour. See `closed_to_children.h` in `deck16-archive-sys`.

use crate::install::Cancel;
use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long is waited after the first time. Each wait is longer than the one
/// before.
const WAIT: Duration = Duration::from_millis(40);
const LONGEST_WAIT: Duration = Duration::from_secs(1);
/// How long it is tried.
const USUALLY: Duration = Duration::from_secs(12);
/// The same for what an installation has just unpacked. A single file that is
/// denied can also mean that it is not allowed at all, so that is not for it.
const UNPACKED: Duration = Duration::from_secs(120);
/// And where the window waits for it, for what is no loss.
const BRIEFLY: Duration = Duration::from_secs(1);

thread_local! {
    /// What ends the work of this thread, while it has time.
    static WORK: RefCell<Option<Cancel>> = const { RefCell::new(None) };
}

/// Until it is dropped, the work of this thread has time for what is being
/// looked at, and stops waiting when it is cancelled.
#[must_use]
pub struct HasTime(Option<Cancel>);

pub fn has_time(cancel: &Cancel) -> HasTime {
    HasTime(WORK.replace(Some(cancel.clone())))
}

impl Drop for HasTime {
    fn drop(&mut self) {
        WORK.set(self.0.take());
    }
}

/// Another program has the file open: "access denied", "in use" and "partly
/// locked", as Windows numbers them.
fn is_looked_at(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// How long a move of something unpacked is worth another try. A folder with
/// a file in it that is looked at counts as denied, not as in use.
fn worth_trying(error: &io::Error, from: &Path) -> Duration {
    if error.raw_os_error() == Some(5) && !from.is_dir() {
        USUALLY
    } else {
        UNPACKED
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
    try_for(from.as_ref(), to.as_ref(), |_| USUALLY)
}

/// The same for what may as well stay where it is, and must hold up nobody.
pub fn rename_briefly(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    try_for(from.as_ref(), to.as_ref(), |_| BRIEFLY)
}

/// The same for what was just unpacked. Takes its time in work that
/// [`has_time`]; if that is cancelled meanwhile, the error is "interrupted".
pub fn rename_unpacked(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    let Some(cancel) = WORK.with_borrow(Clone::clone) else {
        return rename(from, to);
    };
    let moved = try_for(from, to, |error| {
        if cancel.is_set() {
            Duration::ZERO
        } else {
            worth_trying(error, from)
        }
    });
    moved.map_err(|error| match is_looked_at(&error) && cancel.is_set() {
        true => io::ErrorKind::Interrupted.into(),
        false => error,
    })
}

fn try_for(from: &Path, to: &Path, time: impl Fn(&io::Error) -> Duration) -> io::Result<()> {
    let start = Instant::now();
    let mut tried = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) if is_looked_at(&error) && start.elapsed() < time(&error) => {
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
    fn what_was_unpacked_gets_time_until_the_work_is_cancelled() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("a"), folder.path().join("b"));
        fs::write(&from, "text").unwrap();
        let time = |code, from: &Path| worth_trying(&io::Error::from_raw_os_error(code), from);
        assert_eq!(time(32, &from), UNPACKED);
        assert_eq!(time(5, &from), USUALLY);
        assert_eq!(time(5, folder.path()), UNPACKED);

        let cancel = Cancel::default();
        let work = has_time(&cancel);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let open = fs::OpenOptions::new().read(true).share_mode(1).open(&from);
            let open = open.unwrap();
            let user = cancel.clone();
            let ends = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(500));
                user.now();
            });
            let start = Instant::now();
            let error = rename_unpacked(&from, &to).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Interrupted);
            let told = crate::install::common::write_error(&to)(error);
            assert!(matches!(told, crate::install::InstallError::Cancelled));
            let took = start.elapsed();
            assert!(took > Duration::from_millis(400) && took < Duration::from_secs(5));
            assert!(rename_briefly(&from, &to).is_err());
            ends.join().unwrap();
            drop(open);
        }
        rename_unpacked(&from, &to).unwrap();
        drop(work);
        assert!(WORK.with_borrow(Option::is_none));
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
