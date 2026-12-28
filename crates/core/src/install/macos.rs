// SPDX-License-Identifier: GPL-3.0-only

//! The last steps on macOS: the program comes on a disk image and must
//! carry the maintainers' signature; maps, music, sounds and textures go
//! where the game looks for them in the user's library. This follows the
//! maintainers' own instructions for macOS.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::common::{in_the_way, move_into, unpack_disc, unpack_maps, write_error, Scratch};
use super::{take, Cancel, Data, InstallError, Job, Reporter, Step};
use crate::catalog::CodeSignature;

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
    /// Somebody else attached it, and looks into it perhaps.
    found: bool,
}

/// Where an image is attached already. A second time the system refuses.
fn attached(file: &Path) -> Option<PathBuf> {
    let told = run("/usr/bin/hdiutil", &["info", "-plist"]).ok()?;
    mount_of(&String::from_utf8_lossy(&told.stdout), file).filter(|at| at.is_dir())
}

/// The mount point of `file` out of what the system says of all images.
fn mount_of(told: &str, file: &Path) -> Option<PathBuf> {
    let value = |text: &str, key: &str| {
        let (_, after) = text.split_once(&format!("<key>{key}</key>"))?;
        let (_, after) = after.split_once("<string>")?;
        let (value, _) = after.split_once("</string>")?;
        let value = value.replace("&lt;", "<").replace("&gt;", ">");
        Some(PathBuf::from(value.replace("&amp;", "&")))
    };
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let (file, key) = (real(file), "<key>image-path</key>");
    // What is said of an image goes on until the path of the next.
    told.match_indices(key)
        .map(|(at, _)| {
            let of_this = &told[at..];
            let end = of_this[key.len()..].find(key);
            end.map_or(of_this, |end| &of_this[..key.len() + end])
        })
        .filter(|image| value(image, "image-path").is_some_and(|path| real(&path) == file))
        .find_map(|image| value(image, "mount-point"))
}

impl Image {
    fn attach(file: &Path, at: &Path) -> Result<Self, InstallError> {
        if let Some(at) = attached(file) {
            return Ok(Image { at, found: true });
        }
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
        Ok(Image {
            at: at.to_owned(),
            found: false,
        })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        if self.found {
            return;
        }
        let at = self.at.as_os_str();
        if run("/usr/bin/hdiutil", &[OsStr::new("detach"), at]).is_err() {
            let force = [OsStr::new("detach"), OsStr::new("-force"), at];
            let _ = run("/usr/bin/hdiutil", &force);
        }
    }
}

/// Looks at what is on a disk image, which is attached at `at` meanwhile.
pub(crate) fn within<T>(
    file: &Path,
    at: &Path,
    look: impl FnOnce(&Path) -> T,
) -> Result<T, InstallError> {
    let image = Image::attach(file, at)?;
    Ok(look(&image.at))
}

/// Copies an application that nobody has told Deck16 the sum of. It has to be
/// whole and carry the seal of `team`.
pub(crate) fn copy_sealed(
    from: &Path,
    to: &Path,
    team: &str,
    bundle_id: &str,
) -> Result<(), InstallError> {
    let above = to.parent().unwrap_or(to);
    fs::create_dir_all(above).map_err(write_error(above))?;
    run("/usr/bin/ditto", &[from.as_os_str(), to.as_os_str()]).map_err(|message| {
        InstallError::Write {
            path: to.to_owned(),
            source: std::io::Error::other(message),
        }
    })?;
    let sealed = CodeSignature {
        team_id: team.to_owned(),
        bundle_id: bundle_id.to_owned(),
    };
    check_signature(to, &sealed)
}

/// Copies a program out of a disk image that is known to be the right one,
/// with everything the system keeps about its files.
pub(crate) fn copy_from_image(file: &Path, bundle: &str, into: &Path) -> Result<(), InstallError> {
    let mount = Scratch::beside(file, "image")?;
    let image = Image::attach(file, &mount.0)?;
    let source = image.at.join(bundle);
    if !source.is_dir() {
        return Err(InstallError::BadImage(format!(
            "there is no {bundle} on it"
        )));
    }
    fs::create_dir_all(into).map_err(write_error(into))?;
    let target = into.join(bundle);
    run("/usr/bin/ditto", &[source.as_os_str(), target.as_os_str()]).map_err(|message| {
        InstallError::Write {
            path: target.clone(),
            source: std::io::Error::other(message),
        }
    })?;
    Ok(())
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
    reporter.next_placing(0.2);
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
        let mount = Scratch::beside(patch, &format!("{id}-image"))?;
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
    let signature = job.signature.ok_or_else(|| {
        InstallError::WrongSignature("the catalog does not say who signs it".into())
    })?;
    check_signature(&app, signature)?;
    cancel.check()?;

    // ------------------------------------------------------------- the data
    let mut folders: Vec<(PathBuf, PathBuf)> = Vec::new();
    let library;
    if let (Some(disc), Some(Data { package, .. })) = (data, &job.data) {
        library = Scratch::beside(&place.data_dir, &format!("{id}-data"))?;
        let content = unpack_disc(disc, package, &library.0, cancel, reporter)?;
        let ready = library.0.join("ready");
        take::take_folders(package, &content, &ready)?;
        for entry in fs::read_dir(&ready).map_err(write_error(&ready))? {
            let entry = entry.map_err(write_error(&ready))?;
            folders.push((entry.path(), place.data_dir.join(entry.file_name())));
        }
        reporter.next_placing(if package.installer.is_some() {
            0.05
        } else {
            0.45
        });
        let unpacked: Vec<PathBuf> = folders.iter().map(|(from, _)| from.clone()).collect();
        unpack_maps(&unpacked, cancel, reporter)?;
    }

    // ------------------------------------------------------------- the move
    reporter.next_placing(0.05);
    reporter.at(Step::Finish, 0, 1);
    cancel.check()?;
    for path in folders.iter().map(|(_, to)| to).chain([&target]) {
        let kept = if *path == target {
            path
        } else {
            &place.data_dir
        };
        if in_the_way(path, kept) {
            return Err(InstallError::InTheWay(path.clone()));
        }
    }
    fs::create_dir_all(&place.data_dir).map_err(write_error(&place.data_dir))?;
    // The program last: it is what makes the game count as installed.
    folders.push((app, target));
    let mut moved: Vec<&(PathBuf, PathBuf)> = Vec::new();
    for pair in &folders {
        let (from, to) = pair;
        // Beside what an earlier removal kept there is no way back.
        let fresh = to.symlink_metadata().is_err();
        if let Err(source) = move_into(from, to) {
            for (from, to) in moved {
                let _ = fs::rename(to, from);
            }
            return Err(InstallError::Write {
                path: to.clone(),
                source,
            });
        }
        if fresh {
            moved.push(pair);
        }
    }
    // Another patch that lay beside a game of before belongs to nothing.
    crate::patch_trial::forget_at(place);
    // What was kept is part of a whole game again.
    let _ = fs::remove_file(place.data_dir.join(super::common::KEPT));
    reporter.at(Step::Finish, 1, 1);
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
    fn an_image_that_is_attached_already_is_found() {
        let one = |path: &str, at: &str| {
            format!(
                "<dict><key>image-path</key>\n<string>{path}</string><key>system-entities</key>\
                 <array><dict><key>dev-entry</key><string>/dev/disk4</string></dict>{at}</array></dict>"
            )
        };
        let at = "<dict><key>mount-point</key><string>/Volumes/UT &amp; more</string></dict>";
        let told = one("/none/a.dmg", "") + &one("/none/b &amp; c.dmg", at);
        let found = |file: &str| mount_of(&told, Path::new(file));
        assert_eq!(found("/none/a.dmg"), None);
        assert_eq!(found("/none/b & c.dmg"), Some("/Volumes/UT & more".into()));
        assert_eq!(found("/none/c.dmg"), None);
    }

    /// With a real image: open in the Finder, and left by a killed run.
    #[test]
    #[ignore = "attaches disk images"]
    fn an_image_in_the_way_is_used_or_taken_out() {
        let dir = tempfile::tempdir().unwrap();
        let (from, file) = (dir.path().join("from"), dir.path().join("a & b.dmg"));
        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("inside"), b"x").unwrap();
        let words = ["create", "-srcfolder"].map(OsStr::new);
        run(
            "/usr/bin/hdiutil",
            &[words[0], words[1], from.as_os_str(), file.as_os_str()],
        )
        .unwrap();
        let there = |at: &Path| at.join("inside").is_file();

        // Attached by somebody else: used, and left as it is.
        let other = Image::attach(&file, &dir.path().join("finder")).unwrap();
        assert!(within(&file, &dir.path().join("ours"), there).unwrap());
        assert!(there(&other.at));
        drop(other);
        assert!(attached(&file).is_none());

        // Attached in a folder of ours when Deck16 was killed.
        let scratch = Scratch::beside(&file, "left").unwrap();
        std::mem::forget(Image::attach(&file, &scratch.0.join("image")).unwrap());
        std::mem::forget(scratch);
        let again = Scratch::beside(&file, "left").unwrap();
        assert!(within(&file, &again.0.join("image"), there).unwrap());
        drop(again);
        assert!(attached(&file).is_none());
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
