// SPDX-License-Identifier: GPL-3.0-only

//! The last steps on Windows: a game is one folder, made of the original
//! disc with the maintainers' patch on top. This follows the maintainers'
//! own installer for Windows. The patch has no signature of its own; its
//! checksum comes from the signed catalog.

use std::fs;
use std::path::Path;

use super::common::{in_the_way, move_into, unpack_disc, unpack_maps, write_error, Scratch};
use super::{take, Cancel, Data, InstallError, Job, Reporter, Step};
use crate::extract::{extract_archive, ExtractLimits};

pub(super) fn put_in_place(
    job: &Job,
    patch: &Path,
    data: Option<&Path>,
    cancel: &Cancel,
    reporter: &mut Reporter,
) -> Result<(), InstallError> {
    let target = &job.place.install_dir;
    // Maps without a program: somebody else's folder, not ours to complete.
    let (Some(disc), Some(Data { package, .. })) = (data, &job.data) else {
        return Err(InstallError::InTheWay(target.clone()));
    };
    let scratch = Scratch::beside(target, &job.game.id)?;

    let content = unpack_disc(disc, package, &scratch.0, cancel, reporter)?;
    let ready = scratch.0.join("ready");
    take::take_folders(package, &content, &ready)?;
    let mut folders = Vec::new();
    for entry in fs::read_dir(&ready).map_err(write_error(&ready))? {
        folders.push(entry.map_err(write_error(&ready))?.path());
    }
    reporter.next_placing(if package.installer.is_some() {
        0.05
    } else {
        0.45
    });
    unpack_maps(&folders, cancel, reporter)?;

    reporter.next_placing(0.2);
    reporter.at(Step::Unpack, 0, 0);
    let program = scratch.0.join("program");
    extract_archive(patch, &program, &ExtractLimits::default())?;
    cancel.check()?;
    lay_over(&program, &ready)?;
    if package.installer.is_none() {
        take::take_missing(&content, &ready)?;
    }

    reporter.next_placing(0.05);
    reporter.at(Step::Finish, 0, 1);
    cancel.check()?;
    // Goes only if it is empty.
    let _ = fs::remove_dir(target);
    if in_the_way(target, target) {
        return Err(InstallError::InTheWay(target.clone()));
    }
    move_into(&ready, target).map_err(write_error(target))?;
    crate::patch_trial::forget(target);
    reporter.at(Step::Finish, 1, 1);
    Ok(())
}

/// Moves everything from `from` into `to`. What is there already under the
/// same name is replaced; both are scratch directories of ours.
fn lay_over(from: &Path, to: &Path) -> Result<(), InstallError> {
    for entry in fs::read_dir(from).map_err(write_error(from))? {
        let entry = entry.map_err(write_error(from))?;
        let source = entry.path();
        let name = entry.file_name();
        // "MAPS" from a disc and "Maps" from a patch are the same folder,
        // also on a disk that tells upper from lower case.
        let target = take::find_entry(to, &name.to_string_lossy()).unwrap_or(to.join(&name));
        if source.is_dir() && target.is_dir() {
            lay_over(&source, &target)?;
        } else {
            if target.is_file() {
                fs::remove_file(&target).map_err(write_error(&target))?;
            }
            crate::patient::rename_unpacked(&source, &target).map_err(write_error(&target))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn the_patch_replaces_what_the_disc_has() {
        let dir = tempfile::tempdir().unwrap();
        let (patch, ready) = (dir.path().join("patch"), dir.path().join("ready"));
        put(&ready.join("Textures/Old.utx"), "disc");
        put(&ready.join("Textures/Font.utx"), "disc");
        put(&patch.join("Textures/FONT.utx"), "patch");
        put(&patch.join("System/Game.exe"), "patch");
        lay_over(&patch, &ready).unwrap();
        let read = |path: &str| fs::read_to_string(ready.join(path)).unwrap();
        assert_eq!(read("Textures/Old.utx"), "disc");
        assert_eq!(read("Textures/Font.utx"), "patch");
        assert_eq!(read("System/Game.exe"), "patch");
        assert_eq!(fs::read_dir(ready.join("Textures")).unwrap().count(), 2);
    }

    #[test]
    fn code_comes_from_the_disc_only_where_the_patch_has_none() {
        let dir = tempfile::tempdir().unwrap();
        let (disc, ready) = (dir.path().join("disc"), dir.path().join("ready"));
        for name in ["Window.u", "CORE.U", "Core.dll"] {
            put(&disc.join("SYSTEM").join(name), "disc");
        }
        put(&disc.join("HELP/Logo.bmp"), "disc");
        put(&ready.join("System/Core.u"), "patch");
        take::take_missing(&disc, &ready).unwrap();
        let mut names: Vec<_> = fs::read_dir(ready.join("System"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["Core.u", "Window.u"]);
        assert_eq!(
            fs::read_to_string(ready.join("System/Core.u")).unwrap(),
            "patch"
        );
        // The program for Windows does not start without this picture.
        assert!(ready.join("Help/Logo.bmp").is_file());
    }
}
