// SPDX-License-Identifier: GPL-3.0-only

//! The large packs of better textures players made.
//!
//! They lie at ModDB, where a program may not fetch them by itself. So the
//! user loads them with the browser, and Deck16 finds them in the folder for
//! downloads: by their size and checksum, whatever they are called there.

use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use md5::{Digest, Md5};
use serde::Serialize;

/// One pack, as its page at ModDB describes it.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Pack {
    #[serde(skip)]
    pub game: &'static str,
    /// The name of its page among the links.
    pub link: &'static str,
    pub size: u64,
    /// Made smaller for less memory.
    pub light: bool,
    #[serde(skip)]
    md5: &'static str,
}

/// Every game has a start of the file name that only its packs have.
const NAMES: [(&str, &str); 2] = [
    ("unreal", "unrealgold-hd-remastered"),
    ("ut99", "ut99-hd-remastered"),
];

const PACKS: [Pack; 4] = [
    Pack {
        game: "unreal",
        link: "hd-unreal",
        size: 4_865_801_000,
        light: false,
        md5: "c1ef860257be7c629466b27382f40f54",
    },
    Pack {
        game: "unreal",
        link: "hd-unreal-light",
        size: 2_054_195_540,
        light: true,
        md5: "1b95f2746ccf582e3a4107485e4102c8",
    },
    Pack {
        game: "ut99",
        link: "hd-ut99",
        size: 7_587_379_561,
        light: false,
        md5: "72167ee5ef895da435face246397912d",
    },
    Pack {
        game: "ut99",
        link: "hd-ut99-light",
        size: 3_221_743_042,
        light: true,
        md5: "1d77b10ae83104805f929489f37a5db6",
    },
];

/// The packs for a game, the finest first.
pub fn packs(game: &str) -> Vec<Pack> {
    PACKS.into_iter().filter(|pack| pack.game == game).collect()
}

/// The game a file is a pack for by its name, in any edition.
pub fn named(file: &str) -> Option<&'static str> {
    let file = file.to_ascii_lowercase();
    let pack = NAMES.iter().find(|(_, start)| file.starts_with(start));
    pack.map(|(game, _)| *game)
}

/// What the folder for downloads says about a pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Search {
    Nothing,
    /// A browser is at work on it.
    Coming,
    /// It has the size of the pack, but not its content.
    Damaged,
    Found(PathBuf),
}

/// Looks for the pack with this link. Files are only read.
pub fn search(link: &str, downloads: &Path) -> Search {
    let Some(pack) = PACKS.iter().find(|pack| pack.link == link) else {
        return Search::Nothing;
    };
    search_for(pack, downloads)
}

fn search_for(pack: &Pack, downloads: &Path) -> Search {
    let start = NAMES.iter().find(|(game, _)| *game == pack.game);
    let start = start.map_or("", |(_, start)| start);
    let mut best = Search::Nothing;
    let Ok(entries) = fs::read_dir(downloads) else {
        return best;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let named = name.starts_with(start);
        // What the browsers call a file that is not complete.
        let partial = [".part", ".crdownload", ".download", ".opdownload"]
            .iter()
            .any(|ending| name.ends_with(ending));
        if partial {
            // Some give it a name of their own until it is there.
            if named && best == Search::Nothing {
                best = Search::Coming;
            }
            continue;
        }
        let Some(size) = entry.metadata().ok().filter(|about| about.is_file()) else {
            continue;
        };
        let size = size.len();
        if size == pack.size {
            match checksum(&path) {
                Ok(sum) if sum == pack.md5 => return Search::Found(path),
                Ok(_) => best = Search::Damaged,
                Err(_) => {}
            }
        } else if named && name.ends_with(".zip") {
            // Another edition of it, unless it is another pack we know.
            let other = PACKS.iter().any(|other| other.size == size);
            let light = name.contains("-le");
            if size == 0 {
                best = Search::Coming;
            } else if !other && light == pack.light && is_whole_zip(&path) {
                return Search::Found(path);
            }
        }
    }
    best
}

fn checksum(file: &Path) -> io::Result<String> {
    let mut file = fs::File::open(file)?;
    let mut sum = Md5::new();
    let mut block = vec![0; 1 << 20];
    loop {
        match file.read(&mut block)? {
            0 => break,
            read => sum.update(&block[..read]),
        }
    }
    Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// A zip has its table at the end, so one that is cut off has none.
fn is_whole_zip(file: &Path) -> bool {
    let end = || -> io::Result<Vec<u8>> {
        let mut file = fs::File::open(file)?;
        let size = file.metadata()?.len();
        file.seek(SeekFrom::Start(size.saturating_sub(1 << 16)))?;
        let mut end = Vec::new();
        file.read_to_end(&mut end)?;
        Ok(end)
    };
    end().is_ok_and(|end| end.windows(4).any(|four| four == b"PK\x05\x06"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_is_found_by_its_content_and_not_before_it_is_there() {
        let folder = tempfile::tempdir().unwrap();
        let pack = Pack {
            size: 5,
            md5: "5d41402abc4b2a76b9719d911017c592",
            ..PACKS[2]
        };
        let put = |name: &str, what: &[u8]| fs::write(folder.path().join(name), what).unwrap();
        let look = || search_for(&pack, folder.path());
        assert_eq!(look(), Search::Nothing);
        put("UT99-HD-Remastered-v4.1.2.zip", b"");
        put("UT99-HD-Remastered-v4.1.2.zip.part", b"he");
        assert_eq!(look(), Search::Coming);
        put("UT99-HD-Remastered-v4.1.2.zip", b"holla");
        fs::remove_file(folder.path().join("UT99-HD-Remastered-v4.1.2.zip.part")).unwrap();
        assert_eq!(look(), Search::Damaged);
        // Whatever it is called.
        put("something(1).zip", b"hello");
        assert_eq!(
            look(),
            Search::Found(folder.path().join("something(1).zip"))
        );
        assert_eq!(search("no-such-pack", folder.path()), Search::Nothing);
    }

    #[test]
    fn a_newer_edition_is_taken_once_it_is_whole() {
        let folder = tempfile::tempdir().unwrap();
        let newer = folder.path().join("UT99-HD-Remastered-v5.zip");
        fs::write(&newer, b"PK\x03\x04 half of it").unwrap();
        assert_eq!(search("hd-ut99", folder.path()), Search::Nothing);
        fs::write(&newer, b"PK\x03\x04 all of it PK\x05\x06 end").unwrap();
        assert_eq!(search("hd-ut99", folder.path()), Search::Found(newer));
        // Not the light one, and not the other game.
        assert_eq!(search("hd-ut99-light", folder.path()), Search::Nothing);
        assert_eq!(search("hd-unreal", folder.path()), Search::Nothing);
    }
}
