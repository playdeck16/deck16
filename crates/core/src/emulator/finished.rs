// SPDX-License-Identifier: GPL-3.0-only

//! A port whose release brings the program ready to run: nothing is built,
//! and the game is read from the user's disc image while it runs.
//!
//! It lies in a folder of its own beside a build of an older release, which
//! stays as it is: until the new one is there the older one is played, and
//! again when the new one's folder is taken away.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use super::port::{at, in_folder, unpack, Port, READY};
use crate::install::common::write_error;
use crate::install::{Cancel, InstallError, Progress, Step, DOWNLOADS_DIR_NAME};
use crate::play::{launch, PlayError};
use crate::screen::Screen;

/// What its own check says of a disc that is another game, or another release.
const OTHER_GAME: i32 = 3;
/// It only reads the program on the disc. Seconds are plenty.
const LONGEST_CHECK: Duration = Duration::from_secs(60);

/// Fetches the program, has it look at the disc and lays the music beside it,
/// for Deck16's own player.
pub(super) fn set_up(
    port: &Port,
    disc: &Path,
    data_dir: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    let root = port.root(data_dir);
    let program = port.program(data_dir);
    let name = program.file_name().ok_or(InstallError::NoPlace)?;
    // On a Mac its Windows first, for which the most is to be fetched.
    if cfg!(target_os = "macos") {
        crate::wine::set_up(port.title, cancel, &mut |now| {
            tell(Progress {
                overall: now.overall * 2 / 5,
                ..now
            });
        })?;
    }
    if !port.is_tried() {
        unpack(
            port.file,
            &[(port.top, &root)],
            &name.to_string_lossy(),
            &[],
            &data_dir.join(DOWNLOADS_DIR_NAME),
            cancel,
            &mut |now| {
                tell(Progress {
                    overall: match cfg!(target_os = "macos") {
                        true => 400 + now.overall / 10,
                        false => now.overall / 2,
                    },
                    ..now
                });
            },
        )?;
    }
    // The compiler for shaders that comes with Wine takes none of its own.
    if let Some(beside) = program.parent().filter(|_| cfg!(target_os = "macos")) {
        tell(at(Step::LoadPort, 500, 0, 0));
        crate::wine::add_shader_compiler(beside, cancel)?;
    }
    tell(at(Step::Unpack, 550, 0, 0));
    let mut check = command(port.title, &program, disc)
        .ok_or_else(|| InstallError::NotSetUp(program.clone()))?;
    check.arg("--check-game");
    let mut check = check.spawn().map_err(write_error(&program))?;
    let until = Instant::now() + LONGEST_CHECK;
    let answer = loop {
        if let Some(answer) = check.try_wait().map_err(write_error(&program))? {
            break answer;
        }
        let stopped = cancel.check();
        if stopped.is_err() || Instant::now() > until {
            let _ = check.kill();
            let _ = check.wait();
            stopped?;
            return Err(InstallError::NotSetUp(program));
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if !answer.success() {
        return Err(if answer.code() == Some(OTHER_GAME) {
            InstallError::WrongDisc(disc.to_owned())
        } else {
            InstallError::NotSetUp(program)
        });
    }
    let assets = port.assets(data_dir);
    let music = |path: &str| path.to_ascii_lowercase().starts_with("sounds/m_");
    // The game plays without it.
    let _ = super::recognise::copy_from_xbox(disc, &music, &assets, &mut || cancel.check().is_ok());
    cancel.check()?;
    let ready = root.join(READY);
    fs::write(&ready, port.version).map_err(write_error(&ready))?;
    tell(at(Step::Finish, 1000, 0, 0));
    Ok(())
}

fn command(title: &str, program: &Path, disc: &Path) -> Option<Command> {
    let mut command = super::port::host(title, program)?;
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
    }
    command
        .arg("--game")
        .arg(super::port::windows_path(disc))
        .stdin(Stdio::null());
    Some(command)
}

pub(super) fn play(
    port: &Port,
    data_dir: &Path,
    disc: &Path,
    screen: Screen,
) -> Result<Child, PlayError> {
    if let Some(file) = settings(port.title) {
        let mut text = fs::read_to_string(&file).unwrap_or_default();
        let before = text.clone();
        if let Some(first) = super::picture::first(&text, crate::card::is_modest()) {
            text = first;
        }
        if let Some(shown) = shown_in(&text, screen == Screen::Window) {
            text = shown;
        }
        let counted = crate::fine::shows_fps(data_dir, port.title).to_string();
        if super::picture::top_value(&text, COUNTER) != Some(counted.as_str()) {
            text = super::picture::with_top_value(&text, COUNTER, &counted);
        }
        if text != before {
            // Where that cannot be written, it opens as it did last time.
            let folder = file.parent().unwrap_or(&file);
            let _ = fs::create_dir_all(folder).and_then(|()| fs::write(&file, text));
        }
    }
    let program = port.program(data_dir);
    let missing = || PlayError::NotInstalled(port.title.to_owned());
    launch(command(port.title, &program, disc).ok_or_else(missing)?)
}

/// Its pictures a second in a corner.
const COUNTER: &str = "fps_counter";

/// Where it keeps what was chosen in its own menu.
pub(super) fn settings(title: &str) -> Option<PathBuf> {
    let local = match cfg!(target_os = "macos") {
        true => crate::wine::port_settings(title)?,
        false => PathBuf::from(std::env::var_os("LOCALAPPDATA")?),
    };
    (title == "uc2").then(|| in_folder(&local, "uc2-recomp/settings.toml"))
}

/// Its settings with the window or the whole screen, as the user wants it in
/// Deck16. `None`: they say so already. Which of its two ways to fill the
/// screen it takes is up to its own menu.
fn shown_in(before: &str, window: bool) -> Option<String> {
    const KEY: &str = "display_mode";
    let is_key = |line: &&str| {
        line.split_once('=')
            .is_some_and(|(key, _)| key.trim() == KEY)
    };
    let now = before.lines().find(is_key);
    if now.is_some_and(|line| line.contains("windowed")) == window {
        return None;
    }
    let wanted = if window { "'windowed'" } else { "'borderless'" };
    Some(super::picture::with_top_value(before, KEY, wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_way_it_is_shown_is_changed() {
        let first = shown_in("", true).unwrap();
        assert_eq!(first, "display_mode = 'windowed'\n");
        assert_eq!(shown_in("", false), None);
        assert_eq!(shown_in(&first, true), None);
        let own = "fps_cap = 60\ndisplay_mode = \"windowed\"\n[keys]\njump = \"space\"\n";
        assert_eq!(
            shown_in(own, false).unwrap(),
            "display_mode = 'borderless'\nfps_cap = 60\n[keys]\njump = \"space\"\n"
        );
        // The full screen of its own menu stays.
        assert_eq!(shown_in("display_mode = \"fullscreen\"\n", false), None);
    }

    #[test]
    fn an_older_build_is_played_until_the_new_one_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let new = Port::newest_of_uc2();
        let old = Port::built_here("uc2");
        assert!(!new.is_playable(data) && !new.is_older(data));

        let put = |file: &Path, text: &str| {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        put(&old.program(data), "old");
        put(&old.folder(data).join(READY), "0.4.0 with 5 changes");
        assert!(new.is_playable(data) && new.is_older(data) && !new.is_ready(data));
        assert_eq!(new.built(data).as_deref(), Some("0.4.0 with 5 changes"));

        put(&new.program(data), "new");
        assert!(!new.is_ready(data), "not looked at yet");
        put(&new.root(data).join(READY), new.version);
        assert!(new.is_ready(data) && new.is_playable(data) && !new.is_older(data));
        assert_eq!(new.built(data).as_deref(), Some("0.6.0"));

        // One click leads back, and another one forward again.
        let former = new.former(data).unwrap();
        assert_eq!((former.version.as_str(), former.used), ("0.4.0", false));
        assert_eq!(former.newer, "0.6.0");
        assert!(!new.plays_older(data) && !new.starts_itself_again(data));
        new.choose_former(data, true).unwrap();
        assert!(new.former(data).unwrap().used && new.plays_older(data));
        assert!(new.is_playable(data) && new.is_ready(data) && !new.is_older(data));
        assert!(new.starts_itself_again(data));
        assert_eq!(new.built(data).as_deref(), Some("0.4.0 with 5 changes"));
        // Cleaning up takes neither of them.
        crate::tidy::clear(data);
        assert!(new.is_ready(data) && new.former(data).is_some());
        new.choose_former(data, false).unwrap();
        assert_eq!(new.built(data).as_deref(), Some("0.6.0"));
        assert!(!new.plays_older(data));

        // Taken away, the older one is there as before.
        fs::remove_dir_all(new.root(data)).unwrap();
        assert!(new.is_playable(data) && new.is_older(data));
        assert!(new.former(data).is_none() && new.choose_former(data, true).is_err());
        assert_eq!(fs::read_to_string(old.program(data)).unwrap(), "old");
    }

    /// `DECK16_XBOX_DISC` is an image of the game.
    #[test]
    #[ignore = "needs the user's own disc"]
    fn the_music_comes_off_a_real_disc() {
        let disc = PathBuf::from(std::env::var_os("DECK16_XBOX_DISC").unwrap());
        let dir = tempfile::tempdir().unwrap();
        let music = |path: &str| path.to_ascii_lowercase().starts_with("sounds/m_");
        super::super::recognise::copy_from_xbox(&disc, &music, dir.path(), &mut || true).unwrap();
        let place = crate::play::Place {
            executable: dir.path().join("game.exe"),
            install_dir: dir.path().to_owned(),
            data_dir: dir.path().to_owned(),
            settings: None,
        };
        let tracks = crate::music::soundtrack("uc2", Some(&place))
            .unwrap()
            .tracks;
        // Four of its pieces the disc has under other names, or not at all.
        let missing = tracks.iter().filter(|track| track.number.is_none());
        assert_eq!(missing.count(), 4);
    }
}
