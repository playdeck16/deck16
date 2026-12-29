// SPDX-License-Identifier: GPL-3.0-only

//! What Unreal Tournament and Unreal Tournament 2004 need on today's
//! machines, whichever way they are started: the controller, menus of a size
//! that can be read, and a full screen that leaves the other screens alone.
//!
//! All of it is written into the game's own settings files, and only where
//! the game's own values or Deck16's earlier ones are. What the user has
//! chosen in the game stays.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::{Command, Stdio};

use crate::controls::{Control, Profile};
use crate::demos;
use crate::emulator::set_up::Written;
use crate::fine;
use crate::platform::Os;
use crate::play::Place;
use crate::screen::{self, value_of, Display, Encoding, Screen};
use crate::style::with_added;

#[derive(Debug)]
pub struct Wish<'a> {
    pub game: &'a str,
    pub os: Os,
    /// Whether the game runs with the second pair of settings files, that of
    /// [`crate::style::prepare`].
    pub remastered: bool,
    /// Menus and texts as large as they were meant to be.
    pub large: bool,
    pub screen: Option<Screen>,
    /// The screen the game opens on.
    pub display: Option<Display>,
    pub profile: &'a Profile,
    /// The controller in the hand: the names of its buttons as macOS has
    /// them, see [`button_names`]. `None`: there is none.
    pub pad: Option<&'a [String]>,
}

const USER: &str = "User.ini";
const CLIENT: &str = "SDLDrv.SDLClient";
/// The same on Windows.
const WINDOWS_CLIENT: &str = "WinDrv.WindowsClient";
const INPUT: &str = "Engine.Input";
/// What writes the recording of a match, and the pace XMP comes with for
/// it. It gets the one of [`fine::RECORDING_PACE`].
const RECORDER: &str = "Engine.DemoRecDriver";
const USUAL_PACE: &str = "30";
/// What the game does first when it opens its window, beside its settings.
const FIRST: &str = "deck16-start.txt";

/// Writes the settings and returns the arguments that go with them. Called
/// after everything else has written the settings, and not while the game
/// is running.
pub fn prepare(place: &Place, wish: &Wish) -> io::Result<Vec<String>> {
    if !matches!(
        wish.game,
        "unreal" | "ut99" | "ut2003" | "ut2004" | "unreal2"
    ) {
        return Ok(Vec::new());
    }
    let Some(own) = place.settings.as_deref() else {
        return Ok(Vec::new());
    };
    if wish.game == "unreal2" {
        if wish.os != Os::Macos && own.is_file() {
            let mut game = File::open(own, None, false)?;
            lay_picture(&mut game, wish);
            game.save()?;
            // XMP keeps there what it has decided at its first start.
            let its = own.with_file_name("MyU2XMP.ini");
            if own.file_stem().is_some_and(|stem| stem == "U2XMP") && its.is_file() {
                let mut its = File::open(&its, None, false)?;
                lay_picture(&mut its, wish);
                its.save()?;
            }
        }
        let file = own.with_file_name(USER);
        let xmp = own.file_stem().is_some_and(|stem| stem == "U2XMP");
        // The view is of one style; the key XMP records with is of both.
        if file.is_file() && (xmp || !wish.remastered) {
            let mut user = File::open(&file, None, false)?;
            // Its XMP comes with the angle of the games after it.
            lay_view(&mut user, wish, if xmp { "85" } else { "90" });
            if xmp {
                lay_record_key(&mut user);
            }
            user.save()?;
        }
        if xmp && own.is_file() {
            let mut game = File::open(own, None, false)?;
            for key in ["NetServerMaxTickRate", "LanServerMaxTickRate"] {
                game.set(RECORDER, key, fine::RECORDING_PACE, Some(USUAL_PACE));
            }
            game.save()?;
        }
        return Ok(Vec::new());
    }
    play_again(own)?;
    if wish.game == "ut2003" {
        return prepare_2003(place, own, wish).map(|()| Vec::new());
    }
    let defaults = screen::defaults(place, own);
    let user_defaults = defaults
        .as_deref()
        .map(|file| file.with_file_name("DefUser.ini"));
    let mut game = File::open(own, defaults.as_deref(), wish.remastered)?;
    let mut user = File::open(
        &own.with_file_name(USER),
        user_defaults.as_deref(),
        wish.remastered,
    )?;
    game.replace_gone_masters();
    lay_view(&mut user, wish, "90");
    if wish.game == "unreal" {
        if wish.large {
            lay_size(&mut game, &mut user, wish);
        }
        game.save()?;
        user.save()?;
        return Ok(Vec::new());
    }
    let mac = wish.os == Os::Macos;
    if mac || (wish.game != "unreal2" && wish.game != "ut2003") {
        lay_pad(&mut game, &mut user, wish);
    }
    if wish.game == "ut99" {
        lay_fonts_99(&mut user);
        if !mac {
            lay_steps_99(&mut user);
        }
        let height = wish.display.map_or(0, |display| match wish.screen {
            Some(Screen::Window) => display.size.1 / 4 * 3,
            _ => display.size.1,
        });
        // The pictures a second: letters of eight points otherwise, on
        // every screen. On a Mac's sharp one half of that is read as well,
        // and does not go from one side of the picture to the other.
        let sharp = mac && wish.display.is_some_and(|display| display.sharp);
        let lines = if sharp { 720.0 } else { 360.0 };
        let times = (f64::from(height) / lines).round().clamp(1.0, 6.0);
        let usual = Some("-1");
        game.set(
            "Render.Render",
            "StatScaleFactor",
            &format!("{times:.1}"),
            usual,
        );
    }
    if matches!(wish.game, "ut99" | "ut2004") && wish.large {
        lay_size(&mut game, &mut user, wish);
    }
    if wish.game == "ut2004" {
        lay_picture(&mut game, wish);
        let height = match (wish.large, wish.display, wish.screen) {
            (true, Some(display), Some(Screen::Window)) => display.size.1 / 4 * 3,
            (true, Some(display), _) => display.size.1,
            _ => 0,
        };
        // Better with small texts than not at all.
        let _ = lay_menus_2004(place, height);
        if mac {
            lay_room_2004(&mut game);
        }
    }
    let alone = (mac && wish.game == "ut99" && wish.screen == Some(Screen::Fullscreen))
        .then(|| wish.display.map(points))
        .flatten();
    let mut arguments = Vec::new();
    if let Some((width, height)) = alone {
        // Opened on the full screen, the game takes every screen there is
        // for itself, and all but one go black. Going there from a window it
        // takes one, if the size asked for is that of the desktop.
        game.force(CLIENT, "StartupFullscreen", "False");
        game.force(CLIENT, "FullscreenViewportX", &width.to_string());
        game.force(CLIENT, "FullscreenViewportY", &height.to_string());
        let first = own.with_file_name(FIRST);
        fs::write(first, "togglefullscreen\n")?;
        arguments.push(format!("-exec={FIRST}"));
    }
    game.save()?;
    user.save()?;
    Ok(arguments)
}

/// The games keep how somebody last went to a server for the next time.
/// After one visit as a spectator every match on their own is watched too,
/// and so is every server they mean to play on. Whoever wants to watch says
/// so anew each time. Called before a game starts and after it has ended, so
/// that it also holds for a start past Deck16.
pub fn play_again(settings: &Path) -> io::Result<()> {
    let user = settings.with_file_name(USER);
    for file in [crate::style::marked(&user), user] {
        if !file.is_file() {
            continue;
        }
        let file = fs::canonicalize(&file).unwrap_or(file);
        let (text, encoding) = screen::read(&file)?;
        let mut now = text.clone();
        let player = "DefaultPlayer";
        let class = value_of(&now, player, "OverrideClass");
        if class.is_some_and(|class| class.to_ascii_lowercase().contains("spectator")) {
            now = crate::fine::without(&now, player, "OverrideClass");
        }
        if value_of(&now, player, "SpectatorOnly").is_some() {
            now = crate::fine::without(&now, player, "SpectatorOnly");
        }
        if now != text {
            screen::write(&file, &now, encoding)?;
        }
    }
    Ok(())
}

/// What the game has to have in its surroundings. Without it SDL reads the
/// controllers past macOS: the triggers are no buttons then, and sticks that
/// rest a little beside the middle turn the view all the time.
pub(crate) fn environment(game: &str) -> Option<(&'static str, &'static str)> {
    (cfg!(target_os = "macos") && matches!(game, "ut99" | "ut2004"))
        .then_some(("SDL_JOYSTICK_HIDAPI", "0"))
}

/// The size of a screen as macOS counts it for windows.
fn points(display: Display) -> (u32, u32) {
    let scale = if display.sharp { 2 } else { 1 };
    (display.size.0 / scale, display.size.1 / scale)
}

/// One of the two settings files.
struct File {
    path: PathBuf,
    text: String,
    before: Option<String>,
    encoding: Encoding,
    /// What the game comes with.
    usual: String,
    /// What Deck16 wrote here last.
    written: Written,
    /// What it wrote into the file this one was made from.
    origin: Option<Written>,
}

impl File {
    fn open(own: &Path, defaults: Option<&Path>, remastered: bool) -> io::Result<Self> {
        let path = if remastered {
            crate::style::marked(own)
        } else {
            own.to_owned()
        };
        // Behind a link is the real file; the link stays.
        let path = fs::canonicalize(&path).unwrap_or(path);
        let usual = defaults
            .map(screen::read)
            .transpose()?
            .map_or_else(String::new, |(text, _)| text);
        let (text, before, encoding) = if path.is_file() {
            let (text, encoding) = screen::read(&path)?;
            (text.clone(), Some(text), encoding)
        } else {
            let source = defaults.ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "the game's defaults are missing")
            })?;
            let (text, encoding) = screen::read(source)?;
            (text, None, encoding)
        };
        Ok(Self {
            written: Written::load(&path),
            origin: remastered.then(|| Written::load(own)),
            path,
            text,
            before,
            encoding,
            usual,
        })
    }

    fn value(&self, section: &str, key: &str) -> Option<&str> {
        value_of(&self.text, section, key)
    }

    /// Whether a value is one Deck16 wrote.
    fn is_ours(&self, section: &str, key: &str) -> bool {
        let id = format!("{section}/{key}");
        self.value(section, key).is_some_and(|now| {
            [Some(&self.written), self.origin.as_ref()]
                .into_iter()
                .flatten()
                .filter_map(|written| written.last(&id))
                .any(|last| same(last, now))
        })
    }

    /// Sets a value unless the user has chosen another. `usual` is what the
    /// game takes where its own files do not say.
    fn set(&mut self, section: &str, key: &str, value: &str, usual: Option<&str>) {
        let free = match self.value(section, key) {
            None => true,
            Some(now) => {
                self.is_ours(section, key)
                    || value_of(&self.usual, section, key)
                        .or(usual)
                        .is_some_and(|usual| same(usual, now))
            }
        };
        if free {
            self.force(section, key, value);
        }
    }

    fn force(&mut self, section: &str, key: &str, value: &str) {
        self.text = with_added(&self.text, section, key, value);
        self.written.note(&format!("{section}/{key}"), value);
    }

    /// The master servers of OpenSpy are gone since December 2026. In their
    /// place goes one that is there and knows servers the others do not.
    fn replace_gone_masters(&mut self) {
        for (gone, there) in [
            ("utmaster.openspy.net", "utmaster2.opnheat.net"),
            ("master.openspy.net", "master.opnheat.net"),
        ] {
            if !self.text.contains(there) {
                self.text = self.text.replace(gone, there);
            }
        }
    }

    /// The servers Deck16 knows, for the favourites in the game itself. Only
    /// once: what is there afterwards is the user's.
    fn lay_favourites(&mut self) {
        let section = format!("[{FAVOURITES}]");
        if self
            .text
            .to_ascii_lowercase()
            .contains(&section.to_ascii_lowercase())
        {
            return;
        }
        let end = if self.text.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        if !self.text.ends_with('\n') {
            self.text.push_str(end);
        }
        self.text.push_str(&format!("{end}{section}{end}"));
        for (address, name) in crate::servers::UT2003_SERVERS {
            if let Ok(at) = address.parse::<std::net::SocketAddrV4>() {
                let (ip, port) = (at.ip(), at.port());
                self.text.push_str(&format!(
                    "Favorites=(ServerID=0,IP=\"{ip}\",Port={port},QueryPort={},ServerName=\"{name}\"){end}",
                    port + 1
                ));
            }
        }
    }

    fn save(&self) -> io::Result<()> {
        if self.before.as_ref() != Some(&self.text) {
            screen::write(&self.path, &self.text, self.encoding)?;
        }
        self.written.save()
    }
}

/// The games write numbers their own way: 3 comes back as 3.000000.
fn same(one: &str, other: &str) -> bool {
    let (one, other) = (one.trim(), other.trim());
    one.eq_ignore_ascii_case(other)
        || matches!((one.parse::<f64>(), other.parse::<f64>()), (Ok(one), Ok(other)) if one == other)
}

/// XMP records a match when a key says so, and comes with no key for it.
/// Deck16 gives it the first of a few that nothing lies on, see
/// [`demos::record_key`]. A key the player has given the command stays the
/// one, and so does whatever they have on a key.
fn lay_record_key(user: &mut File) {
    let own = screen::read(&user.path.with_file_name(demos::XMP_OWN_KEYS)).ok();
    let own = own.as_ref().map(|(text, _)| text.as_str());
    if let Some((key, false)) = demos::record_key_in(&user.text, own) {
        user.set(INPUT, &key, demos::RECORD, Some(""));
    }
}

/// How far the view reaches to the sides. The games count it for the screens
/// of their day, four wide and three high: on a wider one they show as much
/// from side to side and cut the picture above and below. The angle for the
/// screen there is shows all of it and more at the sides, and round things
/// stay round. "Remastered" has it from its own settings.
fn lay_view(user: &mut File, wish: &Wish, usual: &str) {
    let Some(display) = wish.display.filter(|_| !wish.remastered) else {
        return;
    };
    let wide = crate::style::wide_angle(display.size.0, display.size.1);
    let angle = |degrees: f64| format!("{degrees:.6}");
    match wish.game {
        "ut99" => {
            // The game does the sum itself, also when the window changes.
            let pawn = "Engine.PlayerPawn";
            user.set(pawn, "FOVFix", "2", Some("0"));
            if user.is_ours(pawn, "FOVFix") {
                user.set(pawn, "DesiredNarrowFOV", &angle(90.0), Some("90"));
                for key in ["DesiredFOV", "DefaultFOV"] {
                    user.set(pawn, key, &angle(wide), Some("90"));
                }
            }
        }
        "unreal" => {
            for key in ["MainFOV", "DesiredFOV", "DefaultFOV"] {
                user.set("Engine.PlayerPawn", key, &angle(wide), Some("90"));
            }
        }
        "ut2003" | "unreal2" => {
            // Unreal Tournament 2003 goes back to 100 by itself if there is
            // more, and comes with 85.
            let wide = match wish.game {
                "ut2003" => wide.min(100.0),
                _ => wide,
            };
            for key in ["DesiredFOV", "DefaultFOV"] {
                user.set("Engine.PlayerController", key, &angle(wide), Some(usual));
            }
        }
        // Unreal Tournament 2004 does it by itself.
        _ => {}
    }
}

/// Menus and texts are drawn in pixels of 1999. The patch can draw them
/// larger, but takes its measure from a system that tells it nothing here.
fn lay_size(game: &mut File, user: &mut File, wish: &Wish) {
    let Some(display) = wish.display else {
        return;
    };
    let height = match wish.screen {
        Some(Screen::Window) => display.size.1 / 4 * 3,
        _ => display.size.1,
    };
    if wish.game == "ut2004" {
        // Its menus take their fonts from a list: lay_menus_2004.
        lay_messages(user, height);
        return;
    }
    let root = "UMenu.UMenuRootWindow";
    // Larger than its ready made fonts: Unreal draws the largest of them
    // larger, Unreal Tournament makes one on the spot, which only comes out
    // right where it is told the inch.
    let made = crate::early_pads::tells_inch(wish.game);
    let most = if made || wish.game == "unreal" {
        4.0
    } else {
        3.0
    };
    let scale = format!("{:.6}", menu_scale(height, most));
    game.set(root, "AutoGUIScale", "False", Some("True"));
    if game.is_ours(root, "AutoGUIScale") {
        game.set(root, "ConfiguredGUIScale", &scale, Some("1"));
    }
    if wish.game == "unreal" {
        let hud = f64::from(hud_of_unreal((display.size.0, height)).max(2));
        user.set("Engine.HUD", "HudScaler", &format!("{hud:.6}"), Some("2"));
        return;
    }
    let fonts = "Botpack.FontInfo";
    user.set(fonts, "bEnableInGameScaling", "True", Some("False"));
    if user.is_ours(fonts, "bEnableInGameScaling") {
        user.set(fonts, "InGameScalingFactor", texts_99(made), Some("1"));
    }
}

/// How many times larger Unreal draws what lies over the picture: as large as
/// leaves the room of the screens of its day. What is said and the scoreboard
/// grow along.
pub(crate) fn hud_of_unreal((width, height): (u32, u32)) -> u32 {
    (width / 640).min(height / 400).clamp(1, 8)
}

/// How much larger than the game has them its texts in a match are: what is
/// said, the scoreboard, who was killed. Looked at on a MacBook of 14 inches,
/// where one and a half leaves the columns of the scoreboard apart.
fn texts_99(made: bool) -> &'static str {
    if made {
        "1.500000"
    } else {
        "1.000000"
    }
}

/// What Unreal Tournament 2004 loads beforehand.
///
/// It loads the figure of a player when that player comes into view for the
/// first time, and keeps 32 MB of what it has loaded, as on the computers of
/// its day. Measured on an M1 Pro in the first 25 to 35 seconds of a match
/// with 31 bots: three hitches of more than 50 ms before, the longest 92 ms;
/// one of 83 ms with the figures alone, and none in three runs with both
/// changed. Its renderer can also have more pictures under way, which brought
/// a few more a second; left as it comes, because a picture would be older
/// then than the hand that moves the mouse.
fn lay_room_2004(game: &mut File) {
    game.set("XGame.xDeathMatch", "bCustomPreload", "True", Some("False"));
    game.set("Engine.GameEngine", "CacheSizeMegs", "256", Some("32"));
}

/// The class of the fonts, by name. The game itself does without this line,
/// but the display of servers with FragNewNet brings a default that names no
/// package. It then has no fonts at all, and the game ends with a bus error
/// at the first text it measures. A full name in the settings goes first.
fn lay_fonts_99(user: &mut File) {
    let (hud, key) = ("Botpack.ChallengeHUD", "FontInfoClass");
    if !user.value(hud, key).is_some_and(|now| now.contains('.')) {
        user.force(hud, key, "Botpack.FontInfo");
    }
}

/// Of 1999 are the keys the game comes with: it is walked with the arrows, and
/// W, A and D do nothing. As long as nobody has given them anything to do they
/// do what they do in all the games after it. The arrows stay.
fn lay_steps_99(user: &mut File) {
    let free = |key| {
        user.value(INPUT, key)
            .is_none_or(|now| now.trim().is_empty())
    };
    let swims = |now: &str| now.to_ascii_lowercase().starts_with("axis aup");
    if ["W", "A", "D"].into_iter().all(free) && user.value(INPUT, "S").is_none_or(swims) {
        for (key, does) in [
            ("W", "MoveForward"),
            ("A", "StrafeLeft"),
            ("S", "MoveBackward"),
            ("D", "StrafeRight"),
        ] {
            user.force(INPUT, key, does);
        }
    }
}

/// What is said and who was killed, in Unreal Tournament 2003 and 2004. Both
/// stop counting at a screen 1600 wide.
fn lay_messages(user: &mut File, height: u32) {
    // Counted from the largest of the fonts down, and from the usual one up.
    let (said, happened) = match height {
        ..1200 => ("5", "0"),
        1200..1700 => ("3", "1"),
        _ => ("1", "2"),
    };
    let hud = "Engine.HUD";
    user.set(hud, "ConsoleFontSize", said, Some("5"));
    user.set(hud, "MessageFontOffset", happened, Some("0"));
}

/// What a menu package of Deck16's own was called, and the class in it.
/// Servers turn away whoever has a package they do not know.
const MENUS_FILE: &str = "Deck16Menus.u";
const MENUS_CLASS: &str = "Deck16Menus.D16Controller";
/// The texts of the menus of Unreal Tournament 2003. The fonts are among
/// them, as other languages need others; no server asks about these files.
const TEXTS: &str = "XInterface.int";
/// The fonts of the menus: the class, the family and size for the widest
/// screen the game knows, and the list it comes with, one for each screen.
const FONTS: [(&str, &str, u32, &str); 9] = [
    ("UT2DefaultFont", "Neuzeit", 9, "Neuzeit9"),
    (
        "UT2HeaderFont",
        "Eurostile",
        21,
        "Eurostile14 Eurostile17 Eurostile21",
    ),
    (
        "UT2IRCFont",
        "Neuzeit",
        11,
        "Neuzeit9 Neuzeit9 Neuzeit9 Neuzeit11",
    ),
    (
        "UT2LargeFont",
        "Eurostile",
        37,
        "Eurostile24 Eurostile29 Eurostile37",
    ),
    (
        "UT2MenuFont",
        "Neuzeit",
        14,
        "Neuzeit9 Neuzeit11 Neuzeit11 Neuzeit14",
    ),
    (
        "UT2MidGameFont",
        "Eurostile",
        17,
        "Eurostile17 Eurostile14 Eurostile11 Eurostile11 Eurostile9 Neuzeit9 SmallText",
    ),
    (
        "UT2ServerListFont",
        "Neuzeit",
        13,
        "Neuzeit9 Neuzeit9 Neuzeit9 Neuzeit11",
    ),
    (
        "UT2SmallFont",
        "Neuzeit",
        14,
        "Neuzeit9 Neuzeit11 Neuzeit11 Neuzeit14",
    ),
    (
        "UT2SmallHeaderFont",
        "Eurostile",
        14,
        "Neuzeit8 Eurostile9 Eurostile12 Eurostile14",
    ),
];
/// What the game says in the middle of the picture, such as how far it has
/// got with the files of a server: the class and the one font it names.
const SAYS: [(&str, &str); 2] = [
    ("HudBase", "ProgressFontName"),
    ("HudBDeathMatch", "LevelActionFontName"),
];
const SAYS_IN: &str = "\"UT2003Fonts.FontMedium\"";
/// The widest screen the menus were made for, near enough.
const MENUS_MADE_FOR: u32 = 1700;
const ENGINE: &str = "Engine.Engine";
const MASTERS: &str = "IpDrv.MasterServerLink";
const FAVOURITES: &str = "XInterface.Browser_ServerListPageFavorites";
/// Took over for this game when OpenSpy ended in December 2026.
const UT2003_MASTER: &str = "utmaster.renwspy.com";
/// The ones of before, none of which is left.
const MASTERS_GONE: [&str; 3] = [
    "ut2003master1.epicgames.com",
    "ut2003master2.epicgames.com",
    "utmaster.openspy.net",
];

/// Unreal Tournament 2003: menus that can be read and a list of servers.
fn prepare_2003(place: &Place, own: &Path, wish: &Wish) -> io::Result<()> {
    let defaults = screen::defaults(place, own);
    let mut game = File::open(own, defaults.as_deref(), wish.remastered)?;
    if game
        .value(ENGINE, "GUIController")
        .is_some_and(|now| now.trim().eq_ignore_ascii_case(MENUS_CLASS))
    {
        game.force(ENGINE, "GUIController", "XInterface.GUIController");
    }
    let _ = fs::remove_file(place.executable.with_file_name(MENUS_FILE));
    let width = match (wish.large, wish.display, wish.screen) {
        (true, Some(display), Some(Screen::Window)) => display.size.0 / 4 * 3,
        (true, Some(display), _) => display.size.0,
        _ => 0,
    };
    if let (true, Some(display)) = (wish.large, wish.display) {
        let height = match wish.screen {
            Some(Screen::Window) => display.size.1 / 4 * 3,
            _ => display.size.1,
        };
        let file = own.with_file_name(USER);
        let defaults = own.with_file_name("DefUser.ini");
        // Better with small messages than not at all.
        if defaults.is_file() {
            let mut user = File::open(&file, Some(&defaults), wish.remastered)?;
            lay_messages(&mut user, height);
            lay_view(&mut user, wish, "85");
            user.save()?;
        }
    }
    // Better with small texts than not at all.
    let _ = lay_fonts(&place.executable.with_file_name(TEXTS), width);
    let first = "MasterServerAddress[0]";
    if game.value(MASTERS, first).is_none_or(|now| {
        let now = now.trim();
        now.is_empty()
            || MASTERS_GONE
                .iter()
                .any(|gone| now.eq_ignore_ascii_case(gone))
    }) {
        game.force(MASTERS, first, UT2003_MASTER);
        game.force(MASTERS, "MasterServerPort[0]", "28902");
        // It counts on from the one that did not answer last.
        game.force(MASTERS, "CurrentMasterServer", "0");
    }
    game.lay_favourites();
    lay_picture(&mut game, wish);
    if let Some(package) = team_mod(place) {
        // Off in the mod itself. A choice made in its own menu is there as a
        // line of its own, and stays.
        let section = format!("{package}.TTM_MutMain");
        if game.value(&section, BRIGHT_SKINS).is_none() {
            game.force(&section, BRIGHT_SKINS, "True");
        }
    }
    game.save()
}

/// What the games of the second engine have to be told on Windows of today,
/// and with Wine on Linux.
/// They come with a full screen of 65536 colours, and Windows has had none
/// since its version 8: the game then says that there is no screen for it. And
/// they ask for 60 pictures a second whatever the screen can show.
fn lay_picture(game: &mut File, wish: &Wish) {
    if wish.os == Os::Macos {
        return;
    }
    for driver in ["D3DDrv.D3DRenderDevice", "D3D9Drv.D3D9RenderDevice"] {
        if game.value(driver, "Use16bit").is_some() {
            game.force(driver, "Use16bit", "False");
        }
        let hertz = wish.display.and_then(|display| display.hertz);
        if let Some(hertz) = hertz.filter(|_| game.value(driver, "DesiredRefreshRate").is_some()) {
            game.set(driver, "DesiredRefreshRate", &hertz.to_string(), Some("60"));
        }
    }
}

/// The switch of Tournament Team Mod for its glowing red and blue players.
const BRIGHT_SKINS: &str = "bServersideEnableBrightSkins";

/// The package of Tournament Team Mod, if it is laid into the game. Its name
/// holds its version.
fn team_mod(place: &Place) -> Option<String> {
    fs::read_dir(place.executable.parent()?)
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|name| {
            let lower = name.to_ascii_lowercase();
            (lower.starts_with("ttm2003") && lower.ends_with(".u"))
                .then(|| name[..name.len() - 2].to_owned())
        })
        .max()
}

/// The menus of Unreal Tournament 2004 as its translations describe them.
/// Those lie in the program, which on a Mac is sealed; but the game reads
/// one from the folder with its data first. Their fonts, one for each screen
/// up to 1600 wide, are named anew for larger ones. No server asks for them.
fn lay_menus_2004(place: &Place, height: u32) -> io::Result<()> {
    const TRANSLATIONS: &str = "SystemLocalized";
    const MENUS: &str = "GUI2K4";
    let Some(above) = place.executable.parent().and_then(Path::parent) else {
        return Ok(());
    };
    // On Windows and Linux they lie open in the folder of the game, and are
    // read there alone.
    let open = above.join(TRANSLATIONS);
    if open.is_dir() {
        for language in fs::read_dir(open)?.flatten() {
            let file = language.path().join(MENUS);
            lay_menus_there(&file.with_extension(language.file_name()), height)?;
        }
        return Ok(());
    }
    // The folder of the program holds the bundle, and the bundle the program
    // two folders deep.
    let from = above.join("Resources").join(TRANSLATIONS);
    if !from.is_dir() {
        return Ok(());
    }
    for language in fs::read_dir(from)?.flatten() {
        let name = language.file_name();
        let file = Path::new(&name).join(MENUS).with_extension(&name);
        let own = place.data_dir.join(TRANSLATIONS).join(&file);
        let Ok((text, encoding)) =
            screen::read(&language.path().join(file.file_name().unwrap_or_default()))
        else {
            continue;
        };
        let new = menus_2004(&text, height);
        // What Deck16 wrote is noted beside it. Anything else there is the
        // user's, and stays.
        let note = own.with_extension("deck16");
        let now = fs::read(&own).ok();
        let ours = |bytes: &Vec<u8>| {
            fs::read_to_string(&note).is_ok_and(|noted| noted == crate::online::hash(bytes))
        };
        if now.as_ref().is_some_and(|bytes| !ours(bytes)) {
            continue;
        }
        if new == text {
            // The game's own do.
            if now.is_some() {
                fs::remove_file(own)?;
                fs::remove_file(note)?;
            }
        } else if screen::read(&own).map_or(true, |(now, _)| now != new) {
            fs::create_dir_all(own.parent().unwrap_or(&own))?;
            // The note first: a file without one would count as the user's.
            fs::write(note, crate::online::hash(&screen::encode(&new, encoding)))?;
            screen::write_as_is(&own, &new, encoding)?;
        }
    }
    Ok(())
}

/// The same in the file of the game itself. The game's own is kept beside it
/// for as long as ours is there.
fn lay_menus_there(file: &Path, height: u32) -> io::Result<()> {
    let kept = file.with_extension("deck16-own");
    let note = file.with_extension("deck16");
    let Ok(now) = fs::read(file) else {
        return Ok(());
    };
    // A patch may have laid a new one since. That one counts then.
    let ours = kept.is_file()
        && fs::read_to_string(&note).is_ok_and(|noted| noted == crate::online::hash(&now));
    let (text, encoding) = screen::read(if ours { &kept } else { file })?;
    let new = menus_2004(&text, height);
    if new == text {
        if ours {
            fs::rename(&kept, file)?;
        }
        for left in [&kept, &note] {
            if left.is_file() {
                fs::remove_file(left)?;
            }
        }
        return Ok(());
    }
    let new = screen::encode(&new, encoding);
    if new == now {
        return Ok(());
    }
    // In this order nothing is lost whenever it ends: what the note does not
    // know counts as the game's, and its fonts are named from their sizes.
    if !ours {
        screen::replace(&kept, &now)?;
    }
    fs::write(&note, crate::online::hash(&new))?;
    screen::replace(file, &new)
}

/// The same text with the fonts for a screen this high.
fn menus_2004(text: &str, height: u32) -> String {
    /// The height the largest of the usual fonts were chosen for.
    const MADE_FOR: u32 = 1200;
    /// The sizes there are: every even one.
    const SIZES: std::ops::RangeInclusive<u32> = 8..=34;
    const FAMILY: &str = "2K4Fonts.Verdana";
    /// What some of the lists name for the narrowest screens.
    const SMALLEST: &str = "2K4Fonts.FontSmallText";
    if height <= MADE_FOR {
        return text.to_owned();
    }
    let mut section = "";
    let mut new = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let said = line.trim_end();
        if let Some(name) = said.strip_prefix('[') {
            section = name.trim_end_matches(']');
        }
        // One for each width of the screen, the last for the widest. The
        // list of the main menu begins with a font of another family, which
        // the game stretches itself: that one stays.
        let names: Vec<&str> = said
            .strip_prefix("FontArrayNames=(")
            .filter(|_| section.starts_with("fntUT2"))
            .map(|list| list.trim_end_matches(')').split(',').collect())
            .unwrap_or_default();
        let size_of = |name: &&str| {
            let name = name.trim_matches('"');
            match name.strip_prefix(FAMILY) {
                Some(size) => size.parse::<u32>().ok(),
                None => (name == SMALLEST).then_some(0),
            }
        };
        let largest = names
            .iter()
            .map(size_of)
            .collect::<Option<Vec<u32>>>()
            .and_then(|sizes| sizes.last().copied())
            .filter(|usual| *usual > 0);
        match largest {
            Some(usual) => {
                // The bar of a window has a fixed height. So has the one
                // above a box, 22 pixels: its letters stand whole in it up
                // to 18, at 20 they lose what hangs below the line, and
                // larger ones are cut through. The lists of maps and of
                // mutators are written in that font as well.
                let most = if section.eq_ignore_ascii_case("fntUT2k4Default") {
                    14
                } else if section.eq_ignore_ascii_case("fntUT2k4Small") {
                    18
                } else {
                    *SIZES.end()
                };
                let size =
                    (usual * height / MADE_FOR / 2 * 2).clamp(*SIZES.start(), most.max(usual));
                // As many as before: the game counts them off by the width.
                let all = vec![format!("\"{FAMILY}{size}\""); names.len()];
                new.push_str(&format!("FontArrayNames=({})", all.join(",")));
                new.push_str(&line[said.len()..]);
            }
            None => new.push_str(line),
        }
    }
    new
}

/// Names the fonts for a screen this wide, or the game's own for one it
/// knows. A list that is not of these fonts stays.
fn lay_fonts(file: &Path, width: u32) -> io::Result<()> {
    let (text, encoding) = screen::read(file)?;
    let mut section = "";
    let mut new = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let said = line.trim_end();
        if let Some(name) = said.strip_prefix('[') {
            section = name.trim_end_matches(']');
        }
        match fonts(section, said, width) {
            Some(list) => {
                new.push_str(&list);
                new.push_str(&line[said.len()..]);
            }
            None => new.push_str(line),
        }
    }
    if new != text {
        screen::write_as_is(file, &new, encoding)?;
    }
    Ok(())
}

/// The line that names the fonts for a screen this wide, in place of one
/// that names some already: of a class, or of what the menus made of it.
fn fonts(section: &str, line: &str, width: u32) -> Option<String> {
    /// Both families come in these sizes.
    const THERE: [u32; 8] = [11, 12, 14, 17, 21, 24, 29, 37];
    const FROM: &str = "UT2003Fonts.Font";
    let (key, value) = line.split_once('=')?;
    if SAYS.contains(&(section, key)) {
        let larger = [29, 37].map(|size| format!("\"{FROM}Eurostile{size}\""));
        let known = value == SAYS_IN || larger.iter().any(|larger| larger == value);
        let name = match width {
            _ if width <= MENUS_MADE_FOR => SAYS_IN,
            _ if width <= 2800 => &larger[0],
            _ => &larger[1],
        };
        return known.then(|| format!("{key}={name}"));
    }
    let one = key.strip_suffix("FontArrayNames")?;
    let (class, family, usual, all) = FONTS.iter().find(|(class, ..)| {
        (one.is_empty() && section == *class)
            || (section == "GUIController"
                && one
                    .strip_prefix("GUI")
                    .and_then(|one| one.strip_suffix('.'))
                    == class.strip_prefix("UT2"))
    })?;
    let ours = |name: &str| {
        name.trim_matches(['(', ')', '"'])
            .strip_prefix(FROM)
            .is_some_and(|name| {
                let family = name.trim_end_matches(|c: char| c.is_ascii_digit());
                matches!(family, "Neuzeit" | "Eurostile" | "SmallText")
            })
    };
    if !value.split(',').all(ours) {
        return None;
    }
    // The place for a heading has a fixed height; more would be cut off.
    let width = match *class {
        "UT2HeaderFont" => width.min(2400),
        _ => width,
    };
    let wanted = usual * width / MENUS_MADE_FOR;
    let larger = THERE
        .into_iter()
        .min_by_key(|there| there.abs_diff(wanted))
        .filter(|there| width > MENUS_MADE_FOR && there > usual)
        .map(|size| format!("{family}{size}"));
    let names: Vec<String> = all
        .split(' ')
        .map(|name| format!("\"{FROM}{}\"", larger.as_deref().unwrap_or(name)))
        .collect();
    Some(format!("{key}=({})", names.join(",")))
}

/// How much larger, in quarters: there are ready made fonts for every one
/// from 1 to 3.
fn menu_scale(height: u32, most: f64) -> f64 {
    (f64::from(height) / 540.0 * 4.0)
        .round()
        .clamp(4.0, most * 4.0)
        / 4.0
}

/// What macOS calls the button in a place.
fn name_of(control: Control) -> &'static str {
    match control {
        Control::South => "Button A",
        Control::East => "Button B",
        Control::West => "Button X",
        Control::North => "Button Y",
        Control::LeftShoulder => "Left Shoulder",
        Control::RightShoulder => "Right Shoulder",
        Control::LeftTrigger => "Left Trigger",
        Control::RightTrigger => "Right Trigger",
        Control::Back => "Button Options",
        Control::Start => "Button Menu",
        Control::LeftStick => "Left Thumbstick Button",
        Control::RightStick => "Right Thumbstick Button",
        Control::DpadUp => "Direction Pad Up",
        Control::DpadDown => "Direction Pad Down",
        Control::DpadLeft => "Direction Pad Left",
        Control::DpadRight => "Direction Pad Right",
    }
}

/// The buttons `packaging/linux/pads.c` makes of every controller, in its
/// order.
const LINUX_BUTTONS: [Control; 16] = [
    Control::South,
    Control::East,
    Control::West,
    Control::North,
    Control::Back,
    Control::Start,
    Control::LeftStick,
    Control::RightStick,
    Control::LeftShoulder,
    Control::RightShoulder,
    Control::DpadUp,
    Control::DpadDown,
    Control::DpadLeft,
    Control::DpadRight,
    Control::LeftTrigger,
    Control::RightTrigger,
];

/// The names of those buttons.
pub fn linux_buttons() -> Vec<String> {
    LINUX_BUTTONS
        .map(|control| name_of(control).to_owned())
        .into()
}

/// The buttons of a controller in the order SDL counts them: by their names,
/// without the sides of the sticks and of the touchpad.
pub fn button_names(all: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut names: Vec<String> = all
        .into_iter()
        .filter(|name| {
            ["Button ", "Direction Pad ", "Paddle "]
                .iter()
                .any(|start| name.starts_with(start))
                || [
                    " Shoulder",
                    " Trigger",
                    " Thumbstick Button",
                    "Touchpad Button",
                ]
                .iter()
                .any(|end| name.ends_with(end))
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Whether macOS names the buttons of such a controller by what is printed on
/// them. Nintendo has A and B, and X and Y, the other way round than Xbox.
/// Controllers of other makers say the same in their mode for the Switch.
pub fn is_labelled_like_nintendo(category: &str) -> bool {
    ["Switch Pro Controller", "Nintendo Switch Joy-Con (L/R)"].contains(&category)
}

/// The names as they would be on an Xbox controller, so that each place has
/// the same one everywhere. The order stays: the games count by it.
pub fn named_by_place(category: &str, names: Vec<String>) -> Vec<String> {
    if !is_labelled_like_nintendo(category) {
        return names;
    }
    let other = |name: String| match name.as_str() {
        "Button A" => "Button B".to_owned(),
        "Button B" => "Button A".to_owned(),
        "Button X" => "Button Y".to_owned(),
        "Button Y" => "Button X".to_owned(),
        _ => name,
    };
    names.into_iter().map(other).collect()
}

/// The name of a button in the settings of the game. Unreal Tournament reads
/// sixteen, the newer one knows two more by the numbers of their keys.
fn key_of(game: &str, index: usize) -> Option<String> {
    match index {
        0..=15 => Some(format!("Joy{}", index + 1)),
        16 if game == "ut2004" => Some("UnknownD8".into()),
        17 if game == "ut2004" => Some("UnknownD9".into()),
        _ => None,
    }
}

type Doing = (Control, &'static str);

/// Neither game does anything with the seventeenth button and those after it.
/// On some controllers that is the right trigger. It then changes places with
/// one that has nothing to do.
pub(crate) fn within_reach(buttons: &[String]) -> Option<(usize, usize)> {
    const REACH: usize = 16;
    let has_work = |name: &String| {
        UT2004
            .iter()
            .any(|(control, _)| name_of(*control) == name.as_str())
    };
    let far = (REACH..buttons.len()).find(|index| has_work(&buttons[*index]))?;
    let idle = buttons
        .iter()
        .take(REACH)
        .position(|name| !has_work(name))?;
    Some((idle, far))
}

/// What a button does. The right trigger comes last of nearly all, after the
/// sixteen Unreal Tournament reads, so there the shoulders fire.
const UT99: [Doing; 15] = [
    (Control::RightTrigger, "Fire"),
    (Control::RightShoulder, "Fire"),
    (Control::LeftTrigger, "AltFire"),
    (Control::LeftShoulder, "AltFire"),
    (Control::South, "Jump"),
    (Control::East, "Duck"),
    (Control::West, "InventoryActivate"),
    (Control::North, "SwitchToBestWeapon"),
    (Control::DpadLeft, "PrevWeapon"),
    (Control::DpadRight, "NextWeapon"),
    (Control::DpadUp, "GetWeapon BotPack.Translocator"),
    (Control::DpadDown, "ThrowWeapon"),
    (Control::Back, "ShowScores"),
    (Control::RightStick, "SwitchToBestWeapon"),
    // "ShowMenu" from a controller only stops the game.
    (Control::Start, "MenuCmd 0 99"),
];

const UT2004: [Doing; 15] = [
    (Control::RightTrigger, "Fire"),
    (Control::LeftTrigger, "AltFire"),
    (Control::RightShoulder, "NextWeapon"),
    (Control::LeftShoulder, "PrevWeapon"),
    (Control::South, "Jump"),
    (Control::East, "Duck"),
    (Control::West, "Use"),
    (Control::North, "SwitchToBestWeapon"),
    (Control::DpadLeft, "PrevWeapon"),
    (Control::DpadRight, "NextWeapon"),
    (Control::DpadUp, "SwitchWeapon 10"),
    (Control::DpadDown, "ThrowWeapon"),
    (Control::Back, "ShowScores"),
    (Control::RightStick, "SwitchToBestWeapon"),
    (Control::Start, "ShowMenu"),
];

/// The sticks, in the order of their axes: left, the left trigger, right,
/// the right trigger. Forward is up on all of them. All the way to the side
/// a stick turns once around in about a second and a half.
///
/// Both games add what a stick says once for every picture, like the way of
/// a mouse. The speeds are for sixty pictures a second, and
/// packaging/mac/pads.m sees to it that more of them do not make it faster.
fn axes(game: &str, profile: &Profile) -> [(&'static str, String); 6] {
    let speed = |full: f64| full * f64::from(profile.look_speed()) / 100.0;
    // The newer one turns four times as far for the same.
    let (turn, look) = if game == "ut99" {
        (1060.0, 660.0)
    } else {
        (254.0, 158.0)
    };
    let way = if profile.invert_look { -1.0 } else { 1.0 };
    [
        ("JoyX", "Axis aStrafe Speed=1000.0".to_owned()),
        ("JoyY", "Axis aBaseY Speed=1000.0".to_owned()),
        ("JoyZ", String::new()),
        ("JoyR", format!("Axis aBaseX Speed={:.1}", speed(turn))),
        (
            "JoyU",
            format!("Axis aLookUp Speed={:.1}", speed(look) * way),
        ),
        ("JoyV", String::new()),
    ]
}

/// The key a button of a controller is for the games on Windows. They see
/// every controller the way Windows showed joysticks when they were made: ten
/// buttons, a cross and five axes. Both triggers share one of the axes and
/// are no buttons at all, so `hand.exe` presses a key for each of them that
/// no keyboard has any more.
fn windows_key(control: Control) -> &'static str {
    match control {
        Control::South => "Joy1",
        Control::East => "Joy2",
        Control::West => "Joy3",
        Control::North => "Joy4",
        Control::LeftShoulder => "Joy5",
        Control::RightShoulder => "Joy6",
        Control::Back => "Joy7",
        Control::Start => "Joy8",
        Control::LeftStick => "Joy9",
        Control::RightStick => "Joy10",
        Control::DpadUp => "JoyPovUp",
        Control::DpadDown => "JoyPovDown",
        Control::DpadLeft => "JoyPovLeft",
        Control::DpadRight => "JoyPovRight",
        Control::LeftTrigger => "F23",
        Control::RightTrigger => "F24",
    }
}

/// The keys and what they do on Windows. The right stick is turned with one
/// axis more than on a Mac.
fn windows_bindings(game: &str, profile: &Profile) -> Vec<(String, String)> {
    let doings = if game == "ut99" { UT99 } else { UT2004 };
    let mut keys: Vec<(String, String)> = (1..=16)
        .map(|number| format!("Joy{number}"))
        .chain(["Up", "Down", "Left", "Right"].map(|way| format!("JoyPov{way}")))
        .chain(["F23", "F24"].map(str::to_owned))
        .map(|key| (key, String::new()))
        .collect();
    for (wanted, command) in doings {
        let key = windows_key(profile.pressed_for(wanted));
        if let Some(entry) = keys.iter_mut().find(|(name, _)| *name == key) {
            entry.1 = command.to_owned();
        }
    }
    let speed = |full: f64| full * f64::from(profile.look_speed()) / 100.0;
    let way = if profile.invert_look { 1.0 } else { -1.0 };
    let axes = if game == "ut99" {
        vec![
            ("JoyX", "Axis aStrafe Speed=2.0".to_owned()),
            ("JoyY", "Axis aBaseY Speed=2.0".to_owned()),
            ("JoyZ", String::new()),
            // For every picture it shows this game turns by the same, so the
            // more of them the faster. See [`turning`].
            ("JoyU", String::new()),
            ("JoyR", String::new()),
            ("JoyV", String::new()),
        ]
    } else {
        // This one asks DirectInput, which has the axes in another order. An
        // axis a controller has not got counts as pushed all the way, so none
        // of those may do anything. Up is less than down.
        vec![
            (
                "JoyX",
                "Axis aStrafe SpeedBase=600.0 DeadZone=0.1".to_owned(),
            ),
            (
                "JoyY",
                "Axis aBaseY SpeedBase=600.0 DeadZone=0.1 Invert=-1".to_owned(),
            ),
            ("JoyZ", String::new()),
            (
                "JoyR",
                format!("Axis aTurn SpeedBase={:.1} DeadZone=0.1", speed(60.0)),
            ),
            (
                "JoyU",
                format!(
                    "Axis aLookUp SpeedBase={:.1} DeadZone=0.1 Invert={way}",
                    speed(41.0)
                ),
            ),
            ("JoyV", String::new()),
            ("JoySlider1", String::new()),
            ("JoySlider2", String::new()),
        ]
    };
    keys.extend(
        axes.into_iter()
            .map(|(key, command)| (key.to_owned(), command)),
    );
    keys
}

/// How far the mouse would have to go in a second, to the side and down, for
/// what the right stick does all the way: on Windows Unreal Tournament is
/// turned by `hand.exe`, as evenly as by a mouse. Nothing for the other
/// games, and nothing where somebody has set up the sticks in the game.
pub fn turning(place: &Place, game: &str, profile: &Profile) -> Option<(i32, i32)> {
    if game != "ut99" {
        return None;
    }
    let own = place.settings.as_deref()?;
    let (settings, _) = screen::read(own).ok()?;
    let (user, _) = screen::read(&own.with_file_name(USER)).ok()?;
    let on = value_of(&settings, WINDOWS_CLIENT, "UseJoystick")?;
    let free = |key| value_of(&user, INPUT, key).is_none_or(str::is_empty);
    if !on.eq_ignore_ascii_case("True") || !free("JoyU") || !free("JoyR") {
        return None;
    }
    let (across, down) = fine::counts_in_a_degree(game, &user)?;
    let speed = f64::from(profile.look_speed()) / 100.0;
    let way = if profile.invert_look { -1.0 } else { 1.0 };
    let whole = |counts: f64| counts.round().clamp(-60_000.0, 60_000.0) as i32;
    Some((
        whole(240.0 * speed * across),
        whole(150.0 * speed * down * way),
    ))
}

/// The keys and what they do, for the controller in the hand.
fn bindings(game: &str, profile: &Profile, buttons: &[String]) -> Vec<(String, String)> {
    let doings = if game == "ut99" { UT99 } else { UT2004 };
    let mut keys: Vec<(String, String)> = (0..18)
        .filter_map(|index| Some((key_of(game, index)?, String::new())))
        .collect();
    for (wanted, command) in doings {
        let name = name_of(profile.pressed_for(wanted));
        let key = buttons
            .iter()
            .position(|button| button == name)
            .and_then(|index| key_of(game, index));
        if let Some(entry) = key.and_then(|key| keys.iter_mut().find(|(name, _)| *name == key)) {
            entry.1 = command.to_owned();
        }
    }
    keys.extend(axes(game, profile).map(|(key, command)| (key.to_owned(), command)));
    keys
}

/// "Reset" in the menu of the games lays their own keys over the ones in use,
/// and the controller would be as it was in 1999. In the copy they are
/// started from, see [`crate::early_pads`], what they come with is therefore
/// Deck16's controller beside their own keys. Never called with the
/// application of the user.
pub(crate) fn lay_defaults(
    copy: &Place,
    original: &Place,
    game: &str,
    profile: &Profile,
    pad: &[String],
) -> io::Result<()> {
    let Some((target, source)) = both_defaults(copy, original) else {
        return Ok(());
    };
    let (mut text, encoding) = screen::read(&source)?;
    for (key, command) in bindings(game, profile, pad) {
        text = with_added(&text, INPUT, &key, &command);
    }
    let same = screen::read(&target).is_ok_and(|(now, _)| now == text);
    if same {
        return Ok(());
    }
    screen::write_as_is(&target, &text, encoding)
}

/// The copy is started without a controller: what the game comes with is its
/// own again, and "Reset" brings back no controller of an earlier start. The
/// file is taken as it is, with the seal it has in the game.
pub(crate) fn own_defaults(copy: &Place, original: &Place) -> io::Result<()> {
    let Some((target, source)) = both_defaults(copy, original) else {
        return Ok(());
    };
    if fs::read(&target)? == fs::read(&source)? {
        return Ok(());
    }
    let temporary = target.with_extension("ini.new");
    #[cfg(windows)]
    fs::copy(&source, &temporary)?;
    #[cfg(not(windows))]
    {
        let status = Command::new("/bin/cp")
            .arg("-p")
            .args([&source, &temporary])
            .stdin(Stdio::null())
            .status()?;
        if !status.success() {
            let _ = fs::remove_file(&temporary);
            return Err(io::Error::other("the defaults cannot be copied"));
        }
    }
    crate::patient::rename(&temporary, &target)
}

/// The keys the game comes with, in the copy and in the game itself. Nothing
/// if there is no copy.
fn both_defaults(copy: &Place, original: &Place) -> Option<(PathBuf, PathBuf)> {
    let find = |place: &Place| {
        let file = screen::defaults(place, place.settings.as_deref()?)?;
        Some(file.with_file_name("DefUser.ini")).filter(|file| file.is_file())
    };
    Some((find(copy)?, find(original)?)).filter(|(target, source)| target != source)
}

/// The controller beside mouse and keyboard: the games read all three at any
/// time.
fn lay_pad(game: &mut File, user: &mut File, wish: &Wish) {
    let windows = wish.os == Os::Windows;
    let client = if windows { WINDOWS_CLIENT } else { CLIENT };
    let switch = "UseJoystick";
    let on = game
        .value(client, switch)
        .is_some_and(|value| value.eq_ignore_ascii_case("True"));
    let ours = game.is_ours(client, switch);
    if on && !ours {
        // Somebody has set it up in the game.
        return;
    }
    let Some(buttons) = wish.pad else {
        if ours {
            game.force(client, switch, "False");
        }
        return;
    };
    game.set(client, switch, "True", Some("False"));
    if windows {
        // Sticks do not come back to the very middle.
        if wish.game == "ut99" {
            game.set(client, "DeadZoneXYZ", "True", Some("True"));
            game.set(client, "DeadZoneRUV", "True", Some("False"));
        }
        for (key, command) in windows_bindings(wish.game, wish.profile) {
            user.set(INPUT, &key, &command, Some(""));
        }
        return;
    }
    let buttons = crate::early_pads::seen(buttons);
    for (key, command) in bindings(wish.game, wish.profile, &buttons) {
        user.set(INPUT, &key, &command, Some(""));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DualShock 4, as macOS names its buttons.
    const DUALSHOCK: [&str; 18] = [
        "Button A",
        "Button B",
        "Button Home",
        "Button Menu",
        "Button Options",
        "Button X",
        "Button Y",
        "Direction Pad Down",
        "Direction Pad Left",
        "Direction Pad Right",
        "Direction Pad Up",
        "Left Shoulder",
        "Left Thumbstick Button",
        "Left Trigger",
        "Right Shoulder",
        "Right Thumbstick Button",
        "Right Trigger",
        "Touchpad Button",
    ];

    fn dualshock() -> Vec<String> {
        DUALSHOCK.map(str::to_owned).into()
    }

    fn place(directory: &Path, program: &str) -> Place {
        let system = directory.join("System");
        fs::create_dir_all(&system).unwrap();
        fs::write(
            system.join("Default.ini"),
            "[SDLDrv.SDLClient]\nUseJoystick=False\nStartupFullscreen=True\nFullscreenViewportX=1024\nFullscreenViewportY=768\n",
        )
        .unwrap();
        fs::write(
            system.join("DefUser.ini"),
            "[Engine.Input]\nJoy1=Fire\nJoy2=Jump\nJoyX=Axis astrafe speed=2\nJoyV=Axis aLookUp speed=-3\n",
        )
        .unwrap();
        let settings = system.join(format!("{program}.ini"));
        fs::copy(system.join("Default.ini"), &settings).unwrap();
        fs::copy(system.join("DefUser.ini"), system.join(USER)).unwrap();
        Place {
            install_dir: directory.into(),
            data_dir: directory.into(),
            executable: system.join(program),
            settings: Some(settings),
        }
    }

    fn wish<'a>(game: &'a str, profile: &'a Profile, pad: Option<&'a [String]>) -> Wish<'a> {
        Wish {
            game,
            os: Os::Macos,
            remastered: false,
            large: true,
            screen: Some(Screen::Fullscreen),
            display: Some(Display {
                size: (3456, 2234),
                sharp: true,
                camera: 0,
                hertz: None,
                origin: None,
            }),
            profile,
            pad,
        }
    }

    fn at(place: &Place, file: &str, section: &str, key: &str) -> String {
        let path = place.settings.as_ref().unwrap().with_file_name(file);
        let text = fs::read_to_string(path).unwrap();
        value_of(&text, section, key).unwrap_or("-").to_owned()
    }

    #[test]
    fn the_menus_of_2004_grow_with_the_screen() {
        let main = "[fntUT2k4MainMenu]\r\nFontArrayNames=(\"2K4Fonts.Impact32\",\"2K4Fonts.Verdana24\")\r\n";
        let text = format!(
            "[fntUT2k4Default]\r\nFontArrayNames=(\"2K4Fonts.Verdana10\")\r\n\
            [fntUT2k4MidGame]\r\nFontArrayNames=(\"UT2003Fonts.FontEurostile17\")\r\n{main}\
            [fntUT2k4Small]\r\nFontArrayNames=(\"2K4Fonts.FontSmallText\",\"2K4Fonts.Verdana14\")\r\n\
            [fntUT2k4Menu]\r\nFontArrayNames=(\"2K4Fonts.Verdana8\",\"2K4Fonts.Verdana16\")\r\n"
        );
        assert_eq!(menus_2004(&text, 1080), text);
        let large = menus_2004(&text, 2160);
        // One for every width the game asks for, as before.
        assert!(large.contains(
            "[fntUT2k4Menu]\r\nFontArrayNames=(\"2K4Fonts.Verdana28\",\"2K4Fonts.Verdana28\")\r\n"
        ));
        // The headings of the boxes stand in a bar of a fixed height.
        assert!(large.contains(
            "[fntUT2k4Small]\r\nFontArrayNames=(\"2K4Fonts.Verdana18\",\"2K4Fonts.Verdana18\")\r\n"
        ));
        assert!(large.contains("(\"2K4Fonts.Verdana14\")") && large.contains("FontEurostile17"));
        // The game stretches the main menu itself.
        assert!(large.contains(main));
    }

    #[test]
    fn menus_the_user_translated_stay() {
        let dir = tempfile::tempdir().unwrap();
        // As the catalog lays it out: the folder with the programs, and the
        // program in its bundle.
        let place = Place {
            executable: dir.path().join("UT2004.app/Contents/MacOS/UT2004"),
            install_dir: dir.path().to_owned(),
            data_dir: dir.path().join("data"),
            ..place(dir.path(), "UT2004")
        };
        let inside = dir
            .path()
            .join("UT2004.app/Contents/Resources/SystemLocalized/int");
        fs::create_dir_all(&inside).unwrap();
        let text = "[fntUT2k4Small]\r\nFontArrayNames=(\"2K4Fonts.FontSmallText\",\"2K4Fonts.Verdana14\")\r\n";
        fs::write(inside.join("GUI2K4.int"), text).unwrap();
        let own = place.data_dir.join("SystemLocalized/int/GUI2K4.int");
        // Ours comes and goes with the screen.
        lay_menus_2004(&place, 2160).unwrap();
        assert!(fs::read_to_string(&own).unwrap().contains("Verdana18"));
        lay_menus_2004(&place, 1440).unwrap();
        lay_menus_2004(&place, 0).unwrap();
        assert!(!own.exists());
        assert_eq!(fs::read_dir(own.parent().unwrap()).unwrap().count(), 0);
        // Theirs stays, whatever the screen.
        fs::write(&own, "[Mine]\r\n").unwrap();
        for height in [2160, 0] {
            lay_menus_2004(&place, height).unwrap();
            assert_eq!(fs::read_to_string(&own).unwrap(), "[Mine]\r\n");
        }
    }

    #[test]
    fn menus_that_lie_open_come_back_as_they_were() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place {
            executable: dir.path().join("System/UT2004.exe"),
            ..place(dir.path(), "UT2004")
        };
        let language = dir.path().join("SystemLocalized/int");
        fs::create_dir_all(&language).unwrap();
        let file = language.join("GUI2K4.int");
        let text = |last| {
            format!("[fntUT2k4Menu]\r\nFontArrayNames=(\"2K4Fonts.Verdana8\",\"2K4Fonts.Verdana{last}\")\r\n")
        };
        let now = || fs::read_to_string(&file).unwrap();
        let alone = || fs::read_dir(&language).unwrap().count() == 1;
        fs::write(&file, text(16)).unwrap();
        lay_menus_2004(&place, 1080).unwrap();
        assert!(now() == text(16) && alone());
        // Named from the game's own each time, never from ours.
        for (height, size) in [(1440, 18), (2160, 28), (2160, 28), (1440, 18)] {
            lay_menus_2004(&place, height).unwrap();
            assert!(
                now().contains(&format!("(\"2K4Fonts.Verdana{size}\",")),
                "{}",
                now()
            );
        }
        lay_menus_2004(&place, 0).unwrap();
        assert!(now() == text(16) && alone());
        // A patch lays a new one over ours.
        lay_menus_2004(&place, 2160).unwrap();
        fs::write(&file, text(20)).unwrap();
        lay_menus_2004(&place, 1440).unwrap();
        assert!(now().contains("Verdana24"));
        lay_menus_2004(&place, 1080).unwrap();
        assert!(now() == text(20) && alone());
    }

    #[test]
    fn the_buttons_are_counted_by_their_names() {
        let all = DUALSHOCK
            .iter()
            .rev()
            .chain(&["Left Thumbstick Up", "Touchpad 1 Left"])
            .map(|name| (*name).to_owned());
        assert_eq!(button_names(all), dualshock());
    }

    #[test]
    fn unreal_tournament_gets_one_screen_large_menus_and_the_controller() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path(), "UnrealTournament");
        let (profile, pad) = (Profile::default(), dualshock());
        let arguments = prepare(&place, &wish("ut99", &profile, Some(&pad))).unwrap();
        assert_eq!(arguments, ["-exec=deck16-start.txt"]);
        let game = |key| at(&place, "UnrealTournament.ini", CLIENT, key);
        assert_eq!(game("StartupFullscreen"), "False");
        assert_eq!(game("FullscreenViewportX"), "1728");
        assert_eq!(game("FullscreenViewportY"), "1117");
        assert_eq!(game("UseJoystick"), "True");
        let root = |key| at(&place, "UnrealTournament.ini", "UMenu.UMenuRootWindow", key);
        assert_eq!(root("ConfiguredGUIScale"), "3.000000");
        assert_eq!(root("AutoGUIScale"), "False");
        let key = |key| at(&place, USER, INPUT, key);
        assert_eq!(key("Joy1"), "Jump");
        assert_eq!(key("Joy15"), "Fire");
        assert_eq!(key("Joy12"), "AltFire");
        assert_eq!(key("JoyV"), "");
        // The seventeenth button is none for this game.
        assert_eq!(key("UnknownD8"), "-");
    }

    #[test]
    fn the_view_reaches_to_the_sides_of_a_wide_screen() {
        let profile = Profile::default();
        let pawn = "Engine.PlayerPawn";
        let controller = "Engine.PlayerController";
        let wide = crate::style::wide_angle(3456, 2234);
        for (game, name, section, key, expected) in [
            ("ut99", "UnrealTournament", pawn, "DesiredFOV", wide),
            ("unreal", "Unreal", pawn, "MainFOV", wide),
            ("unreal2", "Unreal2", controller, "DesiredFOV", wide),
            ("unreal2", "U2XMP", controller, "DesiredFOV", wide),
            (
                "ut2003",
                "UT2003",
                controller,
                "DesiredFOV",
                wide.min(100.0),
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let place = place(dir.path(), name);
            let user = dir.path().join("System").join(USER);
            let usual = if matches!(name, "UT2003" | "U2XMP") {
                "85"
            } else {
                "90"
            };
            let lines = format!("[{section}]\n{key}={usual}.000000\n");
            fs::write(&user, &lines).unwrap();
            fs::write(user.with_file_name("DefUser.ini"), &lines).unwrap();
            prepare(&place, &wish(game, &profile, None)).unwrap();
            let now = || at(&place, USER, section, key).parse::<f64>().unwrap();
            assert!((now() - expected).abs() < 0.001, "{game}: {}", now());
            // What the user has chosen in the game stays.
            fs::write(&user, format!("[{section}]\n{key}=95.000000\n")).unwrap();
            prepare(&place, &wish(game, &profile, None)).unwrap();
            assert_eq!(now(), 95.0, "{game}");
        }
    }

    #[test]
    fn xmp_gets_a_key_and_a_pace_to_record_with() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path(), "U2XMP");
        let system = dir.path().join("System");
        let profile = Profile::default();
        let wish = wish("unreal2", &profile, None);
        let (user, game) = (system.join(USER), system.join("U2XMP.ini"));
        let keys = "[Engine.Input]\r\nB=\r\nN=\r\nX=\r\nLeftMouse=Fire\r\n";
        let pace = ["NetServerMaxTickRate", "LanServerMaxTickRate"];
        let recorder = |pace: &str| {
            format!(
                "[{RECORDER}]\r\nNetServerMaxTickRate={pace}\r\nLanServerMaxTickRate={pace}\r\n"
            )
        };
        fs::write(&user, keys).unwrap();
        fs::write(&game, recorder("30")).unwrap();
        let key = |key: &str| at(&place, USER, INPUT, key);

        prepare(&place, &wish).unwrap();
        assert_eq!(
            (key("N"), key("B"), key("LeftMouse")),
            ("demorec".into(), String::new(), "Fire".into())
        );
        for key in pace {
            assert_eq!(at(&place, "U2XMP.ini", RECORDER, key), "90", "{key}");
        }
        // Once is enough: the next start lays no second key.
        prepare(&place, &wish).unwrap();
        assert_eq!(
            (key("N"), key("B"), key("X")),
            ("demorec".into(), String::new(), String::new())
        );

        // What the player put on the key since counts, and the next takes it.
        let own = user.with_file_name("MyUser.ini");
        fs::write(&own, "[Engine.Input]\r\nN=Jump\r\n").unwrap();
        prepare(&place, &wish).unwrap();
        assert_eq!(key("B"), "demorec");
        assert_eq!(
            fs::read_to_string(&own).unwrap(),
            "[Engine.Input]\r\nN=Jump\r\n"
        );
        // A key of theirs that records is the one, and none is laid.
        fs::write(&user, keys).unwrap();
        fs::write(&own, "[Engine.Input]\r\nF12=demorec\r\n").unwrap();
        prepare(&place, &wish).unwrap();
        assert_eq!(
            (key("N"), key("B"), key("X")),
            (String::new(), String::new(), String::new())
        );
        // A pace of their own stays as well.
        fs::write(&game, recorder("60")).unwrap();
        prepare(&place, &wish).unwrap();
        for key in pace {
            assert_eq!(at(&place, "U2XMP.ini", RECORDER, key), "60", "{key}");
        }

        // The game played alone cannot record, and is given neither.
        let dir = tempfile::tempdir().unwrap();
        let place = self::place(dir.path(), "Unreal2");
        let system = dir.path().join("System");
        fs::write(system.join(USER), keys).unwrap();
        fs::write(system.join("Unreal2.ini"), recorder("30")).unwrap();
        prepare(&place, &wish).unwrap();
        assert_eq!(at(&place, USER, INPUT, "N"), "");
        assert_eq!(at(&place, "Unreal2.ini", RECORDER, pace[0]), "30");
    }

    #[test]
    fn servers_with_a_display_of_their_own_find_the_fonts() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path(), "UnrealTournament");
        let profile = Profile::default();
        let small = Wish {
            large: false,
            ..wish("ut99", &profile, None)
        };
        let hud = "Botpack.ChallengeHUD";
        let fonts = || at(&place, USER, hud, "FontInfoClass");
        prepare(&place, &small).unwrap();
        assert_eq!(fonts(), "Botpack.FontInfo");
        // One without its package cannot be found; another one is a choice.
        let user = dir.path().join("System").join(USER);
        for (there, then) in [("FontConfig", "Botpack.FontInfo"), ("My.Fonts", "My.Fonts")] {
            fs::write(&user, format!("[{hud}]\nFontInfoClass={there}\n")).unwrap();
            prepare(&place, &small).unwrap();
            assert_eq!(fonts(), then);
        }
    }

    #[test]
    fn who_watched_once_plays_the_next_time() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path(), "UnrealTournament");
        let user = dir.path().join("System").join(USER);
        let profile = Profile::default();
        let player = "[DefaultPlayer]\nName=Player\nClass=Botpack.TMale2\n";
        for (game, kept) in [
            ("ut99", "OverrideClass=Botpack.CHSpectator\n"),
            ("unreal", "OverrideClass=UnrealShare.UnrealSpectator\n"),
            ("ut2003", "SpectatorOnly=true\n"),
            ("ut2004", "SpectatorOnly=1\n"),
        ] {
            for file in [&user, &crate::style::marked(&user)] {
                fs::write(file, format!("{player}{kept}\n[Engine.Input]\nA=B\n")).unwrap();
            }
            prepare(&place, &wish(game, &profile, None)).unwrap();
            for file in [&user, &crate::style::marked(&user)] {
                let text = fs::read_to_string(file).unwrap();
                assert!(
                    text.starts_with(player) && !text.contains("Spectator"),
                    "{text}"
                );
            }
        }
        // Another class of the user's is none to watch with.
        fs::write(&user, "[DefaultPlayer]\nOverrideClass=My.Hero\n").unwrap();
        play_again(place.settings.as_deref().unwrap()).unwrap();
        assert!(fs::read_to_string(&user).unwrap().contains("My.Hero"));
    }

    #[test]
    fn the_right_trigger_comes_within_reach() {
        let mut buttons = dualshock();
        let (idle, far) = within_reach(&buttons).unwrap();
        assert_eq!((buttons[idle].as_str(), far), ("Button Home", 16));
        buttons.swap(idle, far);
        let keys = bindings("ut2004", &Profile::default(), &buttons);
        assert!(keys.contains(&("Joy3".into(), "Fire".into())));
        assert_eq!(within_reach(&buttons), None);
    }

    #[test]
    fn a_controller_for_the_switch_jumps_with_the_lower_button_too() {
        let names = named_by_place("Switch Pro Controller", dualshock());
        let keys = bindings("ut99", &Profile::default(), &names);
        let key = |name| keys.iter().find(|(key, _)| key == name).unwrap().1.clone();
        // The lower one says B there, which is the second by its name.
        assert_eq!((key("Joy1"), key("Joy2")), ("Duck".into(), "Jump".into()));
        assert_eq!(named_by_place("Xbox One", dualshock()), dualshock());
    }

    #[test]
    fn reset_in_the_menu_brings_the_controller_back_too() {
        let dir = tempfile::tempdir().unwrap();
        let original = place(&dir.path().join("game"), "UnrealTournament");
        let mut copy = place(&dir.path().join("copy"), "UnrealTournament");
        // Settings are the same for both.
        copy.settings = original.settings.clone();
        let (profile, pad) = (Profile::default(), dualshock());
        let file = |place: &Place| place.executable.with_file_name("DefUser.ini");
        let before = fs::read(file(&original)).unwrap();

        lay_defaults(&copy, &original, "ut99", &profile, &pad).unwrap();
        let text = fs::read_to_string(file(&copy)).unwrap();
        assert_eq!(value_of(&text, INPUT, "Joy1"), Some("Jump"));
        assert_eq!(
            value_of(&text, INPUT, "JoyX"),
            Some("Axis aStrafe Speed=1000.0")
        );
        assert_eq!(fs::read(file(&original)).unwrap(), before);

        // Started without one, the copy brings none back either.
        own_defaults(&copy, &original).unwrap();
        assert_eq!(fs::read(file(&copy)).unwrap(), before);
        let time = |place: &Place| fs::metadata(file(place)).unwrap().modified().unwrap();
        assert_eq!(time(&copy), time(&original));

        // Without a copy nothing of the user's is touched.
        lay_defaults(&original, &original, "ut99", &profile, &pad).unwrap();
        assert_eq!(fs::read(file(&original)).unwrap(), before);
    }

    #[test]
    fn the_newer_one_fires_with_the_trigger_and_follows_the_profile() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path(), "UT2004");
        let pad = dualshock();
        let plain = Profile::default();
        let arguments = prepare(&place, &wish("ut2004", &plain, Some(&pad))).unwrap();
        assert!(arguments.is_empty());
        let key = |key| at(&place, USER, INPUT, key);
        assert_eq!(key("UnknownD8"), "Fire");
        assert_eq!(key("Joy1"), "Jump");
        let swapped = Profile {
            buttons: [
                (Control::South, Control::East),
                (Control::East, Control::South),
            ]
            .into(),
            invert_look: true,
            look_speed: Some(50),
        };
        prepare(&place, &wish("ut2004", &swapped, Some(&pad))).unwrap();
        assert_eq!(key("Joy1"), "Duck");
        assert_eq!(key("Joy2"), "Jump");
        assert_eq!(key("JoyR"), "Axis aBaseX Speed=127.0");
        assert_eq!(key("JoyU"), "Axis aLookUp Speed=-79.0");
    }

    #[test]
    fn what_the_user_chose_stays() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path(), "UnrealTournament");
        let (profile, pad) = (Profile::default(), dualshock());
        let wish = wish("ut99", &profile, Some(&pad));
        prepare(&place, &wish).unwrap();
        let change = |file: &str, section: &str, key: &str, value: &str| {
            let path = place.settings.as_ref().unwrap().with_file_name(file);
            let text = fs::read_to_string(&path).unwrap();
            fs::write(path, with_added(&text, section, key, value)).unwrap();
        };
        change(USER, INPUT, "Joy1", "Duck");
        change(
            "UnrealTournament.ini",
            "UMenu.UMenuRootWindow",
            "ConfiguredGUIScale",
            "2.000000",
        );
        prepare(&place, &wish).unwrap();
        assert_eq!(at(&place, USER, INPUT, "Joy1"), "Duck");
        assert_eq!(
            at(
                &place,
                "UnrealTournament.ini",
                "UMenu.UMenuRootWindow",
                "ConfiguredGUIScale"
            ),
            "2.000000"
        );
    }

    #[test]
    fn unreal_tournament_2004_loads_the_figures_beforehand() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path(), "UT2004");
        let profile = Profile::default();
        let now = |section: &str, key: &str| at(&place, "UT2004.ini", section, key);
        prepare(&place, &wish("ut2004", &profile, None)).unwrap();
        assert_eq!(now("XGame.xDeathMatch", "bCustomPreload"), "True");
        assert_eq!(now("Engine.GameEngine", "CacheSizeMegs"), "256");
    }

    #[test]
    fn the_controller_is_switched_off_again_only_if_deck16_switched_it_on() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path(), "UT2004");
        let (profile, pad) = (Profile::default(), dualshock());
        let now = || at(&place, "UT2004.ini", CLIENT, "UseJoystick");
        prepare(&place, &wish("ut2004", &profile, Some(&pad))).unwrap();
        assert_eq!(now(), "True");
        prepare(&place, &wish("ut2004", &profile, None)).unwrap();
        assert_eq!(now(), "False");

        let dir = tempfile::tempdir().unwrap();
        let place = self::place(dir.path(), "UT2004");
        let file = place.settings.clone().unwrap();
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, text.replace("UseJoystick=False", "UseJoystick=True")).unwrap();
        prepare(&place, &wish("ut2004", &profile, Some(&pad))).unwrap();
        assert_eq!(at(&place, USER, INPUT, "Joy1"), "Fire");
    }

    #[test]
    fn master_servers_that_are_gone_are_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let own = directory.path().join("Game.ini");
        let list = |host: &str| format!("[List]\r\nFactory[0]=Address={host},Port=28900\r\n");
        fs::write(&own, list("master.openspy.net")).unwrap();
        let mut file = File::open(&own, None, false).unwrap();
        file.replace_gone_masters();
        file.save().unwrap();
        assert_eq!(
            fs::read_to_string(&own).unwrap(),
            list("master.opnheat.net")
        );
    }

    #[test]
    fn unreal_tournament_2003_gets_larger_texts_and_a_master_server() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path(), "UT2003");
        let own = place.settings.clone().unwrap();
        fs::write(&own, "[Engine.Engine]\r\nGUIController=Deck16Menus.D16Controller\r\n[IpDrv.MasterServerLink]\r\nCurrentMasterServer=2\r\nMasterServerAddress[0]=ut2003master1.epicgames.com\r\n").unwrap();
        let texts = place.executable.with_file_name(TEXTS);
        let usual = "[GUIFont]\r\nFontArrayNames=()\r\n[UT2SmallHeaderFont]\r\nFontArrayNames=(\"UT2003Fonts.FontNeuzeit8\",\"UT2003Fonts.FontEurostile9\",\"UT2003Fonts.FontEurostile12\",\"UT2003Fonts.FontEurostile14\")\r\n[GUIController]\r\nGUIHeaderFont.FontArrayNames=(\"UT2003Fonts.FontEurostile14\",\"UT2003Fonts.FontEurostile17\",\"UT2003Fonts.FontEurostile21\")\r\nGUIMenuFont.FontArrayNames=(\"Mine.Font\")\r\n[HudBase]\r\nProgressFontName=\"UT2003Fonts.FontMedium\"\r\n";
        fs::write(&texts, usual).unwrap();
        let menus = place.executable.with_file_name(MENUS_FILE);
        fs::write(&menus, "old").unwrap();
        let profile = Profile::default();
        let mut wish = wish("ut2003", &profile, None);
        prepare(&place, &wish).unwrap();
        let value = |section, key| at(&place, "UT2003.ini", section, key);
        // No package of ours: servers refuse it.
        assert_eq!(value(ENGINE, "GUIController"), "XInterface.GUIController");
        assert!(!menus.exists());
        let now = fs::read_to_string(&texts).unwrap();
        assert!(now.contains("[UT2SmallHeaderFont]\r\nFontArrayNames=(\"UT2003Fonts.FontEurostile29\",\"UT2003Fonts.FontEurostile29\","), "{now}");
        assert!(
            now.contains("GUIHeaderFont.FontArrayNames=(\"UT2003Fonts.FontEurostile29\","),
            "{now}"
        );
        assert!(now.contains("GUIMenuFont.FontArrayNames=(\"Mine.Font\")"));
        assert!(now.contains("ProgressFontName=\"UT2003Fonts.FontEurostile37\""));
        assert_eq!(value(MASTERS, "MasterServerAddress[0]"), UT2003_MASTER);
        assert_eq!(value(MASTERS, "CurrentMasterServer"), "0");
        let favourites = || {
            let text = fs::read_to_string(&own).unwrap();
            text.matches("Favorites=(ServerID=0,IP=").count()
        };
        assert_eq!(favourites(), crate::servers::UT2003_SERVERS.len());

        // Without large texts the game's own menus are back; another master
        // server is the choice of whoever wrote it.
        wish.large = false;
        let text = fs::read_to_string(&own).unwrap();
        fs::write(&own, text.replace(UT2003_MASTER, "master.example")).unwrap();
        prepare(&place, &wish).unwrap();
        assert_eq!(fs::read_to_string(&texts).unwrap(), usual);
        assert_eq!(value(MASTERS, "MasterServerAddress[0]"), "master.example");
        assert_eq!(favourites(), crate::servers::UT2003_SERVERS.len());
    }

    #[test]
    fn the_players_of_ttm_glow_unless_that_was_switched_off() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path(), "UT2003");
        let own = place.settings.clone().unwrap();
        fs::write(&own, "[Engine.Engine]\r\nA=1\r\n").unwrap();
        let profile = Profile::default();
        let wish = wish("ut2003", &profile, None);
        prepare(&place, &wish).unwrap();
        assert!(!fs::read_to_string(&own).unwrap().contains("TTM_MutMain"));

        fs::write(place.executable.with_file_name("ttm2003v3.u"), "").unwrap();
        prepare(&place, &wish).unwrap();
        let said = || at(&place, "UT2003.ini", "ttm2003v3.TTM_MutMain", BRIGHT_SKINS);
        assert_eq!(said(), "True");

        let text = fs::read_to_string(&own).unwrap();
        let off = text.replace(
            &format!("{BRIGHT_SKINS}=True"),
            &format!("{BRIGHT_SKINS}=False"),
        );
        fs::write(&own, off).unwrap();
        prepare(&place, &wish).unwrap();
        assert_eq!(said(), "False");
    }

    #[test]
    fn menus_grow_with_the_screen_in_quarters() {
        assert_eq!(menu_scale(480, 3.0), 1.0);
        assert_eq!(menu_scale(1080, 3.0), 2.0);
        assert_eq!(menu_scale(1440, 3.0), 2.75);
        assert_eq!(menu_scale(4320, 3.0), 3.0);
        assert_eq!(menu_scale(2168, 4.0), 4.0);
        assert_eq!(menu_scale(4320, 4.0), 4.0);
        assert_eq!(hud_of_unreal((3456, 2168)), 5);
        assert_eq!(hud_of_unreal((1920, 1080)), 2);
        assert_eq!(hud_of_unreal((640, 480)), 1);
    }

    #[test]
    fn the_keys_of_1999_get_those_of_today() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("User.ini");
        let after = |text: &str| {
            fs::write(&file, text).unwrap();
            let mut user = File::open(&file, None, false).unwrap();
            lay_steps_99(&mut user);
            user.save().unwrap();
            fs::read_to_string(&file).unwrap()
        };
        let fresh =
            "[Engine.Input]\r\nS=Axis aUp Speed=+300.0\r\nA=\r\nD=\r\nW=\r\nUp=MoveForward\r\n";
        let now = after(fresh);
        for line in [
            "W=MoveForward",
            "A=StrafeLeft",
            "S=MoveBackward",
            "D=StrafeRight",
            "Up=MoveForward",
        ] {
            assert!(now.contains(line), "{line}");
        }
        assert_eq!(after(&now), now);
        let own = "[Engine.Input]\r\nS=Axis aUp Speed=+300.0\r\nA=\r\nD=\r\nW=Fire\r\n";
        assert_eq!(after(own), own);
        let emptied = "[Engine.Input]\r\nS=MoveBackward\r\nA=\r\nD=\r\nW=\r\n";
        assert_eq!(after(emptied), emptied);
    }
}
