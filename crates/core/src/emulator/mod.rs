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

mod finished;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux_pads;
pub mod picture;
pub mod port;
pub mod ps2_card;
pub mod recognise;
pub mod remove;
pub(crate) mod set_up;
pub mod trial;
pub mod xbox;
pub mod xenia_profile;

pub(crate) use set_up::{components, update};
pub use set_up::{
    mouse_script, set_up, settings_files, wait_for_hand_overs, Consoles, Taken, TitleState,
    DIR_NAME, FILE_NAME,
};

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
    /// Other places that keep the very same file, tried in turn when the
    /// first does not answer.
    #[serde(default)]
    pub mirrors: Vec<String>,
    pub size: u64,
    pub sha256: String,
    /// The program in it, or the name a file that is the program itself gets.
    pub program: String,
    /// The release it is from, where another project makes the emulator
    /// for this system and counts for itself.
    #[serde(default)]
    pub version: Option<String>,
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
    /// Other places that keep the very same file.
    #[serde(default)]
    pub mirrors: Vec<String>,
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
    /// The key that opens its own menu with all settings while a game runs.
    #[serde(default)]
    pub menu_key: Option<String>,
    /// The pages of the titles it runs.
    pub titles: Vec<String>,
    /// What the user has to bring besides the game.
    pub needs: Vec<recognise::SystemFile>,
    pub start: Start,
    pub files: Vec<Supplement>,
    /// The system software of the console, where its maker gives it away
    /// and the emulator puts it in place itself.
    #[serde(default)]
    pub firmware: Option<Supplement>,
    pub builds: Vec<Build>,
}

/// The name under which the versions of the emulator for a title are kept.
pub(crate) fn component_of(title: &str) -> Option<String> {
    Emulator::for_title(title).map(|emulator| emulator.id.clone())
}

static EMULATORS: LazyLock<Vec<Emulator>> = LazyLock::new(|| {
    let fixed = fixed();
    match crate::listed::in_force() {
        Some(list) => with_listed(fixed, list, &crate::app_version()),
        None => fixed,
    }
});

/// The emulators as they are fixed in this program.
fn fixed() -> Vec<Emulator> {
    serde_json::from_str(include_str!("emulators.json")).expect("the list is checked by a test")
}

/// The emulators with the newer versions that a list from Deck16's page
/// names for them ([`crate::listed`]). A file from the list takes the place
/// of the fixed one for the same machines and carries its version; all else
/// stays, and so does every emulator the list says nothing about, or
/// nothing this program can use.
fn with_listed(
    mut emulators: Vec<Emulator>,
    list: &crate::listed::List,
    app: &semver::Version,
) -> Vec<Emulator> {
    for listed in &list.emulators {
        let known = emulators.iter_mut().find(|known| known.id == listed.id);
        let (Some(emulator), true) = (known, listed.is_for(app)) else {
            continue;
        };
        let Some(builds) = listed.builds() else {
            continue;
        };
        for mut build in builds.into_iter().rev() {
            build.version.get_or_insert_with(|| listed.version.clone());
            for fixed in &mut emulator.builds {
                if fixed.os == build.os {
                    fixed.arch.retain(|arch| !build.arch.contains(arch));
                }
            }
            emulator.builds.retain(|fixed| !fixed.arch.is_empty());
            emulator.builds.insert(0, build);
        }
    }
    emulators
}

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

    /// The emulator with a name of its own in the list.
    pub fn by_id(id: &str) -> Option<&'static Emulator> {
        EMULATORS.iter().find(|emulator| emulator.id == id)
    }

    /// The emulator for a title, by the name of its page.
    pub fn for_title(title: &str) -> Option<&'static Emulator> {
        EMULATORS
            .iter()
            .find(|emulator| emulator.titles.iter().any(|known| known == title))
    }

    /// The release a file is from.
    pub fn version_of<'a>(&'a self, build: &'a Build) -> &'a str {
        build.version.as_deref().unwrap_or(&self.version)
    }

    /// The release that runs on this machine.
    pub fn version_here(&self) -> &str {
        match self.build(Os::current(), Arch::current()) {
            Some(build) => self.version_of(build),
            None => &self.version,
        }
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
                assert!(url.contains(emulator.version_of(build)), "{url}");
                assert!(build.size > 1_000_000);
                assert!(!build.arch.is_empty());
            }
        }
    }

    fn listed(text: serde_json::Value) -> crate::listed::List {
        serde_json::from_value(text).unwrap()
    }

    fn mac_build(version: &str, arch: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "os": "macos",
            "arch": arch,
            "url": format!("https://github.com/xemu-project/xemu/releases/download/v{version}/xemu.zip"),
            "size": 22_000_000,
            "sha256": "11".repeat(32),
            "program": "xemu.app/Contents/MacOS/xemu"
        })
    }

    #[test]
    fn a_listed_version_takes_the_place_of_the_fixed_one_for_its_machines() {
        let app = semver::Version::new(0, 1, 0);
        let before = fixed();
        let old = before.iter().find(|it| it.id == "xemu").unwrap().clone();
        let list = listed(serde_json::json!({
            "schema_version": 1,
            "sequence": 2,
            "emulators": [
                { "id": "xemu", "version": "0.8.999", "to_app": "0.1.0",
                  "builds": [mac_build("0.8.999", &["arm64"])] },
                { "id": "nobody-knows", "version": "1", "to_app": "0.1.0",
                  "builds": [mac_build("1", &["arm64"])] }
            ]
        }));
        let after = with_listed(before.clone(), &list, &app);
        assert_eq!(after.len(), before.len());
        let new = after.iter().find(|it| it.id == "xemu").unwrap();
        let mac = new.build(Os::Macos, Arch::Arm64).unwrap();
        assert_eq!(new.version_of(mac), "0.8.999");
        assert_eq!(mac.sha256, "11".repeat(32));
        // The other machines keep the file and the version they had.
        for (os, arch) in [
            (Os::Macos, Arch::X86_64),
            (Os::Windows, Arch::X86_64),
            (Os::Linux, Arch::X86_64),
        ] {
            let (was, is) = (old.build(os, arch).unwrap(), new.build(os, arch).unwrap());
            assert_eq!((&was.url, &was.sha256), (&is.url, &is.sha256));
            assert_eq!(old.version_of(was), new.version_of(is));
        }
        // And every other emulator is as it was.
        for (was, is) in before.iter().zip(&after) {
            assert!(was.id == "xemu" || was == is);
        }
    }

    #[test]
    fn a_listed_version_that_is_not_for_this_program_changes_nothing() {
        let app = semver::Version::new(0, 1, 0);
        let before = fixed();
        let entry = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut entry = serde_json::json!({
                "id": "xemu", "version": "0.8.999", "to_app": "0.1.0",
                "builds": [mac_build("0.8.999", &["arm64"])]
            });
            change(&mut entry);
            listed(serde_json::json!({ "schema_version": 1, "sequence": 2, "emulators": [entry] }))
        };
        let wrong: [&dyn Fn(&mut serde_json::Value); 5] = [
            &|it| it["to_app"] = serde_json::Value::Null,
            &|it| it["from_app"] = serde_json::json!("9.0.0"),
            &|it| it["to_app"] = serde_json::json!("0.0.9"),
            &|it| it["builds"][0]["url"] = serde_json::json!("http://elsewhere/xemu.zip"),
            &|it| it["version"] = serde_json::json!("../up"),
        ];
        for (number, change) in wrong.iter().enumerate() {
            let after = with_listed(before.clone(), &entry(change), &app);
            assert_eq!(after, before, "change {number}");
        }
        assert_ne!(with_listed(before.clone(), &entry(&|_| {}), &app), before);
    }

    #[test]
    fn system_software_comes_from_the_maker_of_the_console_only() {
        let with: Vec<&Emulator> = emulators()
            .iter()
            .filter(|emulator| emulator.firmware.is_some())
            .collect();
        assert_eq!(with.len(), 1);
        let firmware = with[0].firmware.as_ref().unwrap();
        assert_eq!(with[0].console, Console::PlayStation3);
        // Sony has no encrypted address for it, so what it must be is all
        // the more fixed.
        assert!(firmware
            .url
            .starts_with("http://dus01.ps3.update.playstation.net/"));
        assert!(crate::web::PLAIN_HOSTS.contains(&crate::web::host(&firmware.url).as_str()));
        assert_eq!(firmware.sha256.len(), 64);
        assert!(firmware.size > 100_000_000);
    }

    #[test]
    fn each_console_has_one_on_the_usual_machines() {
        let all = [
            Console::Xbox,
            Console::PlayStation2,
            Console::PlayStation3,
            Console::Dreamcast,
        ];
        for console in all {
            let emulator = Emulator::of(console).unwrap();
            for os in Os::ALL {
                assert!(emulator.build(os, Arch::X86_64).is_some(), "{console:?}");
            }
            // PCSX2 runs there too, translated by the system.
            assert!(emulator.build(Os::Macos, Arch::Arm64).is_some());
        }
        // Nobody makes Xenia for Macs with a processor from Intel, and the
        // one for the others comes from a project of its own.
        let xenia = Emulator::of(Console::Xbox360).unwrap();
        assert!(xenia.build(Os::Macos, Arch::X86_64).is_none());
        let mac = xenia.build(Os::Macos, Arch::Arm64).unwrap();
        assert_ne!(xenia.version_of(mac), xenia.version);
        for os in [Os::Windows, Os::Linux] {
            let build = xenia.build(os, Arch::X86_64).unwrap();
            assert_eq!(xenia.version_of(build), xenia.version);
        }
    }
}
