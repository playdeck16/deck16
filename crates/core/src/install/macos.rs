// SPDX-License-Identifier: GPL-3.0-only

//! The last steps on macOS: the program comes on a disk image and must
//! carry the maintainers' signature; maps, music, sounds and textures go
//! where the game looks for them in the user's library. This follows the
//! maintainers' own instructions for macOS.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::{uz, Cancel, InstallError, Job, Reporter, Step};
use crate::catalog::CodeSignature;
use crate::extract::{extract_archive, ExtractLimits};

/// What the game needs from the disc. Everything else, the old programs
/// above all, must not get into the user's library.
const FROM_THE_DISC: [&str; 4] = ["Maps", "Music", "Sounds", "Textures"];
/// The program brings newer ones.
const REPLACED_BY_THE_PATCH: [&str; 2] = ["ladderfonts.utx", "uwindowfonts.utx"];

fn write_error(path: &Path) -> impl Fn(std::io::Error) -> InstallError + '_ {
    move |source| InstallError::Write {
        path: path.to_owned(),
        source,
    }
}

/// A directory of ours that is gone in the end, whatever happens.
struct Scratch(PathBuf);

impl Scratch {
    /// Next to `target`, so that moving from here to there is a rename.
    fn beside(target: &Path, name: &str) -> Result<Self, InstallError> {
        let path = target
            .parent()
            .unwrap_or(target)
            .join(format!(".deck16-{name}"));
        // Left over from a run that was killed.
        if path.symlink_metadata().is_ok() {
            fs::remove_dir_all(&path).map_err(write_error(&path))?;
        }
        fs::create_dir_all(&path).map_err(write_error(&path))?;
        Ok(Scratch(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs one of the system's own tools.
fn run<S: AsRef<OsStr>>(tool: &str, arguments: &[S]) -> Result<Output, String> {
    let output = Command::new(tool)
        .args(arguments)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("{tool}: {error}"))?;
    if output.status.success() {
        Ok(output)
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

/// An attached disk image.
struct Image {
    at: PathBuf,
}

impl Image {
    fn attach(file: &Path, at: &Path) -> Result<Self, InstallError> {
        fs::create_dir_all(at).map_err(write_error(at))?;
        let arguments = [
            OsStr::new("attach"),
            OsStr::new("-readonly"),
            OsStr::new("-nobrowse"),
            OsStr::new("-noautoopen"),
            OsStr::new("-mountpoint"),
            at.as_os_str(),
            file.as_os_str(),
        ];
        run("/usr/bin/hdiutil", &arguments).map_err(InstallError::BadImage)?;
        Ok(Image { at: at.to_owned() })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        let at = self.at.as_os_str();
        if run("/usr/bin/hdiutil", &[OsStr::new("detach"), at]).is_err() {
            let force = [OsStr::new("detach"), OsStr::new("-force"), at];
            let _ = run("/usr/bin/hdiutil", &force);
        }
    }
}

/// Checks that the program is complete, unchanged and signed by the
/// expected team with a certificate from Apple.
fn check_signature(app: &Path, expected: &CodeSignature) -> Result<(), InstallError> {
    let plain = |text: &str| {
        text.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    };
    let CodeSignature { team_id, bundle_id } = expected;
    if !plain(team_id) || !plain(bundle_id) {
        return Err(InstallError::WrongSignature(
            "unusable catalog entry".into(),
        ));
    }
    let requirement = format!(
        "-R=anchor apple generic and identifier \"{bundle_id}\" \
         and certificate leaf[subject.OU] = \"{team_id}\""
    );
    let arguments = [
        OsStr::new("--verify"),
        OsStr::new("--deep"),
        OsStr::new("--strict"),
        OsStr::new(&requirement),
        app.as_os_str(),
    ];
    run("/usr/bin/codesign", &arguments)
        .map(drop)
        .map_err(InstallError::WrongSignature)
}

pub(super) fn put_in_place(
    job: &Job,
    patch: &Path,
    data: Option<&Path>,
    cancel: &Cancel,
    reporter: &mut Reporter,
) -> Result<(), InstallError> {
    let place = &job.place;
    let id = &job.game.id;

    // ---------------------------------------------------------- the program
    reporter.next(0.04);
    reporter.at(Step::Unpack, 0, 0);
    // "X.app" out of "X.app/Contents/MacOS/X".
    let bundle = place
        .executable
        .strip_prefix(&place.install_dir)
        .ok()
        .and_then(|path| path.components().next())
        .ok_or(InstallError::NoPlace)?;
    let target = place.install_dir.join(bundle);
    let programs = Scratch::beside(&target, &format!("{id}-program"))?;
    let app = programs.0.join(bundle);
    {
        let name = format!("{id}-image");
        // Still attached from a run that was killed? Then it must go first.
        let old = patch.with_file_name(format!(".deck16-{name}"));
        if old.exists() {
            let _ = run("/usr/bin/hdiutil", &[OsStr::new("detach"), old.as_os_str()]);
        }
        let mount = Scratch::beside(patch, &name)?;
        let image = Image::attach(patch, &mount.0)?;
        let source = image.at.join(bundle);
        if !source.is_dir() {
            let message = format!("there is no {} on it", Path::new(&bundle).display());
            return Err(InstallError::BadImage(message));
        }
        run("/usr/bin/ditto", &[source.as_os_str(), app.as_os_str()]).map_err(|message| {
            InstallError::Write {
                path: app.clone(),
                source: std::io::Error::other(message),
            }
        })?;
        drop(image);
    }
    check_signature(&app, job.signature)?;
    cancel.check()?;

    // ------------------------------------------------------------- the data
    let mut folders: Vec<(PathBuf, PathBuf)> = Vec::new();
    let library;
    if let Some(data) = data {
        reporter.next(0.06);
        reporter.at(Step::Unpack, 0, 0);
        library = Scratch::beside(&place.data_dir, &format!("{id}-data"))?;
        extract_archive(data, &library.0, &ExtractLimits::default())?;
        cancel.check()?;
        for entry in fs::read_dir(&library.0).map_err(write_error(&library.0))? {
            let entry = entry.map_err(write_error(&library.0))?;
            let name = entry.file_name();
            let known = FROM_THE_DISC
                .iter()
                .find(|known| name.eq_ignore_ascii_case(known));
            if let Some(known) = known {
                folders.push((entry.path(), place.data_dir.join(known)));
            }
        }
        if folders.len() != FROM_THE_DISC.len() {
            let message = "the disc does not have the expected folders";
            return Err(InstallError::BadImage(message.to_owned()));
        }
        for (folder, _) in &folders {
            tidy(folder)?;
        }
        reporter.next(0.09);
        unpack_maps(&folders, cancel, reporter)?;
    }

    // ------------------------------------------------------------- the move
    reporter.next(0.01);
    reporter.at(Step::Finish, 0, 1);
    cancel.check()?;
    for path in folders.iter().map(|(_, to)| to).chain([&target]) {
        if path.symlink_metadata().is_ok() {
            return Err(InstallError::InTheWay(path.clone()));
        }
    }
    fs::create_dir_all(&place.data_dir).map_err(write_error(&place.data_dir))?;
    // The program last: it is what makes the game count as installed.
    folders.push((app, target));
    let mut moved: Vec<&(PathBuf, PathBuf)> = Vec::new();
    for pair in &folders {
        let (from, to) = pair;
        if let Err(source) = fs::rename(from, to) {
            for (from, to) in moved {
                let _ = fs::rename(to, from);
            }
            return Err(InstallError::Write {
                path: to.clone(),
                source,
            });
        }
        moved.push(pair);
    }
    reporter.at(Step::Finish, 1, 1);
    Ok(())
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

/// Takes out what the patch brings itself.
fn tidy(folder: &Path) -> Result<(), InstallError> {
    for file in files_in(folder)? {
        let replaced = file.file_name().is_some_and(|name| {
            REPLACED_BY_THE_PATCH
                .iter()
                .any(|old| name.eq_ignore_ascii_case(old))
        });
        if replaced {
            fs::remove_file(&file).map_err(write_error(&file))?;
        }
    }
    Ok(())
}

/// The first bytes of every Unreal package.
const PACKAGE: [u8; 4] = [0xc1, 0x83, 0x2a, 0x9e];

fn unpack_maps(
    folders: &[(PathBuf, PathBuf)],
    cancel: &Cancel,
    reporter: &mut Reporter,
) -> Result<(), InstallError> {
    let mut packed = Vec::new();
    for (folder, _) in folders {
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
    for (folder, _) in folders {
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
    fn an_unsigned_program_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Fake.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join("Contents/MacOS/Fake"), b"#!/bin/sh\n").unwrap();
        let expected = CodeSignature {
            team_id: "PXDZ44MGX8".into(),
            bundle_id: "com.oldunreal.unrealtournament".into(),
        };
        let error = check_signature(&app, &expected).unwrap_err();
        assert_eq!(error.code(), "wrong-program-signature");
        // Signed by Apple, but not by the expected team.
        let error = check_signature(Path::new("/System/Applications/Calculator.app"), &expected);
        assert_eq!(error.unwrap_err().code(), "wrong-program-signature");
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

    #[test]
    fn a_file_that_is_no_disk_image_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.dmg");
        fs::write(&file, b"nothing").unwrap();
        let error = Image::attach(&file, &dir.path().join("at")).err().unwrap();
        assert_eq!(error.code(), "disk-image-unusable");
    }
}
