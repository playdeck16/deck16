// SPDX-License-Identifier: GPL-3.0-only

//! Taking a title for a console off this machine again.
//!
//! What the user brought and still lies where it lay is theirs and stays.
//! What goes is what Deck16 put there: the copy it unpacked from an archive,
//! and the emulator once no other title needs it. The saves of an emulator
//! belong to all its titles, so they only go with the last one.

use std::fs;
use std::path::{Component, Path, PathBuf};

use super::port::Port;
use super::recognise::{playstation3_folder, tracks};
use super::set_up::{program_in_use, saves_dir, Consoles, DIR_NAME, GAMES_DIR_NAME};
use super::Emulator;
use crate::platform::{Arch, Os};
use crate::remove::{files_in, size_of, Plan, RemoveError};
use crate::{play, versions};

/// Everything about one removal.
struct Job {
    emulator: &'static Emulator,
    /// What was unpacked for this title and for nothing else.
    copies: Vec<PathBuf>,
    /// The folders of the emulator, in all its versions.
    programs: Vec<PathBuf>,
    /// Settings and saves, if no other title uses them.
    saves: Option<PathBuf>,
    /// The user's own file or folder.
    stays: Vec<PathBuf>,
    /// The Windows folder of a port, with its settings and saves.
    port_saves: Vec<PathBuf>,
}

impl Job {
    fn new(consoles: &Consoles, title: &str, data_dir: &Path) -> Result<Self, RemoveError> {
        let not_ours = || RemoveError::NotOurs(title.to_owned());
        let emulator = Emulator::for_title(title).ok_or_else(not_ours)?;
        let root = data_dir.join(DIR_NAME);
        let games = root.join(GAMES_DIR_NAME);
        let (mut copies, mut stays) = (Vec::new(), Vec::new());
        if let Some(game) = consoles.game_file(title) {
            match folder_below(&games, game) {
                Some(folder) => {
                    let shared = consoles
                        .all_files_but(title)
                        .any(|file| file.starts_with(&folder));
                    if shared {
                        copies.extend(parts(game));
                    } else {
                        copies.push(folder);
                    }
                }
                None => stays.extend(consoles.place_of(title)),
            }
        }
        // A game on a disk that is not plugged in is still a game: its file
        // is missing, and so is the folder it lies in. Only one whose folder
        // is there without it has gone. What is not known, stays.
        let there = |file: &Path| file.is_file() || !file.parent().is_some_and(Path::is_dir);
        let last = !emulator
            .titles
            .iter()
            .any(|other| other != title && consoles.game_file(other).is_some_and(there));
        let mut programs = Vec::new();
        let mut saves = None;
        if last {
            let (data, begins) = (saves_dir(emulator, data_dir), format!("{}-", emulator.id));
            for entry in fs::read_dir(&root).into_iter().flatten().flatten() {
                let ours = entry.file_name().to_string_lossy().starts_with(&begins);
                if ours && entry.path() != data && entry.file_type().is_ok_and(|kind| kind.is_dir())
                {
                    programs.push(entry.path());
                }
            }
            programs.sort();
            // The copy that Deck16 starts in its place.
            programs.push(crate::early_pads::copy_of(&emulator.id, data_dir));
            saves = Some(data).filter(|data| data.is_dir());
        }
        // A port is built for this title alone.
        let mut port_saves = Vec::new();
        if Port::known(title).is_some() {
            copies.push(super::port::folder(title, data_dir));
            let tried = super::trial::dir_name(title);
            copies.push(super::port::folder(&tried, data_dir));
            if cfg!(target_os = "macos") {
                port_saves.push(crate::wine::folder_in(data_dir, title));
            }
            if cfg!(windows) {
                let own = super::finished::settings(title);
                port_saves.extend(own.and_then(|file| Some(file.parent()?.to_owned())));
                port_saves.extend(super::port::saves_of_built(title));
            }
            port_saves.retain(|folder| folder.is_dir());
        }
        let job = Job {
            emulator,
            port_saves,
            copies: copies.into_iter().filter(|path| path.exists()).collect(),
            programs: programs.into_iter().filter(|path| path.exists()).collect(),
            saves,
            stays,
        };
        if job.places(false).is_empty() && job.stays.is_empty() {
            return Err(not_ours());
        }
        Ok(job)
    }

    fn places(&self, keep_saves: bool) -> Vec<PathBuf> {
        let mut places = self.copies.clone();
        places.extend(self.programs.iter().cloned());
        if !keep_saves {
            places.extend(self.saves.clone());
            places.extend(self.port_saves.iter().cloned());
        }
        places
    }
}

/// The folder right below `games` that `file` is in. `None`: it is elsewhere.
fn folder_below(games: &Path, file: &Path) -> Option<PathBuf> {
    let mut inside = file.strip_prefix(games).ok()?.components();
    if !inside
        .clone()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let first = inside.next()?;
    Some(games.join(first))
}

/// All files of one game, which may be a folder or a list with its tracks.
fn parts(game: &Path) -> Vec<PathBuf> {
    if let Some(folder) = playstation3_folder(game) {
        return vec![folder.to_owned()];
    }
    let mut all = vec![game.to_owned()];
    let lists = fs::read_dir(game.parent().unwrap_or(game))
        .into_iter()
        .flatten()
        .flatten();
    for list in lists.map(|entry| entry.path()) {
        let is_list = list.extension().is_some_and(|ending| {
            ending.eq_ignore_ascii_case("cue") || ending.eq_ignore_ascii_case("gdi")
        });
        let named = if is_list {
            tracks(&list).unwrap_or_default()
        } else {
            Vec::new()
        };
        if list == game || named.iter().any(|track| track == game) {
            // Only what lies beside the list, whatever is written in it.
            all.extend(
                named
                    .into_iter()
                    .filter(|track| track.parent() == game.parent()),
            );
            all.push(list);
        }
    }
    all.sort();
    all.dedup();
    all
}

/// Bytes in files and folders.
fn weight(places: &[PathBuf]) -> u64 {
    places
        .iter()
        .map(|place| {
            if place.is_dir() {
                size_of(&files_in(place))
            } else {
                size_of(std::slice::from_ref(place))
            }
        })
        .sum()
}

/// What removing a title would take away. Changes nothing.
pub fn plan(title: &str, data_dir: &Path) -> Result<Plan, RemoveError> {
    let job = Job::new(&Consoles::load(data_dir), title, data_dir)?;
    let places = job.places(false);
    Ok(Plan {
        game: title.to_owned(),
        frees_keeping: weight(&job.places(true)),
        frees_all: weight(&places),
        places,
        stays: job.stays,
    })
}

/// Takes a title off this machine. With `keep_saves` the settings and saves
/// of its emulator stay for the next time. Answers with the bytes that
/// became free.
pub fn remove(title: &str, data_dir: &Path, keep_saves: bool) -> Result<u64, RemoveError> {
    let consoles = Consoles::load(data_dir);
    let job = Job::new(&consoles, title, data_dir)?;
    let running = job
        .emulator
        .build(Os::current(), Arch::current())
        .is_some_and(|build| play::is_running(&program_in_use(job.emulator, build, data_dir)));
    if running {
        return Err(RemoveError::Running(title.to_owned()));
    }
    let failed = |path: &Path| {
        let path = path.to_owned();
        move |source| RemoveError::Failed { path, source }
    };
    // First it is forgotten: half a game is none.
    Consoles::change(data_dir, |consoles| consoles.forget(title)).map_err(failed(data_dir))?;
    let mut freed = 0;
    for place in job.places(keep_saves) {
        let bytes = weight(std::slice::from_ref(&place));
        match fs::symlink_metadata(&place) {
            Ok(kind) if kind.is_dir() => fs::remove_dir_all(&place),
            Ok(_) => fs::remove_file(&place),
            Err(_) => Ok(()),
        }
        .map_err(failed(&place))?;
        freed += bytes;
    }
    if job.programs.iter().all(|folder| !folder.exists()) && !job.programs.is_empty() {
        versions::forget(data_dir, &job.emulator.id);
    }
    if !job.port_saves.is_empty() && !keep_saves && cfg!(target_os = "macos") {
        crate::wine::tidy(&play::environment);
    }
    Ok(freed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, size: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![7; size]).unwrap();
    }

    /// Two titles of one emulator: one copied by Deck16, one of the user.
    fn two_titles(data: &Path, mine: &Path) -> (String, String, &'static Emulator) {
        let emulator = Emulator::for_title("uc").unwrap();
        let titles: Vec<&String> = emulator.titles.iter().collect();
        let (copied, own) = (titles[0].clone(), titles[1].clone());
        let copy = data.join("emulators/games/pack/game.iso");
        put(&copy, 1000);
        put(mine, 500);
        let program = data.join(format!("emulators/{}-1.0/program", emulator.id));
        put(&program, 300);
        put(
            &data.join(format!("emulators/{}-data/save", emulator.id)),
            20,
        );
        let text = serde_json::json!({ "games": {
            copied.clone(): { "path": copy }, own.clone(): { "path": mine },
        }});
        fs::write(data.join("consoles.json"), text.to_string()).unwrap();
        (copied, own, emulator)
    }

    #[test]
    fn a_title_goes_and_the_files_of_the_user_stay() {
        let dir = tempfile::tempdir().unwrap();
        let (data, mine) = (dir.path().join("data"), dir.path().join("mine/own.iso"));
        let (copied, own, emulator) = two_titles(&data, &mine);

        // Another title needs the emulator, so only the copy goes.
        let first = plan(&copied, &data).unwrap();
        assert_eq!(first.places, [data.join("emulators/games/pack")]);
        assert_eq!((first.frees_keeping, first.frees_all), (1000, 1000));
        assert_eq!(remove(&copied, &data, false).unwrap(), 1000);
        assert!(!data.join("emulators/games/pack").exists());
        assert!(matches!(
            plan(&copied, &data),
            Err(RemoveError::NotOurs(_)) | Ok(Plan { frees_all: 0, .. })
        ));

        // The last one takes the emulator with it. The user's file stays.
        let last = plan(&own, &data).unwrap();
        assert_eq!(last.stays, std::slice::from_ref(&mine));
        assert_eq!((last.frees_keeping, last.frees_all), (300, 320));
        assert_eq!(remove(&own, &data, true).unwrap(), 300);
        assert!(mine.is_file());
        let saves = data.join(format!("emulators/{}-data/save", emulator.id));
        assert!(saves.is_file());
        assert!(!data.join(format!("emulators/{}-1.0", emulator.id)).exists());
        assert_eq!(Consoles::load(&data), Consoles::default());
        // Later also what was kept.
        assert_eq!(remove(&own, &data, false).unwrap(), 20);
        assert!(!saves.exists());
        assert!(plan(&own, &data).is_err());
    }

    #[test]
    fn a_game_on_a_disk_that_is_away_keeps_its_emulator_and_saves() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let disk = dir.path().join("disk");
        let (copied, own, emulator) = two_titles(&data, &disk.join("games/own.iso"));
        let program = data.join(format!("emulators/{}-1.0/program", emulator.id));
        let save = data.join(format!("emulators/{}-data/save", emulator.id));

        // The disk with the other game is pulled out.
        let away = dir.path().join("away");
        crate::patient::rename(&disk, &away).unwrap();
        let first = plan(&copied, &data).unwrap();
        assert_eq!(first.places, [data.join("emulators/games/pack")]);
        assert_eq!(first.frees_all, 1000);

        // A game the user threw away is gone: then this one is the last.
        crate::patient::rename(&away, &disk).unwrap();
        fs::remove_file(disk.join("games/own.iso")).unwrap();
        let last = plan(&copied, &data).unwrap();
        assert_eq!(last.frees_all, 1320);
        assert_eq!(remove(&copied, &data, false).unwrap(), 1320);
        assert!(!program.exists() && !save.exists());
        let _ = own;
    }

    #[test]
    fn two_games_from_one_archive_part_without_harm() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let (copied, own, _) =
            two_titles(&data, &dir.path().join("data/emulators/games/pack/two.iso"));
        assert_eq!(remove(&copied, &data, false).unwrap(), 1000);
        assert!(data.join("emulators/games/pack/two.iso").is_file());
        assert!(plan(&own, &data).unwrap().stays.is_empty());
    }

    #[test]
    fn nothing_outside_the_own_folder_is_a_copy() {
        let games = Path::new("/d/emulators/games");
        for (file, folder) in [
            ("/d/emulators/games/a/b/c.iso", Some("/d/emulators/games/a")),
            ("/d/emulators/games/../../mine/c.iso", None),
            ("/d/mine/c.iso", None),
            ("/d/emulators/games", None),
        ] {
            assert_eq!(
                folder_below(games, Path::new(file)).as_deref(),
                folder.map(Path::new),
                "{file}"
            );
        }
    }
}
