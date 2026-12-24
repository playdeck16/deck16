// SPDX-License-Identifier: GPL-3.0-only

//! Mods for the engines after the second: Unreal Tournament 3 and the Unreal
//! Tournament of 2014. Both keep what is added to them in the documents of
//! the user instead of their own folder, and have other files.
//!
//! Unreal Tournament 3 has a second tree there that looks like its own,
//! `UTGame`, and people packed their work from any place in it. So the last
//! folder Deck16 knows in a path says where the rest belongs, and only what
//! lies loose goes by its ending. The Unreal Tournament of 2014 takes whole
//! packages (`.pak`) from one folder.

use std::fs;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use super::archive::Kind;
use super::sort::{self, readme, walk, Sorted};
use crate::online;
use crate::play::Place;

pub const UT3: &str = "ut3";
pub const UT4: &str = "ut4";

/// Where the maps of Unreal Tournament 3 go that lie loose.
const CUSTOM_MAPS: &str = "Published/CookedPC/CustomMaps";
const SCRIPT: &str = "Published/CookedPC/Script";
/// Where the game of 2014 looks for packages when it starts.
const PAKS: &str = "DownloadedPaks";

/// The languages of Unreal Tournament 3, as the endings of their texts.
const TEXTS: [&str; 14] = [
    "int", "deu", "fra", "ita", "esn", "esm", "rus", "pol", "hun", "cze", "jpn", "kor", "chn",
    "cht",
];
/// Folders whose names are written one way, whatever a mod makes of them.
const WRITTEN: [&str; 9] = [
    "Published",
    "CookedPC",
    "CustomMaps",
    "CustomChars",
    "Script",
    "Config",
    "Localization",
    "Movies",
    "Maps",
];
/// The settings of Unreal Tournament 3 itself.
const NOT_OURS: [&str; 14] = [
    "utcompat.ini",
    "utcustomchar.ini",
    "uteditor.ini",
    "uteditorkeybindings.ini",
    "uteditorusersettings.ini",
    "utengine.ini",
    "utgame.ini",
    "utinput.ini",
    "utmaplists.ini",
    "uttest.ini",
    "utui.ini",
    "utvote.ini",
    "utweapon.ini",
    "utweb.ini",
];

/// Whether a game is one of these.
pub fn is(game: &str) -> bool {
    matches!(game, UT3 | UT4)
}

/// The folder the files of a mod go to: for most games their own.
pub fn root(game: &str, place: &Place) -> PathBuf {
    let within = match game {
        UT3 => "My Games/Unreal Tournament 3/UTGame",
        UT4 => "UnrealTournament/Saved/Paks",
        _ => return place.data_dir.clone(),
    };
    let documents = online::documents(place);
    // More than one only where several played in the same Windows folder.
    let used = documents
        .iter()
        .find(|one| one.join(within).parent().is_some_and(Path::is_dir));
    used.or(documents.first())
        .map_or_else(|| place.data_dir.clone(), |one| one.join(within))
}

/// The folder of the game itself with its packages.
pub fn own_packages(game: &str, place: &Place) -> Option<PathBuf> {
    let within = match game {
        UT3 => "UTGame/CookedPC",
        UT4 => "UnrealTournament/Content/Paks",
        _ => return None,
    };
    [&place.data_dir, &place.install_dir]
        .into_iter()
        .map(|folder| folder.join(within))
        .find(|folder| folder.is_dir())
}

/// Whether the game tells files with this ending apart by name alone.
pub fn is_package(name: &str) -> bool {
    matches!(ending(name).as_str(), "u" | "upk" | "ut3" | "pak")
}

fn ending(name: &str) -> String {
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    ending.to_ascii_lowercase()
}

/// Looks through an unpacked mod.
pub fn sort(game: &str, unpacked: &Path) -> io::Result<sort::Result> {
    let mut all = Vec::new();
    walk(unpacked, &mut |path| all.push(path.to_owned()));
    let mut result = sort::Result::default();
    let mut texts = Vec::new();
    let mut packages = Vec::new();
    for path in &all {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('.') || path.components().any(|part| part.as_os_str() == "__MACOSX") {
            continue;
        }
        match ending(&name).as_str() {
            "txt" => texts.push(path.clone()),
            "dll" | "so" | "dylib" => result.programs.push(name.into_owned()),
            _ => packages.push((path, name.into_owned())),
        }
    }
    for (path, name) in packages {
        let within: Vec<String> = path
            .parent()
            .and_then(|folder| folder.strip_prefix(unpacked).ok())
            .into_iter()
            .flatten()
            .map(|part| part.to_string_lossy().into_owned())
            .collect();
        let folder = match game {
            UT3 => folder_in_ut3(&within, &name),
            _ => is_pak_for_players(&name).then(|| PAKS.to_owned()),
        };
        let Some(folder) = folder else { continue };
        let there = result.files.iter().any(|one| {
            one.name.eq_ignore_ascii_case(&name) && one.folder.eq_ignore_ascii_case(&folder)
        });
        if !there {
            result.files.push(Sorted {
                from: path.clone(),
                folder,
                name,
            });
        }
    }
    result.readme = readme(&texts);
    Ok(result)
}

/// The same package is often there for servers on two systems as well.
fn is_pak_for_players(name: &str) -> bool {
    let small = name.to_ascii_lowercase();
    ending(name) == "pak"
        && !["linux", "windowsserver", "macnoeditor"]
            .iter()
            .any(|other| small.contains(other))
}

/// Where in the tree of the user a file belongs, from the folders it was
/// packed in.
fn folder_in_ut3(within: &[String], name: &str) -> Option<String> {
    let ending = ending(name);
    let text = TEXTS.contains(&ending.as_str());
    if !text && !matches!(ending.as_str(), "ut3" | "upk" | "u" | "ini" | "bik") {
        return None;
    }
    let is = |part: &String, names: &[&str]| names.iter().any(|one| part.eq_ignore_ascii_case(one));
    let start = match within.iter().rposition(|part| is(part, &["UTGame"])) {
        Some(at) => Some(at + 1),
        None => within.iter().position(|part| {
            is(
                part,
                &[
                    "Published",
                    "Unpublished",
                    "CookedPC",
                    "Config",
                    "Localization",
                    "Movies",
                    "CustomChars",
                ],
            )
        }),
    };
    let mut parts: Vec<String> = within[start.unwrap_or(within.len())..]
        .iter()
        .map(|part| {
            let known = WRITTEN.iter().find(|one| part.eq_ignore_ascii_case(one));
            match known {
                Some(known) => (*known).to_owned(),
                None if part.eq_ignore_ascii_case("Unpublished") => "Published".to_owned(),
                None if part.eq_ignore_ascii_case("Scripts") => "Script".to_owned(),
                None => part.clone(),
            }
        })
        .collect();
    // Packed from within `CookedPC`: the settings of figures lie there beside
    // them, under a name the game itself has in `Config`.
    if parts.first().is_some_and(|first| first == "CustomChars") {
        parts.insert(0, "CookedPC".to_owned());
    }
    if parts.first().is_some_and(|first| first == "CookedPC") {
        parts.insert(0, "Published".to_owned());
    }
    let language = ending.to_ascii_uppercase();
    let folder = match parts.first().map(String::as_str) {
        // Texts are looked for in a folder for each language.
        Some("Localization") if parts.len() == 1 => format!("Localization/{language}"),
        Some("Published" | "Config" | "Localization" | "Movies") => parts.join("/"),
        // Loose, or in a folder that says nothing.
        _ => match ending.as_str() {
            "ut3" | "upk" => CUSTOM_MAPS.to_owned(),
            "u" => SCRIPT.to_owned(),
            "bik" => "Movies".to_owned(),
            // What a map says about itself is not needed for it, and a
            // `DM-Map.ini` is read beside the others, too.
            "ini" => "Config".to_owned(),
            _ => format!("Localization/{language}"),
        },
    };
    let small = name.to_ascii_lowercase();
    let foreign = folder == "Config" && NOT_OURS.contains(&small.as_str());
    (!foreign && small != "desktop.ini").then_some(folder)
}

/// The maps among the files of a mod for Unreal Tournament 3, as the game
/// starts them. A map can be in pieces: `DM-Lab_Sound` belongs to `DM-Lab`.
pub fn maps_in_ut3<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let maps: Vec<&str> = names
        .filter(|name| ending(name) == "ut3")
        .filter_map(|name| Some(name.rsplit_once('.')?.0))
        .collect();
    let is_piece = |name: &str| {
        maps.iter().any(|map| {
            map.len() < name.len()
                && name.as_bytes()[map.len()] == b'_'
                && name.as_bytes()[..map.len()].eq_ignore_ascii_case(map.as_bytes())
        })
    };
    let whole = maps.iter().filter(|name| !is_piece(name));
    whole.map(|name| (*name).to_owned()).collect()
}

/// Unreal Tournament 3 writes a note beside every map it finds
/// (`DM-New.ini`), and offers the map for as long as the note is there. So
/// the notes go with their maps, and then the folders nothing is left in.
pub fn forget_maps(root: &Path, pieces: impl Iterator<Item = PathBuf>) {
    for piece in pieces {
        let map = root.join(&piece);
        let name = piece.file_name().unwrap_or_default().to_string_lossy();
        if ending(&name) != "ut3" || map.exists() {
            continue;
        }
        let note = map.with_extension("ini");
        let own = crate::screen::read(&note).is_ok_and(|(text, _)| {
            let sections = text.lines().filter(|line| line.starts_with('['));
            sections.count() == 1 && text.contains("UTUIDataProvider_MapInfo]")
        });
        if own {
            let _ = fs::remove_file(note);
        }
    }
    crate::remove::remove_empty_folders(&root.join("Published"));
}

/// Whether this can be a map as the game of 2014 calls them, and nothing
/// that says more where it is written into its settings.
pub fn is_whole_map(map: &str) -> bool {
    map.starts_with("/Game/")
        && map.len() < 300
        && map
            .chars()
            .all(|c| c.is_alphanumeric() || "/_-+.".contains(c))
}

/// What kind of mod it is, by what is in it.
pub fn kind(game: &str, unpacked: &Path) -> Kind {
    let mut names = Vec::new();
    let mut said = String::new();
    let mut maps = Vec::new();
    walk(unpacked, &mut |path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        match ending(&name).as_str() {
            "ini" => {
                if let Ok((text, _)) = crate::screen::read(path) {
                    said.push_str(&text.to_lowercase());
                }
            }
            "pak" => maps.extend(maps_in_pak(path).unwrap_or_default()),
            _ => {}
        }
        names.push(name.into_owned());
    });
    if game == UT3 {
        maps = maps_in_ut3(names.iter().map(String::as_str));
    }
    let says = |word: &str| said.contains(word);
    match maps.len() {
        0 if says("gamemodeinfo") => Kind::Gametype,
        0 if says("customchar") || says("+characters=") => Kind::Model,
        0 => Kind::Mutator,
        1 => Kind::Map,
        _ => Kind::Pack,
    }
}

/// How a package of the fourth engine ends.
const PAK_MAGIC: u32 = 0x5A6F_12E1;
/// Magic, version, where the list is, how long it is, and its SHA-1.
const PAK_END: u64 = 4 + 4 + 8 + 8 + 20;
const PAK_LIST_MOST: u64 = 64 * 1024 * 1024;

/// The maps in a package for the game of 2014, as the engine calls them
/// (`/Game/Maps/DM-New`), from the list at its end. An error for what is no such package or is locked.
pub fn maps_in_pak(file: &Path) -> io::Result<Vec<String>> {
    let broken = || io::Error::new(io::ErrorKind::InvalidData, "not a package of this game");
    let mut file = BufReader::new(fs::File::open(file)?);
    let size = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(
        size.checked_sub(PAK_END).ok_or_else(broken)?,
    ))?;
    let mut end = [0; PAK_END as usize];
    file.read_exact(&mut end)?;
    let mut end = &end[..];
    let magic = number(&mut end)?;
    let version = number(&mut end)?;
    let (at, length) = (long(&mut end)?, long(&mut end)?);
    let inside = at.checked_add(length).is_some_and(|end| end <= size);
    if magic != PAK_MAGIC || !(1..=4).contains(&version) || !inside || length > PAK_LIST_MOST {
        return Err(broken());
    }
    file.seek(SeekFrom::Start(at))?;
    let mut list = vec![0; length as usize];
    file.read_exact(&mut list)?;
    let mut list = &list[..];
    let base = text(&mut list)?;
    let count = number(&mut list)?;
    let mut maps = Vec::new();
    for _ in 0..count {
        let name = text(&mut list)?;
        if let Some(stem) = name.strip_suffix(".umap") {
            let whole = format!("{base}{stem}");
            if let Some((_, within)) = whole.split_once("/Content/") {
                maps.push(format!("/Game/{within}"));
            }
        }
        // Where it is, its two sizes.
        skip(&mut list, 24)?;
        let packed = number(&mut list)?;
        skip(&mut list, if version == 1 { 8 } else { 0 } + 20)?;
        if version >= 3 {
            if packed != 0 {
                let blocks = number(&mut list)? as usize;
                skip(&mut list, blocks.checked_mul(16).ok_or_else(broken)?)?;
            }
            skip(&mut list, 1 + 4)?;
        }
    }
    maps.sort();
    maps.dedup();
    Ok(maps)
}

/// Maps the makers of the game of 2014 only tried things on.
pub const UNFINISHED: [&str; 4] = ["DM-ASDF", "DM-DeckTest", "DM-NickTest1", "CTF-Blank"];

/// The maps the game of 2014 came with, as it calls them. Reading them out
/// of its package takes a moment, so they are read once.
pub fn own_maps(place: &Place) -> Vec<String> {
    static READ: Mutex<Option<(PathBuf, Vec<String>)>> = Mutex::new(None);
    let folder = place.install_dir.join("UnrealTournament/Content/Paks");
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, maps)) = read.as_ref().filter(|(of, _)| *of == folder) {
        return maps.clone();
    }
    let package = fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("UnrealTournament-")
                && ending(&name) == "pak"
                && !crate::ut4_menu::is_ours(&name)
        });
    let maps = package
        .and_then(|package| maps_in_pak(&package).ok())
        .unwrap_or_default();
    *read = Some((folder, maps.clone()));
    maps
}

fn number(from: &mut &[u8]) -> io::Result<u32> {
    let mut bytes = [0; 4];
    from.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

fn long(from: &mut &[u8]) -> io::Result<u64> {
    let mut bytes = [0; 8];
    from.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn skip(from: &mut &[u8], bytes: usize) -> io::Result<()> {
    *from = from.get(bytes..).ok_or(io::ErrorKind::UnexpectedEof)?;
    Ok(())
}

/// A text of the engine: its length, below zero for two bytes a letter, and
/// a zero at its end.
fn text(from: &mut &[u8]) -> io::Result<String> {
    let length = number(from)? as i32;
    let wide = length < 0;
    let letters = length.unsigned_abs() as usize;
    let bytes = letters * if wide { 2 } else { 1 };
    let raw = from.get(..bytes).ok_or(io::ErrorKind::UnexpectedEof)?;
    let text = if wide {
        let units: Vec<u16> = raw
            .chunks_exact(2)
            .map(|two| u16::from_le_bytes([two[0], two[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(raw).into_owned()
    };
    skip(from, bytes)?;
    Ok(text.trim_end_matches('\0').to_owned())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn at(path: &str) -> Option<String> {
        let mut parts: Vec<String> = path.split('/').map(str::to_owned).collect();
        let name = parts.pop().unwrap();
        folder_in_ut3(&parts, &name)
    }

    #[test]
    fn mods_for_ut3_go_where_they_were_packed_from() {
        let cases = [
            (
                "My Games/Unreal Tournament 3/UTGame/Published/CookedPC/CustomMaps/DM-A.ut3",
                "Published/CookedPC/CustomMaps",
            ),
            ("Robot/UTGame/Config/UTRobot.ini", "Config"),
            ("Config/UTJetpack.ini", "Config"),
            (
                "published/cookedpc/Scripts/Jetpack.u",
                "Published/CookedPC/Script",
            ),
            (
                "Pack/CookedPC/RuneStorm/Guns.upk",
                "Published/CookedPC/RuneStorm",
            ),
            (
                "UTGame/Unpublished/CookedPC/CustomChars/Cat/UTCustomChar.ini",
                "Published/CookedPC/CustomChars/Cat",
            ),
            (
                "CustomChars/Robots/UTCustomChar.ini",
                "Published/CookedPC/CustomChars/Robots",
            ),
            (
                "Robots/CustomChars/Robots.upk",
                "Published/CookedPC/CustomChars",
            ),
            ("UTGame/Localization/INT/Jetpack.int", "Localization/INT"),
            ("Localization/Jetpack.int", "Localization/INT"),
            ("Jetpack.DEU", "Localization/DEU"),
            ("DM-Loose.ut3", "Published/CookedPC/CustomMaps"),
            ("Some folder/Jetpack.u", "Published/CookedPC/Script"),
        ];
        for (path, folder) in cases {
            assert_eq!(at(path).as_deref(), Some(folder), "{path}");
        }
        for not in [
            "Config/UTGame.ini",
            "UTEngine.ini",
            "DM-A.jpg",
            "Setup.exe",
            "DM-A.xxx",
        ] {
            assert_eq!(at(not), None, "{not}");
        }
    }

    #[test]
    fn pieces_of_a_map_are_no_maps() {
        let names = [
            "DM-Lab.ut3",
            "dm-lab_Sound.ut3",
            "DM-Lab2.ut3",
            "CTF-Lab.ut3",
            "Lab.upk",
        ];
        assert_eq!(
            maps_in_ut3(names.into_iter()),
            ["DM-Lab", "DM-Lab2", "CTF-Lab"]
        );
    }

    /// A package as the engine writes it, with nothing in its files.
    pub(in crate::mods) fn pak(names: &[&str]) -> Vec<u8> {
        fn text(text: &str, to: &mut Vec<u8>) {
            to.extend((text.len() as u32 + 1).to_le_bytes());
            to.extend(text.as_bytes());
            to.push(0);
        }
        let mut list = Vec::new();
        text("../../../UnrealTournament/", &mut list);
        list.extend((names.len() as u32).to_le_bytes());
        for (i, name) in names.iter().enumerate() {
            text(name, &mut list);
            list.extend([0; 24]);
            let packed = i % 2 == 1;
            list.extend(u32::from(packed).to_le_bytes());
            list.extend([0; 20]);
            if packed {
                list.extend(2u32.to_le_bytes());
                list.extend([0; 32]);
            }
            list.extend([0; 5]);
        }
        let mut all = b"what is in it".to_vec();
        let at = all.len() as u64;
        all.extend(&list);
        all.extend(PAK_MAGIC.to_le_bytes());
        all.extend(3u32.to_le_bytes());
        all.extend(at.to_le_bytes());
        all.extend((list.len() as u64).to_le_bytes());
        all.extend([0; 20]);
        all
    }

    #[test]
    fn only_a_plain_map_is_begun_on() {
        assert!(is_whole_map("/Game/Maps/DM-New+2"));
        for map in ["DM-New", "/Game/A=B", "/Game/A B", "/Game/A\n[B]"] {
            assert!(!is_whole_map(map), "{map}");
        }
    }

    #[test]
    fn a_package_says_which_maps_it_has() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("DM-New-WindowsNoEditor.pak");
        let names = [
            "Content/Maps/DM-New.uasset",
            "Content/Maps/DM-New.umap",
            "Content/CTF-New.umap",
        ];
        fs::write(&file, pak(&names)).unwrap();
        assert_eq!(
            maps_in_pak(&file).unwrap(),
            ["/Game/CTF-New", "/Game/Maps/DM-New"]
        );
        assert_eq!(kind(UT4, dir.path()), Kind::Pack);
        fs::write(&file, b"short").unwrap();
        assert!(maps_in_pak(&file).is_err());
        let mut cut = pak(&names);
        cut.drain(20..40);
        fs::write(&file, cut).unwrap();
        assert!(maps_in_pak(&file).is_err());
        assert!(is_pak_for_players("DM-New-WindowsNoEditor.pak"));
        assert!(!is_pak_for_players("DM-New-LinuxServer.pak"));
    }
}
