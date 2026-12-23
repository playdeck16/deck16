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
//! screen while a menu is open, see [`lets_go`]. And it asks Unreal
//! Tournament 2004 for a recording once its picture stands, see
//! [`asks_later`].

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::UNIX_EPOCH;

use crate::controls::Profile;
use crate::play::Place;
use crate::remove::program_of;
use crate::screen::Area;

/// Where the copies are, in Deck16's folder.
const FOLDER: &str = "with-controller";
/// Beside a copy: what it was made from.
const STAMP: &str = "made-from.txt";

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
/// The recording the library is to ask the game started next for.
static LATER: Mutex<Option<String>> = Mutex::new(None);
/// The names the library reaches Unreal Tournament 2004 by, as the files
/// beside its program list them: its running engine and the command that
/// takes what the console takes, and its notes.
const REACHED_BY: [(&str, &[&[u8]]); 2] = [
    (
        "Engine.dylib",
        &[
            b"\0__ZN7UEngine7GEngineE\0",
            b"\0__ZN11UGameEngine4ExecEPKwR13FOutputDevice\0",
        ],
    ),
    ("Core.dylib", &[b"\0_GLog\0"]),
];
/// What was found the last time, and for which files: their sizes and times.
static REACHED: Mutex<Option<(String, bool)>> = Mutex::new(None);

/// The games that give the pointer back in their menus, also where they
/// fill a screen: beside a second screen it walks over there. In a fight
/// they take the mouse for themselves. Unreal Tournament 2004 holds it in
/// its menus as well and draws a pointer of its own.
fn lets_go(game: &str) -> bool {
    matches!(game, "unreal" | "ut99")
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
pub fn asks_later(game: &str, place: &Place) -> bool {
    cfg!(target_os = "macos")
        && game == "ut2004"
        && LIBRARY.get().is_some()
        && reached(&place.executable)
}

/// Whether the files beside a program list the names in [`REACHED_BY`].
/// They are read once and again after a patch.
fn reached(program: &Path) -> bool {
    let Some(folder) = program.parent() else {
        return false;
    };
    let mut stamp = String::new();
    for (file, _) in REACHED_BY {
        let Ok(about) = fs::metadata(folder.join(file)) else {
            return false;
        };
        let time = about.modified().ok().and_then(|time| {
            let since = time.duration_since(UNIX_EPOCH).ok()?;
            Some(since.as_nanos())
        });
        stamp.push_str(&format!(
            "{} {} {time:?}\n",
            folder.join(file).display(),
            about.len()
        ));
    }
    let mut last = REACHED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, found)) = last.as_ref().filter(|(of, _)| *of == stamp) {
        return *found;
    }
    let found = REACHED_BY.iter().all(|(file, names)| {
        fs::read(folder.join(file)).is_ok_and(|all| {
            names
                .iter()
                .all(|name| all.windows(name.len()).any(|part| part == *name))
        })
    });
    *last = Some((stamp, found));
    found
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
/// `later` is the recording to ask the game for once its picture stands,
/// see [`asks_later`]. Not to be called while the game is running.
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
    let wanted = pad.is_some() || area.is_some() || keeps || later.is_some();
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
    *LATER.lock().unwrap_or_else(PoisonError::into_inner) = later.map(str::to_owned);
    *CHANGED.lock().unwrap_or_else(PoisonError::into_inner) =
        pad.and_then(|(_, pad)| crate::classic::within_reach(pad));
    if let Some((profile, pad)) = pad {
        crate::classic::lay_defaults(&copy, place, game, profile, &seen(pad))?;
    }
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
    copy(place, &data_dir.join(FOLDER).join(game))
}

/// Where the copy of a game or an emulator lies, if there is one.
pub(crate) fn copy_of(name: &str, data_dir: &Path) -> PathBuf {
    data_dir.join(FOLDER).join(name)
}

/// The game is being removed, and its copy goes with it.
pub(crate) fn forget(game: &str, data_dir: &Path) {
    let _ = fs::remove_dir_all(data_dir.join(FOLDER).join(game));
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
    let later = LATER.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(recording) = later.as_ref() {
        environment.push(("DECK16_DEMO", recording.into()));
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
    .and_then(|()| {
        run(Command::new("/usr/bin/codesign")
            .args([
                "--force",
                "--sign",
                "-",
                "--preserve-metadata=identifier,entitlements",
            ])
            .arg(&program))
    })
    // Last, so that half a copy is never taken for a whole one.
    .and_then(|()| fs::write(&mark, wanted));
    if let Err(error) = made {
        let _ = fs::remove_dir_all(folder);
        return Err(error);
    }
    Ok(program)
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
}
