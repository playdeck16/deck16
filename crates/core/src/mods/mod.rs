// SPDX-License-Identifier: GPL-3.0-only

//! Maps, mutators, skins and whole mods: fetched from the Unreal Archive
//! or, for the Unreal Tournament of 2014, from UT Custom Content, kept in a library of Deck16's own, and switched on and off from there.
//!
//! A mod never lives in the game. It lies whole in Deck16's folder, and
//! being "on" means that a copy of its files is where the game looks for
//! them. Three rules keep the game as it is:
//!
//! * A file that is in the game already is never replaced, whoever put it
//!   there. The mod then works with the one that is there.
//! * Switching off takes away exactly what switching on brought, and only
//!   while it is still the same file. Settings the user changed in the file
//!   of a mod go back into the library with it.
//! * Two mods that bring different files under one name are not on together.
//!   If the files are the same, both use one, and it goes with the last.
//!
//! Only what the engine itself reads is taken from a download (packages,
//! maps, sounds, music, their texts and settings). Programs and libraries
//! for an operating system stay out. The few plugins for the Unreal Tournament
//! of 2014 that Deck16 names itself are the exception, see [`plugin`].

pub mod archive;
mod bonus;
pub mod index;
mod later;
mod newer;
mod own;
pub(crate) mod package;
mod plugin;
mod sort;
pub(crate) mod stock;
pub(crate) mod told;
pub mod umod;
mod utcc;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use aws_lc_rs::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY};
use md5::Md5;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::extract::program::{self, Kinds};
use crate::extract::{extract_archive_watched, hex, list_archive, ExtractError, ExtractLimits};
use crate::install::download::{read_aside, PATIENCE};
use crate::install::{Cancel, DOWNLOADS_DIR_NAME};
use crate::online;
use crate::play::{self, Installed, Place};
use crate::quick::{self, Beginning, QuickStart};
use crate::tidy;
use crate::web::{self, WebError};

pub use archive::{Details, Entry, Found, Kind, Wish};

/// Directory of the library inside the Deck16 data directory.
pub const DIR_NAME: &str = "mods";
const FILE: &str = "library.json";
/// Where the stories of several levels begin, so that no level has to be read
/// for it twice. Without the file they are read once more.
const BEGINNINGS: &str = "beginnings.json";
/// By mod: how large it is, and its first level.
type Beginnings = BTreeMap<String, (u64, Option<String>)>;
const README: &str = "readme.txt";
/// Where a mod is unpacked in the folder of the work.
const UNPACKED: &str = "unpacked";
/// How deep packages in packages are opened.
const ROUNDS: usize = 3;

/// No single mod is larger than this unpacked; the largest have about two.
const LIMITS: ExtractLimits = ExtractLimits {
    max_total_bytes: 8 * 1024 * 1024 * 1024,
    max_entries: 20_000,
};
/// How much larger than announced a download may be. The archive rounds.
const ROUNDED: u64 = 8 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ModError {
    #[error("there are no mods for {0}")]
    NoShelf(String),
    #[error("{0} is not something the archive has")]
    Unknown(String),
    #[error("the answer of the archive cannot be read: {0}")]
    Unreadable(&'static str),
    #[error("the archive has no file for this")]
    NoFile,
    #[error("the file is not the one the archive names")]
    WrongFile,
    #[error("there is nothing in {0} that the game could use")]
    Nothing(String),
    #[error("{0} is running")]
    Running(String),
    #[error("cancelled")]
    Cancelled,
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Web(#[from] WebError),
    #[error(transparent)]
    Extract(#[from] ExtractError),
}

impl ModError {
    /// Every code this type can report by itself; the ones of
    /// [`ExtractError`] and [`WebError`] come on top, and the one for
    /// something cancelled is that of an installation.
    pub const CODES: &'static [&'static str] = &[
        "mods-not-for-this-game",
        "mod-unknown",
        "mod-archive-unreadable",
        "mod-without-file",
        "mod-download-damaged",
        "mod-empty",
        "mod-game-running",
        "mod-not-written",
    ];

    /// Stable identifier of the failure.
    pub fn code(&self) -> &'static str {
        match self {
            ModError::NoShelf(_) => "mods-not-for-this-game",
            ModError::Unknown(_) => "mod-unknown",
            ModError::Unreadable(_) => "mod-archive-unreadable",
            ModError::NoFile => "mod-without-file",
            ModError::WrongFile => "mod-download-damaged",
            ModError::Nothing(_) => "mod-empty",
            ModError::Running(_) => "mod-game-running",
            ModError::Cancelled => "install-cancelled",
            ModError::Write { .. } => "mod-not-written",
            ModError::Web(error) => error.code(),
            ModError::Extract(error) => error.code(),
        }
    }
}

fn write_error(path: &Path) -> impl Fn(io::Error) -> ModError + '_ {
    move |source| match source.kind() {
        // It was cancelled while it waited, see `patient`.
        io::ErrorKind::Interrupted => ModError::Cancelled,
        _ => ModError::Write {
            path: path.to_owned(),
            source,
        },
    }
}

/// Where a file of a mod stands right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Standing {
    /// Only in the library.
    #[default]
    Away,
    /// Deck16 put it into the game for this mod.
    Placed,
    /// Another mod brought the same one.
    Shared,
    /// The game had the same one already.
    Same,
    /// The game has another one under this name, and keeps it.
    Other,
}

/// A file of a mod, and the folder of the game it is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Piece {
    folder: String,
    name: String,
    size: u64,
    sha256: String,
    #[serde(default)]
    standing: Standing,
}

impl Piece {
    /// The engines do not tell apart large and small letters.
    fn key(&self) -> Key {
        key(&self.folder, &self.name)
    }

    fn path(&self) -> PathBuf {
        Path::new(&self.folder).join(&self.name)
    }

    /// The file of settings a user may change by hand or in the game.
    fn is_settings(&self) -> bool {
        self.name.to_ascii_lowercase().ends_with(".ini")
    }
}

type Key = (String, String);

fn key(folder: &str, name: &str) -> Key {
    (folder.to_lowercase(), name.to_lowercase())
}

/// Where a file of a game lies, as its folders and itself are written there.
/// The engines find it however that is, but the disks of Linux tell large and
/// small letters apart: a second file, or a second folder, would come of it.
fn lying(root: &Path, path: &Path) -> PathBuf {
    if !cfg!(target_os = "linux") {
        return root.join(path);
    }
    path.iter().fold(root.to_owned(), |at, name| {
        let exact = at.join(name);
        if exact.symlink_metadata().is_ok() {
            return exact;
        }
        let mut there = fs::read_dir(&at).into_iter().flatten().flatten();
        there
            .find(|entry| entry.file_name().eq_ignore_ascii_case(name))
            .map_or(exact, |entry| entry.path())
    })
}

/// A mod in the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Owned {
    /// The SHA-1 of its download, as the archive names it.
    id: String,
    game: String,
    #[serde(flatten)]
    entry: Entry,
    /// The name of the file it came as.
    file: String,
    on: bool,
    pieces: Vec<Piece>,
    /// Packages it says it needs and did not bring.
    #[serde(default)]
    needs: Vec<String>,
    /// Programs and libraries in the download that were left out.
    #[serde(default)]
    programs: Vec<String>,
    /// The folder of a mod that is started as a game of its own.
    #[serde(default)]
    start: Option<String>,
    /// Its maps, where the names of its files do not say: as the game calls
    /// them, with the folder in its package.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    maps: Vec<String>,
    /// The lists the game may write for its files, that were not there when
    /// it was switched on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    written: Vec<String>,
}

const SYSTEM: &str = "System";

impl Owned {
    /// Its maps, by the names the game starts them with.
    fn map_names(&self) -> Vec<String> {
        if !self.maps.is_empty() {
            let last = |map: &String| map.rsplit('/').next().unwrap_or(map).to_owned();
            return self.maps.iter().map(last).collect();
        }
        if self.game == later::UT3 {
            return later::maps_in_ut3(self.pieces.iter().map(|piece| piece.name.as_str()));
        }
        let maps = self.pieces.iter().filter(|one| one.folder == sort::MAPS);
        let names = maps.filter_map(|piece| Some(piece.name.rsplit_once('.')?.0.to_owned()));
        sort::to_play(names.collect())
    }

    /// The names of its files beside the programs of the game.
    fn in_system(&self) -> Vec<&str> {
        let there = |piece: &&Piece| piece.folder.eq_ignore_ascii_case(SYSTEM);
        let pieces = self.pieces.iter().filter(there);
        pieces.map(|piece| piece.name.as_str()).collect()
    }

    /// The lists the game writes for the files of a mod, one for each:
    /// `DB-Cube.ucl` for `DB-Cube.ut2`. It writes them anew whenever they are
    /// missing.
    fn lists(&self) -> Vec<String> {
        let names = self.pieces.iter().map(|piece| piece.name.as_str());
        let stems = names.filter_map(|name| Some(name.rsplit_once('.')?.0));
        stems.map(|stem| format!("{stem}.ucl")).collect()
    }
}

/// Several mods under one name, to be switched on together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Set {
    pub game: String,
    pub name: String,
    pub mods: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Library {
    #[serde(default)]
    mods: Vec<Owned>,
    #[serde(default)]
    sets: Vec<Set>,
}

/// A mod as an interface shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub id: String,
    pub game: String,
    #[serde(flatten)]
    pub entry: Entry,
    pub file: String,
    pub on: bool,
    /// Bytes it takes in the library.
    pub size: u64,
    /// How many files of it go to which folder of the game.
    pub folders: BTreeMap<String, u32>,
    /// Its maps, by the names the game starts them with.
    pub maps: Vec<String>,
    /// The map a story of several begins on.
    pub begins: Option<String>,
    /// Files it does without, because the game keeps its own.
    pub kept: Vec<String>,
    /// Packages that are neither in the game nor in a mod that is on.
    pub needs: Vec<String>,
    pub programs: Vec<String>,
    /// It is started as a game of its own, see [`Mods::start`].
    pub own_start: bool,
    /// On, but not all of its files are in the game any more.
    pub broken: bool,
    pub readme: bool,
}

/// Two mods that cannot be on together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Conflict {
    /// The one that is on.
    pub id: String,
    pub name: String,
    /// What both bring.
    pub files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    pub mods: Vec<Shown>,
    pub sets: Vec<Set>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    /// Asking the archive where the file is.
    Ask,
    Load,
    Unpack,
    Place,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub step: Step,
    pub done: u64,
    /// 0 if it cannot be told.
    pub total: u64,
}

/// What the user wants to have.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Order {
    pub entry: Entry,
    /// Which of its downloads, by SHA-1. The best one if not said.
    #[serde(default)]
    pub sha1: Option<String>,
}

/// What came of switching something on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Outcome {
    /// The mod it is about.
    pub id: String,
    /// Not empty: it is still off, because of these.
    pub conflicts: Vec<Conflict>,
}

/// How a mod is started that is a game of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnStart {
    pub arguments: Vec<String>,
    /// Where it keeps its settings. They may not be there yet.
    pub settings: PathBuf,
    /// Its settings are those of the game and a few of its own. The game's
    /// have to be ready first, and [`Mods::start`] asked once more then.
    pub follows: bool,
}

impl Outcome {
    /// Nothing stands against it.
    pub fn of(id: &str) -> Self {
        Outcome {
            id: id.to_owned(),
            conflicts: Vec::new(),
        }
    }
}

/// How the page of a mod begins that came from the user: it has none.
pub const OWN_PAGE: &str = "own/";

/// A mod the user has as files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Own {
    /// The game it looks like it is for.
    pub game: String,
    pub name: String,
    /// One archive or package with all its parts, or files as they lie there.
    pub files: Vec<PathBuf>,
    pub packed: bool,
    /// The folders the user dropped them in. Below these the files keep
    /// their places, which say where the later games want them.
    pub folders: Vec<PathBuf>,
    /// Its files prove the game: the index is not asked for that.
    pub sure: bool,
}

/// What became of a mod the user brought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub id: String,
    pub game: String,
    /// It was not in the library before.
    pub fresh: bool,
}

impl Own {
    /// Where one of the files lies in what the user dropped.
    fn place_of(&self, file: &Path) -> PathBuf {
        let mut around = self.folders.iter().filter_map(|folder| folder.parent());
        let place = around.find_map(|around| file.strip_prefix(around).ok());
        place.map_or_else(
            || PathBuf::from(file.file_name().unwrap_or_default()),
            Path::to_owned,
        )
    }

    fn size(&self) -> u64 {
        let size = |file: &PathBuf| fs::metadata(file).map_or(0, |file| file.len());
        self.files.iter().map(size).sum()
    }

    /// The SHA-1 of the archive, as the Unreal Archive names it too; for
    /// files, of their names and contents.
    fn id(&self, go_on: &mut dyn FnMut() -> bool) -> Result<String, ModError> {
        let mut hasher = Context::new(&SHA1_FOR_LEGACY_USE_ONLY);
        let mut files: Vec<&PathBuf> = self.files.iter().collect();
        if !self.packed {
            files.sort_by_key(|file| file.file_name().map(ToOwned::to_owned));
        }
        for path in files {
            if !self.packed {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                hasher.update(name.to_lowercase().as_bytes());
                hasher.update(&[0]);
            }
            let unreadable = write_error(path);
            let mut file = fs::File::open(path).map_err(&unreadable)?;
            let mut chunk = vec![0; 1024 * 1024];
            loop {
                if !go_on() {
                    return Err(ModError::Cancelled);
                }
                match file.read(&mut chunk).map_err(&unreadable)? {
                    0 => break,
                    read => hasher.update(&chunk[..read]),
                }
            }
        }
        Ok(hex(hasher.finish().as_ref()))
    }
}

/// What the index says of a mod the user brought, for the game it goes to:
/// its own one if the files prove that, else the one named there. Nothing
/// where that one is not on this machine.
fn of_index(entry: Option<Entry>, own: &Own, games: &[&str]) -> Option<Entry> {
    let mut entry = entry?;
    if own.sure && games.contains(&own.game.as_str()) {
        entry.game = Some(own.game.clone());
    }
    let here = entry.game.as_deref();
    here.is_some_and(|game| games.contains(&game))
        .then_some(entry)
}

/// The game the index has this very archive or package for, by its sum.
/// The whole file is read for that, a megabyte at a time.
pub fn known_game(archive: &Path, go_on: &mut dyn FnMut() -> bool) -> Option<String> {
    if !index::here() {
        return None;
    }
    let own = Own {
        game: String::new(),
        name: String::new(),
        files: vec![archive.to_owned()],
        packed: true,
        folders: Vec::new(),
        sure: false,
    };
    index::by_sum(&own.id(go_on).ok()?)?.game
}

/// Whether Deck16 can handle mods for a game.
pub fn possible(game: &str) -> bool {
    archive::shelf(game).is_some() || utcc::knows(game)
}

/// Searches the local index if there is one, else the Unreal Archive. An
/// empty game searches all of them, which only the index can.
pub fn search(wish: &Wish) -> Result<Found, ModError> {
    if index::here() {
        return index::search(wish);
    }
    if utcc::knows(&wish.game) {
        return utcc::search(wish);
    }
    archive::search(wish)
}

/// What came to the archive last, for one game.
pub fn news(game: &str) -> Result<Vec<Entry>, ModError> {
    if utcc::knows(game) {
        return utcc::news();
    }
    archive::news(game)
}

pub fn details(page: &str) -> Result<Details, ModError> {
    if utcc::number(page).is_some() {
        return utcc::details(page);
    }
    plugin::details(page)
        .or_else(|| bonus::details(page))
        .map_or_else(|| archive::details(page), Ok)
}

/// The mods that bring these packages.
pub fn bringing(game: &str, packages: &[String]) -> Vec<index::Bringer> {
    let mut all = bonus::bringing(game, packages);
    let known = |package: &String| all.iter().any(|one| one.packages.contains(package));
    let rest: Vec<String> = packages.iter().filter(|one| !known(one)).cloned().collect();
    all.extend(index::bringing(game, &rest));
    all
}

/// Something a server plays with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ForServer {
    pub name: String,
    pub map: bool,
    pub there: bool,
    /// Where it can be had, if it is not there.
    pub from: Option<index::Bringer>,
}

/// The library.
#[derive(Debug)]
pub struct Mods {
    data_dir: PathBuf,
    folder: PathBuf,
    /// One change at a time: each reads the list, changes it and writes it
    /// again. Held for a short while only, never during a download.
    changing: Mutex<()>,
}

impl Mods {
    pub fn new(data_dir: &Path) -> Self {
        Mods {
            data_dir: data_dir.to_owned(),
            folder: data_dir.join(DIR_NAME),
            changing: Mutex::default(),
        }
    }

    fn change(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn load(&self) -> Library {
        // By way of a value: versions before 2026-12-19 could write the game
        // of a mod twice, which a value forgives and a library does not.
        fs::read(self.folder.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default()
    }

    fn save(&self, library: &Library) -> Result<(), ModError> {
        let file = self.folder.join(FILE);
        let failed = write_error(&file);
        let text = serde_json::to_vec_pretty(library).expect("a library can be written down");
        fs::create_dir_all(&self.folder).map_err(&failed)?;
        let half = file.with_extension("half");
        fs::write(&half, text)
            .and_then(|()| crate::patient::rename(&half, &file))
            .map_err(&failed)
    }

    /// Takes what the game has out of what a mod needs.
    pub fn leave_out_what_is_there(&self, installed: &Installed, details: &mut Details) {
        if details.downloads.iter().all(|one| one.needs.is_empty()) {
            return;
        }
        let there = Contents::of(&installed.game, &installed.place, &self.load().mods);
        for download in &mut details.downloads {
            download.needs.retain(|package| !there.has(package));
        }
    }

    /// What a server plays with, and whether the game has it: its map, and
    /// those of its mutators that go by the name of a package. A server
    /// tells no more than names, so what it sends itself on joining counts.
    pub fn for_server(
        &self,
        installed: &Installed,
        map: &str,
        mutators: &[String],
    ) -> Vec<ForServer> {
        let there = Contents::of(&installed.game, &installed.place, &self.load().mods);
        let map = map.rsplit_once('.').map_or(map, |(stem, ending)| {
            let known = ["unr", "ut2", "ut3"];
            if known.iter().any(|one| ending.eq_ignore_ascii_case(one)) {
                stem
            } else {
                map
            }
        });
        let mut all = Vec::new();
        if !map.is_empty() {
            let has = there.has(map);
            let lookup = || {
                index::map_named(&installed.game, map).or_else(|| {
                    index::bringing(&installed.game, &[map.to_owned()])
                        .into_iter()
                        .next()
                })
            };
            all.push(ForServer {
                name: map.to_owned(),
                map: true,
                there: has,
                from: if has { None } else { lookup() },
            });
        }
        for mutator in mutators.iter().take(24) {
            let package = mutator.split_once('.').map_or(&**mutator, |(own, _)| own);
            let package = package.replace(' ', "");
            let has = there.has(&package);
            let from = match has {
                true => None,
                false => bringing(&installed.game, &[package]).into_iter().next(),
            };
            // One that is only called differently is no gap to speak of.
            if has || from.is_some() {
                all.push(ForServer {
                    name: mutator.clone(),
                    map: false,
                    there: has,
                    from,
                });
            }
        }
        all
    }

    /// Where a story of several levels begins, by what the levels say. Asked
    /// for with every look at the library, so it is only read once and kept.
    fn beginning(&self, owned: &Owned) -> Option<String> {
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let maps = owned.map_names();
        if maps.len() < 2 || maps.iter().any(|map| quick::for_a_match(&owned.game, map)) {
            return None;
        }
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let file = self.folder.join(BEGINNINGS);
        let mut known: Beginnings = fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let size = owned.pieces.iter().map(|piece| piece.size).sum();
        if let Some((_, begins)) = known.get(&owned.id).filter(|(then, _)| *then == size) {
            return begins.clone();
        }
        let ways = maps.iter().map(|map| {
            let piece = owned.pieces.iter().find(|piece| {
                piece.folder == sort::MAPS
                    && piece
                        .name
                        .rsplit_once('.')
                        .is_some_and(|(stem, _)| stem == map)
            })?;
            let file = self.folder.join(&owned.id).join(piece.path());
            package::leads_to(&file, &maps).ok()
        });
        let ways: Vec<_> = ways.map(Option::unwrap_or_default).collect();
        let begins = sort::beginning(&ways).map(|at| maps[at].clone());
        known.insert(owned.id.clone(), (size, begins.clone()));
        // Where it cannot be written, the next start reads the levels again.
        let _ = serde_json::to_vec(&known).map(|text| fs::write(&file, text));
        begins
    }

    /// Everything in the library. `games` are the ones on this machine.
    pub fn view(&self, games: &[Installed]) -> View {
        let Library { mods, sets } = self.load();
        let there: HashMap<&str, Contents> = games
            .iter()
            .filter(|game| mods.iter().any(|owned| owned.game == game.game))
            .map(|game| {
                (
                    game.game.as_str(),
                    Contents::of(&game.game, &game.place, &mods),
                )
            })
            .collect();
        let shown = mods.iter().map(|owned| {
            let contents = there.get(owned.game.as_str());
            let mut folders = BTreeMap::new();
            for piece in &owned.pieces {
                *folders.entry(piece.folder.clone()).or_default() += 1;
            }
            let stands =
                |piece: &&Piece| contents.is_some_and(|contents| contents.find(piece).is_some());
            Shown {
                id: owned.id.clone(),
                game: owned.game.clone(),
                entry: owned.entry.clone(),
                file: owned.file.clone(),
                on: owned.on,
                size: owned.pieces.iter().map(|piece| piece.size).sum(),
                folders,
                maps: owned.map_names(),
                begins: self.beginning(owned),
                kept: owned
                    .pieces
                    .iter()
                    .filter(|piece| piece.standing == Standing::Other)
                    .map(|piece| piece.name.clone())
                    .collect(),
                needs: owned
                    .needs
                    .iter()
                    .filter(|package| contents.is_some_and(|contents| !contents.has(package)))
                    .cloned()
                    .collect(),
                programs: owned.programs.clone(),
                own_start: owned.start.is_some() || self.own_settings(owned).is_some(),
                broken: owned.on && !owned.pieces.iter().all(|piece| stands(&piece)),
                readme: self.folder.join(&owned.id).join(README).is_file(),
            }
        });
        View {
            mods: shown.collect(),
            sets,
        }
    }

    /// What the game has to be told to start a mod that is one of its own.
    /// Nothing for one that is off or no game of its own.
    pub fn start(&self, id: &str, place: &Place) -> io::Result<Option<OwnStart>> {
        self.gather(id, place).map_err(io::Error::other)?;
        let mods = self.load().mods;
        let Some(owned) = mods.into_iter().find(|owned| owned.id == id && owned.on) else {
            return Ok(None);
        };
        if let Some(name) = self.own_settings(&owned) {
            let kept = self.folder.join(id).join(SYSTEM);
            let (arguments, settings) = own::prepare(place, name, &owned.in_system(), &kept)?;
            return Ok(Some(OwnStart {
                arguments,
                settings,
                follows: own::follows(&owned.game),
            }));
        }
        Ok(owned.start.map(|folder| OwnStart {
            settings: place
                .data_dir
                .join(&folder)
                .join("System")
                .join(format!("{folder}.ini")),
            arguments: vec![format!("-mod={folder}")],
            follows: false,
        }))
    }

    /// Brings a mod with a folder of its own together there that an earlier
    /// Deck16 spread over the folders of the game. Where both have a file of
    /// one name the game's would be taken, and the mod shows nothing.
    fn gather(&self, id: &str, place: &Place) -> Result<(), ModError> {
        let _change = self.change();
        let mut library = self.load();
        let Some(at) = library.mods.iter().position(|owned| owned.id == id) else {
            return Ok(());
        };
        let owned = &library.mods[at];
        let system = self.folder.join(id).join(SYSTEM);
        let folder = (owned.start.is_none())
            .then(|| own::folder_of(self.own_settings(owned)?, &owned.game, &system))
            .flatten();
        let Some(folder) = folder else {
            return Ok(());
        };
        if play::is_running(&place.executable) {
            return Err(ModError::Running(owned.game.clone()));
        }
        let was_on = owned.on;
        self.off(&mut library, place, id)?;
        let root = self.folder.join(id);
        let owned = &mut library.mods[at];
        for piece in &mut owned.pieces {
            let Some(within) = sort::within(&folder, &piece.folder) else {
                continue;
            };
            let from = root.join(piece.path());
            let to = root.join(&within).join(&piece.name);
            let failed = write_error(&to);
            fs::create_dir_all(root.join(&within)).map_err(&failed)?;
            // Killed in between, the next start finds it there already.
            if from.is_file() {
                crate::patient::rename(&from, &to).map_err(&failed)?;
            }
            piece.folder = within;
        }
        owned.start = Some(folder);
        self.save(&library)?;
        for folder in sort::FOLDERS {
            crate::remove::remove_empty_folders(&root.join(folder));
        }
        if was_on {
            self.on(&mut library, place, id)?;
        }
        Ok(())
    }

    /// The packages a start would look for in vain: those that the map, the
    /// mod with this name in the library, the kind of match and the mutators
    /// name, and what of other mods these need in turn. A start in the menu
    /// of the game can come to anything that is on, except for the mods that
    /// are games of their own. For the game of 2014 they are the packages in
    /// its files, by where they lie in the game (`/Game/Maps/DM-New`).
    pub fn lacks(
        &self,
        installed: &Installed,
        id: Option<&str>,
        first: Option<&Beginning>,
    ) -> Vec<String> {
        let mods = self.load().mods;
        let there = There::of(installed, &mods);
        let mut wanted: Vec<String> = Vec::new();
        let mut lacks: Vec<String> = Vec::new();
        for owned in &there.on {
            let has_map = first.is_some_and(|first| {
                let mut maps = owned.map_names().into_iter();
                maps.any(|one| one.eq_ignore_ascii_case(&first.map))
            });
            let is_own = owned.start.is_some() || self.own_settings(owned).is_some();
            let in_menu = id.is_none() && first.is_none() && !is_own;
            if has_map || in_menu || id == Some(owned.id.as_str()) {
                if installed.game == later::UT4 {
                    let of = self.needs_in_paks(owned).into_iter();
                    lacks.extend(of.filter(|need| !there.contents.has(need)));
                    continue;
                }
                let code = owned.pieces.iter().filter(|piece| {
                    let name = piece.name.to_lowercase();
                    name.ends_with(".u")
                });
                wanted.extend(code.filter_map(|piece| package_in(&piece.name)));
            }
        }
        if let Some(first) = first {
            wanted.push(first.map.to_lowercase());
            wanted.extend(quick::packages_for(installed, &self.data_dir, first));
        }
        if installed.game == later::UT4 {
            lacks.sort_by_key(|one| one.to_lowercase());
            lacks.dedup_by(|one, other| one.eq_ignore_ascii_case(other));
            return lacks;
        }
        there.lacking(wanted)
    }

    /// The packages the files of a mod for the game of 2014 need, read from
    /// the copy in the library.
    fn needs_in_paks(&self, owned: &Owned) -> Vec<String> {
        let folder = self.folder.join(&owned.id);
        let files = owned.pieces.iter().map(|piece| sort::Sorted {
            from: folder.join(&piece.folder).join(&piece.name),
            folder: piece.folder.clone(),
            name: piece.name.clone(),
        });
        needs_of(&files.collect::<Vec<_>>()).unwrap_or_default()
    }

    /// Leaves the mutators chosen in the game that lack something out of a
    /// start in its menu: a match begun there would end with an error or have
    /// no weapons lying about.
    /// Answers with their names; [`quick::put_back`] puts them back.
    pub fn set_broken_aside(&self, installed: &Installed) -> io::Result<Vec<String>> {
        if later::is(&installed.game) {
            return Ok(Vec::new());
        }
        let chosen = quick::chosen_packages(installed, &self.data_dir);
        if chosen.is_empty() {
            return Ok(Vec::new());
        }
        let mods = self.load().mods;
        let there = There::of(installed, &mods);
        let lacks = |package: &String| !there.lacking(vec![package.clone()]).is_empty();
        let broken: Vec<String> = chosen.into_iter().filter(lacks).collect();
        quick::set_aside(installed, &self.data_dir, &broken)
    }

    /// Gets a game ready to begin on a map, or in its menu as always. What
    /// it has to be told for that, if anything: the game of 2014 takes no
    /// map from its command line, only from its settings.
    pub fn begin_on(&self, installed: &Installed, first: Option<&Beginning>) -> Option<String> {
        let data = self.folder.parent().unwrap_or(&self.folder);
        let options = first.and_then(|first| quick::begin(installed, data, first));
        if installed.game != later::UT4 {
            return Some(first?.map.clone() + &options?);
        }
        let whole = first.and_then(|first| self.whole_map(installed, &first.map));
        online::begin_on(
            &installed.place,
            whole.as_deref(),
            options.as_deref().unwrap_or_default(),
        );
        None
    }

    /// What a match with bots can be started with.
    pub fn quick_start(&self, installed: &Installed) -> Option<QuickStart> {
        let data = self.folder.parent().unwrap_or(&self.folder);
        quick::look(installed, data, &self.maps(installed))
    }

    /// The maps of a game: its own and those of mods that are on.
    fn maps(&self, installed: &Installed) -> Vec<String> {
        let place = &installed.place;
        let mut maps = match installed.game.as_str() {
            later::UT4 => later::own_maps(place)
                .iter()
                .filter_map(|whole| whole.rsplit('/').next())
                .filter(|map| !later::UNFINISHED.contains(map))
                .map(str::to_owned)
                .collect(),
            game => {
                // On Linux the maps of the game lie with its program, and only
                // what came later with the user's own files.
                let folders = match game {
                    "ut3" => vec![place.install_dir.clone()],
                    _ => [&place.data_dir, &place.install_dir]
                        .map(|root| root.join("Maps"))
                        .to_vec(),
                };
                let mut names = Vec::new();
                for folder in &folders {
                    sort::walk(folder, &mut |path| {
                        if let Some(name) = path.file_name() {
                            names.push(name.to_string_lossy().into_owned());
                        }
                    });
                }
                if game == "ut3" {
                    later::maps_in_ut3(names.iter().map(String::as_str))
                } else {
                    let stems = names.iter().filter_map(|name| name.rsplit_once('.'));
                    stems
                        .filter(|(_, end)| {
                            ["unr", "ut2"].iter().any(|e| end.eq_ignore_ascii_case(e))
                        })
                        .map(|(stem, _)| stem.to_owned())
                        .collect()
                }
            }
        };
        let mods = self.load().mods;
        let on = mods
            .iter()
            .filter(|owned| owned.on && owned.game == installed.game);
        maps.extend(on.flat_map(Owned::map_names));
        maps.sort_by_key(|map| map.to_lowercase());
        maps.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        maps
    }

    /// A map as the game of 2014 calls it: its own, or from a mod that is on.
    fn whole_map(&self, installed: &Installed, map: &str) -> Option<String> {
        let own = later::own_maps(&installed.place);
        if let Some(whole) = own.iter().find(|w| w.rsplit('/').next() == Some(map)) {
            return Some(whole.clone());
        }
        let mods = self.load().mods;
        let here = mods
            .iter()
            .filter(|owned| owned.on && owned.game == installed.game);
        let mut maps = here.flat_map(|owned| &owned.maps);
        let whole = maps.find(|whole| whole.rsplit('/').next() == Some(map))?;
        later::is_whole_map(whole).then(|| whole.clone())
    }

    /// The settings of a mod that bring up a menu of its own, see [`own`].
    fn own_settings<'a>(&self, owned: &'a Owned) -> Option<&'a str> {
        let folder = self.folder.join(&owned.id).join(SYSTEM);
        own::settings_among(&owned.game, &owned.in_system(), &folder)
    }

    /// What the makers wrote beside their mod.
    pub fn readme(&self, id: &str) -> Option<String> {
        let known = self.load().mods.iter().any(|owned| owned.id == id);
        known
            .then(|| fs::read_to_string(self.folder.join(id).join(README)).ok())
            .flatten()
    }

    /// Fetches a mod and puts it into the library. Changes nothing in the
    /// game; that is for [`Mods::switch`]. Answers with its name there.
    pub fn fetch(
        &self,
        game: &str,
        order: &Order,
        cancel: &Cancel,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<String, ModError> {
        if !possible(game) {
            return Err(ModError::NoShelf(game.to_owned()));
        }
        tell(Progress {
            step: Step::Ask,
            done: 0,
            total: 0,
        });
        let details = details(&order.entry.page)?;
        let download = match &order.sha1 {
            Some(sha1) => details.downloads.iter().find(|one| one.sha1 == *sha1),
            None => details.downloads.first(),
        }
        .ok_or(ModError::NoFile)?;
        if self.has(&download.sha1) {
            return Ok(download.sha1.clone());
        }
        let downloads = self.data_dir.join(DOWNLOADS_DIR_NAME);
        fs::create_dir_all(&downloads).map_err(write_error(&downloads))?;
        let file = downloads.join(format!("mod-{}.part", download.sha1));
        let loaded = load(
            download,
            &file,
            cancel,
            &|url| Ok(web::open(url, 0)?.0),
            tell,
        );
        let taken =
            loaded.and_then(|()| self.take_in(game, &order.entry, download, &file, cancel, tell));
        let _ = fs::remove_file(&file);
        taken.map(|()| download.sha1.clone())
    }

    /// Brings NetcodePlus up to date where it is in the library: a server
    /// lets nobody in with an older one. Answers with the name of the new
    /// version, if there was one.
    pub fn refresh(
        &self,
        installed: &Installed,
        cancel: &Cancel,
    ) -> Result<Option<String>, ModError> {
        let here = |library: Library| {
            let mut mods = library.mods.into_iter();
            mods.find(|one| one.game == later::UT4 && one.entry.page == plugin::NETCODE_PLUS)
        };
        let Some(old) = here(self.load()).filter(|_| installed.game == later::UT4) else {
            return Ok(None);
        };
        not_running(installed)?;
        let Some(now) = plugin::current() else {
            return Ok(None);
        };
        if plugin::version_of(&now.file) <= plugin::version_of(&old.file) {
            return Ok(None);
        }
        let order = Order {
            entry: old.entry.clone(),
            sha1: Some(now.sha1.clone()),
        };
        let id = self.fetch(&old.game, &order, cancel, &mut |_| ())?;
        // Only a whole new one takes the place of the old one.
        if old.on {
            self.switch(installed, &id, true, true)?;
        }
        self.remove(Some(installed), &old.id)?;
        Ok(Some(now.title))
    }

    /// Takes a mod of the user's own into the library: one archive or
    /// package, or files as they lie there. They stay as they are. Changes
    /// nothing in the game. `games` are the ones on this machine: what the
    /// index knows goes to the game it names there, if that one is here and
    /// the files do not prove another. What is in the library already stays
    /// with the game it is there for.
    pub fn bring(
        &self,
        own: &Own,
        games: &[&str],
        cancel: &Cancel,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<Taken, ModError> {
        let [first, ..] = own.files.as_slice() else {
            return Err(ModError::Nothing(own.name.clone()));
        };
        let id = own.id(&mut || !cancel.is_set())?;
        if let Some(there) = self.load().mods.into_iter().find(|owned| owned.id == id) {
            return Ok(Taken {
                id,
                game: there.game,
                fresh: false,
            });
        }
        let known = of_index(index::by_sum(&id), own, games);
        let game = known
            .as_ref()
            .and_then(|entry| entry.game.clone())
            .unwrap_or_else(|| own.game.clone());
        if !possible(&game) {
            return Err(ModError::NoShelf(game));
        }
        let work = Work::begin(&self.data_dir, &id)?;
        let unpacked = work.0.join(UNPACKED);
        let file = first.file_name().unwrap_or_default().to_string_lossy();
        let total = own.size();
        let mut watch = |done: u64| {
            tell(Progress {
                step: Step::Unpack,
                done: done.min(total),
                total,
            });
            !cancel.is_set()
        };
        if own.packed {
            let result = unpack(first, &file, &unpacked, &mut watch);
            if cancel.is_set() {
                return Err(ModError::Cancelled);
            }
            result?;
        } else {
            fs::create_dir_all(&unpacked).map_err(write_error(&unpacked))?;
            let mut done = 0;
            for from in &own.files {
                let to = unpacked.join(own.place_of(from));
                if let Some(folder) = to.parent() {
                    fs::create_dir_all(folder).map_err(write_error(folder))?;
                }
                done += fs::copy(from, &to).map_err(write_error(&to))?;
                if !watch(done) {
                    return Err(ModError::Cancelled);
                }
            }
        }
        let entry = known.unwrap_or_else(|| Entry {
            page: format!("{OWN_PAGE}{id}"),
            name: sort::title(&unpacked).unwrap_or_else(|| own.name.clone()),
            kind: sort::kind(&game, &unpacked),
            author: String::new(),
            date: String::new(),
            description: String::new(),
            picture: None,
            game: Some(game.clone()),
            link: None,
            source: None,
        });
        let download = archive::Download {
            title: entry.name.clone(),
            file: file.into_owned(),
            size: total,
            sha1: id.clone(),
            ..archive::Download::default()
        };
        self.lay_in(&game, &entry, &download, &work, cancel)?;
        Ok(Taken {
            id,
            game,
            fresh: true,
        })
    }

    fn has(&self, id: &str) -> bool {
        self.load().mods.iter().any(|owned| owned.id == id)
    }

    /// Unpacks a download and lays its files into the library.
    fn take_in(
        &self,
        game: &str,
        entry: &Entry,
        download: &archive::Download,
        file: &Path,
        cancel: &Cancel,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<(), ModError> {
        let work = Work::begin(&self.data_dir, &download.sha1)?;
        let total = fs::metadata(file).map_or(0, |file| file.len());
        let mut watch = |done| {
            tell(Progress {
                step: Step::Unpack,
                done,
                total,
            });
            !cancel.is_set()
        };
        let unpacked = work.0.join(UNPACKED);
        let result = unpack(file, &download.file, &unpacked, &mut watch);
        if cancel.is_set() {
            return Err(ModError::Cancelled);
        }
        result?;
        self.lay_in(game, entry, download, &work, cancel)
    }

    /// Lays what is unpacked in `work` into the library.
    fn lay_in(
        &self,
        game: &str,
        entry: &Entry,
        download: &archive::Download,
        work: &Work,
        cancel: &Cancel,
    ) -> Result<(), ModError> {
        let unpacked = work.0.join(UNPACKED);
        let sorted = if plugin::is(game, &entry.page) {
            plugin::sort(&entry.page, &unpacked)
        } else {
            sort::sort(game, &unpacked)
        };
        let sorted = sorted.map_err(write_error(&unpacked))?;
        if sorted.files.is_empty() {
            return Err(ModError::Nothing(download.file.clone()));
        }
        let mut maps = Vec::new();
        if game == later::UT4 {
            for file in &sorted.files {
                // One that cannot be read may still be of use to the game.
                maps.extend(later::maps_in_pak(&file.from).unwrap_or_default());
            }
        }
        // Its page says nothing for a setup, and a file of the user's has none.
        let needs = needs_of(&sorted.files).unwrap_or_else(|| download.needs.clone());
        let ready = work.0.join("ready");
        let mut pieces = Vec::new();
        for sort::Sorted { from, folder, name } in sorted.files {
            if cancel.is_set() {
                return Err(ModError::Cancelled);
            }
            let target = ready.join(&folder).join(&name);
            let failed = write_error(&target);
            fs::create_dir_all(ready.join(&folder)).map_err(&failed)?;
            let sha256 = sum(&from).map_err(&failed)?;
            let size = fs::metadata(&from).map_err(&failed)?.len();
            crate::patient::rename_unpacked(&from, &target).map_err(&failed)?;
            pieces.push(Piece {
                folder,
                name,
                size,
                sha256,
                standing: Standing::Away,
            });
        }
        if let Some(readme) = sorted.readme {
            let _ = fs::write(ready.join(README), readme);
        }
        let _change = self.change();
        if self.has(&download.sha1) {
            return Ok(());
        }
        let place = self.folder.join(&download.sha1);
        let failed = write_error(&place);
        fs::create_dir_all(&self.folder).map_err(&failed)?;
        if place.symlink_metadata().is_ok() {
            // Not in the list, so a killed run left it.
            fs::remove_dir_all(&place).map_err(&failed)?;
        }
        crate::patient::rename_unpacked(&ready, &place).map_err(&failed)?;
        let mut library = self.load();
        library.mods.push(Owned {
            id: download.sha1.clone(),
            game: game.to_owned(),
            // The game is said above, and one name must not be there twice.
            entry: Entry {
                game: None,
                ..entry.clone()
            },
            file: download.file.clone(),
            on: false,
            pieces,
            needs,
            programs: sorted.programs,
            start: sorted.start,
            maps,
            written: Vec::new(),
        });
        self.save(&library)
    }

    /// Switches a mod on or off. With `replace` the ones it cannot be on
    /// with go off; without it they are named and nothing changes.
    pub fn switch(
        &self,
        installed: &Installed,
        id: &str,
        on: bool,
        replace: bool,
    ) -> Result<Outcome, ModError> {
        not_running(installed)?;
        let _change = self.change();
        let mut library = self.load();
        if !library.mods.iter().any(|owned| owned.id == id) {
            return Err(ModError::Unknown(id.to_owned()));
        }
        if !on {
            self.off(&mut library, &installed.place, id)?;
            return Ok(Outcome::of(id));
        }
        // Whatever is missing comes back this way, too.
        self.off(&mut library, &installed.place, id)?;
        let conflicts = conflicts(&library, id);
        if !conflicts.is_empty() && !replace {
            return Ok(Outcome {
                id: id.to_owned(),
                conflicts,
            });
        }
        for conflict in conflicts {
            self.off(&mut library, &installed.place, &conflict.id)?;
        }
        self.on(&mut library, &installed.place, id)?;
        Ok(Outcome::of(id))
    }

    /// Removes a mod from the game and from the library.
    pub fn remove(&self, installed: Option<&Installed>, id: &str) -> Result<(), ModError> {
        let _change = self.change();
        let mut library = self.load();
        if let Some(installed) = installed {
            not_running(installed)?;
            self.off(&mut library, &installed.place, id)?;
            forget_own_folder(&library, &installed.place, id)?;
        }
        library.mods.retain(|owned| owned.id != id);
        for set in &mut library.sets {
            set.mods.retain(|one| one != id);
        }
        library.sets.retain(|set| !set.mods.is_empty());
        self.save(&library)?;
        let place = self.folder.join(id);
        if plain_id(id) && place.is_dir() {
            fs::remove_dir_all(&place).map_err(write_error(&place))?;
        }
        Ok(())
    }

    /// Switches off everything of a game, before the game itself goes.
    pub fn all_off(&self, installed: &Installed) -> Result<(), ModError> {
        let _change = self.change();
        let mut library = self.load();
        let on = ids(&library, &installed.game, |owned| owned.on);
        if !on.is_empty() {
            not_running(installed)?;
        }
        for id in on {
            self.off(&mut library, &installed.place, &id)?;
        }
        Ok(())
    }

    /// Remembers what is on right now under a name.
    pub fn keep_set(&self, game: &str, name: &str) -> Result<(), ModError> {
        let name: String = name.trim().chars().take(40).collect();
        let _change = self.change();
        let mut library = self.load();
        let mods = ids(&library, game, |owned| owned.on);
        library
            .sets
            .retain(|set| set.game != game || set.name != name);
        if !name.is_empty() && !mods.is_empty() {
            library.sets.push(Set {
                game: game.to_owned(),
                name,
                mods,
            });
        }
        self.save(&library)
    }

    pub fn drop_set(&self, game: &str, name: &str) -> Result<(), ModError> {
        let _change = self.change();
        let mut library = self.load();
        library
            .sets
            .retain(|set| set.game != game || set.name != name);
        self.save(&library)
    }

    /// Switches on what is in a set and off everything else. Without a name
    /// everything goes off: the game as it was.
    pub fn use_set(&self, installed: &Installed, name: Option<&str>) -> Result<(), ModError> {
        not_running(installed)?;
        let _change = self.change();
        let mut library = self.load();
        let game = &installed.game;
        let wanted = match name {
            None => Vec::new(),
            Some(name) => library
                .sets
                .iter()
                .find(|set| set.game == *game && set.name == name)
                .map(|set| set.mods.clone())
                .ok_or_else(|| ModError::Unknown(name.to_owned()))?,
        };
        for id in ids(&library, game, |owned| {
            owned.on && !wanted.contains(&owned.id)
        }) {
            self.off(&mut library, &installed.place, &id)?;
        }
        for id in ids(&library, game, |owned| {
            !owned.on && wanted.contains(&owned.id)
        }) {
            // They were on together once, so they do not collide.
            if conflicts(&library, &id).is_empty() {
                self.on(&mut library, &installed.place, &id)?;
            }
        }
        Ok(())
    }

    fn on(&self, library: &mut Library, place: &Place, id: &str) -> Result<(), ModError> {
        let Some(at) = library.mods.iter().position(|owned| owned.id == id) else {
            return Err(ModError::Unknown(id.to_owned()));
        };
        let contents = Contents::of(&library.mods[at].game, place, &library.mods);
        let root = later::root(&library.mods[at].game, place);
        let brought: HashSet<Key> = brought(library, &library.mods[at].game, id)
            .into_keys()
            .collect();
        let from = self.folder.join(id);
        let game = library.mods[at].game.clone();
        let target = |piece: &Piece| {
            let own = plugin::root(&game, place, &piece.folder);
            lying(own.as_ref().unwrap_or(&root), &piece.path())
        };
        let is_plugin = plugin::is(&game, &library.mods[at].entry.page);
        for piece in &mut library.mods[at].pieces {
            let key = piece.key();
            let beside = Some(target(piece)).filter(|file| is_plugin && file.is_file());
            piece.standing = if brought.contains(&key) {
                Standing::Shared
            } else if let Some(there) = contents.find(piece).or(beside.as_ref()) {
                if is_same(there, piece) {
                    Standing::Same
                } else {
                    Standing::Other
                }
            } else {
                Standing::Placed
            };
        }
        let pieces = &mut library.mods[at].pieces;
        if is_plugin && pieces.iter().any(|one| one.standing == Standing::Other) {
            // The user's own one, of another version: never half of each.
            for piece in pieces.iter_mut() {
                if piece.standing == Standing::Placed {
                    piece.standing = Standing::Other;
                }
            }
        }
        library.mods[at].written = lists_to_come(&library.mods[at], place);
        library.mods[at].on = true;
        // Written down before the first file is laid: if Deck16 is killed
        // in between, it still knows which files are its own.
        self.save(library)?;
        let pieces = &library.mods[at].pieces;
        let placed = pieces
            .iter()
            .filter(|piece| piece.standing == Standing::Placed)
            .try_for_each(|piece| lay(&from.join(piece.path()), &target(piece)));
        if let Err(error) = placed {
            let _ = self.off(library, place, id);
            return Err(error);
        }
        Ok(())
    }

    fn off(&self, library: &mut Library, place: &Place, id: &str) -> Result<(), ModError> {
        let Some(at) = library.mods.iter().position(|owned| owned.id == id) else {
            return Ok(());
        };
        if !library.mods[at].on {
            return Ok(());
        }
        let owned = &library.mods[at];
        if let Some(name) = self.own_settings(owned) {
            let system = place.data_dir.join(SYSTEM);
            let kept = self.folder.join(id).join(SYSTEM);
            own::away(&system, name, &owned.in_system(), &kept).map_err(write_error(&system))?;
        }
        let game = library.mods[at].game.clone();
        let root = later::root(&game, place);
        let mut pieces = library.mods[at].pieces.clone();
        for piece in &mut pieces {
            if piece.standing == Standing::Placed && !hand_over(library, &game, id, piece) {
                let own = plugin::root(&game, place, &piece.folder);
                let target = lying(own.as_ref().unwrap_or(&root), &piece.path());
                let failed = write_error(&target);
                if piece.is_settings() && target.is_file() {
                    let kept = self.folder.join(id).join(piece.path());
                    fs::copy(&target, &kept).map_err(&failed)?;
                    piece.sha256 = sum(&kept).map_err(&failed)?;
                    piece.size = fs::metadata(&kept).map_err(&failed)?.len();
                }
                if is_same(&target, piece) {
                    fs::remove_file(&target).map_err(&failed)?;
                }
            }
            piece.standing = Standing::Away;
        }
        let owned = &library.mods[at];
        if let Some(start) = &owned.start {
            let folder = place.data_dir.join(start);
            // One that another mod brought is a file of that mod.
            let mut lists = owned.lists();
            lists.retain(|list| {
                !library.mods.iter().any(|other| {
                    let same = |piece: &Piece| piece.name.eq_ignore_ascii_case(list);
                    other.on && other.id != id && other.pieces.iter().any(same)
                })
            });
            clear_away(&folder.join(SYSTEM), &lists)?;
            crate::remove::remove_empty_folders(&folder);
        }
        let mut written = std::mem::take(&mut library.mods[at].written);
        written.retain(|list| !hand_over_list(library, &game, id, list));
        clear_away(&place.data_dir.join(SYSTEM), &written)?;
        let owned = &library.mods[at];
        if plugin::is(&game, &owned.entry.page) {
            for piece in &pieces {
                if let Some(own) = plugin::root(&game, place, &piece.folder) {
                    plugin::clear(&own, std::iter::once(piece.folder.as_str()));
                }
            }
        }
        if game == later::UT3 {
            later::forget_maps(&root, pieces.iter().map(Piece::path));
        }
        let owned = &mut library.mods[at];
        owned.pieces = pieces;
        owned.on = false;
        self.save(library)
    }
}

/// Takes what the game itself wrote for a mod out of the folder that mod had
/// for its own: its settings and its log. Only these names, in this one
/// place. Pictures, demos, saved games and whatever else somebody has there
/// stay, and so does everything while another mod uses the folder.
fn forget_own_folder(library: &Library, place: &Place, id: &str) -> Result<(), ModError> {
    let Some(gone) = library.mods.iter().find(|owned| owned.id == id) else {
        return Ok(());
    };
    let Some(start) = &gone.start else {
        return Ok(());
    };
    let shared = library.mods.iter().any(|other| {
        let same = |name: &String| name.eq_ignore_ascii_case(start);
        other.id != id && other.game == gone.game && other.start.as_ref().is_some_and(same)
    });
    if shared {
        return Ok(());
    }
    let folder = place.data_dir.join(start);
    let names = [".ini", "User.ini", ".log"].map(|end| format!("{start}{end}"));
    clear_away(&folder.join(SYSTEM), &names)?;
    crate::remove::remove_empty_folders(&folder);
    Ok(())
}

/// Removes the files with these names from a folder, however they are
/// written there. A folder or a link of that name stays.
fn clear_away(folder: &Path, names: &[String]) -> Result<(), ModError> {
    let names: HashSet<String> = names.iter().map(|name| name.to_lowercase()).collect();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let named = |name: &str| names.contains(&name.to_lowercase());
        if entry.file_type().is_ok_and(|kind| kind.is_file())
            && entry.file_name().to_str().is_some_and(named)
        {
            let path = entry.path();
            fs::remove_file(&path).map_err(write_error(&path))?;
        }
    }
    Ok(())
}

/// The lists Unreal Tournament 2004 will write beside its own settings for
/// the packages Deck16 lays there for a mod. One that is there already is not
/// the mod's, and one the mod brings is a file of it like any other.
fn lists_to_come(owned: &Owned, place: &Place) -> Vec<String> {
    if owned.game != "ut2004" || owned.start.is_some() {
        return Vec::new();
    }
    let entries = fs::read_dir(place.data_dir.join(SYSTEM));
    let there = entries.into_iter().flatten().flatten();
    let mut taken: HashSet<String> = there
        .filter_map(|entry| Some(entry.file_name().to_str()?.to_lowercase()))
        .collect();
    // The game's list of everything, whatever a package may be called.
    taken.insert("cacherecords.ucl".to_owned());
    taken.extend(owned.pieces.iter().map(|piece| piece.name.to_lowercase()));
    let placed = |piece: &&Piece| piece.standing == Standing::Placed;
    let mut lists = Vec::new();
    for piece in owned.pieces.iter().filter(placed) {
        let Some(package) = package_in(&piece.name) else {
            continue;
        };
        let list = format!("{package}.ucl");
        if taken.insert(list.to_lowercase()) {
            lists.push(list);
        }
    }
    lists
}

/// Another mod that is on and has the package of this list, or the list
/// itself, takes it over. Answers whether there is one.
fn hand_over_list(library: &mut Library, game: &str, id: &str, list: &str) -> bool {
    let is_list = |name: &str| name.eq_ignore_ascii_case(list);
    let mut others = library
        .mods
        .iter_mut()
        .filter(|owned| owned.on && owned.game == game && owned.id != id);
    let Some(heir) = others.find(|owned| {
        let mut names = owned.pieces.iter().map(|piece| piece.name.as_str());
        names.any(|name| {
            is_list(name) || package_in(name).is_some_and(|one| is_list(&format!("{one}.ucl")))
        })
    }) else {
        return false;
    };
    let own = heir.pieces.iter().any(|piece| is_list(&piece.name));
    if !own && !heir.written.iter().any(|one| is_list(one)) {
        heir.written.push(list.to_owned());
    }
    true
}

/// Another mod that is on and uses the same file takes it over, so that it
/// stays. Answers whether there is one.
fn hand_over(library: &mut Library, game: &str, id: &str, piece: &Piece) -> bool {
    let key = piece.key();
    let heir = library
        .mods
        .iter_mut()
        .filter(|owned| owned.on && owned.game == game && owned.id != id)
        .flat_map(|owned| &mut owned.pieces)
        .find(|other| other.standing == Standing::Shared && other.key() == key);
    if let Some(heir) = heir {
        heir.standing = Standing::Placed;
        return true;
    }
    false
}

fn not_running(installed: &Installed) -> Result<(), ModError> {
    if installed.running || play::is_running(&installed.place.executable) {
        return Err(ModError::Running(installed.game.clone()));
    }
    Ok(())
}

fn ids(library: &Library, game: &str, which: impl Fn(&Owned) -> bool) -> Vec<String> {
    library
        .mods
        .iter()
        .filter(|owned| owned.game == game && which(owned))
        .map(|owned| owned.id.clone())
        .collect()
}

/// Names a folder in the library, so it has to look like one.
fn plain_id(id: &str) -> bool {
    id.len() == 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// What other mods that are on have brought into a game.
fn brought<'a>(
    library: &'a Library,
    game: &str,
    but: &str,
) -> HashMap<Key, (&'a Owned, &'a Piece)> {
    library
        .mods
        .iter()
        .filter(|owned| owned.on && owned.game == game && owned.id != but)
        .flat_map(|owned| owned.pieces.iter().map(move |piece| (owned, piece)))
        .filter(|(_, piece)| matches!(piece.standing, Standing::Placed | Standing::Shared))
        .map(|(owned, piece)| (piece.key(), (owned, piece)))
        .collect()
}

/// The mods that are on and bring something else under the same name.
fn conflicts(library: &Library, id: &str) -> Vec<Conflict> {
    let Some(wanted) = library.mods.iter().find(|owned| owned.id == id) else {
        return Vec::new();
    };
    let brought = brought(library, &wanted.game, id);
    let mut conflicts: Vec<Conflict> = Vec::new();
    for piece in &wanted.pieces {
        let Some((owned, other)) = brought.get(&piece.key()) else {
            continue;
        };
        if other.sha256 == piece.sha256 {
            continue;
        }
        match conflicts.iter_mut().find(|one| one.id == owned.id) {
            Some(conflict) => conflict.files.push(piece.name.clone()),
            None => conflicts.push(Conflict {
                id: owned.id.clone(),
                name: owned.entry.name.clone(),
                files: vec![piece.name.clone()],
            }),
        }
    }
    conflicts
}

/// The files of a game, in all the folders it looks into.
struct Contents {
    files: HashMap<Key, PathBuf>,
    /// The packages of a later game itself, which it tells apart by their
    /// names alone, wherever they are.
    packages: HashMap<String, PathBuf>,
    /// What is in the files of the game of 2014.
    within: Vec<Arc<HashSet<String>>>,
}

/// What the packages of a game and of the mods that are on need of each
/// other.
struct There<'a> {
    contents: Contents,
    files: HashMap<String, PathBuf>,
    on: Vec<&'a Owned>,
    brought: HashSet<String>,
}

impl<'a> There<'a> {
    fn of(installed: &Installed, mods: &'a [Owned]) -> Self {
        let contents = Contents::of(&installed.game, &installed.place, mods);
        let own = contents.packages.iter();
        let own = own.filter_map(|(name, path)| Some((package_in(name)?, path.clone())));
        let brought = contents.files.iter();
        let brought =
            brought.filter_map(|((_, name), path)| Some((package_in(name)?, path.clone())));
        // Of two with one name the one that was brought is told last.
        let files = own.chain(brought).collect();
        let on: Vec<&Owned> = mods
            .iter()
            .filter(|owned| owned.on && owned.game == installed.game)
            .collect();
        let brought = on
            .iter()
            .flat_map(|owned| {
                owned
                    .pieces
                    .iter()
                    .filter_map(|piece| package_in(&piece.name))
            })
            .collect();
        There {
            contents,
            files,
            on,
            brought,
        }
    }

    /// What is missing of all that these packages need, directly or by way
    /// of others.
    fn lacking(&self, mut wanted: Vec<String>) -> Vec<String> {
        // The game's own packages are complete.
        wanted.retain(|package| self.brought.contains(package));
        let mut seen: HashSet<String> = wanted.iter().cloned().collect();
        let mut lacks: Vec<String> = Vec::new();
        while let Some(package) = wanted.pop() {
            let file = self.files.get(&package);
            let Some(mut needs) = file.and_then(|one| package::needs(one).ok()) else {
                continue;
            };
            needs.extend(self.named_by(&package));
            for need in needs {
                let small = need.to_lowercase();
                // The level itself, whatever its file is called.
                if small == "mylevel" || !seen.insert(small.clone()) {
                    continue;
                }
                if !self.files.contains_key(&small) {
                    lacks.push(need);
                } else if self.brought.contains(&small) {
                    wanted.push(small);
                }
            }
        }
        lacks.sort_by_key(|one| one.to_lowercase());
        lacks
    }

    /// The code of the same mod that this package of code loads by its name.
    fn named_by(&self, package: &str) -> Vec<String> {
        let code = |owned: &&Owned| -> Vec<String> {
            let names = owned.pieces.iter().map(|piece| piece.name.to_lowercase());
            names
                .filter_map(|name| name.strip_suffix(".u").map(str::to_owned))
                .collect()
        };
        let mut mods = self.on.iter().map(code);
        let Some(mut others) = mods.find(|all| all.iter().any(|one| one == package)) else {
            return Vec::new();
        };
        others.retain(|one| one != package);
        let file = self.files.get(package).filter(|_| !others.is_empty());
        file.and_then(|one| package::names_in_texts(one, &others).ok())
            .unwrap_or_default()
    }
}

/// The name of the package in a file, in small letters. `None` for texts and
/// settings, which are none.
fn package_in(file: &str) -> Option<String> {
    let file = file.to_lowercase();
    let (stem, ending) = file.rsplit_once('.')?;
    (!sort::is_text(ending)).then(|| stem.to_owned())
}

impl Contents {
    /// `mods` may have folders of their own in the game.
    fn of(game: &str, place: &Place, mods: &[Owned]) -> Self {
        if later::is(game) {
            return Self::of_later(game, place);
        }
        let own = mods.iter().filter(|owned| owned.start.is_some());
        let own: HashSet<&str> = own
            .flat_map(|owned| owned.pieces.iter().map(|piece| piece.folder.as_str()))
            .collect();
        let folders: HashSet<&str> = sort::FOLDERS.into_iter().chain(own).collect();
        let beside = place.executable.parent();
        let above = beside.and_then(Path::parent);
        let roots = [
            Some(place.data_dir.clone()),
            Some(place.install_dir.clone()),
            beside.map(Path::to_owned),
            above.map(Path::to_owned),
            above.map(|above| above.join("Resources")),
        ];
        let mut files = HashMap::new();
        for root in roots.into_iter().flatten() {
            for folder in &folders {
                let entries = fs::read_dir(root.join(folder)).into_iter().flatten();
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    files
                        .entry(key(folder, &name))
                        .or_insert_with(|| entry.path());
                }
            }
        }
        Contents {
            files,
            packages: HashMap::new(),
            within: Vec::new(),
        }
    }

    fn of_later(game: &str, place: &Place) -> Self {
        let root = later::root(game, place);
        let mut files = HashMap::new();
        sort::walk(&root, &mut |path| {
            let folder = path.parent().and_then(|one| one.strip_prefix(&root).ok());
            let (Some(folder), Some(name)) = (folder, path.file_name()) else {
                return;
            };
            let folder: Vec<_> = folder.iter().map(|part| part.to_string_lossy()).collect();
            files.insert(
                key(&folder.join("/"), &name.to_string_lossy()),
                path.to_owned(),
            );
        });
        let mut packages = HashMap::new();
        if let Some(own) = later::own_packages(game, place) {
            sort::walk(&own, &mut |path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if later::is_package(&name) {
                    packages.insert(name.to_lowercase(), path.to_owned());
                }
            });
        }
        let paks = files.values().chain(packages.values());
        let paks = paks.filter(|path| game == later::UT4 && has_ending(path, "pak"));
        let within = paks.filter_map(|path| newer::within_pak(path).ok());
        Contents {
            within: within.collect(),
            files,
            packages,
        }
    }

    /// The file that is there already under the name of one of a mod.
    fn find(&self, piece: &Piece) -> Option<&PathBuf> {
        let name = piece.name.to_lowercase();
        self.files
            .get(&piece.key())
            .or_else(|| self.packages.get(&name))
    }

    /// Whether a package is there, in whichever kind of file.
    fn has(&self, package: &str) -> bool {
        let package = package.to_lowercase();
        if package.starts_with('/') {
            return self.within.iter().any(|names| names.contains(&package));
        }
        let names = self.files.keys().map(|(_, name)| name);
        names.chain(self.packages.keys()).any(|name| {
            name.rsplit_once('.')
                .is_some_and(|(stem, _)| stem == package)
        })
    }
}

/// The packages that the files of a mod name and that are not among them.
/// `None` if not one of them can be read.
fn needs_of(files: &[sort::Sorted]) -> Option<Vec<String>> {
    let own: HashSet<String> = files
        .iter()
        .filter_map(|file| {
            let name = file.name.to_lowercase();
            let (stem, ending) = name.rsplit_once('.')?;
            (!sort::is_text(ending)).then(|| stem.to_owned())
        })
        .collect();
    let read: Vec<Vec<String>> = files
        .iter()
        .filter_map(|file| match has_ending(&file.from, "pak") {
            true => newer::needs_of_pak(&file.from).ok(),
            false => package::needs(&file.from).ok(),
        })
        .collect();
    if read.is_empty() {
        return None;
    }
    // A mod can come in several files that need each other.
    let paks = files.iter().filter(|file| has_ending(&file.from, "pak"));
    let paks: Vec<_> = paks
        .filter_map(|file| newer::within_pak(&file.from).ok())
        .collect();
    let mut seen = HashSet::new();
    let mut needs: Vec<String> = read.into_iter().flatten().collect();
    needs.retain(|package| {
        let small = package.to_lowercase();
        small != "mylevel"
            && !own.contains(&small)
            && !paks.iter().any(|names| names.contains(&small))
            && seen.insert(small)
    });
    Some(needs)
}

fn has_ending(file: &Path, ending: &str) -> bool {
    file.extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(ending))
}

fn is_same(file: &Path, piece: &Piece) -> bool {
    fs::metadata(file).is_ok_and(|there| there.is_file() && there.len() == piece.size)
        && sum(file).is_ok_and(|sha256| sha256 == piece.sha256)
}

fn sum(file: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut fs::File::open(file)?, &mut hasher)?;
    Ok(hex(&hasher.finalize()))
}

/// Copies a file into the game in one step, so that it is never half there.
fn lay(from: &Path, to: &Path) -> Result<(), ModError> {
    let failed = write_error(to);
    let folder = to.parent().unwrap_or(to);
    fs::create_dir_all(folder).map_err(&failed)?;
    let half = folder.join(format!("{}mod", tidy::WORK));
    fs::copy(from, &half)
        .and_then(|_| crate::patient::rename(&half, to))
        .map_err(|error| {
            let _ = fs::remove_file(&half);
            failed(error)
        })
}

/// A folder to work in, gone when the work ends.
struct Work(PathBuf);

impl Work {
    fn begin(data_dir: &Path, id: &str) -> Result<Work, ModError> {
        let folder = data_dir.join(format!("{}mod-{id}", tidy::WORK));
        if folder.exists() {
            fs::remove_dir_all(&folder).map_err(write_error(&folder))?;
        }
        fs::create_dir_all(&folder).map_err(write_error(&folder))?;
        Ok(Work(folder))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Unpacks a download, and the packages that are in it.
fn unpack(
    file: &Path,
    name: &str,
    to: &Path,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<(), ModError> {
    unpack_one(file, name, to, watch)?;
    for round in 0..ROUNDS {
        let mut inner = Vec::new();
        sort::walk(to, &mut |path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let ending = name.rsplit('.').next().unwrap_or_default().to_lowercase();
            if umod::is_package(&name)
                || ["zip", "rar", "7z"].contains(&ending.as_str())
                || bonus::is_setup(&name)
                || (ending == "exe" && carries_mod(path))
            {
                inner.push(path.to_owned());
            }
        });
        for (number, package) in inner.iter().enumerate() {
            let name = package.file_name().unwrap_or_default().to_string_lossy();
            let beside = to.join(format!(".inner-{round}-{number}"));
            // One that is broken may still leave the rest of use.
            let _ = unpack_one(package, &name, &beside, watch);
            let _ = fs::remove_file(package);
        }
        if inner.is_empty() {
            break;
        }
    }
    Ok(())
}

/// Whether a program beside or around a mod carries more of it. It is read
/// like an archive and not started; other programs are left alone.
fn carries_mod(program: &Path) -> bool {
    let Some(Kinds::Readable) = program::kind(program) else {
        return false;
    };
    let ours = |name: &str| {
        let ending = name.rsplit('.').next().unwrap_or_default().to_lowercase();
        umod::is_package(name) || sort::is_for_a_game(&ending) || ending == "zip"
    };
    list_archive(program, &LIMITS, &mut |_, _| 0, &mut || true)
        .is_ok_and(|files| files.iter().any(|file| ours(&file.path)))
}

fn unpack_one(
    file: &Path,
    name: &str,
    to: &Path,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<(), ModError> {
    if name.to_ascii_lowercase().ends_with(".pak") {
        // Already what the game reads.
        let target = to.join(name);
        fs::create_dir_all(to)
            .and_then(|()| fs::copy(file, &target))
            .map_err(write_error(&target))?;
        return Ok(());
    }
    if let Some(start) = bonus::archive_in(name) {
        // Beside it: what is unpacked wants an empty folder.
        let inside = to.with_extension("archive");
        let failed = write_error(&inside);
        let mut from = File::open(file).map_err(&failed)?;
        from.seek(SeekFrom::Start(start)).map_err(&failed)?;
        let mut only = File::create(&inside).map_err(&failed)?;
        io::copy(&mut from, &mut only).map_err(&failed)?;
        let unpacked = extract_archive_watched(&inside, to, &LIMITS, watch);
        let _ = fs::remove_file(&inside);
        unpacked?;
        return Ok(());
    }
    if !umod::is_package(name) {
        extract_archive_watched(file, to, &LIMITS, watch)?;
        return Ok(());
    }
    let failed = write_error(file);
    let items = umod::list(file).map_err(&failed)?;
    if items.iter().map(|item| item.size).sum::<u64>() > LIMITS.max_total_bytes {
        return Err(ModError::Nothing(name.to_owned()));
    }
    for item in items {
        // Names that lead elsewhere are none of ours.
        let Ok((path, _)) = crate::extract::safe_relative_path(&item.name) else {
            continue;
        };
        let target = to.join(path);
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder).map_err(write_error(folder))?;
        }
        umod::take(file, &item, &target).map_err(write_error(&target))?;
    }
    Ok(())
}

/// Opens an address for reading.
type Open<'a> = &'a dyn Fn(&str) -> Result<Box<dyn Read + Send>, WebError>;

/// Fetches a file and holds it to the checksum the archive names.
fn load(
    download: &archive::Download,
    to: &Path,
    cancel: &Cancel,
    open: Open,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), ModError> {
    let mut problem = ModError::NoFile;
    for address in &download.addresses {
        match load_from(address, download, to, cancel, open, tell) {
            Ok(()) => return Ok(()),
            Err(error @ (ModError::Cancelled | ModError::Write { .. })) => return Err(error),
            Err(error) => problem = error,
        }
    }
    Err(problem)
}

fn load_from(
    address: &str,
    download: &archive::Download,
    to: &Path,
    cancel: &Cancel,
    open: Open,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), ModError> {
    let unreachable = |message: String| {
        ModError::Web(WebError::Unreachable {
            host: web::host(address),
            message,
        })
    };
    let chunks = read_aside(open(address)?);
    let mut file = fs::File::create(to).map_err(write_error(to))?;
    let mut hasher = Context::new(&SHA1_FOR_LEGACY_USE_ONLY);
    let mut other = download.md5.as_ref().map(|_| Md5::default());
    let mut longer = download.sha256.as_ref().map(|_| Sha256::new());
    // Some sites do not say how large a file is.
    let most = match download.size {
        0 => LIMITS.max_total_bytes,
        size => size + size / 50 + ROUNDED,
    };
    let mut done = 0;
    let mut last = Instant::now();
    loop {
        if cancel.is_set() {
            return Err(ModError::Cancelled);
        }
        match chunks.recv_timeout(Duration::from_millis(250)) {
            Ok(Ok(chunk)) => {
                last = Instant::now();
                done += chunk.len() as u64;
                if done > most {
                    return Err(ModError::WrongFile);
                }
                hasher.update(&chunk);
                if let Some(other) = &mut other {
                    md5::Digest::update(other, &chunk);
                }
                if let Some(longer) = &mut longer {
                    longer.update(&chunk);
                }
                file.write_all(&chunk).map_err(write_error(to))?;
                tell(Progress {
                    step: Step::Load,
                    done,
                    total: download.size.max(done),
                });
            }
            Ok(Err(error)) => return Err(unreachable(error.to_string())),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) if last.elapsed() > PATIENCE => {
                return Err(unreachable("nothing arrives any more".to_owned()));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    let right = match (other, &download.md5, longer, &download.sha256) {
        (_, _, Some(longer), Some(sha256)) => hex(&longer.finalize()) == *sha256,
        (Some(other), Some(md5), ..) => hex(&md5::Digest::finalize(other)) == *md5,
        _ => hex(hasher.finish().as_ref()) == download.sha1,
    };
    if !right {
        return Err(ModError::WrongFile);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
