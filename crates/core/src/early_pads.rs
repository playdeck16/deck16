// SPDX-License-Identifier: GPL-3.0-only

//! Controllers for the games that look for them only once, at their start,
//! and the right screen for those that know only the main one.
//!
//! On a Mac, Unreal Tournament and Unreal Tournament 2004 look before macOS
//! has told them of any, see `packaging/mac/pads.m`. The library made from
//! that file helps, but macOS loads nothing into a program that is sealed
//! the way these are. The game of the user is not touched for that: Deck16
//! keeps a copy of the application in its own folder, whose program has a
//! plain seal. On the disks of today's Macs the copy shares the room of the
//! original and is made in a moment. Saved games, settings and everything
//! installed lie elsewhere and are the same for both.
//!
//! The same library keeps the pointer of the two oldest games on their
//! screen while a menu is open, see [`lets_go`]. It tells Unreal Tournament
//! how large its texts are to be, see [`tells_inch`]. And it asks Unreal and
//! Unreal Tournament 2004 for a recording once their picture stands, see
//! [`asks_later`]. Unreal Tournament 2004 is always started from the copy, see
//! [`keeps_a_file`].
//!
//! What is written into a copy breaks its seal, and macOS may call a program
//! with a broken one damaged. So the seal is looked at before every start and
//! made anew where it does not fit, see [`seal`].

use std::ffi::OsString;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::UNIX_EPOCH;

use crate::controls::Profile;
use crate::play::Place;
use crate::remove::{files_in, program_of};
use crate::screen::Area;

/// Where the copies are, in Deck16's folder.
const FOLDER: &str = "with-controller";
/// Beside a copy: what it was made from.
const STAMP: &str = "made-from.txt";
/// Beside it: what the copy looked like when its seal was last known to fit.
const SEALED: &str = "sealed.txt";

static LIBRARY: OnceLock<PathBuf> = OnceLock::new();
/// The one for Flycast, see `packaging/mac/catch.m`.
static CATCH: OnceLock<PathBuf> = OnceLock::new();
/// The one for RPCS3 and PCSX2, see `packaging/mac/centre.m`.
static CENTRE: OnceLock<PathBuf> = OnceLock::new();
/// Two buttons that change places in the game started next.
static CHANGED: Mutex<Option<(usize, usize)>> = Mutex::new(None);
/// The screen the game started next is to open on, and whether there is a
/// controller to wait for.
static AREA: Mutex<(Option<Area>, bool)> = Mutex::new((None, true));
/// Whether the library is to keep the pointer of the game started next.
static KEEPS: AtomicBool = AtomicBool::new(false);
/// Whether the game started next is told how many pixels an inch has.
static TOLD: AtomicBool = AtomicBool::new(false);
/// As many as a point of paper has parts of an inch. A text of 40 points is
/// 40 pixels high then, as those are that the game brings ready made.
const INCH: &str = "72";
/// What the library is to ask the game started next for, and whether it is to
/// wait for that game's word that it runs, see [`waits`].
static LATER: Mutex<Option<(String, bool)>> = Mutex::new(None);
/// The names the library reaches a game by, as its files list them: its
/// running engine, the command that takes what the console takes, its
/// notes, and its word that it runs.
const ENGINE: &[u8] = b"\0__ZN7UEngine7GEngineE\0";
const ASKED_BY: &[u8] = b"\0__ZN11UGameEngine4ExecEPKwR13FOutputDevice\0";
const NOTES: &[u8] = b"\0_GLog\0";
const RUNS: &[u8] = b"\0_GIsRunning\0";
/// The files of one game and the names each of them has to list.
type Names = [(Listed, &'static [&'static [u8]])];
/// What was found, and for which files: their sizes and times. One line
/// for each program that was asked about.
static REACHED: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());

/// The file that lists a name.
#[derive(Clone, Copy)]
enum Listed {
    /// One beside the program, by its name.
    Beside(&'static str),
    /// The program itself.
    Program,
}

/// The engine of Unreal Tournament 2004 lies in files of its own beside
/// its program.
const OF_2004: &Names = &[
    (Listed::Beside("Engine.dylib"), &[ENGINE, ASKED_BY]),
    (Listed::Beside("Core.dylib"), &[NOTES]),
];
/// Unreal is one program.
const OF_UNREAL: &Names = &[(Listed::Program, &[ENGINE, ASKED_BY, NOTES, RUNS])];
/// As many programs as are remembered, more than there are such games.
const REMEMBERED: usize = 8;

/// Where the names are listed that the library reaches a game by. `None`:
/// not a game that is asked.
fn reached_by(game: &str) -> Option<&'static Names> {
    match game {
        "ut2004" => Some(OF_2004),
        "unreal" => Some(OF_UNREAL),
        _ => None,
    }
}

/// Whether the library waits for a game's word that it runs before it asks.
///
/// Unreal says so itself, and gets what it is asked for from the level it
/// is in: its starter sets the word when it enters the loop it runs in,
/// after the first map is there, and takes it back when it leaves. Read in
/// the program of version 227k. Unreal Tournament 2004 was measured without
/// that wait and is left as it was measured.
fn waits(game: &str) -> bool {
    game == "unreal"
}

/// The games that give the pointer back in their menus, also where they
/// fill a screen: beside a second screen it walks over there. In a fight
/// they take the mouse for themselves. Unreal Tournament 2004 holds it in
/// its menus as well and draws a pointer of its own.
fn lets_go(game: &str) -> bool {
    matches!(game, "unreal" | "ut99")
}

/// Whether a game writes into its own application, and is therefore always
/// started from the copy.
///
/// Unreal Tournament 2004 keeps there what its Metal renderer has made ready
/// for the graphics card, when it ends. macOS lets nobody change a sealed
/// application that has run once but those who made it, and a game counts as
/// the one who started it: the file was refused, and the user read that
/// Deck16 was kept from changing apps. The copy is not guarded that way, as
/// tried with a program sealed and copied like this one.
fn keeps_a_file(game: &str) -> bool {
    game == "ut2004"
}

/// Whether a game can be asked for a recording after its start, by the
/// library, instead of being told at its start.
///
/// Unreal Tournament 2004, told at its start, loads the map in the moment
/// its window has opened. On a Mac that window stayed black to the end in
/// about every third start through Deck16 (12 of 37), with the game drawing
/// on behind it; without a recording none of twenty starts did. Its settings
/// and its log were the same in a black start and in a good one. Asked while
/// a match was running, it showed the recording in ten starts of ten. From
/// outside it takes one only at its start: it has no address for one, and
/// the file it runs at its start cannot wait. So the library asks from
/// inside, once the window has stood for a while, with the command the
/// console takes. That needs a version of the game whose engine is reached
/// by the names the library uses; for another one Deck16 does not offer it.
///
/// Unreal cannot be told at its start on a Mac, see [`crate::demos::shows`],
/// and has no address for a recording either. Its level takes the same
/// command, and its engine hands it on. Read in the program of version
/// 227k; the library is in that game already where it keeps the pointer.
pub fn asks_later(game: &str, place: &Place) -> bool {
    cfg!(target_os = "macos") && LIBRARY.get().is_some() && reached(game, &place.executable)
}

/// Whether the files of a game list the names in [`reached_by`]. They are
/// read once and again after a patch.
fn reached(game: &str, program: &Path) -> bool {
    let (Some(lists), Some(folder)) = (reached_by(game), program.parent()) else {
        return false;
    };
    let file = |listed: Listed| match listed {
        Listed::Beside(name) => folder.join(name),
        Listed::Program => program.to_owned(),
    };
    let mut stamp = String::new();
    for (listed, _) in lists {
        let file = file(*listed);
        let Ok(about) = fs::metadata(&file) else {
            return false;
        };
        let time = about.modified().ok().and_then(|time| {
            let since = time.duration_since(UNIX_EPOCH).ok()?;
            Some(since.as_nanos())
        });
        stamp.push_str(&format!("{} {} {time:?}\n", file.display(), about.len()));
    }
    let mut known = REACHED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, found)) = known.iter().find(|(of, _)| *of == stamp) {
        return *found;
    }
    let found = lists
        .iter()
        .all(|(listed, names)| fs::read(file(*listed)).is_ok_and(|all| lists_all(&all, names)));
    // What a patch has replaced is of no use any more, and falls out.
    if known.len() >= REMEMBERED {
        known.remove(0);
    }
    known.push((stamp, found));
    found
}

/// Whether a file lists each of these names. Each begins and ends with the
/// byte that parts the names of such a list, so the file is gone through
/// once, from one such byte to the next. Such files are full of that byte:
/// the letter after it is looked at before the rest.
fn lists_all(all: &[u8], names: &[&[u8]]) -> bool {
    let mut found = vec![false; names.len()];
    let mut from = 0;
    while let Some(next) = all[from..].iter().position(|byte| *byte == 0) {
        let rest = &all[from + next..];
        for (name, found) in names.iter().zip(&mut found) {
            *found = *found || (rest.get(1) == name.get(1) && rest.starts_with(name));
        }
        from += next + 1;
    }
    found.iter().all(|found| *found)
}

/// Whether the library tells a game how many pixels an inch of the screen
/// has. Unreal Tournament makes its larger texts in points of paper. On a
/// screen with 254 pixels to the inch the head of its scoreboard lay across
/// the names below it, and its menus could not be made larger.
pub(crate) fn tells_inch(game: &str) -> bool {
    can_move(game)
}

/// Whether a game that would open on the main screen can be sent to another.
pub fn can_move(game: &str) -> bool {
    cfg!(target_os = "macos") && game == "ut99" && LIBRARY.get().is_some()
}

/// The buttons as the games get to see them. Only with the library, which
/// lets two of them change places, see [`crate::classic::within_reach`].
pub(crate) fn seen(pad: &[String]) -> Vec<String> {
    let mut seen = pad.to_vec();
    let changed = LIBRARY
        .get()
        .and_then(|_| crate::classic::within_reach(pad));
    if let Some((one, other)) = changed {
        seen.swap(one, other);
    }
    seen
}

/// Tells where the library is. Left out, the games start as they are.
pub fn set_library(library: PathBuf) {
    if library.is_file() {
        let _ = LIBRARY.set(library);
    }
}

/// Tells where the one is with which a click into the picture is enough for
/// Flycast to take the mouse.
pub fn set_catch(library: PathBuf) {
    if library.is_file() {
        let _ = CATCH.set(library);
    }
}

/// Tells where the one is with which RPCS3 and PCSX2 can put the pointer
/// back into the middle of their window.
pub fn set_centre(library: PathBuf) {
    if library.is_file() {
        let _ = CENTRE.set(library);
    }
}

/// What the emulator needs in its surroundings for its mouse.
pub(crate) fn catching(emulator: &str) -> Option<(&'static str, OsString)> {
    let library = match emulator {
        "flycast" => &CATCH,
        "rpcs3" => &CENTRE,
        _ => return None,
    };
    let library = library.get().filter(|file| file.is_file())?;
    Some(("DYLD_INSERT_LIBRARIES", library.into()))
}

/// The program to start in place of the game's own, if it is one of those
/// games. `pad` is the wish for the controller and the names of its buttons,
/// see [`crate::classic::button_names`], if there is one. `area` is the
/// screen to open on if that is not the main one. `beside`: there is more
/// than one screen, so a pointer could leave the one the game is on.
/// `later` is what to ask the game for once its picture stands, to show a
/// recording or to make one, in the words of its console, see [`asks_later`]. Not to be called while the game is running.
pub fn program(
    game: &str,
    place: &Place,
    data_dir: &Path,
    pad: Option<(&Profile, &[String])>,
    area: Option<Area>,
    beside: bool,
    later: Option<&str>,
) -> io::Result<Option<PathBuf>> {
    let pad = pad.filter(|_| matches!(game, "ut99" | "ut2004"));
    let area = area.filter(|_| can_move(game));
    let keeps = beside && lets_go(game);
    let later = later.filter(|_| asks_later(game, place));
    let inch = tells_inch(game);
    let asked = pad.is_some() || area.is_some() || keeps || later.is_some() || inch;
    let wanted = asked || keeps_a_file(game);
    if !cfg!(target_os = "macos") || LIBRARY.get().is_none() || !wanted {
        return Ok(None);
    }
    let program = copy(place, &data_dir.join(FOLDER).join(game))?;
    let copy = Place {
        executable: program.clone(),
        ..place.clone()
    };
    *AREA.lock().unwrap_or_else(PoisonError::into_inner) = (area, pad.is_some());
    KEEPS.store(keeps, Ordering::Relaxed);
    TOLD.store(inch, Ordering::Relaxed);
    *LATER.lock().unwrap_or_else(PoisonError::into_inner) =
        later.map(|command| (command.to_owned(), waits(game)));
    *CHANGED.lock().unwrap_or_else(PoisonError::into_inner) =
        pad.and_then(|(_, pad)| crate::classic::within_reach(pad));
    match pad {
        Some((profile, pad)) => {
            crate::classic::lay_defaults(&copy, place, game, profile, &seen(pad))?;
        }
        None => crate::classic::own_defaults(&copy, place)?,
    }
    seal(&copy, place)?;
    Ok(Some(program))
}

/// The emulator to start in place of its own program, where it knows only the
/// main screen and is to open on another: a copy with a plain seal, and what
/// it needs in its surroundings.
pub(crate) fn elsewhere(
    emulator: &str,
    program: &Path,
    data_dir: &Path,
    area: Area,
) -> Option<(PathBuf, Vec<(&'static str, OsString)>)> {
    let library = LIBRARY.get().filter(|file| file.is_file())?;
    if !cfg!(target_os = "macos") || emulator != "xemu" {
        return None;
    }
    let place = Place {
        executable: program.to_owned(),
        install_dir: program.parent()?.to_owned(),
        data_dir: data_dir.to_owned(),
        settings: None,
    };
    let copy = copy(&place, &data_dir.join(FOLDER).join(emulator)).ok()?;
    let on = format!("{} {} {} {}", area.left, area.top, area.width, area.height);
    let environment = vec![
        ("DYLD_INSERT_LIBRARIES", library.into()),
        ("DECK16_AREA", on.into()),
        ("DECK16_NO_PAD", "1".into()),
    ];
    Some((copy, environment))
}

/// The emulator to start in place of its own program, where the library for
/// its mouse does not get into that one because of its seal: a copy with a
/// plain one, and what it needs in its surroundings.
pub(crate) fn with_mouse(
    emulator: &str,
    program: &Path,
    data_dir: &Path,
) -> Option<(PathBuf, Vec<(&'static str, OsString)>)> {
    if !cfg!(target_os = "macos") || emulator != "pcsx2" {
        return None;
    }
    let library = CENTRE.get().filter(|file| file.is_file())?;
    let place = Place {
        executable: program.to_owned(),
        install_dir: program.parent()?.to_owned(),
        data_dir: data_dir.to_owned(),
        settings: None,
    };
    let copy = copy(&place, &data_dir.join(FOLDER).join(emulator)).ok()?;
    Some((copy, vec![("DYLD_INSERT_LIBRARIES", library.into())]))
}

/// The copy of a game alone, for what else Deck16 loads into it, see
/// [`crate::measure`].
pub fn plain_copy(game: &str, place: &Place, data_dir: &Path) -> io::Result<PathBuf> {
    let program = copy(place, &data_dir.join(FOLDER).join(game))?;
    let copy = Place {
        executable: program.clone(),
        ..place.clone()
    };
    seal(&copy, place)?;
    Ok(program)
}

/// Where the copy of a game or an emulator lies, if there is one.
pub(crate) fn copy_of(name: &str, data_dir: &Path) -> PathBuf {
    data_dir.join(FOLDER).join(name)
}

/// The game is being removed, and its copy goes with it.
pub(crate) fn forget(game: &str, data_dir: &Path) {
    let _ = fs::remove_dir_all(data_dir.join(FOLDER).join(game));
}

/// The bytes that become free with the copy of a game: the files that are
/// not as in `application`, which it was made from. The others are clones,
/// and share the room of the original.
pub(crate) fn room_of(game: &str, application: &Path, data_dir: &Path) -> u64 {
    let folder = copy_of(game, data_dir);
    let Some(beside) = application.parent() else {
        return 0;
    };
    crate::remove::size_of(&own_files(&folder, beside))
}

/// The room the copies only seem to take, see [`room_of`].
pub(crate) fn shared_room(data_dir: &Path) -> u64 {
    copies(data_dir)
        .filter_map(|(folder, application)| {
            let own = crate::remove::size_of(&own_files(&folder, application.parent()?));
            let all = crate::remove::size_of(&files_in(&folder));
            Some(all.saturating_sub(own))
        })
        .sum()
}

/// The files below `copy` that are not the very same below `original`. A
/// copy on another disk shares nothing.
fn own_files(copy: &Path, original: &Path) -> Vec<PathBuf> {
    let same = |file: &PathBuf| {
        let inside = file.strip_prefix(copy).ok()?;
        let one = fs::symlink_metadata(file).ok()?;
        let other = fs::symlink_metadata(original.join(inside)).ok()?;
        let as_it_was = one.len() == other.len()
            && one.modified().ok()? == other.modified().ok()?
            && on_one_disk(&one, &other);
        Some(as_it_was)
    };
    let mut files = files_in(copy);
    files.retain(|file| same(file) != Some(true));
    files
}

#[cfg(unix)]
fn on_one_disk(one: &fs::Metadata, other: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    one.dev() == other.dev()
}

/// There are copies on the Mac only.
#[cfg(not(unix))]
fn on_one_disk(_: &fs::Metadata, _: &fs::Metadata) -> bool {
    false
}

/// Every copy that is whole, and the application it was made from.
fn copies(data_dir: &Path) -> impl Iterator<Item = (PathBuf, PathBuf)> {
    fs::read_dir(data_dir.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let made_from = fs::read_to_string(entry.path().join(STAMP)).ok()?;
            let application = made_from.lines().next()?.into();
            Some((entry.path(), application))
        })
}

/// The copies of what somebody has deleted without Deck16. A disk that is
/// not there now is no reason: then the folder of the original is missing
/// too. Nor is a copy taken away while it runs.
pub(crate) fn orphans(data_dir: &Path) -> Vec<PathBuf> {
    let gone = |application: &Path| {
        let known = application.starts_with(data_dir)
            || application.parent().is_some_and(|folder| folder.is_dir());
        known && fs::symlink_metadata(application).is_err()
    };
    let runs = |folder: &Path, application: &Path| {
        let name = application.file_name().unwrap_or_default();
        let programs = fs::read_dir(folder.join(name).join("Contents/MacOS"));
        programs
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .any(|entry| crate::play::is_running(&entry.path()))
    };
    copies(data_dir)
        .filter(|(folder, application)| gone(application) && !runs(folder, application))
        .map(|(folder, _)| folder)
        .collect()
}

/// What a program needs in its surroundings, if it is one of the copies.
pub(crate) fn environment(program: &Path) -> Vec<(&'static str, OsString)> {
    let ours = program.components().any(|part| part.as_os_str() == FOLDER);
    if let Some(measured) = crate::measure::environment() {
        return if ours { measured.into() } else { Vec::new() };
    }
    // A program that is to load what is not there does not start at all.
    let Some(library) = LIBRARY.get().filter(|file| ours && file.is_file()) else {
        return Vec::new();
    };
    let mut environment = vec![("DYLD_INSERT_LIBRARIES", library.into())];
    if let Some((one, other)) = *CHANGED.lock().unwrap_or_else(PoisonError::into_inner) {
        environment.push(("DECK16_BUTTONS", format!("{one} {other}").into()));
    }
    let (area, with_pad) = *AREA.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(at) = area {
        let area = format!("{} {} {} {}", at.left, at.top, at.width, at.height);
        environment.push(("DECK16_AREA", area.into()));
    }
    if !with_pad {
        environment.push(("DECK16_NO_PAD", "1".into()));
    }
    if KEEPS.load(Ordering::Relaxed) {
        environment.push(("DECK16_KEEP", "1".into()));
    }
    if TOLD.load(Ordering::Relaxed) {
        environment.push(("DECK16_INCH", INCH.into()));
    }
    let later = LATER.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((command, waits)) = later.as_ref() {
        environment.push(("DECK16_DEMO", command.into()));
        if *waits {
            environment.push(("DECK16_DEMO_LOOP", "1".into()));
        }
    }
    environment
}

/// Changes with every patch: the program and the list of all files that the
/// seal covers, by size and time.
fn stamp(application: &Path, program: &Path) -> io::Result<String> {
    let mut stamp = format!("{}\n", application.display());
    for file in [
        program.to_owned(),
        application.join("Contents/_CodeSignature/CodeResources"),
    ] {
        if let Ok(about) = fs::metadata(&file) {
            let time = about.modified()?.duration_since(UNIX_EPOCH);
            let time = time.map_or(0, |time| time.as_nanos());
            stamp.push_str(&format!("{} {time}\n", about.len()));
        }
    }
    Ok(stamp)
}

fn copy(place: &Place, folder: &Path) -> io::Result<PathBuf> {
    let application = program_of(place);
    let (Some(name), Ok(inside)) = (
        application.file_name(),
        place.executable.strip_prefix(&application),
    ) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not an application",
        ));
    };
    let program = folder.join(name).join(inside);
    let wanted = stamp(&application, &place.executable)?;
    let mark = folder.join(STAMP);
    if program.is_file() && fs::read_to_string(&mark).is_ok_and(|made_from| made_from == wanted) {
        return Ok(program);
    }
    if folder.exists() {
        fs::remove_dir_all(folder)?;
    }
    fs::create_dir_all(folder)?;
    let made = run(Command::new("/bin/cp")
        // As a clone where the disk can do that, with everything as it is.
        .arg("-cRp")
        .arg(&application)
        .arg(folder))
    .and_then(|()| sign(&program))
    // Last, so that half a copy is never taken for a whole one.
    .and_then(|()| fs::write(&mark, wanted));
    if let Err(error) = made {
        let _ = fs::remove_dir_all(folder);
        return Err(error);
    }
    Ok(program)
}

/// Makes the seal of a copy fit what is in it, if it does not. The game may
/// have written there since, or Deck16 has laid its defaults. Asking macOS
/// takes two seconds with Unreal Tournament, so it is asked only if a file
/// is not as it was the last time.
fn seal(copy: &Place, original: &Place) -> io::Result<()> {
    let application = program_of(copy);
    let mark = application.with_file_name(SEALED);
    if fs::read_to_string(&mark).is_ok_and(|then| then == looks(&application)) {
        return Ok(());
    }
    make_fit(copy, original, &application)?;
    fs::write(&mark, looks(&application))
}

/// Every file of an application by its name, size and time, made short.
fn looks(application: &Path) -> String {
    let mut files = files_in(application);
    files.sort();
    let mut all = DefaultHasher::new();
    for file in files {
        let about = fs::symlink_metadata(&file).ok();
        let time = about.as_ref().and_then(|about| about.modified().ok());
        (&file, about.map(|about| about.len()), time).hash(&mut all);
    }
    format!("{:016x}\n", all.finish())
}

fn make_fit(copy: &Place, original: &Place, application: &Path) -> io::Result<()> {
    let fits = run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(application));
    if fits.is_ok() {
        return Ok(());
    }
    // Beside the program, every file has a seal of its own, whatever it is.
    let beside = Path::new("Contents/MacOS");
    let changed = own_files(
        &application.join(beside),
        &program_of(original).join(beside),
    );
    for file in changed.iter().filter(|file| **file != copy.executable) {
        run(Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(file))?;
    }
    sign(&copy.executable)
}

/// Gives the application of a program a plain seal over all of its files.
fn sign(program: &Path) -> io::Result<()> {
    run(Command::new("/usr/bin/codesign")
        .args([
            "--force",
            "--sign",
            "-",
            "--preserve-metadata=identifier,entitlements",
        ])
        .arg(program))
}

fn run(command: &mut Command) -> io::Result<()> {
    let name = command.get_program().to_string_lossy().into_owned();
    let output = command.stdin(Stdio::null()).output()?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(io::Error::other(format!("{name}: {}", said.trim())))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn a_game_gets_a_copy_with_a_plain_seal_and_a_new_one_after_a_patch() {
        let home = tempfile::tempdir().unwrap();
        let contents = home.path().join("Applications/Early Pads.app/Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::write(contents.join("Info.plist"), "<plist><dict/></plist>").unwrap();
        let executable = contents.join("MacOS/EarlyPadsTest");
        fs::copy("/usr/bin/true", &executable).unwrap();
        let place = Place {
            install_dir: home.path().join("Applications"),
            data_dir: home.path().to_owned(),
            executable: executable.clone(),
            settings: None,
        };
        let before = fs::read(&executable).unwrap();
        let folder = home.path().join(FOLDER).join("ut99");

        let program = copy(&place, &folder).unwrap();
        assert_eq!(
            program,
            folder.join("Early Pads.app/Contents/MacOS/EarlyPadsTest")
        );
        assert!(Command::new(&program).status().unwrap().success());
        assert_ne!(fs::read(&program).unwrap(), before);
        // The game itself stays as it was.
        assert_eq!(fs::read(&executable).unwrap(), before);

        // The same again is the same copy.
        fs::write(folder.join("here"), "").unwrap();
        assert_eq!(copy(&place, &folder).unwrap(), program);
        assert!(folder.join("here").exists());

        // Patched, it is made anew.
        fs::copy("/usr/bin/false", &executable).unwrap();
        fs::File::open(&executable)
            .unwrap()
            .set_modified(UNIX_EPOCH)
            .unwrap();
        assert_eq!(copy(&place, &folder).unwrap(), program);
        assert!(!folder.join("here").exists());
        assert!(!Command::new(&program).status().unwrap().success());
    }

    /// An application that is sealed like the games: with a file among its
    /// resources, and one beside the program that has a seal of its own.
    fn sealed(home: &Path) -> Place {
        let contents = home.join("Applications/Sealed Game.app/Contents");
        let beside = contents.join("MacOS/System");
        let resources = contents.join("Resources/System");
        fs::create_dir_all(&beside).unwrap();
        fs::create_dir_all(&resources).unwrap();
        let about = "<plist><dict><key>CFBundleExecutable</key>\
                     <string>SealedGameTest</string></dict></plist>";
        fs::write(contents.join("Info.plist"), about).unwrap();
        fs::write(beside.join("DefUser.ini"), "[Engine.Input]\nJoy1=\n").unwrap();
        fs::write(resources.join("Default.ini"), "[Engine.Engine]\n").unwrap();
        let executable = contents.join("MacOS/SealedGameTest");
        fs::copy("/usr/bin/true", &executable).unwrap();
        run(Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(beside.join("DefUser.ini")))
        .unwrap();
        sign(&executable).unwrap();
        Place {
            install_dir: home.join("Applications"),
            data_dir: home.to_owned(),
            executable,
            settings: None,
        }
    }

    fn seal_fits(program: &Path) -> bool {
        let application = program.ancestors().nth(3).unwrap();
        run(Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(application))
        .is_ok()
    }

    #[test]
    fn a_copy_that_was_written_into_gets_a_seal_that_fits_again() {
        let home = tempfile::tempdir().unwrap();
        let place = sealed(home.path());
        assert!(seal_fits(&place.executable));
        let program = plain_copy("ut2004", &place, home.path()).unwrap();
        assert!(seal_fits(&program));
        let inside = program.ancestors().nth(2).unwrap().to_owned();

        // What the game keeps for the graphics card, and what Deck16 lays.
        let kept = inside.join("Resources/System/MetalPipelineCache.bin");
        fs::write(&kept, [7; 5000]).unwrap();
        assert!(!seal_fits(&program));
        assert_eq!(plain_copy("ut2004", &place, home.path()).unwrap(), program);
        assert!(seal_fits(&program));
        assert_eq!(fs::read(&kept).unwrap(), [7; 5000]);

        let defaults = inside.join("MacOS/System/DefUser.ini");
        fs::remove_file(&defaults).unwrap();
        fs::write(&defaults, "[Engine.Input]\nJoy1=Jump\n").unwrap();
        fs::write(&kept, [8; 6000]).unwrap();
        assert!(!seal_fits(&program));
        plain_copy("ut2004", &place, home.path()).unwrap();
        assert!(seal_fits(&program));
        assert!(fs::read_to_string(&defaults).unwrap().contains("Jump"));
        assert!(Command::new(&program).status().unwrap().success());

        // One that fits is left as it is, and macOS is not even asked.
        let time = |file: &Path| fs::metadata(file).unwrap().modified().unwrap();
        let mark = copy_of("ut2004", home.path()).join(SEALED);
        let before = (time(&program), time(&mark));
        plain_copy("ut2004", &place, home.path()).unwrap();
        assert_eq!((time(&program), time(&mark)), before);
        // And the game itself was never touched.
        assert!(seal_fits(&place.executable));
    }

    #[test]
    fn a_copy_takes_only_the_room_of_what_is_its_own() {
        let home = tempfile::tempdir().unwrap();
        let place = sealed(home.path());
        let application = program_of(&place);
        assert_eq!(room_of("ut2004", &application, home.path()), 0);
        let program = plain_copy("ut2004", &place, home.path()).unwrap();
        let little = room_of("ut2004", &application, home.path());
        let whole = crate::remove::size_of(&files_in(&copy_of("ut2004", home.path())));
        assert!(little > 0 && little < whole, "{little} of {whole}");
        assert_eq!(shared_room(home.path()), whole - little);
        let inside = program.ancestors().nth(2).unwrap();
        fs::write(inside.join("Resources/System/Cache.bin"), [7; 5000]).unwrap();
        assert_eq!(room_of("ut2004", &application, home.path()), little + 5000);
    }

    #[test]
    fn the_copy_of_a_game_somebody_deleted_goes() {
        let home = tempfile::tempdir().unwrap();
        let place = sealed(home.path());
        plain_copy("ut2004", &place, home.path()).unwrap();
        assert!(orphans(home.path()).is_empty());
        // The disk with it is not there: nobody knows.
        let away = home.path().join("elsewhere");
        fs::rename(home.path().join("Applications"), &away).unwrap();
        let data = home.path().join("deck16");
        fs::create_dir(&data).unwrap();
        fs::rename(home.path().join(FOLDER), data.join(FOLDER)).unwrap();
        assert!(orphans(&data).is_empty());
        // Deleted by hand.
        fs::create_dir(home.path().join("Applications")).unwrap();
        assert_eq!(orphans(&data), [data.join(FOLDER).join("ut2004")]);
    }

    #[test]
    fn other_programs_are_left_alone() {
        assert!(environment(Path::new("/Applications/Game")).is_empty());
        let place = Place {
            install_dir: "/a".into(),
            data_dir: "/a".into(),
            executable: "/a/Game".into(),
            settings: None,
        };
        let folder = Path::new("/nowhere");
        assert!(program(
            "ut3",
            &place,
            folder,
            Some((&Profile::default(), &[])),
            None,
            true,
            Some("final")
        )
        .unwrap()
        .is_none());
    }

    #[test]
    fn a_game_is_asked_later_only_where_its_engine_is_reached() {
        let home = tempfile::tempdir().unwrap();
        let program = home.path().join("Game");
        let reached = |program: &Path| reached("ut2004", program);
        // No such files: not reached.
        assert!(!reached(&program));
        fs::write(
            home.path().join("Engine.dylib"),
            b"x\0__ZN7UEngine7GEngineE\0__ZN11UGameEngine4ExecEPKwR13FOutputDevice\0y",
        )
        .unwrap();
        fs::write(home.path().join("Core.dylib"), b"x\0_GLogs\0y").unwrap();
        // A longer name is another name.
        assert!(!reached(&program));
        fs::write(home.path().join("Core.dylib"), b"xx\0_GLog\0yy").unwrap();
        assert!(reached(&program));
        // After a patch that calls it otherwise, no more.
        fs::write(
            home.path().join("Engine.dylib"),
            b"x\0__ZN7UEngine7GEngineE\0__ZN11UGameEngine4ExecEPKc\0y",
        )
        .unwrap();
        assert!(!reached(&program));
        // Such a version is not asked, and no other game ever.
        let place = Place {
            install_dir: home.path().to_owned(),
            data_dir: home.path().to_owned(),
            executable: program,
            settings: None,
        };
        assert!(!asks_later("ut99", &place));
        assert!(!asks_later("ut2004", &place));
        assert!(!super::reached("ut99", &place.executable));
    }

    #[test]
    fn unreal_is_asked_where_its_one_program_lists_the_names() {
        let home = tempfile::tempdir().unwrap();
        let program = home.path().join("Unreal");
        let reached = |program: &Path| reached("unreal", program);
        // No program: not reached.
        assert!(!reached(&program));
        // The files beside it are of no account, it is one program: with
        // all but its word that it runs, it is not reached, whatever they
        // list.
        fs::write(
            home.path().join("Engine.dylib"),
            b"x\0__ZN7UEngine7GEngineE\0__ZN11UGameEngine4ExecEPKwR13FOutputDevice\0y",
        )
        .unwrap();
        fs::write(
            home.path().join("Core.dylib"),
            b"xx\0_GLog\0_GIsRunning\0yy",
        )
        .unwrap();
        let most: &[u8] = b"x\0_GLog\0__ZN7UEngine7GEngineE\0more\0\0\
            __ZN11UGameEngine4ExecEPKwR13FOutputDevice\0_GIsRunningNow\0y";
        fs::write(&program, most).unwrap();
        assert!(!reached(&program));
        // All four, in any order, one right after the other.
        let all: &[u8] = b"_GIsRunning\0_GLog\0__ZN7UEngine7GEngineE\0\
            __ZN11UGameEngine4ExecEPKwR13FOutputDevice\0_GIsRunning\0";
        fs::write(&program, [all, &b"longer than before"[..]].concat()).unwrap();
        assert!(reached(&program));
        // It waits for the game's word, and the other game does not.
        assert!(waits("unreal") && !waits("ut2004"));
        // The other game's names are looked for where that one has them.
        assert!(!super::reached("ut2004", &home.path().join("Missing/Game")));
    }

    #[test]
    fn names_are_found_whole_between_the_bytes_that_part_them() {
        let names: [&[u8]; 2] = [b"\0_one\0", b"\0_two\0"];
        assert!(lists_all(b"\0_two\0_one\0", &names));
        assert!(lists_all(b"x\0\0_one\0y\0_two\0", &names));
        // A part of a longer name is another name, and one at the very
        // start has nothing in front of it.
        assert!(!lists_all(b"\0_one\0_twofold\0", &names));
        assert!(!lists_all(b"_one\0_two\0", &names));
        assert!(!lists_all(b"", &names));
        assert!(lists_all(b"anything", &[]));
    }

    #[test]
    fn the_two_oldest_games_get_their_pointer_kept() {
        assert!(lets_go("unreal"));
        assert!(lets_go("ut99"));
        // Holds the mouse in its menus by itself.
        assert!(!lets_go("ut2004"));
        // With Wine: see packaging/mac/hold.m.
        assert!(!lets_go("ut2003"));
    }

    #[test]
    fn only_the_game_that_writes_into_itself_always_gets_the_copy() {
        assert!(keeps_a_file("ut2004"));
        for game in ["ut99", "unreal", "ut2003", "ut3", "ut4"] {
            assert!(!keeps_a_file(game), "{game}");
        }
    }
}
