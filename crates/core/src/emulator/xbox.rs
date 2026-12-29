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
use std::io;
use std::path::Path;

const DISK: &str = "xbox_hdd.qcow2";
/// The same as it was before the last start.
const BEFORE: &str = "xbox_hdd.before.qcow2";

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
pub(super) fn keep(data: &Path) -> io::Result<()> {
    let disk = data.join(DISK);
    if !disk.is_file() {
        return Ok(());
    }
    let new = data.join("xbox_hdd.new.qcow2");
    fs::copy(&disk, &new)?;
    fs::rename(&new, data.join(BEFORE))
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
}
