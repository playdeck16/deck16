// SPDX-License-Identifier: GPL-3.0-only

//! Taking a game off this machine again.
//!
//! Deck16 removes only what it has installed itself: a game in one of its
//! own folders, or one it has a record of. A game that Steam, GOG or the
//! user put there is never touched.
//!
//! There are two ways. Keeping the settings takes away the program and what
//! the installation brought, and leaves the settings, the saved games, the
//! key and everything that came later, such as the user's own maps. The
//! other way takes away all of it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::install::{common::KEPT, gog};
use crate::play::{self, Env, Installed};
use crate::wine;

/// In Deck16's data directory, one file per game.
const DIR_NAME: &str = "installed";
/// The first folders may be a moment older than the note of the start.
const SLACK: u64 = 3;
/// Files that came later than this after the one before are not part of the
/// installation any more. Only used where nobody wrote down when it ended.
const PAUSE: u64 = 15 * 60;

#[derive(Debug, thiserror::Error)]
pub enum RemoveError {
    #[error("{0} was not installed by Deck16, so Deck16 leaves it alone")]
    NotOurs(String),
    #[error("{0} is running")]
    Running(String),
    /// Nothing has been removed.
    #[error("{0} is in use by another program")]
    InUse(PathBuf),
    #[error("{path} cannot be removed: {source}")]
    Failed {
        path: PathBuf,
        source: std::io::Error,
    },
}

stable_codes! {
    /// Stable identifier of the failure.
    RemoveError {
        RemoveError::NotOurs(_) => "not-installed-by-deck16",
        RemoveError::Running(_) => "remove-while-running",
        RemoveError::InUse(_) => "remove-in-use",
        RemoveError::Failed { .. } => "remove-failed",
    }
}

/// What Deck16 wrote down when it had installed a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub game: String,
    /// The program, or the folder with it.
    pub program: PathBuf,
    /// When the installation began and ended, in seconds since 1970.
    pub started: u64,
    pub done: u64,
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn record_file(data_directory: &Path, game: &str) -> PathBuf {
    data_directory.join(DIR_NAME).join(format!("{game}.json"))
}

/// Writes down that Deck16 has installed a game, from `started` until now.
/// Without the record the game stays, which is the safe side.
pub fn note(data_directory: &Path, installed: &Installed, started: SystemTime) {
    keep(
        data_directory,
        &Record {
            game: installed.game.clone(),
            program: program_of(&installed.place),
            started: seconds(started),
            done: seconds(SystemTime::now()),
        },
    );
}

/// The same for an installation of which the times are known from elsewhere.
pub fn keep(data_directory: &Path, record: &Record) {
    let file = record_file(data_directory, &record.game);
    if let (Some(folder), Ok(text)) = (file.parent(), serde_json::to_string_pretty(record)) {
        let _ = fs::create_dir_all(folder);
        let _ = fs::write(file, text);
    }
}

pub fn record(data_directory: &Path, game: &str) -> Option<Record> {
    let text = fs::read_to_string(record_file(data_directory, game)).ok()?;
    serde_json::from_str(&text).ok()
}

/// The program as one thing: the application on a Mac, the game's folder
/// everywhere else.
pub fn program_of(place: &play::Place) -> PathBuf {
    place
        .executable
        .ancestors()
        .find(|folder| folder.extension().is_some_and(|ending| ending == "app"))
        .map_or_else(|| place.install_dir.clone(), Path::to_path_buf)
}

/// What removing a game would take away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
    pub game: String,
    /// What goes if nothing is kept.
    pub places: Vec<PathBuf>,
    /// Bytes that become free if the settings are kept, and if not.
    pub frees_keeping: u64,
    pub frees_all: u64,
    /// Files of the user that belong to it and stay where they are.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stays: Vec<PathBuf>,
}

/// Everything about one removal.
struct Job {
    /// Goes whole in both ways, unless it is also where the data is.
    program: PathBuf,
    /// Holds the data and the settings.
    data: PathBuf,
    /// What the game wrote into the documents of its user. Goes if nothing
    /// is kept, and only for a game in a place of Deck16's own.
    documents: Vec<PathBuf>,
    /// The Windows folder of the game, which is Deck16's own.
    prefix: Option<PathBuf>,
    /// What was created between these times came with the installation.
    window: (u64, u64),
}

impl Job {
    fn new(installed: &Installed, data_directory: &Path, env: Env) -> Result<Self, RemoveError> {
        let not_ours = || RemoveError::NotOurs(installed.game.clone());
        let place = &installed.place;
        let program = program_of(place);
        let prefix = wine::prefix(&place.executable);
        // Under Wine the setup of GOG has a folder of its own for its games.
        let of_gog = || {
            let games = program.ancestors().find(|at| at.ends_with(gog::GAMES))?;
            whole(&program, games)
        };
        let own_folder = match prefix {
            Some(_) => of_gog(),
            None => play::own_games_folder(env).and_then(|games| whole(&program, &games)),
        };
        let record = record(data_directory, &installed.game)
            .filter(|record| record.program == program && record.done >= record.started);
        if !(prefix.is_some() || own_folder.is_some() || record.is_some()) {
            return Err(not_ours());
        }
        for path in [&program, &place.data_dir] {
            if !safe(path, data_directory, env) {
                return Err(not_ours());
            }
        }
        let window = record
            .map(|record| (record.started, record.done))
            .unwrap_or_else(|| first_burst(&place.data_dir));
        let data = own_folder
            .clone()
            .filter(|own| place.data_dir.starts_with(own));
        let documents = match own_folder {
            Some(_) => in_documents(&installed.game, crate::online::documents(place)),
            None => Vec::new(),
        };
        Ok(Job {
            documents,
            program: own_folder.unwrap_or(program),
            data: data.unwrap_or_else(|| place.data_dir.clone()),
            prefix,
            // Whatever came after the end is the user's, to the second.
            window: (window.0.saturating_sub(SLACK), window.1),
        })
    }

    fn came_with_it(&self, file: &Path) -> bool {
        created(file).is_some_and(|at| at >= self.window.0 && at <= self.window.1)
    }

    /// The files that go if the settings are kept.
    fn without_settings(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        if self.program != self.data && !self.data.starts_with(&self.program) {
            // An application is one thing. In a folder there can also be what
            // the user has laid there since.
            let whole = self.program.extension().is_some_and(|end| end == "app");
            let going = files_in(&self.program).into_iter();
            files.extend(going.filter(|file| whole || self.came_with_it(file)));
        }
        for file in files_in(&self.data) {
            let inside = file.strip_prefix(&self.data).unwrap_or(&file);
            if !is_setting(inside) && self.came_with_it(&file) {
                files.push(file);
            }
        }
        files
    }

    /// The folders that go if nothing is kept.
    fn everything(&self) -> Vec<PathBuf> {
        if let Some(prefix) = &self.prefix {
            return vec![prefix.clone()];
        }
        let mut places = vec![self.program.clone()];
        if !self.data.starts_with(&self.program) {
            places.push(self.data.clone());
        }
        places.extend(self.documents.iter().cloned());
        places
    }
}

/// The folder the third and the fourth engine keep for a game in the
/// documents of its user, with settings, profiles and recordings.
pub fn in_documents(game: &str, documents: Vec<PathBuf>) -> Vec<PathBuf> {
    let folder: PathBuf = match game {
        "ut3" => ["My Games", "Unreal Tournament 3"].iter().collect(),
        "ut4" => "UnrealTournament".into(),
        _ => return Vec::new(),
    };
    documents
        .into_iter()
        .map(|documents| documents.join(&folder))
        .filter(|folder| folder.is_dir())
        .collect()
}

/// The folder of a game among those Deck16 keeps for itself. Unreal II from
/// GOG has one with two halves in it, and the program is in one of them.
fn whole(program: &Path, games: &Path) -> Option<PathBuf> {
    let inside = program.strip_prefix(games).ok()?;
    Some(games.join(inside.components().next()?))
}

/// Never the home directory, a drive, Deck16's own data or anything above
/// them, whatever a file may say.
fn safe(path: &Path, data_directory: &Path, env: Env) -> bool {
    let home = ["HOME", "USERPROFILE"]
        .iter()
        .filter_map(|name| env(name))
        .map(PathBuf::from);
    let above = |inner: &Path| inner.starts_with(path);
    path.is_absolute()
        && path.components().count() >= 3
        && !above(data_directory)
        && !home.into_iter().any(|home| above(&home))
}

/// Settings, saved games, the key, and what the game fetched or recorded.
fn is_setting(inside: &Path) -> bool {
    const FOLDERS: [&str; 6] = [
        "save",
        "saves",
        "savegames",
        "cache",
        "screenshots",
        "demos",
    ];
    let lower = |part: &std::ffi::OsStr| part.to_string_lossy().to_ascii_lowercase();
    let name = inside.file_name().map(lower).unwrap_or_default();
    let ending = inside.extension().map(lower).unwrap_or_default();
    let folder = inside
        .parent()
        .into_iter()
        .flat_map(Path::components)
        .any(|part| FOLDERS.contains(&lower(part.as_os_str()).as_str()));
    folder || name == "cdkey" || ["ini", "usa", "sav"].contains(&ending.as_str())
}

fn created(file: &Path) -> Option<u64> {
    let created = fs::symlink_metadata(file).ok()?.created().ok()?;
    Some(seconds(created))
}

/// Every file in a folder, links as themselves. A folder that is a link is
/// not entered.
pub(crate) fn files_in(folder: &Path) -> Vec<PathBuf> {
    all_in(folder).0
}

/// The files in a folder, and its folders with itself.
fn all_in(folder: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    let mut looked_in = 0;
    while let Some(folder) = folders.get(looked_in) {
        looked_in += 1;
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(_) => files.push(entry.path()),
                Err(_) => {}
            }
        }
    }
    (files, folders)
}

/// When the first files of a folder were created: from the very first one
/// until nothing came for a while.
fn first_burst(folder: &Path) -> (u64, u64) {
    let mut times: Vec<u64> = files_in(folder)
        .iter()
        .filter_map(|file| created(file))
        .collect();
    times.sort_unstable();
    let Some(&start) = times.first() else {
        return (0, 0);
    };
    let mut end = start;
    for time in times {
        if time > end + PAUSE {
            break;
        }
        end = time;
    }
    (start, end)
}

pub(crate) fn size_of(files: &[PathBuf]) -> u64 {
    files
        .iter()
        .filter_map(|file| fs::symlink_metadata(file).ok())
        .map(|file| file.len())
        .sum()
}

/// Whether Deck16 put a game where it is, and may therefore change it.
pub fn is_ours(installed: &Installed, data_directory: &Path) -> bool {
    Job::new(installed, data_directory, &play::environment).is_ok()
}

/// What removing a game would take away. Changes nothing.
pub fn plan(installed: &Installed, data_directory: &Path) -> Result<Plan, RemoveError> {
    let job = Job::new(installed, data_directory, &play::environment)?;
    let places = job.everything();
    let all: Vec<PathBuf> = places.iter().flat_map(|place| files_in(place)).collect();
    // Goes in both ways.
    let copy = crate::early_pads::room_of(&installed.game, &job.program, data_directory);
    Ok(Plan {
        game: installed.game.clone(),
        frees_keeping: size_of(&job.without_settings()) + copy,
        frees_all: size_of(&all) + copy,
        places,
        stays: Vec::new(),
    })
}

/// Takes a game off this machine. With `keep_settings` the settings, saved
/// games and everything that came after the installation stay. Answers with
/// the bytes that became free.
pub fn remove(
    installed: &Installed,
    data_directory: &Path,
    keep_settings: bool,
) -> Result<u64, RemoveError> {
    remove_with(installed, data_directory, keep_settings, &play::environment)
}

fn remove_with(
    installed: &Installed,
    data_directory: &Path,
    keep_settings: bool,
    env: Env,
) -> Result<u64, RemoveError> {
    let job = Job::new(installed, data_directory, env)?;
    if installed.running || play::is_running(&installed.place.executable) {
        return Err(RemoveError::Running(installed.game.clone()));
    }
    let failed = |path: &Path| {
        let path = path.to_path_buf();
        move |source| RemoveError::Failed { path, source }
    };
    let going = if keep_settings {
        job.without_settings()
    } else {
        let places = job.everything();
        // Also a folder can be in use: a program works in it, or hangs.
        let all = |place: &PathBuf| {
            let (files, folders) = all_in(place);
            files.into_iter().chain(folders)
        };
        places.iter().flat_map(all).collect()
    };
    if let Some(file) = going.into_iter().find(|file| in_use(file)) {
        return Err(RemoveError::InUse(file));
    }
    // Asked before the game goes, which it is compared with.
    let mut freed = crate::early_pads::room_of(&installed.game, &job.program, data_directory);
    if keep_settings {
        for file in job.without_settings() {
            let size = fs::symlink_metadata(&file).map_or(0, |file| file.len());
            fs::remove_file(&file).map_err(failed(&file))?;
            freed += size;
        }
        for folder in [&job.program, &job.data] {
            remove_empty_folders(folder);
            // A new installation may go beside what is left here.
            if folder.is_dir() {
                let _ = fs::write(folder.join(KEPT), "");
            }
        }
    } else {
        for place in job.everything() {
            let files = files_in(&place);
            freed += size_of(&files);
            match fs::symlink_metadata(&place) {
                Ok(kind) if kind.is_dir() => fs::remove_dir_all(&place),
                Ok(_) => fs::remove_file(&place),
                Err(_) => Ok(()),
            }
            .map_err(failed(&place))?;
        }
    }
    crate::early_pads::forget(&installed.game, data_directory);
    if !(keep_settings && job.prefix.is_some()) {
        let _ = fs::remove_file(record_file(data_directory, &installed.game));
    }
    #[cfg(windows)]
    if !keep_settings {
        let names: &[&str] = match installed.game.as_str() {
            "ut2003" => &["UT2003"],
            "unreal2" => &["Unreal2", "U2XMP"],
            _ => &[],
        };
        for name in names {
            crate::windows::forget_noted(&crate::install::own::app_key(name));
        }
    }
    if job.prefix.is_some() && !keep_settings {
        wine::tidy(env);
    }
    Ok(freed)
}

/// Whether Windows would refuse to remove a file because a program has it
/// open. Better asked of all before the first one goes: half a game can
/// neither be played nor found and removed again.
#[cfg(windows)]
fn in_use(file: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    const SHARING_VIOLATION: i32 = 32;
    /// Without it folders cannot be opened.
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let opened = fs::OpenOptions::new()
        .access_mode(DELETE)
        .custom_flags(BACKUP_SEMANTICS)
        .open(file);
    opened.is_err_and(|error| error.raw_os_error() == Some(SHARING_VIOLATION))
}

/// Everywhere else an open file can be removed.
#[cfg(not(windows))]
fn in_use(_: &Path) -> bool {
    false
}

/// Removes the folders in which nothing is left, and the folder itself then.
pub(crate) fn remove_empty_folders(folder: &Path) {
    let inner = fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in inner.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())) {
        remove_empty_folders(&entry.path());
    }
    // Fails while something is in it, which is the point.
    let _ = fs::remove_dir(folder);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::Place;
    use std::ffi::OsString;

    fn game(folder: &Path) -> Installed {
        let data_dir = folder.join("home/Library/Application Support/Game");
        let app = folder.join("home/Applications/Game.app");
        let executable = app.join("Contents/MacOS/Game");
        for (file, text) in [
            (executable.clone(), "program"),
            (data_dir.join("Maps/DM-One.unr"), "a map of the game"),
            (data_dir.join("System/Game.ini"), "settings"),
            (data_dir.join("Save/Slot1.usa"), "saved"),
        ] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        Installed {
            game: "game".into(),
            version: None,
            complete: true,
            running: false,
            needs_key: false,
            takes_key: false,
            tried: None,
            extras: Vec::new(),
            place: Place {
                install_dir: folder.join("home/Applications"),
                settings: Some(data_dir.join("System/Game.ini")),
                data_dir,
                executable,
            },
        }
    }

    fn env(folder: &Path) -> impl Fn(&str) -> Option<OsString> {
        let home = folder.join("home");
        move |name| (name == "HOME").then(|| home.clone().into_os_string())
    }

    #[test]
    fn a_game_somebody_else_installed_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let folder = fs::canonicalize(dir.path()).unwrap();
        let data = folder.join("deck16");
        let game = game(&folder);
        let error = remove_with(&game, &data, false, &env(&folder)).unwrap_err();
        assert_eq!(error.code(), "not-installed-by-deck16");
        assert!(game.place.executable.is_file());
        // Nor with a record that names another program.
        let mut other = Record {
            game: "game".into(),
            program: folder.join("home/Applications/Other.app"),
            started: 0,
            done: u64::MAX / 2,
        };
        keep(&data, &other);
        assert!(remove_with(&game, &data, false, &env(&folder)).is_err());
        // And never the home directory, whatever the record says.
        other.program = folder.join("home");
        keep(&data, &other);
        let mut wrong = game.clone();
        wrong.place.install_dir = folder.join("home");
        wrong.place.executable = folder.join("home/Game");
        wrong.place.data_dir = folder.join("home");
        assert!(remove_with(&wrong, &data, false, &env(&folder)).is_err());
        assert!(game.place.executable.is_file());
    }

    #[cfg(windows)]
    #[test]
    fn a_game_with_an_open_file_stays_whole() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("DM-One.unr");
        fs::write(&file, "a map").unwrap();
        assert!(!in_use(&file));
        // As a program does that only reads it.
        let open = fs::OpenOptions::new().read(true).share_mode(1).open(&file);
        assert!(in_use(&file));
        drop(open);
        assert!(!in_use(&file));
        assert!(file.is_file());
        // And as a program does with the folder it works in.
        assert!(!in_use(dir.path()));
        let open = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .custom_flags(0x0200_0000)
            .open(dir.path());
        assert!(in_use(dir.path()));
        drop(open);
        assert!(!in_use(dir.path()));
    }

    #[test]
    fn the_settings_and_what_came_later_can_stay() {
        let dir = tempfile::tempdir().unwrap();
        let folder = fs::canonicalize(dir.path()).unwrap();
        let data = folder.join("deck16");
        let started = SystemTime::now();
        let game = game(&folder);
        let maps = game.place.data_dir.join("Maps");
        let old = maps.join("DM-One.unr");
        assert!(
            created(&old).is_some(),
            "this file system keeps no time of creation"
        );
        // An installation of long ago: the map came later, so it is the user's.
        note(&data, &game, started);
        let mut record = record(&data, "game").unwrap();
        record.started -= 1000;
        record.done = record.started + 100;
        keep(&data, &record);
        let freed = remove_with(&game, &data, true, &env(&folder)).unwrap();
        assert_eq!(freed, "program".len() as u64);
        assert!(old.is_file());
        assert!(!folder.join("home/Applications/Game.app").exists());
        // Installed just now: the map of the game goes, the rest stays.
        let game = super::tests::game(&folder);
        note(&data, &game, started);
        let freed = remove_with(&game, &data, true, &env(&folder)).unwrap();
        assert_eq!(
            freed,
            "program".len() as u64 + "a map of the game".len() as u64
        );
        assert!(!old.exists() && !maps.exists());
        assert!(!folder.join("home/Applications/Game.app").exists());
        assert!(game.place.data_dir.join("System/Game.ini").is_file());
        assert!(game.place.data_dir.join("Save/Slot1.usa").is_file());
    }

    #[test]
    fn everything_can_go() {
        let dir = tempfile::tempdir().unwrap();
        let folder = fs::canonicalize(dir.path()).unwrap();
        let data = folder.join("deck16");
        let game = game(&folder);
        note(&data, &game, SystemTime::now());
        // What the copy it is started from holds of its own goes too, and counts.
        let copy = crate::early_pads::copy_of("game", &data);
        let kept = copy.join("Game.app/Contents/Resources/Cache.bin");
        fs::create_dir_all(kept.parent().unwrap()).unwrap();
        fs::write(&kept, [7; 5000]).unwrap();
        let files = [&game.place.data_dir, &program_of(&game.place)].map(|place| files_in(place));
        let whole: u64 = files.iter().map(|files| size_of(files)).sum();
        let freed = remove_with(&game, &data, false, &env(&folder)).unwrap();
        assert_eq!(freed, whole + 5000);
        assert!(!copy.exists());
        assert!(!game.place.data_dir.exists());
        assert!(!folder.join("home/Applications/Game.app").exists());
        assert!(folder.join("home/Applications").is_dir());
        assert!(record(&data, "game").is_none());
    }

    #[test]
    fn what_a_game_keeps_in_the_documents_belongs_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let documents = dir.path().to_path_buf();
        let of = |game: &str| in_documents(game, vec![documents.clone()]);
        assert!(of("ut3").is_empty());
        let own = documents.join("My Games").join("Unreal Tournament 3");
        fs::create_dir_all(&own).unwrap();
        fs::create_dir_all(documents.join("My Games/Another Game")).unwrap();
        assert_eq!(of("ut3"), Vec::from([own]));
        assert!(of("ut4").is_empty() && of("ut99").is_empty());
    }

    #[test]
    fn both_halves_of_a_game_belong_to_it() {
        let games = Path::new("/Deck16/Games");
        let of = |program: &str| whole(&games.join(program), games);
        assert_eq!(of("Unreal2/singleplayer"), Some(games.join("Unreal2")));
        assert_eq!(of("UT2003"), Some(games.join("UT2003")));
        let games_of_gog = Path::new("/Deck16/windows/unreal2/drive_c").join(gog::GAMES);
        let half = games_of_gog.join("Unreal 2/singleplayer");
        let found = half.ancestors().find(|at| at.ends_with(gog::GAMES));
        assert_eq!(found, Some(games_of_gog.as_path()));
        assert_eq!(
            whole(&half, &games_of_gog),
            Some(games_of_gog.join("Unreal 2"))
        );
        assert_eq!(whole(games, games), None);
        assert_eq!(whole(Path::new("/Games/UT2003"), games), None);
    }

    #[test]
    fn what_is_a_setting() {
        for (file, setting) in [
            ("System/UT2004.ini", true),
            ("System/CDkey", true),
            ("Save/Slot0.usa", true),
            ("Cache/abc.uxx", true),
            ("Maps/DM-Deck17.ut2", false),
            ("System/Core.u", false),
        ] {
            assert_eq!(is_setting(Path::new(file)), setting, "{file}");
        }
    }
}
