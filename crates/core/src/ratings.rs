// SPDX-License-Identifier: GPL-3.0-only

//! How well each version of a game runs, as tried by the people who make
//! Deck16. Only what somebody has seen running is in `ratings.json`: a
//! version without an entry has not been tried on that system.
//!
//! The numbers are those of the built-in screen of a Mac with an M1 Pro and
//! 16 GB, the game over the whole of it. Over 60 they are the average of its
//! runs.
//!
//! Those of Windows were counted on a laptop with nothing but the graphics of
//! its processor (Intel UHD 620, 1920 x 1080), in a fight with bots, each the
//! average of a run: the slowest and the quickest of the levels that suit such
//! a machine, without Maximum where that is meant for a card of its own.
//!
//! * `perfect`: a steady 60 pictures a second, and nothing wrong with it.
//! * `great`: 30 and more, or small faults that do not matter for playing.
//! * `playable`: it stutters or shows faults, and can be played all the same.
//! * `not-recommended`: below 30, or it falls over, or no match begins.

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
    /// Pictures a second, the fewest and the most that were usual.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<[u32; 2]>,
    /// The size of the picture they were counted in, width and height, where
    /// that was a match, with bots where the game has them, and the numbers
    /// are shown as they are:
    /// twice the same number is what it showed on the whole, two are the
    /// slowest and the quickest of its maps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[u32; 2]>,
    /// Whether that was in a match. Otherwise it was in the menus only.
    pub in_match: bool,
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
    fn the_words_fit_the_numbers() {
        for rated in RATINGS.iter() {
            let Some([fewest, most]) = rated.fps else {
                assert!(rated.rating >= Rating::Playable, "{rated:?}");
                continue;
            };
            assert!(fewest <= most, "{rated:?}");
            assert!(rated.size.is_none() || rated.in_match, "{rated:?}");
            // Over 60 the page says "around", and that is one number.
            assert!(most <= 60 || fewest == most, "{rated:?}");
            match rated.rating {
                // Held to 60, a game shows 59 and a bit on the counter.
                Rating::Perfect => assert!(fewest >= 59 && rated.in_match, "{rated:?}"),
                Rating::Great => assert!(fewest >= 30, "{rated:?}"),
                Rating::Playable | Rating::NotRecommended => {}
            }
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
