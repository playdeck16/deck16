// SPDX-License-Identifier: GPL-3.0-only

//! The key of a game from the shop, for the games Deck16 installs without
//! their own setup.
//!
//! The setup would ask for it and write it into the registry, and the game
//! looks for it there at every start. Deck16 asks instead and writes it to
//! the same place, and nowhere else: the key is in no log and no settings of
//! Deck16. Whether it is a real one the game decides, as ever; Deck16 only
//! looks whether it is written like one.

use crate::install::own::app_key;
use crate::install::InstallError;
use crate::play::environment;
use crate::wine;

const NAME: &str = "CDKey";
/// Four groups of five.
const GROUPS: usize = 4;
const LENGTH: usize = 5;

/// The games whose key Deck16 asks for here.
fn asks(game: &str) -> Option<String> {
    (game == "ut2003" && wine::runs(game)).then(|| app_key("UT2003"))
}

/// Whether Deck16 can write down the key of this game here.
pub fn takes(game: &str) -> bool {
    asks(game).is_some()
}

/// Whether an installed game still needs its key.
pub fn missing(game: &str) -> bool {
    asks(game).is_some_and(|key| {
        wine::noted(game, &key, NAME, &environment).is_none_or(|value| value.trim().is_empty())
    })
}

/// The key as the game wants it, however it was typed. `None`: it cannot be
/// one.
fn tidy(typed: &str) -> Option<String> {
    let signs: Vec<char> = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if signs.len() != GROUPS * LENGTH || !signs.iter().all(char::is_ascii_alphanumeric) {
        return None;
    }
    let groups: Vec<String> = signs
        .chunks(LENGTH)
        .map(|group| group.iter().collect())
        .collect();
    Some(groups.join("-"))
}

/// Whether this is written like a key.
pub fn looks_right(typed: &str) -> bool {
    tidy(typed).is_some()
}

/// Writes the key down for the game. False: it is not written like one. Not
/// to be called while the game is running.
pub fn set(game: &str, typed: &str) -> Result<bool, InstallError> {
    let key = asks(game).ok_or_else(|| InstallError::NotPossible(game.to_owned()))?;
    let Some(value) = tidy(typed) else {
        return Ok(false);
    };
    wine::note(game, &key, &[(NAME, value.into())])?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_tidied_and_nonsense_refused() {
        let wanted = Some("ABCDE-12345-FGHIJ-67890".to_owned());
        assert_eq!(tidy("ABCDE-12345-FGHIJ-67890"), wanted);
        assert_eq!(tidy(" abcde12345 fghij-67890\n"), wanted);
        assert_eq!(tidy("ABCDE-12345-FGHIJ-6789"), None);
        assert_eq!(tidy("ABCDE-12345-FGHIJ-6789\u{e4}"), None);
        assert_eq!(tidy(""), None);
    }
}
