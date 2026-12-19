// SPDX-License-Identifier: GPL-3.0-only

//! Matches recorded by the games themselves, with `demorec` in their
//! console: which there are, and how a game is started with one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::play::Place;

/// The line of console commands the game runs at its start.
const FILE: &str = "deck16-demo.txt";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Demo {
    /// As the game calls it, without its ending.
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    /// When it was recorded, in seconds since 1970.
    pub time: u64,
    /// The game can be started with it: its name says nothing the console
    /// would take for something else.
    pub playable: bool,
}

/// Where a game keeps its recordings, and how they end.
fn kept(game: &str, place: &Place) -> Option<(PathBuf, &'static str)> {
    let system = place.settings.as_ref()?.parent()?;
    match game {
        "ut99" => Some((system.to_owned(), "dem")),
        "ut2004" => Some((system.parent()?.join("Demos"), "demo4")),
        _ => None,
    }
}

/// The recordings of a game, the newest first. `None` for a game without.
pub fn list(game: &str, place: &Place) -> Option<Vec<Demo>> {
    let (folder, ending) = kept(game, place)?;
    let mut demos: Vec<Demo> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let right = path.extension()?.eq_ignore_ascii_case(ending);
            let meta = entry.metadata().ok()?;
            if !right || !meta.is_file() {
                return None;
            }
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let time = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some(Demo {
                playable: is_plain(&name),
                name,
                path,
                size: meta.len(),
                time: time.as_secs(),
            })
        })
        .collect();
    demos.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.name.cmp(&b.name)));
    Some(demos)
}

fn is_plain(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_+.()[]".contains(c);
    !name.is_empty() && !name.starts_with(['-', '.']) && name.chars().all(plain)
}

/// Lets the game begin with a recording: puts the command into the file it
/// runs at its start, one that is already among the arguments or its own.
pub fn prepare(
    game: &str,
    place: &Place,
    name: &str,
    arguments: &mut Vec<String>,
) -> io::Result<()> {
    let known = list(game, place)
        .into_iter()
        .flatten()
        .any(|demo| demo.playable && demo.name == name);
    let system = place.settings.as_ref().and_then(|file| file.parent());
    let Some(system) = system.filter(|_| known) else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "there is no such recording",
        ));
    };
    run_at_start(system, &format!("demoplay {name}\n"), arguments)
}

/// Wakes the recorder of Unreal Tournament, which lives in the menu and
/// starts with it: in a game that begins on a map or a server the menu is
/// not made before somebody opens it. The command makes it, and shows the
/// objectives in an assault, as the game does there anyway.
pub fn wake(game: &str, place: &Place, arguments: &mut Vec<String>) -> io::Result<()> {
    let system = place.settings.as_ref().and_then(|file| file.parent());
    match system.filter(|_| game == "ut99") {
        Some(system) => run_at_start(system, "ShowObjectives\n", arguments),
        None => Ok(()),
    }
}

/// Adds a console command to those the game runs at its start.
fn run_at_start(system: &Path, command: &str, arguments: &mut Vec<String>) -> io::Result<()> {
    let first = arguments
        .iter()
        .find_map(|argument| argument.strip_prefix("-exec="))
        .map(str::to_owned);
    match first {
        Some(first) => {
            let file = system.join(first);
            fs::write(&file, fs::read_to_string(&file)? + command)
        }
        None => {
            arguments.push(format!("-exec={FILE}"));
            fs::write(system.join(FILE), command)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_begins_with_a_recording_that_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("System");
        fs::create_dir_all(&system).unwrap();
        for name in ["final.dem", "two words.dem", "UnrealTournament.ini"] {
            fs::write(system.join(name), "x").unwrap();
        }
        let place = Place {
            install_dir: dir.path().into(),
            data_dir: dir.path().into(),
            executable: system.join("UnrealTournament.exe"),
            settings: Some(system.join("UnrealTournament.ini")),
        };
        let demos = list("ut99", &place).unwrap();
        let names: Vec<_> = demos
            .iter()
            .map(|d| (d.name.as_str(), d.playable))
            .collect();
        assert_eq!(names, [("final", true), ("two words", false)]);
        assert_eq!(list("ut3", &place), None);

        let mut arguments = Vec::new();
        prepare("ut99", &place, "final", &mut arguments).unwrap();
        assert_eq!(arguments, ["-exec=deck16-demo.txt"]);
        // Beside what the game runs at its start anyway.
        fs::write(system.join("first.txt"), "togglefullscreen\n").unwrap();
        let mut arguments = vec!["-exec=first.txt".to_owned()];
        prepare("ut99", &place, "final", &mut arguments).unwrap();
        assert_eq!(arguments.len(), 1);
        let text = fs::read_to_string(system.join("first.txt")).unwrap();
        assert_eq!(text, "togglefullscreen\ndemoplay final\n");
        wake("ut2004", &place, &mut arguments).unwrap();
        wake("ut99", &place, &mut arguments).unwrap();
        let text = fs::read_to_string(system.join("first.txt")).unwrap();
        assert!(text.ends_with("demoplay final\nShowObjectives\n"));
        assert!(prepare("ut99", &place, "two words", &mut arguments).is_err());
        assert!(prepare("ut99", &place, "other", &mut arguments).is_err());
    }
}
