// SPDX-License-Identifier: GPL-3.0-only

//! How fast a game runs on this machine, measured in a scene that is the
//! same every time: the flight through the city in Unreal Tournament, a
//! match among bots in Unreal Tournament 2004.
//!
//! The pictures are counted by a library that Deck16 loads into its own copy
//! of the game, see `packaging/mac/meter.m` and [`crate::early_pads`]. So
//! far there is one for the Mac only.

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
    if library.is_file() {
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

pub fn possible(game: &str) -> bool {
    cfg!(target_os = "macos") && LIBRARY.get().is_some() && scene(game).is_some()
}

struct Files {
    all: PathBuf,
    setting: PathBuf,
    result: PathBuf,
}

fn files(data_dir: &Path, game: &str) -> Files {
    let folder = data_dir.join(FOLDER);
    Files {
        all: folder.join(format!("{game}.json")),
        setting: folder.join(format!("{game}-setting.json")),
        result: folder.join(format!("{game}-result.json")),
    }
}

fn read<T: serde::de::DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

/// The game started next is measured. Returns what it is to begin with.
pub fn prepare(game: &str, data_dir: &Path, remastered: bool) -> io::Result<&'static str> {
    let scene = scene(game).filter(|_| possible(game));
    let scene = scene.ok_or(io::ErrorKind::Unsupported)?;
    note(data_dir, game, remastered)?;
    Ok(scene)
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
    Some([
        ("DYLD_INSERT_LIBRARIES", library.into()),
        ("DECK16_METER", wish),
    ])
}

/// The results of a game, the newest first. A game that was ended before
/// its time has left none.
pub fn list(game: &str, data_dir: &Path) -> io::Result<Vec<Measured>> {
    let files = files(data_dir, game);
    let mut all: Vec<Measured> = read(&files.all).unwrap_or_default();
    let new = read::<Setting>(&files.setting).zip(read::<Counted>(&files.result));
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
        fs::remove_file(&files.result)?;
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
        assert!(prepare("ut3", dir.path(), false).is_err());
    }
}
