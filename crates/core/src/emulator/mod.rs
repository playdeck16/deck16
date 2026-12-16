// SPDX-License-Identifier: GPL-3.0-only

//! The Unreal titles that exist only for consoles, and the programs that run
//! them.
//!
//! The emulators come from the releases of their own projects. Which file
//! that is and what it must be is fixed in `emulators.json`, which is part of
//! this program; nothing else is ever fetched. Games and the system files of
//! a console always come from the user. Deck16 recognises them, remembers
//! where they are, and says what is missing. It neither offers nor copies
//! them.

pub mod recognise;
pub(crate) mod set_up;

pub use set_up::{set_up, Consoles, Taken, TitleState, DIR_NAME, FILE_NAME};

use serde::Deserialize;
use std::sync::LazyLock;

use crate::platform::{Arch, Os};

/// One file of a release.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub os: Os,
    /// Where the program runs. Two for one that has both in it.
    pub arch: Vec<Arch>,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    /// The program in it, or the name a file that is the program itself gets.
    pub program: String,
    /// Made for Intel Macs. On others the system has to translate it.
    #[serde(default)]
    pub rosetta: bool,
    /// Falls over now and then with a game on its command line, so it gets
    /// the game once it runs, like from a double click in the Finder.
    #[serde(default)]
    pub game_later: bool,
}

/// Something without an owner that an emulator needs besides itself, from
/// the same project.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Supplement {
    /// The file in the archive.
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// The arguments for starting a game. `{data}` is the folder for settings and
/// saves, `{game}` the game.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub before: Vec<String>,
    pub fullscreen: Vec<String>,
    pub window: Vec<String>,
    pub game: Vec<String>,
}

/// A program that runs the games of a console.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Emulator {
    pub id: String,
    pub name: String,
    pub version: String,
    pub licence: String,
    pub console: recognise::Console,
    /// The pages of the titles it runs.
    pub titles: Vec<String>,
    /// What the user has to bring besides the game.
    pub needs: Vec<recognise::SystemFile>,
    pub start: Start,
    pub files: Vec<Supplement>,
    pub builds: Vec<Build>,
}

static EMULATORS: LazyLock<Vec<Emulator>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("emulators.json")).expect("the list is checked by a test")
});

/// Every emulator Deck16 knows.
pub fn emulators() -> &'static [Emulator] {
    &EMULATORS
}

impl Emulator {
    /// The emulator for a console.
    pub fn of(console: recognise::Console) -> Option<&'static Emulator> {
        EMULATORS
            .iter()
            .find(|emulator| emulator.console == console)
    }

    /// The emulator for a title, by the name of its page.
    pub fn for_title(title: &str) -> Option<&'static Emulator> {
        EMULATORS
            .iter()
            .find(|emulator| emulator.titles.iter().any(|known| known == title))
    }

    /// The file for a machine.
    pub fn build(&self, os: Os, arch: Arch) -> Option<&Build> {
        self.builds
            .iter()
            .find(|build| build.os == os && build.arch.contains(&arch))
    }
}

#[cfg(test)]
mod tests {
    use super::recognise::Console;
    use super::*;

    #[test]
    fn every_build_is_pinned_to_a_release_of_its_project() {
        for emulator in emulators() {
            let files = emulator.files.iter().map(|file| (&file.url, &file.sha256));
            let builds = emulator.builds.iter().map(|file| (&file.url, &file.sha256));
            for (url, sha256) in files.chain(builds) {
                assert!(url.starts_with("https://github.com/"), "{url}");
                assert_eq!(sha256.len(), 64);
                assert!(sha256.bytes().all(|c| c.is_ascii_hexdigit()));
            }
            for build in &emulator.builds {
                let url = &build.url;
                assert!(url.contains("/releases/download/"), "{url}");
                assert!(url.contains(&emulator.version), "{url}");
                assert!(build.size > 1_000_000);
                assert!(!build.arch.is_empty());
            }
        }
    }

    #[test]
    fn each_console_has_one_on_the_usual_machines() {
        for console in [Console::Xbox, Console::PlayStation2, Console::Dreamcast] {
            let emulator = Emulator::of(console).unwrap();
            for os in Os::ALL {
                assert!(emulator.build(os, Arch::X86_64).is_some(), "{console:?}");
            }
            // PCSX2 runs there too, translated by the system.
            assert!(emulator.build(Os::Macos, Arch::Arm64).is_some());
        }
    }
}
