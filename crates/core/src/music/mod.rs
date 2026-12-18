// SPDX-License-Identifier: GPL-3.0-only

//! The music of the games, played from the user's own installation. Deck16
//! brings none of it along: it knows the titles, who made them and a word
//! about them, and finds the files where the game keeps them.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::play::Place;

/// The tracks of each game, their names and makers, and a word about them.
static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("catalog.json")).expect("the music catalog is valid")
});

#[derive(Deserialize)]
struct Catalog {
    official_releases: Vec<Album>,
    games: std::collections::BTreeMap<String, GameMusic>,
}

#[derive(Deserialize)]
struct GameMusic {
    /// The ending of the files: `umx`, `ogg`. Others cannot be played yet.
    format: String,
    intro: String,
    tracks: Vec<Known>,
}

#[derive(Deserialize)]
struct Known {
    /// The name of the file without its ending, as the game has it.
    file: Option<String>,
    title: String,
    composer: Option<String>,
    #[serde(default)]
    verify: bool,
}

/// A record made of the music, to be had elsewhere.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Album {
    pub title: String,
    pub by: String,
    /// The name of its page in the app's list of links.
    pub link: String,
}

/// One piece of music.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub composer: Option<String>,
    /// Who made it is not certain.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub uncertain: bool,
    /// Its number among those that can be played, for [`file`]. None if the
    /// game is not here or the file is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<usize>,
    /// How it is played: `module` (a tracker module) or `stream`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<&'static str>,
}

/// What there is of a game's music.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Soundtrack {
    pub game: String,
    pub intro: String,
    /// The game is here, so its music can be played.
    pub installed: bool,
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
}

/// The games Deck16 knows the music of.
pub fn games() -> Vec<String> {
    CATALOG.games.keys().cloned().collect()
}

/// The music of a game, with what of it is on this machine. `place` is the
/// installed game, if it is.
pub fn soundtrack(game: &str, place: Option<&Place>) -> Option<Soundtrack> {
    let music = CATALOG.games.get(game)?;
    let files = place
        .map(|place| found(place, &music.format))
        .unwrap_or_default();
    let mut taken = BTreeSet::new();
    let mut tracks: Vec<Track> = music
        .tracks
        .iter()
        .map(|known| {
            let file = known.file.as_deref().and_then(|name| {
                let at = files.iter().position(|file| same(stem(file), name))?;
                taken.insert(at);
                Some(at)
            });
            Track {
                title: known.title.clone(),
                composer: known.composer.clone(),
                uncertain: known.verify,
                number: file,
                kind: file.map(|_| kind(&music.format)),
            }
        })
        .collect();
    // What the game has beyond the list goes under its own name.
    tracks.extend(
        (0..files.len())
            .filter(|at| !taken.contains(at))
            .map(|at| Track {
                title: stem(&files[at]).to_owned(),
                composer: None,
                uncertain: false,
                number: Some(at),
                kind: Some(kind(&music.format)),
            }),
    );
    // Not playable at all comes last, in the order of the list.
    tracks.sort_by_key(|track| track.number.is_none());
    Some(Soundtrack {
        game: game.to_owned(),
        intro: music.intro.clone(),
        installed: place.is_some(),
        tracks,
        albums: if matches!(game, "ut99") {
            CATALOG.official_releases.clone()
        } else {
            Vec::new()
        },
    })
}

/// The file of track `number` of a game, from [`soundtrack`].
pub fn file(game: &str, place: &Place, number: usize) -> Option<PathBuf> {
    let music = CATALOG.games.get(game)?;
    found(place, &music.format).into_iter().nth(number)
}

fn kind(format: &str) -> &'static str {
    if format == "umx" {
        "module"
    } else {
        "stream"
    }
}

/// The music files of an installed game, in one order that stays: by name.
/// Only those of the right kind, from the folders the game keeps them in.
fn found(place: &Place, format: &str) -> Vec<PathBuf> {
    if !matches!(format, "umx" | "ogg") {
        return Vec::new();
    }
    let program = place.executable.parent();
    let mut folders = vec![place.data_dir.clone(), place.install_dir.clone()];
    folders.extend(program.map(Path::to_path_buf));
    folders.extend(program.and_then(Path::parent).map(Path::to_path_buf));
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    for folder in folders {
        let Some(music) = child(&folder, "Music") else {
            continue;
        };
        let Ok(entries) = fs::read_dir(&music) else {
            continue;
        };
        let mut here: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .is_some_and(|ending| ending.eq_ignore_ascii_case(format))
            })
            .collect();
        here.sort_by_key(|path| key(stem(path)));
        for path in here {
            if seen.insert(key(stem(&path))) {
                files.push(path);
            }
        }
    }
    files.sort_by_key(|path| key(stem(path)));
    files
}

/// A folder of this name in `folder`, however it is written.
fn child(folder: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .find(|entry| entry.file_name().eq_ignore_ascii_case(name))
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
}

fn stem(path: &Path) -> &str {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("")
}

/// A name as it is compared: without case, spaces, `_` and `-`.
fn key(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, ' ' | '_' | '-'))
        .flat_map(char::to_lowercase)
        .collect()
}

fn same(a: &str, b: &str) -> bool {
    key(a) == key(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(root: &Path) -> Place {
        Place {
            install_dir: root.join("app"),
            data_dir: root.join("data"),
            executable: root.join("app/Game.app/Contents/MacOS/Game"),
            settings: None,
        }
    }

    #[test]
    fn every_game_says_something_and_names_its_tracks() {
        for game in games() {
            let soundtrack = soundtrack(&game, None).unwrap();
            assert!(!soundtrack.intro.is_empty(), "{game}");
            assert!(!soundtrack.installed);
            assert!(soundtrack.tracks.iter().all(|track| track.number.is_none()));
        }
        assert!(soundtrack("nothing", None).is_none());
    }

    #[test]
    fn the_music_of_the_users_own_game_is_found_and_named() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let music = place.data_dir.join("Music");
        fs::create_dir_all(&music).unwrap();
        for name in ["Uttitle.umx", "Godown.umx", "Unknown.umx", "notes.txt"] {
            fs::write(music.join(name), name).unwrap();
        }
        // The same again beside the program counts once.
        let beside = dir.path().join("app/Game.app/Contents/MacOS/Music");
        fs::create_dir_all(&beside).unwrap();
        fs::write(beside.join("UTTITLE.umx"), "again").unwrap();

        let soundtrack = soundtrack("ut99", Some(&place)).unwrap();
        assert!(soundtrack.installed);
        let playable: Vec<_> = soundtrack
            .tracks
            .iter()
            .filter(|t| t.number.is_some())
            .collect();
        assert_eq!(playable.len(), 3);
        let title = playable
            .iter()
            .find(|t| t.title == "Unreal Tournament Title")
            .unwrap();
        assert_eq!(title.kind, Some("module"));
        assert_eq!(
            file("ut99", &place, title.number.unwrap()).unwrap(),
            music.join("Uttitle.umx")
        );
        // A file the list does not know keeps its own name.
        assert!(playable.iter().any(|t| t.title == "Unknown"));
        // The rest of the list follows, not playable.
        assert!(soundtrack.tracks.len() > 3);
        assert!(soundtrack.tracks.last().unwrap().number.is_none());
        assert!(file("ut99", &place, 3).is_none());
    }

    #[test]
    fn names_are_compared_without_case_and_dashes() {
        assert!(same("Intro_Music", "Intro Music"));
        assert!(same("KR-MenuMusic-v2", "kr menumusic v2"));
        assert!(!same("Seeker", "Seeker2"));
    }
}
