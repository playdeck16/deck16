// SPDX-License-Identifier: GPL-3.0-only

//! A release of a port that Deck16 has not tried, brought by the user: the
//! makers of the ports are quicker than Deck16. It lies beside the release
//! Deck16 knows and never touches it, so that one click leads back, and it is
//! played as its makers made it, without Deck16's changes. There is one for
//! each title; another one takes its place.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};

use super::port::{folder, in_folder, Port};
use crate::extract::{extract_archive_watched, list_archive, ExtractLimits};
use crate::install::common::{write_error, Scratch, Turn};
use crate::install::{Cancel, InstallError};

/// Only where the ports run as they are. On a Mac each of them needs changes
/// of Deck16's to run well.
pub(crate) const POSSIBLE: bool = cfg!(windows);
/// Beside what was brought: which release it is.
const FILE_NAME: &str = "deck16-tried.json";
const TITLES: [&str; 2] = ["uc", "uc2"];
/// What the makers call their files. Only such archives are looked into.
const NAMED: [&str; 3] = ["recomp", "uc2", "championship"];
const LIMITS: ExtractLimits = ExtractLimits {
    max_total_bytes: 2 * 1024 * 1024 * 1024,
    max_entries: 40_000,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Tried {
    version: String,
    used: bool,
}

/// What there is to choose from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TriedState {
    /// The release Deck16 knows.
    pub tested: &'static str,
    /// The one the user brought.
    pub version: String,
    pub ready: bool,
    pub used: bool,
}

/// A release among the dropped files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub title: &'static str,
    pub version: String,
    /// The folder it is in, from the archive or from the disk, with `/`
    /// between the parts and at the end. Empty: the top of the archive.
    pub top: String,
}

/// Which release of a port has these files, and what it is called.
pub(crate) fn recognise<'a>(
    names: impl Iterator<Item = &'a str> + Clone,
    called: &str,
) -> Option<Release> {
    recognise_all(names, called).into_iter().next()
}

/// One of each port that is among them.
pub(crate) fn recognise_all<'a>(
    names: impl Iterator<Item = &'a str> + Clone,
    called: &str,
) -> Vec<Release> {
    let names = names.map(|name| name.replace('\\', "/"));
    let release = |title| {
        let marks = Port::tested(title).marks();
        let top = names.clone().find_map(|name| under(&name, &marks[0]))?;
        let there = |mark: &String| {
            let wanted = format!("{top}{mark}");
            names.clone().any(|name| name.eq_ignore_ascii_case(&wanted))
        };
        if !marks.iter().all(there) {
            return None;
        }
        let last = top.trim_end_matches('/').rsplit('/').next();
        let last = last.unwrap_or_default().to_owned();
        let version = version_in(called).or_else(|| version_in(&last));
        let name = Some(called).filter(|name| !name.is_empty());
        let name = name.map_or(last, str::to_owned);
        Some(Release {
            title,
            version: version.unwrap_or_else(|| name.chars().take(24).collect()),
            top,
        })
    };
    let releases = TITLES.into_iter().filter_map(release);
    // What Deck16 has itself, or comes before it, is no step forward.
    releases
        .filter(|release| is_later(&release.version, Port::tested(release.title).version))
        .collect()
}

/// Whether a version comes after another. One without numbers may.
fn is_later(version: &str, than: &str) -> bool {
    let numbers = |version: &str| -> Option<Vec<u32>> {
        let parts = version.trim_start_matches('v').split('.');
        parts.map(|part| part.parse().ok()).collect()
    };
    match (numbers(version), numbers(than)) {
        (Some(this), Some(other)) => this > other,
        _ => true,
    }
}

/// An image of a disc: the game of the user, and no part of a port.
pub(crate) fn is_image(file: &Path) -> bool {
    let ending = file.extension().unwrap_or_default();
    ["iso", "xiso", "img"]
        .iter()
        .any(|image| ending.eq_ignore_ascii_case(image))
}

/// The folder in which `mark` is, if this is it.
fn under(name: &str, mark: &str) -> Option<String> {
    let at = name.len().checked_sub(mark.len())?;
    let (top, rest) = (name.get(..at)?, name.get(at..)?);
    (rest.eq_ignore_ascii_case(mark) && (top.is_empty() || top.ends_with('/')))
        .then(|| top.to_owned())
}

/// "0.6.1" out of "UC2Recomp-v0.6.1-Windows-x64.zip".
fn version_in(name: &str) -> Option<String> {
    name.split(|c: char| !c.is_ascii_digit() && c != '.')
        .map(|part| part.trim_matches('.'))
        .find(|part| part.contains('.') && part.len() <= 24)
        .map(str::to_owned)
}

/// The release in an archive, if its name says it can be one.
pub(crate) fn in_archive(archive: &Path, go_on: &mut dyn FnMut() -> bool) -> Option<Release> {
    let called = archive.file_name()?.to_string_lossy().into_owned();
    let small = called.to_ascii_lowercase();
    if !NAMED.iter().any(|word| small.contains(word)) {
        return None;
    }
    let listed = list_archive(archive, &LIMITS, &mut |_, _| 0, go_on).ok()?;
    recognise(listed.iter().map(|file| file.path.as_str()), &called)
}

fn note_of(title: &str, data_dir: &Path) -> PathBuf {
    folder(&dir_name(title), data_dir).join(FILE_NAME)
}

/// What the folder of the brought release is called, among the ports.
pub(super) fn dir_name(title: &str) -> String {
    format!("{title}-tried")
}

fn load(title: &str, data_dir: &Path) -> Option<Tried> {
    if !POSSIBLE && !cfg!(test) {
        return None;
    }
    serde_json::from_slice(&fs::read(note_of(title, data_dir)).ok()?).ok()
}

fn save(title: &str, data_dir: &Path, tried: &Tried) -> io::Result<()> {
    let text = serde_json::to_vec_pretty(tried)?;
    fs::write(note_of(title, data_dir), text)
}

/// The brought release as a port of its own.
fn port(title: &str, version: &str) -> &'static Port {
    // As many as were brought since Deck16 was opened: a handful.
    static KNOWN: LazyLock<Mutex<BTreeMap<(String, String), &'static Port>>> =
        LazyLock::new(Mutex::default);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    known
        .entry((title.to_owned(), version.to_owned()))
        .or_insert_with(|| {
            let version = Box::leak(version.to_owned().into_boxed_str());
            Box::leak(Box::new(Port::tested(title).as_tried(version)))
        })
}

/// The brought release, if the user wants to play that one.
pub(super) fn wanted(title: &str, data_dir: &Path) -> Option<&'static Port> {
    let tried = load(title, data_dir).filter(|tried| tried.used)?;
    Some(port(title, &tried.version))
}

pub fn state(title: &str, data_dir: &Path) -> Option<TriedState> {
    let tried = load(title, data_dir)?;
    Some(TriedState {
        tested: Port::tested(title).version,
        ready: port(title, &tried.version).is_ready(data_dir),
        version: tried.version,
        used: tried.used,
    })
}

/// Plays the brought release from now on, or the one Deck16 knows.
pub fn choose(title: &str, data_dir: &Path, used: bool) -> io::Result<()> {
    match load(title, data_dir) {
        Some(tried) => save(title, data_dir, &Tried { used, ..tried }),
        None => Ok(()),
    }
}

/// Takes the brought release away.
pub fn remove(title: &str, data_dir: &Path) -> io::Result<()> {
    if Turn::taken(&dir_name(title)) || Port::tested(title).process().is_some() {
        return Err(io::ErrorKind::ResourceBusy.into());
    }
    let place = folder(&dir_name(title), data_dir);
    // First the note: half a folder must not count as a release.
    match fs::remove_file(place.join(FILE_NAME)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    match crate::patient::remove_dir_all(place) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Lays a release beside the known one and makes it the one to play, once it
/// is set up. `from` is the archive, or the folder on the disk.
pub(crate) fn take(
    release: &Release,
    from: &Path,
    data_dir: &Path,
    cancel: &Cancel,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<(), InstallError> {
    let title = release.title;
    let _turn = Turn::wait(&dir_name(title), cancel)?;
    let place = folder(&dir_name(title), data_dir);
    if Port::tested(title).process().is_some() {
        return Err(InstallError::Running);
    }
    let above = place.parent().unwrap_or(&place);
    fs::create_dir_all(above).map_err(write_error(above))?;
    let scratch = Scratch::beside(&place, "tried")?;
    let content = if from.is_dir() {
        let copied = copy_folder(from, &scratch.0, 0, &mut 0, watch);
        cancel.check()?;
        copied.map_err(write_error(&scratch.0))?;
        scratch.0.clone()
    } else {
        let done = extract_archive_watched(from, &scratch.0, &LIMITS, watch);
        cancel.check()?;
        done?;
        in_folder(&scratch.0, release.top.trim_end_matches('/'))
    };
    cancel.check()?;
    drop(_turn);
    remove(title, data_dir).map_err(|error| match error.kind() {
        io::ErrorKind::ResourceBusy => InstallError::Running,
        _ => write_error(&place)(error),
    })?;
    fs::create_dir_all(&place).map_err(write_error(&place))?;
    let port = port(title, &release.version);
    port.lay_tried(&content, data_dir)
        .and_then(|()| {
            let tried = Tried {
                version: release.version.clone(),
                used: true,
            };
            save(title, data_dir, &tried)
        })
        .map_err(write_error(&place))
}

fn copy_folder(
    from: &Path,
    to: &Path,
    deep: usize,
    done: &mut u64,
    watch: &mut dyn FnMut(u64) -> bool,
) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let (entry, into) = (entry?, to);
        let kind = entry.file_type()?;
        if kind.is_dir() && deep < 32 {
            copy_folder(
                &entry.path(),
                &into.join(entry.file_name()),
                deep + 1,
                done,
                watch,
            )?;
        } else if kind.is_file() && !is_image(&entry.path()) {
            *done += fs::copy(entry.path(), into.join(entry.file_name()))?;
            if !watch(*done) {
                return Err(io::ErrorKind::Interrupted.into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_told_by_its_files_and_named_by_its_file() {
        let new = ["readme.txt", "ucc2_recomp.exe", "ucc2_recomp.dll"];
        let told = recognise(new.into_iter(), "UC2Recomp-v0.6.1-Windows-x64.zip").unwrap();
        assert_eq!((told.title, told.version.as_str()), ("uc2", "0.6.1"));
        assert_eq!(told.top, "");

        let built = [
            "UnrealChampionshipPC-1.1.0\\files\\runtime\\python\\python.exe",
            "UnrealChampionshipPC-1.1.0\\files\\tools\\launcher\\uc_launcher.py",
        ];
        let told = recognise(built.into_iter(), "download.zip").unwrap();
        assert_eq!((told.title, told.version.as_str()), ("uc", "1.1.0"));
        assert_eq!(told.top, "UnrealChampionshipPC-1.1.0/");

        assert_eq!(recognise(built[..1].iter().copied(), "a.zip"), None);
        let other = ["maps/dm-ucc2_recomp.exe", "readme.txt"];
        assert_eq!(recognise(other.into_iter(), "uc2.zip"), None);
    }

    #[test]
    fn it_lies_beside_the_known_one_and_one_click_leads_back() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let known = Port::tested("uc2");
        let put = |file: &Path, text: &str| {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        put(&known.program(data), "known");
        put(
            &known.root(data).join(super::super::port::READY),
            known.version,
        );
        assert!(known.is_playable(data) && state("uc2", data).is_none());

        let brought = data.join("UC2Recomp-v0.7.0");
        put(&brought.join("ucc2_recomp.exe"), "brought");
        let release = Release {
            title: "uc2",
            version: "0.7.0".to_owned(),
            top: String::new(),
        };
        take(&release, &brought, data, &Cancel::default(), &mut |_| true).unwrap();
        let now = state("uc2", data).unwrap();
        assert!(now.used && !now.ready, "it was not looked at yet");
        assert_eq!(known.built(data).as_deref(), Some(known.version));

        let tried = wanted("uc2", data).unwrap();
        assert_eq!(fs::read_to_string(tried.program(data)).unwrap(), "brought");
        put(&tried.root(data).join(super::super::port::READY), "0.7.0");
        assert_eq!(known.built(data).as_deref(), Some("0.7.0"));
        assert_eq!(known.place(data), None, "no music came off a disc");

        choose("uc2", data, false).unwrap();
        assert_eq!(known.built(data).as_deref(), Some(known.version));
        assert_eq!(fs::read_to_string(known.program(data)).unwrap(), "known");
        choose("uc2", data, true).unwrap();
        remove("uc2", data).unwrap();
        assert_eq!(state("uc2", data), None);
        assert!(known.is_ready(data) && brought.is_dir());
        assert_eq!(known.built(data).as_deref(), Some(known.version));
    }
}
