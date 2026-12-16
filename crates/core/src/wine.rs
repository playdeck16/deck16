// SPDX-License-Identifier: GPL-3.0-only

//! Windows games on a Mac, with Wine.
//!
//! For the games that only ever came out for Windows. Wine is fetched from
//! the place WineHQ itself names for macOS, and what that file must be is
//! fixed here. It is ours alone: a copy of Wine or CrossOver the user has is
//! neither used nor touched. Every game gets a Windows folder of its own, so
//! that one cannot spoil another, and its program does not see the user's
//! home directory as its own.
//!
//! [`crate::play`] finds the games in these folders, and whatever starts a
//! program asks [`command`] how.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::install::common::{can_translate, fetch, write_error, Scratch};
use crate::install::{Cancel, InstallError, Progress, Step, DOWNLOADS_DIR_NAME};
use crate::paths::data_dir_for;
use crate::platform::Os;
use crate::play::{self, Env};

const VERSION: &str = "11.0";
const URL: &str = "https://github.com/Gcenx/macOS_Wine_builds/releases/download/11.0_1/wine-stable-11.0_1-macos-x64.tar.xz";
const SIZE: u64 = 185_303_032;
const SHA256: &str = "b50dc50ec7f41d58b115a6b685d4d1315ba3c797bd3aa0f49213f2703cb82388";
const PROGRAM: &str = "Wine Stable.app/Contents/Resources/wine/bin/wine";

/// In Deck16's data directory.
const DIR_NAME: &str = "windows";
const DRIVE: &str = "drive_c";
/// There while programs get every pixel of the screen.
const SHARP: &str = "deck16-sharp";
/// Written when a Windows folder is complete.
const READY: &str = "deck16-ready";
/// What a Windows folder needs on the disk, and Wine itself.
const SPACE: u64 = 1_600 * 1024 * 1024;

/// Whether a game is played this way here.
pub fn runs(game: &str) -> bool {
    cfg!(target_os = "macos") && play::own_program(game).is_some()
}

fn root(env: Env) -> Option<PathBuf> {
    Some(data_dir_for(Os::Macos, env).ok()?.path.join(DIR_NAME))
}

/// The drive C: of a game.
pub(crate) fn drive(game: &str, env: Env) -> Option<PathBuf> {
    Some(root(env)?.join(game).join(DRIVE))
}

/// The folders on all drives in which a game may have been installed.
pub(crate) fn folders(env: Env) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let prefixes = root(env).and_then(|root| fs::read_dir(root).ok());
    for prefix in prefixes.into_iter().flatten().flatten() {
        let mut open = vec![(prefix.path().join(DRIVE), 0)];
        while let Some((folder, depth)) = open.pop() {
            for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                // Links lead out of the folder. Windows' own has no games.
                let other = name.starts_with('.')
                    || (depth == 0 && ["windows", "users", "programdata"].contains(&name.as_str()));
                if other || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    continue;
                }
                let path = entry.path();
                if depth < 4 && !path.join("System").is_dir() {
                    open.push((path.clone(), depth + 1));
                }
                found.push(path);
            }
        }
    }
    found
}

/// The Windows folder a program is in, if it is one of ours.
fn prefix_of(program: &Path) -> Option<&Path> {
    let prefix = program
        .ancestors()
        .find(|folder| folder.file_name().is_some_and(|name| name == DRIVE))?
        .parent()?;
    (prefix.parent()?.file_name()? == DIR_NAME).then_some(prefix)
}

/// The Windows folder of a game that runs with Wine here.
pub(crate) fn prefix(program: &Path) -> Option<PathBuf> {
    needed(program)
        .then(|| prefix_of(program).map(Path::to_path_buf))
        .flatten()
}

/// Wine itself goes with the last game that needed it.
pub(crate) fn tidy(env: Env) {
    let Some(root) = root(env) else {
        return;
    };
    let games = fs::read_dir(&root).into_iter().flatten().flatten();
    if !games
        .into_iter()
        .any(|game| game.path().join(DRIVE).is_dir())
    {
        let _ = fs::remove_dir_all(root.join(format!("wine-{VERSION}")));
    }
}

/// Whether a program needs Wine: it is in one of our Windows folders.
pub(crate) fn needed(program: &Path) -> bool {
    cfg!(target_os = "macos") && prefix_of(program).is_some()
}

/// How a program in one of our Windows folders is started.
pub(crate) fn command(program: &Path) -> Option<Command> {
    let prefix = prefix_of(program)?;
    set_sharp(prefix, true);
    let mut command = wine(prefix);
    command.arg(program);
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
    }
    Some(command)
}

/// The same for a setup anywhere on the Mac, in the Windows folder of `game`.
pub(crate) fn setup_command(game: &str, setup: &Path, env: Env) -> Option<Command> {
    let drive = drive(game, env)?;
    let prefix = drive.parent()?;
    set_sharp(prefix, false);
    let mut command = wine(prefix);
    command.arg(setup).current_dir(setup.parent()?);
    Some(command)
}

fn wine(prefix: &Path) -> Command {
    let root = prefix.parent().unwrap_or(prefix);
    let mut command = Command::new(root.join(format!("wine-{VERSION}")).join(PROGRAM));
    let home = prefix.join("home");
    command
        .env("WINEPREFIX", prefix)
        .env("HOME", &home)
        .env("CFFIXED_USER_HOME", &home)
        // No entries in menus, and no offers to fetch .NET or a browser.
        .env("WINEDLLOVERRIDES", "winemenubuilder.exe,mscoree,mshtml=")
        .env("WINEDEBUG", "-all")
        .env("MVK_CONFIG_LOG_LEVEL", "0");
    command
}

/// Every pixel of the screen is right for the games. The windows of a setup
/// would be half as large then, and Wine knows no such choice per program.
fn set_sharp(prefix: &Path, sharp: bool) {
    let mark = prefix.join(SHARP);
    if mark.exists() == sharp || !prefix.join(READY).is_file() {
        return;
    }
    let mut change = wine(prefix);
    change.args(["reg", "add", r"HKCU\Software\Wine\Mac Driver"]);
    change.args([
        "/v",
        "RetinaMode",
        "/d",
        if sharp { "y" } else { "n" },
        "/f",
    ]);
    // Without it the picture is only coarser.
    if run(change, &Cancel::default()).unwrap_or(false) {
        let _ = if sharp {
            fs::write(mark, "")
        } else {
            fs::remove_file(mark)
        };
    }
}

/// Fetches Wine and makes the Windows folder of a game, unless both are there.
pub fn set_up(
    game: &str,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    if !runs(game) {
        return Err(InstallError::NotPossible(game.to_owned()));
    }
    let root = root(&play::environment).ok_or(InstallError::NoPlace)?;
    let target = root.join(format!("wine-{VERSION}"));
    let prefix = root.join(game);
    if prefix.join(READY).is_file() && target.join(PROGRAM).is_file() {
        return Ok(());
    }
    if !can_translate() {
        return Err(InstallError::NoRosetta("Wine".to_owned()));
    }
    fs::create_dir_all(&root).map_err(write_error(&root))?;
    if let Some(free) = crate::install::free_space(&root).filter(|free| *free < SPACE) {
        return Err(InstallError::NoSpace {
            needed: SPACE,
            free,
        });
    }
    if !target.join(PROGRAM).is_file() {
        let downloads = root.with_file_name(DOWNLOADS_DIR_NAME);
        let file = fetch(
            (SIZE, SHA256, URL),
            &downloads,
            Step::LoadWine,
            cancel,
            &mut |now| {
                tell(Progress {
                    overall: now.overall * 6 / 10,
                    ..now
                });
            },
        )?;
        tell(at(Step::Unpack, 620));
        let scratch = Scratch::beside(&target, "wine")?;
        // With the system's own tool: there are links among the libraries,
        // which Deck16 never makes from an archive. This one is known.
        let mut unpack = Command::new("/usr/bin/tar");
        unpack.arg("-xJf").arg(&file).arg("-C").arg(&scratch.0);
        if !run(unpack, cancel)? || !scratch.0.join(PROGRAM).is_file() {
            return Err(InstallError::WrongFile("github.com".to_owned()));
        }
        if target.symlink_metadata().is_ok() {
            fs::remove_dir_all(&target).map_err(write_error(&target))?;
        }
        fs::rename(&scratch.0, &target).map_err(write_error(&target))?;
        let _ = fs::remove_file(file);
    }
    tell(at(Step::SetUpWine, 720));
    let home = prefix.join("home");
    fs::create_dir_all(&home).map_err(write_error(&home))?;
    let failed = || InstallError::Write {
        path: prefix.clone(),
        source: std::io::Error::other("Wine could not make its Windows folder"),
    };
    let mut boot = wine(&prefix);
    boot.args(["wineboot", "-u"]);
    if !run(boot, cancel)? {
        return Err(failed());
    }
    let ready = prefix.join(READY);
    fs::write(&ready, VERSION).map_err(write_error(&ready))?;
    tell(at(Step::SetUpWine, 1000));
    Ok(())
}

fn at(step: Step, overall: u32) -> Progress {
    Progress {
        step,
        done: 0,
        total: 0,
        overall,
    }
}

/// Runs a command to its end, or until the user has had enough.
fn run(mut command: Command, cancel: &Cancel) -> Result<bool, InstallError> {
    let program = PathBuf::from(command.get_program());
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(write_error(&program))?;
    loop {
        if let Some(status) = child.try_wait().map_err(write_error(&program))? {
            return Ok(status.success());
        }
        if let Err(stopped) = cancel.check() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(stopped);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn games_are_found_wherever_their_setup_put_them() {
        let home = tempfile::tempdir().unwrap();
        let env = {
            let home = home.path().to_owned();
            move |name: &str| (name == "HOME").then(|| OsString::from(home.clone()))
        };
        let drive = drive("unreal2", &env).unwrap();
        let game = drive.join("Program Files (x86)/GOG.com/Unreal 2");
        for folder in [
            game.join("System"),
            game.join("Maps/Deep"),
            drive.join("windows/system32"),
            drive.join("Games/.deck16-Unreal2/disc"),
        ] {
            fs::create_dir_all(folder).unwrap();
        }
        let found = folders(&env);
        assert!(found.contains(&game));
        for not in ["windows", "Maps", "disc"] {
            assert!(!found.iter().any(|path| path.ends_with(not)), "{not}");
        }
    }

    #[test]
    fn only_our_windows_folders_are_for_wine() {
        let ours = Path::new("/data/windows/unreal2/drive_c/Games/Unreal2/System/Unreal2.exe");
        assert_eq!(prefix_of(ours), Some(Path::new("/data/windows/unreal2")));
        let command = command(ours).unwrap();
        assert!(Path::new(command.get_program()).starts_with("/data/windows/wine-11.0"));
        let home = command.get_envs().find(|(name, _)| *name == "HOME");
        assert_eq!(
            home.unwrap().1.unwrap(),
            "/data/windows/unreal2/home",
            "a game must not see the user's own files"
        );
        for other in [
            "/Applications/UT2004.app/Contents/MacOS/UT2004",
            "/Users/x/Bottles/Steam/drive_c/UT2003/System/UT2003.exe",
        ] {
            assert_eq!(prefix_of(Path::new(other)), None, "{other}");
        }
    }
}
