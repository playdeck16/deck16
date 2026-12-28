// SPDX-License-Identifier: GPL-3.0-only

//! Matches recorded by the games themselves: which there are, how a game is
//! started so that it records one or shows one, what a recording needs to
//! be watched, and how one from somewhere else comes to the others.

use std::fs;
use std::io::{self, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::early_pads;
use crate::install::Cancel;
use crate::online;
use crate::play::{Extra, Installed, Place};
use crate::screen;
use crate::servers::ahead;
use crate::servers::join::{self, Needs};
use crate::xmp_camera;

/// The line of console commands the game runs at its start.
const FILE: &str = "deck16-demo.txt";
/// How the recordings of the games end.
pub const ENDINGS: &[&str] = &["dem", "demo4", "demo"];
/// The games that end their recordings in one way, each with the package
/// that only its own recordings name; a game without one is told by the
/// ending alone. The game that has the packages of another one as well
/// stands before it: Unreal Tournament was built on those of Unreal.
///
/// All of them begin a recording with the list of their packages, in the
/// words Unreal Tournament uses for it. Seen with recordings of each of
/// the six games.
const OWN: &[(&str, &str, Option<&str>)] = &[
    ("dem", "ut99", Some("Botpack")),
    ("dem", "ut2003", Some("UnrealGame")),
    ("dem", "unreal", Some("UnrealShare")),
    // What is set up on the field in XMP: Unreal II itself has no such
    // package, and no recordings.
    ("dem", "unreal2", Some("Deployables")),
    ("demo4", "ut2004", None),
    ("demo", "ut3", Some("UTGame")),
];
/// As much of a recording as is read for what it names: that comes first.
const START: usize = 8 * 1024 * 1024;
/// It is read in pieces of this size, until the map is named.
const PIECE: usize = 256 * 1024;
/// No text of a game is longer, in letters.
const MAX_WORDS: usize = 4_096;
/// More files than any recording names.
const MAX_FILES: usize = 2_000;
/// The longest name Deck16 gives a recording.
const MAX_NAME: usize = 64;
/// How the texts begin that say what a recording needs.
const USES: &str = "USES";
const WELCOME: &str = "WELCOME";
const BEGINNINGS: [&[u8]; 2] = [b"USES GUID=", b"WELCOME LEVEL="];
/// The name Unreal Tournament 2004 is told for a recording. It is a
/// pattern the game fills in itself: the map, then year, month, day and
/// the thousandths of a second since midnight, like
/// `DM-Rankin-2026-12-23-38467123`. So each match gets a file of its own,
/// and none is written over by the next.
const PATTERN: &str = "%m-%td";
/// What Unreal Tournament 3 is told after the name of the map: the day and
/// the thousandths of a second since midnight, which the game fills in, as
/// in `DM-Sentinel-12-24-2026-17263000`. The map Deck16 writes itself: the
/// game's own word for it names the level of its menus, where a game that
/// is started on a map still is when it runs the command. Its pattern with
/// the time of day puts dots into the name, and this one has none.
const PATTERN_3: &str = "%d-%t";
/// The longest packet of a recording of Unreal is far shorter.
const MAX_PACKET: usize = 4_096;
/// A thousandth of a second, as Unreal writes a moment into a recording:
/// a short number, spread over the room of a long one.
const A_MOMENT: [u8; 8] = [0x6f, 0x12, 0x03, 0, 0, 0, 0x50, 0x07];
/// Where Unreal Tournament 3 keeps what is the user's, in their documents.
const OWN_3: &str = "My Games/Unreal Tournament 3/UTGame";
/// And the one of 2014 keeps there.
const OWN_4: &str = "UnrealTournament/Saved";
/// What the game of 2014 is started with to record its matches, and to
/// show a recording by its name. The game knows neither: they are read by
/// what Deck16 lays beside it, see `packaging/wine/near.c`.
const RECORD_4: &str = "-Deck16Record";
const SHOW_4: &str = "-Deck16Replay=";
/// And to show its pictures a second.
const COUNT_4: &str = "-Deck16Fps";

/// Whether that is there to be laid beside the game: it comes with the app
/// for the Mac. The tests go without the file.
fn has_tape() -> bool {
    cfg!(test) || crate::wine::has_nearer()
}
/// The settings of XMP, the part of Unreal II for several, by which its
/// place is told from the one of the game.
const XMP_SETTINGS: &str = "U2XMP";
/// The keys of XMP: the file the game comes with, and the one it keeps
/// beside it for what the player changed, which counts before the first.
const XMP_KEYS: &str = "User.ini";
pub(crate) const XMP_OWN_KEYS: &str = "MyUser.ini";
const INPUT: &str = "Engine.Input";
/// Where the files servers play with can be had from, for the two games
/// that have such a place, and what their names end in there: ut-files.com
/// keeps them for the servers of Unreal Tournament and of Unreal Tournament
/// 2004 to send their visitors to, each file under its own name, packed.
/// Both answered on 2026-12-26. The one for the game of 2003 answers no
/// more, and how the other games keep what servers send was not looked at.
const STORES: [(&str, &str, &str); 2] = [
    ("ut99", "https://uz.ut-files.com/", ".uz"),
    ("ut2004", "https://uz2.ut-files.com/", ".uz2"),
];
/// The command that begins a recording.
pub(crate) const RECORD: &str = "demorec";
/// The keys Deck16 gives that command in XMP, the first that is free. The
/// game comes with nothing on them; the keys with an F are all taken.
const RECORD_KEYS: [&str; 3] = ["N", "B", "X"];
/// The keys XMP is started with to show a recording, see [`watch_keys`].
const WATCH_KEYS: &str = "deck16-watch.ini";
/// What the keys for firing do while a recording made by a server is
/// shown: the next player. The one who is shown in a recording of one's own
/// does not know the command, and nothing happens; there the camera stays
/// on the player, see [`xmp_camera`].
const NEXT_PLAYER: &str = "DemoViewNextPlayer";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Demo {
    /// As the game calls it, without its ending.
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    /// When it was recorded, in seconds since 1970.
    pub time: u64,
    /// Deck16 can start the game with it: its name says nothing the
    /// console would take for something else, and the game shows a
    /// recording it is started with, see [`shows`].
    pub playable: bool,
}

/// Why a recording could not be renamed.
#[derive(Debug, thiserror::Error)]
pub enum DemoError {
    #[error("there is no such recording")]
    Gone,
    #[error("the game cannot be told a recording of that name")]
    Name,
    #[error("there is a recording of that name already")]
    Taken,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Where a game keeps its recordings, and how they end.
///
/// Unreal Tournament and Unreal Tournament 2003 write them where they run,
/// beside their settings. Unreal writes them into `../Demo`, a folder
/// beside that one, and Unreal Tournament 3 into `Demos` in its folder in
/// the user's documents. So does the game of 2014 once it is told to keep
/// them on the disk, each as a folder, see [`in_folders`].
///
/// Unreal II has none: the two places in its program that put a spectator
/// into a recording, and hand the picture to the one who was recorded, are
/// empty. It answers the command with a recording nobody is in, and stays
/// at "LOADING" when it is to show one. Its XMP has both and writes where
/// it runs. Read in the programs of both, see [`made_with`].
fn kept(game: &str, place: &Place) -> Option<(PathBuf, &'static str)> {
    let system = || place.settings.as_ref().and_then(|file| file.parent());
    match game {
        "ut99" | "ut2003" => Some((system()?.to_owned(), "dem")),
        "unreal2" if is_xmp(place) => Some((system()?.to_owned(), "dem")),
        "ut2004" => Some((system()?.parent()?.join("Demos"), "demo4")),
        "unreal" => Some((system()?.parent()?.join("Demo"), "dem")),
        "ut3" => {
            let own = online::documents(place)
                .into_iter()
                .map(|documents| documents.join(OWN_3))
                .find(|own| own.is_dir())?;
            Some((own.join("Demos"), "demo"))
        }
        "ut4" => {
            let own = online::documents(place)
                .into_iter()
                .map(|documents| documents.join(OWN_4))
                .find(|own| own.is_dir())?;
            Some((own.join("Demos"), "demo"))
        }
        _ => None,
    }
}

/// Whether a game keeps each recording as a folder. The one of 2014 does:
/// in it lie the recording under the name of the folder, what it says of
/// itself, and the moments one can jump to.
fn in_folders(game: &str) -> bool {
    game == "ut4"
}

/// The size of everything in a folder.
fn size_of(folder: &Path) -> u64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            Some(match meta.is_dir() {
                true => size_of(&entry.path()),
                false => meta.len(),
            })
        })
        .sum()
}

/// Whether a place is the one of XMP.
fn is_xmp(place: &Place) -> bool {
    let stem = place.settings.as_deref().and_then(Path::file_stem);
    stem.is_some_and(|stem| stem.eq_ignore_ascii_case(XMP_SETTINGS))
}

/// What of a game records and shows matches, where the game itself does
/// not: Unreal II is played alone and can do neither, see [`kept`]. All its
/// recordings are of XMP.
pub fn made_with(game: &str) -> Option<Extra> {
    (game == "unreal2").then_some(Extra::Xmp)
}

/// A game as it is asked for its recordings: at the place of what makes
/// them, see [`made_with`]. `None` where that is not on this machine.
pub fn at(installed: &Installed) -> Option<Installed> {
    match made_with(&installed.game) {
        Some(extra) => {
            let with = installed.clone().with_extra(extra);
            with.ok().map(|(installed, _)| installed)
        }
        None => Some(installed.clone()),
    }
}

/// The folder a game looks in for the file it runs at its start: the one
/// it is run in. Unreal Tournament 3 has its settings elsewhere.
fn run_in<'a>(game: &str, place: &'a Place) -> Option<&'a Path> {
    match game {
        "ut3" => place.executable.parent(),
        _ => place.settings.as_ref()?.parent(),
    }
}

/// One line of that file. The programs for Windows get the line ending of
/// Windows, wherever they run.
fn line(game: &str, command: &str) -> String {
    match game {
        "ut2003" | "ut3" | "unreal2" => format!("{command}\r\n"),
        _ => format!("{command}\n"),
    }
}

/// When a game is told of the recording it is to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// In the file it runs at its start.
    AtStart,
    /// Once its picture stands, by what Deck16 loads into it, see
    /// [`early_pads::asks_later`].
    Later,
}

/// How Deck16 has a game show a recording, if it can. Unreal Tournament
/// 2004 is not told at its start, not reliably: it loads the map right
/// after its window has opened, and in about every third start on a Mac
/// that window stayed black to the end, with the game drawing on behind it.
/// Its settings and its log were the same in a black start and in a good
/// one, and neither its start on its empty level nor SDL's waiting for the
/// window changed that. It is asked later instead, where that can be done;
/// elsewhere its own menu ("Community", then "Demos") shows them. Measured
/// on a Mac only, so telling it at its start is not offered on another
/// system either.
///
/// Unreal cannot be told at its start at all, not on a Mac: its starter
/// there keeps the line it was started with in a place the engine hands
/// out again while it starts, and has lost the name of the file by the
/// time it looks for it. Read in the program of version 227k; started with
/// such a file, its notes had no word of it. It is asked later as well.
///
/// The game of 2014 is told by a word it is started with, which what Deck16
/// lays beside it reads, see [`RECORD_4`]: in its menu a sign-in stands
/// before its recordings, and what the engine takes at its start for one
/// this game passes over. Seen on the screen on 2026-12-26: a match against
/// bots recorded from its beginning, closed with the window, and shown
/// again with the game's own bar for it.
///
/// Unreal Tournament 3 shows its table of scores first where a recording
/// begins before its match, and holds the recording until "READY" is
/// pressed there; one made by [`record`] begins that way. The game counts
/// the one command that would keep the table away as a cheat, and after it
/// neither keeps awards nor opens a match for others until it is started
/// again. So it is left as the game has it.
pub fn shows(game: &str, place: &Place) -> Option<Told> {
    match game {
        // On Windows the games start with a picture of their own at once.
        "ut2004" | "unreal" if cfg!(not(target_os = "macos")) => Some(Told::AtStart),
        "ut2004" | "unreal" => early_pads::asks_later(game, place).then_some(Told::Later),
        "ut4" => has_tape().then_some(Told::AtStart),
        _ => Some(Told::AtStart),
    }
}

/// A game that was asked for a recording later and is left again within so
/// many seconds of its start may not have shown it: of 131 such starts of
/// Unreal Tournament 2004 on a Mac, 5 stayed black to the end, with the
/// recording playing behind. Why was not found; the next start showed it.
pub const LEFT_SOON: u64 = 30;

/// Whether a recording is worth offering once more: the game that was to
/// show it ran for `seconds` and ended as it should. One that fell over has
/// another story to tell. Only the game such a start was seen with.
pub fn worth_again(game: &str, told: Told, seconds: u64, clean: bool) -> bool {
    game == "ut2004" && told == Told::Later && clean && seconds < LEFT_SOON
}

/// The folder a game keeps its recordings in. `None` for a game without.
pub fn folder(game: &str, place: &Place) -> Option<PathBuf> {
    kept(game, place).map(|(folder, _)| folder)
}

/// The recordings of a game, the newest first. `None` for a game without.
pub fn list(game: &str, place: &Place) -> Option<Vec<Demo>> {
    let (folder, ending) = kept(game, place)?;
    let shown = shows(game, place).is_some();
    let mut demos: Vec<Demo> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let (name, file) = match in_folders(game) {
                true => {
                    let name = path.file_name()?.to_string_lossy().into_owned();
                    let file = path.join(format!("{name}.{ending}"));
                    (name, file)
                }
                false => {
                    let right = path.extension()?.eq_ignore_ascii_case(ending);
                    let name = path.file_stem()?.to_string_lossy().into_owned();
                    right.then(|| (name, path.clone()))?
                }
            };
            let meta = fs::metadata(&file).ok().filter(fs::Metadata::is_file)?;
            let time = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            let size = match in_folders(game) {
                true => size_of(&path),
                false => meta.len(),
            };
            Some(Demo {
                playable: shown && is_plain(&name),
                name,
                path,
                size,
                time: time.as_secs(),
            })
        })
        .collect();
    demos.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.name.cmp(&b.name)));
    Some(demos)
}

/// One of the recordings of a game, by its name.
pub fn find(game: &str, place: &Place, name: &str) -> Option<Demo> {
    list(game, place)?
        .into_iter()
        .find(|demo| demo.name == name)
}

fn is_plain(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_+.()[]".contains(c);
    !name.is_empty() && !name.starts_with(['-', '.']) && name.chars().all(plain)
}

/// Whether Deck16 gives a recording this name: one the game can be told,
/// and with no dot in it, which a game may take for the start of an ending.
fn fits(name: &str) -> bool {
    is_plain(name) && !name.contains('.') && name.len() <= MAX_NAME
}

/// The nearest name to this one that Deck16 gives a recording.
fn fitting(name: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_+()[]".contains(c);
    let name: String = name
        .chars()
        .map(|c| if plain(c) { c } else { '_' })
        .take(MAX_NAME)
        .collect();
    let name = name.trim_start_matches('-');
    match name.is_empty() {
        true => "demo".to_owned(),
        false => name.to_owned(),
    }
}

/// Lets the game begin with a recording: puts the command into the file it
/// runs at its start, one that is already among the arguments or its own.
/// A game that is asked later gets nothing here, and the one who starts it
/// gives [`asked_for`] to [`early_pads::program`].
pub fn prepare(
    game: &str,
    place: &Place,
    name: &str,
    arguments: &mut Vec<String>,
) -> io::Result<Told> {
    let known = list(game, place)
        .into_iter()
        .flatten()
        .any(|demo| demo.playable && demo.name == name);
    if known && game == "ut4" {
        arguments.push(format!("{SHOW_4}{name}"));
        return Ok(Told::AtStart);
    }
    let folder = run_in(game, place);
    let (Some(folder), Some(told)) = (folder.filter(|_| known), shows(game, place)) else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "there is no such recording",
        ));
    };
    if told == Told::AtStart {
        run_at_start(folder, &line(game, &format!("demoplay {name}")), arguments)?;
        if game == "ut3" {
            // Straight to the recording, past the films of those who made
            // the game, as on the way to a map.
            arguments.push("-nomoviestartup".to_owned());
        }
        if game == "unreal2" {
            arguments.extend(watch_keys(folder)?);
        }
    }
    if game == "unreal" {
        if let Some(demo) = find(game, place, name) {
            whole_from_the_start(&demo.path)?;
        }
    }
    Ok(told)
}

/// What keeps the camera on the player while XMP shows a recording, see
/// [`xmp_camera`]: the argument the game is started with for it. It rests
/// on a copy of the settings of the game, so it is asked for once all else
/// of a start has written them, the size of the window last. Nothing for
/// the other games.
pub fn camera(game: &str, place: &Place) -> io::Result<Option<String>> {
    if game != "unreal2" || !is_xmp(place) {
        return Ok(None);
    }
    let settings = place.settings.as_deref();
    Ok(settings.map(xmp_camera::lay).transpose()?.flatten())
}

/// Writes the keys XMP shows a recording with, and answers with the
/// argument that makes the game take them.
///
/// The one a recording shows begins it waiting to enter the field, and
/// stays so in most. Firing means "let me in" there: the game asks its
/// server, and with no server behind a recording the two functions that do
/// so call one another without end. One click of the mouse, and the game
/// ends with a window that names an error. Read in the scripts of XMP and
/// seen on the screen: with the keys of the player the first click ended
/// the game, with these two clicks changed nothing.
///
/// So the game is given keys of its own for that one start: the player's,
/// both files of them, with what fires taken out, and the key that begins
/// a recording, which has no business in one. Their own are not touched,
/// and what is changed in the game while it shows a recording stays in the
/// copies, which are made anew each time.
fn watch_keys(system: &Path) -> io::Result<Option<String>> {
    let keys = system.join(XMP_KEYS);
    if !keys.is_file() {
        // The game has not run yet and makes its keys now.
        return Ok(None);
    }
    let (text, encoding) = screen::read(&keys)?;
    let own = system.join(XMP_OWN_KEYS);
    let own = own.is_file().then(|| screen::read(&own)).transpose()?;
    // What fires, under its own name and under those the files give it.
    let both = [Some(&text), own.as_ref().map(|(text, _)| text)];
    let names = |command: &str| -> Vec<String> {
        let given = both.iter().flatten().flat_map(|text| named(text, command));
        std::iter::once(command.to_owned()).chain(given).collect()
    };
    let (first, second) = (names("Fire"), names("AltFire"));
    let copy = system.join(WATCH_KEYS);
    screen::write_as_is(&copy, &for_watching(&text, &first, &second), encoding)?;
    // The game looks for the second file under the name of the first.
    let own_copy = system.join(format!("My{WATCH_KEYS}"));
    match own {
        Some((text, encoding)) => {
            screen::write_as_is(&own_copy, &for_watching(&text, &first, &second), encoding)?;
        }
        None if own_copy.exists() => fs::remove_file(&own_copy)?,
        None => {}
    }
    Ok(Some(format!("-userini={WATCH_KEYS}")))
}

/// The lines of a settings file that say what the keys do, each as what
/// stands before and after its sign.
fn input_lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let header = format!("[{INPUT}]");
    text.lines()
        .skip_while(move |line| !line.trim().eq_ignore_ascii_case(&header))
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .filter(|line| !line.trim_start().starts_with(';'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, does)| (key.trim(), does.trim()))
}

/// The game's own names for several commands at once, which a key can be
/// given like a command.
fn is_name(key: &str) -> bool {
    key.to_ascii_lowercase().starts_with("aliases")
}

/// The keys of a settings file, each with what it does.
fn keys_in(text: &str) -> impl Iterator<Item = (&str, &str)> {
    input_lines(text).filter(|(key, _)| !is_name(key))
}

/// The names a settings file gives to something with this command in it.
fn named(text: &str, command: &str) -> Vec<String> {
    let name = |line: &str| {
        let inner = line.strip_prefix('(')?.strip_suffix(')')?;
        let (commands, name) = inner.rsplit_once(",Alias=")?;
        let commands = commands.strip_prefix("Command=")?.trim_matches('"');
        does(commands, command).then(|| name.trim_matches('"').to_owned())
    };
    input_lines(text)
        .filter(|(key, _)| is_name(key))
        .filter_map(|(_, line)| name(line))
        .collect()
}

/// Whether what a key does has this command in it.
fn does(binding: &str, command: &str) -> bool {
    binding
        .split('|')
        .filter_map(|one| one.split_whitespace().next())
        .any(|word| word.eq_ignore_ascii_case(command))
}

/// The same keys for a game that shows a recording: what fires first shows
/// the next player, what fires second and the key that records do nothing.
fn for_watching(text: &str, first: &[String], second: &[String]) -> String {
    let any = |binding: &str, names: &[String]| names.iter().any(|name| does(binding, name));
    let changed: Vec<(&str, &str)> = keys_in(text)
        .filter_map(|(key, binding)| match () {
            () if any(binding, first) => Some((key, NEXT_PLAYER)),
            () if any(binding, second) || does(binding, RECORD) => Some((key, "")),
            () => None,
        })
        .collect();
    let header = format!("[{INPUT}]");
    let mut input = false;
    let lines = text.split_inclusive('\n').map(|line| {
        let plain = line.trim_end_matches(['\r', '\n']);
        if plain.trim_start().starts_with('[') {
            input = plain.trim().eq_ignore_ascii_case(&header);
        }
        let key = plain.split_once('=').map(|(key, _)| key.trim());
        let found = key.filter(|_| input && !plain.trim_start().starts_with(';'));
        match found.and_then(|key| changed.iter().find(|(known, _)| *known == key)) {
            Some((key, now)) => format!("{key}={now}{}", &line[plain.len()..]),
            None => line.to_owned(),
        }
    });
    lines.collect()
}

/// The key that begins a recording in XMP, and whether it does so already:
/// one the player or Deck16 gave the command, else the first of
/// [`RECORD_KEYS`] that nothing lies on. `own` is the file of what the
/// player changed, which counts before `keys`; a key named there is theirs,
/// also with nothing on it. `None`: all three are taken.
pub(crate) fn record_key_in(keys: &str, own: Option<&str>) -> Option<(String, bool)> {
    let on = |keys: &[(&str, &str)], key: &str| -> Option<String> {
        let found = keys
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(key));
        found.map(|(_, binding)| (*binding).to_owned())
    };
    let theirs: Vec<(&str, &str)> = own.into_iter().flat_map(keys_in).collect();
    // What the game comes with counts where they have not chosen.
    let usual: Vec<(&str, &str)> = keys_in(keys)
        .filter(|(key, _)| on(&theirs, key).is_none())
        .collect();
    let mut all = theirs.iter().chain(&usual);
    if let Some((key, _)) = all.find(|(_, binding)| does(binding, RECORD)) {
        return Some(((*key).to_owned(), true));
    }
    let free = |key: &str| {
        on(&theirs, key).is_none() && on(&usual, key).is_none_or(|binding| binding.is_empty())
    };
    let key = RECORD_KEYS.into_iter().find(|key| free(key))?;
    Some((key.to_owned(), false))
}

/// The key a match of XMP is recorded with, as Deck16 lays it before the
/// game starts (see [`crate::classic::prepare`]) or as the player has it.
/// `None` for another game, and where no key is left for it: the console
/// takes the command there.
///
/// XMP has nothing that records by itself. A recording that is begun
/// before a server is joined ends when the map of the server comes: seen on
/// the screen, the one begun at the title was over with it. So the command
/// cannot be run at the start as for the other games, and a key is the way.
pub fn record_key(game: &str, place: &Place) -> Option<String> {
    let system = place.settings.as_deref().filter(|_| game == "unreal2")?;
    let system = system.parent().filter(|_| is_xmp(place))?;
    let (keys, _) = screen::read(&system.join(XMP_KEYS)).ok()?;
    let own = screen::read(&system.join(XMP_OWN_KEYS)).ok();
    let own = own.as_ref().map(|(text, _)| text.as_str());
    record_key_in(&keys, own).map(|(key, _)| key)
}

/// What a game that is asked later is asked for to show a recording, see
/// [`Told::Later`].
pub fn asked_for(name: &str) -> String {
    format!("demoplay {name}")
}

/// Sees to it that Unreal shows all of a recording. It writes everything
/// that is there when a recording begins, the player too, at the moment 0,
/// right after the name of the map. When it shows the recording it takes in
/// all there is of the moment 0 in one go, still before it loads that map:
/// everything is lost, and all that is seen is an empty level. So what comes
/// after the name of the map is moved on by a thousandth of a second, which
/// it waits for on the map. Nothing else changes, and one that has been
/// moved is left as it is. Read in the program of version 227k and seen on
/// the screen: of 359 things none came before, and all of them after.
fn whole_from_the_start(file: &Path) -> io::Result<()> {
    let mut bytes = fs::read(file)?;
    let mut texts = Vec::new();
    texts_in(&bytes, 0..bytes.len().min(START), &mut texts);
    let Some(map) = texts
        .iter()
        .find(|(_, text)| text.starts_with(WELCOME))
        .map(|(at, _)| *at)
    else {
        return Ok(());
    };
    // Packet after packet: the moment, the length, and what was sent.
    let mut at = 0;
    let mut moved = false;
    while let Some(length) = bytes.get(at + 8..at + 12) {
        let length = u32::from_le_bytes([length[0], length[1], length[2], length[3]]) as usize;
        if length > MAX_PACKET || bytes[at..at + 8] != [0; 8] {
            break;
        }
        if at > map {
            bytes[at..at + 8].copy_from_slice(&A_MOMENT);
            moved = true;
        }
        at += 12 + length;
    }
    if !moved {
        return Ok(());
    }
    // Written beside it first: it is whole at any time. It stays as old as
    // it is, which is what the list goes by.
    let recorded = fs::metadata(file)?.modified()?;
    let beside = file.with_extension("deck16");
    let written = fs::write(&beside, &bytes)
        .and_then(|()| fs::File::options().write(true).open(&beside))
        .and_then(|new| new.set_modified(recorded))
        .and_then(|()| crate::patient::rename(&beside, file));
    if written.is_err() {
        let _ = fs::remove_file(&beside);
    }
    written
}

/// Lets the game record the match it is started with, where it does not do
/// so by itself. `map` is the map the game begins on, if it begins on one.
///
/// Unreal Tournament records every match once its recorder is told to, but
/// the recorder lives in the menu and starts with it: in a game that begins
/// on a map or a server the menu is not made before somebody opens it. A
/// command makes it, and shows the objectives in an assault, as the game
/// does there anyway.
///
/// Unreal Tournament 2004 records by itself only on servers. A match that
/// begins on a map is recorded by the command for it, run at the start as
/// if it had been typed into the console. It ends with the match: the game
/// does not record the map that follows. (The address of a map can ask for
/// a recording too, with `?DemoRec=`. That is meant for servers: a game
/// with a player of its own ends at once with it.)
///
/// Unreal Tournament 2003 and Unreal Tournament 3 do not record by
/// themselves at all. The match they begin on a map is recorded by the same
/// command. The one of 2003 fills in no pattern as the one of 2004 does,
/// and gets a name that is free; the third game gets the map and a pattern
/// for the rest, see [`PATTERN_3`].
///
/// Unreal has the same command and fills in no pattern either. Deck16
/// starts it on the missions of its story, and records the one it starts
/// on. On a Mac it cannot be told at its start, see [`shows`]: the command
/// comes back here, to be given to [`early_pads::program`], if it can be
/// asked.
pub fn record(
    game: &str,
    place: &Place,
    map: Option<&str>,
    arguments: &mut Vec<String>,
) -> io::Result<Option<String>> {
    let command = match (game, map) {
        ("ut4", _) => {
            if has_tape() {
                arguments.push(RECORD_4.to_owned());
            }
            return Ok(None);
        }
        ("ut99", _) => "ShowObjectives".to_owned(),
        ("ut2004", Some(_)) => format!("demorec {PATTERN}"),
        ("ut3", Some(map)) => format!("demorec {}-{PATTERN_3}", fitting(map)),
        ("ut2003", Some(map)) => match fresh(game, place, map) {
            Some(name) => format!("demorec {name}"),
            None => return Ok(None),
        },
        ("unreal", Some(map)) if early_pads::asks_later(game, place) => {
            return Ok(fresh(game, place, map).map(|name| format!("demorec {name}")));
        }
        // On Windows it takes the command at its start: seen there on
        // 2026-12-27, the recording ran from the first second.
        ("unreal", Some(map)) if cfg!(not(target_os = "macos")) => match fresh(game, place, map) {
            Some(name) => format!("demorec {name}"),
            None => return Ok(None),
        },
        _ => return Ok(None),
    };
    if let Some(folder) = run_in(game, place) {
        run_at_start(folder, &line(game, &command), arguments)?;
    }
    Ok(None)
}

/// Whether a Mac shows the pictures a second of a game by itself, see
/// [`crate::wine::count_pictures`]. It does so over what Metal draws only,
/// and these two draw with OpenGL unless somebody chose otherwise.
fn counted_by_the_mac(game: &str, place: &Place) -> bool {
    let key = match game {
        "ut99" => "GameRenderDevice",
        "ut2004" => "RenderDevice",
        _ => return true,
    };
    let settings = place.settings.as_deref();
    let Some((text, _)) = settings.and_then(|file| screen::read(file).ok()) else {
        return false;
    };
    screen::value_of(&text, "Engine.Engine", key).is_some_and(|class| {
        let class = class.to_ascii_lowercase();
        class.contains("metal") || class.contains("frucore")
    })
}

/// Has a game show how many pictures a second it draws, by the command each
/// of these has for it, where the system does not.
pub fn count_pictures(game: &str, place: &Place, arguments: &mut Vec<String>) -> io::Result<()> {
    let asked = match cfg!(target_os = "linux") {
        // What Wine draws there is counted by what draws it.
        true => crate::wine::prefix(&place.executable).is_none(),
        false => cfg!(windows) || cfg!(target_os = "macos") && !counted_by_the_mac(game, place),
    };
    if !asked {
        return Ok(());
    }
    if game == "ut4" {
        arguments.push(COUNT_4.to_owned());
    } else if let Some(folder) = run_in(game, place) {
        run_at_start(folder, &line(game, "stat fps"), arguments)?;
    }
    Ok(())
}

/// A name none of the game's recordings has yet: the map, and the first
/// number that is free.
fn fresh(game: &str, place: &Place, map: &str) -> Option<String> {
    let (folder, ending) = kept(game, place)?;
    let map = fitting(map);
    (1..10_000)
        .map(|number| format!("{map}-{number}"))
        .find(|name| !folder.join(format!("{name}.{ending}")).exists())
}

/// Adds a console command to those the game runs at its start.
fn run_at_start(system: &Path, command: &str, arguments: &mut Vec<String>) -> io::Result<()> {
    let first = arguments
        .iter()
        .find_map(|argument| argument.strip_prefix("-exec="))
        .map(str::to_owned);
    match first {
        Some(first) => {
            let file = system.join(first);
            fs::write(&file, fs::read_to_string(&file)? + command)
        }
        None => {
            arguments.push(format!("-exec={FILE}"));
            fs::write(system.join(FILE), command)
        }
    }
}

/// What a recording says of itself at its start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inside {
    /// The map it was played on, as the game calls it.
    pub map: Option<String>,
    /// The packages it names, those of the game itself included.
    pub packages: Vec<String>,
    /// The files it was made with.
    pub needs: Needs,
}

/// Reads what a recording names, as far as it can be read. `generations`:
/// the game keeps what servers sent with the generation in the name.
///
/// A recording is what the game sent, or would have sent, to somebody who
/// joins, packet after packet. So it begins like a visit: with the list of
/// the files that are needed, and then the map. Those are texts, but each
/// lies where its packet had got to, which may be in the middle of a byte.
/// They are looked for at each of the eight bits a text can begin at.
pub fn inside(file: &Path, generations: bool) -> io::Result<Inside> {
    let mut file = fs::File::open(file)?;
    let mut bytes = Vec::new();
    let mut texts = Vec::new();
    let mut looked = 0;
    loop {
        let before = bytes.len();
        file.by_ref().take(PIECE as u64).read_to_end(&mut bytes)?;
        let over = bytes.len() - before < PIECE || bytes.len() >= START;
        // A text is only read where what follows it is there as well.
        let until = match over {
            true => bytes.len(),
            false => bytes.len().saturating_sub(MAX_WORDS * 2 + 2),
        };
        texts_in(&bytes, looked..until, &mut texts);
        looked = until;
        if over || texts.iter().any(|(_, text)| text.starts_with(WELCOME)) {
            break;
        }
    }
    Ok(told(texts, generations))
}

/// The texts that begin in this part of the bytes like one of a visit, each
/// with the place it was found at.
fn texts_in(bytes: &[u8], part: Range<usize>, found: &mut Vec<(usize, String)>) {
    // The byte that begins `shift` bits into the one at this place.
    let moved = |at: usize, shift: u32| -> Option<u8> {
        let low = u16::from(*bytes.get(at)?);
        let high = u16::from(bytes.get(at + 1).copied().unwrap_or(0));
        Some(((low | (high << 8)) >> shift) as u8)
    };
    for shift in 0..8 {
        for at in part.clone() {
            let Some(first) = moved(at, shift) else {
                break;
            };
            if !BEGINNINGS.iter().any(|word| word[0] == first) {
                continue;
            }
            // A text with other letters than the plain ones has two bytes
            // for each.
            for wide in [false, true] {
                let letter = |index: usize| -> Option<u16> {
                    match wide {
                        false => moved(at + index, shift).map(u16::from),
                        true => {
                            let low = moved(at + index * 2, shift)?;
                            let high = moved(at + index * 2 + 1, shift)?;
                            Some(u16::from(low) | (u16::from(high) << 8))
                        }
                    }
                };
                let begins = |word: &&[u8]| {
                    word.iter()
                        .enumerate()
                        .all(|(index, &byte)| letter(index) == Some(u16::from(byte)))
                };
                if !BEGINNINGS.iter().any(begins) {
                    continue;
                }
                let letters = (0..MAX_WORDS)
                    .map_while(|index| letter(index).filter(|&letter| letter >= 0x20));
                let text = char::decode_utf16(letters)
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect();
                found.push((at, text));
            }
        }
    }
}

/// What the texts of a recording come to, in the order they lie in it.
fn told(mut texts: Vec<(usize, String)>, generations: bool) -> Inside {
    texts.sort_by_key(|(at, _)| *at);
    let mut inside = Inside::default();
    for (_, text) in texts {
        let (word, rest) = text.split_once(' ').unwrap_or((&text, ""));
        match word {
            USES if inside.packages.len() < MAX_FILES => {
                let Some(package) = join::value(rest, "PKG") else {
                    continue;
                };
                // The newest Unreal puts the name in quotes.
                let package = package.trim_matches('"');
                if inside.packages.iter().any(|known| known == package) {
                    continue;
                }
                inside.packages.push(package.to_owned());
                inside.needs.pieces.extend(join::piece(rest, generations));
            }
            WELCOME if inside.map.is_none() => {
                // The name of the map as the game knows it, which has no
                // ending; a dot in it belongs to the name.
                inside.map = join::value(rest, "LEVEL")
                    .and_then(|map| map.rsplit(['/', '\\']).next())
                    .filter(|map| !map.is_empty() && map.len() < 128)
                    .map(str::to_owned);
            }
            _ => {}
        }
    }
    inside
}

/// A file's name without folders and ending.
fn stem(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    Path::new(last)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Whose a recording from somewhere else is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whose {
    /// This game's: it says so itself.
    Game(&'static str),
    /// One of these games', which end their recordings alike. It names
    /// packages as a recording does, but none by which they are told apart.
    OneOf(Vec<&'static str>),
}

/// The game a recording from somewhere else is of, and what it names.
/// `None`: none of a game Deck16 shows recordings of.
///
/// The ending does not tell: Unreal, Unreal Tournament and Unreal
/// Tournament 2003 end their recordings the same way. What a recording
/// names does, see [`OWN`].
pub fn of_game(file: &Path) -> Option<(Whose, Inside)> {
    let ending = file.extension()?.to_str()?.to_ascii_lowercase();
    let alike = || OWN.iter().filter(|(theirs, ..)| *theirs == ending);
    alike().next()?;
    let inside = inside(file, ending == "demo4").ok()?;
    if inside.packages.is_empty() {
        return None;
    }
    let has = |package: &str| {
        let same = |known: &String| known.eq_ignore_ascii_case(package);
        inside.packages.iter().any(same)
    };
    let said = alike().find(|(_, _, own)| own.is_none_or(has));
    let whose = match said {
        Some((_, game, _)) => Whose::Game(game),
        // Where there is only one to choose from, it is another game's.
        None if alike().count() < 2 => return None,
        None => Whose::OneOf(alike().map(|(_, game, _)| *game).collect()),
    };
    Some((whose, inside))
}

/// The files a recording was made with that the game does not have, or has
/// in another version: without them the game cannot show it. The map comes
/// first.
pub fn missing(place: &Place, inside: &Inside) -> Vec<String> {
    let look = ahead::look(place, &inside.needs);
    let mut names: Vec<String> = look.missing.into_iter().map(|file| file.name).collect();
    let is_map = |name: &String| {
        let map = inside.map.as_deref();
        // With its ending, or as a package alone, see [`join::Piece::shown`].
        map.is_some_and(|map| {
            stem(name).eq_ignore_ascii_case(map) || name.eq_ignore_ascii_case(map)
        }) || ["unr", "ut2"].iter().any(|ending| {
            Path::new(name)
                .extension()
                .is_some_and(|own| own.eq_ignore_ascii_case(ending))
        })
    };
    names.sort_by_key(|name| !is_map(name));
    names
}

/// What one of the game's own recordings lacks to be watched, like
/// [`missing`]. `None`: there is no such recording.
pub fn lacks(game: &str, place: &Place, name: &str) -> Option<Vec<String>> {
    let demo = find(game, place, name)?;
    if in_folders(game) {
        // Such a recording does not begin with a list of files.
        return Some(Vec::new());
    }
    // Only the game of 2004 keeps files with their generation in the name.
    let inside = inside(&demo.path, game == "ut2004").ok()?;
    Some(missing(place, &inside))
}

/// What a recording lacks after it was looked for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Lacking {
    /// The files, like [`missing`].
    pub names: Vec<String>,
    /// Whether there is a place they were looked for at.
    pub looked: bool,
}

/// Looks for the files one of the game's own recordings lacks, fetches
/// those that are found, and answers with what it lacks after that.
///
/// A recording is a visit that was written down, and what it lacks is what
/// the game would have fetched on the server the match was played on. So
/// it is fetched the same way, from the place servers send their visitors
/// to, see [`STORES`], and laid where the game keeps what servers send:
/// nothing of the game is replaced by it. Only the very version the
/// recording names counts, see [`ahead::fetch`]. A game without such a
/// place is only asked what it lacks.
pub fn fetch_lacking(
    game: &str,
    place: &Place,
    name: &str,
    cancel: &Cancel,
    tell: &mut dyn FnMut(ahead::Progress),
) -> io::Result<Lacking> {
    let gone = || io::Error::new(io::ErrorKind::NotFound, "there is no such recording");
    let demo = find(game, place, name).ok_or_else(gone)?;
    let inside = inside(&demo.path, game == "ut2004")?;
    let store = STORES.iter().find(|(theirs, ..)| *theirs == game);
    if let Some((_, address, ending)) = store {
        let needs = Needs {
            pieces: inside.needs.pieces.clone(),
            shelf: Some(((*address).to_owned(), *ending)),
        };
        ahead::fetch(place, &needs, cancel, tell)?;
    }
    Ok(Lacking {
        names: missing(place, &inside),
        looked: store.is_some(),
    })
}

/// What became of a recording that was brought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    /// What it is called among the game's own.
    pub name: String,
    /// It was not there before.
    pub fresh: bool,
}

/// Whether this very recording is among the game's own already, under the
/// name it would get there.
pub fn is_there(game: &str, place: &Place, file: &Path) -> bool {
    let Some((folder, ending)) = kept(game, place).filter(|_| !in_folders(game)) else {
        return false;
    };
    let name = fitting(&stem(&file.to_string_lossy()));
    same(file, &folder.join(format!("{name}.{ending}")))
}

/// Puts a recording from somewhere else beside the game's own, under a name
/// the game can be told. Nothing that is there is replaced: the same
/// recording stays as it is, and another one of the same name gets a number.
pub fn take(game: &str, place: &Place, file: &Path) -> io::Result<Taken> {
    // A recording that is a folder is not brought as one file.
    let Some((folder, ending)) = kept(game, place).filter(|_| !in_folders(game)) else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the game keeps no recordings",
        ));
    };
    fs::create_dir_all(&folder)?;
    let wanted = fitting(&stem(&file.to_string_lossy()));
    let mut name = wanted.clone();
    let mut number = 1;
    loop {
        let target = folder.join(format!("{name}.{ending}"));
        if same(file, &target) {
            return Ok(Taken { name, fresh: false });
        }
        if !target.exists() {
            // Under another name first: half a recording is none.
            let part = folder.join(format!(".deck16-{name}.part"));
            let copied = fs::copy(file, &part).and_then(|_| crate::patient::rename(&part, &target));
            if copied.is_err() {
                let _ = fs::remove_file(&part);
            }
            return copied.map(|()| Taken { name, fresh: true });
        }
        number += 1;
        let tail = format!("-{number}");
        let room = MAX_NAME.saturating_sub(tail.len());
        name = wanted.chars().take(room).collect::<String>() + &tail;
    }
}

/// Whether two files hold the same bytes.
fn same(one: &Path, other: &Path) -> bool {
    let size = |file: &Path| fs::metadata(file).ok().filter(|file| file.is_file());
    let (Some(first), Some(second)) = (size(one), size(other)) else {
        return false;
    };
    if first.len() != second.len() {
        return false;
    }
    let (Ok(mut first), Ok(mut second)) = (fs::File::open(one), fs::File::open(other)) else {
        return false;
    };
    let (mut ours, mut theirs) = (vec![0; 64 * 1024], vec![0; 64 * 1024]);
    loop {
        let Ok(count) = first.read(&mut ours) else {
            return false;
        };
        if count == 0 {
            return true;
        }
        if second.read_exact(&mut theirs[..count]).is_err() || ours[..count] != theirs[..count] {
            return false;
        }
    }
}

/// Gives one of the game's recordings another name, and answers with it.
pub fn rename(game: &str, place: &Place, name: &str, to: &str) -> Result<String, DemoError> {
    let (folder, ending) = kept(game, place).ok_or(DemoError::Gone)?;
    let demo = find(game, place, name).ok_or(DemoError::Gone)?;
    let to = to.trim();
    if !fits(to) {
        return Err(DemoError::Name);
    }
    if to == name {
        return Ok(to.to_owned());
    }
    let target = match in_folders(game) {
        true => folder.join(to),
        false => folder.join(format!("{to}.{ending}")),
    };
    // Where capitals do not count, the old name is in the way of itself.
    if target.exists() && !one_file(&target, &demo.path) {
        return Err(DemoError::Taken);
    }
    crate::patient::rename(&demo.path, &target)?;
    if in_folders(game) {
        // The game looks in the folder for files of the same name.
        if let Err(error) = named_anew(&target, name, to) {
            let _ = named_anew(&target, to, name);
            let _ = crate::patient::rename(&target, &demo.path);
            return Err(error.into());
        }
    }
    Ok(to.to_owned())
}

/// Gives the files in a folder that are called like it another name; what
/// follows the first dot stays.
fn named_anew(folder: &Path, from: &str, to: &str) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let rest = name.strip_prefix(from).filter(|rest| rest.starts_with('.'));
        if let Some(rest) = rest.filter(|_| entry.path().is_file()) {
            crate::patient::rename(entry.path(), folder.join(format!("{to}{rest}")))?;
        }
    }
    Ok(())
}

/// Whether two names stand for one and the same file.
fn one_file(one: &Path, other: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let of = |file: &Path| fs::metadata(file).ok().map(|file| (file.dev(), file.ino()));
        of(one).is_some() && of(one) == of(other)
    }
    #[cfg(not(unix))]
    {
        // Windows does not tell capitals apart.
        let name = |file: &Path| file.to_string_lossy().to_lowercase();
        name(one) == name(other)
    }
}

/// A recording made for the tests: packets that say what a real one says.
#[cfg(test)]
pub(crate) fn sample(map: &str, files: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut bits = 0usize;
    let mut put = |bytes: &mut Vec<u8>, value: u64, count: usize| {
        for bit in 0..count {
            if bits % 8 == 0 {
                bytes.push(0);
            }
            if (value >> bit) & 1 == 1 {
                *bytes.last_mut().unwrap() |= 1 << (bits % 8);
            }
            bits += 1;
        }
    };
    let mut texts: Vec<String> = files
        .iter()
        .map(|(guid, package, file)| {
            format!("USES GUID={guid} PKG={package} FLAGS=1 SIZE=10 GEN=1 FNAME={file}")
        })
        .collect();
    texts.push(format!("WELCOME LEVEL={map} LONE=0"));
    for (number, text) in texts.iter().enumerate() {
        // What stands before the text of a packet, of another length each time.
        put(&mut bytes, 0x2a5, 3 + number % 8);
        put(&mut bytes, text.len() as u64 + 1, 8);
        for byte in text.bytes().chain([0]) {
            put(&mut bytes, u64::from(byte), 8);
        }
        put(&mut bytes, 1, 1);
    }
    // And the match after it.
    bytes.extend([0xd3; 300]);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTPACK: &str = "1C69657611D38AC04F0046AB5B5DC0CB";
    const MAP: &str = "46A54E61447D24626E236AAF3C7A7287";

    fn place(dir: &Path) -> Place {
        let system = dir.join("System");
        fs::create_dir_all(&system).unwrap();
        Place {
            install_dir: dir.into(),
            data_dir: dir.into(),
            executable: system.join("UnrealTournament.exe"),
            settings: Some(system.join("UnrealTournament.ini")),
        }
    }

    /// A package as the games write them, with this number.
    fn package(guid: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend(0x9e2a_83c1_u32.to_le_bytes());
        bytes.extend(69_u32.to_le_bytes());
        bytes.extend([0; 28]);
        for four in 0..4 {
            let part = u32::from_str_radix(&guid[four * 8..four * 8 + 8], 16).unwrap();
            bytes.extend(part.to_le_bytes());
        }
        bytes.extend([0; 16]);
        bytes
    }

    #[test]
    fn the_mac_counts_only_what_metal_draws() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("Game.ini");
        let place = Place {
            install_dir: dir.path().to_owned(),
            data_dir: dir.path().to_owned(),
            executable: dir.path().join("Game"),
            settings: Some(settings.clone()),
        };
        // Before its first start a game has no settings yet.
        assert!(!counted_by_the_mac("ut99", &place));
        assert!(counted_by_the_mac("ut4", &place));
        let drawn = |key: &str, class: &str| {
            fs::write(&settings, format!("[Engine.Engine]\n{key}={class}\n")).unwrap();
        };
        drawn("GameRenderDevice", "OpenGLDrv.OpenGLRenderDevice");
        assert!(!counted_by_the_mac("ut99", &place));
        drawn("GameRenderDevice", "FruCoRe.FruCoReRenderDevice");
        assert!(counted_by_the_mac("ut99", &place));
        drawn("RenderDevice", "MetalDrv.MetalRenderDevice");
        assert!(counted_by_the_mac("ut2004", &place));
    }

    #[test]
    fn a_game_begins_with_a_recording_that_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let system = dir.path().join("System");
        for name in ["final.dem", "two words.dem", "UnrealTournament.ini"] {
            fs::write(system.join(name), "x").unwrap();
        }
        let demos = list("ut99", &place).unwrap();
        let names: Vec<_> = demos
            .iter()
            .map(|d| (d.name.as_str(), d.playable))
            .collect();
        assert_eq!(names, [("final", true), ("two words", false)]);
        // On Windows it has a folder of its own, whatever is told here.
        assert!(cfg!(windows) || list("ut4", &place).is_none());
        // Unreal Tournament 2004 has its recordings listed, but on a Mac it
        // is not started with one.
        fs::create_dir_all(dir.path().join("Demos")).unwrap();
        fs::write(dir.path().join("Demos/final.demo4"), "x").unwrap();
        let theirs = list("ut2004", &place).unwrap();
        let shown = !cfg!(target_os = "macos");
        assert_eq!((theirs.len(), theirs[0].playable), (1, shown));
        assert_eq!(
            prepare("ut2004", &place, "final", &mut Vec::new()).is_ok(),
            shown
        );

        let mut arguments = Vec::new();
        prepare("ut99", &place, "final", &mut arguments).unwrap();
        assert_eq!(arguments, ["-exec=deck16-demo.txt"]);
        // Beside what the game runs at its start anyway.
        fs::write(system.join("first.txt"), "togglefullscreen\n").unwrap();
        let mut arguments = vec!["-exec=first.txt".to_owned()];
        prepare("ut99", &place, "final", &mut arguments).unwrap();
        assert_eq!(arguments.len(), 1);
        let text = fs::read_to_string(system.join("first.txt")).unwrap();
        assert_eq!(text, "togglefullscreen\ndemoplay final\n");
        record("ut2004", &place, None, &mut arguments).unwrap();
        record("ut99", &place, None, &mut arguments).unwrap();
        let text = fs::read_to_string(system.join("first.txt")).unwrap();
        assert!(text.ends_with("demoplay final\nShowObjectives\n"));
        assert!(prepare("ut99", &place, "two words", &mut arguments).is_err());
        assert!(prepare("ut99", &place, "other", &mut arguments).is_err());
    }

    #[test]
    fn a_match_on_a_map_is_recorded_under_a_name_the_game_fills_in() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let system = dir.path().join("System");
        let address = "DM-Rankin?Game=XGame.xDeathMatch?NumBots=3";
        let mut arguments = vec![address.to_owned()];
        record("ut2004", &place, Some("DM-Rankin"), &mut arguments).unwrap();
        // The address stays as it is: what it could say about a recording
        // ends a game that somebody plays in.
        assert_eq!(arguments, [address, "-exec=deck16-demo.txt"]);
        assert_eq!(
            fs::read_to_string(system.join(FILE)).unwrap(),
            "demorec %m-%td\n"
        );
        // Without a map the game opens its menu, and there is no match yet.
        let mut arguments = vec!["-ini=UT2004.ini".to_owned()];
        record("ut2004", &place, None, &mut arguments).unwrap();
        assert_eq!(arguments, ["-ini=UT2004.ini"]);
        // What the game makes of the pattern can be told to it again.
        assert!(is_plain("DM-Rankin-2026-12-23-38467123"));
    }

    #[test]
    fn a_recording_says_what_it_was_made_with() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let files = [
            (BOTPACK, "Botpack", "Botpack.u"),
            (MAP, "DM-Far][", "DM-Far][.unr"),
            ("00000000000000000000000000000001", "Odd", "Odd.utx"),
        ];
        let file = dir.path().join("away.dem");
        fs::write(&file, sample("DM-Far][", &files)).unwrap();

        let (game, inside) = of_game(&file).unwrap();
        assert_eq!(game, Whose::Game("ut99"));
        assert_eq!(inside.map.as_deref(), Some("DM-Far]["));
        assert_eq!(inside.packages, ["Botpack", "DM-Far][", "Odd"]);
        assert_eq!(inside.needs.pieces.len(), 3);
        assert_eq!(inside.needs.pieces[1].guid, MAP);

        // Nothing of it is there: the map is named first.
        assert_eq!(
            missing(&place, &inside),
            ["DM-Far][.unr", "Botpack.u", "Odd.utx"]
        );
        // Another version of a file is as good as none.
        fs::write(dir.path().join("System/Botpack.u"), package(BOTPACK)).unwrap();
        fs::create_dir_all(dir.path().join("Maps")).unwrap();
        fs::write(dir.path().join("Maps/DM-Far][.unr"), package(BOTPACK)).unwrap();
        assert_eq!(missing(&place, &inside), ["DM-Far][.unr", "Odd.utx"]);
        fs::write(dir.path().join("Maps/DM-Far][.unr"), package(MAP)).unwrap();
        assert_eq!(missing(&place, &inside), ["Odd.utx"]);

        // What only ends like a recording is none.
        let other = dir.path().join("other.dem");
        fs::write(&other, [7; 5_000]).unwrap();
        assert_eq!(of_game(&other), None);
        // A dot in the name of a map belongs to the name.
        let files = [(MAP, "UnrealShare", "UnrealShare.u")];
        let later = dir.path().join("later.demo4");
        fs::write(&later, sample("DM-1on1-Lea-v1.1", &files)).unwrap();
        let (game, inside) = of_game(&later).unwrap();
        assert_eq!(
            (game, inside.map.as_deref()),
            (Whose::Game("ut2004"), Some("DM-1on1-Lea-v1.1"))
        );
    }

    #[test]
    fn what_a_recording_lacks_is_only_said_where_no_place_keeps_such_files() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let files = [
            (BOTPACK, "UnrealGame", "UnrealGame.u"),
            (MAP, "DM-Far", "DM-Far.ut2"),
        ];
        fs::write(dir.path().join("System/away.dem"), sample("DM-Far", &files)).unwrap();
        let mut told = 0;
        let fetch = |name: &str, told: &mut u32| {
            fetch_lacking("ut2003", &place, name, &Cancel::default(), &mut |_| {
                *told += 1
            })
        };
        // The game of 2003 has no such place: nothing is asked anywhere.
        let lacking = fetch("away", &mut told).unwrap();
        assert_eq!(lacking.names, ["DM-Far.ut2", "UnrealGame.u"]);
        assert!(!lacking.looked);
        assert_eq!(told, 0);
        let gone = fetch("never", &mut told).unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
        // Each place is one the games fetch from themselves, encrypted.
        for (game, address, ending) in STORES {
            assert!(
                address.starts_with("https://") && address.ends_with('/'),
                "{game}"
            );
            assert!(join::can_ask(game), "{game}");
            assert!([".uz", ".uz2"].contains(&ending), "{game}");
        }
    }

    /// Looks for what a real recording lacks, and fetches it into a folder
    /// of its own; the game in DECK16_GAME is only read:
    /// DECK16_ID=ut99 DECK16_DEMO=file DECK16_GAME=folder DECK16_INTO=folder cargo test fetches_for_a_real_recording -- --ignored --nocapture
    #[test]
    #[ignore = "needs a real recording and the web"]
    fn fetches_for_a_real_recording() {
        let game = std::env::var("DECK16_ID").unwrap();
        let demo = PathBuf::from(std::env::var("DECK16_DEMO").unwrap());
        let install = PathBuf::from(std::env::var("DECK16_GAME").unwrap());
        let into = PathBuf::from(std::env::var("DECK16_INTO").unwrap());
        let system = into.join("System");
        fs::create_dir_all(&system).unwrap();
        let place = Place {
            executable: install.join("System/program"),
            install_dir: install,
            data_dir: into.clone(),
            settings: Some(system.join("UnrealTournament.ini")),
        };
        let (folder, ending) = kept(&game, &place).unwrap();
        fs::create_dir_all(&folder).unwrap();
        fs::copy(&demo, folder.join(format!("real.{ending}"))).unwrap();
        let before = lacks(&game, &place, "real").unwrap();
        println!("lacks {}: {before:?}", before.len());
        let began = std::time::Instant::now();
        let mut last = ahead::Progress::default();
        let after = fetch_lacking(&game, &place, "real", &Cancel::default(), &mut |now| {
            assert!(now.done >= last.done && now.done <= now.total);
            last = now;
        });
        println!("after {:?}, {last:?}: {after:?}", began.elapsed());
        let cache = into.join("Cache");
        let list = fs::read_to_string(cache.join("cache.ini")).unwrap_or_default();
        println!(
            "{} files kept\n{list}",
            fs::read_dir(&cache).map_or(0, Iterator::count)
        );
    }

    /// How much of what real servers play with the store of their game
    /// has, in the very version: asks each server as a visitor does, and
    /// fetches from the store what the game in DECK16_GAME lacks, into
    /// DECK16_INTO. Files of DECK16_MOST bytes and more are left out.
    /// DECK16_ID=ut99 DECK16_SERVERS=ip:port,ip:port DECK16_GAME=folder DECK16_INTO=folder DECK16_MOST=3000000 cargo test the_stores_for_real -- --ignored --nocapture
    #[test]
    #[ignore = "needs real servers and the web"]
    fn the_stores_for_real() {
        let said = |name: &str| std::env::var(name).unwrap();
        let (game, install, into) = (said("DECK16_ID"), said("DECK16_GAME"), said("DECK16_INTO"));
        let most: u64 = said("DECK16_MOST").parse().unwrap();
        let place = Place {
            executable: Path::new(&install).join("System/program"),
            install_dir: PathBuf::from(&install),
            data_dir: PathBuf::from(&into),
            settings: None,
        };
        let store = STORES.iter().find(|(theirs, ..)| *theirs == game);
        let (_, address, ending) = store.unwrap();
        for server in said("DECK16_SERVERS").split(',') {
            let needs = match join::ask(&game, server.parse().unwrap()) {
                Ok(needs) => needs,
                Err(error) => {
                    println!("{server}: {error}");
                    continue;
                }
            };
            let own = needs.shelf.clone();
            let all = needs.pieces.len();
            let needs = Needs {
                pieces: needs
                    .pieces
                    .into_iter()
                    .filter(|piece| piece.size < most)
                    .collect(),
                shelf: Some(((*address).to_owned(), *ending)),
            };
            let before = ahead::look(&place, &needs).missing;
            let size: u64 = before.iter().map(|one| one.size).sum();
            let began = std::time::Instant::now();
            let failed = ahead::fetch(&place, &needs, &Cancel::default(), &mut |_| ());
            let after = ahead::look(&place, &needs).missing;
            let left: Vec<&str> = after.iter().map(|one| one.name.as_str()).collect();
            println!(
                "{server}: names {all}, {} small enough, lacking {} ({size} bytes), came {}, {failed:?} in {:?}, its own place {own:?}\n  left: {left:?}",
                needs.pieces.len(),
                before.len(),
                before.len() - after.len(),
                began.elapsed(),
            );
        }
    }

    #[test]
    fn what_the_player_had_from_a_server_is_called_by_its_package() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        // As the game kept them, by their numbers.
        let (texture, map) = (format!("{BOTPACK}.uxx"), format!("{MAP}.uxx"));
        let files = [
            (BOTPACK, "FarTex", texture.as_str()),
            (MAP, "DM-Far][", map.as_str()),
        ];
        let file = dir.path().join("System/away.dem");
        fs::write(&file, sample("DM-Far][", &files)).unwrap();
        let inside = inside(&file, false).unwrap();
        assert_eq!(missing(&place, &inside), ["DM-Far][", "FarTex"]);
        // What lies where the game keeps such files is there.
        fs::create_dir_all(dir.path().join("Cache")).unwrap();
        fs::write(dir.path().join("Cache").join(&map), package(MAP)).unwrap();
        assert_eq!(missing(&place, &inside), ["FarTex"]);
    }

    #[test]
    fn three_games_end_their_recordings_alike_and_each_says_whose_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let whose = |name: &str, map: &str, packages: &[&str]| {
            let files: Vec<(&str, &str, &str)> = packages
                .iter()
                .map(|package| (MAP, *package, "File.u"))
                .collect();
            let file = dir.path().join(name);
            fs::write(&file, sample(map, &files)).unwrap();
            of_game(&file).map(|(whose, inside)| (whose, inside.packages.len()))
        };
        let game = |game| Whose::Game(game);
        // Unreal Tournament has the packages of Unreal too.
        let first = ["Core", "Engine", "UnrealShare", "UnrealI", "Botpack"];
        assert_eq!(
            whose("a.dem", "DM-Deck16][", &first),
            Some((game("ut99"), 5))
        );
        // The newest Unreal puts the names in quotes.
        let unreal = ["Core", "Engine", "\"UnrealShare\"", "\"UnrealI\""];
        assert_eq!(
            whose("b.DEM", "DmDeck16", &unreal),
            Some((game("unreal"), 4))
        );
        let second = ["Core", "Engine", "UnrealGame", "XGame"];
        assert_eq!(
            whose("c.dem", "DM-Antalus", &second),
            Some((game("ut2003"), 4))
        );
        // The game of 2004 has those too, and another ending.
        assert_eq!(
            whose("d.demo4", "DM-Rankin", &second),
            Some((game("ut2004"), 4))
        );
        let third = ["Core", "Engine", "UTGame"];
        assert_eq!(whose("e.demo", "DM-Deck", &third), Some((game("ut3"), 3)));
        // XMP has what is set up on its fields.
        let xmp = ["Core", "Engine", "U2", "Deployables", "Pawns"];
        assert_eq!(
            whose("x.dem", "XMP-Lowlands", &xmp),
            Some((game("unreal2"), 5))
        );
        // A recording of another game with that ending is none of it.
        assert_eq!(whose("f.demo", "Map", &["Core", "Engine"]), None);
        // And one that names none of the three is one of them, or none.
        assert_eq!(
            whose("g.dem", "Map", &["Core", "Engine", "Own"]),
            Some((Whose::OneOf(vec!["ut99", "ut2003", "unreal", "unreal2"]), 3))
        );
        assert_eq!(whose("h.txt", "Map", &first), None);
    }

    #[test]
    fn unreal_and_the_game_of_2003_keep_and_show_their_recordings() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let system = dir.path().join("System");

        // Unreal: in a folder beside the one of its settings.
        assert_eq!(folder("unreal", &place), Some(dir.path().join("Demo")));
        assert_eq!(list("unreal", &place), Some(Vec::new()));
        let from = dir.path().join("from/Nali Castle.dem");
        fs::create_dir_all(from.parent().unwrap()).unwrap();
        fs::write(&from, "x").unwrap();
        assert_eq!(take("unreal", &place, &from).unwrap().name, "Nali_Castle");
        assert!(dir.path().join("Demo/Nali_Castle.dem").is_file());
        // Told at its start it would not listen. Without what Deck16 loads
        // into it on a Mac, it is not started with a recording, and is
        // given no file for one.
        let there = list("unreal", &place).unwrap()[0].playable;
        assert_eq!(there, !cfg!(target_os = "macos"));
        if !there {
            let mut arguments = Vec::new();
            assert!(prepare("unreal", &place, "Nali_Castle", &mut arguments).is_err());
            assert_eq!(arguments, [] as [&str; 0]);
            assert!(!system.join(FILE).exists());
            // Nor is it told at its start to record: it would not listen.
            let mut arguments = Vec::new();
            let asked = record("unreal", &place, Some("Vortex2"), &mut arguments).unwrap();
            assert_eq!(asked, None);
            assert_eq!(arguments, [] as [&str; 0]);
        }
        assert_eq!(fresh("unreal", &place, "Vortex2").unwrap(), "Vortex2-1");
        fs::write(dir.path().join("Demo/Vortex2-1.dem"), "x").unwrap();
        assert_eq!(fresh("unreal", &place, "Vortex2").unwrap(), "Vortex2-2");

        // The game of 2003: where it runs, like the first one.
        assert_eq!(folder("ut2003", &place), Some(system.clone()));
        fs::write(system.join("DM-Antalus-1.dem"), "x").unwrap();
        fs::write(system.join("dm-antalus-2.DEM"), "x").unwrap();
        let mut arguments = vec!["DM-Antalus?Game=XGame.xDeathMatch".to_owned()];
        record("ut2003", &place, Some("DM-Antalus"), &mut arguments).unwrap();
        assert_eq!(arguments[1], "-exec=deck16-demo.txt");
        // It knows no pattern: the name is the first that is free. Where
        // capitals do not count, the second is taken too.
        let text = fs::read_to_string(system.join(FILE)).unwrap();
        let free = match system.join("DM-Antalus-2.dem").exists() {
            true => "demorec DM-Antalus-3\r\n",
            false => "demorec DM-Antalus-2\r\n",
        };
        assert_eq!(text, free);
        // Without a map it opens its menu, and there is no match yet.
        let mut arguments = Vec::new();
        record("ut2003", &place, None, &mut arguments).unwrap();
        assert_eq!(arguments, [] as [&str; 0]);
        let mut arguments = Vec::new();
        let told = prepare("ut2003", &place, "DM-Antalus-1", &mut arguments).unwrap();
        assert_eq!(told, Told::AtStart);
        assert_eq!(arguments, ["-exec=deck16-demo.txt"]);
        let text = fs::read_to_string(system.join(FILE)).unwrap();
        assert_eq!(text, "demoplay DM-Antalus-1\r\n");
    }

    #[test]
    fn unreal_is_given_all_of_a_recording_on_its_map() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Vortex2-1.dem");
        let packet = |moment: [u8; 8], sent: &[u8]| {
            let mut packet = moment.to_vec();
            packet.extend((sent.len() as u32).to_le_bytes());
            packet.extend(sent);
            packet
        };
        // A text as the game sends it, two bits into a byte.
        let said = |text: &str| {
            let mut sent = vec![0; text.len() + 3];
            for (at, letter) in text.bytes().enumerate() {
                sent[at + 1] |= letter << 2;
                sent[at + 2] |= letter >> 6;
            }
            sent
        };
        let later = [0, 0xaf, 0x53, 0, 0, 0, 0x80, 0x07];
        let with = |moment: [u8; 8]| {
            [
                packet([0; 8], &said("USES GUID=0 PKG=\"Vortex2\"")),
                packet([0; 8], &said("WELCOME LEVEL=Vortex2 LONE=0")),
                packet(moment, b"the player"),
                packet(moment, b""),
                packet(later, b"a step"),
                packet([0; 8], b"not one of the start"),
            ]
            .concat()
        };
        fs::write(&file, with([0; 8])).unwrap();
        let recorded = UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        let old = fs::File::options().write(true).open(&file).unwrap();
        old.set_modified(recorded).unwrap();
        drop(old);
        whole_from_the_start(&file).unwrap();
        assert_eq!(fs::read(&file).unwrap(), with(A_MOMENT));
        assert_eq!(
            fs::metadata(&file).unwrap().modified().unwrap(),
            recorded,
            "as old as it was"
        );
        // Once is enough, and nothing is left beside it.
        whole_from_the_start(&file).unwrap();
        assert_eq!(fs::read(&file).unwrap(), with(A_MOMENT));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        // What is no recording stays as it is.
        for other in [&b""[..], b"x", &said("WELCOME LEVEL=Vortex2")] {
            fs::write(&file, other).unwrap();
            whole_from_the_start(&file).unwrap();
            assert_eq!(fs::read(&file).unwrap(), other);
        }
    }

    /// Unreal Tournament 3 as Deck16 keeps it on a Mac: on a Windows drive
    /// of its own, with the user's part in the documents there.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_third_game_keeps_its_recordings_in_the_documents() {
        let dir = tempfile::tempdir().unwrap();
        let drive = dir.path().join("windows/ut3/drive_c");
        let game = drive.join("Games/UT3");
        let binaries = game.join("Binaries");
        fs::create_dir_all(&binaries).unwrap();
        let place = Place {
            install_dir: game.clone(),
            data_dir: game.clone(),
            executable: binaries.join("UT3.exe"),
            settings: None,
        };
        // Before its first start it has no folder there yet.
        assert_eq!(list("ut3", &place), None);
        let own = drive.join("users/somebody/Documents").join(OWN_3);
        fs::create_dir_all(own.join("Config")).unwrap();
        assert_eq!(folder("ut3", &place), Some(own.join("Demos")));
        assert_eq!(list("ut3", &place), Some(Vec::new()));

        let from = dir.path().join("cup.demo");
        fs::write(&from, "x").unwrap();
        assert_eq!(take("ut3", &place, &from).unwrap().name, "cup");
        assert!(own.join("Demos/cup.demo").is_file());
        // The file it runs at its start lies beside its program, and it is
        // taken past its films.
        let mut arguments = Vec::new();
        prepare("ut3", &place, "cup", &mut arguments).unwrap();
        assert_eq!(arguments, ["-exec=deck16-demo.txt", "-nomoviestartup"]);
        let text = fs::read_to_string(binaries.join(FILE)).unwrap();
        assert_eq!(text, "demoplay cup\r\n");
        let mut arguments = vec!["DM-Deck?game=UTGame.UTDeathmatch".to_owned()];
        record("ut3", &place, Some("DM-Deck"), &mut arguments).unwrap();
        assert_eq!(arguments[1], "-exec=deck16-demo.txt");
        // The map by its name, the rest as the game fills it in.
        let text = fs::read_to_string(binaries.join(FILE)).unwrap();
        assert_eq!(text, "demorec DM-Deck-%d-%t\r\n");
        // What the game makes of it can be told to it again, and Deck16
        // would give such a name itself.
        assert!(fits("DM-Deck-12-23-2026-38467123"));
        assert_eq!(rename("ut3", &place, "cup", "final").unwrap(), "final");
        assert!(own.join("Demos/final.demo").is_file());
    }

    /// The game of 2014 as Deck16 keeps it on a Mac.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_game_of_2014_keeps_each_recording_as_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let drive = dir.path().join("windows/ut4/drive_c");
        let game = drive.join("Games/UT4");
        let binaries = game.join("Engine/Binaries/Win64");
        fs::create_dir_all(&binaries).unwrap();
        let place = Place {
            install_dir: game.clone(),
            data_dir: game.clone(),
            executable: binaries.join("UE4-Win64-Shipping.exe"),
            settings: None,
        };
        assert_eq!(list("ut4", &place), None);
        let own = drive.join("users/somebody/Documents").join(OWN_4);
        fs::create_dir_all(own.join("Config")).unwrap();
        assert_eq!(list("ut4", &place), Some(Vec::new()));
        let demos = own.join("Demos");
        let made = demos.join("Deck16-20261226-031500");
        fs::create_dir_all(made.join("checkpoints")).unwrap();
        for (file, bytes) in [
            ("Deck16-20261226-031500.demo", 700),
            ("Deck16-20261226-031500.header", 20),
            ("Deck16-20261226-031500.replayinfo", 9),
            ("checkpoints/checkpoint0.cp", 100),
        ] {
            fs::write(made.join(file), vec![0; bytes]).unwrap();
        }
        // A folder without a recording of its name is none, nor is a file.
        fs::create_dir_all(demos.join("empty")).unwrap();
        fs::write(demos.join("loose.demo"), "x").unwrap();
        let all = list("ut4", &place).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(
            (all[0].name.as_str(), all[0].size),
            ("Deck16-20261226-031500", 829)
        );
        assert_eq!(all[0].path, made);
        assert!(all[0].playable);
        // It names no files, and is not brought as a file.
        assert_eq!(lacks("ut4", &place, &all[0].name), Some(Vec::new()));
        assert!(take("ut4", &place, &demos.join("loose.demo")).is_err());
        assert!(!is_there("ut4", &place, &demos.join("loose.demo")));

        // The game is told by what it is started with: no file, no map.
        let mut arguments = Vec::new();
        let told = prepare("ut4", &place, &all[0].name, &mut arguments).unwrap();
        assert_eq!(told, Told::AtStart);
        assert_eq!(arguments, ["-Deck16Replay=Deck16-20261226-031500"]);
        assert!(prepare("ut4", &place, "never", &mut Vec::new()).is_err());
        let mut arguments = Vec::new();
        assert_eq!(record("ut4", &place, None, &mut arguments).unwrap(), None);
        assert_eq!(arguments, ["-Deck16Record"]);

        // Another name goes to the folder and to the files called like it.
        assert_eq!(
            rename("ut4", &place, &all[0].name, "final").unwrap(),
            "final"
        );
        let after = demos.join("final");
        for file in [
            "final.demo",
            "final.header",
            "final.replayinfo",
            "checkpoints/checkpoint0.cp",
        ] {
            assert!(after.join(file).is_file(), "{file}");
        }
        assert!(!made.exists());
        assert_eq!(list("ut4", &place).unwrap()[0].name, "final");
        fs::create_dir_all(demos.join("other")).unwrap();
        fs::write(demos.join("other/other.demo"), "x").unwrap();
        let taken = rename("ut4", &place, "final", "other").unwrap_err();
        assert!(matches!(taken, DemoError::Taken));
    }

    #[test]
    fn what_a_recording_names_is_found_at_every_bit_and_in_wide_letters() {
        let files: Vec<(String, String, String)> = (0..40)
            .map(|number| {
                (
                    format!("{number:032X}"),
                    format!("Pack{number}"),
                    format!("Pack{number}.u"),
                )
            })
            .collect();
        let files: Vec<(&str, &str, &str)> = files
            .iter()
            .map(|(guid, package, file)| (guid.as_str(), package.as_str(), file.as_str()))
            .collect();
        let bytes = sample("DM-Deck16][", &files);
        let mut texts = Vec::new();
        texts_in(&bytes, 0..bytes.len(), &mut texts);
        let inside = told(texts, true);
        assert_eq!(inside.packages.len(), 40);
        assert_eq!(inside.needs.pieces[39].kept_as, format!("{:032X}-1", 39));
        assert_eq!(inside.map.as_deref(), Some("DM-Deck16]["));

        let wide: Vec<u8> = "USES GUID=00000000000000000000000000000002 PKG=Über FNAME=Über.u\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let mut bytes = vec![0x11, 0x22];
        bytes.extend(wide);
        let mut texts = Vec::new();
        texts_in(&bytes, 0..bytes.len(), &mut texts);
        assert_eq!(told(texts, false).needs.pieces[0].file, "Über.u");
    }

    #[test]
    fn a_recording_from_elsewhere_gets_a_name_the_game_can_be_told() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let from = dir.path().join("from");
        fs::create_dir_all(&from).unwrap();
        let file = from.join("Große Runde (1).DEM");
        fs::write(&file, b"one").unwrap();

        assert!(!is_there("ut99", &place, &file));
        let taken = take("ut99", &place, &file).unwrap();
        assert_eq!(
            (taken.name.as_str(), taken.fresh),
            ("Gro_e_Runde_(1)", true)
        );
        let demos = list("ut99", &place).unwrap();
        assert_eq!((demos.len(), demos[0].playable), (1, true));
        // The same again stays as it is; another of that name gets a number.
        assert!(is_there("ut99", &place, &file));
        assert!(!take("ut99", &place, &file).unwrap().fresh);
        fs::write(&file, b"two").unwrap();
        assert!(!is_there("ut99", &place, &file));
        let taken = take("ut99", &place, &file).unwrap();
        assert_eq!(
            (taken.name.as_str(), taken.fresh),
            ("Gro_e_Runde_(1)-2", true)
        );
        let first = dir.path().join("System/Gro_e_Runde_(1).dem");
        assert_eq!(fs::read(first).unwrap(), b"one");
        assert_eq!(list("ut99", &place).unwrap().len(), 2);
        // The folder of the later game is made when it is needed.
        let later = from.join("cup.demo4");
        fs::write(&later, b"cup").unwrap();
        assert_eq!(take("ut2004", &place, &later).unwrap().name, "cup");
        assert!(dir.path().join("Demos/cup.demo4").is_file());
        assert!(take("ut4", &place, &later).is_err());
    }

    #[test]
    fn a_recording_is_renamed_only_to_what_the_game_can_be_told() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let system = dir.path().join("System");
        fs::write(system.join("one.dem"), "1").unwrap();
        fs::write(system.join("two.dem"), "2").unwrap();

        let renamed = rename("ut99", &place, "one", " final-2026 ").unwrap();
        assert_eq!(renamed, "final-2026");
        assert!(system.join("final-2026.dem").is_file() && !system.join("one.dem").exists());
        for bad in ["two words", "", "a.b", "-x", "ä", &"x".repeat(65)] {
            let refused = rename("ut99", &place, "two", bad);
            assert!(matches!(refused, Err(DemoError::Name)), "{bad}");
        }
        let refused = rename("ut99", &place, "two", "final-2026");
        assert!(matches!(refused, Err(DemoError::Taken)));
        let refused = rename("ut99", &place, "none", "three");
        assert!(matches!(refused, Err(DemoError::Gone)));
        // Only its capitals may change, too.
        assert_eq!(rename("ut99", &place, "two", "Two").unwrap(), "Two");
        assert_eq!(fs::read_to_string(system.join("Two.dem")).unwrap(), "2");
        assert_eq!(lacks("ut99", &place, "none"), None);
        assert_eq!(lacks("ut99", &place, "Two"), Some(Vec::new()));
    }

    /// The two places of Unreal II: the game played alone, and its XMP.
    fn places_of_unreal_ii(dir: &Path) -> (Place, Place) {
        let system = dir.join("System");
        fs::create_dir_all(&system).unwrap();
        let of = |program: &str| Place {
            install_dir: dir.into(),
            data_dir: dir.into(),
            executable: system.join(format!("{program}.exe")),
            settings: Some(system.join(format!("{program}.ini"))),
        };
        (of("Unreal2"), of("U2XMP"))
    }

    #[test]
    fn the_recordings_of_unreal_ii_are_those_of_its_xmp() {
        let dir = tempfile::tempdir().unwrap();
        let (alone, xmp) = places_of_unreal_ii(dir.path());
        let system = dir.path().join("System");
        fs::write(system.join("first.dem"), "x").unwrap();
        // The game played alone neither records nor shows.
        assert_eq!(list("unreal2", &alone), None);
        assert_eq!(folder("unreal2", &alone), None);
        assert!(prepare("unreal2", &alone, "first", &mut Vec::new()).is_err());
        assert_eq!(made_with("unreal2"), Some(Extra::Xmp));
        assert_eq!(made_with("ut2003"), None);
        let demos = list("unreal2", &xmp).unwrap();
        assert_eq!((demos.len(), demos[0].playable), (1, true));

        // Before the game has made its keys it is started with the
        // recording alone, in the line endings of its system.
        let mut arguments = Vec::new();
        let told = prepare("unreal2", &xmp, "first", &mut arguments).unwrap();
        assert_eq!(told, Told::AtStart);
        assert_eq!(arguments, ["-exec=deck16-demo.txt"]);
        let run = fs::read_to_string(system.join(FILE)).unwrap();
        assert_eq!(run, "demoplay first\r\n");

        // One of them is renamed and thrown away like any other.
        assert_eq!(
            rename("unreal2", &xmp, "first", "Second").unwrap(),
            "Second"
        );
        assert!(system.join("Second.dem").is_file());
        assert!(matches!(
            rename("unreal2", &alone, "Second", "third"),
            Err(DemoError::Gone)
        ));
    }

    #[test]
    fn xmp_shows_a_recording_with_keys_that_do_not_fire() {
        let dir = tempfile::tempdir().unwrap();
        let (_, xmp) = places_of_unreal_ii(dir.path());
        let system = dir.path().join("System");
        fs::write(system.join("first.dem"), "x").unwrap();
        let names = "Aliases[0]=(Command=\"Button bFire | Fire\",Alias=\"Fire\")\r\n\
            Aliases[1]=(Command=\"Button bAltFire | AltFire\",Alias=\"AltFire\")\r\n\
            Aliases[2]=(Command=\"Button bJump | Jump\",Alias=\"Jump\")\r\n\
            Aliases[3]=(Command=\"Fire | Jump\",Alias=\"Both\")\r\n";
        let keys = format!(
            "[DefaultPlayer]\r\nName=Fire\r\n[Engine.Input]\r\n{names}\
            LeftMouse=Fire\r\nRightMouse=AltFire\r\nSpace=Jump\r\nN=demorec\r\n\
            Joy1=fire | OnRelease StopFire\r\nG=Both\r\n;UnknownB8=fire\r\n\
            [Engine.PlayerInput]\r\nFire=1\r\n"
        );
        fs::write(system.join(XMP_KEYS), &keys).unwrap();
        let own = "[Engine.Input]\r\nF=AltFire\r\nH=Both\r\n\r\n[Engine.Pawn]\r\n";
        fs::write(system.join(XMP_OWN_KEYS), own).unwrap();

        let mut arguments = Vec::new();
        prepare("unreal2", &xmp, "first", &mut arguments).unwrap();
        assert_eq!(
            arguments,
            ["-exec=deck16-demo.txt", "-userini=deck16-watch.ini"]
        );
        // The first fire shows the next player, the second and the key
        // that records do nothing; all else is as the player has it.
        let watch = fs::read_to_string(system.join(WATCH_KEYS)).unwrap();
        let expected = format!(
            "[DefaultPlayer]\r\nName=Fire\r\n[Engine.Input]\r\n{names}\
            LeftMouse=DemoViewNextPlayer\r\nRightMouse=\r\nSpace=Jump\r\nN=\r\n\
            Joy1=DemoViewNextPlayer\r\nG=DemoViewNextPlayer\r\n;UnknownB8=fire\r\n\
            [Engine.PlayerInput]\r\nFire=1\r\n"
        );
        assert_eq!(watch, expected);
        // What they changed counts before it, and is seen with the names
        // the first file gives.
        let own_watch = fs::read_to_string(system.join("Mydeck16-watch.ini")).unwrap();
        assert_eq!(
            own_watch,
            "[Engine.Input]\r\nF=\r\nH=DemoViewNextPlayer\r\n\r\n[Engine.Pawn]\r\n"
        );
        // Their own keys stay as they are.
        assert_eq!(fs::read_to_string(system.join(XMP_KEYS)).unwrap(), keys);
        assert_eq!(fs::read_to_string(system.join(XMP_OWN_KEYS)).unwrap(), own);

        // Without changes of theirs, none of an earlier time may count.
        fs::remove_file(system.join(XMP_OWN_KEYS)).unwrap();
        prepare("unreal2", &xmp, "first", &mut Vec::new()).unwrap();
        assert!(!system.join("Mydeck16-watch.ini").exists());
    }

    #[test]
    fn xmp_shows_a_recording_with_the_camera_on_its_player() {
        let dir = tempfile::tempdir().unwrap();
        let (alone, xmp) = places_of_unreal_ii(dir.path());
        let system = dir.path().join("System");
        fs::write(system.join("first.dem"), "x").unwrap();
        // A game that has not run has no settings to copy.
        assert_eq!(camera("unreal2", &xmp).unwrap(), None);
        let settings = "[Engine.Engine]\r\nConsole=UI.UIConsole\r\n\r\n\
            [WinDrv.WindowsClient]\r\nWindowedViewportX=800\r\n";
        fs::write(system.join("U2XMP.ini"), settings).unwrap();
        fs::write(system.join("Unreal2.ini"), settings).unwrap();

        let mut arguments = Vec::new();
        prepare("unreal2", &xmp, "first", &mut arguments).unwrap();
        assert_eq!(arguments, ["-exec=deck16-demo.txt"]);
        // The window is laid after that, and has to be in the copy.
        let wide = settings.replace("=800", "=1728");
        fs::write(system.join("U2XMP.ini"), &wide).unwrap();
        // It is started with a copy that names what follows the player;
        // see `xmp_camera`.
        assert_eq!(
            camera("unreal2", &xmp).unwrap().as_deref(),
            Some("-ini=deck16-watch-game.ini")
        );
        assert!(system.join("Deck16Demo.u").is_file());
        let copy = fs::read_to_string(system.join("deck16-watch-game.ini")).unwrap();
        assert_eq!(
            copy,
            format!("{wide}\r\n[UI.UIConsole]\r\nPlugIn=Class'Deck16Demo.Follow'\r\n")
        );
        assert_eq!(fs::read_to_string(system.join("U2XMP.ini")).unwrap(), wide);

        // Not for the game played alone, which shows no recordings, and
        // not for another game.
        assert_eq!(camera("unreal2", &alone).unwrap(), None);
        assert_eq!(camera("ut2004", &xmp).unwrap(), None);
    }

    #[test]
    fn xmp_records_with_the_first_key_that_is_free() {
        let keys =
            |rest: &str| format!("[Engine.Input]\r\nSpace=Jump\r\n{rest}[Engine.Pawn]\r\nN=1\r\n");
        let key = |keys: &str, own: Option<&str>| record_key_in(keys, own);
        let free = keys("B=\r\nN=\r\nX=\r\n");
        assert_eq!(key(&free, None), Some(("N".to_owned(), false)));
        // A key that is not named at all is free as well.
        assert_eq!(key(&keys(""), None), Some(("N".to_owned(), false)));
        // What lies on a key stays, in the game's file and in theirs.
        let taken = keys("B=\r\nN=Say Hello\r\nX=\r\n");
        assert_eq!(key(&taken, None), Some(("B".to_owned(), false)));
        let theirs = "[Engine.Input]\r\nb=Jump\r\n";
        assert_eq!(key(&taken, Some(theirs)), Some(("X".to_owned(), false)));
        // A key they emptied is theirs too.
        let emptied = "[Engine.Input]\r\nN=\r\nB=\r\nX=\r\n";
        assert_eq!(key(&free, Some(emptied)), None);
        // The key that records already is the one, whoever laid it.
        let laid = keys("B=\r\nN=demorec\r\nX=\r\n");
        assert_eq!(key(&laid, None), Some(("N".to_owned(), true)));
        let own = "[Engine.Input]\r\nF12=DemoRec | Say Recording\r\n";
        assert_eq!(key(&laid, Some(own)), Some(("F12".to_owned(), true)));
        // Not if they put something else on it since.
        let moved = "[Engine.Input]\r\nN=Jump\r\n";
        assert_eq!(key(&laid, Some(moved)), Some(("B".to_owned(), false)));

        // The card is told the key of XMP, and none for the game alone.
        let dir = tempfile::tempdir().unwrap();
        let (alone, xmp) = places_of_unreal_ii(dir.path());
        let system = dir.path().join("System");
        assert_eq!(record_key("unreal2", &xmp), None);
        fs::write(system.join(XMP_KEYS), &taken).unwrap();
        assert_eq!(record_key("unreal2", &xmp).as_deref(), Some("B"));
        fs::write(system.join(XMP_OWN_KEYS), theirs).unwrap();
        assert_eq!(record_key("unreal2", &xmp).as_deref(), Some("X"));
        assert_eq!(record_key("unreal2", &alone), None);
        assert_eq!(record_key("ut2003", &xmp), None);
    }

    #[test]
    fn a_recording_is_offered_again_only_where_its_picture_may_have_stayed_black() {
        // Asked for later, left soon, ended as it should.
        assert!(worth_again("ut2004", Told::Later, 12, true));
        assert!(worth_again("ut2004", Told::Later, LEFT_SOON - 1, true));
        // Watched for a while.
        assert!(!worth_again("ut2004", Told::Later, LEFT_SOON, true));
        // It fell over, and that is told in another way.
        assert!(!worth_again("ut2004", Told::Later, 3, false));
        // Told at its start, a game shows it.
        assert!(!worth_again("ut2004", Told::AtStart, 3, true));
        // No other game was seen to keep its picture black.
        assert!(!worth_again("unreal", Told::Later, 3, true));
    }
}
