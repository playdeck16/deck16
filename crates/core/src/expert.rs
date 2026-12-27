// SPDX-License-Identifier: GPL-3.0-only

//! The settings files of a game, for those who change them by hand.
//!
//! Only files Deck16 lists for a game can be read or written here. Before a
//! file is saved, what was in it is kept; a few of those are kept for each
//! file. A key the user changed by hand is noted beside the file, and from
//! then on Deck16 leaves it as the user wants it when it writes the file.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::catalog::Catalog;
use crate::play;
use crate::screen::{self, value_of, with_value};

/// How many earlier versions of a file are kept.
const KEPT: usize = 10;
const DIR: &str = "expert";

/// A file that can be changed by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpertFile {
    pub name: String,
    pub path: PathBuf,
    /// What kind of text it holds: ini, toml, yml or cfg.
    pub kind: String,
    /// How many earlier versions there are to go back to.
    pub saved: usize,
}

/// The settings files of a game, those there are.
pub fn files(catalog: &Catalog, data_dir: &Path, game: &str) -> Vec<ExpertFile> {
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(installed) = play::find(catalog, game) {
        if let Some(settings) = &installed.place.settings {
            // Each way of playing has a pair of its own.
            paths.extend(pair(settings));
            paths.extend(pair(&crate::style::marked(settings)));
        }
        // The newer games have several, in the user's documents.
        let names: &[&str] = match game {
            "ut3" => &["UTEngine.ini", "UTGame.ini", "UTInput.ini"],
            _ => &["GameUserSettings.ini", "Engine.ini", "Input.ini"],
        };
        for folder in crate::online::settings_folders(game, &installed.place) {
            let files = names.iter().map(|name| folder.join(name));
            paths.extend(files.filter(|file| file.is_file()));
        }
    }
    paths.extend(crate::emulator::settings_files(game, data_dir));
    paths
        .into_iter()
        .map(|path| ExpertFile {
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            kind: path
                .extension()
                .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default(),
            saved: backups(data_dir, game, &path).len(),
            path,
        })
        .collect()
}

/// A settings file and the one with the player's own keys and name beside
/// it, as far as they are there.
fn pair(settings: &Path) -> Vec<PathBuf> {
    let Some(folder) = settings.parent() else {
        return Vec::new();
    };
    let marked = settings
        .file_stem()
        .is_some_and(|stem| stem.to_string_lossy().ends_with(crate::style::MARK));
    let user = Path::new("User.ini");
    let user = match marked {
        true => crate::style::marked(user),
        false => user.to_owned(),
    };
    let user = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(&user))
        });
    let own = settings.is_file().then(|| settings.to_owned());
    own.into_iter().chain(user).collect()
}

fn refused() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "this file is not one of the settings of the game",
    )
}

fn listed(catalog: &Catalog, data_dir: &Path, game: &str, path: &Path) -> io::Result<()> {
    files(catalog, data_dir, game)
        .iter()
        .any(|file| file.path == path)
        .then_some(())
        .ok_or_else(refused)
}

/// The text of a listed file.
pub fn read(catalog: &Catalog, data_dir: &Path, game: &str, path: &Path) -> io::Result<String> {
    listed(catalog, data_dir, game, path)?;
    screen::read(path).map(|(text, _)| text)
}

/// What a listed file says in a game fresh from its box, if the game brings
/// that along.
pub fn usual(
    catalog: &Catalog,
    data_dir: &Path,
    game: &str,
    path: &Path,
) -> io::Result<Option<String>> {
    listed(catalog, data_dir, game, path)?;
    let Some(place) = play::find(catalog, game).map(|installed| installed.place) else {
        return Ok(None);
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if game == "ut3" {
        // `UTEngine.ini` is made from `DefaultEngine.ini` in the game.
        let game_dir = place.executable.parent().and_then(Path::parent);
        let file = game_dir.zip(name.strip_prefix("UT")).map(|(dir, name)| {
            let file = format!("UTGame/Config/Default{name}");
            dir.join(file)
        });
        return Ok(file.and_then(|file| with_bases(&file, 4)));
    }
    let Some(settings) = &place.settings else {
        return Ok(None);
    };
    let Some(defaults) = screen::defaults(&place, settings) else {
        return Ok(None);
    };
    let plain = name.replace(crate::style::MARK, "");
    let file = match plain.eq_ignore_ascii_case("User.ini") {
        true => defaults.with_file_name("DefUser.ini"),
        false if path == settings || path == crate::style::marked(settings) => defaults,
        false => return Ok(None),
    };
    Ok(screen::read(&file).ok().map(|(text, _)| text))
}

/// A settings file of the third engine with all it is based on: what stands
/// later in the text counts.
fn with_bases(file: &Path, depth: u8) -> Option<String> {
    let (text, _) = screen::read(file).ok()?;
    let base = value_of(&text, "Configuration", "BasedOn")
        .filter(|_| depth > 0)
        .and_then(|base| {
            // Written from the folder the program is in.
            let root = file.parent()?.parent()?.parent()?;
            let base = base.replace('\\', "/");
            let base = base.trim_start_matches("../").to_owned();
            // It comes with the game, so it stays within the game.
            (!base.contains("..")).then(|| with_bases(&root.join(base), depth - 1))?
        });
    Some(base.map_or(String::new(), |base| base + "\n") + &text)
}

/// Saves a listed file: what was in it is kept first, and the keys the user
/// changed are noted so that Deck16 leaves them alone.
pub fn save(
    catalog: &Catalog,
    data_dir: &Path,
    game: &str,
    path: &Path,
    text: &str,
) -> io::Result<()> {
    listed(catalog, data_dir, game, path)?;
    let (before, encoding) = screen::read(path)?;
    // The line ends stay those of the file, whatever the editor made of them.
    let ends = if before.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let text = &text.replace("\r\n", "\n").replace('\n', ends);
    if before == *text {
        return Ok(());
    }
    keep_backup(data_dir, game, path, &before)?;
    let mut hand = hand_made(path);
    hand.extend(changed_keys(&before, text));
    // The file first: Deck16's own writing would keep what was noted.
    screen::write_as_is(path, text, encoding)?;
    write_hand_made(path, &hand)
}

/// Puts back the version before the last save, and forgets what was noted
/// as changed by hand with it. What was saved before that stays noted.
pub fn restore(catalog: &Catalog, data_dir: &Path, game: &str, path: &Path) -> io::Result<()> {
    listed(catalog, data_dir, game, path)?;
    let Some(last) = backups(data_dir, game, path).pop() else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "there is no earlier version of this file",
        ));
    };
    let (_, encoding) = screen::read(path)?;
    let text = String::from_utf8_lossy(&fs::read(&last)?).into_owned();
    screen::write_as_is(path, &text, encoding)?;
    noted_as_before(path, &last)?;
    fs::remove_file(last)
}

/// Puts back what was noted as changed by hand when `last` was laid aside.
/// Beside one of an earlier Deck16 nothing says so: then nothing is noted.
fn noted_as_before(path: &Path, last: &Path) -> io::Result<()> {
    let beside = last.with_extension("hand");
    if beside.is_file() {
        fs::copy(&beside, hand_file(path))?;
        return fs::remove_file(beside);
    }
    match fs::remove_file(hand_file(path)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Where the earlier versions of a file are kept.
fn backup_dir(data_dir: &Path, game: &str, path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Two files of one name in different folders must not mix.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.to_string_lossy().bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    data_dir
        .join(DIR)
        .join(game)
        .join(format!("{name}-{:08x}", hash as u32))
}

/// The earlier versions, oldest first.
fn backups(data_dir: &Path, game: &str, path: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(backup_dir(data_dir, game, path))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
        .collect();
    found.sort();
    found
}

fn keep_backup(data_dir: &Path, game: &str, path: &Path, text: &str) -> io::Result<()> {
    let folder = backup_dir(data_dir, game, path);
    fs::create_dir_all(&folder)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let kept = folder.join(format!("{now:015}.txt"));
    fs::write(&kept, text)?;
    if hand_file(path).is_file() {
        fs::copy(hand_file(path), kept.with_extension("hand"))?;
    }
    let all = backups(data_dir, game, path);
    for old in all.iter().take(all.len().saturating_sub(KEPT)) {
        let _ = fs::remove_file(old);
        let _ = fs::remove_file(old.with_extension("hand"));
    }
    Ok(())
}

/// Keys by section that have another value in `after`, or are new there.
fn changed_keys(before: &str, after: &str) -> BTreeSet<String> {
    let mut changed = BTreeSet::new();
    let mut section = String::new();
    for line in after.lines() {
        let line = line.trim();
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name.to_owned();
            continue;
        }
        if line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || section.is_empty() {
            continue;
        }
        if value_of(before, &section, key).map(str::trim) != Some(value.trim()) {
            changed.insert(format!("{section}/{key}"));
        }
    }
    changed
}

fn hand_file(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.deck16-hand"))
}

/// The keys of a file the user changed by hand, as `section/key`.
fn hand_made(path: &Path) -> BTreeSet<String> {
    fs::read(hand_file(path))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_hand_made(path: &Path, keys: &BTreeSet<String>) -> io::Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    fs::write(hand_file(path), serde_json::to_vec_pretty(keys)?)
}

/// What Deck16 is about to write into a file, with the keys the user
/// changed by hand as they are in the file now.
pub(crate) fn keep_hand_made(path: &Path, text: &str) -> String {
    let keys = hand_made(path);
    if keys.is_empty() {
        return text.to_owned();
    }
    let Ok((now, _)) = screen::read(path) else {
        return text.to_owned();
    };
    let mut text = text.to_owned();
    for id in keys {
        let Some((section, key)) = id.split_once('/') else {
            continue;
        };
        if let Some(value) = value_of(&now, section, key) {
            text = with_value(&text, section, key, value);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_changed_by_hand_stay_when_deck16_writes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("UT2004.ini");
        let before =
            "[Engine.Engine]\nRenderDevice=D3D\n[WinDrv.WindowsClient]\nStartupFullscreen=True\n";
        fs::write(&file, before).unwrap();
        let after = before.replace("RenderDevice=D3D", "RenderDevice=OpenGL");
        let changed = changed_keys(before, &after);
        assert_eq!(
            changed.into_iter().collect::<Vec<_>>(),
            ["Engine.Engine/RenderDevice"]
        );
        write_hand_made(&file, &["Engine.Engine/RenderDevice".to_owned()].into()).unwrap();
        fs::write(&file, &after).unwrap();
        // Deck16 wants another value for both keys; only its own changes.
        let wanted = "[Engine.Engine]\nRenderDevice=Metal\n[WinDrv.WindowsClient]\nStartupFullscreen=False\n";
        let kept = keep_hand_made(&file, wanted);
        assert!(kept.contains("RenderDevice=OpenGL"), "{kept}");
        assert!(kept.contains("StartupFullscreen=False"), "{kept}");
    }

    #[test]
    fn both_ways_of_playing_have_their_files() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("UT2004.ini");
        for name in ["UT2004-Remastered.ini", "User-Remastered.ini", "user.ini"] {
            fs::write(dir.path().join(name), "").unwrap();
        }
        let names = |all: Vec<PathBuf>| -> Vec<String> {
            all.iter()
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(names(pair(&settings)), ["user.ini"]);
        assert_eq!(
            names(pair(&crate::style::marked(&settings))),
            ["UT2004-Remastered.ini", "User-Remastered.ini"]
        );
    }

    #[test]
    fn what_was_noted_by_hand_comes_back_as_it_was_at_that_save() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.ini");
        let keep = || keep_backup(dir.path(), "ut99", &file, "").unwrap();
        let back = || {
            let last = backups(dir.path(), "ut99", &file).pop().unwrap();
            noted_as_before(&file, &last).unwrap();
            fs::remove_file(last).unwrap();
            hand_made(&file)
        };
        let own = |keys: &[&str]| keys.iter().map(|key| (*key).to_owned()).collect();
        keep();
        write_hand_made(&file, &own(&["A/B"])).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        keep();
        write_hand_made(&file, &own(&["A/B", "A/C"])).unwrap();
        assert_eq!(back(), own(&["A/B"]));
        assert_eq!(back(), own(&[]));
    }

    #[test]
    fn only_a_few_versions_are_kept_and_the_last_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.ini");
        for number in 0..(KEPT + 3) {
            keep_backup(dir.path(), "ut99", &file, &format!("{number}")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let all = backups(dir.path(), "ut99", &file);
        assert_eq!(all.len(), KEPT);
        assert_eq!(
            fs::read_to_string(all.last().unwrap()).unwrap(),
            format!("{}", KEPT + 2)
        );
    }
}
