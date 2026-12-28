// SPDX-License-Identifier: GPL-3.0-only

//! What the last steps have in common on every system: a scratch directory
//! next to the final place, unpacking the disc and unpacking its maps.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use super::download::{download, Stage, Wanted};
use super::{take, uz, Cancel, InstallError, Progress, Reporter, Step};
use crate::catalog::{DataPackage, DiscInstaller};
use crate::extract::{extract_archive, extract_installshield_groups, ExtractLimits};
use crate::platform::Arch;

/// Lies in a folder from which Deck16 removed a game and kept the settings.
/// A new installation may go into such a folder, beside what was kept.
pub const KEPT: &str = ".deck16-kept";

/// Whether something is in the way at `path` that a new installation must
/// not touch. What an earlier removal kept in `folder` is not.
pub fn in_the_way(path: &Path, folder: &Path) -> bool {
    path.symlink_metadata().is_ok() && !folder.join(KEPT).is_file()
}

/// Moves a folder to its place. Where the place is there already, with what
/// was kept of an earlier installation, the new files go in beside the old
/// ones, and every old one stays as it is.
pub fn move_into(from: &Path, to: &Path) -> std::io::Result<()> {
    let_write(from);
    move_beside(from, to)
}

/// Takes the write protection off all files of a folder. Every file on a CD
/// has it, and Windows keeps it on the copies: a game could not save its
/// settings then, and Deck16 not enter the key. Macs do not keep it.
#[cfg_attr(windows, allow(clippy::permissions_set_readonly_false))]
fn let_write(folder: &Path) {
    #[cfg(windows)]
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        // The kind and the protection come with the list, no file is opened.
        let Ok(there) = entry.metadata() else {
            continue;
        };
        if there.is_dir() {
            let_write(&entry.path());
        } else if there.is_file() && there.permissions().readonly() {
            let mut open = there.permissions();
            open.set_readonly(false);
            let _ = fs::set_permissions(entry.path(), open);
        }
    }
    #[cfg(not(windows))]
    let _ = folder;
}

fn move_beside(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.symlink_metadata().is_err() {
        return crate::patient::rename_unpacked(from, to);
    }
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() && !target.is_symlink() {
            move_beside(&entry.path(), &target)?;
        } else if target.symlink_metadata().is_err() {
            crate::patient::rename_unpacked(entry.path(), target)?;
        }
    }
    let _ = fs::remove_file(to.join(KEPT));
    fs::remove_dir_all(from)
}

pub fn write_error(path: &Path) -> impl Fn(std::io::Error) -> InstallError + '_ {
    move |source| match source.kind() {
        // It was cancelled while it waited, see `patient`.
        std::io::ErrorKind::Interrupted => InstallError::Cancelled,
        _ => InstallError::Write {
            path: path.to_owned(),
            source,
        },
    }
}

/// Fetches a file (size, checksum, address) and reports on it as `step`. All
/// of it counts as 900 of 1000.
pub fn fetch(
    (size, sha256, url): (u64, &str, &str),
    downloads: &Path,
    step: Step,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<PathBuf, InstallError> {
    fetch_from((size, sha256, &[url]), downloads, step, cancel, tell)
}

/// The same from several places, best first: where its makers put it, then
/// mirrors that keep the very same file. The checksum decides, not the place.
pub fn fetch_from(
    (size, sha256, urls): (u64, &str, &[&str]),
    downloads: &Path,
    step: Step,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<PathBuf, InstallError> {
    let wanted = Wanted {
        size,
        sha256,
        urls: urls.to_vec(),
    };
    let mut tell = |stage, done| {
        let (step, part) = match stage {
            Stage::Loading => (step, done),
            Stage::Checking => (Step::Check, size),
        };
        tell(Progress {
            step,
            done,
            total: size,
            overall: (part * 900 / size.max(1)) as u32,
        });
    };
    download(&wanted, downloads, cancel, &crate::web::open, &mut tell)
}

/// Whether this Mac runs programs made for Intel.
pub fn can_translate() -> bool {
    Arch::current() != Arch::Arm64
        || Path::new("/Library/Apple/usr/libexec/oah/libRosettaRuntime").exists()
}

/// Work that only one installation does at a time. Two games that need the
/// same Wine or the same emulator would fetch it into the same file and
/// unpack it into the same folder, each clearing away what the other has
/// just made. So the second waits, and then finds the work done.
pub struct Turn(String);

static TAKEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
static FREE: Condvar = Condvar::new();

impl Turn {
    /// Waits until nobody else is at `what`. Stopping ends the wait too.
    pub fn wait(what: &str, cancel: &Cancel) -> Result<Turn, InstallError> {
        let mut taken = TAKEN.lock().unwrap_or_else(|e| e.into_inner());
        while taken.contains(what) {
            cancel.check()?;
            taken = FREE
                .wait_timeout(taken, Duration::from_millis(200))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        taken.insert(what.to_owned());
        Ok(Turn(what.to_owned()))
    }

    /// Whether somebody is at `what` right now.
    pub fn taken(what: &str) -> bool {
        TAKEN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(what)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        TAKEN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
        FREE.notify_all();
    }
}

/// A directory of ours that is gone in the end, whatever happens.
pub struct Scratch(pub PathBuf);

impl Scratch {
    /// Next to `target`, so that moving from here to there is a rename.
    pub fn beside(target: &Path, name: &str) -> Result<Self, InstallError> {
        let path = target
            .parent()
            .unwrap_or(target)
            .join(format!(".deck16-{name}"));
        // Left over from a run that was killed.
        if path.symlink_metadata().is_ok() {
            crate::tidy::eject_in(&path);
            crate::patient::remove_dir_all(&path).map_err(write_error(&path))?;
        }
        fs::create_dir_all(&path).map_err(write_error(&path))?;
        Ok(Scratch(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = crate::patient::remove_dir_all(&self.0);
    }
}

/// Unpacks the original disc, and the archives on it if it has an installer.
/// The answer is the directory with its content, somewhere in `scratch`.
pub(super) fn unpack_disc(
    disc: &Path,
    package: &DataPackage,
    scratch: &Path,
    cancel: &Cancel,
    reporter: &mut Reporter,
) -> Result<PathBuf, InstallError> {
    let installer = package.installer.is_some();
    reporter.next_placing(if installer { 0.15 } else { 0.3 });
    reporter.at(Step::Unpack, 0, 0);
    let limits = ExtractLimits::default();
    let mut content = scratch.join("disc");
    let unpacked = extract_archive(disc, &content, &limits)?;
    cancel.check()?;
    if package.installer == Some(DiscInstaller::Installshield) {
        let together = scratch.join("cabinets");
        let cabinets = take::gather_cabinets(&content, &unpacked, &together)?;
        content = scratch.join("content");
        let groups = take::groups(package);
        reporter.next_placing(0.55);
        let unpacked = extract_installshield_groups(
            &cabinets,
            &groups,
            &content,
            &limits,
            &mut |done, total| {
                reporter.at(Step::Unpack, done, total);
                cancel.check().is_ok()
            },
        );
        cancel.check()?;
        unpacked?;
    }
    Ok(content)
}

fn files_in(folder: &Path) -> Result<Vec<PathBuf>, InstallError> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).map_err(write_error(folder))? {
        let path = entry.map_err(write_error(folder))?.path();
        if path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// The first bytes of every Unreal package.
const PACKAGE: [u8; 4] = [0xc1, 0x83, 0x2a, 0x9e];

/// Unpacks the compressed maps in these folders.
pub(super) fn unpack_maps(
    folders: &[PathBuf],
    cancel: &Cancel,
    reporter: &mut Reporter,
) -> Result<(), InstallError> {
    let mut packed = Vec::new();
    for folder in folders {
        packed.extend(files_in(folder)?.into_iter().filter(|file| {
            file.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("uz"))
        }));
    }
    let total = packed.len() as u64;
    reporter.at(Step::Maps, 0, total);
    for (i, file) in packed.iter().enumerate() {
        cancel.check()?;
        let plain = file.with_extension("");
        if !plain.exists() {
            let damaged = |why| {
                let name = plain.file_name().unwrap_or_default().to_string_lossy();
                InstallError::BadMap(name.into_owned(), why)
            };
            let bytes = fs::read(file).map_err(write_error(file))?;
            let unpacked = uz::unpack(&bytes).map_err(damaged)?;
            if !unpacked.starts_with(&PACKAGE) {
                return Err(damaged("this is not an Unreal package"));
            }
            fs::write(&plain, unpacked).map_err(write_error(&plain))?;
        }
        fs::remove_file(file).map_err(write_error(file))?;
        reporter.at(Step::Maps, i as u64 + 1, total);
    }
    // One map has the wrong kind of game in its name on the disc, and the
    // game asks for the right one. The maintainers' installers do the same.
    for folder in folders {
        let wrong = folder.join("DM-Cybrosis][.unr");
        let right = folder.join("DOM-Cybrosis][.unr");
        if wrong.is_file() && !right.exists() {
            fs::copy(&wrong, &right).map_err(write_error(&right))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_waits_for_its_turn_and_stopping_ends_the_wait() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;
        let at_once = Arc::new(AtomicU32::new(0));
        let most = Arc::new(AtomicU32::new(0));
        let work: Vec<_> = (0..4)
            .map(|_| {
                let (at_once, most) = (at_once.clone(), most.clone());
                std::thread::spawn(move || {
                    let _turn = Turn::wait("test-wine", &Cancel::default()).unwrap();
                    let now = at_once.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(20));
                    at_once.fetch_sub(1, Ordering::SeqCst);
                })
            })
            .collect();
        // Something else is free all the while.
        drop(Turn::wait("test-emulator", &Cancel::default()).unwrap());
        for thread in work {
            thread.join().unwrap();
        }
        assert_eq!(most.load(Ordering::SeqCst), 1);

        let held = Turn::wait("test-wine", &Cancel::default()).unwrap();
        let cancel = Cancel::default();
        cancel.now();
        let stopped = Turn::wait("test-wine", &cancel);
        assert!(matches!(stopped, Err(InstallError::Cancelled)));
        drop(held);
        assert!(Turn::wait("test-wine", &cancel).is_ok());
    }

    #[test]
    fn scratch_directories_disappear() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("X.app");
        let path = {
            let scratch = Scratch::beside(&target, "x").unwrap();
            fs::write(scratch.0.join("file"), b"").unwrap();
            assert_eq!(scratch.0.parent(), target.parent());
            scratch.0.clone()
        };
        assert!(!path.exists());
        assert!(!target.exists());
    }
}
