// SPDX-License-Identifier: GPL-3.0-only

//! The mods of Unreal Tournament that are games of their own: Tactical Ops,
//! Infiltration, Unreal Fortress. They have menus of their own, and those
//! only come up when the game is started with the settings the mod brought.
//! Those are from 2000: they name the graphics and the sound of Windows 98
//! and know no screen of today.
//!
//! So the settings of the user's game are taken, and only what makes the mod
//! what it is comes out of its own: its console, its game, its player, and
//! whatever belongs to its packages. The result takes the place of the file
//! the mod brought, in its copy inside the game. What the user changes in
//! the mod goes into the library with it, see [`super::Mods::switch`].
//!
//! UT2003 has mods of this kind too: Face-Off. They name their menu in
//! another place, and look for their files in a folder of their own beside
//! those of the game, because some have the names the game's have.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::sort;
use crate::play::Place;
use crate::screen;

const UT99: &str = "ut99";
const UT2003: &str = "ut2003";
/// Stands in a file of keys that has been put together already. The game
/// keeps what it does not know.
const DONE: &str = "Deck16.Keys";

/// What makes a mod a game of its own, by section. The last two of the first
/// and all of the second only UT2003 knows.
const ITS_OWN: [(&str, &[&str]); 3] = [
    (
        "Engine.Engine",
        &[
            "Console",
            "DefaultGame",
            "DefaultServerGame",
            "GUIController",
        ],
    ),
    (
        "Engine.GameEngine",
        &[
            "MainMenuClass",
            "ConnectingMenuClass",
            "DisconnectMenuClass",
        ],
    ),
    ("URL", &["Class", "LocalMap", "Map"]),
];

/// Where a mod names a menu of its own.
const MENUS: [(&str, &str); 3] = [
    ("Engine.Engine", "Console"),
    ("Engine.Engine", "GUIController"),
    ("Engine.GameEngine", "MainMenuClass"),
];

/// The changes to the game that were ticked last for a match against bots.
/// One for the game itself may be nothing for the mod.
const LAST_CHANGES: (&str, &str) = ("xInterface.Tab_InstantActionMutators", "LastActiveMutators");

/// Without these nobody gets anywhere, so the user's stay.
const MOVING: [&str; 8] = [
    "Fire",
    "AltFire",
    "MoveForward",
    "MoveBackward",
    "StrafeLeft",
    "StrafeRight",
    "Jump",
    "ShowMenu",
];

#[derive(Debug, Clone)]
struct Section {
    name: String,
    lines: Vec<String>,
}

impl Section {
    fn value(&self, key: &str) -> Option<&str> {
        self.lines
            .iter()
            .filter_map(|line| line.split_once('='))
            .find(|(name, _)| name.trim().eq_ignore_ascii_case(key))
            .map(|(_, value)| value.trim())
    }

    fn set(&mut self, key: &str, value: &str) {
        let line = format!("{key}={value}");
        let there = self.lines.iter_mut().find(|line| {
            line.split_once('=')
                .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(key))
        });
        match there {
            Some(there) => *there = line,
            None => self.lines.insert(0, line),
        }
    }

    /// The package a section is for: `[s_SWAT.s_SWATGame]` is for `s_SWAT`.
    fn package(&self) -> String {
        let package = self.name.split('.').next().unwrap_or_default();
        package.trim().to_lowercase()
    }
}

fn sections(text: &str) -> Vec<Section> {
    let mut all: Vec<Section> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            all.push(Section {
                name: name.to_owned(),
                lines: Vec::new(),
            });
        } else if let Some(section) = all.last_mut().filter(|_| !trimmed.is_empty()) {
            section.lines.push(line.to_owned());
        }
    }
    all
}

fn written(sections: &[Section]) -> String {
    let mut text = String::new();
    for section in sections {
        text.push_str(&format!("[{}]\r\n", section.name));
        for line in &section.lines {
            text.push_str(line);
            text.push_str("\r\n");
        }
        text.push_str("\r\n");
    }
    text
}

fn find<'a>(sections: &'a [Section], name: &str) -> Option<&'a Section> {
    sections
        .iter()
        .find(|section| section.name.eq_ignore_ascii_case(name))
}

/// The sections of the mod's own packages, in place of any the user's file
/// has under the same names.
fn with_packages(mine: &mut Vec<Section>, its: &[Section], packages: &HashSet<String>) {
    for section in its {
        if !packages.contains(&section.package()) {
            continue;
        }
        mine.retain(|one| !one.name.eq_ignore_ascii_case(&section.name));
        mine.push(section.clone());
    }
}

fn settings(mine: &str, its: &str, packages: &HashSet<String>) -> String {
    let its = sections(its);
    let mut all = sections(mine);
    for (name, keys) in ITS_OWN {
        let Some(from) = find(&its, name) else {
            continue;
        };
        for section in &mut all {
            if section.name.eq_ignore_ascii_case(name) {
                for key in keys {
                    if let Some(value) = from.value(key) {
                        section.set(key, value);
                    }
                }
            }
        }
    }
    // What others need who join a game that is opened out of the mod.
    let engine = "Engine.GameEngine";
    if let (Some(from), Some(to)) = (
        find(&its, engine),
        all.iter_mut()
            .find(|section| section.name.eq_ignore_ascii_case(engine)),
    ) {
        for line in &from.lines {
            let package = line.strip_prefix("ServerPackages=").map(str::trim);
            if package.is_some_and(|package| packages.contains(&package.to_lowercase()))
                && !to.lines.iter().any(|one| one.eq_ignore_ascii_case(line))
            {
                to.lines.push(line.clone());
            }
        }
    }
    // Its folder comes first: of two files with one name its own is meant.
    let system = "Core.System";
    if let (Some(from), Some(to)) = (
        find(&its, system),
        all.iter_mut()
            .find(|section| section.name.eq_ignore_ascii_case(system)),
    ) {
        let own = |line: &&String| sort::folder_in(line).is_some();
        let own: Vec<String> = from.lines.iter().filter(own).cloned().collect();
        to.lines.retain(|line| !own.contains(line));
        let is_path = |line: &String| line.to_lowercase().starts_with("paths=");
        let first = to.lines.iter().position(is_path).unwrap_or(to.lines.len());
        to.lines.splice(first..first, own);
    }
    // Those of the mod, and none where it does not say.
    let (section, key) = LAST_CHANGES;
    if let Some(to) = all
        .iter_mut()
        .find(|one| one.name.eq_ignore_ascii_case(section))
    {
        let from = find(&its, section).and_then(|from| from.value(key));
        to.set(key, from.unwrap_or_default());
    }
    with_packages(&mut all, &its, packages);
    written(&all)
}

/// The user's keys with those the mod needs beside them.
fn keys(mine: &str, its: &str, packages: &HashSet<String>) -> String {
    let its = sections(its);
    let mut all = sections(mine);
    let input = "Engine.Input";
    if let (Some(from), Some(to)) = (
        find(&its, input),
        all.iter_mut()
            .find(|section| section.name.eq_ignore_ascii_case(input)),
    ) {
        for line in &from.lines {
            let Some((key, command)) = line.split_once('=') else {
                continue;
            };
            let (key, command) = (key.trim(), command.trim());
            let bound = |command: &str| {
                let is = |line: &&String| {
                    line.split_once('=')
                        .is_some_and(|(_, one)| one.trim().eq_ignore_ascii_case(command))
                };
                to.lines.iter().filter(is).count()
            };
            // Its controller is one of 2000, the user's is set up.
            let other = key.starts_with("Aliases[") || key.starts_with("Joy");
            if command.is_empty() || other || bound(command) > 0 {
                continue;
            }
            let free = match to.value(key).unwrap_or_default() {
                "" => true,
                // Talk is worth a free key only.
                _ if talk(command) => false,
                now => !MOVING.iter().any(|one| one.eq_ignore_ascii_case(now)) || bound(now) > 1,
            };
            if free {
                to.set(key, command);
            }
        }
    }
    let player = "DefaultPlayer";
    if let (Some(from), Some(to)) = (
        find(&its, player),
        all.iter_mut()
            .find(|section| section.name.eq_ignore_ascii_case(player)),
    ) {
        for line in &from.lines {
            if let Some((key, value)) = line.split_once('=') {
                if !key.trim().eq_ignore_ascii_case("Name") {
                    to.set(key.trim(), value.trim());
                }
            }
        }
    }
    with_packages(&mut all, &its, packages);
    all.push(Section {
        name: DONE.to_owned(),
        lines: vec!["Done=True".to_owned()],
    });
    written(&all)
}

fn talk(command: &str) -> bool {
    let first = command.split_whitespace().next().unwrap_or_default();
    ["speech", "say", "teamsay", "taunt", "mutate"]
        .iter()
        .any(|one| one.eq_ignore_ascii_case(first))
}

/// The settings among the files of a mod that bring up a menu of its own.
/// `files` are the names of those it has in `System`, `folder` where they
/// lie. Answers with the name of the file.
pub(super) fn settings_among<'a>(game: &str, files: &[&'a str], folder: &Path) -> Option<&'a str> {
    if ![UT99, UT2003].contains(&game) {
        return None;
    }
    let packages = packages(files);
    let mut settings: Vec<&str> = files
        .iter()
        .filter(|name| name.to_ascii_lowercase().ends_with(".ini"))
        .copied()
        .collect();
    if game == UT2003 {
        // Copies to go back to lie beside the ones that count.
        settings.sort_by_key(|name| (name.to_lowercase().starts_with("def"), name.len()));
    }
    settings.into_iter().find(|name| {
        screen::read(&folder.join(name)).is_ok_and(|(text, _)| {
            let mut menus = MENUS
                .iter()
                .filter_map(|(section, key)| screen::value_of(&text, section, key));
            menus.any(|class| packages.contains(&package_of(class)))
        })
    })
}

/// The package of a class, which is also written `Class'INF_Console.Console'`.
fn package_of(class: &str) -> String {
    let name = class.split('\'').nth(1).unwrap_or(class);
    let package = name.split('.').next().unwrap_or_default();
    package.trim().to_lowercase()
}

/// Whether the settings are put together from those of the game as they are
/// at each start, and the game has to be made ready as always before.
pub(super) fn follows(game: &str) -> bool {
    game == UT2003
}

/// The folder a mod wants its files in, beside those of the game, by its
/// settings `name` in `system`.
pub(super) fn folder_of(name: &str, game: &str, system: &Path) -> Option<String> {
    if game != UT2003 {
        return None;
    }
    let (text, _) = screen::read(&system.join(name)).ok()?;
    text.lines().find_map(sort::folder_in)
}

/// The same for a mod that has just been unpacked.
pub(super) fn folder_among(game: &str, all: &[PathBuf]) -> Option<String> {
    let name = |path: &PathBuf| Some(path.file_name()?.to_str()?.to_owned());
    let names: Vec<String> = all.iter().filter_map(name).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    // They need not lie together.
    let mut folders: Vec<&Path> = all.iter().filter_map(|path| path.parent()).collect();
    folders.dedup();
    folders
        .into_iter()
        .find_map(|folder| folder_of(settings_among(game, &names, folder)?, game, folder))
}

fn packages(files: &[&str]) -> HashSet<String> {
    files
        .iter()
        .filter_map(|name| {
            let name = name.to_lowercase();
            Some(name.strip_suffix(".u")?.to_owned())
        })
        .collect()
}

/// Puts the settings of a mod that is on together and tells what the game
/// is started with, and the file with the settings. `kept` is the folder
/// `System` of the mod in the library.
pub(super) fn prepare(
    place: &Place,
    name: &str,
    files: &[&str],
    kept: &Path,
) -> io::Result<(Vec<String>, PathBuf)> {
    let missing = || io::Error::new(io::ErrorKind::NotFound, "the game has no settings");
    if name.contains(char::is_whitespace) {
        // The game would split it.
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the settings of the mod cannot be used",
        ));
    }
    let mine = place.settings.as_ref().ok_or_else(missing)?;
    let system = mine.parent().ok_or_else(missing)?;
    let packages = packages(files);
    // Before its first start the game has only its defaults.
    let defaults = screen::defaults(place, mine);
    let or_default = |file: PathBuf, default: Option<PathBuf>| {
        Some(file)
            .filter(|file| file.is_file())
            .or(default.filter(|file| file.is_file()))
            .ok_or_else(missing)
    };
    let target = system.join(name);
    let (text, encoding) = screen::read(&or_default(mine.clone(), defaults.clone())?)?;
    let (its, _) = screen::read(&target)?;
    screen::write(&target, &settings(&text, &its, &packages), encoding)?;

    // Always a file of its own for the keys: the menu of the mod writes the
    // player of the mod into it, which the game does not know without it.
    let file = keys_file(name, files);
    let target_keys = system.join(&file);
    if !target_keys.is_file() && kept.join(&file).is_file() {
        fs::copy(kept.join(&file), &target_keys)?;
    }
    let mut player = String::new();
    if target_keys.is_file() {
        player = screen::read(&target_keys)?.0;
    } else if let Some(class) = screen::value_of(&its, "URL", "Class") {
        player = format!("[DefaultPlayer]\r\nClass={class}\r\n");
    }
    if find(&sections(&player), DONE).is_none() {
        let default = defaults.map(|file| file.with_file_name("DefUser.ini"));
        let (text, encoding) = screen::read(&or_default(system.join("User.ini"), default)?)?;
        screen::write(&target_keys, &keys(&text, &player, &packages), encoding)?;
    }
    let arguments = vec![format!("-ini={name}"), format!("-userini={file}")];
    Ok((arguments, target))
}

/// The file with the keys of a mod. One of them has none of its own.
fn keys_file(name: &str, files: &[&str]) -> String {
    let file = format!("{}User.ini", &name[..name.len() - ".ini".len()]);
    let its = files.iter().find(|one| one.eq_ignore_ascii_case(&file));
    its.map_or(file, |its| (*its).to_owned())
}

/// Takes the keys out of the game again that [`prepare`] had to make, and
/// keeps them with the mod.
pub(super) fn away(system: &Path, name: &str, files: &[&str], kept: &Path) -> io::Result<()> {
    let file = keys_file(name, files);
    let there = system.join(&file);
    if files.contains(&file.as_str()) || !there.is_file() {
        return Ok(());
    }
    if find(&sections(&screen::read(&there)?.0), DONE).is_none() {
        return Ok(());
    }
    fs::copy(&there, kept.join(&file))?;
    fs::remove_file(&there)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINE: &str = "[URL]\r\nName=Player\r\nMap=Index.unr\r\nClass=Botpack.TMale1\r\n\r\n\
        [Engine.Engine]\r\nGameRenderDevice=OpenGLDrv.OpenGLRenderDevice\r\nConsole=UTMenu.UTConsole\r\n\
        DefaultGame=Botpack.DeathMatchPlus\r\n\r\n\
        [Engine.GameEngine]\r\nServerPackages=Botpack\r\n\r\n\
        [s_SWAT.s_SWATGame]\r\nRounds=1\r\n";
    const ITS: &str = "[URL]\nName=Player\nMap=Entry.unr\nClass=s_SWAT.s_Player_T\n\
        [Engine.Engine]\nGameRenderDevice=SoftDrv.SoftwareRenderDevice\nConsole=TOPModels.TO_Console\n\
        DefaultGame=s_SWAT.s_SWATGame\n[WinDrv.WindowsClient]\nFullscreenViewportX=640\n\
        [Engine.GameEngine]\nServerPackages=Botpack\nServerPackages=s_SWAT\n\
        [s_SWAT.s_SWATGame]\nRounds=9\n";

    #[test]
    fn the_mod_brings_its_menu_and_the_rest_stays_the_users() {
        let packages = packages(&["s_SWAT.u", "TOPModels.u", "TacticalOps.ini"]);
        let text = settings(MINE, ITS, &packages);
        let value = |section, key| screen::value_of(&text, section, key);
        assert_eq!(
            value("Engine.Engine", "Console"),
            Some("TOPModels.TO_Console")
        );
        assert_eq!(value("URL", "Class"), Some("s_SWAT.s_Player_T"));
        assert_eq!(
            value("Engine.Engine", "GameRenderDevice"),
            Some("OpenGLDrv.OpenGLRenderDevice")
        );
        assert!(!text.contains("WinDrv"));
        assert_eq!(text.matches("ServerPackages=").count(), 2);
        // What was changed in the mod is not lost at the next start.
        assert_eq!(value("s_SWAT.s_SWATGame", "Rounds"), Some("9"));
        assert_eq!(text.matches("[s_SWAT.s_SWATGame]").count(), 1);
        assert_eq!(settings(MINE, &text, &packages), text);
    }

    #[test]
    fn what_was_ticked_for_the_game_is_not_ticked_for_the_mod() {
        let (section, key) = LAST_CHANGES;
        let with = |value: &str| format!("[{section}]\r\n{key}={value}\r\n");
        let packages = packages(&["Faceoff.u"]);
        let ticked = |its: &str| {
            let text = settings(&with("XGame.MutInstaGib"), its, &packages);
            screen::value_of(&text, section, key).map(str::to_owned)
        };
        assert_eq!(ticked(&with("")).unwrap_or_default(), "");
        assert_eq!(ticked("[URL]\n").unwrap_or_default(), "");
        // What was ticked in the mod stays.
        assert_eq!(
            ticked(&with("XGame.MutQuadJump")).as_deref(),
            Some("XGame.MutQuadJump")
        );
    }

    #[test]
    fn a_menu_is_known_however_its_class_is_written() {
        assert_eq!(package_of("Class'INF_Console.INFc_Console'"), "inf_console");
        assert_eq!(package_of("Faceoff.FOGUI_MainMenu"), "faceoff");
        assert_eq!(package_of("None"), "none");
    }

    #[test]
    fn the_mod_gets_its_keys_and_the_user_keeps_walking() {
        let mine = "[DefaultPlayer]\r\nName=Me\r\nClass=Botpack.TMale1\r\n[Engine.Input]\r\n\
            W=MoveForward\r\nMiddleMouse=MoveForward\r\nSpace=Jump\r\nR=TeamTalk\r\nF=\r\nG=Grab\r\n";
        let its = "[DefaultPlayer]\nName=Player\nClass=INF.Soldier\n[Engine.Input]\n\
            MiddleMouse=button bInfReload\nSpace=speech 0 0 0\nR=InfToggleRadar\nF=speech 1\nUp=MoveForward\nW=InfLean\nG=speech 2\nJoyX=Axis aTurn\n";
        let text = keys(mine, its, &HashSet::new());
        let value = |section, key| screen::value_of(&text, section, key);
        assert_eq!(
            value("Engine.Input", "MiddleMouse"),
            Some("button bInfReload")
        );
        // Its last key for that now.
        assert_eq!(value("Engine.Input", "W"), Some("MoveForward"));
        assert_eq!(value("Engine.Input", "Space"), Some("Jump"));
        assert_eq!(value("Engine.Input", "R"), Some("InfToggleRadar"));
        assert_eq!(value("Engine.Input", "F"), Some("speech 1"));
        assert_eq!(value("Engine.Input", "G"), Some("Grab"));
        assert_eq!(value("Engine.Input", "Up"), None);
        assert_eq!(value("Engine.Input", "JoyX"), None);
        assert_eq!(value("DefaultPlayer", "Name"), Some("Me"));
        assert_eq!(value("DefaultPlayer", "Class"), Some("INF.Soldier"));
        assert!(text.contains("[Deck16.Keys]"));
    }
}
