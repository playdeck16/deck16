// SPDX-License-Identifier: GPL-3.0-only

//! Epic's last patch for Unreal Tournament 2003, laid over what the discs
//! install.
//!
//! The discs install the game as it was sold in 2002. Its program looks for
//! the disc at every start. Epic's own last patch, 2225 of April 2003, no
//! longer does ("No CD check!" in its list of changes), and it is the version
//! everybody plays online. Epic's servers do not have it any more; the Unreal
//! Archive keeps it. Deck16 takes that file only with the size and SHA-256
//! written down here.
//!
//! The patch is an archive that unpacks itself and then starts a setup. Deck16
//! unpacks it itself and does what its `Manifest.ini` says: put the files over
//! the game's, and set some lines in the settings. Nothing of it is run. The
//! program from the disc stays beside the new one as `UT2003_backup.exe`.
//!
//! Nothing else ever takes the place of a game's program: not a file from a
//! folder `Crack` on a disc, and not a program that lies beside the images.

use std::fs;
use std::path::{Path, PathBuf};

use crate::disc;
use crate::extract::{extract_archive, ExtractLimits};
use crate::install::common::{fetch, write_error};
use crate::install::{Cancel, InstallError, Step, DOWNLOADS_DIR_NAME};
use crate::play::Place;

/// The patch as the Unreal Archive keeps it: size, SHA-256 and address.
pub(crate) const UT2003_FILE: (u64, &str, &str) = (
    12_800_519,
    "1b8734369f6b3d47b7df1c55450798f594809bac17c2d9bf1a53834e3de65877",
    "https://unreal-archive-files-eu.s3.de.io.cloud.ovh.net/managed/Unreal%20Tournament%202003/patches-updates/patches/Unreal%20Tournament%202003%20Windows%20Patch%20(v2225).zip",
);
pub(crate) const UT2003_FILE_NAME: &str = "Unreal Tournament 2003 Windows Patch (v2225).zip";
/// The program of version 2225: size and SHA-256.
const PROGRAM: (u64, &str) = (
    172_032,
    "5e219666aee7adfc650f2ed9348c250a3a6d0d2871de5bbd82921f1752bbb2af",
);
/// The program from the disc, kept.
const BEFORE: &str = "UT2003_backup.exe";
/// What the patch's own setup is made of. Deck16 does its work.
const NOT_FOR_THE_GAME: [&str; 3] = ["Setup.exe", "Manifest.ini", "Manifest.int"];

/// Whether a game gets a patch laid over it.
pub fn needed(game: &str) -> bool {
    game == "ut2003"
}

fn is_patched(place: &Place) -> bool {
    let (size, sha256) = PROGRAM;
    fs::metadata(&place.executable).is_ok_and(|file| file.len() == size)
        && fs::read(&place.executable).is_ok_and(|bytes| hash(&bytes) == sha256)
}

fn hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    crate::extract::hex(&Sha256::digest(bytes))
}

/// Lays the patch over the game. Answers whether anything had to be done.
/// Not to be called while the game is running.
pub fn apply(place: &Place, data_directory: &Path, cancel: &Cancel) -> Result<bool, InstallError> {
    if is_patched(place) || !place.executable.is_file() {
        return Ok(false);
    }
    let downloads = data_directory.join(DOWNLOADS_DIR_NAME);
    let file = fetch(
        UT2003_FILE,
        &downloads,
        Step::LoadPatch,
        cancel,
        &mut |_| (),
    )?;
    let work = place.install_dir.join(".deck16-patch");
    let _ = fs::remove_dir_all(&work);
    let done = unpack(&file, &work).and_then(|patch| {
        cancel.check()?;
        lay(&patch, place)
    });
    let _ = fs::remove_dir_all(&work);
    done?;
    let _ = fs::remove_file(file);
    Ok(true)
}

/// Unpacks the archive and then the one in it. Answers where the patch is.
fn unpack(file: &Path, work: &Path) -> Result<PathBuf, InstallError> {
    let limits = ExtractLimits {
        max_total_bytes: 256 * 1024 * 1024,
        max_entries: 2_000,
    };
    let outer = work.join("outer");
    let report = extract_archive(file, &outer, &limits)?;
    let inner = report
        .files
        .iter()
        .find(|file| file.path.to_ascii_lowercase().ends_with(".exe"))
        .map(|file| outer.join(&file.path))
        .ok_or_else(|| InstallError::WrongFile(crate::web::host(UT2003_FILE.2)))?;
    let unpacked = work.join("inner");
    extract_archive(&inner, &unpacked, &limits)?;
    // One folder holds everything.
    let folders: Vec<PathBuf> = fs::read_dir(&unpacked)
        .map_err(write_error(&unpacked))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    match folders.as_slice() {
        [patch] if patch.join("System").is_dir() => Ok(patch.clone()),
        _ => Err(InstallError::WrongFile(crate::web::host(UT2003_FILE.2))),
    }
}

/// One line of the patch's list that changes a settings file.
#[derive(Debug, PartialEq, Eq)]
struct Line {
    /// Added beside lines with the same key, where plain ones replace.
    added: bool,
    file: String,
    section: String,
    key: String,
    value: String,
}

/// `Ini=System\Default.ini,Engine.Input.F2=ServerInfo`
fn lines(manifest: &str) -> Vec<Line> {
    manifest
        .lines()
        .filter_map(|line| {
            let (kind, rest) = line.trim().split_once('=')?;
            let added = kind.eq_ignore_ascii_case("AddIni");
            if !(added || kind.eq_ignore_ascii_case("Ini")) {
                return None;
            }
            let (file, rest) = rest.split_once(',')?;
            let (name, value) = rest.split_once('=')?;
            let (section, key) = name.rsplit_once('.')?;
            Some(Line {
                added,
                file: file.replace('\\', "/"),
                section: section.to_owned(),
                key: key.to_owned(),
                value: value.to_owned(),
            })
        })
        .collect()
}

/// A file below `folder`, however the folders and the file are written.
/// Where nothing is called like that yet, the name as given.
fn within(folder: &Path, relative: &str) -> PathBuf {
    let mut path = folder.to_owned();
    for part in relative.split('/').filter(|part| !part.is_empty()) {
        let there = fs::read_dir(&path).ok().and_then(|entries| {
            entries
                .flatten()
                .find(|entry| entry.file_name().eq_ignore_ascii_case(part))
        });
        path = there.map_or_else(|| path.join(part), |entry| entry.path());
    }
    path
}

fn files_below(folder: &Path, prefix: &str, all: &mut Vec<String>) {
    let mut entries: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.path().is_dir() {
            files_below(&entry.path(), &format!("{name}/"), all);
        } else {
            all.push(name);
        }
    }
}

/// Settings of those years have one byte for a character, and which
/// character that is depends on the language. They go in and out unchanged.
fn read_text(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    // Two bytes for a character: not ours to change.
    (!bytes.starts_with(&[0xff, 0xfe]))
        .then(|| bytes.iter().map(|byte| char::from(*byte)).collect())
}

fn text_bytes(text: &str) -> Vec<u8> {
    text.chars().map(|character| character as u8).collect()
}

/// The text with one more line `key=value` in a section, behind the others
/// with that key, unless it is there already.
fn with_line(text: &str, section: &str, key: &str, value: &str) -> String {
    let header = format!("[{section}]");
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    let Some(start) = lines
        .iter()
        .position(|line| line.trim().eq_ignore_ascii_case(&header))
    else {
        return crate::style::with_added(text, section, key, value);
    };
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .map_or(lines.len(), |length| start + 1 + length);
    let mut last = None;
    for (at, line) in lines.iter().enumerate().take(end).skip(start + 1) {
        let Some((name, old)) = line.split_once('=') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case(key) {
            if old.trim().eq_ignore_ascii_case(value) {
                return text.to_owned();
            }
            last = Some(at);
        }
    }
    // Behind the last one with the key, or the last line of the section
    // that says anything.
    let said = |at: &usize| !lines[*at].trim().is_empty();
    let at = last
        .or_else(|| (start..end).rev().find(said))
        .unwrap_or(start);
    if !lines[at].ends_with('\n') {
        lines[at].push_str(ending);
    }
    lines.insert(at + 1, format!("{key}={value}{ending}"));
    lines.concat()
}

/// Puts the patch into the game: its files, then the lines in the settings,
/// and the program last, so that a patch that was interrupted is laid again.
fn lay(patch: &Path, place: &Place) -> Result<(), InstallError> {
    let game = &place.install_dir;
    let manifest = disc::entry(&within(patch, "System"), "Manifest.ini")
        .and_then(|file| read_text(&file))
        .unwrap_or_default();
    let program = place.executable.file_name().unwrap_or_default();
    let mut all = Vec::new();
    files_below(patch, "", &mut all);
    let mut last = None;
    for name in &all {
        let file = name.rsplit('/').next().unwrap_or(name);
        if NOT_FOR_THE_GAME
            .iter()
            .any(|not| file.eq_ignore_ascii_case(not))
        {
            continue;
        }
        let (from, to) = (patch.join(name), within(game, name));
        if to == place.executable
            || to
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(program))
                && to.parent() == place.executable.parent()
        {
            last = Some(from);
            continue;
        }
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder).map_err(write_error(folder))?;
        }
        fs::copy(&from, &to).map_err(write_error(&to))?;
    }
    for line in lines(&manifest) {
        let file = within(game, &line.file);
        // Only what is there: the game makes the others from these.
        let Some(text) = read_text(&file) else {
            continue;
        };
        let changed = if line.added {
            with_line(&text, &line.section, &line.key, &line.value)
        } else {
            crate::style::with_added(&text, &line.section, &line.key, &line.value)
        };
        if changed != text {
            fs::write(&file, text_bytes(&changed)).map_err(write_error(&file))?;
        }
    }
    let Some(new) = last else {
        return Err(InstallError::WrongFile(crate::web::host(UT2003_FILE.2)));
    };
    let before = place.executable.with_file_name(BEFORE);
    if !before.exists() {
        fs::copy(&place.executable, &before).map_err(write_error(&before))?;
    }
    fs::copy(&new, &place.executable).map_err(write_error(&place.executable))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn the_list_of_the_patch_is_read_as_epic_wrote_it() {
        let manifest = "[Setup]\r\nProduct=UT2003\r\nPatch=true\r\n\r\n[SetupGroup]\r\n\
            File=(Src=System\\Core.dll,Size=643072)\r\n\
            Ini=system\\User.ini,Engine.Input.Aliases[27]=(Command=\"ShowScores|OnRelease ShowScores\",Alias=ScoreToggle)\r\n\
            Ini=System\\Default.ini,IpDrv.TcpNetDriver.ConnectionTimeout=180.0\r\n\
            AddIni=System\\UT2003.ini,Engine.GameEngine.ServerPackages=UTClassic\r\n\
            WinRegistry=HKEY_LOCAL_MACHINE\\Software\\x=%Version%\r\n";
        let all = lines(manifest);
        assert_eq!(all.len(), 3);
        assert_eq!(
            all[0],
            Line {
                added: false,
                file: "system/User.ini".to_owned(),
                section: "Engine.Input".to_owned(),
                key: "Aliases[27]".to_owned(),
                value: "(Command=\"ShowScores|OnRelease ShowScores\",Alias=ScoreToggle)".to_owned(),
            }
        );
        assert_eq!(
            (all[1].section.as_str(), all[1].key.as_str()),
            ("IpDrv.TcpNetDriver", "ConnectionTimeout")
        );
        assert!(all[2].added && all[2].value == "UTClassic");
    }

    #[test]
    fn a_line_is_added_behind_its_like_and_only_once() {
        let text = "[Engine.GameEngine]\r\nCacheSizeMegs=32\r\nServerPackages=Core\r\nServerPackages=Engine\r\nUseSound=True\r\n\r\n[Other]\r\nA=1\r\n";
        let once = with_line(text, "engine.gameengine", "ServerPackages", "UTClassic");
        assert_eq!(
            once,
            "[Engine.GameEngine]\r\nCacheSizeMegs=32\r\nServerPackages=Core\r\nServerPackages=Engine\r\nServerPackages=UTClassic\r\nUseSound=True\r\n\r\n[Other]\r\nA=1\r\n"
        );
        assert_eq!(
            with_line(&once, "Engine.GameEngine", "ServerPackages", "utclassic"),
            once
        );
        // No line with the key yet: at the end of the section, before the gap.
        let other = with_line(text, "Engine.GameEngine", "New", "1");
        assert!(other.contains("UseSound=True\r\nNew=1\r\n\r\n[Other]"));
        // No such section: it comes at the end.
        assert!(with_line(text, "Third", "B", "2").ends_with("[Third]\r\nB=2\r\n"));
    }

    #[test]
    fn the_patch_goes_over_the_game_and_the_old_program_stays() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("UT2003");
        let place = Place {
            install_dir: game.clone(),
            data_dir: game.clone(),
            executable: game.join("System/UT2003.exe"),
            settings: None,
        };
        put(&place.executable, b"from the disc");
        put(&game.join("System/Core.dll"), b"old");
        put(&game.join("System/IpDrv.u"), b"old");
        put(
            &game.join("System/Default.ini"),
            b"[IpDrv.TcpNetDriver]\r\nConnectionTimeout=15.0\r\nName=B\xe4r\r\n",
        );
        let patch = dir.path().join("UT2003-Patch");
        put(&patch.join("System/UT2003.exe"), b"of the patch");
        put(&patch.join("System/Core.dll"), b"new");
        // Written otherwise than in the game.
        put(&patch.join("System/Ipdrv.u"), b"new");
        put(&patch.join("System/Setup.exe"), b"its setup");
        put(&patch.join("Textures/New.utx"), b"new");
        put(
            &patch.join("System/Manifest.ini"),
            b"[SetupGroup]\r\nIni=system\\Default.ini,IpDrv.TcpNetDriver.ConnectionTimeout=180.0\r\n\
              Ini=system\\UT2003.ini,IpDrv.TcpNetDriver.ConnectionTimeout=180.0\r\n",
        );
        lay(&patch, &place).unwrap();
        let read = |name: &str| fs::read(game.join(name)).unwrap();
        assert_eq!(read("System/UT2003.exe"), b"of the patch");
        assert_eq!(read("System/UT2003_backup.exe"), b"from the disc");
        assert_eq!(read("System/Core.dll"), b"new");
        assert_eq!(read("System/IpDrv.u"), b"new");
        assert_eq!(read("Textures/New.utx"), b"new");
        assert!(!game.join("System/Setup.exe").exists());
        assert!(!game.join("System/Manifest.ini").exists());
        // Settings that are not there are not made, and letters stay.
        assert!(!game.join("System/UT2003.ini").exists());
        assert_eq!(
            read("System/Default.ini"),
            b"[IpDrv.TcpNetDriver]\r\nConnectionTimeout=180.0\r\nName=B\xe4r\r\n"
        );
        let names: Vec<String> = fs::read_dir(game.join("System"))
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names
                .iter()
                .filter(|name| name.eq_ignore_ascii_case("ipdrv.u"))
                .count(),
            1
        );

        // Laid again, the first program stays the kept one.
        lay(&patch, &place).unwrap();
        assert_eq!(read("System/UT2003_backup.exe"), b"from the disc");
    }

    /// With the real file: `DECK16_UT2003_PATCH=<the zip> cargo test -p
    /// deck16-core --lib real_patch -- --ignored`
    #[test]
    #[ignore = "needs the patch itself"]
    fn the_real_patch_unpacks_and_makes_the_program_of_2225() {
        let file = PathBuf::from(std::env::var_os("DECK16_UT2003_PATCH").unwrap());
        let bytes = fs::read(&file).unwrap();
        assert_eq!(
            (bytes.len() as u64, hash(&bytes).as_str()),
            (UT2003_FILE.0, UT2003_FILE.1)
        );
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("UT2003");
        let place = Place {
            install_dir: game.clone(),
            data_dir: game.clone(),
            executable: game.join("System/UT2003.exe"),
            settings: None,
        };
        put(&place.executable, b"from the disc");
        put(
            &game.join("System/Default.ini"),
            b"[Engine.GameEngine]\r\nServerPackages=Core\r\n\r\n[IpDrv.TcpNetDriver]\r\nConnectionTimeout=15.0\r\n",
        );
        let patch = unpack(&file, &dir.path().join("work")).unwrap();
        lay(&patch, &place).unwrap();
        assert!(is_patched(&place));
        let settings = fs::read_to_string(game.join("System/Default.ini")).unwrap();
        assert!(settings.contains("ServerPackages=Core\r\nServerPackages=UTClassic\r\n"));
        assert!(settings.contains("ConnectionTimeout=180.0"));
        assert!(game.join("System/Core.dll").is_file());
        assert!(!game.join("System/Setup.exe").exists());
    }

    #[test]
    fn the_patch_is_known_by_its_program() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place {
            install_dir: dir.path().into(),
            data_dir: dir.path().into(),
            executable: dir.path().join("System/UT2003.exe"),
            settings: None,
        };
        assert!(needed("ut2003") && !needed("ut2004"));
        // Nothing there: nothing to do, and nothing is fetched.
        let cancel = Cancel::default();
        assert!(!apply(&place, dir.path(), &cancel).unwrap());
        put(&place.executable, b"from the disc");
        assert!(!is_patched(&place));
        assert!(UT2003_FILE.2.starts_with("https://"));
        assert_eq!(UT2003_FILE.1.len(), 64);
    }
}
