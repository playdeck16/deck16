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
use crate::style::{self, marked, with_added, Effects};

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

/// How much a game draws, for the two that have no other place for it: as
/// the levels of the older ones, see [`crate::style`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    Balanced,
    Maximum,
    Competitive,
}

/// The choices for one game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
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
    /// How quick the mouse is, in the number the game itself shows. A chosen
    /// way for a full turn goes before it.
    pub sensitivity: Option<f64>,
    /// The mouse pushed away looks down.
    pub invert: Option<bool>,
    /// How loud, in percent of the loudest the game knows.
    pub music: Option<u8>,
    pub effects: Option<u8>,
    pub voice: Option<u8>,
    /// Pictures only whole, at the beat of the screen.
    pub sync: Option<bool>,
    /// The pictures a second in a corner of the game. `None`: as
    /// [`SHOWN_AT_FIRST`] says.
    pub fps: Option<bool>,
    /// The same before there was more than yes to say.
    #[serde(skip_serializing)]
    pub show_fps: bool,
    /// The size of the picture on the full screen, in pixels. `None`: that of
    /// the screen.
    pub size: Option<(u32, u32)>,
    /// `None`: as it is set in the game itself.
    pub level: Option<Level>,
    /// What [`Level::Competitive`] was called before there were others.
    #[serde(skip_serializing)]
    pub clear: bool,
    /// Maps are there sooner. Some kinds of match need it off.
    pub quick_maps: bool,
}

/// Whether the games show their pictures a second until somebody says
/// otherwise.
pub const SHOWN_AT_FIRST: bool = false;

impl Choice {
    fn fps(&self) -> Option<bool> {
        self.fps.or_else(|| self.show_fps.then_some(true))
    }

    fn level(&self) -> Option<Level> {
        self.level
            .or_else(|| self.clear.then_some(Level::Competitive))
    }
}

/// The longest name all these games take.
const NAME: usize = 15;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fine {
    pub mouse: Mouse,
    /// What the player is called, in every game that has no account.
    pub player: Option<String>,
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
    /// The slowest and the quickest mouse on the scale that is shown.
    pub sensitivity: Option<(f64, f64)>,
    pub invert: bool,
    pub music: bool,
    pub effects: bool,
    pub voice: bool,
    pub sync: bool,
    pub show_fps: bool,
    /// They are shown without a choice.
    pub fps_at_first: bool,
    pub size: bool,
    pub level: bool,
    pub quick_maps: bool,
    pub name: bool,
    /// The pictures a second Deck16 holds the game to by itself, on a screen
    /// that shows this many or a multiple.
    pub steady: Option<u32>,
}

/// What a game is set to at the moment, where it says so.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Now {
    pub sensitivity: Option<f64>,
    pub music: Option<u8>,
    pub effects: Option<u8>,
    pub voice: Option<u8>,
    pub invert: Option<bool>,
    pub sync: Option<bool>,
    pub name: Option<String>,
}

/// The games there is something to choose for.
pub const GAMES: [&str; 7] = [
    "unreal", "ut99", "ut2003", "unreal2", "ut2004", "ut3", "ut4",
];

/// The games of consoles that can show their pictures a second. The two
/// Championships only do as programs of their own, not in an emulator, and
/// the one of the Xbox 360 only on a Mac, which counts by itself.
pub const CONSOLES: [&str; 6] = ["ps2", "dc", "ut3ps3", "uc", "uc2", "ut3x360"];

/// Whether a game shows its pictures a second.
pub fn shows_fps(data_dir: &Path, game: &str) -> bool {
    let fine = Fine::load(data_dir);
    let chosen = fine.games.get(game).and_then(Choice::fps);
    can(game).show_fps && chosen.unwrap_or(SHOWN_AT_FIRST)
}

pub fn can(game: &str) -> Can {
    let old = matches!(game, "ut99" | "unreal" | "ut2003" | "ut2004" | "unreal2");
    let Can {
        view,
        pace,
        line,
        straight,
        turn,
        record,
        ..
    } = exact(game);
    Can {
        view,
        pace,
        line,
        straight,
        turn,
        record,
        sensitivity: match game {
            "ut3" => Some((1.0, 60.0)),
            "ut4" => Some((0.01, 0.5)),
            _ => old.then_some((0.25, 12.0)),
        },
        invert: old,
        music: old || game == "ut4",
        effects: old || game == "ut4",
        voice: matches!(game, "ut99" | "ut2003" | "ut2004" | "ut4"),
        sync: old || matches!(game, "ut3" | "ut4"),
        // The Mac shows them by itself over everything drawn with Metal.
        // On Windows the game does it when it is told to at its start.
        fps_at_first: SHOWN_AT_FIRST,
        show_fps: cfg!(any(windows, target_os = "linux"))
            && game != "ut3x360"
            && (GAMES.contains(&game) || CONSOLES.contains(&game))
            || cfg!(target_os = "macos")
                && (matches!(game, "ut4" | "ut99" | "unreal" | "ut2004")
                    || CONSOLES.contains(&game)
                    || (matches!(game, "ut3" | "ut2003" | "unreal2")
                        && crate::wine::is_quick_mac())),
        size: sized(game),
        // The others have theirs with the two styles.
        level: matches!(game, "ut3" | "ut4"),
        quick_maps: game == "ut4",
        name: old,
        steady: steady(game),
    }
}

/// How many pictures a second a game without a limit of its own keeps to on
/// the Macs it was measured on, also in the middle of a fight. Many more now
/// and then, and fewer a moment later, is what feels rough.
///
/// On a screen with 120 beats, Unreal II kept to 120.
///
/// The Unreal Tournament of 2014 was held to 60 on such a screen, and showed
/// 56 in a fight: its own limit and its own evening out of the pace stood in
/// each other's way. At the screen's 120, and without holding itself back,
/// it showed 107, 89 and 85 on three maps with eight bots, the last of them
/// its heaviest, with 75, 71 and 49 in the weakest second.
///
/// Unreal Tournament 2003 was held to 60 on such a screen, and in a fight
/// with eight bots showed 58.6 to 58.9, with 55 to 57 in its weakest second:
/// every picture it missed stood three beats instead of two. Held to the
/// screen's 120 it showed 111.2 to 116.2 on the same three maps and with a
/// mod, in eight fights, with 88 to 111 in its weakest second, and a
/// picture it misses stands two beats, as long as every picture did before.
/// Turning alone, 99 of 100 pictures stood one beat, and it can draw 147
/// to 185.
fn steady(game: &str) -> Option<u32> {
    let most = match game {
        "unreal2" | "ut2003" | "ut4" => 120,
        _ => return None,
    };
    crate::wine::is_quick_mac().then_some(most)
}

/// Whether the size of the picture can be chosen. On a Mac, Unreal Tournament
/// takes only that of the desktop without turning the other screens black,
/// and the full screen of the games with Wine is a window that a smaller
/// picture would not fill. Unreal II has the one size its texts can be read
/// in everywhere, see [`crate::screen::takes_full_screen`].
fn sized(game: &str) -> bool {
    if game == "unreal2" {
        return false;
    }
    !cfg!(target_os = "macos") || !matches!(game, "ut99" | "ut2003" | "unreal2")
}

/// The smallest picture the menus of these games still fit into.
const LEAST: (u32, u32) = (640, 480);

/// The size a game draws in: the chosen one, as far as the screen has room
/// for it. `screen` is what it would be without a choice.
pub fn size_of(fine: &Fine, game: &str, screen: Option<(u32, u32)>) -> Option<(u32, u32)> {
    let chosen = fine.games.get(game)?.size.filter(|_| can(game).size)?;
    let screen = screen?;
    let size = (chosen.0.min(screen.0), chosen.1.min(screen.1));
    (size != screen).then_some(size)
}

/// How much of the height of the screen that is, in percent, for the games
/// that draw the world smaller and the texts above it as sharp as ever.
fn part(size: (u32, u32), screen: (u32, u32)) -> f64 {
    let part = f64::from(size.1) / f64::from(screen.1) * 100.0;
    part.round().clamp(25.0, 100.0)
}

/// Above this many pictures a second Unreal Tournament moves differently, and
/// nobody sees more of them.
const ENOUGH: u32 = 240;

/// How many pictures a second a game may show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    /// Deck16 says nothing about it.
    Own,
    Free,
    At(u32),
}

/// What holds for a game now: what the user chose, or by itself as many
/// pictures as the screen shows, as far as the game can keep that up. More
/// of them than that nobody sees, and they come at uneven times.
fn hold(game: &str, choice: Option<Pace>, hertz: Option<u32>, held: bool) -> Hold {
    match (choice, steady(game)) {
        (Some(Pace::Free), _) => Hold::Free,
        (Some(Pace::Screen), _) => hertz.map_or(Hold::Own, Hold::At),
        (None, Some(steady)) => Hold::At(even(steady, hertz)),
        (None, None) if held && hertz.is_some() => Hold::At(even(ENOUGH, hertz)),
        (None, None) => Hold::Own,
    }
}

/// The number to hold a game to so that it shows `most` pictures. Where it
/// waits for the beat of the screen anyway, that alone keeps it even; a limit
/// of the same size would take one picture now and then. It only stands
/// above, for when the beat is not kept.
fn limit_for(most: u32, hertz: Option<u32>, sync: Option<bool>) -> u32 {
    match hertz == Some(most) && sync != Some(false) {
        true => most + most / 10,
        false => most,
    }
}

/// Whether what draws the game holds its pictures back, and not the game:
/// for those that know no limit, or only a bad one. Held to 60 by itself, the
/// Unreal Tournament of 2014 showed every twentieth picture half as long
/// again; held by what draws it, all of them equally long.
fn from_outside(game: &str) -> bool {
    matches!(game, "ut2003" | "unreal2" | "ut3" | "ut4") && crate::wine::is_quick_mac()
}

/// The most pictures a second the part that draws a game is to show: for the
/// games that know no limit themselves. `held` as in [`Wish`].
pub fn at_most(fine: &Fine, game: &str, hertz: Option<u32>, held: bool) -> Option<u32> {
    let choice = fine.games.get(game).and_then(|choice| choice.pace);
    match hold(game, choice, hertz, held) {
        Hold::At(most) if from_outside(game) => Some(most),
        _ => None,
    }
}

/// Whether a game is to be shown a picture for every beat of the screen by
/// what draws it, when it may show `most`. `alone`: the game has a full
/// screen of its own. There a limit of 120 held Unreal II to 113 pictures
/// while the view turned and to 120 only while it stood; in a window the
/// limit keeps all 120, and so it stays there.
pub fn each_beat(
    fine: &Fine,
    game: &str,
    hertz: Option<u32>,
    most: Option<u32>,
    alone: bool,
) -> bool {
    let sync = fine.games.get(game).and_then(|choice| choice.sync);
    let by_beat = game == "ut3" || (game == "unreal2" && alone);
    by_beat && sync != Some(false) && most.is_some() && most == hertz
}

/// No more than about `steady`, and so that every picture stays equally long
/// on a screen with this many. A quarter more is better than half as many.
fn even(steady: u32, hertz: Option<u32>) -> u32 {
    match hertz {
        Some(hertz) if hertz >= 24 => hertz / hertz.div_ceil(steady * 5 / 4),
        _ => steady,
    }
}

fn exact(game: &str) -> Can {
    match game {
        "ut99" => Can {
            view: Some((80, 130)),
            pace: true,
            line: true,
            straight: true,
            turn: turn_of(game, 90.0).is_some(),
            record: true,
            ..Can::default()
        },
        "unreal" => Can {
            view: Some((80, 130)),
            pace: true,
            line: true,
            straight: true,
            turn: turn_of(game, 90.0).is_some(),
            record: true,
            ..Can::default()
        },
        "ut2004" => Can {
            view: Some((80, 130)),
            pace: true,
            line: true,
            straight: true,
            turn: turn_of(game, 90.0).is_some(),
            record: true,
            ..Can::default()
        },
        "ut2003" => Can {
            view: Some((80, 100)),
            pace: steady(game).is_some(),
            line: true,
            straight: true,
            turn: turn_of(game, 90.0).is_some(),
            record: true,
            ..Can::default()
        },
        "unreal2" => Can {
            view: Some((80, 130)),
            pace: steady(game).is_some(),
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
            record: true,
            ..Can::default()
        },
        "ut4" => Can {
            view: Some((80, 120)),
            pace: true,
            line: true,
            straight: true,
            turn: true,
            // By what Deck16 lays beside it, see [`crate::demos`].
            record: crate::wine::has_nearer(),
            ..Can::default()
        },
        _ => Can::default(),
    }
}

impl Fine {
    /// What is remembered. A file that cannot be read counts as none.
    pub fn load(data_dir: &Path) -> Self {
        let mut fine: Self = fs::read(data_dir.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        // By its present name, or the interface would not know of it.
        for choice in fine.games.values_mut() {
            choice.level = choice.level();
            choice.clear = false;
            choice.fps = choice.fps();
            choice.show_fps = false;
        }
        fine
    }

    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        write_json(&data_dir.join(FILE), self)
    }

    /// Takes only what makes sense: this may come from somebody else.
    pub fn checked(mut self) -> Self {
        let turn = |turn: f64| (turn.is_finite() && turn > 0.0).then(|| turn.clamp(5.0, 200.0));
        self.mouse.turn = self.mouse.turn.and_then(turn);
        self.mouse.dpi = self.mouse.dpi.clamp(100, 32_000);
        self.player = self.player.and_then(|name| {
            // What would end the line or the address a match is started with.
            let fits = |c: &char| c.is_ascii_graphic() && !"?=\"\\/#,:|%".contains(*c);
            let name: String = name.trim().replace(' ', "_");
            let name: String = name.chars().filter(fits).take(NAME).collect();
            (!name.is_empty()).then_some(name)
        });
        self.games.retain(|game, choice| {
            let can = can(game);
            choice.view = match (choice.view, can.view) {
                (Some(view), Some((least, most))) => Some(view.clamp(least, most)),
                _ => None,
            };
            choice.pace = choice.pace.filter(|_| can.pace);
            choice.slow_line &= can.line;
            choice.record &= can.record;
            choice.sensitivity = match (choice.sensitivity, can.sensitivity) {
                (Some(quick), Some((_, most))) if quick.is_finite() && quick > 0.0 => {
                    // More than the scale shows can be typed.
                    Some(quick.clamp(0.001, most * 5.0))
                }
                _ => None,
            };
            choice.invert = choice.invert.filter(|_| can.invert);
            choice.sync = choice.sync.filter(|_| can.sync);
            choice.fps = choice.fps().filter(|_| can.show_fps);
            choice.show_fps = false;
            choice.level = choice.level().filter(|_| can.level);
            choice.clear = false;
            choice.quick_maps &= can.quick_maps;
            choice.size = choice.size.filter(|_| can.size).map(|(width, height)| {
                (width.clamp(LEAST.0, 16_384), height.clamp(LEAST.1, 16_384))
            });
            for (loud, can) in [
                (&mut choice.music, can.music),
                (&mut choice.effects, can.effects),
                (&mut choice.voice, can.voice),
            ] {
                *loud = loud.filter(|_| can).map(|loud| loud.min(100));
            }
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
    crate::patient::rename(half, file)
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
    /// The smaller picture that was chosen, see [`size_of`].
    pub chosen: Option<(u32, u32)>,
    /// The pictures a second the screen shows.
    pub hertz: Option<u32>,
    /// Whether the pictures are held to the screen without a choice for it.
    pub held: bool,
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

    /// Unreal Tournament 4 leaves out what is as it would be anyway when it
    /// writes its settings. Such a value is gone from the file and still the
    /// one Deck16 set.
    fn is_left_out(&self) -> bool {
        let usual = match self.key.as_str() {
            "sg.ResolutionQuality" | "ScreenPercentage" => "100",
            key if key.starts_with("sg.") => "1",
            _ => return false,
        };
        is_same(&self.value, usual)
    }
}

/// Writes the choices into the settings files of a game, and puts back what
/// is no longer chosen. Not to be called while the game is running. Answers
/// whether anything had to be changed.
pub fn prepare(data_dir: &Path, place: &Place, fine: &Fine, wish: &Wish) -> io::Result<bool> {
    let files = Files::of(place, wish);
    let wanted = wanted(place, fine, wish, &files);
    lay(data_dir, wish.game, &files, wanted, &[])
}

/// Gives XMP what a level of Unreal II sets that shows. It has no second pair
/// of settings, so its own values are noted and come back.
pub fn prepare_xmp(data_dir: &Path, place: &Place, effects: Effects) -> io::Result<bool> {
    let wish = Wish {
        game: "unreal2",
        os: Os::current(),
        remastered: false,
        size: None,
        chosen: None,
        hertz: None,
        held: false,
        sharp: false,
    };
    let files = Files::of(place, &wish);
    let (mut wanted, mut moved) = (Vec::new(), Vec::new());
    let noted = noted(data_dir).remove("xmp").unwrap_or_default();
    let mut values: Vec<_> = style::drawn(wish.game, wish.os, effects).collect();
    if effects == Effects::Standard && waits(&wish) && !is_on(files.game.as_ref(), DIRECT3D, &files)
    {
        values.push((false, DIRECT3D, WAITS, "False"));
    }
    for (user, section, key, value) in values {
        let Some(file) = (if user { &files.user } else { &files.game }) else {
            continue;
        };
        // What it decides at its first start it keeps in a file beside, and
        // that one counts.
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let own = file.with_file_name(format!("My{name}"));
        let is_there = files
            .read(&own)
            .is_some_and(|(text, _)| value_of(&text, section, key).is_some());
        // Its first start took over what Deck16 had set, and not what was there
        // before that.
        let old = noted
            .iter()
            .find(|old| is_there && old.file == *file && old.section == section && old.key == key);
        moved.extend(old.map(|old| Set {
            file: own.clone(),
            ..old.clone()
        }));
        wanted.push(Set {
            before: None,
            file: if is_there { own } else { file.clone() },
            section: section.to_owned(),
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }
    lay(data_dir, "xmp", &files, wanted, &moved)
}

/// "Reduce Mouse Lag": the games of 2002 to 2004 begin a picture only when
/// the last one is drawn. On the machines of then that kept the mouse close.
/// Today it costs up to half of all pictures, and with them the mouse is
/// later than without.
const WAITS: &str = "ReduceMouseLag";
const DIRECT3D: &str = "D3DDrv.D3DRenderDevice";

/// Whether that is to go in every level. On a Mac the pictures go with the
/// beat of the screen, and were found even as they are.
fn waits(wish: &Wish) -> bool {
    matches!(wish.game, "ut2003" | "unreal2") && wish.os != Os::Macos
}

/// Whether the game is set to go with the beat of the screen: then no picture
/// is lost by waiting, and without it a few would queue up.
fn is_on(file: Option<&PathBuf>, driver: &str, files: &Files) -> bool {
    file.and_then(|file| files.read(file))
        .is_some_and(|(text, _)| {
            value_of(&text, driver, "UseVSync").is_some_and(|value| is_same(value, "True"))
        })
}

/// `moved`: what is noted for another file, and holds for one of these now.
fn lay(
    data_dir: &Path,
    game: &str,
    files: &Files,
    wanted: Vec<Set>,
    moved: &[Set],
) -> io::Result<bool> {
    let note = data_dir.join(BEFORE);
    let mut all = noted(data_dir);
    let noted = all.remove(game).unwrap_or_default();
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
        let ours = match value_of(text, &old.section, &old.key) {
            Some(now) => is_same(now, &old.value),
            None => old.is_left_out(),
        };
        if ours {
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
        let mut known = noted.iter().chain(moved);
        let old = known.find(|old| old.is_for(&set));
        let there = value_of(text, &set.section, &set.key);
        let own = [WAITS, "Name"].contains(&set.key.as_str());
        if let Some(old) = old.filter(|old| own && old.value == set.value) {
            if there.is_some_and(|there| !is_same(there, &old.value)) {
                // Somebody said otherwise in this one game.
                sets.push(old.clone());
                continue;
            }
        }
        set.before = match old {
            Some(old) => old.before.clone(),
            None => there.map(str::to_owned),
        };
        *text = with_added(text, &set.section, &set.key, &set.value);
        sets.push(set);
    }
    // Noted first: if Deck16 ends in between, it still knows the way back.
    if sets != noted {
        if !sets.is_empty() {
            all.insert(game.to_owned(), sets);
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

/// The choices the games have in their own menus too.
const ALSO_IN_GAME: [fn(&mut Choice); 6] = [
    |choice| choice.sensitivity = None,
    |choice| choice.invert = None,
    |choice| choice.music = None,
    |choice| choice.effects = None,
    |choice| choice.voice = None,
    |choice| choice.sync = None,
];

/// Lets go of what was changed in the game itself since Deck16 set it: the
/// last word counts, wherever it was said. `None`: nothing was.
pub fn after_game(data_dir: &Path, place: &Place, fine: &Fine, wish: &Wish) -> Option<Fine> {
    let noted = noted(data_dir).remove(wish.game)?;
    let files = Files::of(place, wish);
    let mut kept = fine.clone();
    for forget in ALSO_IN_GAME {
        let mut less = kept.clone();
        forget(less.games.get_mut(wish.game)?);
        if less == kept {
            continue;
        }
        let without = wanted(place, &less, wish, &files);
        let changed = wanted(place, &kept, wish, &files).into_iter().any(|set| {
            let Some(ours) = noted.iter().find(|old| old.is_for(&set)) else {
                return false;
            };
            let now = files
                .read(&set.file)
                .and_then(|(text, _)| value_of(&text, &set.section, &set.key).map(str::to_owned));
            !without.contains(&set)
                && ours.value == set.value
                && now.is_some_and(|now| !is_same(&now, &set.value))
        });
        if changed {
            kept = less;
        }
    }
    (kept != *fine).then(|| kept.checked())
}

/// The games write numbers their own way, and not always to the last digit.
fn is_same(one: &str, other: &str) -> bool {
    match (one.trim().parse::<f64>(), other.trim().parse::<f64>()) {
        (Ok(one), Ok(other)) => (one - other).abs() <= 0.002 * one.abs().max(other.abs()),
        _ => one.trim().eq_ignore_ascii_case(other.trim()),
    }
}

/// What stood in the files before, for every game.
fn noted(data_dir: &Path) -> BTreeMap<String, Vec<Set>> {
    fs::read(data_dir.join(BEFORE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// The text without one line of one section.
pub(crate) fn without(text: &str, section: &str, key: &str) -> String {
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
        // UT2003: 903 at 85 degrees.
        "ut2004" | "ut2003" => 0.2,
        // 592.6 counts at a sensitivity of 12 and a speed of 6.
        "unreal2" => 0.048,
        // 2621.4 counts at a sensitivity of 25.
        "ut3" => 1.0 / 32.0,
        // It counts in degrees, two of them for each count: 1620 counts at a
        // sensitivity of 0.1 and 100 degrees, 1350 at 0.15 and 80 degrees.
        "ut4" => return Some(2.0 * view * 0.01111),
        _ => return None,
    };
    Some(32.0 * count * view * 0.01111 * 360.0 / 65536.0)
}

/// How many counts of the mouse turn a game by one degree to the side and
/// down, with what its file for the user says. Less than none where the game
/// turns the mouse over.
pub(crate) fn counts_in_a_degree(game: &str, user: &str) -> Option<(f64, f64)> {
    let section = mouse_section(game);
    let number = |key: &str, usual: f64| {
        let said = value_of(user, section, key).and_then(|value| value.parse::<f64>().ok());
        said.filter(|value| *value > 0.0).unwrap_or(usual)
    };
    let view = number("DesiredFOV", 90.0);
    let one = turn_of(game, view)? * number("MouseSensitivity", 3.0);
    let axis = |key: &str| {
        let said = value_of(user, "Engine.Input", key)?;
        let speed = said.split_once("Speed=")?.1.split_whitespace().next()?;
        speed.parse::<f64>().ok().filter(|speed| *speed != 0.0)
    };
    let over = value_of(user, section, "bInvertMouse")
        .is_some_and(|value| value.eq_ignore_ascii_case("True"));
    let down = 1.0 / (one * axis("MouseY").unwrap_or(6.0));
    Some((
        1.0 / (one * axis("MouseX").unwrap_or(6.0)),
        if over { -down } else { down },
    ))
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
        } else if let Some(quick) = choice.sensitivity {
            set(
                sensitivity,
                match third {
                    true => (quick * 100.0).round().max(1.0).to_string(),
                    false => (quick as f32).to_string(),
                },
            );
        }
    }
}

/// Where a game keeps how loud something is, and the number it has there for
/// the loudest.
struct Loud {
    file: Option<PathBuf>,
    section: String,
    key: &'static str,
    most: f64,
}

const UT4_OWN: &str = "/Script/UnrealTournament.UTGameUserSettings";

/// For music, effects and voices, in this order.
fn volumes(game: &str, files: &Files) -> [Vec<Loud>; 3] {
    let mut all = [Vec::new(), Vec::new(), Vec::new()];
    let can = can(game);
    if game == "ut4" {
        let keys = [
            "SoundClassVolumes[1]",
            "SoundClassVolumes[2]",
            "SoundClassVolumes[3]",
        ];
        for folder in &files.folders {
            for (list, key) in all.iter_mut().zip(keys) {
                list.push(Loud {
                    file: Some(folder.join("GameUserSettings.ini")),
                    section: UT4_OWN.into(),
                    key,
                    most: 1.0,
                });
            }
        }
        return all;
    }
    if !can.music {
        return all;
    }
    let said = files.game.as_deref().and_then(|file| files.read(file));
    let said = said.map(|(text, _)| text).unwrap_or_default();
    let section = value_of(&said, "Engine.Engine", "AudioDevice")
        .unwrap_or("ALAudio.ALAudioSubsystem")
        .to_owned();
    let first = matches!(game, "ut99" | "unreal");
    let most = if first { 255.0 } else { 1.0 };
    let mut own = |at: usize, key| {
        all[at].push(Loud {
            file: files.game.clone(),
            section: section.clone(),
            key,
            most,
        });
    };
    own(0, "MusicVolume");
    own(1, "SoundVolume");
    if first && value_of(&said, &section, "SpeechVolume").is_some() && can.voice {
        own(2, "SpeechVolume");
    }
    if can.voice {
        // The one who calls out what happens in the match.
        all[2].push(Loud {
            file: files.user.clone(),
            section: match first {
                true => "Botpack.TournamentPlayer",
                false => "Engine.PlayerController",
            }
            .into(),
            key: "AnnouncerVolume",
            most: 4.0,
        });
    }
    all
}

/// The section in which the first and second engine keep what is said of
/// the mouse.
fn mouse_section(game: &str) -> &'static str {
    match game {
        "ut99" | "unreal" => "Engine.PlayerPawn",
        _ => "Engine.PlayerInput",
    }
}

/// Whether a game is told by Deck16 to wait for the beat of the screen where
/// nobody says otherwise. These two have no limit of their own at all: a
/// strong card would draw many hundreds, and nobody has tried how they play
/// then. A weak one would only fall to half the beat.
fn is_endless(game: &str) -> bool {
    cfg!(any(windows, target_os = "linux"))
        && matches!(game, "ut2003" | "unreal2")
        && (is_covered(game) || !crate::card::is_modest())
}

/// Whether the beat of the screen is kept by our own library beside the
/// game (packaging/wine/cover.c). It holds back the pictures that would come
/// too early, and costs none on a card that does not get that far. The game
/// itself has nothing to wait for then.
fn is_covered(game: &str) -> bool {
    cfg!(windows) && matches!(game, "unreal2" | "ut2003")
}

/// Where a game says whether it waits for the beat of the screen, and how
/// it calls that.
fn whole_pictures(game: &str, files: &Files) -> Vec<(Option<PathBuf>, String, &'static str)> {
    let each = |name: &str, section: &str, key| {
        let all = files.folders.iter();
        all.map(|folder| (Some(folder.join(name)), section.to_owned(), key))
            .collect()
    };
    let key = match game {
        "ut3" => return each("UTEngine.ini", "SystemSettings", "UseVsync"),
        "ut4" => return each("GameUserSettings.ini", UT4_OWN, "bUseVSync"),
        "ut99" | "unreal" => "GameRenderDevice",
        _ => "RenderDevice",
    };
    let said = files.game.as_deref().and_then(|file| files.read(file));
    let driver = said
        .as_ref()
        .and_then(|(text, _)| value_of(text, "Engine.Engine", key));
    let driver = driver.map(|driver| (files.game.clone(), driver.to_owned(), "UseVSync"));
    driver.into_iter().collect()
}

/// What a game is set to without the choices made here, for the scales to
/// begin there.
pub fn now(data_dir: &Path, place: &Place, wish: &Wish) -> Now {
    let files = Files::of(place, wish);
    let game = wish.game;
    let noted = noted(data_dir);
    let of = |file: &Path, section: &str, key: &str| {
        let (text, _) = files.read(file)?;
        let there = value_of(&text, section, key)?.to_owned();
        let ours = noted.get(game)?.iter().find(|set| {
            set.file == file
                && set.section.eq_ignore_ascii_case(section)
                && set.key.eq_ignore_ascii_case(key)
        });
        match ours.filter(|set| is_same(&set.value, &there)) {
            Some(set) => set.before.clone(),
            None => Some(there),
        }
    };
    let number = |text: Option<String>| text?.parse::<f64>().ok();
    let yes = |text: Option<String>| {
        text.map(|text| matches!(&*text.to_ascii_lowercase(), "true" | "on" | "1"))
    };
    let user = files.user.as_deref();
    let in_user = |section: &str, key: &str| user.and_then(|user| of(user, section, key));
    let in_profile = |key: &str| {
        let mut all = files.profiles.iter();
        all.find_map(|file| number(of(file, profile::SECTION, key)))
    };
    let sensitivity = match game {
        "ut3" => in_profile("423").map(|hundredths| hundredths / 100.0),
        "ut4" => in_profile("MouseSensitivity"),
        _ => number(in_user(mouse_section(game), "MouseSensitivity")),
    };
    let percent = |loud: &Loud| {
        let now = number(of(loud.file.as_deref()?, &loud.section, loud.key))?;
        Some((now / loud.most * 100.0).round().clamp(0.0, 100.0) as u8)
    };
    let [music, effects, voice] = volumes(game, &files).map(|all| all.iter().find_map(percent));
    let sync = whole_pictures(game, &files);
    let can = can(game);
    Now {
        sensitivity: sensitivity.map(|quick| (quick * 1000.0).round() / 1000.0),
        music,
        effects,
        voice,
        invert: yes(in_user(mouse_section(game), "bInvertMouse")).filter(|_| can.invert),
        sync: sync
            .iter()
            .find_map(|(file, section, key)| yes(of(file.as_deref()?, section, key)))
            .map(|sync| sync || steady(game).is_some())
            .or(is_endless(game).then_some(false))
            .map(|sync| sync || is_endless(game)),
        name: in_user("DefaultPlayer", "Name").filter(|name| can.name && !name.is_empty()),
    }
}

const CLIENTS: [&str; 2] = ["SDLDrv.SDLClient", "WinDrv.WindowsClient"];
/// The pace Unreal Tournament 2004 is given for its recordings. It shows a
/// recording moment by moment, so the moments written are the pictures
/// somebody sees who watches it. The numbers fit a game that writes a moment
/// once that part of a second has passed since the last one. Its own thirty
/// gave 29 pictures a second. Sixty lies on the edge for a game that draws
/// 60 or 120 pictures a second, where now the second picture is far enough
/// and now only the third: 46 to 54, uneven. Ninety stands clear of both,
/// and by that rule of 75 and 144 too. It gave an even 66, recorded at 120
/// and at 60: sixty moments a second, which the game plays a tenth faster
/// than they were recorded.
///
/// XMP comes with the same thirty and showed what it recorded so at 25 to
/// 28 pictures a second. It is given the same pace, see
/// [`crate::classic::prepare`]: a recording made so was shown, how evenly
/// was not measured.
pub(crate) const RECORDING_PACE: &str = "90";

/// The settings of the recorder that comes with Unreal Tournament.
const RECORDER: &str = "udemo.ini";
const NET: &str = "IpDrv.TcpNetDriver";
/// What a client asks servers for, in bytes a second. Those for matches
/// want 15000 to 25000, and none sends more than it wants to.
const LINE: u32 = 25_000;
/// The game of 2014 tells more about every player.
const LINE_UT4: u32 = 100_000;

/// What those who play matches switch off: what glares, blurs and hides
/// others, and the stutter when the game tidies up its memory. A choice from
/// the settings of the UT4 Community Launcher by jmortley
/// (<https://github.com/jmortley/netcodeplus-launcher>, Apache-2.0), without
/// those that take the fog or the surfaces from the maps.
const CLEAR_UT4: [(&str, &str, &str); 17] = [
    (
        "/Script/UnrealTournament.UTGameEngine",
        "bSmoothFrameRate",
        "False",
    ),
    ("SystemSettings", "r.MotionBlurQuality", "0"),
    ("SystemSettings", "r.DepthOfFieldQuality", "0"),
    ("SystemSettings", "r.BloomQuality", "0"),
    ("SystemSettings", "r.LensFlareQuality", "0"),
    ("SystemSettings", "r.LightShaftQuality", "0"),
    ("SystemSettings", "r.SceneColorFringeQuality", "0"),
    ("SystemSettings", "r.Tonemapper.GrainQuantization", "0"),
    ("SystemSettings", "r.EyeAdaptationQuality", "0"),
    ("SystemSettings", "r.RefractionQuality", "0"),
    ("SystemSettings", "r.AmbientOcclusionLevels", "0"),
    ("SystemSettings", "r.SSR.Quality", "0"),
    ("SystemSettings", "r.ShadowQuality", "0"),
    ("SystemSettings", "r.DetailMode", "1"),
    (GARBAGE, "gc.TimeBetweenPurgingPendingKillObjects", "0"),
    (GARBAGE, "gc.ActorClusteringEnabled", "True"),
    (GARBAGE, "gc.BlueprintClusteringEnabled", "True"),
];
/// The parts of the picture the game itself sorts into steps from 0 to 3.
const PARTS_UT4: [&str; 7] = [
    "sg.ViewDistanceQuality",
    "sg.AntiAliasingQuality",
    "sg.ShadowQuality",
    "sg.PostProcessQuality",
    "sg.TextureQuality",
    "sg.EffectsQuality",
    "sg.FoliageQuality",
];

/// How the Unreal Tournament of 2014 draws at a level. How many of the
/// pixels it draws is left as the game measured it for this machine, but for
/// the most there is.
fn drawing_ut4(level: Level) -> Vec<(&'static str, &'static str, &'static str)> {
    const SETTINGS: &str = "/Script/UnrealTournament.UTGameUserSettings";
    let step = match level {
        // Measured on such a Mac: it draws the second best all the time.
        Level::Balanced if crate::wine::is_quick_mac() => "2",
        Level::Balanced => "1",
        Level::Maximum => "3",
        Level::Competitive => "0",
    };
    let mut all: Vec<_> = PARTS_UT4
        .iter()
        .map(|part| match (level, *part) {
            // Coarse surfaces make it no quicker, and others at a distance
            // are to be seen in a match.
            (Level::Balanced, "sg.TextureQuality") => (SCALES, *part, "2"),
            (Level::Competitive, "sg.TextureQuality" | "sg.ViewDistanceQuality") => {
                (SCALES, *part, "1")
            }
            _ => (SCALES, *part, step),
        })
        .collect();
    if level == Level::Maximum {
        all.push((SCALES, "sg.ResolutionQuality", "100.000000"));
        all.push((SETTINGS, "ScreenPercentage", "100"));
        all.push((SETTINGS, "AAMode", "2"));
    }
    all
}
const SCALES: &str = "ScalabilityGroups";

/// How Unreal Tournament 3 draws at a level: by the five steps it has for
/// this itself, which stand in a file beside its settings.
fn drawing_ut3(level: Level, steps: &str) -> Vec<(String, String)> {
    let of = |step: &str| crate::online::ut3_level(steps, step);
    match level {
        Level::Balanced => of("4"),
        Level::Maximum => of("5"),
        // Little that glares or hides others, on surfaces that are not
        // coarse: those make it no quicker.
        Level::Competitive => {
            let sharp = of("4");
            let is_surface = |key: &str| key.starts_with("TEXTUREGROUP_");
            let mut all = of("2");
            all.retain(|(key, _)| !is_surface(key));
            for (key, value) in &mut all {
                if matches!(key.as_str(), "Bloom" | "DepthOfField" | "Distortion") {
                    *value = "False".into();
                }
            }
            all.extend(sharp.into_iter().filter(|(key, _)| is_surface(key)));
            all
        }
    }
}

const GARBAGE: &str = "/Script/Engine.GarbageCollectionSettings";

fn wanted(place: &Place, fine: &Fine, wish: &Wish, files: &Files) -> Vec<Set> {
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

    // ------------------------------------------------- the size of the picture
    if let (Some(size), Some(screen)) = (wish.chosen, wish.size) {
        match wish.game {
            "ut3" => {
                for folder in &files.folders {
                    let file = Some(folder.join("UTEngine.ini"));
                    let percent = format!("{:.6}", part(size, screen));
                    add(&file, "SystemSettings", "ScreenPercentage", percent);
                }
            }
            "ut4" => {
                for folder in &files.folders {
                    let file = Some(folder.join("Engine.ini"));
                    let percent = format!("{:.0}", part(size, screen));
                    add(&file, "SystemSettings", "r.ScreenPercentage", percent);
                }
            }
            _ => {
                for client in CLIENTS {
                    add(game, client, "FullscreenViewportX", size.0.to_string());
                    add(game, client, "FullscreenViewportY", size.1.to_string());
                }
            }
        }
    }

    // ---------------------------------------------------------- the view
    let degrees = |angle: f64| format!("{angle:.6}");
    let mut counted = number(now(user, controller, "DesiredFOV")).unwrap_or(90.0);
    let later = matches!(wish.game, "ut3" | "ut4");
    if later {
        in_profiles(fine, choice, wish, files, &mut add);
    } else if let Some(view) = choice.view.filter(|_| can.view.is_some()) {
        let view = f64::from(view);
        let old = narrow(view, wish.chosen.or(wish.size));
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
        if wish.game == "unreal2" {
            add(
                user,
                "Engine.PlayerInput",
                "bMaxMouseSmoothing",
                "False".into(),
            );
        } else if newer {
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
        let sensitivity = 360.0 / (counts * one * speed * files.count);
        let section = mouse_section(wish.game);
        add(user, section, "MouseSensitivity", degrees(sensitivity));
    } else if let Some(quick) = choice.sensitivity.filter(|_| !later) {
        let section = mouse_section(wish.game);
        add(user, section, "MouseSensitivity", degrees(quick));
    }
    if let Some(invert) = choice.invert.filter(|_| can.invert) {
        let invert = if invert { "True" } else { "False" };
        add(
            user,
            mouse_section(wish.game),
            "bInvertMouse",
            invert.into(),
        );
    }

    // ---------------------------------------------------------- the name
    if let Some(name) = fine.player.as_ref().filter(|_| can.name) {
        add(user, "DefaultPlayer", "Name", name.clone());
    }

    // --------------------------------------------------------- the sounds
    let louds = [choice.music, choice.effects, choice.voice];
    for (spots, loud) in volumes(wish.game, files).into_iter().zip(louds) {
        let Some(loud) = loud else {
            continue;
        };
        for spot in spots {
            let value = f64::from(loud) / 100.0 * spot.most;
            let value = match spot.most > 1.0 {
                // Whole steps, and nothing that was chosen is left silent.
                true if loud > 0 => value.round().max(1.0).to_string(),
                true => "0".into(),
                false => degrees(value),
            };
            add(&spot.file, &spot.section, spot.key, value);
        }
    }

    // ------------------------------------------------------- whole pictures
    let hold = match can.pace {
        true => hold(wish.game, choice.pace, wish.hertz, wish.held),
        false => Hold::Own,
    };
    // Held to a number without the beat of the screen, a picture misses it
    // now and then, and the one before stays twice as long.
    let beat = (is_endless(wish.game) || matches!(hold, Hold::At(_))).then_some(true);
    if waits(wish) {
        for (file, section, _) in whole_pictures(wish.game, files) {
            let sync = choice.sync.or(beat).filter(|_| can.sync);
            let beat = sync.unwrap_or_else(|| is_on(file.as_ref(), &section, files));
            if is_covered(wish.game) || !beat {
                add(&file, &section, WAITS, "False".into());
            }
        }
    }
    if let Some(sync) = choice.sync.or(beat).filter(|_| can.sync) {
        for (file, section, key) in whole_pictures(wish.game, files) {
            // One of the drivers says it in its own way.
            let value = match (section.starts_with("XOpenGLDrv."), sync) {
                (true, true) => "On",
                (true, false) => "Off",
                (false, true) => "True",
                (false, false) => "False",
            };
            add(&file, &section, key, value.into());
        }
    }

    // ------------------------------------------------ pictures per second
    let limit = match hold {
        // Its own limit only stands above that from outside.
        Hold::At(most) if from_outside(wish.game) => Some(most + most / 10),
        Hold::At(most) => Some(limit_for(most, wish.hertz, choice.sync)),
        _ => None,
    };
    if hold != Hold::Own && (!from_outside(wish.game) || wish.game == "ut4") {
        match wish.game {
            "ut2004" => {
                for client in CLIENTS {
                    let offline = limit.unwrap_or(1000).to_string();
                    add(game, client, "MaxOfflineFrameRate", offline);
                    // Servers of this game allow no more than 250.
                    let online = limit.unwrap_or(250).min(250).to_string();
                    add(game, client, "MaxOnlineFrameRate", online);
                }
                // And one of its own for whoever plays on a server: 90
                // where nobody says otherwise.
                let online = f64::from(limit.unwrap_or(250).min(250));
                add(
                    game,
                    "Engine.LevelInfo",
                    "MaxClientFrameRate",
                    degrees(online),
                );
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
                    let number = |limit: u32| format!("{limit}.000000");
                    add(&file, UT4_OWN, "FrameRateLimit", number(limit.unwrap_or(0)));
                    // The limit it really keeps to is one of its engine; 120
                    // without a word about it.
                    let file = Some(folder.join("Engine.ini"));
                    let engine = "/Script/UnrealTournament.UTGameEngine";
                    add(&file, engine, "FrameRateCap", number(limit.unwrap_or(1000)));
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------- the recorder
    if choice.record && can.record {
        match wish.game {
            // Every match. See `demos::record` for what else it takes.
            "ut99" => {
                let file = game.as_ref().map(|file| file.with_file_name(RECORDER));
                add(&file, "udemo.DemoSettings", "LevelRecord", "1".into());
            }
            // The game does it for matches on servers only; one that begins
            // on a map is recorded by a command, see `demos::record`.
            "ut2004" => {
                add(user, "XGame.xPlayer", "bAutoDemoRec", "True".into());
                for key in ["NetServerMaxTickRate", "LanServerMaxTickRate"] {
                    add(game, "Engine.DemoRecDriver", key, RECORDING_PACE.into());
                }
            }
            // The others have no setting for it: the command is all there
            // is, and their pace of recording stays as they have it.
            _ => {}
        }
    }

    // ------------------------------------------- as those in matches play it
    let level = choice.level().filter(|_| can.level);
    if let Some(level) = level.filter(|_| wish.game == "ut3") {
        for (file, steps) in crate::online::ut3_steps(place) {
            // Measured on such a one at 1920 x 1080, in a fight: 60 pictures a
            // second instead of 50, and 52 instead of 37 in the slowest one.
            // Texts and signs stay sharp. And Competitive with all of them was
            // slower there than Balanced, 49 against 59.
            let less =
                matches!(level, Level::Balanced | Level::Competitive) && crate::card::is_modest();
            if less && wish.chosen.is_none() {
                let percent = "67.000000".to_owned();
                add(
                    &Some(file.clone()),
                    "SystemSettings",
                    "ScreenPercentage",
                    percent,
                );
            }
            for (key, value) in drawing_ut3(level, &steps) {
                // A size of its own was chosen; and on a Mac this blur draws
                // nothing but black.
                if key == "ScreenPercentage" && (less || wish.chosen.is_some())
                    || key == "MotionBlur" && cfg!(target_os = "macos")
                {
                    continue;
                }
                add(&Some(file.clone()), "SystemSettings", &key, value);
            }
        }
    }
    if wish.game == "ut4" {
        for folder in &files.folders {
            let file = Some(folder.join("Engine.ini"));
            if let Some(level) = level {
                let own = Some(folder.join("GameUserSettings.ini"));
                // As it was measured on such a one at 1920 x 1080: 60 pictures
                // a second instead of 34. Menus and texts stay sharp.
                let less = level == Level::Balanced && crate::card::is_modest();
                for (section, key, value) in drawing_ut4(match less {
                    true => Level::Competitive,
                    false => level,
                }) {
                    // A size chosen by hand comes before that of a level.
                    let is_size = matches!(key, "sg.ResolutionQuality" | "ScreenPercentage");
                    if !(is_size && wish.chosen.is_some()) {
                        add(&own, section, key, value.into());
                    }
                }
                if less && wish.chosen.is_none() {
                    add(&own, SCALES, "sg.ResolutionQuality", "50.000000".into());
                    add(&own, UT4_OWN, "ScreenPercentage", "50".into());
                }
            }
            if level == Some(Level::Competitive) {
                for (section, key, value) in CLEAR_UT4 {
                    add(&file, section, key, value.into());
                }
            }
            if choice.quick_maps && can.quick_maps {
                add(&file, "SystemSettings", "net.AllowAsyncLoading", "0".into());
            }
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

    const GAME: &str = "[Engine.Engine]\nAudioDevice=Cluster.ClusterAudioSubsystem\nGameRenderDevice=OpenGLDrv.OpenGLRenderDevice\n[WinDrv.WindowsClient]\nFrameRateLimit=200\n[SDLDrv.SDLClient]\nFrameRateLimit=0\n[IpDrv.TcpNetDriver]\nMaxClientRate=20000\n[Cluster.ClusterAudioSubsystem]\nMusicVolume=64\n[OpenGLDrv.OpenGLRenderDevice]\nUseVSync=False\n";
    const USER: &str = "[DefaultPlayer]\nName=Player\n[Botpack.TournamentPlayer]\nAnnouncerVolume=4\n[Engine.Player]\nConfiguredInternetSpeed=20000\n[Engine.PlayerPawn]\nDesiredFOV=90.000000\nMine=1\n";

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
        held: false,
        game: "ut99",
        os: Os::Windows,
        remastered: false,
        size: Some((1920, 1080)),
        chosen: None,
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
        fine.player = Some(" Some body?x=1".into());
        fine = fine.checked();
        assert_eq!(fine.player.as_deref(), Some("Some_bodyx1"));
        fine.player = Some("Some_body".into());
        fine.games.insert(
            "ut99".into(),
            Choice {
                view: Some(106),
                pace: Some(Pace::Screen),
                record: true,
                sensitivity: Some(4.5),
                invert: Some(true),
                music: Some(50),
                effects: Some(100),
                voice: Some(25),
                sync: Some(true),
                ..Choice::default()
            },
        );
        for _ in 0..2 {
            prepare(dir.path(), &place, &fine, &WISH).unwrap();
            let (game, user) = (read("UnrealTournament.ini"), read("User.ini"));
            assert_eq!(
                value_of(&game, CLIENTS[0], "FrameRateLimit"),
                Some("158"),
                "{game}"
            );
            assert_eq!(value_of(&game, NET, "MaxClientRate"), Some("25000"));
            let pawn = "Engine.PlayerPawn";
            assert_eq!(value_of(&user, pawn, "DesiredFOV"), Some("106.000000"));
            assert_eq!(value_of(&user, pawn, "bNoMouseSmoothing"), Some("True"));
            assert_eq!(value_of(&user, pawn, "Mine"), Some("1"));
            assert_eq!(value_of(&user, pawn, "MouseSensitivity"), Some("4.500000"));
            assert_eq!(value_of(&user, pawn, "bInvertMouse"), Some("True"));
            assert_eq!(value_of(&user, "DefaultPlayer", "Name"), Some("Some_body"));
            let announcer = value_of(&user, "Botpack.TournamentPlayer", "AnnouncerVolume");
            assert_eq!(announcer, Some("1"));
            let sound = "Cluster.ClusterAudioSubsystem";
            assert_eq!(value_of(&game, sound, "MusicVolume"), Some("128"));
            assert_eq!(value_of(&game, sound, "SoundVolume"), Some("255"));
            let device = "OpenGLDrv.OpenGLRenderDevice";
            assert_eq!(value_of(&game, device, "UseVSync"), Some("True"));
            // The scales begin where the game was before.
            let own = now(dir.path(), &place, &WISH);
            assert_eq!(
                (own.music, own.effects, own.voice),
                (Some(25), None, Some(100))
            );
            assert_eq!((own.sync, own.invert), (Some(false), None));
            assert_eq!(own.name.as_deref(), Some("Player"));
            let recorder = read(RECORDER);
            assert_eq!(
                value_of(&recorder, "udemo.DemoSettings", "LevelRecord"),
                Some("1"),
                "{recorder}"
            );
        }
        // What is changed in the game since then is not changed back.
        let file = dir.path().join("System/UnrealTournament.ini");
        assert_eq!(after_game(dir.path(), &place, &fine, &WISH), None);
        let louder = read("UnrealTournament.ini").replace("MusicVolume=128", "MusicVolume=200");
        fs::write(&file, louder).unwrap();
        let kept = after_game(dir.path(), &place, &fine, &WISH).unwrap();
        assert_eq!(kept.games["ut99"].music, None);
        assert_eq!(kept.games["ut99"].effects, Some(100));
        prepare(dir.path(), &place, &kept, &WISH).unwrap();
        let sound = "Cluster.ClusterAudioSubsystem";
        assert_eq!(
            value_of(&read("UnrealTournament.ini"), sound, "MusicVolume"),
            Some("200")
        );
        fs::write(
            &file,
            read("UnrealTournament.ini").replace("MusicVolume=200", "MusicVolume=64"),
        )
        .unwrap();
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

    #[test]
    fn unreal_tournament_2004_records_more_moments_while_it_records() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let own = dir.path().join("System/UnrealTournament.ini");
        let driver = "Engine.DemoRecDriver";
        let usual = "[Engine.DemoRecDriver]\nMaxClientRate=25000\nNetServerMaxTickRate=30\nLanServerMaxTickRate=30\n";
        fs::write(&own, usual).unwrap();
        let wish = Wish {
            game: "ut2004",
            ..WISH
        };
        let keys = ["NetServerMaxTickRate", "LanServerMaxTickRate"];
        let mut fine = Fine::default();
        // Nothing is touched while nothing is recorded.
        prepare(dir.path(), &place, &fine, &wish).unwrap();
        let text = fs::read_to_string(&own).unwrap();
        for key in keys {
            assert_eq!(value_of(&text, driver, key), Some("30"), "{key}");
        }
        let records = Choice {
            record: true,
            ..Choice::default()
        };
        fine.games.insert("ut2004".into(), records);
        prepare(dir.path(), &place, &fine, &wish).unwrap();
        let text = fs::read_to_string(&own).unwrap();
        for key in keys {
            assert_eq!(value_of(&text, driver, key), Some(RECORDING_PACE), "{key}");
        }
        assert_eq!(value_of(&text, driver, "MaxClientRate"), Some("25000"));
        // Switched off, the game has its own pace back.
        fine.games.insert("ut2004".into(), Choice::default());
        prepare(dir.path(), &place, &fine, &wish).unwrap();
        let text = fs::read_to_string(&own).unwrap();
        for key in keys {
            assert_eq!(value_of(&text, driver, key), Some("30"), "{key}");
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
            "games":{"unreal2":{"view":170,"record":true},"ut4":{"view":300},"x":{"line":true}}}"#;
        let fine = serde_json::from_str::<Fine>(text).unwrap().checked();
        assert_eq!((fine.mouse.turn, fine.mouse.dpi), (Some(200.0), 100));
        let only = |view| Choice {
            view: Some(view),
            ..Choice::default()
        };
        let kept = [
            ("unreal2".to_owned(), only(130)),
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

        // And 592.6 at one of 12 in Unreal II, which smooths the way of the
        // mouse in its own words.
        fs::write(&user, axis).unwrap();
        fine.mouse.turn = Some(592.6 / 800.0 * 2.54);
        let wish = Wish {
            game: "unreal2",
            ..WISH
        };
        prepare(dir.path(), &place, &fine, &wish).unwrap();
        let text = fs::read_to_string(&user).unwrap();
        let of = |key| value_of(&text, "Engine.PlayerInput", key);
        let set = of("MouseSensitivity").unwrap();
        assert!((set.parse::<f64>().unwrap() - 12.0).abs() < 0.01, "{set}");
        assert_eq!(of("bMaxMouseSmoothing"), Some("False"));
        assert_eq!(of("MouseSmoothingMode"), None);
    }

    #[test]
    fn no_picture_waits_for_the_one_before() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let file = place.settings.clone().unwrap();
        let old = "[Engine.Engine]\nRenderDevice=D3DDrv.D3DRenderDevice\n[D3DDrv.D3DRenderDevice]\nUseVSync=False\nReduceMouseLag=True\n";
        let of = |text: &str| value_of(text, DIRECT3D, WAITS).map(str::to_owned);
        let said = || of(&fs::read_to_string(&file).unwrap()).unwrap();
        let on = |os| Wish {
            game: "ut2003",
            os,
            ..WISH
        };
        // Said here, for what holds without a choice is up to the machine.
        let with = |sync| {
            let mut fine = Fine::default();
            fine.games.entry("ut2003".into()).or_default().sync = Some(sync);
            fine
        };
        let fine = with(false);
        for os in [Os::Windows, Os::Linux] {
            fs::write(&file, old).unwrap();
            prepare(dir.path(), &place, &fine, &on(os)).unwrap();
            assert_eq!(said(), "False");
            // Who turns it on in the game keeps it.
            let theirs = fs::read_to_string(&file).unwrap();
            let theirs = with_added(&theirs, DIRECT3D, WAITS, "True");
            fs::write(&file, theirs).unwrap();
            prepare(dir.path(), &place, &fine, &on(os)).unwrap();
            assert_eq!(said(), "True");
            fs::remove_file(dir.path().join(BEFORE)).unwrap();
        }
        // It comes back where it is not ours to set.
        fs::write(&file, old).unwrap();
        prepare(dir.path(), &place, &fine, &on(Os::Linux)).unwrap();
        prepare(dir.path(), &place, &fine, &on(Os::Macos)).unwrap();
        assert_eq!(said(), "True");
        // With the beat of the screen a few pictures would queue up.
        fs::remove_file(dir.path().join(BEFORE)).unwrap();
        prepare(dir.path(), &place, &with(true), &on(Os::Linux)).unwrap();
        assert_eq!(said(), "True");
        // XMP in every level.
        for effects in [Effects::Standard, Effects::Full] {
            fs::write(&file, old).unwrap();
            prepare_xmp(dir.path(), &place, effects).unwrap();
            let plain = cfg!(target_os = "macos") && effects == Effects::Standard;
            assert_eq!(said(), if plain { "True" } else { "False" });
            let _ = fs::remove_file(dir.path().join(BEFORE));
        }
    }

    #[test]
    fn a_smaller_picture_goes_into_the_files_and_out_again() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let mut fine = Fine::default();
        let choice = |size| Choice {
            size: Some(size),
            ..Choice::default()
        };
        fine.games.insert("ut2004".into(), choice((1600, 1200)));
        let screen = Some((1920, 1080));
        // No larger than the screen, and the screen itself is no choice.
        assert_eq!(size_of(&fine, "ut2004", screen), Some((1600, 1080)));
        fine.games.insert("ut2004".into(), choice((2560, 1440)));
        assert_eq!(size_of(&fine, "ut2004", screen), None);
        assert_eq!(size_of(&fine, "ut3", screen), None);
        let before = fs::read_to_string(place.settings.as_ref().unwrap()).unwrap();
        let wish = Wish {
            game: "ut2004",
            chosen: Some((1280, 720)),
            ..WISH
        };
        prepare(dir.path(), &place, &Fine::default(), &wish).unwrap();
        let read = || fs::read_to_string(place.settings.as_ref().unwrap()).unwrap();
        for client in CLIENTS {
            assert_eq!(
                value_of(&read(), client, "FullscreenViewportX"),
                Some("1280")
            );
            assert_eq!(
                value_of(&read(), client, "FullscreenViewportY"),
                Some("720")
            );
        }
        let plain = Wish {
            chosen: None,
            ..wish
        };
        prepare(dir.path(), &place, &Fine::default(), &plain).unwrap();
        assert!(!read().contains("FullscreenViewport"));
        assert!(!before.contains("FullscreenViewport"));
        assert_eq!(part((1440, 900), (2880, 1800)), 50.0);
    }

    #[test]
    fn the_angle_on_a_wide_screen_is_the_one_of_old_screens() {
        let wide = Some((1920, 1080));
        assert!((narrow(106.2602, wide) - 90.0).abs() < 0.001);
        assert!((narrow(90.0, Some((1024, 768))) - 90.0).abs() < 0.001);
    }

    #[test]
    fn pictures_stay_equally_long() {
        assert_eq!(even(60, Some(120)), 60);
        assert_eq!(even(60, Some(60)), 60);
        assert_eq!(even(60, Some(144)), 72);
        assert_eq!(even(60, Some(75)), 75);
        assert_eq!(even(60, Some(100)), 50);
        assert_eq!(even(60, Some(50)), 50);
        assert_eq!(even(120, Some(120)), 120);
        assert_eq!(even(60, None), 60);
        // By itself as many as the screen shows, as far as anybody sees them.
        assert_eq!(hold("ut99", None, Some(120), true), Hold::At(120));
        assert_eq!(hold("ut99", None, Some(360), true), Hold::At(180));
        assert_eq!(hold("ut99", None, None, true), Hold::Own);
        assert_eq!(hold("ut99", None, Some(120), false), Hold::Own);
        assert_eq!(hold("ut99", Some(Pace::Free), Some(120), true), Hold::Free);
        if steady("ut2003").is_some() {
            // As many as the screen shows, where that is no more than it keeps to.
            assert_eq!(hold("ut2003", None, Some(120), false), Hold::At(120));
            assert_eq!(hold("ut2003", None, Some(60), false), Hold::At(60));
            assert_eq!(hold("ut2003", None, Some(240), false), Hold::At(120));
            // By a limit of its own and not by the beat: in its window what
            // draws it does not go by the screen.
            let beat = Some(120);
            assert!(!each_beat(&Fine::default(), "ut2003", beat, beat, false));
            assert!(!each_beat(&Fine::default(), "ut2003", beat, beat, true));
        }
        if let Some(steady) = steady("ut4") {
            assert_eq!(hold("ut4", None, Some(120), false), Hold::At(steady));
        }
        // A game with a good limit of its own gets none from outside.
        assert_eq!(at_most(&Fine::default(), "ut99", Some(120), true), None);
    }

    #[test]
    fn a_full_screen_of_its_own_is_held_by_the_beat() {
        let fine = Fine::default();
        let beat = Some(120);
        // Unreal II alone on the screen, as Unreal Tournament 3 everywhere.
        assert!(each_beat(&fine, "unreal2", beat, beat, true));
        assert!(each_beat(&fine, "ut3", beat, beat, false));
        // In a window the limit keeps every picture.
        assert!(!each_beat(&fine, "unreal2", beat, beat, false));
        // Not without a limit, not with one that is not the screen's, not
        // for other games, and not for who wants no whole pictures.
        assert!(!each_beat(&fine, "unreal2", beat, None, true));
        assert!(!each_beat(&fine, "unreal2", beat, Some(60), true));
        assert!(!each_beat(&fine, "ut2003", beat, beat, true));
        let mut torn = Fine::default();
        torn.games.entry("unreal2".into()).or_default().sync = Some(false);
        assert!(!each_beat(&torn, "unreal2", beat, beat, true));
    }

    #[test]
    fn a_game_keeps_to_the_screen_by_itself() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let held = Wish { held: true, ..WISH };
        let file = dir.path().join("System/UnrealTournament.ini");
        prepare(dir.path(), &place, &Fine::default(), &held).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(value_of(&text, CLIENTS[0], "FrameRateLimit"), Some("158"));
        let device = "OpenGLDrv.OpenGLRenderDevice";
        assert_eq!(value_of(&text, device, "UseVSync"), Some("True"));
        // Not held any more, the game has its own again.
        prepare(dir.path(), &place, &Fine::default(), &WISH).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(value_of(&text, CLIENTS[0], "FrameRateLimit"), Some("0"));
        assert_eq!(value_of(&text, device, "UseVSync"), Some("False"));
    }

    #[test]
    fn competitive_ut4_leaves_the_rest_and_goes_back() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let wish = Wish {
            game: "ut4",
            ..WISH
        };
        let files = Files {
            folders: vec![dir.path().to_owned()],
            ..Files::of(&place, &wish)
        };
        let mut fine = Fine::default();
        let has = |fine: &Fine, key: &str| {
            let all = wanted(&place, &fine.clone().checked(), &wish, &files);
            all.into_iter()
                .find(|set| set.key == key)
                .map(|set| set.value)
        };
        assert_eq!(has(&fine, "r.ShadowQuality"), None);
        let choice = Choice {
            clear: true,
            ..Choice::default()
        };
        fine.games.insert("ut4".into(), choice);
        assert_eq!(has(&fine, "r.ShadowQuality").as_deref(), Some("0"));
        assert_eq!(has(&fine, "sg.ShadowQuality").as_deref(), Some("0"));
        assert_eq!(has(&fine, "net.AllowAsyncLoading"), None);
        // It is kept under its new name.
        let kept = fine.clone().checked().games["ut4"];
        assert_eq!((kept.level, kept.clear), (Some(Level::Competitive), false));
        let at = |level| Choice {
            level: Some(level),
            ..Choice::default()
        };
        fine.games.insert("ut4".into(), at(Level::Maximum));
        assert_eq!(has(&fine, "sg.ShadowQuality").as_deref(), Some("3"));
        assert_eq!(has(&fine, "ScreenPercentage").as_deref(), Some("100"));
        assert_eq!(has(&fine, "r.ShadowQuality"), None);
        fine.games.insert("ut4".into(), at(Level::Balanced));
        assert_eq!(has(&fine, "ScreenPercentage"), None);
        // The game leaves out of its file what is as usual anyway.
        let left_out = |key: &str, value: &str| {
            let set = Set {
                file: PathBuf::new(),
                section: String::new(),
                key: key.to_owned(),
                value: value.to_owned(),
                before: None,
            };
            set.is_left_out()
        };
        assert!(left_out("sg.TextureQuality", "1") && left_out("ScreenPercentage", "100"));
        assert!(!left_out("sg.TextureQuality", "2") && !left_out("FrameRateLimit", "1"));
        // An older one has it elsewhere.
        fine.games.insert("ut99".into(), at(Level::Maximum));
        assert!(!fine.checked().games.contains_key("ut99"));
    }

    #[test]
    fn ut3_is_drawn_by_its_own_steps() {
        let steps = "[AppCompatBucket2]\r\nBloom=True\r\nDynamicLights=True\r\nResX=800\r\n\
                     TEXTUREGROUP_World=(LODBias=2)\r\n[AppCompatBucket4]\r\nBloom=True\r\n\
                     TEXTUREGROUP_World=(LODBias=0)\r\n[AppCompatBucket5]\r\nQualityBloom=True\r\n";
        let all = |level| {
            let all = drawing_ut3(level, steps);
            let all = all.iter().map(|(key, value)| format!("{key}={value}"));
            all.collect::<Vec<_>>()
        };
        assert_eq!(all(Level::Maximum), ["QualityBloom=True"]);
        let sharp = "TEXTUREGROUP_World=(LODBias=0)";
        assert_eq!(all(Level::Balanced), ["Bloom=True", sharp]);
        assert_eq!(
            all(Level::Competitive),
            ["Bloom=False", "DynamicLights=True", sharp]
        );
    }
}
