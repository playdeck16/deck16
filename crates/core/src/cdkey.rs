// SPDX-License-Identifier: GPL-3.0-only

//! The key of a game from the shop, for the games Deck16 installs without
//! their own setup.
//!
//! The setup would ask for it and write it into the registry, and the game
//! looks for it there at every start. Deck16 asks instead and writes it to
//! the same place, and nowhere else: the key is in no log and no settings of
//! Deck16. Whether it is a real one the game decides, as ever; Deck16 only
//! looks whether it is written like one.
//!
//! UT3 has no setup that would ask. It shows a page of its own at its first
//! start and keeps the key in its settings, locked by Windows for this one
//! user. Deck16 has it locked in the same way, see packaging/wine/key.c.

use std::fs;
use std::io;
use std::path::Path;

use crate::install::own::app_key;
use crate::install::InstallError;
use crate::online;
use crate::play::{environment, Place};
use crate::wine;

const NAME: &str = "CDKey";
/// Every key has four groups.
const GROUPS: usize = 4;

/// Where UT3 keeps its key.
const UT3_SECTION: &str = "OnlineSubsystemGameSpy.OnlineSubsystemGameSpy";
const UT3_NAME: &str = "EncryptedProductKey";

/// Where a game looks for its key.
enum Home {
    /// The registry, below this key.
    Registry(String),
    /// The settings of UT3.
    Settings,
}

/// The games whose key Deck16 asks for here.
fn asks(game: &str) -> Option<Home> {
    match game {
        _ if !(cfg!(windows) || wine::runs(game)) => None,
        "ut2003" => Some(Home::Registry(app_key("UT2003"))),
        "ut3" => wine::can_lock().then_some(Home::Settings),
        _ => None,
    }
}

/// How many characters a group of its key has.
fn length(game: &str) -> usize {
    if game == "ut3" {
        4
    } else {
        5
    }
}

/// Whether Deck16 can write down the key of this game here.
pub fn takes(game: &str) -> bool {
    asks(game).is_some()
}

/// Whether an installed game still needs its key.
pub fn missing(game: &str, place: &Place) -> bool {
    match asks(game) {
        None => false,
        Some(Home::Registry(key)) => {
            wine::noted(game, &key, NAME, &environment).is_none_or(|value| value.trim().is_empty())
        }
        Some(Home::Settings) => !has_locked(&online::ut3_settings(place)),
    }
}

/// Whether there is a key in the settings the game reads: those of its user,
/// or the ones it makes them from if it has not been started yet.
fn has_locked(files: &[impl AsRef<Path>]) -> bool {
    let Some((defaults, of_users)) = files.split_first() else {
        return false;
    };
    let mut of_users = of_users
        .iter()
        .map(AsRef::as_ref)
        .filter(|file| file.is_file())
        .peekable();
    if of_users.peek().is_some() {
        of_users.any(is_locked_in)
    } else {
        is_locked_in(defaults.as_ref())
    }
}

/// Three digits for every byte. Without a key there is a word instead.
fn is_locked_in(file: &Path) -> bool {
    let Ok(bytes) = fs::read(file) else {
        return false;
    };
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| line.trim().split_once('='))
        .any(|(name, value)| name.trim().eq_ignore_ascii_case(UT3_NAME) && is_locked(value.trim()))
}

fn is_locked(value: &str) -> bool {
    !value.is_empty() && value.len() % 3 == 0 && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// The key as the game wants it, however it was typed. `None`: it cannot be
/// one.
fn tidy(typed: &str, length: usize) -> Option<String> {
    let signs: Vec<char> = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if signs.len() != GROUPS * length || !signs.iter().all(char::is_ascii_alphanumeric) {
        return None;
    }
    let groups: Vec<String> = signs
        .chunks(length)
        .map(|group| group.iter().collect())
        .collect();
    Some(groups.join("-"))
}

/// Whether this is written like a key.
pub fn looks_right(game: &str, typed: &str) -> bool {
    tidy(typed, length(game)).is_some()
}

/// Writes the key down for the game. False: it is not written like one. Not
/// to be called while the game is running.
pub fn set(game: &str, place: &Place, typed: &str) -> Result<bool, InstallError> {
    let home = asks(game).ok_or_else(|| InstallError::NotPossible(game.to_owned()))?;
    let Some(value) = tidy(typed, length(game)) else {
        return Ok(false);
    };
    match home {
        Home::Registry(key) => wine::note(game, &key, &[(NAME, value.into())])?,
        Home::Settings => {
            let files = online::ut3_settings(place);
            let locked = wine::locked(&place.executable, &value).filter(|locked| is_locked(locked));
            if let Some(locked) = locked {
                lay_locked(&files, &locked);
            }
            if !has_locked(&files) {
                return Err(InstallError::Write {
                    path: files.into_iter().next().unwrap_or_default(),
                    source: io::Error::other("the key could not be locked for the game"),
                });
            }
        }
    }
    Ok(true)
}

/// Writes the locked key into all settings that are there.
fn lay_locked(files: &[impl AsRef<Path>], locked: &str) {
    for file in files.iter().map(AsRef::as_ref) {
        let before = fs::metadata(file).and_then(|about| about.modified());
        if !online::with_setting(file, UT3_SECTION, UT3_NAME, locked) {
            continue;
        }
        // The game makes its settings anew when the ones it makes them from
        // are of another time, and what the user has set would be gone.
        if let (Ok(before), Ok(file)) = (before, fs::File::options().write(true).open(file)) {
            let _ = file.set_modified(before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_tidied_and_nonsense_refused() {
        let wanted = Some("ABCDE-12345-FGHIJ-67890".to_owned());
        assert_eq!(tidy("ABCDE-12345-FGHIJ-67890", 5), wanted);
        assert_eq!(tidy(" abcde12345 fghij-67890\n", 5), wanted);
        assert_eq!(tidy("ABCDE-12345-FGHIJ-6789", 5), None);
        assert_eq!(tidy("ABCDE-12345-FGHIJ-6789\u{e4}", 5), None);
        assert_eq!(tidy("", 5), None);
        assert_eq!(
            tidy("abcd1234efgh5678", length("ut3")),
            Some("ABCD-1234-EFGH-5678".to_owned())
        );
        assert!(!looks_right("ut3", "ABCDE-12345-FGHIJ-67890"));
    }

    #[test]
    fn the_key_of_ut3_goes_into_its_settings_and_nothing_else_changes() {
        let folder = tempfile::tempdir().unwrap();
        let files = [folder.path().join("Default"), folder.path().join("User")];
        let text =
            |key: &str| format!("[A]\r\nB=1\r\n[{UT3_SECTION}]\r\n{UT3_NAME}={key}\r\nC=2\r\n");
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_200_000_000);
        fs::write(&files[0], text("NoKeyHere!")).unwrap();
        fs::File::options()
            .write(true)
            .open(&files[0])
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(!has_locked(&files));

        // Not started yet: only the settings it makes its own from.
        lay_locked(&files, "001002255");
        assert!(has_locked(&files));
        assert!(!files[1].exists());
        assert_eq!(fs::read_to_string(&files[0]).unwrap(), text("001002255"));
        let about = fs::metadata(&files[0]).unwrap();
        assert_eq!(about.modified().unwrap(), old);

        // Started without a key: what counts is what the game reads.
        fs::write(&files[1], text("NoKeyHere!")).unwrap();
        assert!(!has_locked(&files));
        lay_locked(&files, "003004005");
        assert!(has_locked(&files));
        assert_eq!(fs::read_to_string(&files[1]).unwrap(), text("003004005"));
    }

    /// Set `DECK16_LOCKER` to the key.exe of packaging/wine and HOME to one
    /// with UT3 in it that may be written to.
    #[test]
    #[ignore = "needs UT3 and its Wine"]
    fn a_made_up_key_is_locked() {
        wine::set_locker(std::env::var_os("DECK16_LOCKER").unwrap().into());
        let folder = crate::play::own_place("ut3", &environment).unwrap();
        let place = Place {
            executable: folder.join("Binaries/UT3.exe"),
            install_dir: folder.clone(),
            data_dir: folder,
            settings: None,
        };
        // Not a key, only written like one.
        assert!(set("ut3", &place, "ABCD-1234-EFGH-5678").unwrap());
        assert!(!missing("ut3", &place));
    }
}
