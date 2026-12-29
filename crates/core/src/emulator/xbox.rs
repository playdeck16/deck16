// SPDX-License-Identifier: GPL-3.0-only

//! What Deck16 does about the one way xemu falls over in the middle of a
//! match, and about the saves that may be lost with it.
//!
//! xemu gives up when a game plays a sound whose first part is not ready yet
//! ("Assertion failed: segment_offset != 0"), which Unreal Championship does
//! now and then. On the console such a sound is silent for that moment. The
//! project knows of it (issue 380); no release leaves the sound out so far.
//! So the one jump that leads there leads to the end of the function
//! instead, where it says for other reasons that there is nothing to hear.

use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

const DISK: &str = "xbox_hdd.qcow2";
/// The same as it was before the last start, or before the last that ended
/// well where others did not since.
const BEFORE: &str = "xbox_hdd.before.qcow2";
/// There from a start until the game has ended well.
const OPEN: &str = "xbox_hdd.open";

/// xemu 0.8.141 for Windows: how large it is, where the jump is, and what
/// stands there before and after.
const LONG: u64 = 28821596;
const AT: usize = 0x2bb614;
const JUMP: [u8; 6] = [0x0f, 0x84, 0xa2, 0x10, 0x00, 0x00];
const PAST: [u8; 6] = [0x0f, 0x84, 0xdb, 0x0e, 0x00, 0x00];

/// Takes that jump out of xemu. Every other build is left as it is.
pub(super) fn mend(program: &Path) -> io::Result<bool> {
    if !cfg!(windows) || fs::metadata(program)?.len() != LONG {
        return Ok(false);
    }
    let Some(mended) = mended(fs::read(program)?) else {
        return Ok(false);
    };
    let new = program.with_extension("new");
    fs::write(&new, mended)?;
    fs::rename(&new, program)?;
    Ok(true)
}

fn mended(mut program: Vec<u8>) -> Option<Vec<u8>> {
    let there = program.get_mut(AT..AT + JUMP.len())?;
    (*there == JUMP).then(|| there.copy_from_slice(&PAST))?;
    Some(program)
}

/// Keeps the disk of the console as it is now, before a game writes to it.
/// After one that did not end well it may be damaged, and what was kept
/// before that stays. Answers whether it was kept anew.
pub(super) fn keep(data: &Path) -> io::Result<bool> {
    let disk = data.join(DISK);
    if !disk.is_file() {
        return Ok(false);
    }
    let (before, open) = (data.join(BEFORE), data.join(OPEN));
    if before.is_file() && open.exists() {
        return Ok(false);
    }
    let new = data.join("xbox_hdd.new.qcow2");
    fs::copy(&disk, &new)?;
    fs::rename(&new, before)?;
    fs::write(open, "")?;
    Ok(true)
}

/// The game ended as it should: its disk is good.
pub fn ended_well(title: &str, data_dir: &Path) {
    if let Some(data) = data_of(title, data_dir) {
        let _ = fs::remove_file(data.join(OPEN));
    }
}

/// How a start of `title` went about its saves and its emulator, for the
/// log. `None` for what does not run in xemu.
pub fn told(title: &str, data_dir: &Path) -> Option<String> {
    data_of(title, data_dir)?;
    LAST.lock().unwrap_or_else(PoisonError::into_inner).take()
}

static LAST: Mutex<Option<String>> = Mutex::new(None);

/// Both of the above, before a start.
pub(super) fn prepare(program: &Path, data: &Path) {
    let mend = match mend(program) {
        Ok(true) => "mended now".to_owned(),
        Ok(false) if is_mended(program) => "mended before".to_owned(),
        Ok(false) => "as it came".to_owned(),
        Err(error) => format!("not mended: {error}"),
    };
    let saves = match keep(data) {
        Ok(true) => "kept anew".to_owned(),
        Ok(false) => "nothing kept anew".to_owned(),
        Err(error) => format!("not kept: {error}"),
    };
    let told = format!("xemu is {mend}, saves: {saves}");
    *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some(told);
}

fn is_mended(program: &Path) -> bool {
    let there = || {
        let mut file = fs::File::open(program).ok()?;
        let mut there = [0; PAST.len()];
        file.seek(SeekFrom::Start(AT as u64)).ok()?;
        file.read_exact(&mut there).ok()?;
        Some(there)
    };
    there() == Some(PAST)
}

/// Whether the saves from before the last start of `title` are there, and
/// others than those of now.
pub fn has_former_saves(title: &str, data_dir: &Path) -> bool {
    let Some(data) = data_of(title, data_dir) else {
        return false;
    };
    match (fs::read(data.join(DISK)), fs::read(data.join(BEFORE))) {
        (Ok(now), Ok(before)) => now != before,
        _ => false,
    }
}

/// Takes the saves from before the last start. Those of now take their
/// place, so the same once more brings them back.
pub fn take_former_saves(title: &str, data_dir: &Path) -> io::Result<()> {
    let data = data_of(title, data_dir).ok_or(io::ErrorKind::NotFound)?;
    let (now, before) = (data.join(DISK), data.join(BEFORE));
    let aside = data.join("xbox_hdd.aside.qcow2");
    fs::metadata(&before)?;
    fs::rename(&now, &aside)?;
    if let Err(error) = fs::rename(&before, &now) {
        fs::rename(&aside, &now)?;
        return Err(error);
    }
    // What is in use now is the good one.
    let _ = fs::remove_file(data.join(OPEN));
    fs::rename(&aside, &before)
}

fn data_of(title: &str, data_dir: &Path) -> Option<std::path::PathBuf> {
    let emulator = super::Emulator::for_title(title).filter(|emulator| emulator.id == "xemu")?;
    Some(super::set_up::saves_dir(emulator, data_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_that_jump_is_changed_and_only_once() {
        let mut program = vec![7; AT + 100];
        assert_eq!(mended(program.clone()), None);
        program[AT..AT + 6].copy_from_slice(&JUMP);
        let new = mended(program.clone()).unwrap();
        assert_eq!(new[AT..AT + 6], PAST);
        assert_eq!(
            (&new[..AT], &new[AT + 6..]),
            (&program[..AT], &program[AT + 6..])
        );
        assert_eq!(mended(new), None);
        assert_eq!(mended(vec![0; 10]), None);
    }

    #[test]
    fn saves_go_back_and_forth_and_none_is_lost() {
        let dir = tempfile::tempdir().unwrap();
        let Some(data) = data_of("uc", dir.path()) else {
            return;
        };
        fs::create_dir_all(&data).unwrap();
        keep(&data).unwrap();
        assert!(!has_former_saves("uc", dir.path()));
        fs::write(data.join(DISK), "good").unwrap();
        keep(&data).unwrap();
        assert!(!has_former_saves("uc", dir.path()));
        fs::write(data.join(DISK), "damaged").unwrap();
        assert!(has_former_saves("uc", dir.path()));
        let now = || fs::read_to_string(data.join(DISK)).unwrap();
        take_former_saves("uc", dir.path()).unwrap();
        assert_eq!(now(), "good");
        take_former_saves("uc", dir.path()).unwrap();
        assert_eq!(now(), "damaged");
        assert!(!has_former_saves("ps2", dir.path()));
    }

    #[test]
    fn a_start_after_a_bad_end_leaves_the_good_saves() {
        let dir = tempfile::tempdir().unwrap();
        let Some(data) = data_of("uc", dir.path()) else {
            return;
        };
        fs::create_dir_all(&data).unwrap();
        let kept = || fs::read_to_string(data.join(BEFORE)).unwrap();
        fs::write(data.join(DISK), "good").unwrap();
        assert!(keep(&data).unwrap());
        fs::write(data.join(DISK), "damaged").unwrap();
        assert!(!keep(&data).unwrap());
        assert_eq!(kept(), "good");
        assert!(has_former_saves("uc", dir.path()));
        fs::write(data.join(DISK), "played on").unwrap();
        ended_well("uc", dir.path());
        assert!(keep(&data).unwrap());
        assert_eq!(kept(), "played on");
        // Taken back, the good ones are what is kept next.
        fs::write(data.join(DISK), "damaged").unwrap();
        take_former_saves("uc", dir.path()).unwrap();
        assert!(keep(&data).unwrap());
        assert_eq!(kept(), "played on");
    }
}
