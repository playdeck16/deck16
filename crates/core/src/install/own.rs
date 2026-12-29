// SPDX-License-Identifier: GPL-3.0-only

//! Installing a game nobody may offer, from what the user has of it.
//!
//! That can be the images of the discs, the setup on one, or an archive with
//! either of them or with the whole game. All of it is unpacked into a folder
//! of ours; the user's own files are only read. A game that is complete just
//! gets its place. Otherwise all discs end up in one folder, so the setup
//! finds everything without asking for the next disc, and that setup is
//! started, see [`crate::disc`]. Windows does not have to open any image; it
//! is only asked to if Deck16 cannot read one itself.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use super::common::{fetch, in_the_way, move_into, write_error, KEPT};
use super::{epic, free_space, gog, Cancel, InstallError, Progress, Step, DOWNLOADS_DIR_NAME};
use crate::disc::{self, DiscError};
use crate::extract::{extract_some, is_later_volume, volumes, ExtractLimits};
use crate::play;
use crate::wine;

/// What became of what the user brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brought {
    /// The game is in its place and can be started.
    Game,
    /// The setup of the disc is open and needs the user.
    Setup,
}

const ARCHIVES: &[&str] = &[
    "rar", "zip", "7z", "tar", "gz", "tgz", "xz", "txz", "bz2", "tbz", "tbz2", "lzma", "001",
];
const IMAGES: &[&str] = &["iso", "img", "bin", "mdf"];
/// Folders in folders, as deep as an archive may hide the game.
const DEPTH: usize = 6;

/// Whether something lies in a folder that is there to get round the copy
/// protection of a game. Discs and archives that went from hand to hand
/// often carry one along. Deck16 never unpacks, installs or starts anything
/// from there.
pub(crate) fn is_crack(path: &str) -> bool {
    const NAMES: [&str; 10] = [
        "crack", "cracks", "cracked", "nocd", "no-cd", "no cd", "nodvd", "no-dvd", "keygen",
        "keygens",
    ];
    path.split(['/', '\\'])
        .any(|part| NAMES.iter().any(|name| part.eq_ignore_ascii_case(name)))
}

/// The game a file is about, as far as its name tells.
pub fn recognize(files: &[PathBuf]) -> Option<&'static str> {
    files.iter().find_map(|file| {
        let name = file.file_stem()?.to_string_lossy().to_ascii_lowercase();
        let name: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
        if name.contains("2003") || name.contains("ut2k3") {
            Some("ut2003")
        } else if ["ut3", "utiii", "tournament3", "tournamentiii"]
            .iter()
            .any(|word| name.contains(word))
        {
            Some("ut3")
        } else if ["ut4", "tournament4", "prealpha"]
            .iter()
            .any(|word| name.contains(word))
        {
            Some("ut4")
        } else if name.contains("unrealii")
            || name.contains("awakening")
            // Not the start of "Unreal 2004" and its like.
            || name
                .match_indices("unreal2")
                .any(|(at, word)| !name[at + word.len()..].starts_with(['0', 'k']))
        {
            Some("unreal2")
        } else {
            None
        }
    })
}

/// The Unreal Tournament of 2014 as Epic gave it away until 2023, kept by
/// the players at UT4ever: size, SHA-256, address and the name of the file.
const PRE_ALPHA: (u64, &str, &str) = (
    10_321_694_322,
    "389306318119c36f752bfd4348fa56e717e3882da464659876f33f1e2abe20a8",
    "https://downloads.ut4ever.box.ca/game%20files/UT4.zip",
);

/// The second disc of the Game of the Year edition. Epic put its sharper
/// textures on it, and allowed the disc to be given away like the first.
/// They fit every server. The packs players made lie where a program may not
/// fetch them; those the user brings.
pub(crate) const SHARP_DISC: (u64, &str, &str) = (
    584_417_280,
    "d95d8ee1cf95562ee023fd54035ec8813d4275f63d1847423220986edc8d00d8",
    "https://archive.org/download/ut-goty/UT_GOTY_CD2.iso",
);
/// What the textures on it take.
const SHARP_SIZE: u64 = 514_226_465;

/// How large the download of better textures is that Deck16 can fetch.
pub fn fetched_textures(game: &str) -> Option<u64> {
    (game == "ut99").then_some(SHARP_DISC.0)
}

/// Fetches better textures into `folder`, and answers with their names.
pub fn fetch_textures(
    game: &str,
    folder: &Path,
    data_directory: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<Vec<String>, InstallError> {
    let size = fetched_textures(game).ok_or_else(|| InstallError::NotPossible(game.to_owned()))?;
    let downloads = data_directory.join(DOWNLOADS_DIR_NAME);
    fs::create_dir_all(&downloads).map_err(write_error(&downloads))?;
    let needed = size + SHARP_SIZE;
    if let Some(free) = free_space(&downloads).filter(|free| *free < needed) {
        return Err(InstallError::NoSpace { needed, free });
    }
    let disc = fetch(SHARP_DISC, &downloads, Step::LoadData, cancel, tell)?;
    let workshop = workshop(folder);
    clear(&workshop)?;
    let mut work = || {
        let mut watch = |done: u64| {
            tell(Progress {
                step: Step::Unpack,
                done,
                total: size,
                overall: 900 + (done.min(size) * 100 / size) as u32,
            });
            cancel.check().is_ok()
        };
        let mut wanted = |name: &str| {
            let name = name.trim_start_matches(['.', '/']).to_ascii_lowercase();
            name.starts_with("textures/") && name.ends_with(".utx")
        };
        let limits = ExtractLimits::default();
        let unpacked = extract_some(&disc, &workshop, &limits, &mut wanted, &mut watch);
        cancel.check()?;
        unpacked?;
        lay_textures(&workshop, folder)
    };
    let done = work();
    let _ = fs::remove_dir_all(&workshop);
    let laid = done?;
    if laid.is_empty() {
        return Err(InstallError::NoTextures(disc));
    }
    let _ = fs::remove_file(&disc);
    Ok(laid)
}

/// Moves all textures found in a folder into that for the better ones.
fn lay_textures(from: &Path, folder: &Path) -> Result<Vec<String>, InstallError> {
    let mut textures = Vec::new();
    all_with(from, &["utx"], DEPTH, &mut textures);
    if textures.is_empty() {
        return Ok(Vec::new());
    }
    fs::create_dir_all(folder).map_err(write_error(folder))?;
    let mut laid = Vec::new();
    for texture in textures {
        let name = texture.file_name().unwrap_or_default();
        let target = folder.join(name);
        crate::patient::rename_unpacked(&texture, &target).map_err(write_error(&target))?;
        laid.push(name.to_string_lossy().into_owned());
    }
    Ok(laid)
}

/// How large the download of a game is that Deck16 fetches as a whole.
pub fn fetched(game: &str) -> Option<u64> {
    (game == "ut4").then_some(PRE_ALPHA.0)
}

/// Fetches such a game and installs it like a copy of the user's own.
pub fn fetch_and_bring(
    game: &str,
    data_directory: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<Brought, InstallError> {
    let size = fetched(game).ok_or_else(|| InstallError::NotPossible(game.to_owned()))?;
    let downloads = data_directory.join(DOWNLOADS_DIR_NAME);
    fs::create_dir_all(&downloads).map_err(write_error(&downloads))?;
    // The archive and what is in it, which is twice as large.
    let needed = size * 3 + size / 4;
    if let Some(free) = free_space(&downloads).filter(|free| *free < needed) {
        return Err(InstallError::NoSpace { needed, free });
    }
    let loaded = fetch(PRE_ALPHA, &downloads, Step::LoadData, cancel, &mut |now| {
        tell(Progress {
            overall: now.overall / 2,
            ..now
        });
    })?;
    // By its ending the archive is known for what it is.
    let archive = downloads.join(format!("{game}.zip"));
    crate::patient::rename(&loaded, &archive).map_err(write_error(&archive))?;
    let brought = bring(game, std::slice::from_ref(&archive), cancel, &mut |now| {
        tell(Progress {
            overall: 500 + now.overall / 2,
            ..now
        });
    });
    // Kept after a failure that another try may get past without loading
    // everything again.
    if brought.is_ok() {
        let _ = fs::remove_file(&archive);
    } else {
        let _ = crate::patient::rename(&archive, &loaded);
    }
    brought
}

/// Installs a game from the files the user chose.
pub fn bring(
    game: &str,
    files: &[PathBuf],
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<Brought, InstallError> {
    let not_possible = || InstallError::from(DiscError::NotPossible(game.to_owned()));
    if !(cfg!(windows) || wine::runs(game)) || files.is_empty() {
        return Err(not_possible());
    }
    let program = play::own_program(game).ok_or_else(not_possible)?;
    let target = play::own_place(game, &play::environment).ok_or(InstallError::NoPlace)?;
    // Wine comes first, and is there already the next time.
    let mut begin = 0;
    if wine::runs(game) {
        wine::set_up(game, cancel, &mut |now| {
            begin = 400;
            tell(Progress {
                overall: now.overall * begin / 1000,
                ..now
            });
        })?;
    }
    let tell = &mut |now: Progress| {
        tell(Progress {
            overall: begin + now.overall * (1000 - begin) / 1000,
            ..now
        });
    };
    if let [setup] = files {
        if has_ending(setup, &["exe"]) {
            if from_gog(game, setup, cancel, tell)? {
                return Ok(Brought::Game);
            }
            disc::start_setup(game, files)?;
            return Ok(Brought::Setup);
        }
    }
    let there = disc::find_setup(&discs_in(&target)).is_some();
    let brought = unpack(program, files, &target, cancel, tell)?;
    if let Unpacked::Discs { setup, unread, .. } = brought {
        let waiting = there && disc::setup_is_open(game);
        if !waiting
            && (from_discs(game, &target, cancel, tell)?
                || from_package(game, program, &target, cancel)?)
        {
            return Ok(Brought::Game);
        }
        // A setup that asked for this disc goes on by itself.
        if !waiting {
            let start: Vec<PathBuf> = setup.into_iter().chain(unread).collect();
            disc::start_setup(game, &start)?;
        }
        return Ok(Brought::Setup);
    }
    Ok(Brought::Game)
}

/// Installs a game from a setup of GOG, if it is one Deck16 can read, and
/// there where that setup would put it. Answers whether the game is in place.
fn from_gog(
    game: &str,
    setup: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<bool, InstallError> {
    let Some(found) = gog::open(setup) else {
        return Ok(false);
    };
    // Only what is surely this game: the setup's folder follows its name.
    let Some(folder) = (game == "unreal2" && found.name.starts_with("Unreal 2"))
        .then_some("Unreal 2 - The Awakening")
    else {
        return Ok(false);
    };
    let target = if wine::runs(game) {
        let drive = wine::drive(game, &play::environment).ok_or(InstallError::NoPlace)?;
        drive.join(gog::GAMES).join(folder)
    } else {
        play::own_place(game, &play::environment).ok_or(InstallError::NoPlace)?
    };
    // What was kept of an earlier one was once noted in the half with the
    // program only.
    if target.join("singleplayer").join(KEPT).is_file() {
        let _ = fs::write(target.join(KEPT), "");
    }
    put_together(&target, found.size(), tell, &mut |into, tell| {
        found.unpack(into, cancel, tell)
    })?;
    // The multiplayer of the game looks for itself there.
    let part = target.join("multiplayer");
    if part.is_dir() {
        let values = [
            ("Folder", wine::windows_path(&part)),
            ("Version", "5228".into()),
        ];
        wine::note(game, &app_key("U2XMP"), &values)?;
    }
    Ok(true)
}

/// Installs Unreal Tournament 2003 from its discs, if all of them are there.
fn from_discs(
    game: &str,
    target: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<bool, InstallError> {
    let discs = (game == "ut2003").then(|| epic::open(&discs_in(target)));
    let Some(found) = discs.flatten() else {
        return Ok(false);
    };
    put_together(target, found.size(), tell, &mut |into, tell| {
        found.lay(into, cancel, tell)
    })?;
    let values = [
        ("Folder", wine::windows_path(target)),
        ("Version", found.version().unwrap_or("2107").into()),
    ];
    wine::note(game, &app_key("UT2003"), &values)?;
    let _ = fs::remove_dir_all(workshop(target));
    Ok(true)
}

/// Where the setups of those games note what they installed.
pub(crate) fn app_key(name: &str) -> String {
    format!("Unreal Technology\\Installed Apps\\{name}")
}

type Work<'a> = &'a mut dyn FnMut(&Path, &mut dyn FnMut(u64)) -> Result<(), InstallError>;

/// Lets `work` fill a folder beside `target`, and moves it there once it is
/// whole. What is half done never looks like the game.
fn put_together(
    target: &Path,
    size: u64,
    tell: &mut dyn FnMut(Progress),
    work: Work,
) -> Result<(), InstallError> {
    let folder = workshop(target).join("game");
    clear(&folder)?;
    let mut fill = || {
        if let Some(free) = free_space(&folder).filter(|free| *free < size) {
            return Err(InstallError::NoSpace { needed: size, free });
        }
        work(&folder, &mut |done| {
            tell(Progress {
                step: Step::Unpack,
                done,
                total: size,
                overall: (done.min(size) * 1000 / size.max(1)) as u32,
            });
        })?;
        // Goes only if it is empty.
        let _ = fs::remove_dir(target);
        if in_the_way(target, target) {
            return Err(InstallError::InTheWay(target.to_owned()));
        }
        move_into(&folder, target).map_err(write_error(target))?;
        crate::patch_trial::forget(target);
        Ok(())
    };
    let done = fill();
    let _ = fs::remove_dir_all(&folder);
    // Goes only if no discs are in it.
    let _ = fs::remove_dir(workshop(target));
    done
}

/// Puts the game into `target` from the Windows Installer package its setup
/// brings along, without that setup. Under Wine the setups of InstallShield
/// around a package hang for some games, Unreal Tournament 3 among them,
/// while the package itself unpacks. Answers whether the game is in place.
fn from_package(
    game: &str,
    program: &str,
    target: &Path,
    cancel: &Cancel,
) -> Result<bool, InstallError> {
    let discs = discs_in(target);
    let Some(package) = package_of(&discs) else {
        return Ok(false);
    };
    let unpacked = workshop(target).join("package");
    clear(&unpacked)?;
    let mut disc_size = 0;
    all_sizes(&discs, &mut disc_size);
    enough_space(&unpacked, disc_size)?;
    let worked = wine::unpack_package(game, &package, &unpacked, &play::environment, cancel)?;
    let mut found = Found::default();
    if worked {
        look(&unpacked, program, DEPTH, &mut found);
    }
    let Some(folder) = found.game else {
        let _ = fs::remove_dir_all(&unpacked);
        return Ok(false);
    };
    created_now(&folder);
    // Goes only if it is empty.
    let _ = fs::remove_dir(target);
    if in_the_way(target, target) {
        return Err(InstallError::InTheWay(target.to_owned()));
    }
    move_into(&folder, target).map_err(write_error(target))?;
    crate::patch_trial::forget(target);
    let _ = fs::remove_dir_all(workshop(target));
    Ok(true)
}

/// The Windows Installer gives every file the time of creation it had when
/// the disc was made. Removing the game goes by that time, and would take
/// all of it for the user's own.
#[cfg(windows)]
fn created_now(folder: &Path) {
    use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
    /// Enough for the times, and given for files that are read-only too.
    const WRITE_ATTRIBUTES: u32 = 0x0100;
    let times = fs::FileTimes::new().set_created(std::time::SystemTime::now());
    for file in crate::remove::files_in(folder) {
        let _ = fs::OpenOptions::new()
            .access_mode(WRITE_ATTRIBUTES)
            .open(file)
            .and_then(|file| file.set_times(times));
    }
}

#[cfg(not(windows))]
fn created_now(_: &Path) {}

/// The package a setup of InstallShield installs, as its Setup.ini names it.
fn package_of(disc: &Path) -> Option<PathBuf> {
    let settings = fs::read(disc::entry(disc, "setup.ini")?).ok()?;
    let text = match settings.as_slice() {
        [0xff, 0xfe, rest @ ..] => String::from_utf16_lossy(
            &rest
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect::<Vec<_>>(),
        ),
        _ => String::from_utf8_lossy(&settings).into_owned(),
    };
    let name = text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("PackageName")
            .then(|| value.trim().to_owned())
    })?;
    // Only a name in the same folder.
    if name.contains(['/', '\\']) || !has_ending(Path::new(&name), &["msi"]) {
        return None;
    }
    disc::entry(disc, &name)
}

/// Adds up the sizes of all files in a folder.
fn all_sizes(folder: &Path, total: &mut u64) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => all_sizes(&path, total),
            Ok(kind) if kind.is_file() => *total += entry.metadata().map_or(0, |file| file.len()),
            _ => {}
        }
    }
}

/// Where everything is unpacked. The discs in it stay while the setup reads
/// from them, and until the next start in case another one follows.
fn workshop(target: &Path) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    target.with_file_name(format!(".deck16-{name}"))
}

/// All discs of a game in one folder.
fn discs_in(target: &Path) -> PathBuf {
    workshop(target).join("disc")
}

/// Removes what was unpacked for a setup that has done its work.
pub fn tidy(game: &str) {
    if !(cfg!(windows) || wine::runs(game)) || disc::setup_is_open(game) {
        return;
    }
    if let Some(target) = play::own_place(game, &play::environment) {
        // Fails while an image is still inserted. Then next time.
        let _ = fs::remove_dir_all(workshop(&target));
    }
}

/// What was in the files the user brought.
#[derive(Debug, PartialEq, Eq)]
enum Unpacked {
    /// The whole game, now in its place.
    Game,
    Discs {
        setup: Option<PathBuf>,
        /// Images only Windows may be able to open.
        unread: Vec<PathBuf>,
    },
}

/// Unpacks everything, and puts the game into `target` if it is complete.
/// Otherwise the discs end up together in one folder.
fn unpack(
    program: &str,
    files: &[PathBuf],
    target: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<Unpacked, InstallError> {
    let todo: Vec<PathBuf> = files
        .iter()
        .filter(|file| file.is_dir() || is_archive(file) || has_ending(file, IMAGES))
        .cloned()
        .collect();
    if todo.is_empty() {
        return Err(DiscError::NotOpened(files[0].clone()).into());
    }
    let work = workshop(target).join("work");
    clear(&work)?;
    let done = unpack_into(program, todo, target, &work, cancel, tell);
    let _ = fs::remove_dir_all(&work);
    if matches!(done, Ok(Unpacked::Game)) {
        let _ = fs::remove_dir_all(workshop(target));
    }
    done
}

/// More than this no game unpacks to.
const LARGEST: u64 = 64 * 1024 * 1024 * 1024;

/// Archives in archives, and an image with whole sectors in the last one.
const ROUNDS: u32 = 3;

fn unpack_into(
    program: &str,
    files: Vec<PathBuf>,
    target: &Path,
    work: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<Unpacked, InstallError> {
    let asked = files[0].clone();
    // With the name of the archive it came in: "CD2.rar" may hold "U2.iso".
    let mut todo: Vec<(PathBuf, String)> = files
        .into_iter()
        .map(|file| (file, String::new()))
        .collect();
    let mut discs: Vec<Disc> = Vec::new();
    let mut unread = Vec::new();
    for round in 0..ROUNDS {
        let mut next = Vec::new();
        let size = |path: &PathBuf| match path.is_dir() {
            true => {
                let mut size = 0;
                all_sizes(path, &mut size);
                size
            }
            false => size_of(path),
        };
        let total: u64 = todo.iter().map(|(file, _)| size(file)).sum();
        enough_space(work, total)?;
        let mut before = 0;
        for (i, (file, outer)) in todo.iter().enumerate() {
            let folder = work.join(format!("{round}-{i}"));
            let mut watch = |read: u64| {
                let done = (before + read).min(total);
                let part = done as f64 / total.max(1) as f64;
                tell(Progress {
                    step: Step::Unpack,
                    done,
                    total,
                    overall: ((f64::from(round) + part) * 330.0) as u32,
                });
                cancel.check().is_ok()
            };
            // A disc Deck16 read from the drive. It stays for another try.
            if file.is_dir() {
                copy_folder(file, &folder, &mut 0, &mut watch)?;
                cancel.check()?;
                before += size(file);
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                discs.push(Disc::new(&[&name], folder));
                continue;
            }
            let image = has_ending(file, IMAGES);
            let plain = if is_raw(file) {
                let plain = folder.with_extension("iso");
                let mut read = 0;
                let written = strip_sectors(file, &plain, &mut |bytes| {
                    read += bytes;
                    watch(read)
                });
                cancel.check()?;
                written.map_err(write_error(&plain))?;
                plain
            } else {
                file.clone()
            };
            // The games of today are larger than any archive of old.
            let mut limits = ExtractLimits::default();
            limits.max_total_bytes = limits
                .max_total_bytes
                .max(size(file).saturating_mul(4))
                .min(LARGEST);
            let mut ours = |name: &str| !is_crack(name);
            let unpacked = extract_some(&plain, &folder, &limits, &mut ours, &mut watch);
            cancel.check()?;
            before += size(file);
            let name = file.file_stem().unwrap_or_default().to_string_lossy();
            if image {
                if unpacked.is_ok_and(|report| !report.files.is_empty()) {
                    discs.push(Disc::new(&[&name, outer], folder));
                } else {
                    // Windows can open some that are not for us, but it needs
                    // the file to stay.
                    unread.push(file.clone());
                }
                continue;
            }
            unpacked?;
            let mut found = Found::default();
            look(&folder, program, DEPTH, &mut found);
            if let Some(game) = found.game {
                // Goes only if it is empty.
                let _ = fs::remove_dir(target);
                if in_the_way(target, target) {
                    return Err(InstallError::InTheWay(target.to_owned()));
                }
                move_into(&game, target).map_err(write_error(target))?;
                crate::patch_trial::forget(target);
                return Ok(Unpacked::Game);
            }
            let inner = found.images.len() + found.archives.len();
            if inner == 0 || found.setup.is_some() {
                discs.extend(disc_folders(&folder).into_iter().map(|folder| {
                    let own = folder.file_name().unwrap_or_default().to_string_lossy();
                    Disc::new(&[&own, &name], folder.clone())
                }));
            } else {
                let inner = found.images.into_iter().chain(found.archives);
                next.extend(inner.map(|file| (file, name.to_string())));
            }
        }
        if next.is_empty() {
            break;
        }
        todo = next;
    }
    // What Windows is to open must not go with the rest.
    let together = discs_in(target);
    for image in &mut unread {
        if image.starts_with(work) {
            let name = image.file_name().unwrap_or_default().to_owned();
            let kept = workshop(target).join(name);
            crate::patient::rename_unpacked(&*image, &kept).map_err(write_error(&kept))?;
            *image = kept;
        }
    }
    discs.sort_by_key(|disc| !disc.first);
    for disc in &discs {
        if disc.later {
            if let Some(program) = disc::find_setup(&disc.folder) {
                fs::remove_file(&program).map_err(write_error(&program))?;
            }
        }
        merge(&disc.folder, &together, disc.first)?;
    }
    let setup = disc::find_setup(&together);
    if setup.is_none() && unread.is_empty() {
        return Err(DiscError::WithoutSetup(asked).into());
    }
    Ok(Unpacked::Discs { setup, unread })
}

/// Copies what Deck16 itself read from a disc. Where the disk can do that,
/// the copy takes neither time nor room.
fn copy_folder(
    from: &Path,
    to: &Path,
    done: &mut u64,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<(), InstallError> {
    fs::create_dir_all(to).map_err(write_error(to))?;
    for entry in fs::read_dir(from).map_err(write_error(from))?.flatten() {
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        if path.is_dir() {
            copy_folder(&path, &target, done, watch)?;
        } else {
            *done += fs::copy(&path, &target).map_err(write_error(&target))?;
        }
        if !watch(*done) {
            return Err(InstallError::Cancelled);
        }
    }
    Ok(())
}

fn enough_space(folder: &Path, total: u64) -> Result<(), InstallError> {
    if let Some(free) = free_space(folder) {
        let needed = total + total / 2;
        if free < needed {
            return Err(InstallError::NoSpace { needed, free });
        }
    }
    Ok(())
}

/// The files of one disc.
struct Disc {
    folder: PathBuf,
    /// The one with the setup.
    first: bool,
    /// Surely another one. Its setup.exe, if it has one, only starts the game
    /// or asks for the first disc.
    later: bool,
}

impl Disc {
    /// `names`: its own, then that of what it came in.
    fn new(names: &[&str], folder: PathBuf) -> Self {
        // Only the first disc has the table of contents of the cabinets.
        let first = if disc::entry(&folder, "data1.hdr").is_some() {
            Some(true)
        } else {
            names.iter().find_map(|name| is_first_disc(name))
        };
        Self {
            folder,
            first: first == Some(true),
            later: first == Some(false),
        }
    }
}

/// What the name of a disc says. Nothing if it names both or none.
fn is_first_disc(name: &str) -> Option<bool> {
    let name: String = name
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    let later = has(&["cd2", "disc2", "disk2", "cd3", "disc3", "disk3"]) || name.ends_with("play");
    match (has(&["cd1", "disc1", "disk1", "inst"]), later) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

/// The discs in an archive that has their files and no images: one, or a
/// folder for each.
fn disc_folders(folder: &Path) -> Vec<PathBuf> {
    let mut folder = folder.to_owned();
    for _ in 0..DEPTH {
        let Ok(entries) = fs::read_dir(&folder) else {
            break;
        };
        let mut entries: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        entries.sort();
        match entries.as_slice() {
            [only] if only.is_dir() => folder = only.clone(),
            several
                if several.iter().all(|path| path.is_dir())
                    && several.iter().any(|path| disc::find_setup(path).is_some()) =>
            {
                return entries;
            }
            _ => break,
        }
    }
    vec![folder]
}

/// Moves everything into `to`. What is there already stays, unless `replace`.
fn merge(from: &Path, to: &Path, replace: bool) -> Result<(), InstallError> {
    fs::create_dir_all(to).map_err(write_error(to))?;
    for entry in fs::read_dir(from).map_err(write_error(from))?.flatten() {
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        if path.is_dir() {
            merge(&path, &target, replace)?;
        } else if replace || !target.exists() {
            let laid = match target.exists() {
                true => crate::patient::rename(&path, &target),
                false => crate::patient::rename_unpacked(&path, &target),
            };
            if let Err(error) = laid {
                // A running setup holds its files. They are the same ones.
                if !target.exists() {
                    return Err(write_error(&target)(error));
                }
            }
        }
    }
    Ok(())
}

/// Unpacks all archives of one round, each into a folder of its own.
fn extract_round(
    round: u32,
    archives: &[PathBuf],
    workshop: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    let size = |path: &PathBuf| size_of(path);
    let total: u64 = archives.iter().map(size).sum();
    enough_space(workshop, total)?;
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
        let limits = ExtractLimits::default();
        let mut ours = |name: &str| !is_crack(name);
        let unpacked = extract_some(archive, &folder, &limits, &mut ours, &mut watch);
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
) -> Result<Vec<String>, InstallError> {
    let none = || InstallError::NoTextures(files.first().cloned().unwrap_or_default());
    let mut todo: Vec<PathBuf> = files
        .iter()
        .filter(|file| is_archive(file))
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
            let laid = lay_textures(&workshop, folder)?;
            if !laid.is_empty() {
                return Ok(laid);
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

fn clear(folder: &Path) -> Result<(), InstallError> {
    if folder.symlink_metadata().is_ok() {
        fs::remove_dir_all(folder).map_err(write_error(folder))?;
    }
    fs::create_dir_all(folder).map_err(write_error(folder))
}

/// An archive, or the first part of one that comes in several.
fn is_archive(path: &Path) -> bool {
    has_ending(path, ARCHIVES) && !is_later_volume(path)
}

/// The size of a file, with all further parts of an archive.
fn size_of(path: &Path) -> u64 {
    volumes(path)
        .iter()
        .map(|part| fs::metadata(part).map_or(0, |file| file.len()))
        .sum()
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
    // A disc may have the program too, but not all that belongs to it.
    let disc = disc::entry(folder, "autorun.inf").is_some();
    if found.game.is_none()
        && !disc
        && play::is_copy(folder, program)
        && play::copy_is_complete(folder, program)
    {
        found.game = Some(folder.to_owned());
    }
    for path in entries.iter().filter(|path| path.is_file()) {
        let is_setup = path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("setup.exe"));
        if is_setup && found.setup.is_none() {
            found.setup = Some(path.clone());
        } else if is_archive(path) {
            found.archives.push(path.clone());
        } else if has_ending(path, IMAGES) && disc_size(path) {
            found.images.push(path.clone());
        }
    }
    if depth > 0 {
        let ours =
            |path: &&PathBuf| !is_crack(&path.file_name().unwrap_or_default().to_string_lossy());
        for path in entries.iter().filter(|path| path.is_dir()).filter(ours) {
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

/// Keeps the data of every sector, which makes a plain ISO.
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
    fn the_package_is_the_one_setup_ini_names() {
        let dir = tempfile::tempdir().unwrap();
        let disc = dir.path();
        assert_eq!(package_of(disc), None);
        put(&disc.join("Unreal Tournament 3.msi"), b"");
        put(
            &disc.join("Setup.ini"),
            b"[Startup]\r\nScriptDriven=1\r\nPackageName=Unreal Tournament 3.msi\r\n",
        );
        assert_eq!(package_of(disc), Some(disc.join("Unreal Tournament 3.msi")));
        // The same, as Windows writes it at times.
        let wide: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain(
                "PackageName = Unreal Tournament 3.msi"
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes),
            )
            .collect();
        put(&disc.join("Setup.ini"), &wide);
        assert_eq!(package_of(disc), Some(disc.join("Unreal Tournament 3.msi")));
        // Nothing outside the disc, and only packages.
        for name in ["..\\other.msi", "setup.exe", "missing.msi"] {
            put(
                &disc.join("Setup.ini"),
                format!("PackageName={name}").as_bytes(),
            );
            assert_eq!(package_of(disc), None, "{name}");
        }
    }

    #[test]
    fn names_tell_the_game() {
        let game = |name: &str| recognize(&[PathBuf::from("/d").join(name)]);
        for name in [
            "Unreal 2.rar",
            "Unreal.II.The.Awakening.7z",
            "UNREAL2_CD1.iso",
            "setup_unreal_2_-_the_awakening_special_edition_v2001_(19575).exe",
            "Unreal 2 v2001.exe",
        ] {
            assert_eq!(game(name), Some("unreal2"), "{name}");
        }
        for name in ["UT2003.zip", "Unreal Tournament 2003 (Disc 1).iso"] {
            assert_eq!(game(name), Some("ut2003"), "{name}");
        }
        for name in [
            "UT2004.iso",
            "Unreal 2004.iso",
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
    fn a_crack_on_a_disc_never_leaves_it() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("UT2003_CD1.iso");
        fs::write(&image, crate::extract::iso::tests::image(true)).unwrap();
        let target = dir.path().join("Games/UT2003");
        let cancel = Cancel::default();
        let unpacked = unpack("UT2003.exe", &[image], &target, &cancel, &mut |_| {}).unwrap();
        let discs = discs_in(&target);
        let setup = disc::entry(&discs, "setup.exe");
        assert!(setup.is_some());
        assert_eq!(
            unpacked,
            Unpacked::Discs {
                setup,
                unread: Vec::new()
            }
        );
        assert_eq!(
            fs::read(discs.join("System/UT2003.exe")).unwrap(),
            b"original"
        );
        assert!(disc::entry(&discs, "crack").is_none() && !discs.join("Crack").exists());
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
        assert!(is_raw(&image));
        let iso = dir.path().join("plain.iso");
        strip_sectors(&image, &iso, &mut |_| true).unwrap();
        assert!(!is_raw(&iso));
        let bytes = fs::read(&iso).unwrap();
        assert_eq!(bytes, [vec![b'a'; DATA], vec![b'b'; DATA]].concat());
    }

    /// Packs a folder with the tar of the system. Only the one of macOS and
    /// Windows can make these kinds.
    fn pack(folder: &Path, archive: &Path, kind: &str) -> bool {
        fs::create_dir_all(archive.parent().unwrap()).unwrap();
        std::process::Command::new("tar")
            .args(["--format", kind, "-cf"])
            .arg(archive)
            .arg("-C")
            .arg(folder)
            .arg(".")
            .status()
            .is_ok_and(|status| status.success())
    }

    #[test]
    fn all_discs_come_together_whatever_they_are_in() {
        let dir = tempfile::tempdir().unwrap();
        let at = |path: &str| dir.path().join(path);
        put(&at("cd1/Setup.exe"), b"installs");
        put(&at("cd1/data1.hdr"), b"table");
        put(&at("cd1/data1.cab"), b"one");
        put(&at("cd2/setup.exe"), b"only plays");
        put(&at("cd2/data2.cab"), b"two");
        // Large enough for a disc.
        put(&at("cd2/big.dat"), &vec![7; 51 * 1024 * 1024]);
        let (inst, play) = (at("Unreal 2 Inst.iso"), at("packed/U2.iso"));
        let rar = at("CD2 Unreal 2 Play.zip");
        let loose = at("CD2 loose.7z");
        if !(pack(&at("cd1"), &inst, "iso9660")
            && pack(&at("cd2"), &play, "iso9660")
            && pack(&at("packed"), &rar, "zip")
            && pack(&at("cd2"), &loose, "7zip"))
        {
            return;
        }
        let target = at("Games/Unreal2");
        let bring =
            |files: &[PathBuf]| unpack("Unreal2", files, &target, &Cancel::default(), &mut |_| ());
        let check = |brought: Unpacked| {
            let Unpacked::Discs { setup, unread } = brought else {
                panic!("that is no whole game");
            };
            assert!(unread.is_empty());
            assert_eq!(fs::read(setup.unwrap()).unwrap(), b"installs");
            for (name, text) in [("data1.cab", "one"), ("data2.cab", "two")] {
                let found = disc::entry(&discs_in(&target), name).expect(name);
                assert_eq!(fs::read_to_string(found).unwrap(), text);
            }
            assert!(!workshop(&target).join("work").exists());
            fs::remove_dir_all(workshop(&target)).unwrap();
        };
        // Together, in any order.
        check(bring(&[rar.clone(), inst.clone()]).unwrap());
        check(bring(&[inst.clone(), loose]).unwrap());
        // One after the other: the first one is remembered.
        let missing = bring(std::slice::from_ref(&rar)).unwrap_err();
        assert_eq!(missing.code(), "disc-without-setup");
        check(bring(std::slice::from_ref(&inst)).unwrap());
        // An image nobody but Windows may understand is left to it.
        let odd = at("odd.iso");
        put(&odd, b"nothing we know");
        let left = bring(std::slice::from_ref(&odd)).unwrap();
        let unread = vec![odd];
        assert_eq!(
            left,
            Unpacked::Discs {
                setup: None,
                unread
            }
        );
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
        assert_eq!(bring(archive).unwrap(), ["Ancient.utx"]);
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
        let brought = unpack("UT2003", &files, &target, &Cancel::default(), &mut |_| {
            steps += 1;
        })
        .unwrap();
        assert_eq!(brought, Unpacked::Game);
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

    /// The whole way with files of one's own, in a home of its own:
    /// `HOME=<empty folder> DECK16_GOG_SETUP=<setup> DECK16_DISCS=<unpacked>`.
    #[test]
    #[ignore = "needs a setup of GOG, the discs, and fetches Wine"]
    fn both_games_are_installed_without_a_window() {
        let cancel = Cancel::default();
        let mut steps = 0;
        let mut tell = |_: Progress| steps += 1;
        if let Some(setup) = std::env::var_os("DECK16_GOG_SETUP") {
            wine::set_up("unreal2", &cancel, &mut |_| {}).unwrap();
            assert!(from_gog("unreal2", Path::new(&setup), &cancel, &mut tell).unwrap());
        }
        if let Some(discs) = std::env::var_os("DECK16_DISCS") {
            wine::set_up("ut2003", &cancel, &mut |_| {}).unwrap();
            let target = play::own_place("ut2003", &play::environment).unwrap();
            merge(Path::new(&discs), &discs_in(&target), false).unwrap();
            assert!(from_discs("ut2003", &target, &cancel, &mut tell).unwrap());
            assert!(!workshop(&target).exists());
            let env = play::environment;
            let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
            let place = play::own_place("ut2003", &env).unwrap();
            let executable = place.join("System/UT2003.exe");
            assert!(executable.exists());
            let place = play::Place {
                install_dir: place.clone(),
                data_dir: place,
                executable,
                settings: None,
            };
            assert!(crate::cdkey::missing("ut2003", &place));
            // Not a key, only written like one.
            assert!(crate::cdkey::set("ut2003", &place, "AAAAA-BBBBB-CCCCC-DDDDD").unwrap());
            assert!(!crate::cdkey::missing("ut2003", &place));
            let data = home.join("Library/Application Support/Deck16");
            assert!(crate::online::set_up("ut2003", &place, &data, &cancel).unwrap());
        }
        assert!(steps > 100);
    }
}
