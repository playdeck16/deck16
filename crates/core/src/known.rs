// SPDX-License-Identifier: GPL-3.0-only

//! The files Deck16 would fetch, so that one the user already has is used
//! instead: patches, discs, emulators and Wine. Each is known by its size and
//! its SHA-256, never by its name or by where it lies. A name only helps to
//! say what is wrong with a file that is not the one Deck16 uses.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::catalog::Catalog;
use crate::emulator::emulators;
use crate::platform::Os;

/// Where the places of the user's own copies are kept, in Deck16's folder.
pub const FILE_NAME: &str = "local-files.json";

/// What a file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Part {
    Patch,
    /// A disc or an add-on of a game.
    Disc,
    Emulator,
    /// Wine and what belongs to it.
    Wine,
    /// What a game needs to find today's servers.
    Online,
    /// Libraries of Windows that programs ask for, see [`crate::needs`].
    Library,
}

/// A file Deck16 would fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub part: Part,
    /// The game or the program it belongs to.
    pub of: String,
    /// The systems it is for. None: every one.
    pub systems: Vec<Os>,
    /// A version that Deck16 knows of and does not install.
    pub preview: bool,
}

impl Known {
    pub fn is_for(&self, os: Os) -> bool {
        self.systems.is_empty() || self.systems.contains(&os)
    }
}

fn name_in(url: &str) -> String {
    url.rsplit('/').next().unwrap_or(url).to_owned()
}

/// Every file Deck16 would fetch on any system, the ones it uses by default
/// first.
pub fn all(catalog: &Catalog) -> Vec<Known> {
    let mut all: Vec<Known> = Vec::new();
    let previews: Vec<&str> = catalog
        .games
        .iter()
        .flat_map(|game| {
            let others = game.versions.iter();
            others.filter(|version| version.id != game.recommended_version)
        })
        .flat_map(|version| &version.builds)
        .map(|build| build.file.sha256.as_str())
        .filter(|sum| {
            let ours = catalog.games.iter().filter_map(|game| game.recommended());
            !ours
                .flat_map(|version| &version.builds)
                .any(|build| build.file.sha256 == *sum)
        })
        .collect();
    let mut add = |name: String, size, sha256: &str, part, of: &str, system: Option<Os>| {
        match all.iter_mut().find(|known| known.sha256 == sha256) {
            Some(known) => {
                // One file for several systems.
                match system {
                    Some(os) if !known.systems.is_empty() && !known.systems.contains(&os) => {
                        known.systems.push(os);
                    }
                    Some(_) => {}
                    None => known.systems.clear(),
                }
            }
            None => all.push(Known {
                name,
                size,
                sha256: sha256.to_owned(),
                part,
                of: of.to_owned(),
                systems: system.into_iter().collect(),
                preview: previews.contains(&sha256),
            }),
        }
    };
    for game in &catalog.games {
        let recommended = game.recommended().into_iter();
        let others = game
            .versions
            .iter()
            .filter(|version| version.id != game.recommended_version);
        for version in recommended.chain(others) {
            for build in &version.builds {
                let file = &build.file;
                let name = file.name.clone();
                add(
                    name,
                    file.size,
                    &file.sha256,
                    Part::Patch,
                    &game.id,
                    Some(build.os),
                );
            }
        }
        for data in &game.data {
            let file = &data.file;
            let name = file.name.clone();
            add(name, file.size, &file.sha256, Part::Disc, &game.id, None);
        }
    }
    for emulator in emulators() {
        for build in &emulator.builds {
            add(
                name_in(&build.url),
                build.size,
                &build.sha256,
                Part::Emulator,
                &emulator.name,
                Some(build.os),
            );
        }
        for file in emulator.files.iter().chain(&emulator.firmware) {
            add(
                name_in(&file.url),
                file.size,
                &file.sha256,
                Part::Emulator,
                &emulator.name,
                None,
            );
        }
    }
    for port in crate::emulator::port::PORTS {
        for (size, sha256, url) in port.files() {
            add(name_in(url), size, sha256, Part::Emulator, port.name, None);
        }
    }
    // The newer release of one of them, which is not fetched on a Mac.
    let port = crate::emulator::port::Port::newest_of_uc2();
    for (size, sha256, url) in port.files() {
        for os in [Os::Windows, Os::Linux] {
            add(
                name_in(url),
                size,
                sha256,
                Part::Emulator,
                port.name,
                Some(os),
            );
        }
    }
    let (size, sha256, url) = crate::install::own::SHARP_DISC;
    add(name_in(url), size, sha256, Part::Disc, "ut99", None);
    for (name, system, (size, sha256, url)) in crate::wine::files() {
        add(name_in(url), size, sha256, Part::Wine, name, Some(system));
    }
    for (name, (size, sha256, url)) in crate::needs::files() {
        add(
            name_in(url),
            size,
            sha256,
            Part::Library,
            name,
            Some(Os::Windows),
        );
    }
    let (size, sha256, url) = crate::online::UT3_FILE;
    add(name_in(url), size, sha256, Part::Online, "ut3", None);
    let (size, sha256, _) = crate::patch::UT2003_FILE;
    let name = crate::patch::UT2003_FILE_NAME.to_owned();
    add(name, size, sha256, Part::Patch, "ut2003", None);
    let (size, sha256, _) = crate::patch::UT3_FILE;
    let name = crate::patch::UT3_FILE_NAME.to_owned();
    add(name, size, sha256, Part::Patch, "ut3", None);
    all
}

/// What is wrong with a file that is none of the known ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Near<'a> {
    /// It is called like this one, but something else is in it.
    Changed(&'a Known),
    /// Another version of this one.
    OtherVersion(&'a Known),
}

/// The name up to its first digit, and its ending.
fn family(name: &str) -> Option<(String, String)> {
    let name = name.to_ascii_lowercase();
    let digit = name.find(|c: char| c.is_ascii_digit())?;
    let ending = name.rsplit('.').next()?.to_owned();
    (digit >= 4).then(|| (name[..digit].to_owned(), ending))
}

/// The known file that a file with this name was most likely meant to be.
/// Only called for files that are none of the known ones.
///
/// Another version is about as large. A whole game may be called like one of
/// its patches, and what it is, its content says.
pub fn near<'a>(known: &'a [Known], name: &str, size: u64, os: Os) -> Option<Near<'a>> {
    const TIMES_LARGER: u64 = 4;
    let same = known.iter().find(|known| {
        !matches!(known.part, Part::Online | Part::Library)
            && known.name.len() >= 8
            && known.name.eq_ignore_ascii_case(name)
    });
    if let Some(known) = same {
        return Some(Near::Changed(known));
    }
    let wanted = family(name)?;
    let alike = |known: &&Known| {
        matches!(known.part, Part::Patch | Part::Emulator | Part::Wine)
            && size / TIMES_LARGER <= known.size
            && family(&known.name).as_ref() == Some(&wanted)
    };
    // The one that ends most like it, which tells the systems apart.
    let common = |known: &Known| {
        let theirs = known.name.to_ascii_lowercase();
        let ours = name.to_ascii_lowercase();
        let same = theirs.bytes().rev().zip(ours.bytes().rev());
        (same.take_while(|(a, b)| a == b).count(), known.is_for(os))
    };
    let mut best: Option<&Known> = None;
    for known in known.iter().filter(alike) {
        // The first of equals: the version Deck16 uses by default.
        if best.is_none_or(|before| common(known) > common(before)) {
            best = Some(known);
        }
    }
    best.map(Near::OtherVersion)
}

/// The SHA-256 of a file. `None`: `go_on` said to stop.
pub fn sha256_of(path: &Path, go_on: &mut dyn FnMut() -> bool) -> io::Result<Option<String>> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        if !go_on() {
            return Ok(None);
        }
        let length = file.read(&mut buffer)?;
        if length == 0 {
            break;
        }
        hasher.update(&buffer[..length]);
    }
    Ok(Some(crate::extract::hex(&hasher.finalize())))
}

fn places(file: &Path) -> BTreeMap<String, PathBuf> {
    fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Remembers where the user's copies of known files are, by SHA-256. They
/// are neither copied nor changed.
pub fn remember(data_dir: &Path, files: &[(String, PathBuf)]) -> io::Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(data_dir)?;
    let list = data_dir.join(FILE_NAME);
    let mut known = places(&list);
    known.extend(files.iter().cloned());
    let temporary = data_dir.join(format!("{FILE_NAME}.tmp"));
    fs::write(&temporary, serde_json::to_vec_pretty(&known)?)?;
    crate::patient::rename(&temporary, list)
}

/// The user's own copy of a file, if one of that size is still where it was.
/// What is in it has to be checked by whoever uses it.
pub(crate) fn own_copy(downloads: &Path, sha256: &str, size: u64) -> Option<PathBuf> {
    let path = places(&downloads.with_file_name(FILE_NAME)).remove(sha256)?;
    fs::metadata(&path)
        .is_ok_and(|file| file.is_file() && file.len() == size)
        .then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str, part: Part, systems: &[Os]) -> Known {
        Known {
            name: name.to_owned(),
            size: 1,
            sha256: name.to_owned(),
            part,
            of: "x".to_owned(),
            systems: systems.to_vec(),
            preview: false,
        }
    }

    #[test]
    fn what_a_game_fetches_later_is_known_when_it_is_brought() {
        let dir = tempfile::tempdir().unwrap();
        let catalog = crate::catalog::CatalogStore::new(dir.path())
            .look(crate::catalog::bundled_catalog())
            .unwrap()
            .verified
            .catalog;
        let all = all(&catalog);
        let named = |name: &str| all.iter().find(|known| known.name == name).unwrap();
        let port = named("UC2Recomp-v0.6.0-Windows-x64.zip");
        assert!(port.is_for(Os::Windows) && port.is_for(Os::Linux) && !port.is_for(Os::Macos));
        assert_eq!(named("UT_GOTY_CD2.iso").of, "ut99");
        // Whatever system this runs on, its ports are among them.
        for title in ["uc", "uc2"] {
            for (_, sha256, _) in crate::emulator::port::Port::known(title).unwrap().files() {
                assert!(all.iter().any(|known| known.sha256 == sha256), "{title}");
            }
        }
    }

    #[test]
    fn a_file_that_is_not_the_known_one_is_told_what_it_should_be() {
        let list = [
            known("OldUnreal-UTPatch469e-macOS.dmg", Part::Patch, &[Os::Macos]),
            known(
                "OldUnreal-UTPatch469e-Windows-x86.zip",
                Part::Patch,
                &[Os::Windows],
            ),
            known(
                "OldUnreal-UTPatch469e-Linux-amd64.tar.bz2",
                Part::Patch,
                &[Os::Linux],
            ),
            known(
                "OldUnreal-UTPatch469e-Linux-arm64.tar.bz2",
                Part::Patch,
                &[Os::Linux],
            ),
            known(
                "xemu-0.8.141-macos-universal.zip",
                Part::Emulator,
                &[Os::Macos],
            ),
            known(
                "xemu-0.8.141-windows-x86_64.zip",
                Part::Emulator,
                &[Os::Windows],
            ),
            known("UT_GOTY_CD1.ISO", Part::Disc, &[]),
            known("dinput8.dll", Part::Online, &[]),
        ];
        let near = |name: &str| near(&list, name, 1, Os::Macos);
        let other = |name: &str| match near(name) {
            Some(Near::OtherVersion(known)) => known.name.clone(),
            other => panic!("{name}: {other:?}"),
        };
        assert_eq!(other("OldUnreal-UTPatch469d-macOS.dmg"), list[0].name);
        assert_eq!(other("oldunreal-utpatch469f-windows-x86.zip"), list[1].name);
        assert_eq!(
            other("OldUnreal-UTPatch469c-Linux-arm64.tar.bz2"),
            list[3].name
        );
        assert_eq!(other("xemu-0.8.90-windows-x86_64.zip"), list[5].name);
        assert_eq!(near("ut_goty_cd1.iso"), Some(Near::Changed(&list[6])));
        // The second disc is not a wrong first one, and many files are
        // called like the one for the servers.
        assert_eq!(near("UT_GOTY_CD2.ISO"), None);
        assert_eq!(near("dinput8.dll"), None);
        // A whole game that is called like a patch is no version of it.
        let game = 10_000 * list[0].size.max(1);
        assert_eq!(
            super::near(&list, "OldUnreal-UTPatch469.dmg", game, Os::Macos),
            None
        );
        assert_eq!(near("Urlaub 2019.jpg"), None);
        assert_eq!(near("OldUnreal-UTPatch.txt"), None);
    }

    #[test]
    fn every_file_deck16_fetches_is_known_once() {
        let catalog: Catalog =
            serde_json::from_str(include_str!("../../../catalog/catalog.json")).unwrap();
        let all = all(&catalog);
        for (at, known) in all.iter().enumerate() {
            assert_eq!(known.sha256.len(), 64, "{}", known.name);
            assert!(!known.name.is_empty() && !known.name.contains('/'));
            assert!(all[..at].iter().all(|before| before.sha256 != known.sha256));
        }
        let named = |name: &str| all.iter().find(|known| known.name == name).unwrap();
        assert_eq!(named("UT2004.ISO").part, Part::Disc);
        assert!(named("UT2004.ISO").is_for(Os::Linux));
        let patch = named("OldUnreal-UnrealPatch227k-macOS.dmg");
        assert_eq!(
            (patch.part, patch.systems.as_slice()),
            (Part::Patch, &[Os::Macos][..])
        );
        assert_eq!(named("xbox_hdd.qcow2.zip").systems, []);
        // Whatever system this is: they may lie in a folder for all of them.
        for (name, system) in [
            ("dxmt-v0.81.tar.gz", Os::Macos),
            ("dxvk-3.2.1.tar.gz", Os::Linux),
        ] {
            let known = named(name);
            assert_eq!(
                (known.part, &known.systems[..]),
                (Part::Wine, &[system][..])
            );
        }
        assert_eq!(named("dinput8.dll").of, "ut3");
    }

    #[test]
    fn the_places_of_own_copies_are_kept_and_only_whole_files_count() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let own = dir.path().join("mine.zip");
        fs::write(&own, b"12345").unwrap();
        let downloads = data.join("downloads");
        assert_eq!(own_copy(&downloads, "abc", 5), None);
        remember(&data, &[("abc".to_owned(), own.clone())]).unwrap();
        remember(&data, &[("def".to_owned(), own.clone())]).unwrap();
        assert_eq!(own_copy(&downloads, "abc", 5), Some(own.clone()));
        assert_eq!(own_copy(&downloads, "def", 5), Some(own.clone()));
        assert_eq!(own_copy(&downloads, "abc", 6), None);
        fs::remove_file(&own).unwrap();
        assert_eq!(own_copy(&downloads, "abc", 5), None);
        let mut calls = 0;
        fs::write(&own, b"abc").unwrap();
        let sum = sha256_of(&own, &mut || {
            calls += 1;
            true
        });
        assert_eq!(
            sum.unwrap().unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(sha256_of(&own, &mut || false).unwrap(), None);
    }
}
