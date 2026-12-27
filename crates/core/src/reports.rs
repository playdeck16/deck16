// SPDX-License-Identifier: GPL-3.0-only

//! Everything that says why something went wrong, in one folder on the
//! desktop: Deck16's own report and notes, and what the games and the
//! emulators wrote down themselves. For somebody who is to send them on and
//! does not know where any of it lies. Nothing is sent from here.
//!
//! The notes of the games name the user and sometimes more. Lines that name
//! them, or speak of keys and of being signed in, stay out.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::log::{hide_home, home_directory};

/// The folder on the desktop.
pub const FOLDER: &str = "Deck16-Report";
/// The games that write notes of their own.
pub const GAMES: &[&str] = &[
    "unreal", "ut99", "ut2003", "ut2004", "unreal2", "ut3", "ut4",
];
/// How far down notes are looked for, and how many of one place are taken.
const DEPTH: usize = 6;
const EACH: usize = 8;
/// A game that fails in a circle writes until the disk is full. The end is
/// what tells.
const MOST: usize = 2 * 1024 * 1024;
/// What a line that stays out has in it, in small letters.
const PRIVATE: [&str; 20] = [
    "cdkey",
    "cd-key",
    "cd key",
    "token",
    "password",
    "passwort",
    "authticket",
    "auth_",
    "authorization",
    "bearer",
    "epicuserid",
    "username",
    "user: ",
    "computer: ",
    // Unreal Engine 3 and 4 name the computer once more, with its address.
    "winsock: i am ",
    "loginid",
    "accountid",
    "userid",
    "displayname",
    "logged in",
];

/// Lays the folder anew. `report` is Deck16's own, `places` are the names
/// and folders notes are looked for in.
pub fn lay(
    desktop: &Path,
    report: &[u8],
    own_log: &[PathBuf],
    places: &[(String, Vec<PathBuf>)],
) -> io::Result<PathBuf> {
    let folder = desktop.join(FOLDER);
    if folder.is_dir() {
        // Only what an earlier report laid there.
        for entry in fs::read_dir(&folder)?.flatten() {
            let ours = entry
                .path()
                .extension()
                .is_some_and(|kind| kind == "txt" || kind == "json" || kind == "log");
            if ours {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("Deck16-Report.json"), report)?;
    let home = home_directory();
    let lay = |name: String, file: &Path| {
        // One that cannot be read is left out, the others still help.
        if let Ok(text) = readable(file, home.as_deref()) {
            let _ = fs::write(folder.join(name), text);
        }
    };
    for file in own_log.iter().filter(|file| file.is_file()) {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        lay(format!("Deck16-{name}"), file);
    }
    for (name, folders) in places {
        let mut found = Vec::new();
        for folder in folders {
            notes_in(folder, DEPTH, &mut found);
        }
        found.sort();
        found.dedup();
        found.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
        for (number, (_, file)) in found.iter().take(EACH).enumerate() {
            let own = file.file_stem().unwrap_or_default().to_string_lossy();
            lay(format!("{name}-{}-{own}.txt", number + 1), file);
        }
    }
    Ok(folder)
}

/// The notes below a folder, with the time each was written.
fn notes_in(folder: &Path, depth: usize, found: &mut Vec<(SystemTime, PathBuf)>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (path, Ok(kind)) = (entry.path(), entry.file_type()) else {
            continue;
        };
        if kind.is_dir() {
            if depth > 0 {
                notes_in(&path, depth - 1, found);
            }
            continue;
        }
        let is_note = path
            .extension()
            .is_some_and(|kind| kind.eq_ignore_ascii_case("log"))
            || path.file_name().is_some_and(|name| {
                // The PC versions of the Championships and PCSX2 name theirs so.
                name == "play_log.txt" || name == "emulog.txt"
            });
        let written = entry.metadata().ok().filter(|about| about.len() > 0);
        if let (true, Some(Ok(when))) = (is_note, written.map(|about| about.modified())) {
            found.push((when, path));
        }
    }
}

/// The end of a note as text, without what is nobody's business.
fn readable(file: &Path, home: Option<&str>) -> io::Result<String> {
    let bytes = fs::read(file)?;
    let text = if bytes.starts_with(&[0xff, 0xfe]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let start = text.len().saturating_sub(MOST);
    let start = (start..=text.len())
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(0);
    let mut out = String::new();
    for line in text[start..].lines() {
        let small = line.to_lowercase();
        if PRIVATE.iter().any(|word| small.contains(word)) {
            continue;
        }
        out.push_str(&hide_home(line, home));
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_notes_lie_together_and_name_nobody() {
        let root = tempfile::tempdir().unwrap();
        let system = root.path().join("Games/UT/System");
        fs::create_dir_all(&system).unwrap();
        let home = home_directory().unwrap();
        fs::write(
            system.join("UT.log"),
            format!("Log: Base {home}/x\nInit: Computer: PC\nInit: User: somebody\nCdKey=1\nLogInit: WinSock: I am PC (10.0.0.1:0)\nCritical: bang\n"),
        )
        .unwrap();
        fs::write(system.join("UT.ini"), "no note").unwrap();
        let mut wide = vec![0xff, 0xfe];
        wide.extend("Log: wide\n".encode_utf16().flat_map(u16::to_le_bytes));
        fs::write(system.join("Editor.log"), wide).unwrap();
        let desktop = root.path().join("Desktop");
        let places = [("ut99".to_owned(), vec![root.path().join("Games/UT")])];
        for _ in 0..2 {
            let folder = lay(&desktop, b"{}", &[], &places).unwrap();
            let mut all: Vec<String> = fs::read_dir(&folder)
                .unwrap()
                .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
                .collect();
            all.sort();
            assert_eq!(
                all,
                ["Log: Base ~/x\nCritical: bang\n", "Log: wide\n", "{}"]
            );
        }
    }
}
