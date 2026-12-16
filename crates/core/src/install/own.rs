// SPDX-License-Identifier: GPL-3.0-only

//! Installing a game nobody may offer, from what the user has of it.
//!
//! That can be the images of the discs, the setup on one, or an archive with
//! either of them or with the whole game. An archive is unpacked into a
//! folder of ours; the user's own file is only read. A game that is complete
//! just gets its place. Otherwise the setup of the disc is started and does
//! the rest, see [`crate::disc`].

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use super::common::write_error;
use super::{free_space, Cancel, InstallError, Progress, Step};
use crate::disc::{self, DiscError};
use crate::extract::{extract_archive_watched, ExtractLimits};
use crate::play;

/// What became of what the user brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brought {
    /// The game is in its place and can be started.
    Game,
    /// The setup of the disc is open and needs the user.
    Setup,
}

const ARCHIVES: &[&str] = &["rar", "zip", "7z"];
const IMAGES: &[&str] = &["iso", "img", "bin", "mdf"];
/// Folders in folders, as deep as an archive may hide the game.
const DEPTH: usize = 6;

/// The game a file is about, as far as its name tells.
pub fn recognize(files: &[PathBuf]) -> Option<&'static str> {
    files.iter().find_map(|file| {
        let name = file.file_stem()?.to_string_lossy().to_ascii_lowercase();
        let name: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
        if name.contains("2003") || name.contains("ut2k3") {
            Some("ut2003")
        } else if ["unreal2", "unrealii", "awakening"]
            .iter()
            .any(|word| name.contains(word))
            && !name.contains("200")
        {
            Some("unreal2")
        } else {
            None
        }
    })
}

/// Installs a game from the files the user chose.
pub fn bring(
    game: &str,
    files: &[PathBuf],
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<Brought, InstallError> {
    let not_possible = || InstallError::from(DiscError::NotPossible(game.to_owned()));
    if !cfg!(windows) || files.is_empty() {
        return Err(not_possible());
    }
    let program = play::own_program(game).ok_or_else(not_possible)?;
    let target = play::own_place(game, &play::environment).ok_or(InstallError::NoPlace)?;
    let (brought, files) = unpack(program, files, &target, cancel, tell)?;
    if brought == Brought::Setup {
        disc::start_setup(game, &files)?;
    }
    Ok(brought)
}

/// Where the archives go. Stays while the setup reads from it, and is
/// cleared the next time or when the game is there.
fn workshop(target: &Path) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    target.with_file_name(format!(".deck16-{name}"))
}

/// Removes what was unpacked for a setup that has done its work.
pub fn tidy(game: &str) {
    if !cfg!(windows) {
        return;
    }
    if let Some(target) = play::own_place(game, &play::environment) {
        // Fails while an image is still inserted. Then next time.
        let _ = fs::remove_dir_all(workshop(&target));
    }
}

/// Unpacks archives, and puts the game into `target` if one of them has it
/// complete. Otherwise the answer has the files for the setup.
fn unpack(
    program: &str,
    files: &[PathBuf],
    target: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(Brought, Vec<PathBuf>), InstallError> {
    let (archives, others): (Vec<PathBuf>, Vec<PathBuf>) = files
        .iter()
        .cloned()
        .partition(|file| has_ending(file, ARCHIVES));
    let workshop = workshop(target);
    if archives.is_empty() {
        if files.iter().any(|file| is_raw(file)) {
            clear(&workshop)?;
        }
        return Ok((
            Brought::Setup,
            plain_images(&first_disc_first(others), &workshop, cancel, tell)?,
        ));
    }
    clear(&workshop)?;
    let done = unpack_into(program, &archives, others, target, &workshop, cancel, tell);
    if !matches!(done, Ok((Brought::Setup, _))) {
        let _ = fs::remove_dir_all(&workshop);
    }
    done
}

fn unpack_into(
    program: &str,
    archives: &[PathBuf],
    others: Vec<PathBuf>,
    target: &Path,
    workshop: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(Brought, Vec<PathBuf>), InstallError> {
    let mut todo = archives.to_vec();
    let mut loose = None;
    // An archive may hold another one, for example one for each disc.
    for round in 0..2 {
        extract_round(round, &todo, workshop, cancel, tell)?;
        let mut found = Found::default();
        look(workshop, program, DEPTH, &mut found);
        if let Some(game) = found.game {
            // Goes only if it is empty.
            let _ = fs::remove_dir(target);
            if target.symlink_metadata().is_ok() {
                return Err(InstallError::InTheWay(target.to_owned()));
            }
            fs::rename(&game, target).map_err(write_error(target))?;
            return Ok((Brought::Game, Vec::new()));
        }
        if !found.images.is_empty() {
            // One disc may be in an archive and another one beside it.
            found.images.sort();
            found.images.extend(others);
            let images = first_disc_first(found.images);
            let mut images = plain_images(&images, workshop, cancel, tell)?;
            images.extend(found.setup);
            return Ok((Brought::Setup, images));
        }
        if found.setup.is_some() {
            loose = found.setup;
            break;
        }
        if found.archives.is_empty() {
            break;
        }
        found.archives.sort();
        todo = found.archives;
    }
    if !others.is_empty() || loose.is_some() {
        if !others.is_empty() {
            // The files of a disc, but no disc: the setup has to be shown
            // where they are when it asks for them.
            show_folder(workshop);
        }
        let mut discs = plain_images(&first_disc_first(others), workshop, cancel, tell)?;
        discs.extend(loose);
        return Ok((Brought::Setup, discs));
    }
    Err(DiscError::WithoutSetup(archives[0].clone()).into())
}

/// Unpacks all archives of one round, each into a folder of its own.
fn extract_round(
    round: u32,
    archives: &[PathBuf],
    workshop: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    let size = |path: &PathBuf| fs::metadata(path).map_or(0, |file| file.len());
    let total: u64 = archives.iter().map(size).sum();
    if let Some(free) = free_space(workshop) {
        let needed = total + total / 2;
        if free < needed {
            return Err(InstallError::NoSpace { needed, free });
        }
    }
    let mut before = 0;
    for (i, archive) in archives.iter().enumerate() {
        let folder = workshop.join(format!("{round}-{i}"));
        let mut watch = |read: u64| {
            let done = (before + read).min(total);
            let part = done as f64 / total.max(1) as f64;
            tell(Progress {
                step: Step::Unpack,
                done,
                total,
                overall: (f64::from(round) * 450.0 + part * 500.0) as u32,
            });
            cancel.check().is_ok()
        };
        let unpacked =
            extract_archive_watched(archive, &folder, &ExtractLimits::default(), &mut watch);
        cancel.check()?;
        unpacked?;
        before += size(archive);
    }
    Ok(())
}

/// Puts better textures from an archive into `folder`. The game's own stay
/// where they are; what was in `folder` under the same name is replaced.
pub fn bring_textures(
    folder: &Path,
    files: &[PathBuf],
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    let none = || InstallError::NoTextures(files.first().cloned().unwrap_or_default());
    let mut todo: Vec<PathBuf> = files
        .iter()
        .filter(|file| has_ending(file, ARCHIVES))
        .cloned()
        .collect();
    if todo.is_empty() {
        return Err(none());
    }
    let workshop = workshop(folder);
    clear(&workshop)?;
    let mut work = || {
        for round in 0..2 {
            extract_round(round, &todo, &workshop, cancel, tell)?;
            let mut textures = Vec::new();
            all_with(&workshop, &["utx"], DEPTH, &mut textures);
            if !textures.is_empty() {
                fs::create_dir_all(folder).map_err(write_error(folder))?;
                for texture in textures {
                    let target = folder.join(texture.file_name().unwrap_or_default());
                    fs::rename(&texture, &target).map_err(write_error(&target))?;
                }
                return Ok(());
            }
            let mut inner = Vec::new();
            all_with(&workshop, ARCHIVES, DEPTH, &mut inner);
            if inner.is_empty() {
                break;
            }
            todo = inner;
        }
        Err(none())
    };
    let done = work();
    let _ = fs::remove_dir_all(&workshop);
    done
}

fn all_with(folder: &Path, endings: &[&str], depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() && depth > 0 {
            all_with(&path, endings, depth - 1, found);
        } else if path.is_file() && has_ending(&path, endings) {
            found.push(path);
        }
    }
}

/// The disc with the setup in front. The others may have a program of the
/// same name, for example one that only starts the game.
fn first_disc_first(mut discs: Vec<PathBuf>) -> Vec<PathBuf> {
    discs.sort_by_key(|disc| {
        let name = disc.file_stem().unwrap_or_default().to_string_lossy();
        let name: String = name
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        if has(&["inst", "cd1", "disc1", "disk1", "setup"]) {
            0
        } else if has(&["play", "cd2", "cd3", "disc2", "disc3", "disk2", "disk3"]) {
            2
        } else {
            1
        }
    });
    discs
}

fn show_folder(folder: &Path) {
    if cfg!(windows) {
        // Only a help. The setup goes on without it.
        let _ = std::process::Command::new("explorer.exe")
            .arg(folder)
            .spawn();
    }
}

fn clear(folder: &Path) -> Result<(), InstallError> {
    if folder.symlink_metadata().is_ok() {
        fs::remove_dir_all(folder).map_err(write_error(folder))?;
    }
    fs::create_dir_all(folder).map_err(write_error(folder))
}

fn has_ending(path: &Path, endings: &[&str]) -> bool {
    path.extension().is_some_and(|found| {
        endings
            .iter()
            .any(|ending| found.eq_ignore_ascii_case(ending))
    })
}

#[derive(Default)]
struct Found {
    /// The folder of a complete game.
    game: Option<PathBuf>,
    images: Vec<PathBuf>,
    setup: Option<PathBuf>,
    archives: Vec<PathBuf>,
}

/// Looks through what was unpacked, the upper folders first.
fn look(folder: &Path, program: &str, depth: usize, found: &mut Found) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    let program_file = folder.join("System").join(format!("{program}.exe"));
    if found.game.is_none() && program_file.is_file() && play::maps_in(&folder.join("Maps")) {
        found.game = Some(folder.to_owned());
    }
    for path in entries.iter().filter(|path| path.is_file()) {
        let is_setup = path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("setup.exe"));
        if is_setup && found.setup.is_none() {
            found.setup = Some(path.clone());
        } else if has_ending(path, ARCHIVES) {
            found.archives.push(path.clone());
        } else if has_ending(path, IMAGES) && disc_size(path) {
            found.images.push(path.clone());
        }
    }
    if depth > 0 {
        for path in entries.iter().filter(|path| path.is_dir()) {
            look(path, program, depth - 1, found);
        }
    }
}

/// Games have small files with the same endings.
fn disc_size(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|file| file.len() > 50 * 1024 * 1024)
}

/// One sector as it is on a CD, and the part of it with the data.
const SECTOR: usize = 2352;
const DATA: usize = 2048;
const SYNC: [u8; 12] = [
    0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0,
];

/// Whether an image has whole sectors (BIN, MDF), which Windows cannot read.
fn is_raw(image: &Path) -> bool {
    let mut start = [0; SYNC.len()];
    has_ending(image, IMAGES)
        && fs::File::open(image)
            .and_then(|mut file| file.read_exact(&mut start))
            .is_ok()
        && start == SYNC
}

/// Makes an ISO of every image with whole sectors. All others stay.
fn plain_images(
    images: &[PathBuf],
    workshop: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<Vec<PathBuf>, InstallError> {
    let mut plain = Vec::new();
    for (i, image) in images.iter().enumerate() {
        if !is_raw(image) {
            plain.push(image.clone());
            continue;
        }
        let target = workshop.join(format!("disc-{}.iso", i + 1));
        let total = fs::metadata(image).map_or(0, |file| file.len());
        let mut done = 0;
        let written = strip_sectors(image, &target, &mut |bytes| {
            done += bytes;
            tell(Progress {
                step: Step::Unpack,
                done,
                total,
                overall: 950,
            });
            cancel.check().is_ok()
        });
        cancel.check()?;
        written.map_err(write_error(&target))?;
        plain.push(target);
    }
    Ok(plain)
}

fn strip_sectors(
    image: &Path,
    target: &Path,
    go_on: &mut dyn FnMut(u64) -> bool,
) -> io::Result<()> {
    let mut from = fs::File::open(image)?;
    let mut to = io::BufWriter::new(fs::File::create(target)?);
    let mut block = vec![0; SECTOR * 1024];
    loop {
        let mut length = 0;
        while length < block.len() {
            match from.read(&mut block[length..])? {
                0 => break,
                more => length += more,
            }
        }
        for sector in block[..length].chunks_exact(SECTOR) {
            // Sound tracks have no such start. They come after the data.
            if sector[..SYNC.len()] != SYNC {
                return to.flush();
            }
            let start = if sector[15] == 2 { 24 } else { 16 };
            to.write_all(&sector[start..start + DATA])?;
        }
        if length < block.len() || !go_on(length as u64) {
            return to.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn names_tell_the_game() {
        let game = |name: &str| recognize(&[PathBuf::from("/d").join(name)]);
        for name in [
            "Unreal 2.rar",
            "Unreal.II.The.Awakening.7z",
            "UNREAL2_CD1.iso",
        ] {
            assert_eq!(game(name), Some("unreal2"), "{name}");
        }
        for name in ["UT2003.zip", "Unreal Tournament 2003 (Disc 1).iso"] {
            assert_eq!(game(name), Some("ut2003"), "{name}");
        }
        for name in [
            "UT2004.iso",
            "Unreal Gold.rar",
            "Unreal Tournament 2004.rar",
            "a.rar",
        ] {
            assert_eq!(game(name), None, "{name}");
        }
    }

    #[test]
    fn a_complete_game_is_found_in_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("0-0/Some Name/Unreal2");
        put(&game.join("System/Unreal2.exe"), b"program");
        put(&game.join("Setup.exe"), b"setup");
        let find = || {
            let mut found = Found::default();
            look(dir.path(), "Unreal2", DEPTH, &mut found);
            found
        };
        // Without maps it is not a whole game, but there is a setup.
        assert_eq!(find().game, None);
        assert_eq!(find().setup, Some(game.join("Setup.exe")));
        for map in ["a.un2", "b.un2", "c.un2", "d.un2", "e.un2"] {
            put(&game.join("Maps").join(map), b"");
        }
        assert_eq!(find().game, Some(game));
    }

    #[test]
    fn small_files_are_no_discs() {
        let dir = tempfile::tempdir().unwrap();
        put(&dir.path().join("System/intro.bin"), b"small");
        put(&dir.path().join("CD2.rar"), b"archive");
        let mut found = Found::default();
        look(dir.path(), "UT2003", DEPTH, &mut found);
        assert!(found.images.is_empty());
        assert_eq!(found.archives, [dir.path().join("CD2.rar")]);
    }

    #[test]
    fn whole_sectors_become_an_iso() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("game.bin");
        let mut raw = Vec::new();
        for (mode, letter) in [(1, b'a'), (2, b'b')] {
            let start = if mode == 2 { 24 } else { 16 };
            let mut sector = vec![0; SECTOR];
            sector[..SYNC.len()].copy_from_slice(&SYNC);
            sector[15] = mode;
            sector[start..start + DATA].fill(letter);
            raw.extend(sector);
        }
        raw.extend(vec![7; SECTOR]);
        put(&image, &raw);
        let iso = dir.path().join("other.iso");
        put(&iso, b"CD001");
        let images = [image.clone(), iso.clone()];
        let plain = plain_images(&images, dir.path(), &Cancel::default(), &mut |_| ()).unwrap();
        assert_eq!(plain, [dir.path().join("disc-1.iso"), iso]);
        let bytes = fs::read(&plain[0]).unwrap();
        assert_eq!(bytes, [vec![b'a'; DATA], vec![b'b'; DATA]].concat());
        assert_eq!(fs::read(&image).unwrap(), raw);
    }

    #[test]
    fn one_disc_in_an_archive_and_one_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("Unreal 2 Inst.iso");
        put(&first, b"CD001");
        let image = dir.path().join("made/Unreal 2 Play.iso");
        put(&image, b"CD001");
        // Large enough for a disc, and packed it is next to nothing.
        let file = fs::File::options().write(true).open(&image).unwrap();
        file.set_len(51 * 1024 * 1024).unwrap();
        put(&dir.path().join("loose/Data/Music.dat"), b"data");
        let pack = |name: &str, folder: &str| {
            let archive = dir.path().join(name);
            let made = std::process::Command::new("tar")
                .args(["--format", "zip", "-cf"])
                .arg(&archive)
                .arg("-C")
                .arg(dir.path().join(folder))
                .arg(".")
                .status();
            made.is_ok_and(|status| status.success()).then_some(archive)
        };
        let (Some(disc), Some(loose)) = (pack("CD2.zip", "made"), pack("CD2b.zip", "loose")) else {
            return;
        };
        let target = dir.path().join("Games/Unreal2");
        let bring = |files: &[PathBuf]| {
            unpack("Unreal2", files, &target, &Cancel::default(), &mut |_| ()).unwrap()
        };
        // In whatever order they are dropped, the setup comes first.
        let (brought, discs) = bring(&[disc, first.clone()]);
        assert_eq!(brought, Brought::Setup);
        assert_eq!(discs.len(), 2);
        assert_eq!(discs[0], first);
        assert!(discs[1].ends_with("Unreal 2 Play.iso") && discs[1].is_file());
        // Without an image in it, its files stay for the setup to find.
        let (brought, discs) = bring(&[first.clone(), loose]);
        assert_eq!((brought, discs), (Brought::Setup, vec![first]));
        assert!(workshop(&target).join("0-0/Data/Music.dat").is_file());
    }

    #[test]
    fn textures_get_a_folder_of_their_own() {
        let dir = tempfile::tempdir().unwrap();
        put(&dir.path().join("made/HD/Deep/Ancient.utx"), b"sharp");
        put(&dir.path().join("made/HD/readme.txt"), b"text");
        let archive = dir.path().join("hd.zip");
        let made = std::process::Command::new("tar")
            .args(["--format", "zip", "-cf"])
            .arg(&archive)
            .arg("-C")
            .arg(dir.path().join("made"))
            .arg("HD")
            .status();
        if !made.is_ok_and(|status| status.success()) {
            return;
        }
        let game = dir.path().join("Game");
        put(&game.join("Textures/Ancient.utx"), b"own");
        let folder = game.join("TexturesHD");
        let bring =
            |file: PathBuf| bring_textures(&folder, &[file], &Cancel::default(), &mut |_| ());
        let refused = bring(dir.path().join("made/HD/readme.txt")).unwrap_err();
        assert_eq!(refused.code(), "archive-without-textures");
        // Twice, as with a newer edition.
        bring(archive.clone()).unwrap();
        bring(archive).unwrap();
        let read = |path: &str| fs::read(game.join(path)).unwrap();
        assert_eq!(read("TexturesHD/Ancient.utx"), b"sharp");
        assert_eq!(read("Textures/Ancient.utx"), b"own");
        // Nothing else is left beside them.
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        assert_eq!(fs::read_dir(&game).unwrap().count(), 2);
    }

    #[test]
    fn an_archive_with_the_game_puts_it_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("made/UT2003");
        put(&folder.join("System/UT2003.exe"), b"program");
        for map in ["a.ut2", "b.ut2", "c.ut2", "d.ut2", "e.ut2"] {
            put(&folder.join("Maps").join(map), b"map");
        }
        let archive = dir.path().join("mine.zip");
        let made = std::process::Command::new("tar")
            .args(["--format", "zip", "-cf"])
            .arg(&archive)
            .arg("-C")
            .arg(dir.path().join("made"))
            .arg("UT2003")
            .status();
        // Only the tar of macOS and Windows can make a zip.
        if !made.is_ok_and(|status| status.success()) {
            return;
        }
        let before = fs::read(&archive).unwrap();
        let target = dir.path().join("Games/UT2003");
        let mut steps = 0;
        let files = [archive.clone()];
        let (brought, rest) = unpack("UT2003", &files, &target, &Cancel::default(), &mut |_| {
            steps += 1;
        })
        .unwrap();
        assert_eq!((brought, rest), (Brought::Game, Vec::new()));
        assert!(steps > 0);
        assert_eq!(
            fs::read(target.join("System/UT2003.exe")).unwrap(),
            b"program"
        );
        assert!(!workshop(&target).exists());
        assert_eq!(fs::read(&archive).unwrap(), before);

        // A second time nothing is replaced.
        let again = unpack("UT2003", &files, &target, &Cancel::default(), &mut |_| ());
        assert_eq!(again.unwrap_err().code(), "install-in-the-way");

        let stopped = Cancel::default();
        stopped.now();
        let target = dir.path().join("Games/Other");
        let again = unpack("UT2003", &files, &target, &stopped, &mut |_| ());
        assert_eq!(again.unwrap_err().code(), "install-cancelled");
        assert!(!target.exists());
    }
}
