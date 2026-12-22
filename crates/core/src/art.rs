// SPDX-License-Identifier: GPL-3.0-only

//! Artwork for the interface: box scans, logos, backgrounds.
//!
//! The pictures belong to others, and none of them is part of the code.
//! They are ordinary files in a folder next to the app's data or inside the
//! app, which brings the boxes and The Vault along. A front end asks which
//! pictures exist and gets their bytes by name; it must look complete
//! without any of them.
//!
//! Names are relative paths such as `box/ut99-orig-f.jpg`. Only plain names
//! with a known picture extension are accepted, and nothing outside the art
//! folder is ever read, not even through a symbolic link.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Directory of the artwork inside the Deck16 data directory.
pub const ART_DIR_NAME: &str = "art";
/// Larger files are ignored: a picture for the interface is never this big.
pub const MAX_ART_BYTES: u64 = 8 * 1024 * 1024;
/// How many folders deep a name may go (`box/ut99-orig-f.jpg` has two parts).
const MAX_PARTS: usize = 3;
/// Upper bound for the list, so that a stray folder cannot stall the start.
const MAX_FILES: usize = 2000;

/// A picture with its media type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Art {
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
}

/// The folders artwork is looked for in. The first folder that has a
/// picture wins.
#[derive(Debug, Clone)]
pub struct ArtLibrary {
    folders: Vec<PathBuf>,
}

impl ArtLibrary {
    pub fn new(folders: impl IntoIterator<Item = PathBuf>) -> Self {
        ArtLibrary {
            folders: folders.into_iter().collect(),
        }
    }

    /// The names of all pictures, sorted. Missing folders count as empty.
    pub fn names(&self) -> Vec<String> {
        let mut found = BTreeSet::new();
        for folder in &self.folders {
            collect(folder, "", 1, &mut found);
        }
        found.into_iter().collect()
    }

    /// The picture with this name, or `None` if there is none, the name is
    /// not acceptable or the file is too large.
    pub fn read(&self, name: &str) -> Option<Art> {
        let media_type = media_type(name)?;
        self.folders.iter().find_map(|folder| {
            let root = folder.canonicalize().ok()?;
            // Resolves symbolic links; what they lead to must still be inside.
            let file = root.join(name).canonicalize().ok()?;
            if !file.starts_with(&root) {
                return None;
            }
            let mut bytes = Vec::new();
            fs::File::open(&file)
                .ok()
                .filter(|f| f.metadata().is_ok_and(|m| m.is_file()))?
                .take(MAX_ART_BYTES + 1)
                .read_to_end(&mut bytes)
                .ok()?;
            (bytes.len() as u64 <= MAX_ART_BYTES).then_some(Art { bytes, media_type })
        })
    }
}

fn collect(folder: &Path, prefix: &str, depth: usize, found: &mut BTreeSet<String>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if found.len() >= MAX_FILES {
            return;
        }
        let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
            continue;
        };
        let relative = format!("{prefix}{name}");
        if kind.is_dir() && depth < MAX_PARTS && is_plain_part(&name) {
            collect(&entry.path(), &format!("{relative}/"), depth + 1, found);
        } else if kind.is_file()
            && media_type(&relative).is_some()
            && entry.metadata().is_ok_and(|m| m.len() <= MAX_ART_BYTES)
        {
            found.insert(relative);
        }
    }
}

/// The media type for an acceptable name, `None` for every other name.
fn media_type(name: &str) -> Option<&'static str> {
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() > MAX_PARTS || !parts.iter().all(|part| is_plain_part(part)) {
        return None;
    }
    match name.rsplit_once('.')?.1 {
        "jpg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// Letters, digits, `-` and `_`, with dots only inside. This leaves out
/// `..`, hidden files, backslashes, drive letters and percent signs.
fn is_plain_part(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 64
        && !part.starts_with('.')
        && !part.ends_with('.')
        && !part.contains("..")
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> (tempfile::TempDir, ArtLibrary) {
        let dir = tempfile::tempdir().unwrap();
        let art = dir.path().join("art");
        fs::create_dir_all(art.join("box")).unwrap();
        fs::write(art.join("box/a-f.jpg"), b"jpeg").unwrap();
        fs::write(art.join("mist.webp"), b"webp").unwrap();
        fs::write(art.join("notes.txt"), b"text").unwrap();
        fs::write(art.join(".hidden.jpg"), b"x").unwrap();
        fs::write(dir.path().join("outside.jpg"), b"secret").unwrap();
        let library = ArtLibrary::new([art]);
        (dir, library)
    }

    #[test]
    fn lists_pictures_only() {
        let (_dir, library) = library();
        assert_eq!(library.names(), ["box/a-f.jpg", "mist.webp"]);
        for name in library.names() {
            assert!(library.read(&name).is_some(), "{name}");
        }
    }

    #[test]
    fn a_picture_comes_with_its_media_type() {
        let (_dir, library) = library();
        let art = library.read("box/a-f.jpg").unwrap();
        assert_eq!(art.bytes, b"jpeg");
        assert_eq!(art.media_type, "image/jpeg");
    }

    #[test]
    fn nothing_outside_the_folder_is_read() {
        let (_dir, library) = library();
        for name in [
            "../outside.jpg",
            "box/../../outside.jpg",
            "/etc/hosts",
            "box\\a-f.jpg",
            "C:/a.jpg",
            "%2e%2e/outside.jpg",
            "notes.txt",
            ".hidden.jpg",
            "box//a-f.jpg",
            "box",
            "",
            "a/b/c/d.jpg",
        ] {
            assert_eq!(library.read(name), None, "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_out_of_the_folder_is_not_followed() {
        let (dir, library) = library();
        std::os::unix::fs::symlink(
            dir.path().join("outside.jpg"),
            dir.path().join("art/link.jpg"),
        )
        .unwrap();
        assert_eq!(library.read("link.jpg"), None);
        assert!(!library.names().contains(&"link.jpg".to_owned()));
    }

    #[test]
    fn the_first_folder_wins_and_missing_folders_are_empty() {
        let (dir, _) = library();
        let first = dir.path().join("first");
        fs::create_dir_all(&first).unwrap();
        fs::write(first.join("mist.webp"), b"mine").unwrap();
        let library = ArtLibrary::new([dir.path().join("missing"), first, dir.path().join("art")]);
        assert_eq!(library.read("mist.webp").unwrap().bytes, b"mine");
        assert_eq!(library.names(), ["box/a-f.jpg", "mist.webp"]);
    }

    #[test]
    fn a_file_that_is_too_large_is_left_out() {
        let (dir, library) = library();
        let file = fs::File::create(dir.path().join("art/huge.png")).unwrap();
        file.set_len(MAX_ART_BYTES + 1).unwrap();
        assert_eq!(library.read("huge.png"), None);
        assert!(!library.names().contains(&"huge.png".to_owned()));
    }
}
