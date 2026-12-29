// SPDX-License-Identifier: GPL-3.0-only

//! Whether a game opens on the whole screen or in a window.
//!
//! The games have no argument for this that works everywhere. They all read
//! one line of their own settings file when they start, so that line is set
//! before. Nothing else in a file that is already there is touched.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::play::Place;
use crate::wine;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Screen {
    Fullscreen,
    Window,
}

impl std::str::FromStr for Screen {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        match text {
            "fullscreen" => Ok(Self::Fullscreen),
            "window" => Ok(Self::Window),
            _ => Err(()),
        }
    }
}

/// The sections of the settings file that decide about the window, for
/// Windows and for all other systems.
const SECTIONS: [&str; 2] = ["SDLDrv.SDLClient", "WinDrv.WindowsClient"];
/// The size of the window in a fresh settings file, in pixels. The games'
/// own 640 x 480 is a stamp on today's screens.
const WINDOW: [(&str, &str); 2] = [("WindowedViewportX", "1600"), ("WindowedViewportY", "900")];
/// Larger than any settings file of these games.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

/// Makes the game open the way the user wants it. Not to be called while
/// the game is running, because it writes its settings when it ends. `size`
/// is that of the screen in its own pixels. The games that run with Wine need
/// it, and every game on Windows: there they would open as they did in their
/// days. The others know best themselves.
pub fn prepare(place: &Place, screen: Screen, size: Option<(u32, u32)>) -> io::Result<()> {
    let Some(file) = &place.settings else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "it is not known where the game keeps its settings",
        ));
    };
    let (source, fresh) = if file.exists() {
        // Behind a link is the real file; the link stays.
        (fs::canonicalize(file)?, false)
    } else {
        // Before its first start the game has no settings. It would copy
        // them from its defaults, so this does the same.
        let defaults = defaults(place, file).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "the game's defaults are missing")
        })?;
        (defaults, true)
    };
    let first = goes_by_first_run(&place.executable)
        && (fresh || not_set_up(&place.executable, &read(&source)?.0));
    let told = size.filter(|_| {
        cfg!(not(target_os = "macos"))
            || wine::needed(&place.executable)
            || counts_in_pixels(&place.executable)
    });
    set(
        &place.executable,
        &source,
        fresh.then_some(file),
        screen,
        told,
    )?;
    match size {
        Some(size) if first => {
            let (text, encoding) = read(file)?;
            write(file, &with_full_size(&text, size), encoding)
        }
        _ => Ok(()),
    }
}

/// Whether a game made for the Mac counts its window in the screen's own
/// pixels and not in points: UT2004 does, so the 1600 x 900 of a fresh
/// settings file is a small window on a sharp screen.
fn counts_in_pixels(program: &Path) -> bool {
    cfg!(target_os = "macos")
        && program.file_name().is_some_and(|name| name == "UT2004")
        && program.components().any(|part| part.as_os_str() == "MacOS")
}

/// The same for a mod that is a game of its own. It brings its settings
/// along, often with the 800 x 600 of its days. `size` takes the place of
/// anything that small.
pub fn prepare_mod(
    place: &Place,
    file: &Path,
    screen: Screen,
    size: Option<(u32, u32)>,
) -> io::Result<()> {
    // Without that no game of the third engine starts, so anything that
    // lacks it names only what is different in the mod.
    let whole = |text: &str| value_of(text, "Engine.Engine", "ViewportManager").is_some();
    if file.exists() && whole(&read(file)?.0) {
        with_client_of_game(place, file)?;
        return set(
            &place.executable,
            &fs::canonicalize(file)?,
            None,
            screen,
            size,
        );
    }
    let defaults = fs::read_dir(file.parent().unwrap_or(file))?
        .flatten()
        .find(|entry| entry.file_name().eq_ignore_ascii_case("Default.ini"));
    // The game would put them together from its own at the first start.
    let Some(defaults) = defaults.map(|entry| entry.path()) else {
        return Ok(());
    };
    let (its, encoding) = read(&defaults)?;
    if whole(&its) {
        set(&place.executable, &defaults, Some(file), screen, size)?;
        return with_client_of_game(place, file);
    }
    let of_game = place
        .settings
        .as_ref()
        .and_then(|mine| self::defaults(place, mine));
    let Some(of_game) = of_game else {
        return Ok(());
    };
    write(file, &with_changes(&read(&of_game)?.0, &its), encoding)?;
    set(&place.executable, file, None, screen, size)
}

/// The settings a mod brings were often made on Windows and say nothing of
/// the window, the picture and the mouse elsewhere. Those of the game then
/// stand in, so that the first start is like every other.
fn with_client_of_game(place: &Place, file: &Path) -> io::Result<()> {
    let section = SECTIONS[0];
    let (text, encoding) = read(file)?;
    if cfg!(windows) || has_section(&text, section) {
        return Ok(());
    }
    let Some(mine) = &place.settings else {
        return Ok(());
    };
    let of_game = match mine.is_file() {
        true => Some(mine.clone()),
        false => defaults(place, mine),
    };
    let Some(of_game) = of_game else {
        return Ok(());
    };
    let header = format!("[{section}]");
    let (game, _) = read(&of_game)?;
    let lines: Vec<&str> = game
        .lines()
        .skip_while(|line| !line.trim().eq_ignore_ascii_case(&header))
        .enumerate()
        .take_while(|(at, line)| *at == 0 || !line.trim_start().starts_with('['))
        .map(|(_, line)| line.trim_end())
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return Ok(());
    }
    let after = format!("{}\r\n\r\n{}\r\n", text.trim_end(), lines.join("\r\n"));
    write(file, &after, encoding)
}

/// Settings with the changes of a mod laid over them, the way the third
/// engine reads them: `+` adds one to a list, `-` takes one out, and
/// everything else takes the place of what was there.
fn with_changes(text: &str, changes: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let is_header = |line: &str| line.trim_start().starts_with('[');
    let mut start = None;
    for change in changes.lines().map(str::trim) {
        if is_header(change) {
            let there = lines
                .iter()
                .position(|line| line.trim().eq_ignore_ascii_case(change));
            start = Some(there.unwrap_or_else(|| {
                lines.push(change.to_owned());
                lines.len() - 1
            }));
            continue;
        }
        let (Some(start), Some((key, _))) = (start, change.split_once('=')) else {
            continue;
        };
        if change.starts_with(';') {
            continue;
        }
        let end = lines[start + 1..]
            .iter()
            .position(|line| is_header(line))
            .map_or(lines.len(), |length| start + 1 + length);
        let find = |is: &dyn Fn(&str) -> bool| {
            let found = lines[start + 1..end].iter().position(|line| is(line));
            found.map(|at| start + 1 + at)
        };
        if let Some(gone) = change.strip_prefix('-') {
            if let Some(at) = find(&|line| line.trim().eq_ignore_ascii_case(gone)) {
                lines.remove(at);
            }
        } else if let Some(more) = change.strip_prefix(['+', '.']) {
            if find(&|line| line.trim().eq_ignore_ascii_case(more)).is_none() {
                lines.insert(end, more.to_owned());
            }
        } else {
            let same = |line: &str| {
                line.split_once('=')
                    .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(key.trim()))
            };
            match find(&same) {
                Some(at) => lines[at] = change.to_owned(),
                None => lines.insert(end, change.to_owned()),
            }
        }
    }
    lines.join("\r\n") + "\r\n"
}

/// Reads settings and writes them back with what decides about the window.
/// `fresh`: the file that does not exist yet and gets them instead.
fn set(
    program: &Path,
    source: &Path,
    fresh: Option<&Path>,
    screen: Screen,
    size: Option<(u32, u32)>,
) -> io::Result<()> {
    let (text, encoding) = read(source)?;
    let mut after = with_driver_of_today(&text);
    if goes_by_first_run(program) {
        after = already_set_up(program, &after);
    }
    for section in SECTIONS {
        let full = match screen {
            Screen::Fullscreen => "True",
            Screen::Window => "False",
        };
        after = with_value(&after, section, "StartupFullscreen", full);
        if let Some(size) = size {
            after = with_size(&after, section, size);
        } else if fresh.is_some() {
            for (key, value) in WINDOW {
                after = with_value(&after, section, key, value);
            }
        }
    }
    if fresh.is_none() && after == text {
        return Ok(());
    }
    write(fresh.unwrap_or(source), &after, encoding)
}

/// On Windows the two oldest games open a window of 1999 before their first
/// start that asks for the kind of graphics, and go by this number: that of
/// their own version means it has been answered.
///
/// Those of the second engine ask nobody. They look for the graphics card in
/// a list of 2003, find none of today in it and take the least there is:
/// 800 x 600 in 65536 colours, which Windows no longer has, and the coarsest
/// pictures on everything. Without that they keep what they came with.
const SET_UP: [(&str, u32); 5] = [
    ("UnrealTournament", 469),
    ("Unreal", 227),
    ("UT2003", 2225),
    ("Unreal2", 2001),
    ("U2XMP", 2226),
];

/// Unreal Gold for Linux comes with settings for the SDL driver it had
/// before. It opens with the one of today all the same and starts that from
/// scratch, in a small window, so what is there for the old one is for it.
fn with_driver_of_today(text: &str) -> String {
    let [today, _] = SECTIONS;
    match text.contains(&format!("[{today}]")) {
        true => text.to_owned(),
        false => text.replace("SDL2Drv.SDL2Client", today),
    }
}

/// Whether that is so here: on Windows, and with the drivers for Wine on
/// Linux. On a Mac it is settled game by game.
pub(crate) fn goes_by_first_run(program: &Path) -> bool {
    cfg!(windows) || cfg!(target_os = "linux") && wine::needed(program)
}

fn not_set_up(program: &Path, text: &str) -> bool {
    already_set_up(program, text) != text
}

/// The full screen in the size of the screen.
fn with_full_size(text: &str, (width, height): (u32, u32)) -> String {
    let mut text = text.to_owned();
    for section in SECTIONS {
        for (key, value) in [
            ("FullscreenViewportX", width),
            ("FullscreenViewportY", height),
        ] {
            text = with_value(&text, section, key, &value.to_string());
        }
    }
    text
}

/// Settings with that question answered the way the game suggests. An answer
/// the user has given before stays.
pub(crate) fn already_set_up(program: &Path, text: &str) -> String {
    const FIRST: (&str, &str) = ("FirstRun", "FirstRun");
    let name = program.file_stem().unwrap_or_default();
    let Some((name, version)) = SET_UP
        .iter()
        .find(|(one, _)| name.eq_ignore_ascii_case(one))
    else {
        return text.to_owned();
    };
    // The defaults of Unreal say "yes", which is no number.
    let before = value_of(text, FIRST.0, FIRST.1).and_then(|value| value.parse::<u32>().ok());
    if before.is_some_and(|before| before >= *version) {
        return text.to_owned();
    }
    let mut after = text.to_owned();
    let newest = program.with_file_name("D3D11Drv.dll");
    if before.unwrap_or(0) == 0 && *name == "UnrealTournament" && newest.is_file() {
        let device = "D3D11Drv.D3D11RenderDevice";
        after = with_value(&after, "Engine.Engine", "GameRenderDevice", device);
    }
    with_value(&after, FIRST.0, FIRST.1, &version.to_string())
}

/// A screen of the machine, the way a game on it counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Display {
    /// Its size in the pixels the game counts.
    pub size: (u32, u32),
    /// Where it lies beside the main screen, from that one's upper left
    /// corner. `None`: the game cannot be told where to open, or need not.
    pub origin: Option<(i32, i32)>,
    /// It has two pixels for every point of the system.
    pub sharp: bool,
    /// How much of its height is lost to a camera at the top, in the same
    /// pixels: 0 where there is none.
    pub camera: u32,
    /// How many pictures a second it shows, if the system says so.
    pub hertz: Option<u32>,
}

/// A part of the screens in the system's points, from the upper left corner
/// of the main screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

/// The screen a console game opens on: where it lies, and its place in the
/// list of screens with the main screen first, as Qt counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnScreen {
    pub area: Area,
    pub index: u32,
}

impl Display {
    /// Where it lies in points, if that is known.
    pub fn area(&self) -> Option<Area> {
        let scale = if self.sharp { 2 } else { 1 };
        let (left, top) = self.origin?;
        Some(Area {
            left: left / scale as i32,
            top: top / scale as i32,
            width: self.size.0 / scale,
            height: self.size.1 / scale,
        })
    }

    /// The part of the screen below the camera of a MacBook. What a game
    /// draws beside the camera nobody can see: the clock, the score, the
    /// top of its menus.
    fn below_camera(self) -> Self {
        let (width, height) = self.size;
        let camera = self.camera.min(height);
        Self {
            size: (width, height - camera),
            origin: self
                .origin
                .map(|(left, top)| (left, top.saturating_add_unsigned(camera))),
            camera: 0,
            ..self
        }
    }

    /// The same screen for a game that gets one pixel for every point.
    pub fn coarse(self) -> Self {
        if !self.sharp {
            return self;
        }
        Self {
            size: (self.size.0 / 2, self.size.1 / 2),
            origin: self.origin.map(|(left, top)| (left / 2, top / 2)),
            camera: self.camera / 2,
            sharp: false,
            ..self
        }
    }
}

/// The window of a console game on a screen: in the shape of the consoles'
/// own 4 by 3, three quarters of the screen high, in the middle of it.
pub fn console_window(screen: Area) -> Area {
    let height = screen.height / 4 * 3;
    let width = (height / 3 * 4).min(screen.width);
    let aside = |room: u32, taken: u32| i32::try_from(room.saturating_sub(taken) / 2).unwrap_or(0);
    Area {
        left: screen.left + aside(screen.width, width),
        top: screen.top + aside(screen.height, height),
        width,
        height,
    }
}

/// The screens that matter when a game starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screens {
    /// The one the system calls its main screen. Most games open there.
    pub main: Display,
    /// The one the launcher's own window is on.
    pub here: Display,
    /// Where that one stands in the list a game built on SDL counts the
    /// screens by: the main screen first, the others in the system's order.
    pub here_index: Option<u32>,
}

impl Screens {
    /// The screens as they are for one game. The game of 2014 stays on the
    /// main screen wherever the launcher is: its engine counts by that one,
    /// and sizes its window for it with every map. Laid over another screen
    /// at the first start of a new installation it left that screen black,
    /// and the pointer was kept there.
    pub fn for_game(self, game: &str) -> Screens {
        if game == "ut4" && cfg!(target_os = "macos") {
            Screens {
                here: self.main,
                here_index: Some(0),
                ..self
            }
        } else {
            self
        }
    }
}

/// The games on a Mac that can be told where to open. They run with Wine,
/// which opens everything on the main screen otherwise.
const PLACED: [&str; 6] = ["ut4", "ut3", "ut2003", "unreal2", "uc", "uc2"];

/// Those of them that are too slow for every pixel of a sharp screen: on an
/// M1 Pro UT3 shows 4 pictures a second with 3456 x 2234 and 18 with
/// half of that in each direction, and UT4 17 and more than 60. Unreal II is
/// fast enough, but what it writes on the screen keeps its size in pixels
/// and could not be read; this is for its window and for XMP, see
/// [`of_its_days`] for its full screen.
const COARSE: [&str; 3] = ["ut3", "ut4", "unreal2"];

/// Those of them that read from their settings file how to open.
const LAID_BY_SETTINGS: [&str; 2] = ["ut2003", "unreal2"];

/// A game whose full screen is a window laid over the screen: it opens as
/// a window of the size of the whole screen, and the helper of
/// [`wine::look_after`] takes its frame away. Called after everything
/// else has written the settings; does nothing for other games.
pub fn lay_window(game: &str, place: &Place, size: (u32, u32)) -> io::Result<()> {
    if !LAID_BY_SETTINGS.contains(&game) {
        return Ok(());
    }
    let Some(file) = place.settings.as_deref().filter(|file| file.exists()) else {
        return Ok(());
    };
    let source = fs::canonicalize(file)?;
    let (text, encoding) = read(&source)?;
    let section = SECTIONS[1];
    let mut after = with_value(&text, section, "StartupFullscreen", "False");
    after = with_value(&after, section, "WindowedViewportX", &size.0.to_string());
    after = with_value(&after, section, "WindowedViewportY", &size.1.to_string());
    // So that it is not taken for the size somebody wants a window in.
    after = with_value(
        &after,
        section,
        WINDOW_MARK,
        &format!("{}x{}", size.0, size.1),
    );
    if after == text {
        return Ok(());
    }
    write(&source, &after, encoding)
}

/// The size Unreal II takes its full screen in on the sharp screen of a
/// MacBook. What it writes keeps its size in pixels: in a window as wide as
/// that screen is in points, its menu stood 8 points high and the words
/// below its numbers 5. So it gets the full screen it was made for, in a
/// size of its days, and Wine stretches the picture over the screen without
/// setting any screen to it (see `wine::set_modes`).
const OF_ITS_DAYS: (u32, u32) = (1280, 800);
/// The same for a screen in the shape of 16 by 9.
const WIDE_OF_ITS_DAYS: (u32, u32) = (1280, 720);

/// The screen for that: `None` where the game opens like the others. A full
/// screen of Wine is always on the main screen, so the launcher has to be
/// there too.
fn of_its_days(game: &str, screen: Option<Screen>, screens: &Screens) -> Option<Display> {
    if cfg!(not(target_os = "macos")) {
        // There every game counts the pixels of the screen, and most screens
        // have many. The game opens on the main one.
        let main = screens.main;
        let (width, height) = main.size;
        let size = match width * 10 > height * 17 {
            true => WIDE_OF_ITS_DAYS,
            false => OF_ITS_DAYS,
        };
        let larger = width > 1500 && height > size.1;
        let own = game == "unreal2" && screen == Some(Screen::Fullscreen) && larger;
        return own.then_some(Display {
            size,
            origin: None,
            ..main
        });
    }
    let main = screens.main;
    let points = (main.size.0 / 2, main.size.1 / 2);
    let larger = main.sharp && points.0 > OF_ITS_DAYS.0 && points.1 > OF_ITS_DAYS.1;
    let there = screens.here.origin == main.origin;
    let own = cfg!(target_os = "macos")
        && game == "unreal2"
        && screen == Some(Screen::Fullscreen)
        && larger
        && there;
    own.then_some(Display {
        size: OF_ITS_DAYS,
        origin: None,
        sharp: false,
        camera: 0,
        ..main
    })
}

/// Whether a game takes a full screen of its own in this size.
pub fn takes_full_screen(game: &str, size: (u32, u32)) -> bool {
    game == "unreal2" && [OF_ITS_DAYS, WIDE_OF_ITS_DAYS].contains(&size)
}

/// Where the second engine keeps how it draws with Direct3D.
const DIRECT3D: &str = "D3DDrv.D3DRenderDevice";

/// The version of Unreal II, which it notes as its first run.
const UNREAL2_VERSION: &str = "2001";

/// What Unreal II lays by itself on its first run, beside a full screen of
/// 800 x 600 whatever its settings say: it does not know the graphics of
/// today and goes by the most careful of its choices.
const UNREAL2_FIRST: [(&str, &str); 4] = [
    ("TextureDetail", "Medium"),
    ("SkinDetail", "Medium"),
    ("BlobShadows", "True"),
    ("ShadowResolution", "64"),
];

/// The settings of Unreal II as they are after its first run, but with the
/// size that was laid. Settings of a game that has run stay.
fn after_first_run(text: &str) -> String {
    if value_of(text, "FirstRun", "FirstRun") != Some("0") {
        return text.to_owned();
    }
    let answered = with_value(text, "FirstRun", "FirstRun", UNREAL2_VERSION);
    UNREAL2_FIRST.iter().fold(answered, |text, (key, value)| {
        with_value(&text, SECTIONS[1], key, value)
    })
}

/// Writes that size into the settings of a game that takes a full screen of
/// its own in it, whatever was there: the one the game comes with is larger
/// than the screen, and the game then takes the screen's own, where nothing
/// it writes can be read. And the beat of the screen, `hertz`: the game asks
/// for 60 by itself, and of a screen with 120 it is then shown every second
/// picture only. Called after everything else has written the settings; does
/// nothing for other games and other sizes.
pub fn lay_full_screen(
    game: &str,
    place: &Place,
    size: (u32, u32),
    hertz: Option<u32>,
) -> io::Result<()> {
    if !takes_full_screen(game, size) {
        return Ok(());
    }
    let Some(file) = place.settings.as_deref().filter(|file| file.exists()) else {
        return Ok(());
    };
    let source = fs::canonicalize(file)?;
    let (text, encoding) = read(&source)?;
    let section = SECTIONS[1];
    let mut after = after_first_run(&text);
    after = with_value(&after, section, "StartupFullscreen", "True");
    after = with_value(&after, section, "FullscreenViewportX", &size.0.to_string());
    after = with_value(&after, section, "FullscreenViewportY", &size.1.to_string());
    after = with_value(
        &after,
        section,
        SIZE_MARK,
        &format!("{}x{}", size.0, size.1),
    );
    if let Some(hertz) = hertz {
        after = with_value(&after, DIRECT3D, "DesiredRefreshRate", &hertz.to_string());
    }
    if after == text {
        return Ok(());
    }
    write(&source, &after, encoding)
}

/// The screen `game` will open on: the one the launcher is on where the game
/// can be sent there, otherwise the one it goes to by itself. Its size and
/// its sharpness are what the game has to be started with.
pub fn display_for(game: &str, screen: Option<Screen>, screens: &Screens) -> Display {
    of_its_days(game, screen, screens).unwrap_or_else(|| laid_display(game, screen, screens))
}

/// The same for a game whose full screen is a window laid over the screen,
/// if it is one of those. XMP stays with this: it has not been seen in a
/// full screen of its own.
pub fn laid_display(game: &str, screen: Option<Screen>, screens: &Screens) -> Display {
    if !cfg!(target_os = "macos") {
        // Nothing is sent anywhere there, and by itself a game opens on the
        // main screen. Another one may be slower or smaller.
        return Display {
            origin: None,
            ..screens.main
        };
    }
    // A full screen of these games lands on the main screen whatever they
    // are told, and below its menu bar where that has a notch. It takes a
    // helper to lay it right.
    let placed =
        PLACED.contains(&game) && (screen != Some(Screen::Fullscreen) || wine::can_place());
    let display = if placed {
        screens.here
    } else if SDL_PLACED.contains(&game) && screen == Some(Screen::Window) {
        // Their driver takes only a full screen to another screen. A window
        // opens on the main one whatever it is told, and has to be sized
        // and paced for that one.
        Display {
            origin: None,
            ..screens.main
        }
    } else if (SDL_PLACED.contains(&game) && screens.here_index.is_some())
        || crate::early_pads::can_move(game)
    {
        // Its own driver takes it there, see [`prepare_sdl`], or a library
        // of ours does.
        Display {
            origin: None,
            ..screens.here
        }
    } else {
        Display {
            origin: None,
            ..screens.main
        }
    };
    // UT99 has to be told the size of the whole desktop, or it takes every
    // screen for itself; macOS then lays it below the camera.
    let display = if screen == Some(Screen::Fullscreen) && game != "ut99" {
        display.below_camera()
    } else {
        display
    };
    // UT2004 warns in its settings of every size the system does not list;
    // below the camera that is one in the shape of 16 by 10.
    let display = if game == "ut2004" && screen == Some(Screen::Fullscreen) {
        let (width, height) = display.size;
        let camera = screens.here.camera > 0;
        Display {
            size: (
                width,
                if camera {
                    height.min(width / 16 * 10)
                } else {
                    height
                },
            ),
            ..display
        }
    } else {
        display
    };
    if COARSE.contains(&game) {
        display.coarse()
    } else {
        display
    }
}

/// Where the window of a game has to be laid after its start to be a full
/// screen there: left, top, width and height. `None`: the game does it all.
pub fn frame(screen: Screen, display: Option<Display>) -> Option<(i32, i32, u32, u32)> {
    let Display { size, origin, .. } = display?;
    let (left, top) = origin?;
    (screen == Screen::Fullscreen).then_some((left, top, size.0, size.1))
}

/// The size of the picture of a game that is told on the command line how
/// to open, on this screen.
fn picture(screen: Screen, display: Display) -> (u32, u32) {
    let (all, high) = display.size;
    match screen {
        Screen::Fullscreen => (all, high),
        // Three quarters of the screen, in the shape of today's.
        Screen::Window => (all / 4 * 3, all / 4 * 3 / 16 * 9),
    }
}

/// The size of the window such a game opens in, if it opens in one: also
/// where its full screen is a window laid over the screen. `None` where it
/// takes the screen for itself, or for another game.
pub fn window_of(game: &str, screen: Screen, display: Option<Display>) -> Option<(u32, u32)> {
    let display = display?;
    let window = screen == Screen::Window || frame(screen, Some(display)).is_some();
    (matches!(game, "ut3" | "ut4") && window).then(|| picture(screen, display))
}

/// The same for the games that are told on the command line how to open:
/// those of the third and fourth engine. `None` for all others.
pub fn arguments(game: &str, screen: Screen, display: Option<Display>) -> Option<Vec<String>> {
    if !matches!(game, "ut3" | "ut4") {
        return None;
    }
    let laid = frame(screen, display).is_some();
    let mut arguments = vec![match screen {
        Screen::Fullscreen if !laid => "-fullscreen".to_owned(),
        _ => "-windowed".to_owned(),
    }];
    if let Some(display) = display {
        let (all, high) = display.size;
        let (width, height) = picture(screen, display);
        arguments.push(format!("-ResX={width}"));
        arguments.push(format!("-ResY={height}"));
        if let Some((left, top)) = display.origin {
            // The window in the middle of that screen.
            let aside =
                |room: u32, taken: u32| i32::try_from(room.saturating_sub(taken) / 2).unwrap_or(0);
            arguments.push(format!("-WinX={}", left + aside(all, width)));
            arguments.push(format!("-WinY={}", top + aside(high, height)));
        }
    }
    Some(arguments)
}

/// Writes the same into the settings of Unreal Tournament 3. It takes no
/// notice of its command line: a window opened in the size of the last one,
/// and one that was closed while it was still starting left it the size of
/// its splash, 954 x 508, for good. After a window the full screen was one
/// too, with its frame and the bar of the desktop. Seen on Linux on
/// 2026-12-29. On a Mac Deck16 lays the window itself.
pub fn lay_picture(
    game: &str,
    place: &Place,
    screen: Screen,
    display: Option<Display>,
) -> io::Result<()> {
    let Some(display) = display.filter(|_| cfg!(not(target_os = "macos")) && game == "ut3") else {
        return Ok(());
    };
    let (width, height) = picture(screen, display);
    let covers = screen == Screen::Fullscreen && frame(screen, Some(display)).is_none();
    let covers = if covers { "True" } else { "False" };
    for folder in crate::online::settings_folders(game, place) {
        let file = folder.join("UTEngine.ini");
        if !file.exists() {
            continue;
        }
        let source = fs::canonicalize(file)?;
        let (text, encoding) = read(&source)?;
        let after = with_value(&text, "SystemSettings", "ResX", &width.to_string());
        let after = with_value(&after, "SystemSettings", "ResY", &height.to_string());
        let after = with_value(&after, "SystemSettings", "Fullscreen", covers);
        if after != text {
            write(&source, &after, encoding)?;
        }
    }
    Ok(())
}

/// The games whose own driver can be told which screen to open on, and
/// whether to read the mouse past the system. OldUnreal's UT2004 and
/// Unreal Gold for the Mac do (their SDL3 driver).
const SDL_PLACED: [&str; 2] = ["ut2004", "unreal"];

/// Tells such a game the screen Deck16 is on (`display`, counted as SDL
/// counts) and how to read the mouse. Its "raw input" reads the mouse and
/// the keyboard straight from the devices; macOS asks the user once for
/// "Input Monitoring" before it allows that, so it is only switched on when
/// the user wants it. Other games are left alone. `size` is that of the
/// screen in its own pixels.
pub fn prepare_sdl(
    game: &str,
    place: &Place,
    display: Option<u32>,
    size: Option<(u32, u32)>,
    raw_input: bool,
) -> io::Result<()> {
    if !cfg!(target_os = "macos") || !SDL_PLACED.contains(&game) {
        return Ok(());
    }
    let Some(file) = &place.settings else {
        return Ok(());
    };
    let (source, fresh) = if file.exists() {
        (fs::canonicalize(file)?, None)
    } else {
        match defaults(place, file) {
            Some(defaults) => (defaults, Some(file.as_path())),
            None => return Ok(()),
        }
    };
    let (text, encoding) = read(&source)?;
    let section = SECTIONS[0];
    let index = display.map_or_else(|| "-1".to_owned(), |index| index.to_string());
    let mode = if raw_input {
        "SDL3_INPUT_RawInput"
    } else {
        "SDL3_INPUT_Standard"
    };
    let after = with_value(&text, section, "PreferredDisplayID", &index);
    let mut after = with_value(&after, section, "MouseInputMode", mode);
    if let Some(size) = size {
        after = with_size_of_screen(&after, section, size);
    }
    // As a desktop of its own it always goes to the main screen, whatever
    // it is told. On another one it has to take the screen for itself.
    let own_desktop = yes(display.is_none_or(|index| index == 0));
    after = with_value(&after, section, "UseVirtualModeSwitching", own_desktop);
    if fresh.is_none() && after == text {
        return Ok(());
    }
    write(fresh.unwrap_or(&source), &after, encoding)
}

fn yes(it: bool) -> &'static str {
    match it {
        true => "True",
        false => "False",
    }
}

/// What Deck16 keeps in the settings of a game to know a size of its own.
const SIZE_MARK: &str = "Deck16FullscreenSize";
/// The same for the size of its window.
const WINDOW_MARK: &str = "Deck16WindowSize";

/// The full screen in the size of the screen the game opens on, until
/// somebody chooses another one. One that came from Deck16, that the screen
/// has no room for or that the game comes with is nobody's choice. Neither is
/// that of its window, which the games put there when they lose the screen.
/// The window goes along the same way, at three quarters of the screen: these
/// games count in pixels, and the window they come with is a quarter of a
/// sharp screen, too small to read its menu.
fn with_size_of_screen(text: &str, section: &str, (width, height): (u32, u32)) -> String {
    let number = |key: &str| value_of(text, section, key)?.parse::<u32>().ok();
    let there = number("FullscreenViewportX").zip(number("FullscreenViewportY"));
    let window = number("WindowedViewportX").zip(number("WindowedViewportY"));
    let nobodys = there.is_none_or(|(x, y)| {
        x <= OLD_WIDTH
            || there == window
            || x > width
            || y > height
            || value_of(text, section, SIZE_MARK) == Some(&*format!("{x}x{y}"))
    });
    let mut after = text.to_owned();
    let mut lay = |key: &str, value: String| after = with_value(&after, section, key, &value);
    if nobodys {
        lay("FullscreenViewportX", width.to_string());
        lay("FullscreenViewportY", height.to_string());
        lay(SIZE_MARK, format!("{width}x{height}"));
    }
    // A window larger than the screen slides over to the next one. Before
    // Deck16 kept a mark for the window it gave it three quarters of some
    // screen in the shape of today's: without a mark, such a one is its own.
    let mark = value_of(text, section, WINDOW_MARK);
    let nobodys = window.is_none_or(|(x, y)| {
        x <= OLD_WIDTH
            || x > width
            || there == window
            || (mark.is_none() && y == x / 16 * 9)
            || mark == Some(&*format!("{x}x{y}"))
    });
    if nobodys {
        let wide = width / 4 * 3;
        let high = wide / 16 * 9;
        lay("WindowedViewportX", wide.to_string());
        lay("WindowedViewportY", high.to_string());
        lay(WINDOW_MARK, format!("{wide}x{high}"));
    }
    after
}

/// Below this a size can only be the game's own choice of long ago.
const OLD_WIDTH: u32 = 1280;

/// The sizes of a game that counts in pixels, unless somebody has chosen them.
pub(crate) fn with_size(text: &str, section: &str, (width, height): (u32, u32)) -> String {
    let window = width / 4 * 3;
    let sizes = [
        ("FullscreenViewport", width, height),
        ("WindowedViewport", window, window / 16 * 9),
    ];
    let mut text = text.to_owned();
    for (name, x, y) in sizes {
        let key = format!("{name}X");
        let old = value_of(&text, section, &key).and_then(|value| value.parse().ok());
        // The size of a fresh settings file is Deck16's, not a choice.
        let ours =
            name == "WindowedViewport" && value_of(&text, section, &key) == Some(WINDOW[0].1);
        // Neither is the one of a full screen that was a window laid over
        // the screen, see [`lay_window`]: as large as the screen, with a
        // frame around it, it would reach beyond it.
        let high = value_of(&text, section, &format!("{name}Y"));
        let laid = name == "WindowedViewport"
            && old.zip(high).is_some_and(|(wide, high): (u32, &str)| {
                value_of(&text, section, WINDOW_MARK) == Some(&*format!("{wide}x{high}"))
                    || (wide >= width && high.parse().is_ok_and(|high: u32| high + 120 >= height))
            });
        if ours || laid || old.is_none_or(|old: u32| old < OLD_WIDTH) {
            text = with_value(&text, section, &key, &x.to_string());
            text = with_value(&text, section, &format!("{name}Y"), &y.to_string());
        }
    }
    text
}

/// Reads a settings file of a game.
pub(crate) fn read(path: &Path) -> io::Result<(String, Encoding)> {
    let refused = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why.to_owned());
    if fs::metadata(path)?.len() > MAX_BYTES {
        return Err(refused("the settings file is far too large"));
    }
    decode(&fs::read(path)?).ok_or_else(|| refused("the settings file cannot be read"))
}

/// Writes a settings file in one go: it is there as a whole or not at all.
/// Keys the user changed by hand stay as they are.
pub(crate) fn write(target: &Path, text: &str, encoding: Encoding) -> io::Result<()> {
    write_as_is(
        target,
        &crate::expert::keep_hand_made(target, text),
        encoding,
    )
}

/// The same, for what the user wrote.
pub(crate) fn write_as_is(target: &Path, text: &str, encoding: Encoding) -> io::Result<()> {
    replace(target, &encode(text, encoding))
}

/// Writes a file so that it is never there by half.
pub(crate) fn replace(target: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(directory) = target.parent() {
        fs::create_dir_all(directory)?;
    }
    let mut name = target.file_name().unwrap_or_default().to_owned();
    name.push(".deck16-tmp");
    let temporary = target.with_file_name(name);
    let written = fs::write(&temporary, bytes).and_then(|()| {
        if let Ok(old) = fs::metadata(target) {
            fs::set_permissions(&temporary, old.permissions())?;
        }
        crate::patient::rename(&temporary, target)
    });
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// The defaults the game makes its settings file from: `Default.ini` next
/// to `UT2004.ini`, `DefaultOSX.ini` next to `UnrealOSX.ini`.
pub(crate) fn defaults(place: &Place, file: &Path) -> Option<PathBuf> {
    let program = match place.executable.file_stem()?.to_str()? {
        // The programs for Linux are not called what their settings are.
        name if name.starts_with("ut-bin") => "UnrealTournament",
        name if name.starts_with("unreal-bin") => "Unreal",
        name => name,
    };
    let rest = file.file_name()?.to_str()?.strip_prefix(program)?;
    let name = format!("Default{rest}");
    let beside = place.executable.parent()?;
    [
        beside.join(&name),
        beside.join("System").join(&name),
        beside.join("../Resources/System").join(&name),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

#[derive(Clone, Copy)]
pub(crate) enum Encoding {
    /// One byte for each character, whatever the code page.
    Bytes,
    Utf16Le,
}

/// Reads the text so that every part left alone is written back unchanged.
fn decode(bytes: &[u8]) -> Option<(String, Encoding)> {
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = rest
            .chunks(2)
            .map(|pair| Some(u16::from_le_bytes(pair.try_into().ok()?)))
            .collect::<Option<_>>()?;
        return Some((String::from_utf16(&units).ok()?, Encoding::Utf16Le));
    }
    if bytes.contains(&0) {
        return None;
    }
    Some((
        bytes.iter().map(|&byte| char::from(byte)).collect(),
        Encoding::Bytes,
    ))
}

pub(crate) fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Bytes => text.chars().map(byte_of).collect(),
        Encoding::Utf16Le => [0xff, 0xfe]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect(),
    }
}

/// The byte for a character in a file that has one byte for each. What
/// `decode` made from bytes comes back as it was. What somebody typed or
/// pasted into such a file since may have no byte at all. The signs of the
/// western code page of Windows get the one they have there, where these
/// games come from; for the rest a question mark stands in, as Windows does
/// it. Never a part of the character's number: that could be a zero or the
/// end of a line.
fn byte_of(c: char) -> u8 {
    const WESTERN: [(char, u8); 27] = [
        ('\u{20ac}', 0x80),
        ('\u{201a}', 0x82),
        ('\u{0192}', 0x83),
        ('\u{201e}', 0x84),
        ('\u{2026}', 0x85),
        ('\u{2020}', 0x86),
        ('\u{2021}', 0x87),
        ('\u{02c6}', 0x88),
        ('\u{2030}', 0x89),
        ('\u{0160}', 0x8a),
        ('\u{2039}', 0x8b),
        ('\u{0152}', 0x8c),
        ('\u{017d}', 0x8e),
        ('\u{2018}', 0x91),
        ('\u{2019}', 0x92),
        ('\u{201c}', 0x93),
        ('\u{201d}', 0x94),
        ('\u{2022}', 0x95),
        ('\u{2013}', 0x96),
        ('\u{2014}', 0x97),
        ('\u{02dc}', 0x98),
        ('\u{2122}', 0x99),
        ('\u{0161}', 0x9a),
        ('\u{203a}', 0x9b),
        ('\u{0153}', 0x9c),
        ('\u{017e}', 0x9e),
        ('\u{0178}', 0x9f),
    ];
    u8::try_from(u32::from(c)).unwrap_or_else(|_| {
        let known = WESTERN.iter().find(|(sign, _)| *sign == c);
        known.map_or(b'?', |(_, byte)| *byte)
    })
}

fn has_section(text: &str, section: &str) -> bool {
    let header = format!("[{section}]");
    text.lines()
        .any(|line| line.trim().eq_ignore_ascii_case(&header))
}

/// The value of a key in one section. Where the key stands twice, the games
/// take the last; the settings UT2004 comes with have one like that.
pub(crate) fn value_of<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let header = format!("[{section}]");
    text.lines()
        .skip_while(|line| !line.trim().eq_ignore_ascii_case(&header))
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .filter_map(|line| line.split_once('='))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case(key))
        .last()
        .map(|(_, value)| value.trim())
}

/// The text with one value set in one section. A section that is not there
/// is not added.
pub(crate) fn with_value(text: &str, section: &str, key: &str, value: &str) -> String {
    let header = format!("[{section}]");
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    let Some(start) = lines
        .iter()
        .position(|line| line.trim().eq_ignore_ascii_case(&header))
    else {
        return text.to_owned();
    };
    let ending = if lines[start].ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .map_or(lines.len(), |length| start + 1 + length);
    let found = lines[start + 1..end].iter().rposition(|line| {
        line.split_once('=')
            .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(key))
    });
    match found {
        Some(at) => {
            let line = &mut lines[start + 1 + at];
            let same = line
                .split_once('=')
                .is_some_and(|(_, old)| old.trim().eq_ignore_ascii_case(value));
            if !same {
                *line = format!("{key}={value}{ending}");
            }
        }
        None => {
            if !lines[start].ends_with('\n') {
                lines[start].push('\n');
            }
            lines.insert(start + 1, format!("{key}={value}{ending}"));
        }
    }
    lines.concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreal_gold_for_linux_opens_as_wished_from_its_first_start() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place {
            executable: dir.path().join("unreal-bin-amd64"),
            settings: Some(dir.path().join("UnrealLinux.ini")),
            data_dir: dir.path().to_owned(),
            install_dir: dir.path().to_owned(),
        };
        put(
            &dir.path().join("DefaultLinux.ini"),
            b"[Engine.Engine]\r\nViewportManager=SDL2Drv.SDL2Client\r\n[SDL2Drv.SDL2Client]\r\nStartupFullscreen=False\r\nCaptureMouse=True\r\n",
        );
        prepare(&place, Screen::Fullscreen, Some((1920, 1080))).unwrap();
        let text = fs::read_to_string(place.settings.unwrap()).unwrap();
        let value = |section, key| value_of(&text, section, key);
        assert_eq!(
            value("Engine.Engine", "ViewportManager"),
            Some("SDLDrv.SDLClient")
        );
        assert_eq!(value("SDLDrv.SDLClient", "StartupFullscreen"), Some("True"));
        assert_eq!(value("SDLDrv.SDLClient", "CaptureMouse"), Some("True"));
        // What the game has written itself stays as it is.
        assert_eq!(with_driver_of_today(&text), text);
    }

    #[test]
    fn a_character_without_a_byte_never_breaks_a_file() {
        // Every byte comes back as it was.
        let all: Vec<u8> = (1..=255).collect();
        let (text, encoding) = decode(&all).unwrap();
        assert_eq!(encode(&text, encoding), all);
        // What was pasted from a page: quotes and dashes as Windows has
        // them, a question mark for what it has not. The number of a
        // character cut to a byte would be a zero or the end of a line.
        let pasted = "Name=\u{201c}A\u{201d}\u{2026}\u{2013}\u{0142}\u{0100}\u{010a}\u{1f600}\n";
        let bytes = encode(pasted, Encoding::Bytes);
        assert_eq!(bytes, b"Name=\x93A\x94\x85\x96????\n");
        assert!(decode(&bytes).is_some(), "it can be read again");
    }

    #[test]
    fn of_two_lines_with_one_key_the_last_counts() {
        let text = "[A]\nSync=False\nUse=1\nSync=False\n[B]\nSync=No\n";
        let set = with_value(text, "A", "Sync", "True");
        assert_eq!(set, "[A]\nSync=False\nUse=1\nSync=True\n[B]\nSync=No\n");
        assert_eq!(value_of(&set, "a", "sync"), Some("True"));
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn ut2004_is_told_its_screen_and_keeps_the_system_mouse() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("UT2004.app/Contents/MacOS");
        let system = dir.path().join("UT2004.app/Contents/Resources/System");
        fs::create_dir_all(&program).unwrap();
        fs::create_dir_all(&system).unwrap();
        fs::write(
            system.join("Default.ini"),
            "[SDLDrv.SDLClient]\nStartupFullscreen=True\n",
        )
        .unwrap();
        let place = Place {
            executable: program.join("UT2004"),
            settings: Some(dir.path().join("data/System/UT2004.ini")),
            data_dir: dir.path().join("data"),
            install_dir: dir.path().to_owned(),
        };
        prepare_sdl("ut2004", &place, Some(1), Some((1920, 1080)), false).unwrap();
        let text = fs::read_to_string(place.settings.as_ref().unwrap()).unwrap();
        assert_eq!(
            value_of(&text, "SDLDrv.SDLClient", "PreferredDisplayID"),
            Some("1")
        );
        assert_eq!(
            value_of(&text, "SDLDrv.SDLClient", "MouseInputMode"),
            Some("SDL3_INPUT_Standard")
        );
        assert_eq!(
            value_of(&text, "SDLDrv.SDLClient", "StartupFullscreen"),
            Some("True")
        );
        prepare_sdl("ut2004", &place, None, None, true).unwrap();
        let text = fs::read_to_string(place.settings.as_ref().unwrap()).unwrap();
        assert_eq!(
            value_of(&text, "SDLDrv.SDLClient", "PreferredDisplayID"),
            Some("-1")
        );
        assert_eq!(
            value_of(&text, "SDLDrv.SDLClient", "MouseInputMode"),
            Some("SDL3_INPUT_RawInput")
        );
        // Any other game stays as it is.
        let other = Place {
            executable: program.join("UT"),
            ..place.clone()
        };
        fs::remove_file(place.settings.as_ref().unwrap()).unwrap();
        prepare_sdl("ut99", &other, Some(1), None, false).unwrap();
        assert!(!place.settings.as_ref().unwrap().exists());
    }

    #[test]
    fn the_full_screen_goes_along_with_the_screen_until_somebody_chooses() {
        let full = |text: &str| {
            let of = |key| value_of(text, "A", key).unwrap().to_owned();
            (of("FullscreenViewportX"), of("FullscreenViewportY"))
        };
        let pair = |x: &str, y: &str| (x.to_owned(), y.to_owned());
        let text = "[A]\nWindowedViewportX=2592\nWindowedViewportY=1458\nFullscreenViewportX=1280\nFullscreenViewportY=720\n";
        let second = with_size_of_screen(text, "A", (1920, 1080));
        assert_eq!(full(&second), pair("1920", "1080"));
        assert_eq!(value_of(&second, "A", "WindowedViewportX"), Some("1440"));
        let back = with_size_of_screen(&second, "A", (3456, 2234));
        assert_eq!(full(&back), pair("3456", "2234"));
        let chosen = with_value(&back, "A", "FullscreenViewportX", "1920");
        let chosen = with_value(&chosen, "A", "FullscreenViewportY", "1200");
        let kept = with_size_of_screen(&chosen, "A", (3456, 2234));
        assert_eq!(full(&kept), pair("1920", "1200"));
        // Left there when the game lost the screen.
        let lost = with_value(&kept, "A", "WindowedViewportX", "1920");
        let lost = with_value(&lost, "A", "WindowedViewportY", "1200");
        let again = with_size_of_screen(&lost, "A", (3456, 2234));
        assert_eq!(full(&again), pair("3456", "2234"));
        // No room for it there.
        let small = with_size_of_screen(&kept, "A", (1920, 1080));
        assert_eq!(full(&small), pair("1920", "1080"));
    }

    #[test]
    fn the_window_goes_along_with_the_screen_until_somebody_chooses() {
        let window = |text: &str| {
            let of = |key| value_of(text, "A", key).unwrap().to_owned();
            (of("WindowedViewportX"), of("WindowedViewportY"))
        };
        let pair = |x: &str, y: &str| (x.to_owned(), y.to_owned());
        // What the game comes with is a quarter of a sharp screen.
        let text = "[A]\nWindowedViewportX=1280\nWindowedViewportY=720\nFullscreenViewportX=3456\nFullscreenViewportY=2234\n";
        let sharp = with_size_of_screen(text, "A", (3456, 2234));
        assert_eq!(window(&sharp), pair("2592", "1458"));
        // On the next screen Deck16's own size is nobody's choice.
        let second = with_size_of_screen(&sharp, "A", (1920, 1080));
        assert_eq!(window(&second), pair("1440", "810"));
        let back = with_size_of_screen(&second, "A", (3456, 2234));
        assert_eq!(window(&back), pair("2592", "1458"));
        // A size somebody pulled the window to stays.
        let chosen = with_value(&back, "A", "WindowedViewportX", "2000");
        let chosen = with_value(&chosen, "A", "WindowedViewportY", "1200");
        let kept = with_size_of_screen(&chosen, "A", (3456, 2234));
        assert_eq!(window(&kept), pair("2000", "1200"));
        // Until the screen has no room for it.
        let small = with_size_of_screen(&kept, "A", (1920, 1080));
        assert_eq!(window(&small), pair("1440", "810"));
        // From before Deck16 kept a mark: three quarters of the other screen.
        let before = "[A]\nWindowedViewportX=1440\nWindowedViewportY=810\nFullscreenViewportX=3456\nFullscreenViewportY=2160\n";
        let moved = with_size_of_screen(before, "A", (3456, 2234));
        assert_eq!(window(&moved), pair("2592", "1458"));
    }

    #[test]
    fn the_first_full_screen_is_as_large_as_the_screen() {
        let text = "[WinDrv.WindowsClient]\nWindowedViewportX=1600\nFullscreenViewportX=1024\nFullscreenViewportY=768\n";
        assert_eq!(
            with_full_size(text, (2560, 1440)),
            "[WinDrv.WindowsClient]\nWindowedViewportX=1600\nFullscreenViewportX=2560\nFullscreenViewportY=1440\n"
        );
    }

    /// The whole way on Windows itself.
    #[cfg(windows)]
    #[test]
    fn only_the_first_start_on_windows_gets_the_size_of_the_screen() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place {
            install_dir: dir.path().to_owned(),
            data_dir: dir.path().to_owned(),
            executable: dir.path().join("Unreal.exe"),
            settings: Some(dir.path().join("Unreal.ini")),
        };
        fs::write(
            dir.path().join("Default.ini"),
            "[FirstRun]\r\nFirstRun=yes\r\n[WinDrv.WindowsClient]\r\nFullscreenViewportX=1024\r\nFullscreenViewportY=768\r\n",
        )
        .unwrap();
        let file = dir.path().join("Unreal.ini");
        let size = || {
            let text = fs::read_to_string(&file).unwrap();
            value_of(&text, "WinDrv.WindowsClient", "FullscreenViewportX")
                .unwrap()
                .to_owned()
        };
        prepare(&place, Screen::Fullscreen, Some((2560, 1440))).unwrap();
        assert_eq!(size(), "2560");
        // Chosen in the game since then.
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, text.replace("2560", "1600").replace("1440", "900")).unwrap();
        prepare(&place, Screen::Fullscreen, Some((2560, 1440))).unwrap();
        assert_eq!(size(), "1600");
    }

    #[test]
    fn no_window_of_1999_asks_for_the_graphics() {
        let dir = tempfile::tempdir().unwrap();
        let program = |name: &str| dir.path().join(name);
        let fresh = "[FirstRun]\r\nFirstRun=0\r\n\r\n[Engine.Engine]\r\nGameRenderDevice=OpenGLDrv.OpenGLRenderDevice\r\n";
        let device = |text: &str| {
            value_of(text, "Engine.Engine", "GameRenderDevice")
                .unwrap()
                .to_owned()
        };
        let first = |text: &str| value_of(text, "FirstRun", "FirstRun").unwrap().to_owned();
        // Nothing is named that the game does not have.
        let after = already_set_up(&program("UnrealTournament.exe"), fresh);
        assert_eq!(first(&after), "469");
        assert_eq!(device(&after), "OpenGLDrv.OpenGLRenderDevice");
        fs::write(dir.path().join("D3D11Drv.dll"), "").unwrap();
        let after = already_set_up(&program("UnrealTournament.exe"), fresh);
        assert_eq!(device(&after), "D3D11Drv.D3D11RenderDevice");
        // Answered before the patch came: the answer stays.
        let older = fresh.replace("=0", "=436");
        let after = already_set_up(&program("UnrealTournament.exe"), &older);
        assert_eq!(first(&after), "469");
        assert_eq!(device(&after), "OpenGLDrv.OpenGLRenderDevice");
        let after = already_set_up(&program("Unreal.exe"), &fresh.replace("=0", "=yes"));
        assert_eq!(first(&after), "227");
        assert_eq!(device(&after), "OpenGLDrv.OpenGLRenderDevice");
        assert_eq!(already_set_up(&program("UT2004.exe"), fresh), fresh);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_mod_made_on_windows_gets_the_window_and_the_mouse_of_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place {
            install_dir: dir.path().to_owned(),
            data_dir: dir.path().to_owned(),
            executable: dir.path().join("UT2004"),
            settings: Some(dir.path().join("UT2004.ini")),
        };
        fs::write(
            dir.path().join("UT2004.ini"),
            "[URL]\r\nPort=7777\r\n\r\n[SDLDrv.SDLClient]\r\nCaptureMouse=True\r\n\r\n[Other]\r\nA=1\r\n",
        )
        .unwrap();
        let file = dir.path().join("Mod.ini");
        fs::write(
            &file,
            "[Engine.Engine]\r\nViewportManager=WinDrv.WindowsClient\r\n[WinDrv.WindowsClient]\r\nStartupFullscreen=False\r\n",
        )
        .unwrap();
        for _ in 0..2 {
            prepare_mod(&place, &file, Screen::Fullscreen, None).unwrap();
            let text = fs::read_to_string(&file).unwrap();
            let value = |key| value_of(&text, "SDLDrv.SDLClient", key);
            assert_eq!(value("CaptureMouse"), Some("True"));
            assert_eq!(value("StartupFullscreen"), Some("True"));
            assert_eq!(text.matches("SDLDrv").count(), 1);
            assert!(!text.contains("[Other]"));
        }
    }

    #[test]
    fn a_mod_that_names_only_its_changes_gets_whole_settings() {
        let game =
            "[Engine.Engine]\r\nConsole=XInterface.ExtendedConsole\r\nProduct=UT2004\r\n\r\n\
            [Core.System]\r\nPaths=../Maps/*.ut2\r\nPaths=../System/*.u\r\n\
            [SDLDrv.SDLClient]\r\nCaptureMouse=True\r\n";
        let its =
            "[Core.System]\n-Paths=../Maps/*.ut2\n+Paths=../Mod/Maps/*.ut2\n+Paths=../System/*.u\n\
            [Engine.Engine]\nConsole=Mod.Console\n;Product=Mod\n[Mod.Game]\nRounds=3\n";
        let text = with_changes(game, its);
        let value = |section, key| value_of(&text, section, key);
        assert_eq!(value("Engine.Engine", "Console"), Some("Mod.Console"));
        assert_eq!(value("Engine.Engine", "Product"), Some("UT2004"));
        assert_eq!(value("SDLDrv.SDLClient", "CaptureMouse"), Some("True"));
        assert_eq!(value("Mod.Game", "Rounds"), Some("3"));
        let paths: Vec<_> = text.lines().filter(|l| l.starts_with("Paths")).collect();
        assert_eq!(paths, ["Paths=../System/*.u", "Paths=../Mod/Maps/*.ut2"]);
    }

    #[test]
    fn ut2003_opens_as_a_window_of_the_whole_screen_to_be_laid() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("UT2003.ini");
        fs::write(
            &file,
            "[WinDrv.WindowsClient]\nStartupFullscreen=True\nWindowedViewportX=640\n",
        )
        .unwrap();
        let place = Place {
            executable: dir.path().join("UT2003.exe"),
            settings: Some(file.clone()),
            data_dir: dir.path().to_owned(),
            install_dir: dir.path().to_owned(),
        };
        lay_window("ut2003", &place, (2560, 1440)).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let client = "WinDrv.WindowsClient";
        assert_eq!(value_of(&text, client, "StartupFullscreen"), Some("False"));
        assert_eq!(value_of(&text, client, "WindowedViewportX"), Some("2560"));
        assert_eq!(value_of(&text, client, "WindowedViewportY"), Some("1440"));
        // The others read the command line, or open where they are told.
        fs::write(&file, "x").unwrap();
        lay_window("ut2004", &place, (2560, 1440)).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "x");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_full_screen_stays_below_the_camera() {
        let here = Display {
            size: (3456, 2234),
            origin: Some((0, 0)),
            sharp: true,
            camera: 66,
            hertz: None,
        };
        let screens = Screens {
            main: here,
            here,
            here_index: Some(0),
        };
        let full = Some(Screen::Fullscreen);
        assert_eq!(display_for("ut2004", full, &screens).size, (3456, 2160));
        // This one is told the size of the desktop itself.
        assert_eq!(display_for("ut99", full, &screens).size, (3456, 2234));
        // Halved after that, so that both ends still meet the edges.
        let laid = here.below_camera().coarse();
        assert_eq!((laid.size, laid.origin), ((1728, 1084), Some((0, 33))));
        // A window can be put anywhere.
        let window = display_for("ut2004", Some(Screen::Window), &screens);
        assert_eq!(window.size, (3456, 2234));
    }

    const BUILT_IN: Display = Display {
        size: (3456, 2234),
        origin: Some((0, 0)),
        sharp: true,
        camera: 0,
        hertz: None,
    };
    /// A plain screen to the left of the main one.
    const SECOND: Display = Display {
        size: (1920, 1080),
        origin: Some((-1920, 37)),
        sharp: false,
        camera: 0,
        hertz: None,
    };

    #[test]
    fn a_mod_with_settings_of_its_own_gets_the_size_of_the_screen() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("KFMod20.ini");
        // Nothing of its own: that is for the game to make.
        let place = Place {
            install_dir: dir.path().to_owned(),
            data_dir: dir.path().to_owned(),
            executable: dir.path().join("UT2004"),
            settings: None,
        };
        prepare_mod(&place, &file, Screen::Fullscreen, None).unwrap();
        assert!(!file.exists());
        let own = "[Engine.Engine]\nViewportManager=SDLDrv.SDLClient\n[SDLDrv.SDLClient]\nFullscreenViewportX=800\nFullscreenViewportY=600\n";
        fs::write(dir.path().join("default.ini"), own).unwrap();
        prepare_mod(&place, &file, Screen::Fullscreen, Some((3456, 2234))).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let value = |key| value_of(&text, "SDLDrv.SDLClient", key);
        assert_eq!(value("FullscreenViewportX"), Some("3456"));
        assert_eq!(value("StartupFullscreen"), Some("True"));
        // What somebody has chosen since then stays.
        fs::write(&file, own.replace("=800", "=1920").replace("=600", "=1200")).unwrap();
        prepare_mod(&place, &file, Screen::Window, Some((3456, 2234))).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("FullscreenViewportX=1920\n"));
        assert!(text.contains("FullscreenViewportY=1200\n"));
    }

    #[test]
    fn unreal_ii_takes_a_full_screen_of_its_days_on_a_sharp_main_screen() {
        if !cfg!(target_os = "macos") {
            return;
        }
        let full = Some(Screen::Fullscreen);
        let on_main = Screens {
            main: BUILT_IN,
            here: BUILT_IN,
            here_index: Some(0),
        };
        let own = display_for("unreal2", full, &on_main);
        assert_eq!(
            (own.size, own.origin, own.sharp),
            ((1280, 800), None, false)
        );
        // No window is laid for it: the game does it all.
        assert_eq!(frame(Screen::Fullscreen, Some(own)), None);
        // In that size, whatever its settings said: the one it comes with
        // has no room on the screen.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Unreal2.ini");
        let came = "[WinDrv.WindowsClient]\nStartupFullscreen=False\nFullscreenViewportX=1920\nFullscreenViewportY=1080\n[D3DDrv.D3DRenderDevice]\nUseVSync=True\nDesiredRefreshRate=60\n";
        fs::write(&file, came).unwrap();
        let place = Place {
            executable: dir.path().join("Unreal2.exe"),
            settings: Some(file.clone()),
            data_dir: dir.path().to_owned(),
            install_dir: dir.path().to_owned(),
        };
        assert!(takes_full_screen("unreal2", own.size));
        lay_full_screen("unreal2", &place, own.size, Some(120)).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let value = |key| value_of(&text, "WinDrv.WindowsClient", key);
        assert_eq!(value("StartupFullscreen"), Some("True"));
        assert_eq!(value("FullscreenViewportX"), Some("1280"));
        assert_eq!(value("FullscreenViewportY"), Some("800"));
        // At the beat of the screen: with the 60 the game comes with, a
        // screen with 120 would show every second picture only.
        assert_eq!(
            value_of(&text, "D3DDrv.D3DRenderDevice", "DesiredRefreshRate"),
            Some("120")
        );
        // A screen that does not say its beat leaves the game's own.
        fs::write(&file, came).unwrap();
        lay_full_screen("unreal2", &place, own.size, None).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(
            value_of(&text, "D3DDrv.D3DRenderDevice", "DesiredRefreshRate"),
            Some("60")
        );
        // Never run: it would go back to 800 x 600 by itself, once. Told that
        // it has run, it keeps the size, with the details it would have taken.
        let fresh = came.replace('\n', "\r\n");
        let fresh = format!("[FirstRun]\r\nFirstRun=0\r\n{fresh}");
        let fresh = fresh.replace("StartupFull", "TextureDetail=High\r\nStartupFull");
        let details = |text: &str| {
            fs::write(&file, text).unwrap();
            lay_full_screen("unreal2", &place, own.size, None).unwrap();
            let text = fs::read_to_string(&file).unwrap();
            ["FirstRun FirstRun", "WinDrv.WindowsClient TextureDetail"].map(|name| {
                let (section, key) = name.split_once(' ').unwrap();
                value_of(&text, section, key).unwrap().to_owned()
            })
        };
        assert_eq!(details(&fresh), ["2001", "Medium"]);
        // What somebody chose after that stays.
        let run = fresh.replace("FirstRun=0", "FirstRun=2001");
        assert_eq!(details(&run), ["2001", "High"]);
        // Not for another size, and not for another game.
        fs::write(&file, came).unwrap();
        assert!(!takes_full_screen("unreal2", (1728, 1084)));
        assert!(!takes_full_screen("ut2003", own.size));
        lay_full_screen("unreal2", &place, (1728, 1084), Some(120)).unwrap();
        lay_full_screen("ut2003", &place, own.size, Some(120)).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), came);
        // XMP, a window, the launcher on another screen and a main screen
        // that is not sharp: a window as before.
        let laid = laid_display("unreal2", full, &on_main);
        assert_eq!(laid.size.0, 1728);
        let window = Some(Screen::Window);
        assert_eq!(
            display_for("unreal2", window, &on_main),
            laid_display("unreal2", window, &on_main)
        );
        let away = Screens {
            here: SECOND,
            here_index: Some(1),
            ..on_main
        };
        assert_eq!(
            display_for("unreal2", full, &away),
            laid_display("unreal2", full, &away)
        );
        let plain = Screens {
            main: SECOND,
            here: SECOND,
            here_index: Some(0),
        };
        assert_eq!(
            display_for("unreal2", full, &plain),
            laid_display("unreal2", full, &plain)
        );
        // No other game.
        assert_eq!(
            display_for("ut2003", full, &on_main),
            laid_display("ut2003", full, &on_main)
        );
    }

    #[test]
    fn a_game_is_told_the_size_of_the_screen_it_opens_on() {
        let screens = Screens {
            main: BUILT_IN,
            here: SECOND,
            here_index: Some(1),
        };
        let window = Some(Screen::Window);
        let placed = display_for("ut4", window, &screens);
        let stays = display_for("ut2004", window, &screens);
        if cfg!(target_os = "macos") {
            // Sent to where the launcher is, and counted as that screen counts.
            assert_eq!(placed, SECOND);
            // Its window opens on the main screen whatever it is told; only
            // its full screen finds the way, and needs the size from there.
            assert_eq!(stays.size, BUILT_IN.size);
            let full = display_for("ut2004", Some(Screen::Fullscreen), &screens);
            assert_eq!(full.size, SECOND.size);
            // These open on the main screen whatever they are told.
            let old = display_for("ut99", window, &screens);
            assert_eq!((old.size, old.origin), (BUILT_IN.size, None));
        } else {
            assert_eq!((placed.size, placed.origin), (BUILT_IN.size, None));
        }
        assert_eq!(stays.origin, None);
        // Too slow for every pixel of a sharp screen.
        let sharp = Screens {
            here: Display {
                origin: Some((3840, 74)),
                ..BUILT_IN
            },
            ..screens
        };
        let slow = display_for("ut3", window, &sharp);
        if cfg!(target_os = "macos") {
            assert_eq!((slow.size, slow.sharp), ((1728, 1117), false));
            assert_eq!(slow.origin, Some((1920, 37)));
            assert_eq!(display_for("ut3", window, &screens), SECOND);
        }
        // Nobody here to lay a full screen on the second one. So it goes to
        // the main one, where it is as coarse as on any sharp one.
        let full = display_for("ut4", Some(Screen::Fullscreen), &screens);
        if cfg!(target_os = "macos") {
            assert_eq!((full.size, full.origin), ((1728, 1117), None));
        }
    }

    #[test]
    fn the_game_of_2014_stays_on_the_main_screen() {
        let screens = Screens {
            main: BUILT_IN,
            here: SECOND,
            here_index: Some(1),
        };
        assert_eq!(screens.for_game("ut3"), screens);
        let stays = screens.for_game("ut4");
        if cfg!(target_os = "macos") {
            assert_eq!((stays.here, stays.here_index), (BUILT_IN, Some(0)));
            // Its window is put into the middle of that screen as well.
            let window = display_for("ut4", Some(Screen::Window), &stays);
            assert_eq!(window.origin, BUILT_IN.origin);
        } else {
            assert_eq!(stays, screens);
        }
    }

    #[test]
    fn a_game_of_the_fourth_engine_is_put_on_its_screen() {
        let full = arguments("ut4", Screen::Fullscreen, Some(SECOND)).unwrap();
        assert_eq!(
            full,
            [
                // Laid over the whole screen once it is open.
                "-windowed",
                "-ResX=1920",
                "-ResY=1080",
                "-WinX=-1920",
                "-WinY=37"
            ]
        );
        assert_eq!(
            frame(Screen::Fullscreen, Some(SECOND)),
            Some((-1920, 37, 1920, 1080))
        );
        assert_eq!(frame(Screen::Window, Some(SECOND)), None);
        // Where nobody can lay it the game does what it can by itself.
        let alone = Display {
            origin: None,
            ..BUILT_IN
        };
        let full = arguments("ut4", Screen::Fullscreen, Some(alone)).unwrap();
        assert_eq!(full[0], "-fullscreen");
        assert_eq!(frame(Screen::Fullscreen, Some(alone)), None);
        // The window lies in the middle of that screen.
        let window = arguments("ut4", Screen::Window, Some(SECOND)).unwrap();
        assert_eq!(
            window,
            [
                "-windowed",
                "-ResX=1440",
                "-ResY=810",
                "-WinX=-1680",
                "-WinY=172"
            ]
        );
        // Nowhere to send it: only how large.
        let main = Display {
            origin: None,
            ..BUILT_IN
        };
        let window = arguments("ut3", Screen::Window, Some(main)).unwrap();
        assert_eq!(window, ["-windowed", "-ResX=2592", "-ResY=1458"]);
        assert_eq!(
            arguments("ut4", Screen::Window, None).unwrap(),
            ["-windowed"]
        );
        assert_eq!(arguments("ut99", Screen::Window, Some(SECOND)), None);
    }

    fn place(directory: &Path) -> Place {
        Place {
            install_dir: directory.into(),
            data_dir: directory.join("data"),
            executable: directory.join("Unreal.app/Contents/MacOS/Unreal"),
            settings: Some(directory.join("data/System/UnrealOSX.ini")),
        }
    }

    fn put(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn only_the_one_line_changes() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let file = place.settings.clone().unwrap();
        put(
            &file,
            b"[Other]\r\nStartupFullscreen=True\r\n[SDLDrv.SDLClient]\r\nName=J\xf6rg\r\nstartupfullscreen=True\r\nWindowedViewportX=640\r\n\r\n[Last]\r\nA=1",
        );
        prepare(&place, Screen::Window, None).unwrap();
        assert_eq!(
            fs::read(&file).unwrap(),
            b"[Other]\r\nStartupFullscreen=True\r\n[SDLDrv.SDLClient]\r\nName=J\xf6rg\r\nStartupFullscreen=False\r\nWindowedViewportX=640\r\n\r\n[Last]\r\nA=1"
        );
        prepare(&place, Screen::Fullscreen, None).unwrap();
        assert!(String::from_utf8_lossy(&fs::read(&file).unwrap())
            .contains("\r\nStartupFullscreen=True\r\nWindowedViewportX=640"));
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_file_that_fits_already_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let file = place.settings.clone().unwrap();
        put(&file, b"[SDLDrv.SDLClient]\nStartupFullscreen=true\n");
        let before = fs::metadata(&file).unwrap().modified().unwrap();
        prepare(&place, Screen::Fullscreen, None).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn a_missing_line_is_added_to_its_section() {
        assert_eq!(
            with_value("[A]\nx=1\n[B]\ny=2\n", "A", "z", "3"),
            "[A]\nz=3\nx=1\n[B]\ny=2\n"
        );
        assert_eq!(with_value("[A]", "A", "z", "3"), "[A]\nz=3\n");
        assert_eq!(with_value("[B]\nz=1\n", "A", "z", "3"), "[B]\nz=1\n");
    }

    #[test]
    fn a_size_somebody_chose_stays() {
        let text = "[A]\nFullscreenViewportX=800\nFullscreenViewportY=600\nWindowedViewportX=1920\nWindowedViewportY=1080\n";
        assert_eq!(
            with_size(text, "A", (3456, 2234)),
            "[A]\nFullscreenViewportX=3456\nFullscreenViewportY=2234\nWindowedViewportX=1920\nWindowedViewportY=1080\n"
        );
        assert!(with_size("[A]\n", "A", (3456, 2234)).contains("WindowedViewportX=2592\n"));
        assert_eq!(with_size("[B]\n", "A", (3456, 2234)), "[B]\n");
        // Deck16's own window of a fresh file gives way to the screen's.
        let fresh = "[A]\nWindowedViewportX=1600\nWindowedViewportY=900\n";
        assert!(with_size(fresh, "A", (3456, 2234)).contains("WindowedViewportX=2592\n"));
        // After a full screen that was a window over the whole screen, a
        // window is a window again: on the same screen and on a larger one.
        let laid = "[A]\nWindowedViewportX=1728\nWindowedViewportY=1084\n";
        assert!(with_size(laid, "A", (1728, 1117)).contains("WindowedViewportX=1296\n"));
        let marked =
            "[A]\nDeck16WindowSize=1728x1084\nWindowedViewportX=1728\nWindowedViewportY=1084\n";
        assert!(with_size(marked, "A", (1920, 1080)).contains("WindowedViewportX=1440\n"));
        // What somebody chose on the larger screen stays.
        let chosen =
            "[A]\nDeck16WindowSize=1728x1084\nWindowedViewportX=1500\nWindowedViewportY=900\n";
        assert!(with_size(chosen, "A", (1920, 1080)).contains("WindowedViewportX=1500\n"));
    }

    #[test]
    fn utf_16_stays_utf_16() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let file = place.settings.clone().unwrap();
        let text = "[SDLDrv.SDLClient]\r\nName=Żółw\r\nStartupFullscreen=True\r\n";
        put(&file, &encode(text, Encoding::Utf16Le));
        prepare(&place, Screen::Window, None).unwrap();
        assert_eq!(
            fs::read(&file).unwrap(),
            encode(&text.replace("True", "False"), Encoding::Utf16Le)
        );
    }

    #[test]
    fn before_the_first_start_the_defaults_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        assert!(prepare(&place, Screen::Window, None).is_err());
        let defaults = dir
            .path()
            .join("Unreal.app/Contents/Resources/System/DefaultOSX.ini");
        let text = b"[SDLDrv.SDLClient]\nWindowedViewportX=640\nWindowedViewportY=480\nStartupFullscreen=False\n";
        put(&defaults, text);
        put(&place.executable, b"");
        prepare(&place, Screen::Fullscreen, None).unwrap();
        assert_eq!(
            fs::read_to_string(place.settings.unwrap()).unwrap(),
            "[SDLDrv.SDLClient]\nWindowedViewportX=1600\nWindowedViewportY=900\nStartupFullscreen=True\n"
        );
        assert_eq!(fs::read(&defaults).unwrap(), text);
    }
}
