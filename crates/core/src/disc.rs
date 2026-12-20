// SPDX-License-Identifier: GPL-3.0-only

//! Installing a game from the user's own original disc.
//!
//! Some games can neither be downloaded nor unpacked by Deck16. For these the
//! disc's own setup does the work, as it did back then: Deck16 puts the image
//! of the disc into Windows, finds the setup on it and starts it. The setup
//! asks for the key and the folder itself, and [`crate::play`] finds the
//! game afterwards.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use crate::wine;

#[derive(Debug, thiserror::Error)]
pub enum DiscError {
    #[error("{0} is not installed from a disc on this system")]
    NotPossible(String),
    #[error("{0} cannot be opened as a disc")]
    NotOpened(PathBuf),
    #[error("there is no setup on {0}")]
    WithoutSetup(PathBuf),
    #[error("{0} did not start")]
    NotStarted(PathBuf),
}

stable_codes! {
    /// Stable identifier of the failure.
    DiscError {
        DiscError::NotPossible(_) => "disc-not-possible",
        DiscError::NotOpened(_) => "disc-not-opened",
        DiscError::WithoutSetup(_) => "disc-without-setup",
        DiscError::NotStarted(_) => "setup-not-started",
    }
}

/// The games that are installed by the setup on their own disc.
const GAMES: [&str; 3] = ["unreal2", "ut2003", "ut3"];

/// Starts the setup of a game from what the user chose: the images of its
/// discs, all of them at once or only the first, or a setup program.
pub fn start_setup(game: &str, chosen: &[PathBuf]) -> Result<(), DiscError> {
    if !(cfg!(windows) || wine::runs(game)) || !GAMES.contains(&game) || chosen.is_empty() {
        return Err(DiscError::NotPossible(game.to_owned()));
    }
    // A program is there beside images if a disc came as loose files.
    let (programs, images): (Vec<&PathBuf>, Vec<&PathBuf>) =
        chosen.iter().partition(|file| has_ending(file, &["exe"]));
    let setup = match images.as_slice() {
        [] => programs[0].clone(),
        images => {
            // Every disc goes in first: the setup asks for the others later.
            let mut discs = Vec::new();
            for &image in images {
                // With the setup at hand an image is only a help.
                if !programs.is_empty() {
                    let _ = insert(image);
                    continue;
                }
                if !has_ending(image, &["iso", "img"]) || !image.is_file() {
                    return Err(DiscError::NotOpened(image.clone()));
                }
                let disc = insert(image).ok_or_else(|| DiscError::NotOpened(image.clone()))?;
                discs.push(disc);
            }
            discs
                .iter()
                .find_map(|disc| find_setup(disc))
                .or_else(|| programs.first().map(|program| program.to_path_buf()))
                .ok_or_else(|| DiscError::WithoutSetup(images[0].clone()))?
        }
    };
    let Some(process) = run(game, &setup) else {
        return Err(DiscError::NotStarted(setup));
    };
    let mut all = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    all.insert(game.to_owned(), (setup, process));
    Ok(())
}

fn has_ending(path: &Path, endings: &[&str]) -> bool {
    path.extension().is_some_and(|found| {
        endings
            .iter()
            .any(|ending| found.eq_ignore_ascii_case(ending))
    })
}

/// The setup of a disc: what the disc itself starts, or else `Setup.exe`.
pub(crate) fn find_setup(disc: &Path) -> Option<PathBuf> {
    entry(disc, "setup.exe").or_else(|| {
        let text = fs::read(entry(disc, "autorun.inf")?).ok()?;
        let text = String::from_utf8_lossy(&text);
        let program = text.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            name.trim()
                .eq_ignore_ascii_case("open")
                .then(|| value.trim().trim_matches('"'))
        })?;
        let program = Path::new(program);
        // Only what is on the disc, whatever the file says.
        let inside = program
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
        let program = disc.join(program);
        (inside && has_ending(&program, &["exe"]) && program.is_file()).then_some(program)
    })
}

/// A file in a directory, however its name is written.
pub(crate) fn entry(directory: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(directory)
        .ok()?
        .flatten()
        .find(|entry| entry.file_name().eq_ignore_ascii_case(name))
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
}

#[cfg(windows)]
use crate::windows::insert_disc as insert;

#[cfg(windows)]
fn run(_: &str, setup: &Path) -> Option<Option<u32>> {
    crate::windows::open_program(setup).then_some(None)
}

/// The setups that were started, by game, with the process of each. That
/// process may only hand over to another one.
static STARTED: Mutex<BTreeMap<String, (PathBuf, Option<u32>)>> = Mutex::new(BTreeMap::new());

fn started(game: &str) -> Option<(PathBuf, Option<u32>)> {
    let all = STARTED.lock().unwrap_or_else(|e| e.into_inner());
    all.get(game).cloned()
}

/// Whether the setup of a game is at work, perhaps waiting for the user.
pub fn setup_is_open(game: &str) -> bool {
    #[cfg(windows)]
    {
        let own = started(game).and_then(|(setup, _)| Some(setup.file_name()?.to_owned()));
        crate::windows::is_running("setup.exe".as_ref())
            || own.is_some_and(|name| crate::windows::is_running(&name))
    }
    #[cfg(not(windows))]
    {
        wine::runs(game) && wine::is_busy(game, &crate::play::environment)
    }
}

/// Whether any of them is.
pub fn any_setup_is_open() -> bool {
    GAMES.iter().any(|game| setup_is_open(game))
}

/// The process a setup was started as, to bring its window to the front.
pub fn setup_process(game: &str) -> Option<u32> {
    started(game)?.1
}

#[cfg(not(windows))]
fn insert(_: &Path) -> Option<PathBuf> {
    None
}

#[cfg(not(windows))]
fn run(game: &str, setup: &Path) -> Option<Option<u32>> {
    let command = wine::setup_command(game, setup, &crate::play::environment)?;
    let mut child = crate::play::launch(command).ok()?;
    let process = child.id();
    // Without this it stays in the list of processes when it has ended.
    std::thread::spawn(move || child.wait());
    Some(Some(process))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setup_is_found_however_it_is_written() {
        let disc = tempfile::tempdir().unwrap();
        let root = disc.path();
        assert_eq!(find_setup(root), None);

        fs::create_dir(root.join("Install")).unwrap();
        fs::write(root.join("Install/Start.exe"), "").unwrap();
        fs::write(
            root.join("AutoRun.inf"),
            "[autorun]\r\nicon=a.ico\r\nOPEN = Install/Start.exe\r\n",
        )
        .unwrap();
        assert_eq!(find_setup(root), Some(root.join("Install/Start.exe")));

        fs::write(root.join("SETUP.EXE"), "").unwrap();
        assert_eq!(find_setup(root), Some(root.join("SETUP.EXE")));
    }

    #[test]
    fn a_disc_cannot_start_anything_outside_itself() {
        let both = tempfile::tempdir().unwrap();
        let disc = both.path().join("disc");
        fs::create_dir(&disc).unwrap();
        let outside = both.path().join("other.exe");
        fs::write(&outside, "").unwrap();
        for program in ["../other.exe", outside.to_str().unwrap(), "readme.txt"] {
            fs::write(disc.join("autorun.inf"), format!("open={program}")).unwrap();
            assert_eq!(find_setup(&disc), None, "{program}");
        }
    }

    #[test]
    fn only_images_and_only_for_games_without_another_way() {
        let refused = |game, files: &[PathBuf]| start_setup(game, files).unwrap_err().code();
        assert_eq!(refused("ut99", &["a.iso".into()]), "disc-not-possible");
        assert_eq!(refused("ut2003", &[]), "disc-not-possible");
        #[cfg(windows)]
        for wrong in ["a.bin", "a.cue", "missing.iso"] {
            assert_eq!(refused("ut2003", &[wrong.into()]), "disc-not-opened");
        }
    }
}
