// SPDX-License-Identifier: GPL-3.0-only

//! How fast a game runs on this machine, measured in a scene that is the
//! same every time: the flight through the city in Unreal Tournament, a
//! match among bots in Unreal Tournament 2004.
//!
//! On a Mac the pictures are counted by a library that Deck16 loads into its
//! own copy of the game, see `packaging/mac/meter.m` and
//! [`crate::early_pads`], and on Linux by one that is loaded before the game
//! itself, see `packaging/linux/meter.c`. On Windows an actor of ours counts them inside the
//! game, see `packaging/windows/meter`: compiled with the game's own
//! compiler, laid beside its program for the measurement and taken away with
//! the result.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Where the results are, in Deck16's folder.
const FOLDER: &str = "measured";
/// So many are kept of each game.
const KEPT: usize = 10;
/// Seconds to wait once the scene is there, and seconds to count.
const WAIT: u32 = 5;
const COUNT: u32 = 30;

static LIBRARY: OnceLock<PathBuf> = OnceLock::new();
/// The file for the result of the game started next.
static WANTED: Mutex<Option<PathBuf>> = Mutex::new(None);

/// With what a game was measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    /// Seconds since 1970.
    pub time: u64,
    pub remastered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Counted {
    /// Pictures a second.
    average: f64,
    /// The same for the slowest hundredth of them.
    low: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    #[serde(flatten)]
    pub setting: Setting,
    pub average: f64,
    pub low: f64,
}

/// Tells where the library is. Left out, nothing can be measured.
pub fn set_library(library: PathBuf) {
    let fits = !cfg!(target_os = "linux") || crate::play::can_be_preloaded(&library);
    if fits && library.is_file() {
        let _ = LIBRARY.set(library);
    }
}

/// The scene a game is measured in, as it takes it at its start.
fn scene(game: &str) -> Option<&'static str> {
    match game {
        "ut99" => Some("CityIntro"),
        "ut2004" => Some("DM-Rankin?SpectatorOnly=1?NumBots=12?QuickStart=1?AttractCam=1"),
        _ => None,
    }
}

/// What counts inside a game on Windows, and the file it writes.
const ACTOR: &str = "Deck16Meter.u";
const WRITTEN: &str = "Deck16Meter.ini";

fn actor(game: &str) -> Option<&'static [u8]> {
    match game {
        "ut99" => Some(include_bytes!("../../../packaging/windows/meter/ut99.u")),
        "ut2004" => Some(include_bytes!("../../../packaging/windows/meter/ut2004.u")),
        _ => None,
    }
}

pub fn possible(game: &str) -> bool {
    let counts = match cfg!(windows) {
        true => actor(game).is_some(),
        false => LIBRARY.get().is_some(),
    };
    counts && scene(game).is_some()
}

struct Files {
    all: PathBuf,
    setting: PathBuf,
    result: PathBuf,
    /// Where the actor lies that counts.
    beside: PathBuf,
}

fn files(data_dir: &Path, game: &str) -> Files {
    let folder = data_dir.join(FOLDER);
    Files {
        all: folder.join(format!("{game}.json")),
        setting: folder.join(format!("{game}-setting.json")),
        result: folder.join(format!("{game}-result.json")),
        beside: folder.join(format!("{game}-beside.json")),
    }
}

fn read<T: serde::de::DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

/// The game started next, `program`, is measured. Returns what it is to
/// begin with.
pub fn prepare(
    game: &str,
    program: &Path,
    data_dir: &Path,
    remastered: bool,
) -> io::Result<String> {
    let scene = scene(game).filter(|_| possible(game));
    let scene = scene.ok_or(io::ErrorKind::Unsupported)?;
    note(data_dir, game, remastered)?;
    if !cfg!(windows) {
        return Ok(scene.to_owned());
    }
    let folder = program.parent().ok_or(io::ErrorKind::NotFound)?;
    lay_actor(game, folder, data_dir)?;
    Ok(format!("{scene}?Mutator=Deck16Meter.Meter"))
}

fn lay_actor(game: &str, folder: &Path, data_dir: &Path) -> io::Result<()> {
    let actor = actor(game).ok_or(io::ErrorKind::Unsupported)?;
    fs::write(folder.join(ACTOR), actor)?;
    match fs::remove_file(folder.join(WRITTEN)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    fs::write(files(data_dir, game).beside, serde_json::to_vec(folder)?)
}

/// What the actor has written, if it has. Then nothing of it stays.
fn take_written(beside: &Path) -> Option<Counted> {
    let folder: PathBuf = read(beside)?;
    let text = fs::read_to_string(folder.join(WRITTEN)).ok()?;
    let value = |key: &str| {
        let mut lines = text.lines().filter_map(|line| line.split_once('='));
        let (_, value) = lines.find(|(name, _)| name.trim() == key)?;
        value.trim().parse::<f64>().ok()
    };
    let counted = Counted {
        average: value("Average")?,
        low: value("Low")?,
    };
    // The game may still be on its way out; what stays now does no harm and
    // is written anew the next time.
    for file in [folder.join(WRITTEN), folder.join(ACTOR), beside.to_owned()] {
        let _ = fs::remove_file(file);
    }
    Some(counted)
}

/// The game was not started after all.
pub fn forget() {
    *WANTED.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

fn note(data_dir: &Path, game: &str, remastered: bool) -> io::Result<()> {
    // One that is there already is not lost.
    let _ = list(game, data_dir);
    let files = files(data_dir, game);
    fs::create_dir_all(data_dir.join(FOLDER))?;
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    let setting = Setting {
        time: time.map_or(0, |time| time.as_secs()),
        remastered,
    };
    fs::write(&files.setting, serde_json::to_vec(&setting)?)?;
    *WANTED.lock().unwrap_or_else(PoisonError::into_inner) = Some(files.result);
    Ok(())
}

/// What the program needs in its surroundings to be measured, once for each
/// [`prepare`].
pub(crate) fn environment() -> Option<[(&'static str, OsString); 2]> {
    let result = WANTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()?;
    let library = LIBRARY.get().filter(|file| file.is_file())?;
    let mut wish = OsString::from(format!("{WAIT} {COUNT} "));
    wish.push(result);
    let first = match cfg!(target_os = "macos") {
        true => "DYLD_INSERT_LIBRARIES",
        false => "LD_PRELOAD",
    };
    Some([(first, library.into()), ("DECK16_METER", wish)])
}

/// The results of a game, the newest first. A game that was ended before
/// its time has left none.
pub fn list(game: &str, data_dir: &Path) -> io::Result<Vec<Measured>> {
    let files = files(data_dir, game);
    let mut all: Vec<Measured> = read(&files.all).unwrap_or_default();
    let counted = || read::<Counted>(&files.result).or_else(|| take_written(&files.beside));
    let new = read::<Setting>(&files.setting).and_then(|setting| Some((setting, counted()?)));
    if let Some((setting, Counted { average, low })) = new {
        all.insert(
            0,
            Measured {
                setting,
                average,
                low,
            },
        );
        all.truncate(KEPT);
        fs::write(&files.all, serde_json::to_vec(&all)?)?;
        let _ = fs::remove_file(&files.result);
        let _ = fs::remove_file(&files.setting);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_is_kept_with_what_it_was_measured_with() {
        let dir = tempfile::tempdir().unwrap();
        assert!(list("ut99", dir.path()).unwrap().is_empty());
        for round in 0..KEPT + 2 {
            note(dir.path(), "ut99", round % 2 == 1).unwrap();
            // Nothing until the game has written something.
            assert_eq!(list("ut99", dir.path()).unwrap().len(), round.min(KEPT));
            let said =
                format!("{{\"average\":{round}.5,\"low\":1.0,\"pictures\":3,\"seconds\":30}}");
            fs::write(files(dir.path(), "ut99").result, said).unwrap();
        }
        let all = list("ut99", dir.path()).unwrap();
        assert_eq!(all.len(), KEPT);
        assert_eq!(all[0].average, 11.5);
        assert!(all[0].setting.remastered && !all[1].setting.remastered);
        assert_eq!(list("ut99", dir.path()).unwrap(), all);
        assert!(list("ut2004", dir.path()).unwrap().is_empty());
    }

    #[test]
    fn only_games_with_a_scene_are_measured() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!possible("ut3"));
        assert!(prepare("ut3", &dir.path().join("UT3.exe"), dir.path(), false).is_err());
    }

    #[test]
    fn the_result_of_the_actor_is_read_and_nothing_of_it_stays() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("System");
        fs::create_dir(&game).unwrap();
        fs::write(game.join(WRITTEN), "of an earlier time").unwrap();
        note(dir.path(), "ut99", false).unwrap();
        lay_actor("ut99", &game, dir.path()).unwrap();
        assert!(game.join(ACTOR).is_file() && !game.join(WRITTEN).exists());
        assert!(list("ut99", dir.path()).unwrap().is_empty());
        // As the game has written it.
        let said = "[Deck16Meter.Meter]\r\nAverage=8.059943\r\nLow=5.489981\r\nSeconds=30.025024\r\nPictures=242\r\n\r\n";
        fs::write(game.join(WRITTEN), said).unwrap();
        let all = list("ut99", dir.path()).unwrap();
        assert_eq!((all[0].average, all[0].low), (8.059943, 5.489981));
        assert_eq!(fs::read_dir(&game).unwrap().count(), 0);
        assert_eq!(list("ut99", dir.path()).unwrap(), all);
    }
}
