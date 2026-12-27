// SPDX-License-Identifier: GPL-3.0-only

//! The music of the games, played from the user's own installation. Deck16
//! brings none of it along: it knows the titles, who made them and a word
//! about them, and finds the files where the game keeps them.
//!
//! One piece is the exception, the title of Unreal Tournament for the start
//! screen: without the game it is fetched once from the same download
//! Deck16 installs the game from, and checked like it.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::play::Place;

mod ue3;
pub(crate) mod ue4;
mod xbox;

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
    /// Files with the very same recording. Not listed again.
    #[serde(default)]
    also: Vec<String>,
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
    /// Recordings played one after the other, if more than one: the game
    /// has the piece in parts, for its music that follows the match.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<usize>,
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
        .map(|place| look(place, &music.format))
        .unwrap_or_default();
    let parts = |at: usize| Some(files[at].parts.len()).filter(|&count| count > 1);
    let mut taken = BTreeSet::new();
    let mut tracks: Vec<Track> = music
        .tracks
        .iter()
        .map(|known| {
            let file = known.file.as_deref().and_then(|name| {
                let at = files.iter().position(|piece| same(&piece.name, name))?;
                taken.insert(at);
                taken.extend(files.iter().enumerate().filter_map(|(at, piece)| {
                    let twin = known.also.iter().any(|name| same(&piece.name, name));
                    twin.then_some(at)
                }));
                Some(at)
            });
            Track {
                title: known.title.clone(),
                composer: known.composer.clone(),
                uncertain: known.verify,
                number: file,
                kind: file.map(|at| files[at].kind()),
                parts: file.and_then(parts),
            }
        })
        .collect();
    // What the game has beyond the list goes under its own name.
    tracks.extend(
        (0..files.len())
            .filter(|at| !taken.contains(at))
            .map(|at| Track {
                title: files[at].name.clone(),
                composer: None,
                uncertain: false,
                number: Some(at),
                kind: Some(files[at].kind()),
                parts: parts(at),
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

/// A recording to be played, and its media type.
pub struct Recording {
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
}

/// Part `part` of track `number` of a game, from [`soundtrack`]. Only from
/// the game's music, never any other file.
pub fn recording(
    game: &str,
    place: &Place,
    number: usize,
    part: usize,
) -> std::io::Result<Recording> {
    let missing = || {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{game} {number}.{part}"),
        )
    };
    let music = CATALOG.games.get(game).ok_or_else(missing)?;
    let pieces = known(place, &music.format);
    let piece = pieces.get(number).ok_or_else(missing)?;
    match piece.parts.get(part).ok_or_else(missing)? {
        Source::Whole(path) => Ok(Recording {
            media_type: match music.format.as_str() {
                "ogg" => "audio/ogg",
                _ => "application/octet-stream",
            },
            bytes: fs::read(path)?,
        }),
        Source::Packed(path) => Ok(Recording {
            bytes: ue3::ogg_in(&fs::read(path)?)
                .map(<[u8]>::to_vec)
                .ok_or_else(missing)?,
            media_type: "audio/ogg",
        }),
        Source::Wave(path, wave) => Ok(Recording {
            bytes: ue3::recording(path, wave)?,
            media_type: "audio/ogg",
        }),
        Source::Asset(path, asset) => Ok(Recording {
            bytes: ue4::recording(path, asset)?,
            media_type: "audio/ogg",
        }),
        Source::Banked(path, wave) => Ok(Recording {
            bytes: xbox::recording(path, wave)?,
            media_type: "audio/wav",
        }),
    }
}

/// Where a recording is.
enum Source {
    Whole(PathBuf),
    /// An Ogg recording in a package of the older games.
    Packed(PathBuf),
    Wave(PathBuf, ue3::Wave),
    Asset(PathBuf, ue4::Asset),
    Banked(PathBuf, xbox::Wave),
}

/// One piece of a game's music, under the name the game gives it.
struct Piece {
    name: String,
    parts: Vec<Source>,
}

impl Piece {
    /// Tracker modules go to their own player; Ogg recordings, those in
    /// packages too, are streams.
    fn kind(&self) -> &'static str {
        let module = |part: &Source| {
            matches!(part, Source::Whole(path)
                if path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("umx")))
        };
        if self.parts.iter().any(module) {
            "module"
        } else {
            "stream"
        }
    }
}

/// Unreal's patches can play Ogg recordings too, and bring some in packages
/// that look like those of the modules from outside.
fn holds_a_recording(path: &Path) -> bool {
    let mut start = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(4096).read_to_end(&mut start))
        .is_ok_and(|_| start.windows(4).any(|four| four == b"OggS"))
}

/// What was found in each game, by its program. Looking through the packages
/// of a game takes too long to do it for every track somebody clicks.
static LOOKED: LazyLock<Mutex<HashMap<PathBuf, Arc<Vec<Piece>>>>> = LazyLock::new(Mutex::default);

/// Looks at the music of a game anew, and remembers it for its tracks.
fn look(place: &Place, format: &str) -> Arc<Vec<Piece>> {
    let pieces = Arc::new(found(place, format));
    LOOKED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(place.executable.clone(), pieces.clone());
    pieces
}

/// The music of a game as it was when the list was made.
fn known(place: &Place, format: &str) -> Arc<Vec<Piece>> {
    let before = LOOKED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&place.executable)
        .cloned();
    before.unwrap_or_else(|| look(place, format))
}

/// The music of an installed game, in one order that stays: by name.
fn found(place: &Place, format: &str) -> Vec<Piece> {
    match format {
        "umx" | "ogg" => files(place, format)
            .into_iter()
            .map(|path| Piece {
                name: stem(&path).to_owned(),
                parts: vec![if format == "umx" && holds_a_recording(&path) {
                    Source::Packed(path)
                } else {
                    Source::Whole(path)
                }],
            })
            .collect(),
        "upk" => packages(place),
        "pak" => archives(place),
        "xwb" => banks(place),
        _ => Vec::new(),
    }
}

/// The folders a game may keep its music below.
fn roots(place: &Place) -> Vec<PathBuf> {
    let program = place.executable.parent();
    let mut folders = vec![place.data_dir.clone(), place.install_dir.clone()];
    folders.extend(program.map(Path::to_path_buf));
    folders.extend(program.and_then(Path::parent).map(Path::to_path_buf));
    // Unreal II's multiplayer has a folder of its own, and pieces of its own.
    let main = &place.install_dir;
    folders.extend(
        [main.join("XMP"), main.with_file_name("multiplayer")]
            .into_iter()
            .filter(|folder| folder.join("System").join("U2XMP.exe").is_file()),
    );
    folders
}

/// The music of Unreal Tournament 3: a package per piece in its folder of
/// sounds, `A_Music_GoDown.upk`, with the whole piece in it or only its
/// parts. One package, `A_Music.upk`, holds the menus' pieces, each whole.
fn packages(place: &Place) -> Vec<Piece> {
    let Some(sounds) = roots(place).iter().find_map(|root| {
        ["UTGame", "CookedPC", "Sounds"]
            .iter()
            .try_fold(root.clone(), |folder, name| child(&folder, name))
    }) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(&sounds) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            key(stem(path)).starts_with("amusic")
                && path
                    .extension()
                    .is_some_and(|ending| ending.eq_ignore_ascii_case("upk"))
        })
        .collect();
    paths.sort_by_key(|path| key(stem(path)));
    let mut pieces = Vec::new();
    for path in paths {
        // The short calls for a kill or a death are not music to listen to.
        let Ok(waves) = ue3::waves(&path) else {
            continue;
        };
        let mut waves: Vec<ue3::Wave> = waves
            .into_iter()
            .filter(|wave| !key(&wave.name).starts_with("astinger"))
            .collect();
        if waves.is_empty() {
            continue;
        }
        let source = |wave: ue3::Wave| Source::Wave(path.clone(), wave);
        if key(stem(&path)) == "amusic" {
            pieces.extend(waves.into_iter().map(|wave| Piece {
                name: wave.name.clone(),
                parts: vec![source(wave)],
            }));
            continue;
        }
        // The whole piece if the game has it, else its parts in the order
        // a match goes through them.
        let mix = waves
            .iter()
            .position(|wave| key(&wave.name).ends_with("mix"));
        let waves = match mix {
            Some(at) => vec![waves.swap_remove(at)],
            None => {
                waves.sort_by_key(|wave| (stage(&wave.name), key(&wave.name)));
                waves
            }
        };
        pieces.push(Piece {
            name: stem(&path).to_owned(),
            parts: waves.into_iter().map(source).collect(),
        });
    }
    pieces.sort_by_key(|piece| key(&piece.name));
    pieces
}

/// The music of the Unreal Tournament pre-alpha, in the game's archives.
fn archives(place: &Place) -> Vec<Piece> {
    let Some(paks) = roots(place).iter().find_map(|root| {
        ["UnrealTournament", "Content", "Paks"]
            .iter()
            .try_fold(root.clone(), |folder, name| child(&folder, name))
    }) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(&paks) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ending| ending.eq_ignore_ascii_case("pak"))
        })
        .collect();
    paths.sort();
    let mut seen = BTreeSet::new();
    let mut pieces: Vec<Piece> = paths
        .iter()
        .flat_map(|path| {
            ue4::music(path)
                .unwrap_or_default()
                .into_iter()
                .map(move |asset| (path.clone(), asset))
        })
        .filter(|(_, asset)| seen.insert(key(&asset.name)))
        .map(|(path, asset)| Piece {
            name: asset.name.clone(),
            parts: vec![Source::Asset(path, asset)],
        })
        .collect();
    pieces.sort_by_key(|piece| key(&piece.name));
    pieces
}

/// The cues of Unreal Championship's music in the order of its bank, which
/// has no names in it: the game's table of cues, `Everything.xsb`, points
/// each of them to its recording.
const CUES: [&str; 18] = [
    "LEVEL1",
    "LEVEL10",
    "LEVEL11",
    "LEVEL12",
    "LEVEL13",
    "LEVEL14",
    "LEVEL15",
    "LEVEL16",
    "LEVEL2",
    "LEVEL3",
    "LEVEL4",
    "LEVEL5",
    "LEVEL6",
    "LEVEL7",
    "LEVEL8",
    "LEVEL9",
    "MENUMUSIC",
    "VICTORY",
];

/// The music of the two Unreal Championships in their folder of sounds: the
/// first has it all in one bank, `MUSIC.xwb`, the second a bank for each
/// piece, `M_Abydos.xwb`.
fn banks(place: &Place) -> Vec<Piece> {
    let Some(sounds) = roots(place).iter().find_map(|root| child(root, "Sounds")) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(&sounds) else {
        return Vec::new();
    };
    let mut pieces = Vec::new();
    for path in entries.flatten().map(|entry| entry.path()) {
        let bank = path
            .extension()
            .is_some_and(|ending| ending.eq_ignore_ascii_case("xwb"));
        let all = same(stem(&path), "MUSIC");
        let own = stem(&path)
            .split_once('_')
            .filter(|(kind, _)| kind.eq_ignore_ascii_case("M"))
            .map(|(_, name)| name.to_owned());
        if !bank || !(all || own.is_some()) {
            continue;
        }
        let waves = xbox::waves(&path).unwrap_or_default();
        let known = waves.len() == CUES.len();
        pieces.extend(waves.into_iter().map(|wave| Piece {
            name: match (&own, CUES.get(wave.index)) {
                (Some(name), _) => name.clone(),
                (None, Some(cue)) if known => (*cue).to_owned(),
                _ => format!("Track {:02}", wave.index + 1),
            },
            parts: vec![Source::Banked(path.clone(), wave)],
        }));
    }
    pieces.sort_by_key(|piece| key(&piece.name));
    pieces
}

/// Where in a match a part of UT3's music plays: `…_Intro01`, `…_Action02`.
fn stage(name: &str) -> usize {
    const ORDER: [&str; 6] = [
        "intro", "ambient", "action", "suspense", "tension", "victory",
    ];
    let last = name.rsplit('_').next().map(key).unwrap_or_default();
    ORDER
        .iter()
        .position(|stage| last.starts_with(stage))
        .unwrap_or(ORDER.len())
}

/// The music files of an installed game. Only those of the right kind,
/// from the folders the game keeps them in.
fn files(place: &Place, format: &str) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    for folder in roots(place) {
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

/// The game whose title plays on the start screen.
pub const THEME_GAME: &str = "ut99";
/// The title of Unreal Tournament, as it is on the first disc of the Game of
/// the Year Edition that Deck16 installs the game from.
const THEME_FILE: &str = "Uttitle";
const THEME_URL: &str = "https://archive.org/download/ut-goty/UT_GOTY_CD1.iso/Music%2FUttitle.umx";
const THEME_SIZE: u64 = 2_868_444;
const THEME_SHA256: &str = "4f0ab8f7f6cee7c51bfa80e24313fef235517afc50b10927e00792baa88663c5";

/// Where the fetched title is kept, in Deck16's own data.
fn theme_copy(data_dir: &Path) -> PathBuf {
    data_dir.join("music").join(format!("{THEME_FILE}.umx"))
}

/// The title for the start screen: from the user's own game if it is here,
/// otherwise the copy fetched before. None if there is neither yet.
pub fn theme(own: Option<&Place>, data_dir: &Path) -> Option<PathBuf> {
    let format = &CATALOG.games.get(THEME_GAME)?.format;
    own.and_then(|place| {
        files(place, format)
            .into_iter()
            .find(|file| same(stem(file), THEME_FILE))
    })
    .or_else(|| {
        let copy = theme_copy(data_dir);
        fs::metadata(&copy)
            .is_ok_and(|file| file.len() == THEME_SIZE)
            .then_some(copy)
    })
}

/// Why the title could not be fetched.
#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error(transparent)]
    Web(#[from] crate::web::WebError),
    #[error("the title that came is not the one of the disc")]
    Wrong,
    #[error("cannot keep the title: {0}")]
    Write(#[from] std::io::Error),
}

/// Fetches the title once and keeps it, if it is the file of the disc.
pub fn fetch_theme(data_dir: &Path) -> Result<PathBuf, ThemeError> {
    fetch_theme_with(data_dir, &|address, limit| {
        crate::web::fetch(address, limit)
    })
}

type Fetch<'a> = &'a dyn Fn(&str, u64) -> Result<Vec<u8>, crate::web::WebError>;

fn fetch_theme_with(data_dir: &Path, fetch: Fetch) -> Result<PathBuf, ThemeError> {
    use sha2::{Digest, Sha256};
    let copy = theme_copy(data_dir);
    let bytes = fetch(THEME_URL, THEME_SIZE)?;
    if bytes.len() as u64 != THEME_SIZE || format!("{:x}", Sha256::digest(&bytes)) != THEME_SHA256 {
        return Err(ThemeError::Wrong);
    }
    let folder = copy.parent().expect("the copy is in a folder");
    fs::create_dir_all(folder)?;
    let part = folder.join(format!("{THEME_FILE}.part"));
    fs::write(&part, &bytes)?;
    crate::patient::rename(&part, &copy)?;
    Ok(copy)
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
        let title_music = recording("ut99", &place, title.number.unwrap(), 0).unwrap();
        assert_eq!(title_music.bytes, b"Uttitle.umx");
        assert!(recording("ut99", &place, title.number.unwrap(), 1).is_err());
        // A file the list does not know keeps its own name.
        assert!(playable.iter().any(|t| t.title == "Unknown"));
        // The rest of the list follows, not playable.
        assert!(soundtrack.tracks.len() > 3);
        assert!(soundtrack.tracks.last().unwrap().number.is_none());
        assert!(recording("ut99", &place, 3, 0).is_err());
    }

    #[test]
    fn the_music_of_unreal_ii_comes_from_both_its_parts() {
        let dir = tempfile::tempdir().unwrap();
        let mut place = place(dir.path());
        place.install_dir = dir.path().join("singleplayer");
        place.data_dir = place.install_dir.clone();
        place.executable = place.install_dir.join("System/Unreal2.exe");
        let multiplayer = dir.path().join("multiplayer");
        for (folder, names) in [
            (&place.install_dir, &["DutyCalls", "hawkins_death"][..]),
            (&multiplayer, &["GameOverWin", "Hawkins_Death"][..]),
        ] {
            fs::create_dir_all(folder.join("Music")).unwrap();
            for name in names {
                fs::write(folder.join("Music").join(format!("{name}.ogg")), name).unwrap();
            }
        }
        let titles = || {
            let tracks = soundtrack("unreal2", Some(&place)).unwrap().tracks;
            let playable = tracks.into_iter().filter(|track| track.number.is_some());
            playable.map(|track| track.title).collect::<Vec<_>>()
        };
        // The same recording under two names counts once.
        assert_eq!(titles(), ["Hawkins' Death"]);
        fs::create_dir_all(multiplayer.join("System")).unwrap();
        fs::write(multiplayer.join("System/U2XMP.exe"), "").unwrap();
        assert_eq!(titles(), ["Hawkins' Death", "Game Over - Win"]);
    }

    #[test]
    fn the_title_comes_from_the_game_or_from_the_disc_once() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("deck16");
        assert_eq!(theme(None, &data), None);

        let wrong = |_: &str, _: u64| Ok(vec![0; THEME_SIZE as usize]);
        assert!(matches!(
            fetch_theme_with(&data, &wrong),
            Err(ThemeError::Wrong)
        ));
        assert_eq!(theme(None, &data), None, "nothing wrong is kept");

        // A copy of the right size counts; what it holds was checked when it came.
        let copy = theme_copy(&data);
        fs::create_dir_all(copy.parent().unwrap()).unwrap();
        fs::write(&copy, vec![1; THEME_SIZE as usize]).unwrap();
        assert_eq!(theme(None, &data), Some(copy.clone()));

        // The user's own game comes first.
        let root = dir.path().join("ut");
        fs::create_dir_all(root.join("data/Music")).unwrap();
        fs::write(root.join("data/Music/UTTitle.umx"), b"theirs").unwrap();
        assert_eq!(
            theme(Some(&place(&root)), &data),
            Some(root.join("data/Music/UTTitle.umx"))
        );
    }

    #[test]
    fn the_music_of_the_unreal_championships_comes_from_their_banks() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let sounds = place.data_dir.join("Sounds");
        fs::create_dir_all(&sounds).unwrap();
        let bank = sounds.join("MUSIC.xwb");
        fs::write(&bank, xbox::tests::music_bank(18)).unwrap();
        fs::write(sounds.join("PAIN.xwb"), xbox::tests::music_bank(2)).unwrap();
        let first = soundtrack("uc", Some(&place)).unwrap();
        assert_eq!(first.tracks.len(), 18, "each has its title");
        assert!(first.tracks.iter().all(|track| track.number.is_some()));
        let menu = first.tracks.iter().find(|t| t.title == "Menu Music");
        let number = menu.unwrap().number.unwrap();
        let music = recording("uc", &place, number, 0).unwrap();
        assert_eq!(music.media_type, "audio/wav");
        assert!(music.bytes.starts_with(b"RIFF"));
        let found = banks(&place).swap_remove(number);
        assert!(matches!(&found.parts[0], Source::Banked(_, wave) if wave.index == 16));

        // Another bank than the known one: no guess at the titles.
        fs::write(&bank, xbox::tests::music_bank(2)).unwrap();
        let other = soundtrack("uc", Some(&place)).unwrap();
        assert_eq!(other.tracks[0].title, "Track 01");

        fs::remove_file(&bank).unwrap();
        fs::write(sounds.join("M_AcidRain.xwb"), xbox::tests::music_bank(1)).unwrap();
        let second = soundtrack("uc2", Some(&place)).unwrap();
        assert_eq!(second.tracks[0].title, "Acid Rain");
        assert!(second.tracks[1].number.is_none());
    }

    /// With the music of a real port: `DECK16_UC_ASSETS` is the folder of
    /// what came off the disc, `DECK16_UC_OUT` where the WAVs go.
    #[test]
    #[ignore = "needs the user's own disc"]
    fn the_real_music_is_unpacked() {
        let assets = PathBuf::from(std::env::var_os("DECK16_UC_ASSETS").unwrap());
        let out = PathBuf::from(std::env::var_os("DECK16_UC_OUT").unwrap());
        let place = Place {
            install_dir: assets.clone(),
            data_dir: assets.clone(),
            executable: assets.join("game.exe"),
            settings: None,
        };
        let game = if assets.join("Sounds/MUSIC.xwb").is_file() {
            "uc"
        } else {
            "uc2"
        };
        for track in soundtrack(game, Some(&place)).unwrap().tracks {
            let Some(number) = track.number else {
                println!("not here: {}", track.title);
                continue;
            };
            let begun = std::time::Instant::now();
            let music = recording(game, &place, number, 0).unwrap();
            println!("{} {:?}", track.title, begun.elapsed());
            fs::write(out.join(format!("{game}-{}.wav", track.title)), music.bytes).unwrap();
        }
    }

    #[test]
    fn a_recording_in_a_package_of_the_older_games_plays_as_one() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let music = place.data_dir.join("Music");
        fs::create_dir_all(&music).unwrap();
        let ogg = ue3::tests::two_pages();
        let package = [b"package of music".to_vec(), ogg.clone(), b"end".to_vec()].concat();
        fs::write(music.join("BeyondTheSun.umx"), package).unwrap();
        fs::write(music.join("Neve.umx"), b"a module").unwrap();

        let tracks = soundtrack("unreal", Some(&place)).unwrap().tracks;
        let named = |title: &str| tracks.iter().find(|track| track.title == title).unwrap();
        let recorded = named("Beyond the Sun (Short Version)");
        assert_eq!(recorded.kind, Some("stream"));
        let played = recording("unreal", &place, recorded.number.unwrap(), 0).unwrap();
        assert_eq!(played.media_type, "audio/ogg");
        assert_eq!(played.bytes, ogg);
        assert_eq!(named("Red Blossom").kind, Some("module"));
    }

    #[test]
    fn names_are_compared_without_case_and_dashes() {
        assert!(same("Intro_Music", "Intro Music"));
        assert!(same("KR-MenuMusic-v2", "kr menumusic v2"));
        assert!(!same("Seeker", "Seeker2"));
    }
}
