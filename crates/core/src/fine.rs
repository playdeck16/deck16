// SPDX-License-Identifier: GPL-3.0-only

//! What those set who know exactly how they want to play: the way the mouse
//! goes for a full turn, the angle of view in degrees, the pictures per
//! second and the line to the servers. Said once in the same measure for
//! every game, and counted here into what each game calls it.
//!
//! Everything is written into the settings files right before a start. What
//! was there before is noted, so that a choice taken back leaves the file as
//! it was. A key the user changed by hand stays, see [`crate::expert`].

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::platform::Os;
use crate::play::Place;
use crate::profile;
use crate::screen::{self, value_of};
use crate::style::{marked, with_added};

const FILE: &str = "fine.json";
/// What stood in the files before, beside the choices.
const BEFORE: &str = "fine-before.json";

/// How many pictures per second a game draws at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pace {
    /// As many as the screen shows.
    Screen,
    /// As many as it can.
    Free,
}

/// The mouse, the same in every game.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Mouse {
    /// The way for a full turn in centimetres. `None`: as in each game.
    pub turn: Option<f64>,
    /// What the mouse counts per inch.
    pub dpi: u32,
    /// No smoothing and no acceleration by the games.
    pub straight: bool,
}

impl Default for Mouse {
    fn default() -> Self {
        Mouse {
            turn: None,
            dpi: 800,
            straight: false,
        }
    }
}

/// The choices for one game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Choice {
    /// The angle from the left edge of the picture to the right, in degrees.
    pub view: Option<u16>,
    pub pace: Option<Pace>,
    /// The line is slow: the games ask servers for as little as they did
    /// when they were new. Else they ask for what the lines of today carry.
    pub slow_line: bool,
    /// The game records every match by itself.
    pub record: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fine {
    pub mouse: Mouse,
    pub games: BTreeMap<String, Choice>,
}

/// What can be chosen for a game. The interface shows only this.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Can {
    /// The smallest and the largest angle the game keeps to.
    pub view: Option<(u16, u16)>,
    pub pace: bool,
    pub line: bool,
    pub straight: bool,
    /// The way of the mouse can be set by Deck16.
    pub turn: bool,
    pub record: bool,
}

/// The games there is something to choose for.
pub const GAMES: [&str; 7] = [
    "unreal", "ut99", "ut2003", "unreal2", "ut2004", "ut3", "ut4",
];

pub fn can(game: &str) -> Can {
    match game {
        "ut99" => Can {
            view: Some((80, 130)),
            pace: true,
            line: true,
            straight: true,
            turn: turn_of(game, 90.0).is_some(),
            record: true,
        },
        "unreal" => Can {
            view: Some((80, 130)),
            pace: true,
            line: true,
            straight: true,
            turn: turn_of(game, 90.0).is_some(),
            record: false,
        },
        "ut2004" => Can {
            view: Some((80, 130)),
            pace: true,
            line: true,
            straight: true,
            turn: turn_of(game, 90.0).is_some(),
            record: true,
        },
        "ut2003" => Can {
            view: Some((80, 100)),
            line: true,
            straight: true,
            turn: turn_of(game, 90.0).is_some(),
            ..Can::default()
        },
        "unreal2" => Can {
            view: Some((80, 130)),
            straight: true,
            turn: turn_of(game, 90.0).is_some(),
            ..Can::default()
        },
        // It holds its view to this itself, whatever it is told.
        "ut3" => Can {
            view: Some((80, 100)),
            pace: true,
            line: true,
            straight: true,
            turn: true,
            ..Can::default()
        },
        "ut4" => Can {
            view: Some((80, 120)),
            pace: true,
            line: true,
            straight: true,
            turn: true,
            ..Can::default()
        },
        _ => Can::default(),
    }
}

impl Fine {
    /// What is remembered. A file that cannot be read counts as none.
    pub fn load(data_dir: &Path) -> Self {
        fs::read(data_dir.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        write_json(&data_dir.join(FILE), self)
    }

    /// Takes only what makes sense: this may come from somebody else.
    pub fn checked(mut self) -> Self {
        let turn = |turn: f64| (turn.is_finite() && turn > 0.0).then(|| turn.clamp(5.0, 200.0));
        self.mouse.turn = self.mouse.turn.and_then(turn);
        self.mouse.dpi = self.mouse.dpi.clamp(100, 32_000);
        self.games.retain(|game, choice| {
            let can = can(game);
            choice.view = match (choice.view, can.view) {
                (Some(view), Some((least, most))) => Some(view.clamp(least, most)),
                _ => None,
            };
            choice.pace = choice.pace.filter(|_| can.pace);
            choice.slow_line &= can.line;
            choice.record &= can.record;
            *choice != Choice::default()
        });
        self
    }

    /// What the mouse counts for a full turn, if that is chosen.
    fn counts(&self) -> Option<f64> {
        let Mouse { turn, dpi, .. } = self.mouse;
        Some(turn? / 2.54 * f64::from(dpi))
    }
}

fn write_json(file: &Path, what: &impl Serialize) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let half = file.with_extension("half");
    fs::write(&half, serde_json::to_vec_pretty(what)?)?;
    fs::rename(half, file)
}

/// How a game is about to start.
#[derive(Debug, Clone, Copy)]
pub struct Wish<'a> {
    pub game: &'a str,
    pub os: Os,
    /// With the second pair of settings files, see [`crate::style`].
    pub remastered: bool,
    /// The picture it opens with, in pixels.
    pub size: Option<(u32, u32)>,
    /// The pictures a second the screen shows.
    pub hertz: Option<u32>,
    /// Whether the screen has two pixels for every point.
    pub sharp: bool,
}

/// One value in one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Set {
    file: PathBuf,
    section: String,
    key: String,
    value: String,
    /// What was there before Deck16 set it.
    before: Option<String>,
}

impl Set {
    fn is_for(&self, other: &Set) -> bool {
        self.file == other.file
            && self.section.eq_ignore_ascii_case(&other.section)
            && self.key.eq_ignore_ascii_case(&other.key)
    }
}

/// Writes the choices into the settings files of a game, and puts back what
/// is no longer chosen. Not to be called while the game is running. Answers
/// whether anything had to be changed.
pub fn prepare(data_dir: &Path, place: &Place, fine: &Fine, wish: &Wish) -> io::Result<bool> {
    let note = data_dir.join(BEFORE);
    let mut all: BTreeMap<String, Vec<Set>> = fs::read(&note)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let noted = all.remove(wish.game).unwrap_or_default();
    let files = Files::of(place, wish);
    let wanted = wanted(fine, wish, &files);
    if wanted.is_empty() && noted.is_empty() {
        return Ok(false);
    }
    let mut texts: BTreeMap<PathBuf, (String, String, screen::Encoding)> = BTreeMap::new();
    for set in wanted.iter().chain(&noted) {
        if texts.contains_key(&set.file) {
            continue;
        }
        if let Some((text, encoding)) = files.read(&set.file) {
            texts.insert(set.file.clone(), (text.clone(), text, encoding));
        }
    }
    // Back with what is not wanted any more, unless it was changed since.
    for old in &noted {
        if wanted.iter().any(|set| set.is_for(old)) {
            continue;
        }
        let Some((_, text, _)) = texts.get_mut(&old.file) else {
            continue;
        };
        if value_of(text, &old.section, &old.key) == Some(old.value.as_str()) {
            *text = match &old.before {
                Some(before) => with_added(text, &old.section, &old.key, before),
                None => without(text, &old.section, &old.key),
            };
        }
    }
    let mut sets = Vec::new();
    for mut set in wanted {
        let Some((_, text, _)) = texts.get_mut(&set.file) else {
            continue;
        };
        set.before = match noted.iter().find(|old| old.is_for(&set)) {
            Some(old) => old.before.clone(),
            None => value_of(text, &set.section, &set.key).map(str::to_owned),
        };
        *text = with_added(text, &set.section, &set.key, &set.value);
        sets.push(set);
    }
    // Noted first: if Deck16 ends in between, it still knows the way back.
    if sets != noted {
        if !sets.is_empty() {
            all.insert(wish.game.to_owned(), sets);
        }
        write_json(&note, &all)?;
    }
    let mut changed = false;
    for (file, (before, after, encoding)) in texts {
        if before != after || !file.exists() {
            match profile::is_profile(&file) {
                true => profile::write(&file, &after)?,
                false => screen::write(&file, &after, encoding)?,
            }
            changed = true;
        }
    }
    Ok(changed)
}

/// The text without one line of one section.
fn without(text: &str, section: &str, key: &str) -> String {
    let header = format!("[{section}]");
    let mut inside = false;
    text.split_inclusive('\n')
        .filter(|line| {
            let line = line.trim();
            if line.starts_with('[') {
                inside = line.eq_ignore_ascii_case(&header);
            }
            let this = line
                .split_once('=')
                .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(key));
            !(inside && this)
        })
        .collect()
}

/// The settings files a start uses, and those a fresh one is made from.
struct Files {
    game: Option<PathBuf>,
    user: Option<PathBuf>,
    /// The folder with the settings of the third and fourth engine.
    folders: Vec<PathBuf>,
    /// The files in which these two keep the mouse and the view.
    profiles: Vec<PathBuf>,
    fresh: Vec<(PathBuf, PathBuf)>,
    /// What the game gets for one count of the mouse: on a sharp screen of
    /// a Mac, Wine makes two of it, as many as there are pixels.
    count: f64,
}

impl Files {
    fn of(place: &Place, wish: &Wish) -> Files {
        let folders = crate::online::settings_folders(wish.game, place);
        let mut files = Files {
            game: None,
            user: None,
            profiles: profile::beside(wish.game, &folders),
            folders,
            fresh: Vec::new(),
            count: match wish.sharp && crate::wine::needed(&place.executable) {
                true => 2.0,
                false => 1.0,
            },
        };
        let Some(own) = &place.settings else {
            return files;
        };
        let user = own.with_file_name("User.ini");
        if let Some(defaults) = screen::defaults(place, own) {
            let user_defaults = defaults.with_file_name("DefUser.ini");
            files.fresh = vec![(own.clone(), defaults), (user.clone(), user_defaults)];
        }
        let pick = |file: PathBuf| match wish.remastered {
            true => marked(&file),
            false => file,
        };
        files.game = Some(pick(own.clone()));
        files.user = Some(pick(user));
        files
    }

    fn read(&self, file: &Path) -> Option<(String, screen::Encoding)> {
        if profile::is_profile(file) {
            let text = profile::read(file).ok()?;
            return Some((text, screen::Encoding::Bytes));
        }
        if !file.is_file() && file.file_name().is_some_and(|name| name == RECORDER) {
            // The game adds the rest to it.
            return Some((String::new(), screen::Encoding::Bytes));
        }
        let defaults = self.fresh.iter().find(|(fresh, _)| fresh == file);
        let source = match file.is_file() {
            true => file,
            false => defaults.map(|(_, defaults)| defaults.as_path())?,
        };
        screen::read(source).ok()
    }
}

/// The angle on the screens of old that shows as much from top to bottom as
/// `degrees` from left to right do on this one.
///
/// Beside the camera of a MacBook a game gets a little less than the whole
/// screen. The angle is then one or two degrees off, and the way of the
/// mouse by as many percent.
fn narrow(degrees: f64, size: Option<(u32, u32)>) -> f64 {
    let wider = size.map_or(1.0, |(width, height)| {
        (f64::from(width) / f64::from(height.max(1)) * 0.75).max(1.0)
    });
    2.0 * ((degrees.to_radians() / 2.0).tan() / wider)
        .atan()
        .to_degrees()
}

/// What each game turns, in degrees for one count of the mouse at a
/// sensitivity and an axis speed of 1, with the angle `view` it counts with.
///
/// The scripts of the games say `32 * aMouseX * MouseSensitivity *
/// DesiredFOV * 0.01111`, in steps of which 65536 make a full turn. What
/// their drivers make of one count of the mouse is measured: so many counts
/// until the picture was the same again. On a Mac, and the same came out for
/// the drivers of Windows.
fn turn_of(game: &str, view: f64) -> Option<f64> {
    let count = match game {
        // 2370.4 counts at a sensitivity of 3 and a speed of 6, in both.
        "ut99" | "unreal" => 0.048,
        // 1706.7 counts at a sensitivity of 3 and a speed of 2.
        "ut2004" => 0.2,
        // 2621.4 counts at a sensitivity of 25.
        "ut3" => 1.0 / 32.0,
        // It counts in degrees, two of them for each count: 1620 counts at a
        // sensitivity of 0.1 and 100 degrees, 1350 at 0.15 and 80 degrees.
        "ut4" => return Some(2.0 * view * 0.01111),
        _ => return None,
    };
    Some(32.0 * count * view * 0.01111 * 360.0 / 65536.0)
}

/// The mouse and the view of the two games that keep them in profiles. What
/// is not in a profile yet is left alone: the game writes one at its end.
fn in_profiles(
    fine: &Fine,
    choice: Choice,
    wish: &Wish,
    files: &Files,
    add: &mut impl FnMut(&Option<PathBuf>, &str, &str, String),
) {
    let third = wish.game == "ut3";
    let (view, sensitivity) = match third {
        true => ("384", "423"),
        false => ("PlayerFOV", "MouseSensitivity"),
    };
    for file in &files.profiles {
        let Some((text, _)) = files.read(file) else {
            continue;
        };
        let has = |key: &str| value_of(&text, profile::SECTION, key);
        let mut set = |key: &str, value: String| {
            if has(key).is_some() {
                add(&Some(file.clone()), profile::SECTION, key, value);
            }
        };
        let angle = choice.view.map(f64::from);
        if let Some(angle) = angle {
            set(view, angle.to_string());
        }
        if fine.mouse.straight || fine.mouse.turn.is_some() {
            set(if third { "420" } else { "MouseAcceleration" }, "0".into());
        }
        let angle = angle.or_else(|| has(view)?.parse().ok()).unwrap_or(90.0);
        if let (Some(counts), Some(one)) = (fine.counts(), turn_of(wish.game, angle)) {
            let wanted = 360.0 / (counts * one * files.count);
            set(
                sensitivity,
                match third {
                    // In hundredths.
                    true => (wanted * 100.0).round().max(1.0).to_string(),
                    false => (wanted as f32).to_string(),
                },
            );
        }
    }
}

const CLIENTS: [&str; 2] = ["SDLDrv.SDLClient", "WinDrv.WindowsClient"];
/// The settings of the recorder that comes with Unreal Tournament.
const RECORDER: &str = "udemo.ini";
const NET: &str = "IpDrv.TcpNetDriver";
/// What a client asks servers for, in bytes a second. Those for matches
/// want 15000 to 25000, and none sends more than it wants to.
const LINE: u32 = 25_000;
/// The game of 2014 tells more about every player.
const LINE_UT4: u32 = 100_000;

fn wanted(fine: &Fine, wish: &Wish, files: &Files) -> Vec<Set> {
    let can = can(wish.game);
    let choice = fine.games.get(wish.game).copied().unwrap_or_default();
    let mut sets: Vec<Set> = Vec::new();
    let mut add = |file: &Option<PathBuf>, section: &str, key: &str, value: String| {
        if let Some(file) = file {
            sets.push(Set {
                file: file.clone(),
                section: section.to_owned(),
                key: key.to_owned(),
                value,
                before: None,
            });
        }
    };
    let Files { game, user, .. } = files;
    let newer = matches!(wish.game, "ut2003" | "ut2004" | "unreal2");
    let controller = if newer {
        "Engine.PlayerController"
    } else {
        "Engine.PlayerPawn"
    };
    let now = |file: &Option<PathBuf>, section: &str, key: &str| -> Option<String> {
        let (text, _) = files.read(file.as_deref()?)?;
        value_of(&text, section, key).map(str::to_owned)
    };
    let number = |text: Option<String>| text.and_then(|text| text.parse::<f64>().ok());

    // ---------------------------------------------------------- the view
    let degrees = |angle: f64| format!("{angle:.6}");
    let mut counted = number(now(user, controller, "DesiredFOV")).unwrap_or(90.0);
    let later = matches!(wish.game, "ut3" | "ut4");
    if later {
        in_profiles(fine, choice, wish, files, &mut add);
    } else if let Some(view) = choice.view.filter(|_| can.view.is_some()) {
        let view = f64::from(view);
        let old = narrow(view, wish.size);
        counted = match wish.game {
            // It does the sum for wide screens itself.
            "ut2004" => old,
            _ => view,
        };
        match wish.game {
            "ut99" => {
                add(user, controller, "FOVFix", "2".into());
                add(user, controller, "DesiredNarrowFOV", degrees(old));
            }
            "unreal" => add(user, controller, "MainFOV", degrees(view)),
            "ut2004" => add(user, controller, "HorizPlusFOVScale", degrees(1.0)),
            _ => {}
        }
        for key in ["DesiredFOV", "DefaultFOV"] {
            add(user, controller, key, degrees(counted));
        }
    }

    // --------------------------------------------------------- the mouse
    let turns = fine.mouse.turn.is_some() && can.turn && !later;
    // A way that is always the same needs a mouse without acceleration.
    if (fine.mouse.straight || turns) && can.straight && !later {
        if newer {
            add(user, "Engine.PlayerInput", "MouseSmoothingMode", "0".into());
            add(
                user,
                "Engine.PlayerInput",
                "MouseAccelThreshold",
                "0.000000".into(),
            );
        } else {
            add(user, controller, "bNoMouseSmoothing", "True".into());
            add(user, controller, "bMaxMouseSmoothing", "False".into());
        }
    }
    let one = turn_of(wish.game, counted).filter(|_| !later);
    if let (Some(counts), Some(one)) = (fine.counts(), one) {
        // The games also have a factor in the line that names the axis.
        let speed = now(user, "Engine.Input", "MouseX")
            .and_then(|line| {
                let at = line.to_ascii_lowercase().find("speed=")?;
                let rest = &line[at + 6..];
                let end = rest.find([' ', '|']).unwrap_or(rest.len());
                rest[..end].parse::<f64>().ok()
            })
            .filter(|speed| *speed > 0.0)
            .unwrap_or(2.0);
        let sensitivity = 360.0 / (counts * one * speed);
        let section = if newer {
            "Engine.PlayerInput"
        } else {
            controller
        };
        add(user, section, "MouseSensitivity", degrees(sensitivity));
    }

    // ------------------------------------------------ pictures per second
    let pace = choice.pace.filter(|_| can.pace);
    // Without the pace of the screen there is nothing to hold to.
    let limit = match pace {
        Some(Pace::Screen) => wish.hertz,
        _ => None,
    };
    if pace.is_some() && (pace == Some(Pace::Free) || limit.is_some()) {
        match wish.game {
            "ut2004" => {
                for client in CLIENTS {
                    let offline = limit.unwrap_or(1000).to_string();
                    add(game, client, "MaxOfflineFrameRate", offline);
                    // Servers of this game allow no more than 250.
                    let online = limit.unwrap_or(250).min(250).to_string();
                    add(game, client, "MaxOnlineFrameRate", online);
                }
            }
            "ut99" | "unreal" => {
                for client in CLIENTS {
                    let limit = limit.unwrap_or(0).to_string();
                    add(game, client, "FrameRateLimit", limit);
                }
            }
            "ut3" => {
                for folder in &files.folders {
                    let file = Some(folder.join("UTEngine.ini"));
                    let engine = "Engine.GameEngine";
                    // The game knows a limit only together with smoothing.
                    let smooth = if limit.is_some() { "TRUE" } else { "FALSE" };
                    add(&file, engine, "bSmoothFrameRate", smooth.into());
                    if let Some(limit) = limit {
                        // It stays a little below what is said here.
                        let most = (limit + 2).to_string();
                        add(&file, engine, "MaxSmoothedFrameRate", most);
                    }
                }
            }
            "ut4" => {
                for folder in &files.folders {
                    let file = Some(folder.join("GameUserSettings.ini"));
                    let section = "/Script/UnrealTournament.UTGameUserSettings";
                    let limit = format!("{}.000000", limit.unwrap_or(0));
                    add(&file, section, "FrameRateLimit", limit);
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------- the recorder
    if choice.record && can.record {
        match wish.game {
            // Every match. See `demos::wake` for what else it takes.
            "ut99" => {
                let file = game.as_ref().map(|file| file.with_file_name(RECORDER));
                add(&file, "udemo.DemoSettings", "LevelRecord", "1".into());
            }
            // The game does it for matches on servers only.
            "ut2004" => add(user, "XGame.xPlayer", "bAutoDemoRec", "True".into()),
            _ => {}
        }
    }

    // ---------------------------------------------------------- the line
    if can.line && !choice.slow_line && wish.game == "ut4" {
        for folder in &files.folders {
            let file = Some(folder.join("Engine.ini"));
            for (section, keys) in [
                (
                    "/Script/Engine.Player",
                    ["ConfiguredInternetSpeed", "ConfiguredLanSpeed"],
                ),
                (
                    "/Script/OnlineSubsystemUtils.IpNetDriver",
                    ["MaxClientRate", "MaxInternetClientRate"],
                ),
            ] {
                for key in keys {
                    add(&file, section, key, LINE_UT4.to_string());
                }
            }
        }
    } else if can.line && !choice.slow_line {
        let engines: Vec<Option<PathBuf>> = match wish.game {
            "ut3" => files
                .folders
                .iter()
                .map(|folder| Some(folder.join("UTEngine.ini")))
                .collect(),
            _ => vec![game.clone()],
        };
        for file in engines {
            // The games take the smallest of these numbers.
            for key in ["MaxClientRate", "MaxInternetClientRate"] {
                // Not less than is there, and what is ours stays wanted.
                let rate = number(now(&file, NET, key));
                if rate.is_some_and(|rate| rate <= f64::from(LINE)) {
                    add(&file, NET, key, LINE.to_string());
                }
            }
            // Later games keep this with the program, not with the player.
            let asks = match wish.game {
                "ut3" | "ut2003" => &file,
                _ => user,
            };
            add(
                asks,
                "Engine.Player",
                "ConfiguredInternetSpeed",
                LINE.to_string(),
            );
            // Else they ask for less as soon as they think the line bad.
            match wish.game {
                "ut3" => {
                    let settings = file.as_ref().map(|file| file.with_file_name("UTGame.ini"));
                    add(&settings, controller, "bDynamicNetSpeed", "false".into());
                }
                "ut2003" | "ut2004" => {
                    add(user, controller, "bDynamicNetSpeed", "False".into());
                }
                _ => {}
            }
        }
    }
    sets
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = "[WinDrv.WindowsClient]\nFrameRateLimit=200\n[SDLDrv.SDLClient]\nFrameRateLimit=0\n[IpDrv.TcpNetDriver]\nMaxClientRate=20000\n";
    const USER: &str = "[Engine.Player]\nConfiguredInternetSpeed=20000\n[Engine.PlayerPawn]\nDesiredFOV=90.000000\nMine=1\n";

    fn place(dir: &Path) -> Place {
        let system = dir.join("System");
        fs::create_dir_all(&system).unwrap();
        fs::write(system.join("UnrealTournament.ini"), GAME).unwrap();
        fs::write(system.join("User.ini"), USER).unwrap();
        Place {
            install_dir: dir.into(),
            data_dir: dir.into(),
            executable: system.join("UnrealTournament.exe"),
            settings: Some(system.join("UnrealTournament.ini")),
        }
    }

    const WISH: Wish = Wish {
        game: "ut99",
        os: Os::Windows,
        remastered: false,
        size: Some((1920, 1080)),
        hertz: Some(144),
        sharp: false,
    };

    #[test]
    fn choices_go_into_the_files_and_out_again() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let read = |name: &str| fs::read_to_string(dir.path().join("System").join(name)).unwrap();
        let slow = Choice {
            slow_line: true,
            ..Choice::default()
        };
        let mut fine = Fine::default();
        fine.games.insert("ut99".into(), slow);
        let nothing = fine.clone();
        assert!(!prepare(dir.path(), &place, &nothing, &WISH).unwrap());
        fine.mouse.straight = true;
        fine.games.insert(
            "ut99".into(),
            Choice {
                view: Some(106),
                pace: Some(Pace::Screen),
                slow_line: false,
                record: true,
            },
        );
        for _ in 0..2 {
            prepare(dir.path(), &place, &fine, &WISH).unwrap();
            let (game, user) = (read("UnrealTournament.ini"), read("User.ini"));
            assert_eq!(
                value_of(&game, CLIENTS[0], "FrameRateLimit"),
                Some("144"),
                "{game}"
            );
            assert_eq!(value_of(&game, NET, "MaxClientRate"), Some("25000"));
            let pawn = "Engine.PlayerPawn";
            assert_eq!(value_of(&user, pawn, "DesiredFOV"), Some("106.000000"));
            assert_eq!(value_of(&user, pawn, "bNoMouseSmoothing"), Some("True"));
            assert_eq!(value_of(&user, pawn, "Mine"), Some("1"));
            let recorder = read(RECORDER);
            assert_eq!(
                value_of(&recorder, "udemo.DemoSettings", "LevelRecord"),
                Some("1"),
                "{recorder}"
            );
        }
        // Taken back, the files are as they were.
        prepare(dir.path(), &place, &nothing, &WISH).unwrap();
        assert_eq!(read("UnrealTournament.ini"), GAME);
        assert_eq!(read("User.ini"), USER);
        // Without any choice the line is the one of today.
        prepare(dir.path(), &place, &Fine::default(), &WISH).unwrap();
        let (game, user) = (read("UnrealTournament.ini"), read("User.ini"));
        assert_eq!(value_of(&game, NET, "MaxClientRate"), Some("25000"));
        let asked = value_of(&user, "Engine.Player", "ConfiguredInternetSpeed");
        assert_eq!(asked, Some("25000"));
    }

    #[test]
    fn unreal_tournament_2003_no_longer_counts_on_a_modem() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let own = dir.path().join("System/UnrealTournament.ini");
        let modem = "[Engine.Player]\nConfiguredInternetSpeed=2600\n[IpDrv.TcpNetDriver]\nMaxInternetClientRate=7000.0\nMaxClientRate=20000\n";
        fs::write(&own, modem).unwrap();
        let wish = Wish {
            game: "ut2003",
            ..WISH
        };
        prepare(dir.path(), &place, &Fine::default(), &wish).unwrap();
        let text = fs::read_to_string(&own).unwrap();
        for (section, key) in [
            ("Engine.Player", "ConfiguredInternetSpeed"),
            (NET, "MaxInternetClientRate"),
            (NET, "MaxClientRate"),
        ] {
            assert_eq!(value_of(&text, section, key), Some("25000"), "{key}");
        }
    }

    /// The place of such a game is found by its Wine here.
    #[cfg(target_os = "macos")]
    #[test]
    fn mouse_and_view_go_into_the_profiles_of_the_later_games() {
        use crate::profile::tests::sample;
        for (game, program, kept, names) in [
            (
                "ut3",
                "Games/UT3/Binaries/UT3.exe",
                "My Games/Unreal Tournament 3/UTGame/SaveData/Somebody.ue3profile",
                ["384", "423", "420"],
            ),
            (
                "ut4",
                "Games/UT4/Engine/Binaries/Win64/UE4-Win64-Shipping.exe",
                "UnrealTournament/Saved/user_profile_2.local",
                ["PlayerFOV", "MouseSensitivity", "MouseAcceleration"],
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let drive = dir.path().join("windows/game/drive_c");
            let executable = drive.join(program);
            let file = drive.join("users/somebody/Documents").join(kept);
            let folder = match game {
                "ut3" => file.parent().unwrap().with_file_name("Config"),
                _ => file.with_file_name("Config").join("WindowsNoEditor"),
            };
            fs::create_dir_all(&folder).unwrap();
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let [view, turn, smooth] = names;
            let before = sample(game == "ut3", &[(view, 100.0), (smooth, 1.0), (turn, 25.0)]);
            fs::write(&file, &before).unwrap();
            // Of the third game, the one that it does not read itself.
            let nobodys = file.with_file_name("Player.ue3profile");
            fs::write(&nobodys, &before).unwrap();
            let place = Place {
                install_dir: executable.parent().unwrap().into(),
                data_dir: dir.path().into(),
                executable,
                settings: None,
            };
            let mut fine = Fine::default();
            fine.mouse.turn = Some(30.0);
            let choice = Choice {
                view: Some(95),
                ..Choice::default()
            };
            fine.games.insert(game.into(), choice);
            for sharp in [true, false, true] {
                let wish = Wish {
                    game,
                    sharp,
                    ..WISH
                };
                prepare(dir.path(), &place, &fine, &wish).unwrap();
                assert_eq!(fs::read(&nobodys).unwrap(), before);
                let text = profile::read(&file).unwrap();
                let value = |key| -> f64 {
                    let value = value_of(&text, profile::SECTION, key).unwrap();
                    value.parse().unwrap()
                };
                assert_eq!((value(view), value(smooth)), (95.0, 0.0), "{text}");
                // Thirty centimetres, and two counts of one on a sharp screen.
                let counts = 30.0 / 2.54 * 800.0 * if sharp { 2.0 } else { 1.0 };
                let one = match game {
                    // In hundredths, of which 65536 steps make a turn.
                    "ut3" => value(turn) / 100.0 * 360.0 / 65536.0,
                    _ => value(turn) * 2.0,
                };
                let around = counts * one * 95.0 * 0.01111;
                assert!((around - 360.0).abs() < 0.5, "{around}: {text}");
            }
            // Taken back, not one byte of the game's own is different.
            let wish = Wish { game, ..WISH };
            prepare(dir.path(), &place, &Fine::default(), &wish).unwrap();
            assert_eq!(fs::read(&file).unwrap(), before, "{game}");
        }
    }

    #[test]
    fn what_somebody_else_sends_is_held_to_what_makes_sense() {
        let text = r#"{"mouse":{"turn":9999,"dpi":1,"straight":true},
            "games":{"ut2003":{"view":170,"pace":"free"},"ut4":{"view":300},"x":{"line":true}}}"#;
        let fine = serde_json::from_str::<Fine>(text).unwrap().checked();
        assert_eq!((fine.mouse.turn, fine.mouse.dpi), (Some(200.0), 100));
        let only = |view| Choice {
            view: Some(view),
            ..Choice::default()
        };
        let kept = [
            ("ut2003".to_owned(), only(100)),
            ("ut4".to_owned(), only(120)),
        ];
        assert_eq!(fine.games, kept.into());
    }

    #[test]
    fn a_full_turn_takes_the_same_way_in_every_game() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let user = dir.path().join("System/User.ini");
        let axis = "[Engine.Input]\nMouseX=Count bXAxis | Axis aMouseX  Speed=6.0\n";
        fs::write(&user, axis.to_owned() + USER).unwrap();
        let mut fine = Fine::default();
        // What was measured: 2370.4 counts at a sensitivity of 3.
        fine.mouse.turn = Some(2370.4 / 800.0 * 2.54);
        prepare(dir.path(), &place, &fine, &WISH).unwrap();
        let text = fs::read_to_string(&user).unwrap();
        let set = value_of(&text, "Engine.PlayerPawn", "MouseSensitivity").unwrap();
        assert!((set.parse::<f64>().unwrap() - 3.0).abs() < 0.001, "{set}");
    }

    #[test]
    fn the_angle_on_a_wide_screen_is_the_one_of_old_screens() {
        let wide = Some((1920, 1080));
        assert!((narrow(106.2602, wide) - 90.0).abs() < 0.001);
        assert!((narrow(90.0, Some((1024, 768))) - 90.0).abs() < 0.001);
    }
}
