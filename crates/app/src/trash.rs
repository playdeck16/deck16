// SPDX-License-Identifier: GPL-3.0-only

//! Puts a file into the wastebasket of the system, from where the user can
//! take it back. Deck16 itself deletes nothing the user may have made.

use std::io;
use std::path::Path;

#[cfg(target_os = "macos")]
pub fn put(file: &Path) -> io::Result<()> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let Some(path) = file.to_str() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the path of the file is no text",
        ));
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|error| io::Error::other(error.localizedDescription().to_string()))
}

#[cfg(windows)]
pub fn put(file: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };
    // A list of paths, which ends with an empty one.
    let from: Vec<u16> = file.as_os_str().encode_wide().chain([0, 0]).collect();
    // SAFETY: every part is a number or a pointer, for which zero is a
    // value; the path outlives the call.
    let (failed, stopped) = unsafe {
        let mut work: SHFILEOPSTRUCTW = std::mem::zeroed();
        work.wFunc = FO_DELETE;
        work.pFrom = from.as_ptr();
        work.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
        let failed = SHFileOperationW(&mut work);
        (failed, work.fAnyOperationsAborted != 0)
    };
    if failed != 0 || stopped {
        return Err(io::Error::other(format!(
            "the file did not go into the recycle bin ({failed})"
        )));
    }
    Ok(())
}

/// As the desktops of Linux agreed on it: the file moves into a folder of
/// the user's, and a note beside it says where it was and since when.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn put(file: &Path) -> io::Result<()> {
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;
    let home = || std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"));
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(home)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no folder for deleted files"))?;
    let (files, notes) = (data.join("Trash/files"), data.join("Trash/info"));
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&notes)?;
    let file = fs::canonicalize(file)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    // Only letters that mean nothing in an address stay as they are.
    let address: String = file
        .as_os_str()
        .as_bytes()
        .iter()
        .map(|&byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            byte => format!("%{byte:02X}"),
        })
        .collect();
    // The clock on the wall, which the standard library does not read.
    let now = std::process::Command::new("date")
        .arg("+%Y-%m-%dT%H:%M:%S")
        .output()?;
    let now = String::from_utf8_lossy(&now.stdout);
    let said = format!(
        "[Trash Info]\nPath={address}\nDeletionDate={}\n",
        now.trim()
    );
    // The note first, and under a name nothing has there yet.
    for number in 1..10_000 {
        let name = match number {
            1 => name.to_string(),
            number => format!("{name}.{number}"),
        };
        let note = notes.join(format!("{name}.trashinfo"));
        let made = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&note);
        match made {
            Ok(mut made) => {
                use std::io::Write;
                let moved = made
                    .write_all(said.as_bytes())
                    .and_then(|()| deck16_core::patient::rename(&file, files.join(&name)));
                if moved.is_err() {
                    let _ = fs::remove_file(&note);
                }
                return moved;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("the folder for deleted files is full"))
}

#[cfg(test)]
mod tests {
    // Nothing is put into the real wastebasket here; on a Mac the test
    // would leave a file there with every run. That it arrives is seen in
    // the app.
    #[cfg(not(any(target_os = "macos", windows)))]
    #[test]
    fn a_deleted_file_can_be_taken_back() {
        // One at a time: the folder is named by the environment.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a b.dem");
        std::fs::write(&file, "x").unwrap();
        std::env::set_var("XDG_DATA_HOME", dir.path().join("data"));
        super::put(&file).unwrap();
        std::env::remove_var("XDG_DATA_HOME");
        assert!(!file.exists());
        let kept = dir.path().join("data/Trash/files/a b.dem");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), "x");
        let note = dir.path().join("data/Trash/info/a b.dem.trashinfo");
        let note = std::fs::read_to_string(note).unwrap();
        assert!(
            note.starts_with("[Trash Info]\nPath=/") && note.contains("a%20b.dem\nDeletionDate=2")
        );
    }
}
