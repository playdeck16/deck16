// SPDX-License-Identifier: GPL-3.0-only

//! Moving files on Windows, where others look at them.
//!
//! The virus scanner of Windows opens every file that was just written, and
//! while it reads one nobody can give the file another name. It lets go
//! after a moment. An installation moves thousands of files it has just
//! unpacked, and one of them is always being looked at: Unreal Tournament
//! 2004 stopped at one of its textures that way.

use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

/// How often it is tried, and how long is waited after the first time. Each
/// wait is longer than the one before; all of them are about twelve seconds.
const TRIES: u32 = 24;
const WAIT: Duration = Duration::from_millis(40);

/// Another program has the file open: "access denied", "in use" and "partly
/// locked", as Windows numbers them.
fn is_looked_at(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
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
    let mut tried = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) if tried < TRIES && is_looked_at(&error) => {
                tried += 1;
                #[cfg(windows)]
                let_replace(to);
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
}
