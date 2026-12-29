// SPDX-License-Identifier: GPL-3.0-only

//! A newer patch of a game, brought by the user before Deck16 knows it.
//!
//! The patches of OldUnreal are archives whose files go over those of the
//! game. Laying one swaps files: what the game had goes to a folder beside
//! the game, and going back swaps them once more. So both are always there in
//! full, one of them in the game and the other beside it.
//!
//! The folder is beside the game because files are only ever renamed there,
//! which either happens or does not. Where a swap is going is written down
//! before it begins: one that was cut off is brought to its end by
//! [`settle`], and no file of the game is ever in one place only halfway.
//!
//! On a Mac the patch is the whole application, on a disk image, and has to
//! carry the seal of its makers. One application is swapped for the other
//! then, and the folder is beside the one with the data of the game: that of
//! the applications belongs to everybody.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::catalog::Catalog;
#[cfg(not(target_os = "macos"))]
use crate::extract::{extract_archive_watched, list_archive, ExtractLimits};
use crate::install::common::{write_error, Scratch};
use crate::install::{free_space, Cancel, InstallError};
use crate::play::{self, Place};

/// Where a game is one folder with the patch on top of it, or one application.
pub(crate) const POSSIBLE: bool = cfg!(any(windows, target_os = "macos", target_os = "linux"));
/// Added to the name of the folder of the game.
const BESIDE: &str = " - Deck16 patch";
const FILE_NAME: &str = "patch.json";
/// The note as it was at first, written once. The other one is written in
/// front of every swap, and a computer that goes off just then can lose it.
const FIRST: &str = "patch-first.json";
/// The files of the patch while the game has its own, and the other way round.
const NEW: &str = "new";
const OLD: &str = "old";
/// What the makers call their files. Only such archives are looked into.
const NAMED: &str = "patch";
#[cfg(not(target_os = "linux"))]
const PROGRAMS: &[(&str, &str)] = &[
    ("ut99", "System/UnrealTournament.exe"),
    ("ut2004", "System/UT2004.exe"),
    ("unreal", "System64/Unreal.exe"),
];
/// For Linux they are named after the processor, and Unreal Tournament has
/// moved: its program lies in another folder since patch 469f.
#[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
const PROGRAMS: &[(&str, &str)] = &[
    ("ut99", "System/ut-bin-amd64"),
    ("ut99", "System64/ut-bin-amd64"),
    ("ut2004", "System/ut2004-bin-amd64"),
    ("unreal", "System64/unreal-bin-amd64"),
];
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const PROGRAMS: &[(&str, &str)] = &[
    ("ut99", "System/ut-bin-arm64"),
    ("ut99", "SystemARM64/ut-bin-arm64"),
    ("ut2004", "SystemARM64/ut2004-bin-arm64"),
    ("unreal", "SystemARM64/unreal-bin-arm64"),
];
/// The same on a Mac: the application, and the name it is sealed under.
#[cfg(target_os = "macos")]
const APPLICATIONS: [(&str, &str, &str); 3] = [
    (
        "ut99",
        "UnrealTournament.app",
        "com.oldunreal.unrealtournament",
    ),
    ("ut2004", "UT2004.app", "com.oldunreal.UT2004"),
    ("unreal", "Unreal.app", "com.oldunreal.unreal"),
];
/// Who seals them, as Apple knows them.
#[cfg(target_os = "macos")]
const MAKERS: &str = "PXDZ44MGX8";
/// Where the applications of everybody are. A game can be there and in the
/// folder of one user, with the same data.
#[cfg(target_os = "macos")]
const FOR_ALL: &str = "/Applications";
/// A patch brings none or a few. More of them, and it is a whole game.
const MAPS: usize = 20;
/// Two swaps at once would lose files.
static SWAPPING: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    version: String,
    /// Whether the newer patch is in the game, or on its way there.
    used: bool,
    /// Whether the last swap came to its end.
    settled: bool,
    /// Every file of the patch, from the folder of the game, with `/`
    /// between the parts.
    files: Vec<String>,
    /// Those of them that the game had before.
    had: Vec<String>,
}

/// What there is to choose from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TriedPatch {
    pub version: String,
    pub used: bool,
}

/// A patch among the dropped files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    pub game: &'static str,
    pub version: String,
}

/// Whether a file can be such a patch by what it is.
pub(crate) fn can_be(file: &Path) -> bool {
    let ending = file.extension().unwrap_or_default();
    match cfg!(target_os = "macos") {
        true => ending.eq_ignore_ascii_case("dmg"),
        false => POSSIBLE && !ending.eq_ignore_ascii_case("dmg"),
    }
}

/// Opens the image for a moment to see which application is on it.
#[cfg(target_os = "macos")]
pub(crate) fn in_archive(image: &Path, go_on: &mut dyn FnMut() -> bool) -> Option<Patch> {
    let called = image.file_name()?.to_string_lossy().into_owned();
    if !can_be(image) || !called.to_ascii_lowercase().contains(NAMED) || !go_on() {
        return None;
    }
    // Not beside the image: that folder is the user's.
    let name = format!("patch-{}", std::process::id());
    let at = Scratch::beside(&std::env::temp_dir().join("image"), &name).ok()?;
    let found = crate::install::macos::within(image, &at.0, |top| {
        let there = |(_, bundle, _): &&(&str, &str, &str)| top.join(bundle).is_dir();
        APPLICATIONS.iter().find(there)
    });
    let (game, ..) = found.ok()??;
    Some(Patch {
        game,
        version: version_in(&called),
    })
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn in_archive(archive: &Path, go_on: &mut dyn FnMut() -> bool) -> Option<Patch> {
    let called = archive.file_name()?.to_string_lossy().into_owned();
    if !called.to_ascii_lowercase().contains(NAMED) {
        return None;
    }
    let listed = list_archive(archive, &ExtractLimits::default(), &mut |_, _| 0, go_on).ok()?;
    recognise(listed.iter().map(|file| file.path.as_str()), &called)
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn recognise<'a>(names: impl Iterator<Item = &'a str> + Clone, called: &str) -> Option<Patch> {
    let names = names.map(|name| name.replace('\\', "/").to_ascii_lowercase());
    let maps = names.clone().filter(|name| {
        [".unr", ".ut2"].iter().any(|ending| name.ends_with(ending)) && name.starts_with("maps/")
    });
    if maps.count() > MAPS {
        return None;
    }
    let &(game, _) = PROGRAMS.iter().find(|(_, program)| {
        let program = program.to_ascii_lowercase();
        names.clone().any(|name| name == program)
    })?;
    Some(Patch {
        game,
        version: version_in(called),
    })
}

/// "469f" out of "OldUnreal-UTPatch469f-Windows-x86.zip".
pub(crate) fn version_in(called: &str) -> String {
    let stem = Path::new(called).file_stem().unwrap_or_default();
    let stem = stem.to_string_lossy();
    let stem = stem.strip_suffix(".tar").unwrap_or(&stem);
    let at = stem.to_ascii_lowercase().rfind(NAMED);
    let rest = at.map_or(stem, |at| &stem[at + NAMED.len()..]);
    let system = [
        "windows", "x86", "amd64", "x64", "win64", "win32", "arm64", "macos", "linux",
    ];
    let words: Vec<&str> = rest
        .split(['-', '_', ' '])
        .filter(|word| !word.is_empty() && !system.contains(&word.to_ascii_lowercase().as_str()))
        .collect();
    let version: String = words.join(" ").chars().take(24).collect();
    if version.is_empty() {
        stem.chars().take(24).collect()
    } else {
        version
    }
}

/// Whether a version is older than another, by the number and the letter it
/// begins with: 469b and 469e. What cannot be told is not older.
pub(crate) fn is_older(version: &str, than: &str) -> bool {
    let parts = |version: &str| {
        let version = version.trim_start_matches('v').to_ascii_lowercase();
        let digits = version.chars().take_while(char::is_ascii_digit).count();
        let letter = version[digits..].chars().next();
        let number = version[..digits].parse::<u32>().ok()?;
        Some((number, letter.filter(char::is_ascii_lowercase)))
    };
    matches!((parts(version), parts(than)), (Some(this), Some(other)) if this < other)
}

fn swapping() -> MutexGuard<'static, ()> {
    SWAPPING.lock().unwrap_or_else(|e| e.into_inner())
}

/// The folder beside the game.
#[cfg(not(target_os = "macos"))]
fn folder(place: &Place) -> io::Result<PathBuf> {
    folder_of(&place.install_dir)
}

/// The folder beside the data of the game, one for each place it can be in.
#[cfg(target_os = "macos")]
fn folder(place: &Place) -> io::Result<PathBuf> {
    let mut folder = folder_of(&place.data_dir)?.into_os_string();
    if place.install_dir != Path::new(FOR_ALL) {
        folder.push(" (own)");
    }
    Ok(folder.into())
}

/// Whether a part of the patch or of the game is here: a file, or on a Mac
/// the application.
fn is_there(part: &Path) -> bool {
    // A link counts by itself: what it leads to can be on its way.
    part.is_file()
        || part.is_symlink()
        || cfg!(target_os = "macos")
            && part.extension().is_some_and(|ending| ending == "app")
            && part.is_dir()
}

fn folder_of(game: &Path) -> io::Result<PathBuf> {
    let name = game.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let mut name = name.to_owned();
    name.push(BESIDE);
    Ok(game.with_file_name(name))
}

fn load(folder: &Path) -> io::Result<Option<Note>> {
    let read = |name: &str| match fs::read(folder.join(name)) {
        Ok(text) => Ok(serde_json::from_slice::<Note>(&text).ok()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        // It is there, only not for us at this moment: not a lost one.
        Err(error) => Err(error),
    };
    if let Some(note) = read(FILE_NAME)? {
        return Ok(Some(note));
    }
    // Nobody knows how far a swap was when its note is lost. Going back to
    // what the game had is right from everywhere.
    Ok(read(FIRST)?.map(|note| Note {
        used: false,
        settled: false,
        ..note
    }))
}

fn save(folder: &Path, note: &Note) -> io::Result<()> {
    save_as(folder, FILE_NAME, note)
}

/// On the disk for good before the first file is moved.
fn save_as(folder: &Path, name: &str, note: &Note) -> io::Result<()> {
    let temporary = folder.join("patch.json.tmp");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(&serde_json::to_vec_pretty(note)?)?;
    file.sync_all()?;
    drop(file);
    crate::patient::rename(&temporary, folder.join(name))
}

pub fn state(place: &Place) -> Option<TriedPatch> {
    if !POSSIBLE && !cfg!(test) {
        return None;
    }
    let Note { version, used, .. } = load(&folder(place).ok()?).ok()??;
    Some(TriedPatch { version, used })
}

/// The program to start. A newer patch can bring it in another folder than
/// the one the game had it in, and then both of them are there.
pub(crate) fn program(game: &str, place: &Place) -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let note = load(&folder(place).ok()?).ok()??;
    let mut own = PROGRAMS.iter().filter(|(of, _)| *of == game);
    let (_, brought) = own.find(|(_, file)| note.files.iter().any(|one| one == file))?;
    let program = below(&place.install_dir, brought);
    (note.used && program.is_file()).then_some(program)
}

/// The place of a file below a folder.
fn below(folder: &Path, file: &str) -> PathBuf {
    file.split('/')
        .fold(folder.to_owned(), |at, part| at.join(part))
}

fn shift(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(above) = to.parent() {
        fs::create_dir_all(above)?;
    }
    crate::patient::rename(from, to)
}

/// Swaps the files, in either direction and from wherever an earlier swap
/// stopped: every step can be seen from which files are where.
fn swap(note: &Note, root: &Path, beside: &Path, lay: bool) -> io::Result<()> {
    for file in &note.files {
        let there = below(root, file);
        let (new, old) = (
            below(&beside.join(NEW), file),
            below(&beside.join(OLD), file),
        );
        let had = note.had.contains(file);
        if lay {
            if !is_there(&new) {
                continue;
            }
            if had && !is_there(&old) && is_there(&there) {
                shift(&there, &old)?;
            }
            shift(&new, &there)?;
        } else {
            // One that is not kept beside is the game's own again.
            let ours = !had || is_there(&old);
            if ours && !is_there(&new) && is_there(&there) {
                shift(&there, &new)?;
            }
            if is_there(&old) {
                shift(&old, &there)?;
            }
            if !had {
                // The folders only the patch has. Only empty ones go.
                let above = Path::new(file).ancestors().skip(1);
                for folder in above.filter(|folder| !folder.as_os_str().is_empty()) {
                    if fs::remove_dir(root.join(folder)).is_err() {
                        break;
                    }
                }
            }
        }
    }
    Ok(())
}

fn closed(place: &Place) -> io::Result<()> {
    match play::is_running(&place.executable) {
        true => Err(io::ErrorKind::ResourceBusy.into()),
        false => Ok(()),
    }
}

fn go(place: &Place, used: bool) -> io::Result<()> {
    let beside = folder(place)?;
    let Some(mut note) = load(&beside)? else {
        return Ok(());
    };
    if note.settled && note.used == used {
        return Ok(());
    }
    let (root, before) = (&place.install_dir, note.used);
    (note.used, note.settled) = (used, false);
    save(&beside, &note)?;
    let done = swap(&note, root, &beside, used);
    if done.is_err() && before != used {
        // Half of one and half of the other does not run.
        note.used = before;
        save(&beside, &note)?;
        swap(&note, root, &beside, before)?;
    }
    note.settled = done.is_ok() || before != used;
    save(&beside, &note)?;
    done
}

/// Plays with the newer patch from now on, or with the one before.
pub fn choose(place: &Place, used: bool) -> io::Result<()> {
    let _alone = swapping();
    closed(place)?;
    go(place, used)
}

/// [`settle`] wherever such a game can be. One that was cut off while its
/// program was on its way is not found as a game until then.
pub fn settle_all(catalog: &Catalog) -> Vec<io::Error> {
    PROGRAMS
        .iter()
        .flat_map(|(game, _)| play::every_place(catalog, game))
        .filter_map(|place| settle(&place).err())
        .collect()
}

/// Brings a swap to its end that was cut off. Does nothing otherwise.
pub fn settle(place: &Place) -> io::Result<()> {
    if !POSSIBLE && !cfg!(test) {
        return Ok(());
    }
    let _alone = swapping();
    let Some(beside) = folder(place).ok().filter(|beside| beside.is_dir()) else {
        return Ok(());
    };
    match load(&beside)? {
        Some(note) if !note.settled => {
            closed(place)?;
            go(place, note.used)
        }
        Some(_) => Ok(()),
        // Cut off before anything was laid: it is only in the way.
        None if kept(&beside)?.is_empty() => drop_folder(&beside),
        None => Ok(()),
    }
}

/// Goes back to the patch before and throws the newer one away.
pub fn remove(place: &Place) -> io::Result<()> {
    let _alone = swapping();
    closed(place)?;
    take_away(place)
}

fn take_away(place: &Place) -> io::Result<()> {
    go(place, false)?;
    let beside = folder(place)?;
    if !kept(&beside)?.is_empty() {
        // The game's own files: they stay, whatever became of the note.
        return Err(io::ErrorKind::DirectoryNotEmpty.into());
    }
    drop_folder(&beside)
}

/// The files of the game that lie beside it.
fn kept(beside: &Path) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    if beside.join(OLD).is_dir() {
        list(&beside.join(OLD), "", &mut files)?;
    }
    Ok(files)
}

fn drop_folder(beside: &Path) -> io::Result<()> {
    // First the note: half a patch must not count as one.
    for gone in [
        fs::remove_file(beside.join(FIRST)),
        fs::remove_file(beside.join(FILE_NAME)),
        crate::patient::remove_dir_all(beside),
    ] {
        match gone {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// The game itself is gone or was laid anew: what is beside belongs to
/// nothing any more.
pub fn forget(install_dir: &Path) {
    if POSSIBLE || cfg!(test) {
        let _alone = swapping();
        let _ = folder_of(install_dir).and_then(|beside| drop_folder(&beside));
    }
}

/// The same for a game in one of its places.
pub fn forget_at(place: &Place) {
    if POSSIBLE || cfg!(test) {
        let _alone = swapping();
        let _ = folder(place).and_then(|beside| drop_folder(&beside));
    }
}

/// Lays a newer patch in place of the one of the game. One that was brought
/// before goes first.
#[cfg(target_os = "macos")]
pub(crate) fn take(
    patch: &Patch,
    image: &Path,
    place: &Place,
    cancel: &Cancel,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<(), InstallError> {
    let root = &place.install_dir;
    let open = |_| InstallError::Running;
    closed(place).map_err(open)?;
    let beside = folder(place).map_err(write_error(root))?;
    let known = APPLICATIONS.iter().find(|(game, ..)| *game == patch.game);
    let (_, bundle, sealed_as) = known.ok_or(InstallError::NoPlace)?;
    can_swap(root, &beside).map_err(write_error(root))?;
    let scratch = Scratch::beside(&beside, &format!("patch-{}", patch.game))?;
    let (at, new) = (scratch.0.join("image"), scratch.0.join(NEW));
    // An image is packed, about to half of what is on it.
    let packed = fs::metadata(image).map_err(write_error(image))?.len();
    let needed = packed.saturating_mul(3);
    if let Some(free) = free_space(root).filter(|free| *free < needed) {
        return Err(InstallError::NoSpace { needed, free });
    }
    crate::install::macos::within(image, &at, |top| {
        crate::install::macos::copy_sealed(&top.join(bundle), &new.join(bundle), MAKERS, sealed_as)
    })??;
    cancel.check()?;
    watch(packed);
    let _alone = swapping();
    closed(place).map_err(open)?;
    take_away(place).map_err(write_error(&beside))?;
    let files = vec![(*bundle).to_owned()];
    let had = files.iter().filter(|file| is_there(&below(root, file)));
    let note = Note {
        version: patch.version.clone(),
        used: false,
        settled: true,
        had: had.cloned().collect(),
        files,
    };
    lay(&note, &new, &beside, place).map_err(write_error(root))
}

/// Whether an application can go from one folder to the other and back: by
/// its name alone, which only works on one drive, and only for who may write
/// there. Better known before everything is copied.
#[cfg(target_os = "macos")]
fn can_swap(root: &Path, beside: &Path) -> io::Result<()> {
    if !crate::install::same_drive(root, beside) {
        return Err(io::ErrorKind::CrossesDevices.into());
    }
    let probe = root.join(format!(".deck16-{}", std::process::id()));
    fs::File::create(&probe)?;
    fs::remove_file(probe)
}

/// Puts the unpacked patch beside the game, and then into it.
fn lay(note: &Note, new: &Path, beside: &Path, place: &Place) -> io::Result<()> {
    let laid = fs::create_dir_all(beside)
        .and_then(|()| crate::patient::rename(new, beside.join(NEW)))
        .and_then(|()| save_as(beside, FIRST, note))
        .and_then(|()| save(beside, note))
        .and_then(|()| go(place, true));
    if laid.is_err() {
        // Goes only once every file of the game is back.
        let _ = take_away(place);
    }
    laid
}

/// Lays a newer patch over the game. One that was brought before goes first.
#[cfg(not(target_os = "macos"))]
pub(crate) fn take(
    patch: &Patch,
    archive: &Path,
    place: &Place,
    cancel: &Cancel,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<(), InstallError> {
    let root = &place.install_dir;
    let open = |_| InstallError::Running;
    closed(place).map_err(open)?;
    let beside = folder(place).map_err(write_error(root))?;
    let listed = list_archive(
        archive,
        &ExtractLimits::default(),
        &mut |_, _| 0,
        &mut || cancel.check().is_ok(),
    );
    cancel.check()?;
    // It lies on the disk of the game, whichever that is.
    let needed = listed?.iter().map(|file| file.size).sum();
    if let Some(free) = free_space(root).filter(|free| *free < needed) {
        return Err(InstallError::NoSpace { needed, free });
    }
    let scratch = Scratch::beside(&beside, &format!("patch-{}", patch.game))?;
    let done = extract_archive_watched(archive, &scratch.0, &ExtractLimits::default(), watch);
    cancel.check()?;
    let unpacked = done?;
    #[cfg(target_os = "linux")]
    {
        crate::install::finish_unpacked(&unpacked, &scratch.0)?;
        named_like(&scratch.0, root).map_err(write_error(&scratch.0))?;
    }
    #[cfg(not(target_os = "linux"))]
    drop(unpacked);
    let mut files = Vec::new();
    list(&scratch.0, "", &mut files).map_err(write_error(&scratch.0))?;
    let _alone = swapping();
    closed(place).map_err(open)?;
    take_away(place).map_err(write_error(&beside))?;
    let had = files.iter().filter(|file| is_there(&below(root, file)));
    let note = Note {
        version: patch.version.clone(),
        used: false,
        settled: true,
        had: had.cloned().collect(),
        files,
    };
    lay(&note, &scratch.0, &beside, place).map_err(write_error(root))
}

/// Gives everything the name the game has for it: on a disk that tells upper
/// from lower case, `SglDrv.int` would lie beside `SGLDrv.int`.
#[cfg(target_os = "linux")]
fn named_like(folder: &Path, game: &Path) -> io::Result<()> {
    let entries: Vec<_> = fs::read_dir(folder)?.collect::<Result<_, _>>()?;
    for entry in entries {
        let name = entry.file_name();
        let mut at = entry.path();
        let theirs = game.join(&name);
        let theirs = if theirs.symlink_metadata().is_ok() {
            theirs
        } else {
            let Some(theirs) = crate::install::find_entry(game, &name.to_string_lossy()) else {
                continue;
            };
            let own = theirs.file_name().unwrap_or(&name);
            let to = folder.join(own);
            // Two of its own that differ in nothing else stay two.
            if to.symlink_metadata().is_err() {
                fs::rename(&at, &to)?;
                at = to;
            }
            theirs
        };
        if entry.file_type()?.is_dir() {
            named_like(&at, &theirs)?;
        }
    }
    Ok(())
}

fn list(folder: &Path, before: &str, files: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = format!("{before}{}", entry.file_name().to_string_lossy());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            list(&entry.path(), &format!("{name}/"), files)?;
        } else if kind.is_file() || kind.is_symlink() {
            files.push(name);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::Place;

    #[test]
    fn a_patch_is_told_from_a_game_and_named_by_its_file() {
        let (_, program) = PROGRAMS[0];
        let patch = [program, "SystemLocalized/int/a.int"];
        let told = recognise(patch.into_iter(), "OldUnreal-UTPatch469f-Windows-x86.zip");
        let told = told.unwrap();
        assert_eq!((told.game, told.version.as_str()), ("ut99", "469f"));
        let name = "OldUnreal-UT2004Patch3374-Windows-d906d39a.zip";
        assert_eq!(version_in(name), "3374 d906d39a");
        assert_eq!(version_in("OldUnreal-UnrealPatch227k-Windows.zip"), "227k");
        assert_eq!(version_in("OldUnreal-UTPatch469f-macOS.dmg"), "469f");
        let name = "OldUnreal-UTPatch469f-Linux-amd64.tar.bz2";
        assert_eq!(version_in(name), "469f");
        let name = "OldUnreal-UT2004Patch3374-Linux-fc0484d6.tar.bz2";
        assert_eq!(version_in(name), "3374 fc0484d6");

        // The one for 64 bits has another program than the game Deck16 lays.
        let other = ["System64/UnrealTournament.exe"];
        assert_eq!(recognise(other.into_iter(), "UTPatch469f.zip"), None);
        let maps: Vec<String> = (0..40).map(|i| format!("Maps/DM-{i}.unr")).collect();
        let whole = maps.iter().map(String::as_str).chain(patch);
        assert_eq!(recognise(whole, "UT patched.zip"), None);
    }

    #[test]
    fn older_versions_are_told() {
        for (one, other, older) in [
            ("469b", "469e", true),
            ("469f", "469e", false),
            ("469e", "469e", false),
            ("436", "469e", true),
            ("227k", "227k_15", false),
            ("3374 d906d39a", "3374 Release Candidate 3", false),
            ("3369", "v3374", true),
            ("something", "469e", false),
        ] {
            assert_eq!(is_older(one, other), older, "{one} {other}");
        }
    }

    fn put(file: &Path, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    /// Every file below a folder with what is in it.
    fn all(root: &Path) -> Vec<(String, String)> {
        let mut files = Vec::new();
        list(root, "", &mut files).unwrap();
        files.sort();
        let read = |file: String| (fs::read_to_string(below(root, &file)).unwrap(), file);
        files.into_iter().map(read).map(|(a, b)| (b, a)).collect()
    }

    const PATCH: [&str; 3] = ["System/Game16.exe", "System/Core.dll", "Web/en/new.htm"];

    /// A game with a patch beside it that is not laid yet.
    fn beside_it(dir: &Path) -> (Place, Vec<(String, String)>) {
        let root = dir.join("Game");
        for file in ["System/Game16.exe", "System/Core.dll", "Maps/a.unr"] {
            put(&root.join(file), "old");
        }
        let place = Place {
            executable: root.join("System/Game16.exe"),
            install_dir: root.clone(),
            data_dir: root.clone(),
            settings: None,
        };
        let beside = folder(&place).unwrap();
        for file in PATCH {
            put(&beside.join(NEW).join(file), "new");
        }
        let note = Note {
            version: "469f".to_owned(),
            used: false,
            settled: true,
            files: PATCH.map(str::to_owned).to_vec(),
            had: PATCH[..2].iter().map(|&file| file.to_owned()).collect(),
        };
        save_as(&beside, FIRST, &note).unwrap();
        save(&beside, &note).unwrap();
        (place, all(&root))
    }

    #[test]
    fn going_back_brings_every_file_back() {
        let dir = tempfile::tempdir().unwrap();
        let (place, before) = beside_it(dir.path());
        let root = &place.install_dir;
        for _ in 0..2 {
            choose(&place, true).unwrap();
            assert!(state(&place).unwrap().used);
            let now = all(root);
            assert_eq!(now.len(), 4);
            assert_eq!(now.iter().filter(|(_, text)| text == "new").count(), 3);
            // Said twice, nothing changes.
            choose(&place, true).unwrap();
            assert_eq!(all(root), now);

            choose(&place, false).unwrap();
            choose(&place, false).unwrap();
            assert_eq!(all(root), before);
            assert!(!root.join("Web").exists());
        }
        choose(&place, true).unwrap();
        remove(&place).unwrap();
        assert_eq!(all(root), before);
        assert_eq!(state(&place), None);
        assert!(!folder(&place).unwrap().exists());
    }

    /// As patch 469f is for Linux: its program lies in another folder, its
    /// libraries have links, and a few names are written in another way.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_that_moved_is_started_where_it_is_now() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Game");
        let (moved, had) = (PROGRAMS[0].1, PROGRAMS[1].1);
        put(&root.join(had), "old");
        put(&root.join("SystemLocalized/SGLDrv.int"), "old");
        let place = Place {
            executable: root.join(had),
            install_dir: root.clone(),
            data_dir: root.clone(),
            settings: None,
        };
        let new = dir.path().join("unpacked");
        put(&new.join(moved), "new");
        put(&new.join("System/libSDL3-3.0.so.0"), "new");
        symlink("libSDL3-3.0.so.0", new.join("System/libSDL3.so.0")).unwrap();
        put(&new.join("SystemLocalized/SglDrv.int"), "new");
        named_like(&new, &root).unwrap();
        let mut files = Vec::new();
        list(&new, "", &mut files).unwrap();
        assert_eq!(files.len(), 4);
        let there = files.iter().filter(|file| is_there(&below(&root, file)));
        let note = Note {
            version: "469f".to_owned(),
            used: false,
            settled: true,
            had: there.cloned().collect(),
            files,
        };
        assert_eq!(note.had, ["SystemLocalized/SGLDrv.int"]);
        let before = all(&root);
        lay(&note, &new, &folder(&place).unwrap(), &place).unwrap();
        assert_eq!(program("ut99", &place), Some(root.join(moved)));
        let link = root.join("System/libSDL3.so.0");
        assert!(link.is_symlink() && fs::read_to_string(link).unwrap() == "new");
        choose(&place, false).unwrap();
        assert_eq!(program("ut99", &place), None);
        assert_eq!(all(&root), before);
        choose(&place, true).unwrap();
        assert_eq!(all(&root).len(), 5);
        remove(&place).unwrap();
        assert_eq!(all(&root), before);
    }

    /// Every step of a swap, by hand, up to the one after which it is cut off.
    fn cut_off(place: &Place, lay: bool, after: usize) {
        let beside = folder(place).unwrap();
        let mut note = load(&beside).unwrap().unwrap();
        (note.used, note.settled) = (lay, false);
        save(&beside, &note).unwrap();
        let mut steps = Vec::new();
        for file in &note.files {
            let there = below(&place.install_dir, file);
            let (new, old) = (
                below(&beside.join(NEW), file),
                below(&beside.join(OLD), file),
            );
            let had = note.had.contains(file);
            match (lay, had) {
                (true, true) => steps.extend([(there.clone(), old), (new, there)]),
                (true, false) => steps.push((new, there)),
                (false, true) => steps.extend([(there.clone(), new), (old, there)]),
                (false, false) => steps.push((there, new)),
            }
        }
        for (from, to) in steps.into_iter().take(after) {
            shift(&from, &to).unwrap();
        }
    }

    #[test]
    fn what_was_cut_off_in_the_middle_loses_nothing() {
        for lay in [true, false] {
            for after in 0..=5 {
                for next in 0..3 {
                    let dir = tempfile::tempdir().unwrap();
                    let (place, before) = beside_it(dir.path());
                    let root = &place.install_dir;
                    choose(&place, true).unwrap();
                    let laid = all(root);
                    choose(&place, !lay).unwrap();
                    cut_off(&place, lay, after);
                    match next {
                        // Deck16 is opened again.
                        0 => {
                            settle(&place).unwrap();
                            assert_eq!(all(root), if lay { laid } else { before.clone() });
                        }
                        1 => choose(&place, !lay).unwrap(),
                        _ => {}
                    }
                    remove(&place).unwrap();
                    assert_eq!(all(root), before, "{lay} {after} {next}");
                }
            }
        }
    }

    #[test]
    fn a_note_that_was_lost_leads_back_to_what_the_game_had() {
        for lay in [true, false] {
            for after in 0..=5 {
                let dir = tempfile::tempdir().unwrap();
                let (place, before) = beside_it(dir.path());
                choose(&place, true).unwrap();
                choose(&place, !lay).unwrap();
                cut_off(&place, lay, after);
                // The computer went off while it was written.
                let beside = folder(&place).unwrap();
                fs::write(beside.join(FILE_NAME), "").unwrap();
                settle(&place).unwrap();
                assert_eq!(all(&place.install_dir), before, "{lay} {after}");
                assert!(!state(&place).unwrap().used);
                choose(&place, true).unwrap();
                assert_eq!(all(&place.install_dir).len(), 4);
            }
        }
    }

    #[test]
    fn what_was_never_laid_does_not_stay() {
        let dir = tempfile::tempdir().unwrap();
        let (place, before) = beside_it(dir.path());
        let beside = folder(&place).unwrap();
        fs::remove_file(beside.join(FIRST)).unwrap();
        fs::remove_file(beside.join(FILE_NAME)).unwrap();
        settle(&place).unwrap();
        assert!(!beside.exists());
        assert_eq!(all(&place.install_dir), before);
    }

    #[test]
    fn files_of_the_game_are_never_thrown_away() {
        let dir = tempfile::tempdir().unwrap();
        let (place, _) = beside_it(dir.path());
        choose(&place, true).unwrap();
        let beside = folder(&place).unwrap();
        fs::remove_file(beside.join(FIRST)).unwrap();
        fs::remove_file(beside.join(FILE_NAME)).unwrap();
        settle(&place).unwrap();
        assert!(remove(&place).is_err());
        assert_eq!(all(&beside.join(OLD)).len(), 2);

        // Half thrown away, and gone back once more: the game stays whole.
        let dir = tempfile::tempdir().unwrap();
        let (place, before) = beside_it(dir.path());
        fs::remove_dir_all(folder(&place).unwrap().join(NEW)).unwrap();
        choose(&place, true).unwrap();
        choose(&place, false).unwrap();
        assert_eq!(all(&place.install_dir), before);
    }
}
