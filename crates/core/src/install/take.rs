// SPDX-License-Identifier: GPL-3.0-only

//! Picks what a game needs out of its unpacked original disc: the folders
//! the catalog names, without the files it excludes. Everything else, the
//! old programs above all, stays out.

use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};

use super::InstallError;
use crate::catalog::{DataFolder, DataPackage};
use crate::extract::{ExpectedFile, ExtractReport, VerifiedCabinetSet};

/// For packages that name no folders.
const USUAL_FOLDERS: [&str; 4] = ["Maps", "Music", "Sounds", "Textures"];
/// Left out of packages that name no folders: the patch brings newer ones.
const USUALLY_REPLACED: [&str; 2] = ["Textures/LadderFonts.utx", "Textures/UWindowFonts.utx"];

fn write_error(path: &Path) -> impl Fn(std::io::Error) -> InstallError + '_ {
    move |source| InstallError::Write {
        path: path.to_owned(),
        source,
    }
}

/// Whether a name matches a pattern in which `*` stands for any part of it
/// and `?` for one character. Upper and lower case are the same.
fn name_matches(pattern: &[char], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some(('*', rest)) => (0..=name.len()).any(|skip| name_matches(rest, &name[skip..])),
        Some(('?', rest)) => !name.is_empty() && name_matches(rest, &name[1..]),
        Some((c, rest)) => name.first().is_some_and(|n| {
            n.to_lowercase().eq(c.to_lowercase()) && name_matches(rest, &name[1..])
        }),
    }
}

/// Whether a pattern from the catalog means this path or a folder it is in.
fn excluded(pattern: &str, path: &str) -> bool {
    let chars = |text: &str| text.chars().collect::<Vec<_>>();
    let pattern: Vec<&str> = pattern.split('/').collect();
    let path: Vec<&str> = path.split('/').collect();
    pattern.len() <= path.len()
        && pattern
            .iter()
            .zip(&path)
            .all(|(pattern, name)| name_matches(&chars(pattern), &chars(name)))
}

/// Finds something in a folder whatever its upper and lower case.
pub fn find_entry(folder: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().to_lowercase() == name.to_lowercase())
        .map(|entry| entry.path())
}

/// The same for a whole path of folders.
fn find_folder(root: &Path, path: &str) -> Option<PathBuf> {
    path.split('/').try_fold(root.to_owned(), |folder, name| {
        find_entry(&folder, name).filter(|path| path.is_dir())
    })
}

/// Takes what the patch relies on but does not bring itself: the game code
/// (`System/*.u`), and the folder `Help` with the pictures the program shows
/// while it starts. Unreal Tournament for Windows stops without those.
/// `ready` already has the patch, and nothing of it is replaced.
pub fn take_missing(content: &Path, ready: &Path) -> Result<(), InstallError> {
    for (folder, ending) in [("System", ".u"), ("Help", "")] {
        let Some(from) = find_folder(content, folder) else {
            continue;
        };
        let to = match find_folder(ready, folder) {
            Some(to) => to,
            // A patch without a program is none that code could be added to.
            None if folder == "System" => continue,
            None => ready.join(folder),
        };
        fs::create_dir_all(&to).map_err(write_error(&to))?;
        for entry in fs::read_dir(&from).map_err(write_error(&from))? {
            let entry = entry.map_err(write_error(&from))?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let wanted = entry.path().is_file() && name.to_lowercase().ends_with(ending);
            if wanted && find_entry(&to, &name).is_none() {
                let target = to.join(&*name);
                crate::patient::rename(entry.path(), &target).map_err(write_error(&target))?;
            }
        }
    }
    Ok(())
}

/// Moves the folders of `package` from `content`, the unpacked disc, to
/// `ready`, where they get their final names.
pub fn take_folders(
    package: &DataPackage,
    content: &Path,
    ready: &Path,
) -> Result<(), InstallError> {
    let mut exclude: Vec<&str> = package.exclude.iter().map(String::as_str).collect();
    let folders: Cow<[DataFolder]> = if package.folders.is_empty() {
        exclude.extend(USUALLY_REPLACED);
        USUAL_FOLDERS
            .iter()
            .map(|name| DataFolder {
                from: (*name).to_owned(),
                to: (*name).to_owned(),
            })
            .collect()
    } else {
        Cow::Borrowed(&package.folders)
    };
    for DataFolder { from, to } in folders.iter() {
        let source = find_folder(content, from).ok_or_else(|| {
            InstallError::BadImage(format!("the disc does not have the folder {from}"))
        })?;
        let target = ready.join(to);
        fs::create_dir_all(&target).map_err(write_error(&target))?;
        take(&source, &target, from, &exclude)?;
    }
    Ok(())
}

/// `path` is where `source` lies in the package.
fn take(source: &Path, target: &Path, path: &str, exclude: &[&str]) -> Result<(), InstallError> {
    for entry in fs::read_dir(source).map_err(write_error(source))? {
        let entry = entry.map_err(write_error(source))?;
        let name = entry.file_name();
        let path = format!("{path}/{}", name.to_string_lossy());
        if exclude.iter().any(|pattern| excluded(pattern, &path)) {
            continue;
        }
        let (from, to) = (entry.path(), target.join(&name));
        if from.is_dir() {
            fs::create_dir_all(&to).map_err(write_error(&to))?;
            take(&from, &to, &path, exclude)?;
        } else if to.symlink_metadata().is_err() {
            crate::patient::rename(&from, &to).map_err(write_error(&to))?;
        }
    }
    Ok(())
}

/// The file groups of an installer's archives a package is taken from: the
/// first part of every path in `folders`.
pub fn groups(package: &DataPackage) -> Vec<&str> {
    let mut groups: Vec<&str> = Vec::new();
    for folder in &package.folders {
        let group = folder.from.split('/').next().unwrap_or_default();
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    groups
}

/// Brings the cabinets of an InstallShield disc, which lie in one folder per
/// disc, together in `together`.
///
/// The checksum of the whole disc has been checked before it was unpacked,
/// so the files are the expected ones; `unpacked` has their checksums.
pub fn gather_cabinets(
    disc: &Path,
    unpacked: &ExtractReport,
    together: &Path,
) -> Result<VerifiedCabinetSet, InstallError> {
    fs::create_dir_all(together).map_err(write_error(together))?;
    let mut expected = Vec::new();
    for file in &unpacked.files {
        let name = file
            .path
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_lowercase();
        // "data1.cab", "data1.hdr", "data2.cab"; not "layout.bin" or the
        // cabinets of other installers on the disc.
        let part = name.strip_prefix("data").and_then(|rest| {
            rest.strip_suffix(".cab")
                .or_else(|| rest.strip_suffix(".hdr"))
        });
        if !part.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
            continue;
        }
        let target = together.join(&name);
        if target.symlink_metadata().is_ok() {
            let message = format!("{name} is on the disc twice");
            return Err(InstallError::BadImage(message));
        }
        crate::patient::rename(disc.join(&file.path), &target).map_err(write_error(&target))?;
        expected.push(ExpectedFile {
            name,
            sha256: file.sha256.clone(),
        });
    }
    if expected.is_empty() {
        let message = "the disc does not have the expected archives";
        return Err(InstallError::BadImage(message.to_owned()));
    }
    Ok(VerifiedCabinetSet::verify(together, &expected)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn package(folders: serde_json::Value, exclude: serde_json::Value) -> DataPackage {
        serde_json::from_value(json!({
            "id": "x", "name": "X", "role": "base",
            "file": { "name": "x.iso", "size": 1, "sha256": "", "format": "iso" },
            "sources": [], "folders": folders, "exclude": exclude,
        }))
        .unwrap()
    }

    fn put(root: &Path, path: &str, text: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn all(root: &Path) -> Vec<String> {
        fn walk(root: &Path, folder: &Path, found: &mut Vec<String>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, found);
                } else {
                    let path = path.strip_prefix(root).unwrap();
                    found.push(path.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        let mut found = Vec::new();
        walk(root, root, &mut found);
        found.sort();
        found
    }

    #[test]
    fn patterns_mean_what_the_catalog_says() {
        assert!(excluded("System/*.ini", "SYSTEM/Unreal.INI"));
        assert!(!excluded("System/*.ini", "System/Unreal.int"));
        assert!(!excluded("System/*.ini", "System/deep/Unreal.ini"));
        assert!(excluded("DirectX7", "DirectX7/a/b.dll"));
        assert!(!excluded("DirectX7", "DirectX70/a"));
        assert!(excluded("Maps/D?-*.unr", "Maps/DM-Fractal.unr"));
        assert!(!excluded("Maps/Entry.unr", "Maps"));
    }

    #[test]
    fn only_the_named_folders_are_taken_under_their_new_names() {
        let dir = tempfile::tempdir().unwrap();
        let (disc, ready) = (dir.path().join("disc"), dir.path().join("ready"));
        for (path, text) in [
            ("MAPS/a.unr", "a"),
            ("MAPS/old.unr", "old"),
            ("All/Sounds/x.uax", "first"),
            ("More/x.uax", "second"),
            ("More/deep/y.uax", "y"),
            ("SYSTEM/Unreal.exe", "program"),
        ] {
            put(&disc, path, text);
        }
        let package = package(
            json!([
                { "from": "Maps", "to": "Maps" },
                { "from": "all/sounds", "to": "Sounds" },
                { "from": "More", "to": "Sounds" },
            ]),
            json!(["Maps/OLD.unr"]),
        );
        take_folders(&package, &disc, &ready).unwrap();
        assert_eq!(
            all(&ready),
            ["Maps/a.unr", "Sounds/deep/y.uax", "Sounds/x.uax"]
        );
        assert_eq!(
            fs::read_to_string(ready.join("Sounds/x.uax")).unwrap(),
            "first"
        );
    }

    #[test]
    fn without_named_folders_the_usual_ones_are_taken() {
        let dir = tempfile::tempdir().unwrap();
        let (disc, ready) = (dir.path().join("disc"), dir.path().join("ready"));
        for path in [
            "Maps/a",
            "Music/a",
            "Sounds/a",
            "System/a",
            "Textures/UWindowFonts.utx",
        ] {
            put(&disc, path, "");
        }
        let package = package(json!([]), json!([]));
        take_folders(&package, &disc, &ready).unwrap();
        assert_eq!(all(&ready), ["Maps/a", "Music/a", "Sounds/a"]);

        fs::remove_dir_all(disc.join("Maps")).unwrap();
        let error = take_folders(&package, &disc, &dir.path().join("third")).unwrap_err();
        assert_eq!(error.code(), "disk-image-unusable");
    }

    #[test]
    fn cabinets_from_several_folders_come_together_and_unpack() {
        let dir = tempfile::tempdir().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/iscab");
        let disc = dir.path().join("disc");
        let mut files = Vec::new();
        for (folder, name) in [("Disk1", "data1.hdr"), ("Disk2", "data1.cab")] {
            let bytes = fs::read(source.join(name)).unwrap();
            fs::create_dir_all(disc.join(folder)).unwrap();
            fs::write(disc.join(folder).join(name), &bytes).unwrap();
            use sha2::Digest;
            files.push(crate::extract::ExtractedFile {
                path: format!("{folder}/{name}"),
                size: bytes.len() as u64,
                sha256: crate::extract::hex(&sha2::Sha256::digest(&bytes)),
            });
        }
        let report = ExtractReport {
            format: String::new(),
            files,
            skipped: Vec::new(),
        };
        let set = gather_cabinets(&disc, &report, &dir.path().join("together")).unwrap();
        let limits = crate::extract::ExtractLimits::default();
        let content = dir.path().join("content");
        let unpacked = crate::extract::extract_installshield_cab(&set, &content, &limits).unwrap();
        assert!(!unpacked.files.is_empty());

        let nothing = ExtractReport {
            files: Vec::new(),
            ..report
        };
        let error = gather_cabinets(&disc, &nothing, &dir.path().join("none")).unwrap_err();
        assert_eq!(error.code(), "disk-image-unusable");
    }
}
