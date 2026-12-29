// SPDX-License-Identifier: GPL-3.0-only

//! How well each version of a game runs, as tried by the people who make
//! Deck16. Only what somebody has seen running is in `ratings.json`: a
//! version without an entry has not been tried on that system.
//!
//! Seen on one computer for each system: a Mac with an M1 Pro, one with a
//! Radeon RX 6700 XT for Windows, and for Linux a laptop with nothing but the
//! graphics of its processor (Intel UHD 620). How many pictures a second it
//! was is not said: every computer shows others.
//!
//! * `perfect`: a steady 60 pictures a second, and nothing wrong with it.
//! * `great`: 30 and more, or small faults that do not matter for playing.
//! * `playable`: it stutters or shows faults, and can be played all the same.
//! * `not-recommended`: below 30, or it falls over, or no match begins.
//!
//! For Windows the last word had the one who played there. What was not
//! measured in a match is marked as `judged`, and says so.

use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

use crate::platform::Os;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rating {
    Perfect,
    Great,
    Playable,
    NotRecommended,
}

/// What there is to know besides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Note {
    /// The console itself drew no more than this.
    ConsoleSpeed,
    /// The processor has to translate the game, which takes too long.
    Translated,
    /// Its sound holds the game up.
    Sound,
    /// It ends by itself after a while.
    FallsOver,
    /// It fell over once, and nobody has proven that it no longer does. The
    /// port for computers is the better choice.
    MayFallOver,
    /// Large maps run far slower than small ones.
    LargeMaps,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rated {
    /// The id of the game or console title, or of what is a game beside one.
    pub title: String,
    #[serde(skip_serializing)]
    pub os: Os,
    pub rating: Rating,
    /// Whether it was seen in a match. Otherwise it was in the menus only.
    pub in_match: bool,
    /// Given by judgement: no match of it was measured on this system.
    #[serde(default)]
    pub judged: bool,
    /// For a console title: about its port for computers, not its emulator.
    #[serde(default)]
    pub port: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
    /// The version of the game that runs best on this system.
    #[serde(default)]
    pub recommended: bool,
    /// Only on a Mac that can, or that cannot, run Mach9, see
    /// [`crate::wine`]. Left out: on every one.
    #[serde(default, skip_serializing)]
    pub mach9: Option<bool>,
}

static RATINGS: LazyLock<Vec<Rated>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("ratings.json")).expect("the list is checked by a test")
});

/// What has been tried on a system.
pub fn ratings(os: Os) -> Vec<&'static Rated> {
    let here = |rated: &&Rated| {
        rated.os == os
            && rated
                .mach9
                .is_none_or(|needed| needed == crate::wine::is_quick_mac())
    };
    RATINGS.iter().filter(here).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_perfect_was_seen_in_a_match_or_says_that_it_was_judged() {
        for rated in RATINGS.iter() {
            assert!(
                rated.rating != Rating::Perfect || rated.in_match || rated.judged,
                "{rated:?}"
            );
        }
    }

    #[test]
    fn every_version_is_rated_once_and_nothing_bad_is_recommended() {
        for (at, rated) in RATINGS.iter().enumerate() {
            let again = RATINGS[..at]
                .iter()
                .filter(|other| other.mach9.is_none() || other.mach9 == rated.mach9)
                .any(|other| {
                    (&other.title, other.os, other.port) == (&rated.title, rated.os, rated.port)
                });
            assert!(!again, "{rated:?}");
            assert!(
                !rated.recommended || rated.rating <= Rating::Great,
                "{rated:?}"
            );
        }
    }
}
