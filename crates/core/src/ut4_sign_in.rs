// SPDX-License-Identifier: GPL-3.0-only

//! Whether Unreal Tournament 4 starts signed in on a Mac.
//!
//! The game notes something by which it is let in again. Where its server
//! does not take that any more, the window that asks for the password came at
//! every start. So Deck16 lets the game try, reads in its log whether that
//! went well, and does not let it try once more with what was refused. What
//! the game noted opens the account: it is only looked at, and of it no more
//! than a checksum is written down.

use crate::play::Place;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const NOTE: &str = "deck16-sign-in.json";
/// What the game writes when somebody is signed in: the first player, and
/// the engine's number for that.
const SIGNED_IN: &str = "[LoginStatusChanged]*** - User 0 - 2";

/// What it writes when its menu stands.
const IN_MENU: &str = "seconds to LoadMap(/Game/RestrictedAssets/Maps/UT-Entry";
/// Seconds in the menu after which it would be signed in.
const LONG_ENOUGH: i64 = 15;

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Note {
    /// The checksum of what was tried last.
    tried: String,
    /// The game has been started with it, and how that went is not known yet.
    open: bool,
    refused: bool,
}

/// What the game noted about the user who asked it to.
fn noted(settings: &Path) -> Option<String> {
    let (text, _) = crate::screen::read(&settings.join("Engine.ini")).ok()?;
    let section = "/Script/UnrealTournament.UTLocalPlayer";
    let noted = crate::screen::value_of(&text, section, "LastEpicRememberMeToken")?;
    let noted = noted.trim().trim_matches('"');
    (!noted.is_empty()).then(|| noted.to_owned())
}

/// Whether the game was asked to remember who signed in.
pub(crate) fn is_remembered(place: &Place) -> bool {
    let folders = crate::online::settings_folders("ut4", place);
    folders.iter().any(|folder| noted(folder).is_some())
}

/// Whether the start that follows is to sign in. `offline`: it does not in
/// any case, and only what the last one brought is looked at.
pub(crate) fn tries(place: &Place, offline: bool) -> bool {
    let mut tries = false;
    for folder in crate::online::settings_folders("ut4", place) {
        tries |= in_folder(&folder, offline);
    }
    tries
}

fn in_folder(settings: &Path, offline: bool) -> bool {
    // "Saved/Config/WindowsNoEditor", and beside "Config" the logs.
    let Some(saved) = settings.ancestors().nth(2) else {
        return false;
    };
    let file = saved.join(NOTE);
    let before = fs::read(&file).ok();
    let mut note: Note = before
        .as_deref()
        .and_then(|text| serde_json::from_slice(text).ok())
        .unwrap_or_default();
    match outcome(&saved.join("Logs/UnrealTournament.log")) {
        Outcome::SignedIn => {
            note.refused = false;
            note.open = false;
        }
        Outcome::Refused if std::mem::take(&mut note.open) => note.refused = true,
        _ => {}
    }
    let now = noted(settings).map(|noted| crate::online::hash(noted.as_bytes()));
    let tries = match now {
        Some(now) if !offline && (now != note.tried || !note.refused) => {
            note = Note {
                tried: now,
                open: true,
                refused: false,
            };
            true
        }
        _ => false,
    };
    let text = serde_json::to_vec(&note).unwrap_or_default();
    if before.as_deref() == Some(&text[..]) || note == Note::default() {
        return tries;
    }
    // Where it cannot be written down that it was tried, it would be tried
    // again and again.
    write(&file, &text) && tries
}

fn write(file: &PathBuf, text: &[u8]) -> bool {
    match file.is_file() {
        true => crate::screen::replace(file, text).is_ok(),
        false => fs::write(file, text).is_ok(),
    }
}

#[derive(Debug, PartialEq)]
enum Outcome {
    SignedIn,
    /// It stood in its menu, long enough to be let in, and was not.
    Refused,
    /// It ended before that: closed at once, or it fell over.
    Unknown,
}

fn outcome(log: &Path) -> Outcome {
    let Ok(text) = fs::read(log) else {
        return Outcome::Unknown;
    };
    let text = String::from_utf8_lossy(&text);
    if text.contains(SIGNED_IN) {
        return Outcome::SignedIn;
    }
    let menu = text.lines().find(|line| line.contains(IN_MENU));
    let last = text.lines().rev().find_map(second);
    match (menu.and_then(second), last) {
        (Some(menu), Some(last)) if (last - menu).rem_euclid(DAY) >= LONG_ENOUGH => {
            Outcome::Refused
        }
        _ => Outcome::Unknown,
    }
}

const DAY: i64 = 24 * 60 * 60;

/// The second of the day of a line: "[2026.12.28-11.31.37:395][  0]...".
fn second(line: &str) -> Option<i64> {
    let time = line.strip_prefix('[')?.split_once('-')?.1.get(..8)?;
    let mut parts = time.split('.').map(|part| part.parse::<i64>().ok());
    Some((parts.next()?? * 60 + parts.next()??) * 60 + parts.next()??)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_refused_is_not_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("Saved");
        let settings = saved.join("Config/WindowsNoEditor");
        fs::create_dir_all(&settings).unwrap();
        fs::create_dir_all(saved.join("Logs")).unwrap();
        let remember = |noted: &str| {
            let text = format!(
                "[/Script/UnrealTournament.UTLocalPlayer]\nLastEpicRememberMeToken={noted}\n"
            );
            fs::write(settings.join("Engine.ini"), text).unwrap();
        };
        let log = |text: &str| fs::write(saved.join("Logs/UnrealTournament.log"), text).unwrap();
        let well = format!("[1]UT: ***{SIGNED_IN}\r\n");
        let menu = |left: &str| {
            format!(
                "[2026.12.28-23.59.50:395][  0]LogLoad: Took 0.714758 {IN_MENU})\r\n\
                 [2026.12.{left}:001][  9]LogExit: Exiting.\r\n"
            )
        };
        let nobody = menu("29-00.00.20");

        // Nobody asked for it.
        assert!(!in_folder(&settings, false));
        assert!(!saved.join(NOTE).exists());

        // It works, again and again, also with a map of one's own between.
        remember("first");
        assert!(in_folder(&settings, false));
        log(&well);
        assert!(in_folder(&settings, false));
        assert!(!in_folder(&settings, true));
        log("nobody");
        assert!(in_folder(&settings, false));

        // Closed before it could be let in, or it fell over: tried again.
        log(&menu("28-23.59.53"));
        assert!(in_folder(&settings, false));
        log("nobody");
        assert!(in_folder(&settings, false));

        // Refused: the window came once, and not again.
        log(&nobody);
        assert!(!in_folder(&settings, false));
        assert!(!in_folder(&settings, false));

        // Signed in by hand since, the same or another.
        log(&well);
        assert!(in_folder(&settings, false));
        log(&nobody);
        assert!(!in_folder(&settings, false));
        remember("second");
        assert!(in_folder(&settings, false));

        // Nothing of what opens the account is written down.
        let note = fs::read_to_string(saved.join(NOTE)).unwrap();
        assert!(!note.contains("second") && !note.contains("first"));
    }
}
