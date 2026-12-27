// SPDX-License-Identifier: GPL-3.0-only

//! The programs Deck16 fetches to run games, the emulators and Wine, come in
//! versions. A new one never takes the place of the one before: both stay,
//! and the user can go back to the one before if the new one does worse.
//!
//! Which versions there are is fixed in this program; this module only
//! remembers which of them are on the disk, and which one is used. Going back
//! holds for the version it was decided about. The next one after that is
//! tried again by itself, because it may be the one that mends things.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::emulator;
use crate::install::{Cancel, InstallError};
use crate::wine;

/// In Deck16's data directory.
pub const FILE_NAME: &str = "versions.json";
/// The newest and the one before. Anything older goes.
const KEPT: usize = 2;
/// A game that ran this long without falling over has shown that the
/// program under it works.
pub const PROVED_AFTER: u64 = 60;

/// One version of a program on the disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub version: String,
    /// Its folder, from the data directory, with `/` between the parts.
    pub folder: String,
    /// The program in that folder.
    pub program: String,
}

impl Kept {
    /// Where the folder is.
    pub fn place(&self, data_dir: &Path) -> PathBuf {
        self.folder
            .split('/')
            .fold(data_dir.to_owned(), |path, part| path.join(part))
    }

    fn is_there(&self, data_dir: &Path) -> bool {
        self.program
            .split('/')
            .fold(self.place(data_dir), |path, part| path.join(part))
            .is_file()
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    /// The oldest first.
    #[serde(default)]
    kept: Vec<Kept>,
    /// The version the user went back from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    back_from: Option<String>,
    /// The versions a game has run with for a while.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    proved: Vec<String>,
}

/// What is remembered, by the name of each program.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Versions(BTreeMap<String, Entry>);

/// A program Deck16 keeps up to date, as this version of Deck16 wants it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Component {
    pub id: String,
    pub name: String,
    /// The version fixed in this program.
    pub newest: String,
    /// Where that version is or will be.
    pub folder: PathBuf,
    pub program: String,
    /// Another program that does the same work, for going back while there
    /// is no version before: its name and version.
    pub reserve: Option<String>,
}

/// What the interface shows of one program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct State {
    pub id: String,
    pub name: String,
    /// The version games run with.
    pub version: String,
    pub newest: String,
    /// The other version on the disk, to go back to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    /// The user went back, and the newest one waits.
    pub back: bool,
    /// The newest one has not been fetched yet.
    pub waiting: bool,
}

/// What is offered when a game falls over right after a new version came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub id: String,
    pub name: String,
    /// The version that was used.
    pub from: String,
    /// The one before, which is still there.
    pub to: String,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum VersionError {
    #[error("there is nothing called \"{0}\" that Deck16 keeps up to date")]
    Unknown(String),
    #[error("there is no version of {0} before this one on the disk")]
    NoPrevious(String),
    #[error("cannot remember the choice in {path}: {message}")]
    NotKept { path: PathBuf, message: String },
}

stable_codes! {
    /// Stable identifier of the failure.
    VersionError {
        VersionError::Unknown(_) => "component-unknown",
        VersionError::NoPrevious(_) => "no-previous-version",
        VersionError::NotKept { .. } => "choice-not-kept",
    }
}

impl Versions {
    /// A file that cannot be read counts as none: everything in it can be
    /// found again, except a choice to go back.
    pub fn load(data_dir: &Path) -> Self {
        fs::read(data_dir.join(FILE_NAME))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        let file = data_dir.join(FILE_NAME);
        let mut text = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        text.push(b'\n');
        fs::create_dir_all(data_dir)?;
        let fresh = file.with_extension("json.new");
        fs::write(&fresh, text)?;
        crate::patient::rename(fresh, file)
    }

    fn on_disk(&self, id: &str, data_dir: &Path) -> Vec<&Kept> {
        let kept = self.0.get(id).map(|entry| entry.kept.as_slice());
        kept.unwrap_or_default()
            .iter()
            .filter(|kept| kept.is_there(data_dir))
            .collect()
    }

    /// The version before `newest` that is still there.
    pub fn previous(&self, id: &str, newest: &str, data_dir: &Path) -> Option<&Kept> {
        self.on_disk(id, data_dir)
            .into_iter()
            .rfind(|kept| kept.version != newest)
    }

    fn went_back(&self, id: &str, newest: &str) -> bool {
        let from = self.0.get(id).and_then(|entry| entry.back_from.as_deref());
        from == Some(newest)
    }

    /// The version to run. `None`: none is there.
    pub fn in_use(&self, id: &str, newest: &str, data_dir: &Path) -> Option<&Kept> {
        let previous = self.previous(id, newest, data_dir);
        if self.went_back(id, newest) && previous.is_some() {
            return previous;
        }
        // Until the newest one has been fetched the one before does.
        self.on_disk(id, data_dir)
            .into_iter()
            .find(|kept| kept.version == newest)
            .or(previous)
    }

    /// Remembers that a version is on the disk. Answers with the folders of
    /// the versions that are too old to keep now.
    fn note(&mut self, id: &str, kept: Kept) -> Vec<Kept> {
        let entry = self.0.entry(id.to_owned()).or_default();
        if entry.kept.last() == Some(&kept) {
            return Vec::new();
        }
        entry.kept.retain(|old| old.version != kept.version);
        entry.kept.push(kept);
        let too_many = entry.kept.len().saturating_sub(KEPT);
        let gone: Vec<Kept> = entry.kept.drain(..too_many).collect();
        let still = |old: &Kept| entry.kept.iter().any(|kept| kept.folder == old.folder);
        gone.into_iter().filter(|old| !still(old)).collect()
    }
}

/// Remembers a version that has just been put on the disk, or found there,
/// and removes what is older than the one before it.
pub fn note(data_dir: &Path, id: &str, version: &str, folder: &Path, program: &str) {
    // Only what lies in Deck16's own folder is ever kept, or removed.
    let Ok(inside) = folder.strip_prefix(data_dir) else {
        return;
    };
    let parts: Option<Vec<&str>> = inside
        .components()
        .map(|part| match part {
            std::path::Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect();
    let Some(parts) = parts.filter(|parts| !parts.is_empty()) else {
        return;
    };
    let kept = Kept {
        version: version.to_owned(),
        folder: parts.join("/"),
        program: program.to_owned(),
    };
    let mut versions = Versions::load(data_dir);
    let before = versions.clone();
    let gone = versions.note(id, kept);
    if versions == before || versions.save(data_dir).is_err() {
        return;
    }
    for old in gone {
        let _ = fs::remove_dir_all(old.place(data_dir));
    }
}

/// Forgets a program altogether, with the folders of all its versions.
pub(crate) fn forget(data_dir: &Path, id: &str) {
    let mut versions = Versions::load(data_dir);
    let Some(entry) = versions.0.remove(id) else {
        return;
    };
    if versions.save(data_dir).is_ok() {
        for old in entry.kept {
            let _ = fs::remove_dir_all(old.place(data_dir));
        }
    }
}

/// Where the version to run is: its folder and the program in it.
pub(crate) fn place(data_dir: &Path, id: &str, newest: &str) -> Option<(PathBuf, String)> {
    let versions = Versions::load(data_dir);
    let kept = versions.in_use(id, newest, data_dir)?;
    Some((kept.place(data_dir), kept.program.clone()))
}

/// Whether the user went back from a program that has no version before it
/// on the disk, so that its reserve does the work.
pub(crate) fn is_on_reserve(data_dir: &Path, id: &str, newest: &str) -> bool {
    let versions = Versions::load(data_dir);
    versions.went_back(id, newest) && versions.previous(id, newest, data_dir).is_none()
}

/// Everything Deck16 keeps up to date on this machine.
pub fn components(data_dir: &Path) -> Vec<Component> {
    let mut all = emulator::components(data_dir);
    all.extend(wine::components(data_dir));
    all
}

fn component(data_dir: &Path, id: &str) -> Result<Component, VersionError> {
    components(data_dir)
        .into_iter()
        .find(|component| component.id == id)
        .ok_or_else(|| VersionError::Unknown(id.to_owned()))
}

/// Versions that were on the disk before Deck16 kept a list of them.
fn note_what_is_there(data_dir: &Path, components: &[Component]) {
    for component in components {
        let program = component
            .program
            .split('/')
            .fold(component.folder.clone(), |path, part| path.join(part));
        if program.is_file() {
            let Component { id, newest, .. } = component;
            note(data_dir, id, newest, &component.folder, &component.program);
        }
    }
}

/// The programs that are on the disk, and what can be done about each.
pub fn states(data_dir: &Path) -> Vec<State> {
    let components = components(data_dir);
    note_what_is_there(data_dir, &components);
    let versions = Versions::load(data_dir);
    let state = |component: Component| {
        let Component {
            id,
            name,
            newest,
            reserve,
            ..
        } = component;
        let used = versions.in_use(&id, &newest, data_dir)?;
        let other = versions
            .on_disk(&id, data_dir)
            .into_iter()
            .rfind(|kept| kept.version != used.version);
        let went_back = versions.went_back(&id, &newest);
        let other = other.map(|kept| kept.version.clone());
        let reserve = reserve.filter(|_| other.is_none() && used.version == newest);
        let (version, previous) = match reserve {
            Some(reserve) if went_back => (reserve, Some(newest.clone())),
            reserve => (used.version.clone(), other.or(reserve)),
        };
        Some(State {
            back: went_back && version != newest,
            version,
            previous,
            waiting: versions
                .on_disk(&id, data_dir)
                .iter()
                .all(|kept| kept.version != newest),
            id,
            name,
            newest,
        })
    };
    components.into_iter().filter_map(state).collect()
}

fn keep(versions: &Versions, data_dir: &Path) -> Result<(), VersionError> {
    versions
        .save(data_dir)
        .map_err(|error| VersionError::NotKept {
            path: data_dir.join(FILE_NAME),
            message: error.to_string(),
        })
}

/// From now on the version before the newest one is used.
pub fn go_back(data_dir: &Path, id: &str) -> Result<String, VersionError> {
    let component = component(data_dir, id)?;
    note_what_is_there(data_dir, std::slice::from_ref(&component));
    let mut versions = Versions::load(data_dir);
    let no_way = || VersionError::NoPrevious(component.name.clone());
    // Back from a version that has never been here is no way back.
    let newest_is_there = versions
        .on_disk(id, data_dir)
        .iter()
        .any(|kept| kept.version == component.newest);
    let previous = versions
        .previous(id, &component.newest, data_dir)
        .map(|kept| kept.version.clone())
        .or(component.reserve)
        .filter(|_| newest_is_there)
        .ok_or_else(no_way)?;
    versions.0.entry(id.to_owned()).or_default().back_from = Some(component.newest);
    keep(&versions, data_dir)?;
    Ok(previous)
}

/// The newest version is used again.
pub fn go_forward(data_dir: &Path, id: &str) -> Result<(), VersionError> {
    component(data_dir, id)?;
    let mut versions = Versions::load(data_dir);
    if let Some(entry) = versions.0.get_mut(id) {
        entry.back_from = None;
    }
    keep(&versions, data_dir)
}

/// What a game ran with says how it went: long enough without falling over
/// proves the version, and falling over with a version nothing has proved
/// yet, while the one before is still there, is worth an offer to go back.
pub fn after_game(data_dir: &Path, game: &str, clean: bool, seconds: u64) -> Option<Offer> {
    let id = emulator::component_of(game).or_else(|| wine::component_of(data_dir, game))?;
    let component = component(data_dir, &id).ok()?;
    let mut versions = Versions::load(data_dir);
    let used = versions
        .in_use(&id, &component.newest, data_dir)?
        .version
        .clone();
    let entry = versions.0.entry(id.clone()).or_default();
    let proved = entry.proved.contains(&used);
    if clean && seconds >= PROVED_AFTER {
        if !proved {
            entry.proved.push(used);
            let _ = versions.save(data_dir);
        }
        return None;
    }
    if clean || proved || used != component.newest {
        return None;
    }
    let previous = versions.previous(&id, &component.newest, data_dir);
    let previous = previous.map(|kept| kept.version.clone());
    Some(Offer {
        id,
        name: component.name,
        from: used,
        to: previous.or(component.reserve)?,
    })
}

/// Fetches the newest version of every program that is on the disk in an
/// older one only. Answers with what was fetched and what could not be.
pub fn update(data_dir: &Path, cancel: &Cancel) -> Vec<(String, Result<(), InstallError>)> {
    let waiting: Vec<State> = states(data_dir)
        .into_iter()
        .filter(|state| state.waiting)
        .collect();
    let mut done = Vec::new();
    for state in waiting {
        if cancel.check().is_err() {
            break;
        }
        let result = if emulator::Emulator::by_id(&state.id).is_some() {
            emulator::update(&state.id, data_dir, cancel)
        } else {
            wine::update(&state.id, cancel)
        };
        done.push((state.name, result));
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(data_dir: &Path, folder: &str, program: &str) -> Kept {
        let file = data_dir.join(folder).join(program);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "x").unwrap();
        Kept {
            version: folder.rsplit('-').next().unwrap().to_owned(),
            folder: folder.to_owned(),
            program: program.to_owned(),
        }
    }

    fn noted(data_dir: &Path, folder: &str) {
        let kept = put(data_dir, folder, "bin/run");
        note(
            data_dir,
            "thing",
            &kept.version,
            &kept.place(data_dir),
            "bin/run",
        );
    }

    #[test]
    fn the_newest_and_the_one_before_stay_and_older_ones_go() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        for folder in ["programs/thing-1", "programs/thing-2", "programs/thing-3"] {
            noted(data, folder);
        }
        assert!(!data.join("programs/thing-1").exists());
        assert!(data.join("programs/thing-2/bin/run").is_file());
        let versions = Versions::load(data);
        assert_eq!(versions.in_use("thing", "3", data).unwrap().version, "3");
        assert_eq!(versions.previous("thing", "3", data).unwrap().version, "2");
        // Noting the same again changes nothing and removes nothing.
        noted(data, "programs/thing-3");
        assert_eq!(Versions::load(data), versions);
        // A version that comes back is the last one again, not twice there.
        noted(data, "programs/thing-2");
        let again = Versions::load(data);
        let kept: Vec<&str> = again.0["thing"]
            .kept
            .iter()
            .map(|kept| kept.version.as_str())
            .collect();
        assert_eq!(kept, ["3", "2"]);
        assert!(data.join("programs/thing-3/bin/run").is_file());
    }

    #[test]
    fn going_back_holds_until_the_next_version_comes() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        noted(data, "programs/thing-1");
        noted(data, "programs/thing-2");
        let mut versions = Versions::load(data);
        versions.0.get_mut("thing").unwrap().back_from = Some("2".into());
        assert_eq!(versions.in_use("thing", "2", data).unwrap().version, "1");
        // Deck16 now wants version 3, which is not there yet: still the old one.
        assert_eq!(versions.in_use("thing", "3", data).unwrap().version, "2");
        versions.save(data).unwrap();
        noted(data, "programs/thing-3");
        let versions = Versions::load(data);
        assert_eq!(versions.in_use("thing", "3", data).unwrap().version, "3");
        assert_eq!(versions.previous("thing", "3", data).unwrap().version, "2");
    }

    #[test]
    fn a_version_that_is_gone_from_the_disk_is_not_used() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        noted(data, "programs/thing-1");
        noted(data, "programs/thing-2");
        fs::remove_dir_all(data.join("programs/thing-1")).unwrap();
        let mut versions = Versions::load(data);
        versions.0.get_mut("thing").unwrap().back_from = Some("2".into());
        assert_eq!(versions.previous("thing", "2", data), None);
        assert_eq!(versions.in_use("thing", "2", data).unwrap().version, "2");
        fs::remove_dir_all(data.join("programs/thing-2")).unwrap();
        assert_eq!(versions.in_use("thing", "2", data), None);
    }

    #[test]
    fn nothing_outside_the_folder_of_deck16_is_noted_or_removed() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let other = dir.path().join("other/thing-1");
        fs::create_dir_all(other.join("bin")).unwrap();
        fs::write(other.join("bin/run"), "x").unwrap();
        note(&data, "thing", "1", &other, "bin/run");
        note(
            &data,
            "thing",
            "1",
            &data.join("../other/thing-1"),
            "bin/run",
        );
        note(&data, "thing", "1", &data, "bin/run");
        assert_eq!(Versions::load(&data), Versions::default());
        assert!(other.join("bin/run").is_file());
        // A list nobody can read is no reason to stop.
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join(FILE_NAME), "{ not json").unwrap();
        assert_eq!(Versions::load(&data), Versions::default());
    }
}
