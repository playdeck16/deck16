// SPDX-License-Identifier: GPL-3.0-only

//! Finding out which folder of a game each file of a mod is for.
//!
//! People packed their work in every way there is: with the folders of the
//! game, with one of their own around them, or everything in a heap. The
//! ending of a file says where the engine looks for it, so that decides.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::archive::Kind;
use super::{later, own};

pub const MAPS: &str = "Maps";

/// Every folder a file may go to.
pub const FOLDERS: [&str; 9] = [
    "System",
    MAPS,
    "Textures",
    "Sounds",
    "Music",
    "Meshes",
    "Animations",
    "StaticMeshes",
    "KarmaData",
];

/// The endings of the texts in the languages the games were made in.
const TEXTS: [&str; 16] = [
    "int", "det", "frt", "est", "itt", "nlt", "ptt", "rut", "elt", "ctt", "plt", "hut", "czt",
    "jpt", "kot", "tct",
];

/// Settings that belong to the game or to the setup, never to a mod.
const NOT_OURS: [&str; 12] = [
    "unrealtournament.ini",
    "unreal.ini",
    "unrealosx.ini",
    "unreallinux.ini",
    "ut2003.ini",
    "ut2004.ini",
    "user.ini",
    "default.ini",
    "defuser.ini",
    "manifest.ini",
    "manifest.int",
    "desktop.ini",
];

/// Largest text that is kept as the one to read.
const MAX_README: u64 = 256 * 1024;

pub struct Sorted {
    pub from: PathBuf,
    /// With forward slashes where it is one inside another.
    pub folder: String,
    pub name: String,
}

#[derive(Default)]
pub struct Result {
    pub files: Vec<Sorted>,
    /// What the makers wrote about it.
    pub readme: Option<String>,
    /// Programs and libraries that are left out.
    pub programs: Vec<String>,
    /// The folder of a mod that is started as a game of its own, beside the
    /// folders of the game.
    pub start: Option<String>,
}

/// The folder for a file with this ending.
fn folder(game: &str, ending: &str) -> Option<&'static str> {
    let second_engine = matches!(game, "ut2003" | "ut2004");
    Some(match ending {
        "u" | "ini" => "System",
        text if TEXTS.contains(&text) => "System",
        "utx" => "Textures",
        "uax" => "Sounds",
        "umx" => "Music",
        "unr" if !second_engine => MAPS,
        "usm" if !second_engine => "Meshes",
        "ucl" | "upl" if second_engine => "System",
        "ut2" if second_engine => MAPS,
        "ogg" if second_engine => "Music",
        "ukx" if second_engine => "Animations",
        "usx" if second_engine => "StaticMeshes",
        "ka" if second_engine => "KarmaData",
        _ => return None,
    })
}

/// Whether files with this ending are packages or maps of one of the games.
pub(super) fn is_for_a_game(ending: &str) -> bool {
    !matches!(ending, "ini")
        && !TEXTS.contains(&ending)
        && ["ut99", "ut2004"]
            .iter()
            .any(|game| folder(game, ending).is_some())
}

/// Every file below a folder, in a fixed order.
pub fn walk(folder: &Path, each: &mut dyn FnMut(&Path)) {
    let mut entries: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => walk(&entry.path(), each),
            Ok(kind) if kind.is_file() => each(&entry.path()),
            _ => {}
        }
    }
}

/// Looks through an unpacked mod.
pub fn sort(game: &str, unpacked: &Path) -> io::Result<Result> {
    if later::is(game) {
        return later::sort(game, unpacked);
    }
    let mut all = Vec::new();
    walk(unpacked, &mut |path| all.push(path.to_owned()));
    let mut result = Result::default();
    let mut at: HashMap<(String, String), usize> = HashMap::new();
    let mut texts = Vec::new();
    let own = all.iter().find_map(|path| own_folder(unpacked, path));
    // The other kind: only its settings in `System` tell of its folder.
    let beside = match own {
        Some(_) => None,
        None => own::folder_among(game, &all),
    };
    for path in all {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let small = name.to_lowercase();
        let Some((_, ending)) = small.rsplit_once('.') else {
            continue;
        };
        // What lies in the folder of such a mod stays as it is arranged
        // there, and its settings are its own whatever they are called.
        let inside = own.as_ref().and_then(|own| inside(own, &path));
        let foreign = match inside {
            Some(_) => small == "desktop.ini",
            None => NOT_OURS.contains(&small.as_str()),
        };
        if foreign || small.starts_with('.') {
            continue;
        }
        if ending == "txt" {
            texts.push(path);
            continue;
        }
        if ["dll", "so", "dylib"].contains(&ending) {
            result.programs.push(name);
            continue;
        }
        let Some(folder) = folder(game, ending) else {
            continue;
        };
        let in_beside = beside.as_ref().filter(|name| {
            let mut parts = path.strip_prefix(unpacked).unwrap_or(&path).components();
            parts.any(|part| part.as_os_str().eq_ignore_ascii_case(name))
        });
        let folder = inside
            .or_else(|| within(in_beside?, folder))
            .unwrap_or_else(|| folder.to_owned());
        let sorted = Sorted {
            from: path,
            folder: folder.clone(),
            name,
        };
        // The same name twice: the one in the folder it belongs to is meant.
        match at.get(&(folder.clone(), small.clone())) {
            None => {
                at.insert((folder, small), result.files.len());
                result.files.push(sorted);
            }
            Some(at) if in_place(&sorted) && !in_place(&result.files[*at]) => {
                result.files[*at] = sorted;
            }
            Some(_) => {}
        }
    }
    result.start = own.map(|(_, name)| name).or(beside);
    result.readme = readme(&texts);
    Ok(result)
}

/// What kind of mod it is, by what is in it. The small texts beside the
/// packages say what a package brings.
pub fn kind(game: &str, unpacked: &Path) -> Kind {
    if later::is(game) {
        return later::kind(game, unpacked);
    }
    let mut maps = 0;
    let mut said = String::new();
    let (mut own, mut models, mut textures, mut code) = (false, false, false, false);
    walk(unpacked, &mut |path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let small = name.to_lowercase();
        own |= own_folder(unpacked, path).is_some();
        match small.rsplit_once('.').map_or("", |(_, ending)| ending) {
            "unr" | "ut2" => maps += 1,
            "ukx" => models = true,
            "utx" => textures = true,
            "u" => code = true,
            "int" | "ucl" | "upl" => {
                if let Ok((text, _)) = crate::screen::read(path) {
                    said.push_str(&text.to_lowercase());
                }
            }
            _ => {}
        }
    });
    let says = |word: &str| said.contains(word);
    if own || says("gameinfo") || says("\ngame=") {
        Kind::Gametype
    } else if maps > 1 {
        Kind::Pack
    } else if maps == 1 {
        Kind::Map
    } else if says("player=(") {
        // Figures to choose in the game, also where code of theirs comes
        // along that calls itself a mutator.
        Kind::Model
    } else if says("mutator") {
        Kind::Mutator
    } else if says("voicepack") {
        Kind::Voice
    } else if models || (code && says("playerpawn")) {
        Kind::Model
    } else if textures && !code {
        Kind::Skin
    } else {
        Kind::Mutator
    }
}

fn in_place(sorted: &Sorted) -> bool {
    sorted
        .from
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|parent| parent.eq_ignore_ascii_case(&sorted.folder))
}

/// The folder of a mod with a start of its own, if this is the file that
/// marks one, and the name the folder has to have in the game. Its own
/// settings look for its files there. Some were packed without the folder
/// around them, so what that one is called here only counts if they do not
/// say.
fn own_folder(unpacked: &Path, file: &Path) -> Option<(PathBuf, String)> {
    let name = file.file_name()?.to_str()?.to_lowercase();
    if !matches!(name.as_str(), "ut2k4mod.ini" | "ut2k3mod.ini") {
        return None;
    }
    let folder = file.parent()?;
    let here = (folder != unpacked)
        .then(|| folder.file_name()?.to_str())
        .flatten()
        .unwrap_or_default();
    let name = match named_in_settings(folder) {
        Some(named) if !named.eq_ignore_ascii_case(here) => named,
        _ => here.to_owned(),
    };
    is_plain(&name).then(|| (folder.to_owned(), name))
}

/// What a mod with a start of its own calls itself, in the file that marks
/// it: `ModTitle=Deathball`.
pub fn title(unpacked: &Path) -> Option<String> {
    let mut found = None;
    walk(unpacked, &mut |path| {
        if found.is_some() || own_folder(unpacked, path).is_none() {
            return;
        }
        let Ok((text, _)) = crate::screen::read(path) else {
            return;
        };
        found = text.lines().find_map(|line| {
            let (key, title) = line.split_once('=')?;
            let title = title.trim().trim_matches('"').trim();
            let right = key.trim().eq_ignore_ascii_case("modtitle")
                && (1..=60).contains(&title.chars().count())
                && !title.chars().any(char::is_control);
            right.then(|| title.to_owned())
        });
    });
    found
}

/// It is told to the game, so there must be nothing in it to misread.
fn is_plain(name: &str) -> bool {
    (1..=40).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

/// `UnWheel` from `Paths=../UnWheel/Maps/*.ut2`.
fn named_in_settings(folder: &Path) -> Option<String> {
    let mut settings = Vec::new();
    walk(folder, &mut |path| {
        let ini = path
            .extension()
            .is_some_and(|ending| ending.eq_ignore_ascii_case("ini"));
        if ini {
            settings.push(path.to_owned());
        }
    });
    settings.iter().find_map(|path| {
        let (text, _) = crate::screen::read(path).ok()?;
        text.lines().find_map(folder_in)
    })
}

/// The folder beside those of the game that a line of settings names.
pub(super) fn folder_in(line: &str) -> Option<String> {
    let (key, value) = line.split_once('=')?;
    if !key.trim_start_matches('+').eq_ignore_ascii_case("paths") {
        return None;
    }
    let (name, rest) = value.trim().strip_prefix("../")?.split_once('/')?;
    let known = |part: &str| FOLDERS.iter().any(|one| one.eq_ignore_ascii_case(part));
    let within = rest.split('/').next().is_some_and(known);
    (within && !known(name) && is_plain(name)).then(|| name.to_owned())
}

/// Where in the folder of such a mod the files for a folder of the game go.
/// What is for `System` stays with the programs: its settings have to be
/// there.
pub(super) fn within(own: &str, folder: &str) -> Option<String> {
    let kept = folder == FOLDERS[0] || !FOLDERS.contains(&folder);
    (!kept).then(|| format!("{own}/{folder}"))
}

/// Whether a file with this ending is a text beside the packages.
pub(super) fn is_text(ending: &str) -> bool {
    TEXTS.contains(&ending) || ["ini", "ucl", "upl", "txt"].contains(&ending)
}

/// The maps of a mod in the order they are offered. The rooms the engine
/// waits in, black and empty, are none to begin on, and what only shows the
/// name of the mod comes last.
pub(super) fn to_play(mut maps: Vec<String>) -> Vec<String> {
    maps.retain(|map| {
        !["entry", "index"]
            .iter()
            .any(|one| map.eq_ignore_ascii_case(one))
    });
    maps.sort_by_key(|map| {
        let map = map.to_lowercase();
        ["logo", "credits", "startup", "nointro"]
            .iter()
            .any(|one| map.contains(one))
    });
    maps
}

/// Where a story of several levels begins: the one from which most of the
/// others are reached. `ways` says for each level to which ones it leads.
/// `None` for maps that have nothing to do with each other.
pub(super) fn beginning(ways: &[Vec<usize>]) -> Option<usize> {
    let reached = |from: usize| {
        let mut seen = vec![false; ways.len()];
        let mut open = vec![from];
        while let Some(at) = open.pop() {
            if !std::mem::replace(&mut seen[at], true) {
                open.extend(&ways[at]);
            }
        }
        seen.iter().filter(|seen| **seen).count()
    };
    let into = |to: usize| {
        let others = ways.iter().enumerate().filter(|(from, _)| *from != to);
        others.filter(|(_, ways)| ways.contains(&to)).count()
    };
    (0..ways.len())
        .map(|at| (reached(at), std::cmp::Reverse((into(at), at))))
        .max()
        .filter(|(reached, _)| *reached > 1)
        .map(|(_, std::cmp::Reverse((_, at)))| at)
}

/// Where in such a folder a file is: `KFMod20/System`.
fn inside((folder, name): &(PathBuf, String), file: &Path) -> Option<String> {
    let mut place = name.clone();
    for part in file.parent()?.strip_prefix(folder).ok()? {
        place.push('/');
        place.push_str(part.to_str()?);
    }
    Some(place)
}

/// The text to read among several: one that says so, or else the longest.
pub(super) fn readme(texts: &[PathBuf]) -> Option<String> {
    let best = texts
        .iter()
        .filter_map(|path| {
            let size = fs::metadata(path).ok()?.len();
            let name = path.file_name()?.to_string_lossy().to_lowercase();
            (size > 0 && size <= MAX_README).then_some((name.contains("read"), size, path))
        })
        .max()?;
    let bytes = fs::read(best.2).ok()?;
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        // Before Unicode: each byte is a letter of Western Europe.
        Err(error) => error.into_bytes().into_iter().map(char::from).collect(),
    };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text: String = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    (!text.trim().is_empty()).then(|| text.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpacked(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir
    }

    fn names(result: &Result) -> Vec<String> {
        let mut names: Vec<String> = result
            .files
            .iter()
            .map(|file| format!("{}/{}", file.folder, file.name))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_story_begins_where_all_of_it_is_reached_from() {
        // The end comes first by name, and the way back into a level counts
        // for nothing.
        let ways = [vec![], vec![2], vec![0, 1], vec![1]];
        assert_eq!(beginning(&ways), Some(3));
        // A round trip: the first by name.
        assert_eq!(beginning(&[vec![1], vec![0]]), Some(0));
        assert_eq!(beginning(&[vec![], vec![]]), None);
        assert_eq!(beginning(&[vec![0], vec![1]]), None);
        assert_eq!(beginning(&[]), None);
    }

    #[test]
    fn a_mod_packed_without_its_folder_gets_the_one_it_looks_for() {
        let settings = "[Core.System]\n-Paths=../System/*.u\n+Paths=../UnWheel/Maps/*.ut2\n";
        let dir = unpacked(&[
            ("UT2K4Mod.ini", "[MOD]"),
            ("Maps/UW-Track.ut2", "map"),
            ("System/Default.ini", settings),
        ]);
        let result = sort("ut2004", dir.path()).unwrap();
        assert_eq!(result.start.as_deref(), Some("UnWheel"));
        assert!(result
            .files
            .iter()
            .any(|one| one.folder == "UnWheel/Maps" && one.name == "UW-Track.ut2"));
        // Nothing says where it belongs: then it has no start of its own.
        let dir = unpacked(&[("UT2K4Mod.ini", "[MOD]"), ("Maps/UW-Track.ut2", "map")]);
        let result = sort("ut2004", dir.path()).unwrap();
        assert_eq!(result.start, None);
        assert_eq!(result.files[0].folder, "Maps");
    }

    #[test]
    fn files_go_where_the_engine_looks_for_them() {
        let dir = unpacked(&[
            ("A/System/Cool.u", "u"),
            ("A/System/Cool.int", "i"),
            ("A/DM-Cool.UNR", "m"),
            ("A/Cool.umx", "s"),
            ("A/Help/Setup.exe", "no"),
            ("A/System/Cool.dll", "no"),
            ("A/System/UnrealTournament.ini", "no"),
            ("A/System/Cool.ini", "settings"),
            ("A/shot.jpg", "no"),
            ("A/ReadMe.TXT", "Gr\u{fc}\u{df}e\r\nby me"),
            (
                "A/license.txt",
                "much longer than the one to be read, but not it",
            ),
        ]);
        let result = sort("ut99", dir.path()).unwrap();
        assert_eq!(
            names(&result),
            [
                "Maps/DM-Cool.UNR",
                "Music/Cool.umx",
                "System/Cool.ini",
                "System/Cool.int",
                "System/Cool.u"
            ]
        );
        assert_eq!(result.programs, ["Cool.dll"]);
        assert_eq!(result.readme.as_deref(), Some("Grüße\nby me"));
        assert_eq!(result.start, None);
    }

    #[test]
    fn each_engine_has_its_own_kinds_of_files() {
        let files = [("a.unr", ""), ("b.ut2", ""), ("c.ogg", ""), ("d.usx", "")];
        let dir = unpacked(&files);
        assert_eq!(names(&sort("ut99", dir.path()).unwrap()), ["Maps/a.unr"]);
        assert_eq!(
            names(&sort("ut2004", dir.path()).unwrap()),
            ["Maps/b.ut2", "Music/c.ogg", "StaticMeshes/d.usx"]
        );
        for ending in [
            "u", "utx", "unr", "ut2", "ukx", "usx", "ka", "usm", "umx", "uax",
        ] {
            for game in ["ut99", "ut2004"] {
                if let Some(folder) = folder(game, ending) {
                    assert!(FOLDERS.contains(&folder));
                }
            }
        }
    }

    #[test]
    fn figures_stay_figures_beside_code_that_calls_itself_a_mutator() {
        let dir = unpacked(&[
            (
                "System/Aida.upl",
                "[Public]\nPlayer=(DefaultName=\"Aida\",Mesh=Aida.Mesh)\n",
            ),
            ("System/Aida.u", "u"),
            ("System/Runtime.u", "u"),
            (
                "System/Runtime.ucl",
                "Mutator=(ClassName=Runtime.MutRuntime,FallbackName=\"Runtime\")\n",
            ),
            ("Textures/Shared.utx", "t"),
        ]);
        assert_eq!(kind("ut2004", dir.path()), Kind::Model);
        let dir = unpacked(&[
            ("System/Quad.u", "u"),
            ("System/Quad.ucl", "Mutator=(ClassName=Quad.MutQuad)\n"),
        ]);
        assert_eq!(kind("ut2004", dir.path()), Kind::Mutator);
    }

    #[test]
    fn of_two_with_one_name_the_one_in_its_folder_counts() {
        let dir = unpacked(&[("Beta/x.u", "old"), ("Cool/System/X.U", "new")]);
        let result = sort("ut99", dir.path()).unwrap();
        assert_eq!(names(&result), ["System/X.U"]);
        assert_eq!(fs::read_to_string(&result.files[0].from).unwrap(), "new");
    }

    #[test]
    fn a_mod_with_a_start_of_its_own_stays_together() {
        let dir = unpacked(&[
            ("Swarm/UT2K4MOD.ini", "[MOD]\nModTitle=Alien Swarm\n"),
            ("Swarm/System/Default.ini", "its own"),
            ("Swarm/System/Swarm.u", "u"),
            ("Swarm/Maps/Story maps/AO-One.ut2", "m"),
            ("Swarm/Help/setup.exe", "no"),
            ("System/AO-One.ucl", "beside it"),
        ]);
        let result = sort("ut2004", dir.path()).unwrap();
        assert_eq!(result.start.as_deref(), Some("Swarm"));
        assert_eq!(
            names(&result),
            [
                "Swarm/Maps/Story maps/AO-One.ut2",
                "Swarm/System/Default.ini",
                "Swarm/System/Swarm.u",
                "Swarm/UT2K4MOD.ini",
                "System/AO-One.ucl"
            ]
        );
    }
}
