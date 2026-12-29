// SPDX-License-Identifier: GPL-3.0-only

//! Windows games on a Mac or on Linux, with Wine.
//!
//! For the games that only ever came out for Windows. Wine is fetched from
//! the place WineHQ itself names for macOS, or for Linux from the one most
//! launchers take it from, and what that file must be is fixed here. It is ours alone: a copy of Wine or CrossOver the user has is
//! neither used nor touched. Every game gets a Windows folder of its own, so
//! that one cannot spoil another, and its program does not see the user's
//! home directory as its own.
//!
//! [`crate::play`] finds the games in these folders, and whatever starts a
//! program asks [`command`] how.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use crate::emulator::port::Port;
use crate::install::common::{can_translate, fetch, fetch_from, write_error, Scratch, Turn};
use crate::install::{Cancel, InstallError, Progress, Step, DOWNLOADS_DIR_NAME};
use crate::paths::data_dir_for;
use crate::platform::{Arch, Os};
use crate::play::{self, Env};
use crate::versions;

const VERSION: &str = "11.0";

/// Whether games for Windows are played with Wine on this system.
pub(crate) const HERE: bool = cfg!(any(
    target_os = "macos",
    all(target_os = "linux", target_arch = "x86_64")
));

/// A Wine that is fetched, and what that file must be.
struct Build {
    /// The name under which its versions are kept.
    id: &'static str,
    name: &'static str,
    /// With the version of what was added to it. Each has a folder of its
    /// own, so the one before can stay.
    version: &'static str,
    /// Its folder beside the Windows folders.
    folder: &'static str,
    file: (u64, &'static str, &'static str),
    program: &'static str,
    /// The libraries it needs, if they come apart from it: the file, and the
    /// folder in it.
    libraries: Option<((u64, &'static str, &'static str), &'static str)>,
}

/// For the games that draw with Direct3D 9 or older, which Wine does itself.
const PLAIN: Build = Build {
    id: "wine",
    name: "Wine",
    version: VERSION,
    folder: "wine-11.0",
    file: (
        185_303_032,
        "b50dc50ec7f41d58b115a6b685d4d1315ba3c797bd3aa0f49213f2703cb82388",
        "https://github.com/Gcenx/macOS_Wine_builds/releases/download/11.0_1/wine-stable-11.0_1-macos-x64.tar.xz",
    ),
    program: "Wine Stable.app/Contents/Resources/wine/bin/wine",
    libraries: None,
};

/// For the games that draw with Direct3D 11. On a Mac that goes through
/// Metal, with DXMT, and DXMT needs a Wine whose Mac driver lets it at the
/// window. The one built from the sources CodeWeavers publish does, and
/// DXMT's makers name it.
const METAL: Build = Build {
    id: "wine-metal",
    name: "Wine + DXMT",
    version: "24.0.7 + DXMT 0.81",
    folder: "wine-metal-24.0.7",
    file: (
        172_348_356,
        "203f9e9fd6c2cc77e6525d798a434ced326145db34a356355e05659d3445fd1c",
        "https://github.com/Sikarugir-App/Engines/releases/download/v1.0/WS12WineCX24.0.7_7.tar.xz",
    ),
    program: "wswine.bundle/bin/wine",
    libraries: Some((
        (
            103_184_164,
            "39f8d3ee1bfbb6f106cddef7a6106159b49d4ac5427e7f138f1284e7091a81f5",
            "https://github.com/Sikarugir-App/Wrapper/releases/download/v1.0/Template-1.0.31.tar.xz",
        ),
        "Template-1.0.31.app/Contents/Frameworks",
    )),
};

/// For the games whose own programs are too much for the way through Apple's
/// translator: Mach9, a Wine made for Apple's chips, with Direct3D on Metal.
/// Unreal Tournament 2003 draws ten times as many pictures with it, and the
/// third one five times as many. That of 2014 gains less, but it is what
/// keeps it above 60 in the open. The port of the second Championship draws
/// 60 in a fight with it, where it fell below 30 without, and that of the
/// first one 60 to 90 instead of 45 to 55.
/// This is the last one for macOS 26; later ones need macOS 27.
const QUICK: Build = Build {
    id: "wine-quick",
    name: "Mach9 (Wine)",
    version: "0.4.0 + mtld3d 0.19.1",
    folder: "wine-mach9-0.4.0",
    file: (
        131_698_496,
        "3b81aac9b93d5652872673b400769ec525f3bc2f1f7e2ec82c9f851d0a0db05d",
        "https://github.com/athei/mach9/releases/download/v0.4.0/wine-v0.4.0-macos-arm64.tar.xz",
    ),
    program: "wine/bin/wine",
    libraries: None,
};
const QUICK_GAMES: [&str; 6] = ["uc", "uc2", "unreal2", "ut2003", "ut3", "ut4"];
/// The macOS that Mach9 and what it draws with need at least.
const QUICK_FROM: (u32, u32) = (26, 4);

/// Direct3D 8 and 9 on Metal, newer than the one in that Mach9.
const MTLD3D: (u64, &str, &str) = (
    2_322_796,
    "2fba6cc8849ae568341da6a8887352857026cd0608b3468d78cf1e8b51d196f5",
    "https://github.com/athei/mtld3d/releases/download/v0.19.1/mtld3d.tar.xz",
);
const MTLD3D_VERSION: &str = "v0.19.1";
/// Written into a Mach9 that has it.
const MTLD3D_READY: &str = "deck16-mtld3d";

/// For all of them on Linux: Wine as it is, with Direct3D 8 to 11 on Vulkan
/// by DXVK. It needs nothing of the 32-bit parts a system may not have.
const LINUX: Build = Build {
    id: "wine-linux",
    name: "Wine + DXVK",
    version: "11.0 + DXVK 3.2.1",
    folder: "wine-linux-11.0",
    file: (
        73_144_724,
        "39574efa1132c3ca0d5c77dd2eddbe4a49cca0d6cc2c290ff4924493a1c40314",
        "https://github.com/Kron4ek/Wine-Builds/releases/download/11.0/wine-11.0-amd64-wow64.tar.xz",
    ),
    program: "wine-11.0-amd64-wow64/bin/wine",
    libraries: None,
};

/// Direct3D 8 to 11 on Vulkan.
const DXVK: (u64, &str, &str) = (
    18_671_440,
    "18798917339c189a6b310f7f72a52fb85bbffc3b2c947b7934b5d271e522405c",
    "https://github.com/doitsujin/dxvk/releases/download/v3.2.1/dxvk-3.2.1.tar.gz",
);
const DXVK_VERSION: &str = "3.2.1";
/// Written into a Wine and a Windows folder that have DXVK.
const DXVK_READY: &str = "deck16-dxvk";
/// Where it lies in that Wine.
const DXVK_FOLDER: &str = "dxvk";
const DXVK_PARTS: [&str; 5] = ["d3d8", "d3d9", "d3d10core", "d3d11", "dxgi"];

/// Copies of fetched files that Deck16's own project keeps, by checksum, for
/// the day their makers take them down. Asked after the place of the maker.
const KEPT_COPIES: &[(&str, &str)] = &[];

/// The places a file is fetched from, best first.
fn places<'a>(file: &(u64, &'a str, &'a str)) -> Vec<&'a str> {
    let kept = KEPT_COPIES.iter().filter(|(sha256, _)| *sha256 == file.1);
    std::iter::once(file.2)
        .chain(kept.map(|(_, url)| *url))
        .collect()
}

const BUILDS: &[&Build] = if cfg!(target_os = "linux") {
    &[&LINUX]
} else {
    &[&PLAIN, &METAL, &QUICK]
};

/// Where the libraries of a Wine lie that come apart from it.
const LIBRARIES: &str = "Frameworks";

/// Direct3D 11 on Metal.
const DXMT: (u64, &str, &str) = (
    35_092_578,
    "476e59eccd974c3dc74510ea8a9d8d923684414ff1a67c3c76d919cc05eccbe3",
    "https://github.com/3Shain/dxmt/releases/download/v0.81/dxmt-v0.81.tar.gz",
);
const DXMT_VERSION: &str = "v0.81";
/// Written into a Wine and a Windows folder that have DXMT.
const DXMT_READY: &str = "deck16-dxmt";

/// A file of others that Deck16 never ships. It is taken from this machine
/// if it lies here already, else fetched from its maker, else from mirrors
/// that keep the very same file; and once here it stays in Deck16's folder.
struct Borrowed {
    /// Its name in Windows.
    name: &'static str,
    /// The checksums the file itself may have: the one in the archive, and
    /// others of the same maker that work as well.
    accepted: &'static [&'static str],
    /// The archive it is in: size, checksum and the places, best first.
    archive: (u64, &'static str, &'static [&'static str]),
    /// Its name in the archive.
    inside: &'static str,
}

/// Microsoft's compiler for the shaders of Direct3D, out of the Windows SDK,
/// where winetricks gets it too. Wine's own makes the picture of games that
/// ports built for Windows noisy and too bright.
const SHADER_COMPILER: Borrowed = Borrowed {
    name: "d3dcompiler_47.dll",
    accepted: &[
        "e994847e01a6f1e4cbdc5a864616ac262f67ee4f14db194984661a8d927ab7f4",
        // A later one, which Unreal Tournament 4 brings along.
        "9a51c58fdd256d77cccab99b12b4c7110aa6610f1493002f293c699ed2c25822",
    ],
    archive: (
        1_776_364,
        "f736e161547095bb8d98c636b85fdfeb4070fefeee3c3745db3ce88f6eb1d9de",
        &[
            "https://download.microsoft.com/download/B/0/C/B0C80BA3-8AD6-4958-810B-6882485230B5/standalonesdk/Installers/61d57a7a82309cd161a854a6f4619e52.cab",
            "https://web.archive.org/web/20260401102448id_/https://download.microsoft.com/download/B/0/C/B0C80BA3-8AD6-4958-810B-6882485230B5/standalonesdk/Installers/61d57a7a82309cd161a854a6f4619e52.cab",
        ],
    ),
    inside: "fil3585cb2ea5db13cc0838f8d06b5c9679",
};
/// In the folder for Wine, where borrowed files stay.
const BORROWED: &str = "borrowed";

/// Every file that is fetched for Wine, with the name of what it is and the
/// system it is for. Those for the other systems too, so that they are known
/// when they come along.
pub(crate) fn files() -> Vec<(&'static str, Os, (u64, &'static str, &'static str))> {
    let (size, sha256, urls) = SHADER_COMPILER.archive;
    let (mac, linux) = (Os::Macos, Os::Linux);
    // Windows has one of its own.
    let either = if HERE { Os::current() } else { mac };
    let mut files = vec![
        ("Microsoft", either, (size, sha256, urls[0])),
        ("DXMT", mac, DXMT),
        ("mtld3d", mac, MTLD3D),
        ("DXVK", linux, DXVK),
        ("Mach9", mac, QUICK.file),
        ("Wine", linux, LINUX.file),
    ];
    for build in [PLAIN, METAL] {
        files.push(("Wine", mac, build.file));
        files.extend(build.libraries.map(|(file, _)| ("Wine", mac, file)));
    }
    files
}

/// Whether this Mac can run Mach9.
pub(crate) fn is_quick_mac() -> bool {
    static IS: OnceLock<bool> = OnceLock::new();
    let version = || {
        let mut ask = Command::new("/usr/bin/sw_vers");
        let answer = ask.arg("-productVersion").output().ok()?;
        numbers(&String::from_utf8_lossy(&answer.stdout))
    };
    *IS.get_or_init(|| {
        cfg!(target_os = "macos")
            && Arch::current() == Arch::Arm64
            && version().is_some_and(|here| here >= QUICK_FROM)
    })
}

/// The first two numbers of a version.
fn numbers(version: &str) -> Option<(u32, u32)> {
    let mut parts = version.trim().split('.').map(str::parse);
    let first = parts.next()?.ok()?;
    Some((first, parts.next().and_then(Result::ok).unwrap_or(0)))
}

/// The Wine a game should run with, by the name of its Windows folder.
fn wanted(root: &Path, game: &str) -> &'static Build {
    let stays = || {
        root.parent()
            .is_some_and(|data_dir| versions::is_on_reserve(data_dir, QUICK.id, QUICK.version))
    };
    if QUICK_GAMES.contains(&game) && is_quick_mac() && !stays() {
        &QUICK
    } else {
        translated(game)
    }
}

/// The Wine of a game that runs through Apple's translator.
fn translated(game: &str) -> &'static Build {
    if cfg!(target_os = "linux") {
        return &LINUX;
    }
    match game == "ut4" || Port::known(game).is_some() {
        true => &METAL,
        false => &PLAIN,
    }
}

/// The Wine a Windows folder was made by. Each makes the programs and
/// libraries in it for its own kind of chip, so no other can run it; see
/// [`move_over`].
fn build_of(prefix: &Path) -> &'static Build {
    let name = prefix.file_name().unwrap_or_default().to_string_lossy();
    match fs::read(prefix.join(READY)) {
        Ok(made_by) if made_by == QUICK_MADE.as_bytes() => &QUICK,
        Ok(_) => translated(&name),
        Err(_) => wanted(prefix.parent().unwrap_or(prefix), &name),
    }
}

/// In Deck16's data directory.
const DIR_NAME: &str = "windows";
/// One Wine is fetched and unpacked at a time: they share a working folder.
const TURN: &str = "wine";
const DRIVE: &str = "drive_c";
/// There while programs get every pixel of the screen.
const SHARP: &str = "deck16-sharp";
/// There once controllers look like those of an Xbox.
const PADS: &str = "deck16-pads";
/// There once no film is shown in the wrong colours.
const FILMS: &str = "deck16-films";
/// There once a game cannot set the screens to anything.
const MODES: &str = "deck16-modes";
/// There once a Windows folder has fonts of the names programs ask for.
#[cfg(target_os = "linux")]
const FONTS: &str = "deck16-fonts";
/// Written when a Windows folder is complete.
const READY: &str = "deck16-ready";
/// What is written into it if Mach9 made the folder.
const QUICK_MADE: &str = "mach9";
/// A Windows folder that is being made to take the place of another, and
/// the one it took the place of, until that is cleared away.
const COMING: &str = ".coming-";
const BEFORE: &str = ".before-";
/// What a Windows folder needs on the disk, and Wine itself.
const SPACE: u64 = 1_600 * 1024 * 1024;

/// No entries in menus, and no offers to fetch .NET or a browser.
const QUIET: &str = "winemenubuilder.exe,mscoree,mshtml=";

/// Whether a game is played this way here.
pub fn runs(game: &str) -> bool {
    HERE && (play::own_program(game).is_some() || Port::known(game).is_some())
}

fn root(env: Env) -> Option<PathBuf> {
    Some(data_dir_for(Os::current(), env).ok()?.path.join(DIR_NAME))
}

/// The Windows folder of a game, in a data directory of Deck16.
pub(crate) fn folder_in(data_dir: &Path, game: &str) -> PathBuf {
    data_dir.join(DIR_NAME).join(game)
}

/// The drive C: of a game.
pub(crate) fn drive(game: &str, env: Env) -> Option<PathBuf> {
    Some(root(env)?.join(game).join(DRIVE))
}

fn is_hidden(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().starts_with('.')
}

/// The folders on all drives in which a game may have been installed.
pub(crate) fn folders(env: Env) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let prefixes = root(env).and_then(|root| fs::read_dir(root).ok());
    for prefix in prefixes.into_iter().flatten().flatten() {
        if is_hidden(&prefix.file_name()) {
            continue;
        }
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

/// A Wine goes with the last game that needed it.
pub(crate) fn tidy(env: Env) {
    let Some(root) = root(env) else {
        return;
    };
    let games: Vec<_> = fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|game| !is_hidden(&game.file_name()))
        .map(|game| game.path())
        .filter(|game| game.join(DRIVE).is_dir())
        .collect();
    for wine in BUILDS {
        let in_use = |game: &PathBuf| {
            let name = game.file_name().unwrap_or_default().to_string_lossy();
            std::ptr::eq(build_of(game), *wine)
                // The choice against it is remembered with it.
                || (std::ptr::eq(*wine, &QUICK) && QUICK_GAMES.contains(&&*name))
        };
        if !games.iter().any(in_use) {
            let _ = fs::remove_dir_all(root.join(wine.folder));
            // The one before it has nobody left to go back for either.
            if let Some(data_dir) = root.parent() {
                versions::forget(data_dir, wine.id);
            }
        }
    }
}

/// The Wine a Windows folder is run with: its folder and the program in it.
/// That is the version this Deck16 wants, the one before it while that has
/// not been fetched, or the one the user went back to.
fn place(root: &Path, build: &Build) -> (PathBuf, String) {
    let wanted = root.join(build.folder);
    let Some(data_dir) = root.parent() else {
        return (wanted, build.program.to_owned());
    };
    if is_whole(&wanted, build) {
        // Also the ones that were there before versions were kept.
        versions::note(data_dir, build.id, build.version, &wanted, build.program);
    }
    versions::place(data_dir, build.id, build.version).unwrap_or((wanted, build.program.to_owned()))
}

/// The Wine a game still has to fetch before it runs here, by its name, and
/// the room that takes. Nothing where the game needs none or it is there.
pub(crate) fn to_fetch(game: &str, env: Env) -> Option<(String, u64)> {
    if !runs(game) {
        return None;
    }
    let root = root(env)?;
    let build = wanted(&root, game);
    (!is_whole(&root.join(build.folder), build))
        .then(|| (format!("{} {}", build.name, build.version), SPACE))
}

fn is_whole(folder: &Path, build: &Build) -> bool {
    is_unpacked(folder, build)
        && match build.id {
            id if id == METAL.id => folder.join(DXMT_READY).is_file(),
            id if id == QUICK.id => folder.join(MTLD3D_READY).is_file(),
            id if id == LINUX.id => folder.join(DXVK_READY).is_file(),
            _ => true,
        }
}

/// Without what is added to it.
fn is_unpacked(folder: &Path, build: &Build) -> bool {
    folder.join(build.program).is_file()
        && (build.libraries.is_none() || folder.join(LIBRARIES).is_dir())
}

/// Fetches a Wine with all that is added to it, unless it is there.
fn bring_wine(
    build: &Build,
    target: &Path,
    downloads: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    if !is_unpacked(target, build) {
        fetch_wine(build, target, downloads, cancel, tell)?;
    }
    if is_whole(target, build) {
        Ok(())
    } else if build.id == METAL.id {
        add_metal(target, downloads, cancel)
    } else if build.id == LINUX.id {
        add_dxvk(target, downloads, cancel)
    } else {
        add_mtld3d(target, downloads, cancel)
    }
}

/// The Wines games on this Mac run with, as this Deck16 wants them.
pub(crate) fn components(data_dir: &Path) -> Vec<versions::Component> {
    if !HERE {
        return Vec::new();
    }
    let root = data_dir.join(DIR_NAME);
    let component = |build: &Build| versions::Component {
        id: build.id.to_owned(),
        name: build.name.to_owned(),
        newest: build.version.to_owned(),
        folder: root.join(build.folder),
        program: build.program.to_owned(),
        // The Wine of the other games runs these as well, only slower.
        reserve: (build.id == QUICK.id).then(|| format!("{} {}", PLAIN.name, PLAIN.version)),
    };
    BUILDS.iter().copied().map(component).collect()
}

/// The name under which the versions of the Wine are kept that a game has.
pub(crate) fn component_of(data_dir: &Path, game: &str) -> Option<String> {
    runs(game).then(|| build_of(&folder_in(data_dir, game)).id.to_owned())
}

/// Fetches the Wine this Deck16 wants, for games that have an older one.
pub(crate) fn update(id: &str, cancel: &Cancel) -> Result<(), InstallError> {
    let not_possible = || InstallError::NotPossible(id.to_owned());
    let build = BUILDS.iter().copied().find(|build| build.id == id);
    let build = build.ok_or_else(not_possible)?;
    let root = root(&play::environment).ok_or(InstallError::NoPlace)?;
    let downloads = root.with_file_name(DOWNLOADS_DIR_NAME);
    let target = root.join(build.folder);
    let _turn = Turn::wait(TURN, cancel)?;
    bring_wine(build, &target, &downloads, cancel, &mut |_| {})?;
    let data_dir = root.parent().ok_or(InstallError::NoPlace)?;
    versions::note(data_dir, build.id, build.version, &target, build.program);
    Ok(())
}

/// Whether a program needs Wine: it is in one of our Windows folders.
pub(crate) fn needed(program: &Path) -> bool {
    HERE && prefix_of(program).is_some()
}

/// The screen the next game opens on has one pixel for every point.
static COARSE: AtomicBool = AtomicBool::new(false);

/// Tells what the screen is like that the next game opens on. On a sharp
/// one, with two pixels for every point, the game gets every pixel. On any
/// other that would be four times the work for a picture that is made
/// smaller again before it is shown.
///
/// Wine counts the same way on all screens of a Mac: two pixels for every
/// point when it is told so, one when not, and from the upper left corner
/// of the main screen. A screen's size and place in its own pixels are
/// therefore what a game on it has to be given, as long as Wine is told
/// here what kind of screen that is.
pub fn screen_is_sharp(sharp: bool) {
    COARSE.store(!sharp, Ordering::Relaxed);
}

/// The next game shows its pictures a second in a corner.
static COUNTED: AtomicBool = AtomicBool::new(false);

/// Tells whether the next game shows how many pictures a second it draws.
/// macOS does it by itself for everything drawn with Metal.
pub fn show_pictures(shown: bool) {
    COUNTED.store(shown, Ordering::Relaxed);
}

/// Passes that on to a game, whether Wine runs it or the Mac itself.
pub fn count_pictures(command: &mut Command) {
    if !COUNTED.load(Ordering::Relaxed) {
        return;
    }
    if cfg!(target_os = "macos") {
        command.env("MTL_HUD_ENABLED", "1");
        command.env("MTL_HUD_ELEMENTS", "fps");
    } else if cfg!(target_os = "linux") {
        // Heard by what draws the games with Wine, and by nothing else.
        command.env("DXVK_HUD", "fps");
    }
}

/// The most pictures a second of the next game, 0 for as many as there are.
static AT_MOST: AtomicU32 = AtomicU32::new(0);

/// Whether that is every beat of the screen.
static EACH_BEAT: AtomicBool = AtomicBool::new(false);

/// Tells how many pictures a second the next game may show. For those that
/// are drawn by what knows such a limit, whatever the game says. With
/// `each_beat`, one for every beat of the screen.
pub fn show_at_most(pictures: Option<u32>, each_beat: bool) {
    AT_MOST.store(pictures.unwrap_or(0), Ordering::Relaxed);
    EACH_BEAT.store(each_beat, Ordering::Relaxed);
}

/// The most pictures a second of the next game, if somebody told.
pub(crate) fn at_most() -> Option<u32> {
    Some(AT_MOST.load(Ordering::Relaxed)).filter(|most| *most > 0)
}

/// Games that have no use for the system's pointer. Unreal II draws its own
/// in its menus and, in a window, has Windows show one as well; its XMP has
/// not been looked at. The port of Unreal Championship 2 is played with keys
/// alone in its menus and leaves the arrow standing in the picture, also in
/// a fight. packaging/mac/hold.m is told, and hides the system's pointer
/// while the game fills a screen.
const NO_POINTER: &str = "DECK16_NO_POINTER";
const OWN_POINTER: &str = "Unreal2";
const PORT_WITHOUT_POINTER: &str = "uc2";

/// How a program in one of our Windows folders is started.
pub(crate) fn command(program: &Path) -> Option<Command> {
    let prefix = prefix_of(program)?;
    fit(prefix);
    let (folder, name) = place(prefix.parent().unwrap_or(prefix), build_of(prefix));
    steady(&folder.join(name));
    set_pads(prefix);
    set_modes(prefix);
    #[cfg(target_os = "linux")]
    set_fonts(prefix);
    set_films(prefix);
    set_sharp(prefix, !COARSE.load(Ordering::Relaxed));
    let _ = mend_driver(&folder);
    let _ = draw_in_windows(&folder);
    let mut command = wine(prefix);
    command.arg(program);
    count_pictures(&mut command);
    if program
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case(OWN_POINTER))
    {
        command.env(NO_POINTER, "1");
    }
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
        // Wine prefers its own file of that name to one beside the program.
        let mut beside = Vec::new();
        if folder.join(crate::online::UT3_FILE_NAME).is_file() {
            beside.push("dinput8");
        }
        if prefix.file_name().is_some_and(|game| game == "ut4") && lay_nearer(folder) {
            beside.push("d3d9");
        }
        if !beside.is_empty() {
            command.env("WINEDLLOVERRIDES", ours_first(&beside));
        }
    }
    Some(command)
}

/// A little library of ours for Windows (packaging/wine/near.c) that keeps
/// the walls of the Unreal Tournament of 2014 from turning into black grain
/// under DXMT, and keeps the game from waiting for the graphics chip half of
/// the time. Comes with the app for the Mac.
static NEARER: OnceLock<PathBuf> = OnceLock::new();
/// The program of that game.
const UT4_PROGRAM: &str = "UE4-Win64-Shipping.exe";
/// The name the game loads it by.
const NEARER_NAME: &str = "d3d9.dll";
/// What every build of it has in it: the part of the game it waits for.
const NEARER_MARK: &str = "UE4-D3D11RHI-Win64-Shipping.dll";

/// Tells where that library is. Left out, the game is told in its settings
/// to draw its world once, see [`crate::online`].
pub fn set_nearer(library: PathBuf) {
    if library.is_file() {
        let _ = NEARER.set(library);
    }
}

pub(crate) fn has_nearer() -> bool {
    NEARER.get().is_some()
}

/// Another one (packaging/wine/cover.c), for Unreal II and Unreal Tournament
/// 2003 on Windows: gives them a window over the whole screen where they ask
/// for the screen itself, and holds them to its beat. Unreal II loses the
/// screen whenever another window comes to the front, and asks for it again
/// and again, until the driver of the graphics card falls over. Unreal
/// Tournament 2003 drew 700 pictures a second for a screen that shows 180.
static COVER: OnceLock<PathBuf> = OnceLock::new();
/// The programs that get it.
const COVERED: [&str; 2] = ["Unreal2.exe", "UT2003.exe"];
/// The name they load it by.
const COVER_NAME: &str = "d3d8.dll";
/// What every build of it has in it.
const COVER_MARK: &[u8] = b"Deck16 cover";

/// Tells where that library is. Left out, the game takes the screen itself.
pub fn set_cover(library: PathBuf) {
    if library.is_file() {
        let _ = COVER.set(library);
    }
}

/// Lays what a game on Windows needs of ours beside it. The library of
/// [`NEARER`] is there only for the way to a server, for the recordings and
/// for the counter: the walls are right there and the clock is quick.
pub(crate) fn lay_beside(program: &Path) {
    let Some(folder) = program.parent().filter(|_| cfg!(windows)) else {
        return;
    };
    let is = |one: &&str| {
        program
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(one))
    };
    if is(&UT4_PROGRAM) {
        lay_nearer(folder);
    }
    if COVERED.iter().any(|one| is(&one)) {
        if let Some(ours) = COVER.get().and_then(|library| fs::read(library).ok()) {
            laid(&ours, &folder.join(COVER_NAME), is_cover);
        }
    }
}

fn is_cover(library: &[u8]) -> bool {
    library
        .windows(COVER_MARK.len())
        .any(|part| part == COVER_MARK)
}

/// Lays the library beside the game, a newer one over an older one. A file
/// of that name that is not ours stays, and then Wine is not told to take
/// it. Answers whether ours is there.
fn lay_nearer(folder: &Path) -> bool {
    let ours = NEARER.get().and_then(|library| fs::read(library).ok());
    ours.is_some_and(|ours| laid(&ours, &folder.join(NEARER_NAME), is_nearer))
}

/// `is_ours`: whether what is there under that name is a build of ours.
fn laid(ours: &[u8], target: &Path, is_ours: fn(&[u8]) -> bool) -> bool {
    match fs::read(target) {
        Ok(there) if there == ours => true,
        Ok(there) if !is_ours(&there) => false,
        _ => fs::write(target, ours).is_ok(),
    }
}

fn is_nearer(library: &[u8]) -> bool {
    let mark: Vec<u8> = NEARER_MARK
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    library.windows(mark.len()).any(|part| part == mark)
}

/// A little program of ours for Windows (packaging/wine/place.c) that lays
/// the window of a game where it belongs. Comes with the app for the Mac.
static PLACER: OnceLock<PathBuf> = OnceLock::new();

/// Tells where that program is. Left out, full screens open on the main
/// screen of the Mac.
pub fn set_placer(program: PathBuf) {
    if program.is_file() {
        let _ = PLACER.set(program);
    }
}

/// Another one (packaging/wine/hand.c), for the menus of UT4: there its
/// controller does what otherwise only the mouse can.
static HAND: OnceLock<PathBuf> = OnceLock::new();

/// Tells where that one is. Left out, its menus need the mouse.
pub fn set_hand(program: PathBuf) {
    if program.is_file() {
        let _ = HAND.set(program);
    }
}

/// And one (packaging/wine/key.c) that locks the key of UT3 the way the game
/// does, which only Windows itself can.
static LOCKER: OnceLock<PathBuf> = OnceLock::new();

/// Tells where that one is. Left out, UT3 asks for its key itself.
pub fn set_locker(program: PathBuf) {
    if program.is_file() {
        let _ = LOCKER.set(program);
    }
}

pub(crate) fn can_lock() -> bool {
    LOCKER.get().is_some()
}

/// The same program on Windows itself, to write something down as a program of
/// the days of the games would.
#[cfg(windows)]
pub(crate) fn writer() -> Option<Command> {
    LOCKER.get().map(quiet)
}

/// Has the games on Windows find what an earlier Deck16 has written down for
/// them. Called before one of them starts that looks there.
pub fn mend_noted(game: &str) {
    #[cfg(windows)]
    if matches!(game, "ut2003" | "unreal2") {
        crate::windows::mend_noted();
    }
    #[cfg(not(windows))]
    let _ = game;
}

/// How long that may take. The first program in a Windows folder starts all
/// of Windows.
const LOCKS_WITHIN: Duration = Duration::from_secs(90);

/// Has a key locked in the Windows folder of a game. The key goes through a
/// pipe and is in no command line. Nothing else may run there.
pub(crate) fn locked(game: &Path, key: &str) -> Option<String> {
    use std::io::{Read, Write};
    let locker = LOCKER.get()?;
    let prefix = prefix_of(game);
    let mut command = if cfg!(windows) {
        quiet(locker)
    } else {
        let prefix = prefix?;
        fit(prefix);
        let (folder, name) = place(prefix.parent().unwrap_or(prefix), build_of(prefix));
        steady(&folder.join(name));
        let mut command = wine(prefix);
        command.arg(locker);
        command
    };
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let given = child
        .stdin
        .take()
        .is_some_and(|mut pipe| pipe.write_all(key.as_bytes()).is_ok());
    let until = std::time::Instant::now() + LOCKS_WITHIN;
    let done = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if given && std::time::Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    // What Wine started beside it holds the pipe too: it has to go before
    // the pipe is read to its end.
    if let Some(prefix) = prefix {
        end_in(prefix);
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    done.then(|| out.trim().to_owned())
}

/// A program of Windows that shows no black window of its own.
pub(crate) fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

pub(crate) fn can_place() -> bool {
    PLACER.get().is_some()
}

/// The helpers for games with Wine that were found, by name. For the log:
/// without one of them a game opens another way, and nobody sees why.
pub fn helpers() -> String {
    let found = [
        ("place", PLACER.get().is_some()),
        ("near", NEARER.get().is_some()),
        ("hand", HAND.get().is_some()),
        ("key", LOCKER.get().is_some()),
        ("hold", HOLDER.get().is_some()),
    ];
    let names: Vec<&str> = found
        .iter()
        .filter_map(|(name, there)| there.then_some(*name))
        .collect();
    names.join(" ")
}

/// Lays the window of a game that is starting over a whole screen, if
/// `frame` says so: left, top, width and height. Also puts right what UT3
/// gets wrong on a Mac, see packaging/wine/place.c, and lets a controller
/// into the menus of UT4. All of it goes on beside the game and ends by
/// itself. `window_on` is the screen a game that opens in a window is moved
/// to the middle of: Wine opens every window on the main screen. `turning` is
/// what [`crate::classic::turning`] says.
pub fn look_after(
    game: &Path,
    frame: Option<(i32, i32, u32, u32)>,
    window_on: Option<(i32, i32, u32, u32)>,
    turning: Option<(i32, i32)>,
) {
    if cfg!(windows) {
        // The menus of UT4 leave a controller to the mouse here too, and
        // the two older games know nothing of triggers.
        let (Some(hand), Some(name)) = (HAND.get(), game.file_name()) else {
            return;
        };
        if name.eq_ignore_ascii_case(UT4_PROGRAM) {
            beside(name, quiet(hand).arg(name));
        } else if ["UnrealTournament.exe", "UT2004.exe"]
            .iter()
            .any(|program| name.eq_ignore_ascii_case(program))
        {
            let (across, down) = turning.unwrap_or_default();
            let ways = [across.to_string(), down.to_string()];
            beside(name, quiet(hand).arg(name).arg("keys").args(ways));
        }
        return;
    }
    let (Some(prefix), Some(name)) = (prefix_of(game), game.file_name()) else {
        return;
    };
    if let Some(hand) = HAND.get().filter(|_| prefix.ends_with("ut4")) {
        beside(name, wine(prefix).arg(hand).arg(name));
    }
    let Some(placer) = PLACER.get() else {
        return;
    };
    let moved = frame.is_none() && window_on.is_some();
    let frame = frame.or(window_on);
    if frame.is_none() && !name.eq_ignore_ascii_case("UT3.exe") {
        return;
    }
    let mut command = wine(prefix);
    command.arg(placer).arg(name).args(frame_words(frame));
    if moved {
        command.arg("moved");
    } else if frame.is_some() && prefix.ends_with("ut4") {
        // It sizes its window anew with the first match of all.
        command.arg("always");
    }
    beside(name, &mut command);
}

/// A frame as the helper takes it: four words, or none.
fn frame_words(frame: Option<(i32, i32, u32, u32)>) -> Vec<String> {
    frame.map_or_else(Vec::new, |(left, top, width, height)| {
        vec![
            left.to_string(),
            top.to_string(),
            width.to_string(),
            height.to_string(),
        ]
    })
}

/// The same for the game of a port, which goes to the main screen by itself
/// and starts itself anew for every map. `moved`: its window is only put on
/// that screen, not laid over it.
pub(crate) fn look_after_port(
    title: &str,
    program: &Path,
    frame: (i32, i32, u32, u32),
    moved: bool,
) {
    let prefix = root(&play::environment).map(|root| root.join(title));
    let (Some(prefix), Some(placer), Some(name)) = (prefix, PLACER.get(), program.file_name())
    else {
        return;
    };
    let mut command = wine(&prefix);
    command.arg(placer).arg(name).args(frame_words(Some(frame)));
    command.arg("again");
    if moved {
        command.arg("moved");
    }
    beside(name, &mut command);
}

/// How long a helper lets a game that runs go ahead. The first program in a
/// Windows folder opens the desktop all of them share. Where several begin
/// at once, each tries to, and often none has one in the end: the game then
/// ends after half a minute without ever having shown a window.
const GO_AHEAD: Duration = Duration::from_secs(3);

/// How long a helper waits for the game to run at all.
const STARTS_WITHIN: Duration = Duration::from_secs(60);

/// Starts a little helper for a game once the game has had its head start,
/// and waits for nothing.
fn beside(game: &std::ffi::OsStr, command: &mut Command) {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut command = std::mem::replace(command, Command::new(""));
    let game = game.to_string_lossy().into_owned();
    std::thread::spawn(move || {
        let until = std::time::Instant::now() + STARTS_WITHIN;
        while !running(&game) {
            if std::time::Instant::now() > until {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        std::thread::sleep(GO_AHEAD);
        if let Ok(mut child) = command.spawn() {
            // Somebody has to hear of its end.
            let _ = child.wait();
        }
    });
}

/// The process of the newest program of this name in Wine.
#[cfg(not(windows))]
pub(crate) fn newest_of(name: &str) -> Option<u32> {
    let found = programs(name);
    let newest = found.lines().rfind(|line| is_it(line, name))?;
    newest.split_once(' ')?.0.parse().ok()
}

/// Whether Wine has the program of this name running, not only on its way.
pub(crate) fn running(game: &str) -> bool {
    #[cfg(windows)]
    if crate::windows::is_running(std::ffi::OsStr::new(game)) {
        return true;
    }
    programs(game).lines().any(|line| is_it(line, game))
}

/// What runs with this name somewhere in it, a line each: number and words.
fn programs(game: &str) -> String {
    let pattern: String = game
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '.'
            }
        })
        .collect();
    // With all its words: Linux shows them for another letter.
    let words = if cfg!(target_os = "linux") {
        "-a"
    } else {
        "-l"
    };
    Command::new("/usr/bin/pgrep")
        .args(["-f", words, "-i", &pattern])
        .output()
        .map(|found| String::from_utf8_lossy(&found.stdout).into_owned())
        .unwrap_or_default()
}

/// What runs out of a folder of the Mac, and gets only what the slower cores
/// have to spare while a game is played.
#[cfg(target_os = "macos")]
pub(crate) struct Slow {
    /// The folder, as it is somewhere in the words each of them runs with.
    folder: String,
    /// They were held back once: from then on they are looked after, for what
    /// one of them started meanwhile was held back from its first moment.
    ever: bool,
    held: bool,
    /// When they were looked for the last time: such a build starts another
    /// program every few seconds.
    looked: std::time::Instant,
}

#[cfg(target_os = "macos")]
impl Slow {
    const LOOK_AGAIN: Duration = Duration::from_secs(1);

    pub(crate) fn new(folder: &Path) -> Self {
        Slow {
            folder: folder.to_string_lossy().into_owned(),
            ever: false,
            held: false,
            looked: std::time::Instant::now(),
        }
    }

    /// To be called again and again while they run.
    pub(crate) fn hold_back(&mut self, on: bool) {
        self.ever |= on;
        if !self.ever || on == self.held && self.looked.elapsed() < Self::LOOK_AGAIN {
            return;
        }
        self.held = on;
        self.looked = std::time::Instant::now();
        self.set(on);
    }

    fn set(&self, on: bool) {
        let all = Command::new("/bin/ps")
            .args(["-axww", "-o", "pid=,ppid=,pri=,command="])
            .output();
        let all = all.map(|all| String::from_utf8_lossy(&all.stdout).into_owned());
        for number in to_change(&all.unwrap_or_default(), &self.folder, on) {
            let _ = Command::new("/usr/sbin/taskpolicy")
                .args([if on { "-b" } else { "-B" }, "-p", &number.to_string()])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for Slow {
    fn drop(&mut self) {
        // Nothing stays behind that nobody would let go again.
        if self.ever {
            self.set(false);
        }
    }
}

/// Which programs still are to be held back, or to be let go, out of the
/// lines of ps: number, parent, priority, words. Those that have the folder
/// in their words, and all they started.
#[cfg(target_os = "macos")]
fn to_change(all: &str, folder: &str, on: bool) -> Vec<u32> {
    /// The priority of everything that is held back.
    const HELD: u32 = 4;
    let plain = |words: &str| words.to_lowercase().replace('\\', "/");
    let folder = plain(folder);
    let rows: Vec<(u32, u32, u32, &str)> = all
        .lines()
        .filter_map(|line| {
            let mut rest = line;
            let mut number = || {
                let (number, after) = rest.trim_start().split_once(' ')?;
                rest = after;
                number.parse::<u32>().ok()
            };
            Some((number()?, number()?, number()?, rest))
        })
        .collect();
    let mut ours: std::collections::BTreeSet<u32> = rows
        .iter()
        .filter(|(.., words)| plain(words).contains(&folder))
        .map(|(number, ..)| *number)
        .collect();
    loop {
        let before = ours.len();
        for (number, parent, ..) in &rows {
            if ours.contains(parent) {
                ours.insert(*number);
            }
        }
        if ours.len() == before {
            break;
        }
    }
    ours.remove(&std::process::id());
    rows.iter()
        .filter(|(number, _, priority, _)| ours.contains(number) && (*priority > HELD) == on)
        .map(|(number, ..)| *number)
        .collect()
}

/// Whether this line of pgrep, its number first, is the program itself:
/// Wine names it by its path in Windows or on the Mac, or by a file of that
/// name of its own. Whatever starts it, looks for it or looks after it has
/// the name further back, behind a name of its own.
fn is_it(line: &str, game: &str) -> bool {
    let (line, game) = (line.to_lowercase(), game.to_lowercase());
    let Some((_, command)) = line.split_once(' ') else {
        return false;
    };
    let first = command.split(' ').next().unwrap_or_default();
    if first.rsplit('/').next() == Some(&game) {
        return true;
    }
    let is_path = command.get(1..3) == Some(":\\") || command.starts_with('/');
    is_path
        && command.find(&game).is_some_and(|at| {
            let before = &command[..at];
            before.ends_with(['/', '\\']) && !before.contains(".exe") && !before.contains(" /")
        })
}

/// Whether any program runs in the Windows folder of a game: a setup with
/// all it starts, or the game. Names are no help there, some builds of Wine
/// call every program `wine`; its server is there as long as one of them is.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn is_busy(game: &str, env: Env) -> bool {
    let Some(prefix) = drive(game, env).and_then(|d| d.parent().map(Path::to_path_buf)) else {
        return false;
    };
    let Some(mut command) = server(build_of(&prefix), &prefix) else {
        return false;
    };
    // Waits until the server is gone, or not at all if there is none.
    let Ok(mut child) = command.arg("-w").spawn() else {
        return false;
    };
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(50));
        if !matches!(child.try_wait(), Ok(None)) {
            return false;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    true
}

/// The server behind all programs of a Windows folder, if it is made.
fn server(build: &Build, prefix: &Path) -> Option<Command> {
    let wine = wine_by(build, prefix);
    let server = Path::new(wine.get_program()).parent()?.join("wineserver");
    if !server.is_file() || !prefix.is_dir() {
        return None;
    }
    let mut command = Command::new(server);
    command
        .envs(
            wine.get_envs()
                .filter_map(|(key, value)| Some((key, value?))),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Some(command)
}

/// The file with what Windows knows about the whole machine.
const REGISTRY: &str = "system.reg";

/// The name of a key of a 32-bit program there, as that file writes it.
fn machine_key(key: &str) -> String {
    format!("[Software\\\\Wow6432Node\\\\{}]", key.replace('\\', "\\\\"))
}

/// Writes values into the registry of a game, below
/// `HKEY_LOCAL_MACHINE\Software` of 32-bit programs. Nothing may run there:
/// Wine's server has the registry in memory and would write over it.
pub(crate) fn note(
    game: &str,
    key: &str,
    values: &[(&str, std::ffi::OsString)],
) -> Result<(), InstallError> {
    // The real one, where Deck16 itself runs on Windows.
    #[cfg(windows)]
    {
        let values: Vec<_> = values
            .iter()
            .map(|(name, value)| (*name, value.as_os_str()))
            .collect();
        if crate::windows::note(key, &values) {
            Ok(())
        } else {
            Err(InstallError::Write {
                path: format!("the registry entry of {game}").into(),
                source: std::io::Error::other("Windows did not take it"),
            })
        }
    }
    #[cfg(not(windows))]
    note_in_wine(game, key, values)
}

#[cfg(not(windows))]
fn note_in_wine(
    game: &str,
    key: &str,
    values: &[(&str, std::ffi::OsString)],
) -> Result<(), InstallError> {
    let prefix = drive(game, &play::environment)
        .and_then(|drive| drive.parent().map(Path::to_path_buf))
        .ok_or(InstallError::NoPlace)?;
    end_in(&prefix);
    let file = prefix.join(REGISTRY);
    let mut text = fs::read_to_string(&file).map_err(write_error(&file))?;
    for (name, value) in values {
        text = with_value(&text, &machine_key(key), name, &value.to_string_lossy());
    }
    // Whole or not at all: without it nothing starts any more.
    let new = file.with_extension("reg-new");
    fs::write(&new, text).map_err(write_error(&new))?;
    crate::patient::rename(&new, &file).map_err(write_error(&file))
}

/// A value from there. Only what is written down already is found; a server
/// that runs writes a little later.
pub(crate) fn noted(game: &str, key: &str, name: &str, env: Env) -> Option<String> {
    #[cfg(windows)]
    if let Some(value) = crate::windows::noted(key, name) {
        return Some(value);
    }
    let file = drive(game, env)?.with_file_name(REGISTRY);
    let text = fs::read_to_string(file).ok()?;
    value_in(&text, &machine_key(key), name)
}

fn is_head(line: &str, head: &str) -> bool {
    line.get(..head.len())
        .is_some_and(|front| front.eq_ignore_ascii_case(head))
}

fn is_value(line: &str, name: &str) -> bool {
    line.strip_prefix('"')
        .and_then(|rest| rest.split_once("\"="))
        .is_some_and(|(found, _)| found.eq_ignore_ascii_case(name))
}

fn value_in(text: &str, head: &str, name: &str) -> Option<String> {
    let line = text
        .lines()
        .skip_while(|line| !is_head(line, head))
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find(|line| is_value(line, name))?;
    let value = line.split_once("\"=")?.1.trim();
    let value = value.strip_prefix('"')?.strip_suffix('"')?;
    Some(value.replace("\\\\", "\\").replace("\\\"", "\""))
}

#[cfg_attr(windows, allow(dead_code))]
fn with_value(text: &str, head: &str, name: &str, value: &str) -> String {
    let value = value.replace('\\', "\\\\").replace('"', "\\\"");
    let new = format!("\"{name}\"=\"{value}\"");
    let mut lines: Vec<&str> = text.lines().collect();
    let Some(start) = lines.iter().position(|line| is_head(line, head)) else {
        return format!("{}\n\n{head} 1\n{new}\n", text.trim_end());
    };
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.starts_with('['))
        .map_or(lines.len(), |length| start + 1 + length);
    match (start + 1..end).find(|at| is_value(lines[*at], name)) {
        Some(at) => lines[at] = &new,
        // Behind the line with the time, if there is one.
        None => {
            let timed = lines
                .get(start + 1)
                .is_some_and(|line| line.starts_with('#'));
            lines.insert(start + 1 + usize::from(timed), &new);
        }
    }
    lines.join("\n") + "\n"
}

/// Ends whatever still runs in the Windows folder of a game once the game
/// itself is over: a program that outlived the one Deck16 followed, the
/// helpers Wine started beside it. Without this they stay, each with its
/// own picture in the Dock. Waits for it, a few seconds at most.
pub fn end_all(game: &str) {
    if !runs(game) {
        return;
    }
    let Some(prefix) =
        drive(game, &crate::play::environment).and_then(|d| d.parent().map(Path::to_path_buf))
    else {
        return;
    };
    if prefix.is_dir() {
        end_in(&prefix);
    }
}

/// The same for a Windows folder.
fn end_in(prefix: &Path) {
    end_with(build_of(prefix), prefix);
}

fn end_with(build: &Build, prefix: &Path) {
    let Some(mut command) = server(build, prefix) else {
        return;
    };
    command.arg("-k");
    if let Ok(mut child) = command.spawn() {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < until {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// A program of a port, in the Windows folder of its title. Wine prefers its
/// own compiler for shaders to the one beside the program.
pub(crate) fn port_command(game: &str, program: &Path) -> Option<Command> {
    let prefix = root(&play::environment)?.join(game);
    if !prefix.join(READY).is_file() {
        return None;
    }
    fit(&prefix);
    let (folder, name) = place(prefix.parent().unwrap_or(&prefix), build_of(&prefix));
    steady(&folder.join(name));
    set_pads(&prefix);
    set_modes(&prefix);
    #[cfg(target_os = "linux")]
    set_fonts(&prefix);
    set_sharp(&prefix, !COARSE.load(Ordering::Relaxed));
    let _ = mend_driver(&folder);
    let mut command = wine(&prefix);
    command
        .env("WINEDLLOVERRIDES", ours_first(&["d3dcompiler_47"]))
        .arg(program);
    if game == PORT_WITHOUT_POINTER {
        command.env(NO_POINTER, "1");
    }
    Some(command)
}

/// Where the port of a game keeps what its player chose.
pub(crate) fn port_settings(game: &str) -> Option<PathBuf> {
    let users = root(&play::environment)?
        .join(game)
        .join(DRIVE)
        .join("users");
    Some(user_in(&users)?.join("AppData/Local"))
}

/// The game of a port. It ends and starts itself again for every map, so
/// what Deck16 follows waits afterwards until nothing is left in its
/// Windows folder.
pub(crate) fn port_game_command(game: &str, program: &Path) -> Option<Command> {
    let wine = port_command(game, program)?;
    let server = Path::new(wine.get_program()).parent()?.join("wineserver");
    // The system's shell is protected, and the Mac takes the places of
    // libraries out of what it is given; so they go in as words.
    let libraries = wine
        .get_envs()
        .find(|(key, _)| *key == "DYLD_FALLBACK_LIBRARY_PATH")
        .and_then(|(_, value)| value)
        .unwrap_or_default()
        .to_owned();
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(r#"[ -n "$3" ] && export DYLD_FALLBACK_LIBRARY_PATH="$3"; "$0" "$1"; exec "$2" -w"#)
        .arg(wine.get_program())
        .arg(program)
        .arg(server)
        .arg(libraries);
    for (key, value) in wine.get_envs() {
        match value {
            Some(value) => command.env(key, value),
            None => command.env_remove(key),
        };
    }
    Some(command)
}

/// Lays Microsoft's compiler for shaders into a folder.
pub(crate) fn add_shader_compiler(into: &Path, cancel: &Cancel) -> Result<(), InstallError> {
    let root = root(&play::environment).ok_or(InstallError::NoPlace)?;
    let kept = borrow(&SHADER_COMPILER, &root, cancel)?;
    let target = into.join(SHADER_COMPILER.name);
    if !accepted(&SHADER_COMPILER, &target) {
        fs::create_dir_all(into).map_err(write_error(into))?;
        let _ = fs::remove_file(&target);
        fs::copy(&kept, &target).map_err(write_error(&target))?;
    }
    Ok(())
}

/// The file itself, as one of those it may be.
fn accepted(borrowed: &Borrowed, file: &Path) -> bool {
    file.is_file()
        && crate::known::sha256_of(file, &mut || true)
            .ok()
            .flatten()
            .is_some_and(|sum| borrowed.accepted.contains(&sum.as_str()))
}

/// A borrowed file where it stays: kept from before, found in the Windows
/// folder of a game, or fetched.
fn borrow(borrowed: &Borrowed, root: &Path, cancel: &Cancel) -> Result<PathBuf, InstallError> {
    let kept = root.join(BORROWED).join(borrowed.name);
    if accepted(borrowed, &kept) {
        return Ok(kept);
    }
    let folder = root.join(BORROWED);
    fs::create_dir_all(&folder).map_err(write_error(&folder))?;
    let _ = fs::remove_file(&kept);
    if let Some(found) = find_on_drives(borrowed, root) {
        fs::copy(&found, &kept).map_err(write_error(&kept))?;
        return Ok(kept);
    }
    let downloads = root.with_file_name(DOWNLOADS_DIR_NAME);
    let file = fetch_from(
        borrowed.archive,
        &downloads,
        Step::LoadPort,
        cancel,
        &mut |_| {},
    )?;
    let scratch = Scratch::beside(&kept, "borrowed")?;
    if cfg!(target_os = "linux") {
        // The system's own tool there opens no archive of Microsoft's.
        let mut only = |name: &str| name == borrowed.inside;
        let mut go_on = |_| cancel.check().is_ok();
        let limits = crate::extract::ExtractLimits::default();
        crate::extract::extract_some(&file, &scratch.0, &limits, &mut only, &mut go_on)
            .map_err(InstallError::from)?;
        cancel.check()?;
    } else {
        unpack(&file, &scratch.0, Some(borrowed.inside), cancel)?;
    }
    let from = scratch.0.join(borrowed.inside);
    if !accepted(borrowed, &from) {
        return Err(InstallError::WrongFile("download.microsoft.com".to_owned()));
    }
    crate::patient::rename(&from, &kept).map_err(write_error(&kept))?;
    let _ = fs::remove_file(file);
    Ok(kept)
}

/// The file in a game on one of the drives of our Windows folders, such as
/// the one Unreal Tournament 4 brings. Not Wine's own of that name.
fn find_on_drives(borrowed: &Borrowed, root: &Path) -> Option<PathBuf> {
    let prefixes = fs::read_dir(root).ok()?.flatten();
    let mut open: Vec<(PathBuf, u8)> = prefixes.map(|p| (p.path().join(DRIVE), 0)).collect();
    while let Some((folder, depth)) = open.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                let windows = depth == 0 && name == "windows";
                if depth < 8 && !windows && !name.starts_with('.') {
                    open.push((path, depth + 1));
                }
            } else if kind.is_file() && name == borrowed.name && accepted(borrowed, &path) {
                return Some(path);
            }
        }
    }
    None
}

/// The same for a setup anywhere on the Mac, in the Windows folder of `game`.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn setup_command(game: &str, setup: &Path, env: Env) -> Option<Command> {
    let drive = drive(game, env)?;
    let prefix = drive.parent()?;
    set_sharp(prefix, false);
    let mut command = wine(prefix);
    command.arg(setup).current_dir(setup.parent()?);
    Some(command)
}

/// Unpacks the Windows Installer package of a setup into `into`, as an
/// administrator would for a network: only the files of the game, without
/// the setup's own program around the package. That program hangs under
/// Wine for some games, the package itself does not. Answers whether it
/// worked.
pub(crate) fn unpack_package(
    game: &str,
    package: &Path,
    into: &Path,
    env: Env,
    cancel: &Cancel,
) -> Result<bool, InstallError> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = (game, env);
        let mut command = quiet("msiexec.exe");
        // It reads its own way of quoting, and only that.
        command
            .raw_arg("/a")
            .raw_arg(format!("\"{}\"", package.display()))
            .raw_arg(format!("TARGETDIR=\"{}\"", into.display()))
            .raw_arg("/qn");
        run(command, cancel)
    }
    #[cfg(not(windows))]
    {
        let Some(prefix) = drive(game, env).and_then(|drive| drive.parent().map(Path::to_owned))
        else {
            return Ok(false);
        };
        let mut target = std::ffi::OsString::from("TARGETDIR=");
        target.push(windows_path(into));
        let mut command = wine(&prefix);
        command
            .args(["msiexec", "/a"])
            .arg(windows_path(package))
            .arg(target)
            .arg("/qn");
        run(command, cancel)
    }
}

/// A path of this machine as Windows programs under Wine see it: everything
/// is on drive Z.
/// How Wine calls a file of the Mac. One in the Windows folder of a game
/// goes by its drive C: the Windows Installer refuses to unpack from and to
/// Wine's drive Z:, the whole Mac.
pub(crate) fn windows_path(path: &Path) -> std::ffi::OsString {
    if cfg!(windows) {
        return path.as_os_str().to_string_lossy().replace('/', "\\").into();
    }
    let inside = path
        .ancestors()
        .find(|folder| folder.file_name().is_some_and(|name| name == DRIVE))
        .and_then(|drive| path.strip_prefix(drive).ok());
    let (letter, rest) = match inside {
        Some(rest) => ("C:\\", rest),
        None => ("Z:", path),
    };
    let mut windows = std::ffi::OsString::from(letter);
    windows.push(rest.to_string_lossy().replace('/', "\\"));
    windows
}

fn wine(prefix: &Path) -> Command {
    wine_by(build_of(prefix), prefix)
}

fn wine_by(build: &Build, prefix: &Path) -> Command {
    let root = prefix.parent().unwrap_or(prefix);
    let (folder, program) = place(root, build);
    let mut command = Command::new(folder.join(program));
    let home = prefix.join("home");
    command
        .env("WINEPREFIX", prefix)
        .env("HOME", &home)
        .env("CFFIXED_USER_HOME", &home)
        .env("WINEDLLOVERRIDES", ours_first(&[]))
        .env("WINEDEBUG", "-all")
        .env("MVK_CONFIG_LOG_LEVEL", "0");
    if build.id == LINUX.id {
        on_linux(&mut command);
    }
    if build.libraries.is_some() {
        let mut places = folder.join(LIBRARIES).into_os_string();
        places.push(":/usr/lib");
        command.env("DYLD_FALLBACK_LIBRARY_PATH", places);
    }
    if build.id == QUICK.id {
        command
            .env("LANG", "en_US.UTF-8")
            // Its OpenGL goes through Vulkan and ends every program on some
            // of Apple's chips; the system's own works.
            .env("WINE_COMPATDB", "exe=*;opengl=cgl")
            .env("MTLD3D_CONFIG", mtld3d_config(prefix))
            .env("RUST_LOG", "off");
        let name = prefix.file_name().unwrap_or_default().to_string_lossy();
        if name.ends_with("ut4") {
            // Its translator does the ciphers of x86 with those of the chip,
            // and gets one wrong that this game needs to start.
            command.env("FEX_HOSTFEATURES", "disablecrypto");
            // DXMT holds the pictures to the beat of the screen.
            if let most @ 1.. = AT_MOST.load(Ordering::Relaxed) {
                let limit = format!("d3d11.preferredMaxFrameRate={most}");
                command.env("DXMT_CONFIG", limit);
            }
        }
    }
    command
}

/// What is not to come from Wine itself: these, and on Linux what draws.
fn ours_first(beside: &[&str]) -> String {
    let mut all = beside.to_vec();
    if cfg!(target_os = "linux") {
        all.extend(DXVK_PARTS.iter().filter(|part| !beside.contains(part)));
    }
    match all.is_empty() {
        true => QUIET.to_owned(),
        false => format!("{QUIET};{}=n,b", all.join(",")),
    }
}

/// What DXVK is told, and what a program needs that is given another home.
fn on_linux(command: &mut Command) {
    command
        .env("DXVK_LOG_LEVEL", "none")
        .env("DXVK_LOG_PATH", "none");
    if let most @ 1.. = AT_MOST.load(Ordering::Relaxed) {
        command.env("DXVK_FRAME_RATE", most.to_string());
    }
    // Without a note of where it is, what opens the screen lies in the home.
    let told = std::env::var_os("XAUTHORITY").is_some_and(|place| !place.is_empty());
    let own = std::env::var_os("HOME").map(|home| Path::new(&home).join(".Xauthority"));
    if let Some(own) = own.filter(|own| !told && own.is_file()) {
        command.env("XAUTHORITY", own);
    }
}

/// As bright as the makers of the games meant them to be, and no logs beside
/// them.
fn mtld3d_config(prefix: &Path) -> String {
    let mut config = r"color.hdr.enable=false;log.dir=C:\windows\temp".to_owned();
    // What is drawn in a way that is new would be left out until that way is
    // ready. The games of the second engine have so many of them that things
    // flicker all the time; they wait for a moment instead.
    if prefix.file_name().is_some_and(|game| game != "ut3") {
        config.push_str(";shader.asyncCompile=false");
    }
    match AT_MOST.load(Ordering::Relaxed) {
        0 => {}
        // Unreal Tournament 3 in a fight, on a screen with 120 beats: 118 to
        // 120 pictures this way, and no more than one on its way to the
        // screen. With a limit, with the beat alone or with both, 97 to 100,
        // though it can draw 150 to 250.
        beats if EACH_BEAT.load(Ordering::Relaxed) => {
            config.push_str(&format!(";present.clock={beats}"));
            config.push_str(";present.maxFrameLatency=1");
        }
        most => config.push_str(&format!(";present.maxFps={most}")),
    }
    config
}

/// What Mach9 0.4.0 asks before it hides the menu bar, in its driver for the
/// Mac: whether a window covers the first screen. With several screens every
/// one of them shows a menu bar, and a game on another one had it across its
/// picture. With these two instructions it asks for any of the screens.
/// Each with its place in the file, as it is and as it has to be.
const FIRST_SCREEN: [(usize, [u8; 4], [u8; 4]); 2] = [
    // Takes the first of the screens; now it leaves all of them.
    (0x15e4c, [0x65, 0x99, 0, 0x94], [0x1f, 0x20, 0x03, 0xd5]),
    // Puts that one into a list; now the list is the one of all screens.
    (0x15ec8, [0xa6, 0x95, 0, 0x94], [0xe0, 0x03, 0x14, 0xaa]),
];

/// One library of ours (packaging/mac/hold.m) keeps the pointer of a game
/// on the game's screen and puts right how Wine keeps it there. It has to
/// be in the game itself, and Wine takes nothing along that it is only told
/// of, so its driver for the Mac is made to load the library that lies
/// beside it.
static HOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Whether the driver of the Wine that was last made ready loads it.
static KEEPS_POINTER: AtomicBool = AtomicBool::new(false);

/// Whether the pointer stands still while this game hides it, in a fight.
/// A game made for the Mac and an emulator take the mouse from the pointer
/// themselves. With Wine the pointer goes on, to the edge of the window.
pub fn pointer_rests(game: &str) -> bool {
    play::own_program(game).is_none()
}

/// Whether the pointer of this game is kept on its screen by that library,
/// in the game itself. Then nobody has to look after it from outside.
pub fn keeps_pointer(game: &str) -> bool {
    runs(game) && KEEPS_POINTER.load(Ordering::Relaxed)
}

/// Tells where that one is. Left out, the pointer is only put back from
/// outside.
pub fn set_holder(library: PathBuf) {
    if library.is_file() {
        let _ = HOLDER.set(library);
    }
}

/// How the driver asks for it: beside itself.
const HOLDER_ASKED: &str = "@loader_path/hold.dylib";

/// Lays that library beside the driver. `false` if it is not there then.
fn lay_holder(beside: &Path) -> bool {
    let Some(ours) = HOLDER.get().and_then(|ours| fs::read(ours).ok()) else {
        return false;
    };
    let there = beside.join("hold.dylib");
    if fs::read(&there).is_ok_and(|theirs| theirs == ours) {
        return true;
    }
    // A new file in its place: a game that runs keeps the old one.
    let new = there.with_extension("new");
    let done = fs::write(&new, ours).is_ok() && crate::patient::rename(&new, &there).is_ok();
    if !done {
        let _ = fs::remove_file(&new);
    }
    done
}

/// Lets a game on any screen hide the menu bar, and has the driver load the
/// library that keeps the pointer. `None`: nothing to do, or it did not
/// work, and then the driver stays as it was.
fn mend_driver(wine: &Path) -> Option<()> {
    let folder = libraries_of(wine, QUICK.program)?.join("aarch64-unix");
    let driver = folder.join("winemac.so");
    let mut changed = fs::read(&driver).ok()?;
    let mut any = false;
    if let Some(cleared) = for_every_screen(changed.clone()) {
        (changed, any) = (cleared, true);
    }
    // Only the driver that is known, and only with the library beside it.
    let mut keeps = false;
    if on_every_screen(&changed) && lay_holder(&folder) {
        if let Some(asks) = with_library(changed.clone(), HOLDER_ASKED) {
            (changed, any) = (asks, true);
        }
        let asked = HOLDER_ASKED.as_bytes();
        keeps = changed.windows(asked.len()).any(|part| part == asked);
    }
    if !any {
        KEEPS_POINTER.store(keeps, Ordering::Relaxed);
        return None;
    }
    let new = driver.with_extension("new");
    let done = fs::write(&new, changed).is_ok()
        // A Mac runs nothing whose signature does not fit.
        && Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(&new)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
        // A new file in its place: a game that runs keeps the old one.
        && crate::patient::rename(&new, &driver).is_ok();
    if !done {
        let _ = fs::remove_file(&new);
    }
    KEEPS_POINTER.store(keeps && done, Ordering::Relaxed);
    done.then_some(())
}

/// Whether a driver has those instructions.
fn on_every_screen(driver: &[u8]) -> bool {
    FIRST_SCREEN
        .iter()
        .all(|(at, _, will)| driver.get(*at..*at + 4) == Some(&will[..]))
}

/// How a program of the Mac with 64 bits begins, and how long that
/// beginning is. Behind it come the things the system is told to do.
const MACH_O_64: [u8; 4] = [0xcf, 0xfa, 0xed, 0xfe];
const MACH_O_HEAD: usize = 32;
/// Load a library; load it if it is there; a part of the file.
const LOAD_LIBRARY: u32 = 0xc;
const LOAD_IF_THERE: u32 = 0x8000_0018;
const SEGMENT_64: u32 = 0x19;

/// A program of the Mac that also loads a library, if that one is there.
/// The request goes into the room that is left behind the others. `None`
/// if it is no such program, has no room, or asks for the library already.
fn with_library(mut program: Vec<u8>, asked: &str) -> Option<Vec<u8>> {
    let number = |program: &[u8], at: usize| {
        let four = program.get(at..at + 4)?;
        Some(u32::from_le_bytes(four.try_into().ok()?))
    };
    if program.get(..4) != Some(&MACH_O_64[..]) {
        return None;
    }
    let (count, size) = (number(&program, 16)?, number(&program, 20)? as usize);
    let end = MACH_O_HEAD + size;
    // The first thing that lies in the file behind the requests.
    let mut first = program.len();
    let mut at = MACH_O_HEAD;
    for _ in 0..count {
        let (kind, length) = (number(&program, at)?, number(&program, at + 4)? as usize);
        if length < 8 || at + length > end {
            return None;
        }
        if kind == LOAD_LIBRARY || kind == LOAD_IF_THERE {
            let name = at + number(&program, at + 8)? as usize;
            let name = program.get(name..at + length)?;
            let name = name.split(|byte| *byte == 0).next()?;
            if name == asked.as_bytes() {
                return None;
            }
        }
        if kind == SEGMENT_64 {
            for section in 0..number(&program, at + 64)? as usize {
                let place = number(&program, at + 72 + section * 80 + 48)? as usize;
                if place > 0 {
                    first = first.min(place);
                }
            }
        }
        at += length;
    }
    if at != end {
        return None;
    }
    // The name behind six numbers, closed by a zero, in steps of eight.
    let length = (24 + asked.len() + 1).div_ceil(8) * 8;
    let room = program.get(end..first)?;
    if room.len() < length || room[..length].iter().any(|byte| *byte != 0) {
        return None;
    }
    let mut request = Vec::with_capacity(length);
    request.extend(LOAD_IF_THERE.to_le_bytes());
    request.extend((length as u32).to_le_bytes());
    // Where the name begins, a time, and the versions of the library.
    for number in [24u32, 2, 0x1_0000, 0x1_0000] {
        request.extend(number.to_le_bytes());
    }
    request.extend(asked.as_bytes());
    request.resize(length, 0);
    program[end..end + length].copy_from_slice(&request);
    program[16..20].copy_from_slice(&(count + 1).to_le_bytes());
    program[20..24].copy_from_slice(&((size + length) as u32).to_le_bytes());
    Some(program)
}

/// The driver with those instructions. `None` if it is not the one they
/// were made for, or has them.
fn for_every_screen(mut driver: Vec<u8>) -> Option<Vec<u8>> {
    for (at, was, will) in FIRST_SCREEN {
        let there = driver.get_mut(at..at + 4)?;
        if *there != was {
            return None;
        }
        there.copy_from_slice(&will);
    }
    Some(driver)
}

/// The end of the answer mtld3d 0.19.1 gives to a game that asks by
/// Direct3D 8 what the graphics card can do, as it is and as it has to be,
/// with its place in the file. It leaves out that the card can draw into a
/// window, which every card says on Windows. Unreal II then takes the whole
/// of the main screen for itself, and the others go black.
const IN_A_WINDOW: (usize, [u8; 34], [u8; 34]) = (
    0x98bb,
    [
        0xf3, 0x0f, 0x11, 0x8e, 0xd0, 0, 0, 0, 0xeb, 0x05, 0xb8, 0x6c, 0x08, 0x76, 0x88, 0x81,
        0xc4, 0x34, 0x01, 0, 0, 0x5e, 0x5f, 0x5b, 0x5d, 0xc2, 0x10, 0, 0xcc, 0xcc, 0xcc, 0xcc,
        0xcc, 0xcc,
    ],
    // By way of the gap behind it, where the missing bit is added.
    [
        0xf3, 0x0f, 0x11, 0x8e, 0xd0, 0, 0, 0, 0xeb, 0x12, 0xb8, 0x6c, 0x08, 0x76, 0x88, 0x81,
        0xc4, 0x34, 0x01, 0, 0, 0x5e, 0x5f, 0x5b, 0x5d, 0xc2, 0x10, 0, 0x80, 0x4e, 0x0e, 0x08,
        0xeb, 0xed,
    ],
);

/// Lets the games of Direct3D 8 open in a window. `None` as above.
fn draw_in_windows(wine: &Path) -> Option<()> {
    let library = libraries_of(wine, QUICK.program)?.join("i386-windows/d3d8.dll");
    let changed = with_windows(fs::read(&library).ok()?)?;
    let new = library.with_extension("new");
    let done = fs::write(&new, changed).is_ok() && crate::patient::rename(&new, &library).is_ok();
    if !done {
        let _ = fs::remove_file(&new);
    }
    done.then_some(())
}

fn with_windows(mut library: Vec<u8>) -> Option<Vec<u8>> {
    let (at, was, will) = IN_A_WINDOW;
    let there = library.get_mut(at..at + was.len())?;
    if *there != was {
        return None;
    }
    there.copy_from_slice(&will);
    Some(library)
}

/// Every pixel of the screen is right for the games. The windows of a setup
/// would be half as large then, and Wine knows no such choice per program.
fn set_sharp(prefix: &Path, sharp: bool) {
    let mark = prefix.join(SHARP);
    if !cfg!(target_os = "macos") || mark.exists() == sharp || !prefix.join(READY).is_file() {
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

/// Lets Windows games see every controller as that of an Xbox, which is the
/// one they know. Wine hands those of the PlayStation through as they are
/// otherwise, and the games take no notice of them.
fn set_pads(prefix: &Path) {
    let mark = prefix.join(PADS);
    if mark.exists() || !prefix.join(READY).is_file() {
        return;
    }
    let mut change = wine(prefix);
    change.args([
        "reg",
        "add",
        r"HKLM\System\CurrentControlSet\Services\winebus",
        "/v",
        "DisableHidraw",
        "/t",
        "REG_DWORD",
        "/d",
        "1",
        "/f",
    ]);
    if run(change, &Cancel::default()).unwrap_or(false) {
        let _ = fs::write(mark, "");
        // It is read when Windows starts, and that has just happened.
        end_in(prefix);
    }
}

/// Lets a game ask for any size of the screen without the screen being set
/// to it: Wine says yes, and stretches the picture onto the screen as it is.
/// For a size that is really set, Wine's driver for the Mac takes every
/// screen away from all other programs first, and a second screen stays
/// black for as long as the game runs; the windows on it and Deck16's own
/// are out of reach behind it. Deck16 lays a game in a window without a
/// frame and asks for no other size, but a game may: with its own choice
/// for the full screen, or when it is started without Deck16.
fn set_modes(prefix: &Path) {
    let mark = prefix.join(MODES);
    if mark.exists() || !prefix.join(READY).is_file() {
        return;
    }
    let mut change = wine(prefix);
    // The key is called so for every system Wine runs on.
    change.args(["reg", "add", r"HKCU\Software\Wine\X11 Driver"]);
    change.args(["/v", "EmulateModeset", "/d", "Y", "/f"]);
    if run(change, &Cancel::default()).unwrap_or(false) {
        let _ = fs::write(mark, "");
        // The sizes a game is offered are made when Windows starts, and
        // that has just happened.
        end_in(prefix);
    }
}

/// The names of Windows' fonts, each with one of the same widths that most
/// systems have.
#[cfg(target_os = "linux")]
const STAND_INS: [(&str, &str); 3] = [
    ("Arial", "Liberation Sans"),
    ("Courier New", "Liberation Mono"),
    ("Times New Roman", "Liberation Serif"),
];

/// Gives a Windows folder something under the names of Windows' own fonts. A
/// Mac has these; without a single one of them the browser inside the
/// Unreal Tournament of 2014, which shows the statistics of a player, ends
/// itself. Wine leaves a name alone that the system does have a font for.
///
/// And a program inside a game that ends itself does so quietly: Wine's
/// window about it came up in front of the game.
#[cfg(target_os = "linux")]
fn set_fonts(prefix: &Path) {
    let mark = prefix.join(FONTS);
    if mark.exists() || !prefix.join(READY).is_file() {
        return;
    }
    let there = ["/usr/share/fonts", "/usr/local/share/fonts"]
        .into_iter()
        .any(|folder| has_file(Path::new(folder), "LiberationSans-Regular.ttf", 4));
    let mut text = String::from(
        "REGEDIT4\r\n\r\n[HKEY_CURRENT_USER\\Software\\Wine\\WineDbg]\r\n\
         \"ShowCrashDialog\"=dword:00000000\r\n\r\n\
         [HKEY_CURRENT_USER\\Software\\Wine\\Fonts\\Replacements]\r\n",
    );
    for (name, stand_in) in STAND_INS {
        // Wine has this one of its own.
        let stand_in = if there { stand_in } else { "Tahoma" };
        text.push_str(&format!("\"{name}\"=\"{stand_in}\"\r\n"));
    }
    let told = prefix.join(DRIVE).join("windows/temp/deck16-fonts.reg");
    if fs::write(&told, text).is_err() {
        return;
    }
    let mut change = wine(prefix);
    change.args(["reg", "import", r"C:\windows\temp\deck16-fonts.reg"]);
    if run(change, &Cancel::default()).unwrap_or(false) {
        let _ = fs::write(mark, "");
    }
    let _ = fs::remove_file(told);
}

/// Whether a file of this name is in a folder or in one of those within.
#[cfg(target_os = "linux")]
fn has_file(folder: &Path, name: &str, within: u32) -> bool {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    all.map(|entry| entry.path()).any(|path| {
        path.file_name().is_some_and(|own| own == name)
            || within > 0 && path.is_dir() && has_file(&path, name, within - 1)
    })
}

/// The films of the game of 2014 under Mach9. The part that turns their
/// colours into those of a screen gets stripes of them wrong, yellow and
/// violet over the whole picture. The library beside the game puts that
/// right; without it the films are kept away by naming one that does not do
/// this work, and the screen is black while the game loads.
fn set_films(prefix: &Path) {
    let mark = prefix.join(FILMS);
    let away = NEARER.get().is_none();
    if mark.exists() == away
        || !prefix.ends_with("ut4")
        || !prefix.join(READY).is_file()
        || build_of(prefix).id != QUICK.id
    {
        return;
    }
    let library = match away {
        true => r"C:\windows\system32\winegstreamer.dll",
        false => r"C:\windows\system32\colorcnv.dll",
    };
    let mut change = wine(prefix);
    change.args([
        "reg",
        "add",
        r"HKLM\Software\Classes\CLSID\{98230571-0087-4204-B020-3282538E57D3}\InprocServer32",
        "/ve",
        "/d",
        library,
        "/f",
    ]);
    if run(change, &Cancel::default()).unwrap_or(false) {
        let _ = match away {
            true => fs::write(mark, ""),
            false => fs::remove_file(mark),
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
    let build = wanted(&root, game);
    let metal = build.id == METAL.id;
    let target = root.join(build.folder);
    let prefix = root.join(game);
    let is_made = || prefix.join(READY).is_file() && build_of(&prefix).id == build.id;
    let fits = || match build.id {
        id if id == LINUX.id => prefix.join(DXVK_READY).is_file(),
        _ => !metal || prefix.join(DXMT_READY).is_file(),
    };
    if is_made() && is_whole(&target, build) && fits() {
        return Ok(());
    }
    if cfg!(target_os = "macos") && build.id != QUICK.id && !can_translate() {
        return Err(InstallError::NoRosetta("Wine".to_owned()));
    }
    // Two games at once would fetch the same Wine into the same folder.
    // The second one waits here, and finds it there afterwards.
    let _turn = Turn::wait(TURN, cancel)?;
    fs::create_dir_all(&root).map_err(write_error(&root))?;
    mend(&root, game);
    if let Some(free) = crate::install::free_space(&root).filter(|free| *free < SPACE) {
        return Err(InstallError::NoSpace {
            needed: SPACE,
            free,
        });
    }
    let downloads = root.with_file_name(DOWNLOADS_DIR_NAME);
    bring_wine(build, &target, &downloads, cancel, tell)?;
    steady(&target.join(build.program));
    // From here on it is the one that runs, and the one before it stays.
    let data_dir = root.parent().ok_or(InstallError::NoPlace)?;
    versions::note(data_dir, build.id, build.version, &target, build.program);
    tell(at(Step::SetUpWine, 620));
    if !prefix.join(READY).is_file() {
        make(build, &prefix, cancel)?;
    } else if !is_made() {
        move_over(build, &prefix, cancel, tell)?;
    }
    if (metal || build.id == LINUX.id) && !fit(&prefix) {
        return Err(InstallError::WrongFile("github.com".to_owned()));
    }
    tell(at(Step::SetUpWine, 1000));
    Ok(())
}

/// Whether a game that is installed here has to be moved to another Wine
/// before it starts: a newer Deck16 has a better one for it, or the user
/// went back to the one before.
pub fn has_to_move(game: &str) -> bool {
    let Some(root) = root(&play::environment).filter(|_| runs(game)) else {
        return false;
    };
    let prefix = root.join(game);
    let build = wanted(&root, game);
    prefix.join(READY).is_file()
        && (build_of(&prefix).id != build.id || !is_whole(&root.join(build.folder), build))
}

/// Makes a Windows folder.
fn make(build: &Build, prefix: &Path, cancel: &Cancel) -> Result<(), InstallError> {
    let home = prefix.join("home");
    fs::create_dir_all(&home).map_err(write_error(&home))?;
    let mut boot = wine_by(build, prefix);
    boot.args(["wineboot", "-u"]);
    if cfg!(target_os = "linux") {
        // Without a screen it shows no window of its own while it works.
        boot.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    }
    if !run(boot, cancel)? {
        return Err(InstallError::Write {
            path: prefix.to_owned(),
            source: std::io::Error::other("Wine could not make its Windows folder"),
        });
    }
    let ready = prefix.join(READY);
    let quick = build.id == QUICK.id;
    fs::write(&ready, if quick { QUICK_MADE } else { VERSION }).map_err(write_error(&ready))
}

/// Gives a game a Windows folder of another Wine, with everything that came
/// into the one it has: the game, its settings and saves, and what it wrote
/// into the registry, its key among it. That is only copied, never looked
/// at. The folder the game has stays as it is until the new one is whole,
/// so whatever goes wrong, the game runs as before.
fn move_over(
    build: &Build,
    prefix: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    let (coming, before) = beside_it(prefix);
    let clear = |folder: &Path| match folder.symlink_metadata() {
        Ok(_) => fs::remove_dir_all(folder).map_err(write_error(folder)),
        Err(_) => Ok(()),
    };
    clear(&coming)?;
    // Both have to be at rest: the registry is in memory while one runs.
    end_in(prefix);
    let moved = (|| {
        make(build, &coming, cancel)?;
        end_with(build, &coming);
        tell(at(Step::SetUpWine, 850));
        let users = coming.join(DRIVE).join("users");
        let user = user_in(&users);
        for name in [DRIVE, "home"] {
            add_missing(&prefix.join(name), &coming.join(name), true, cancel)?;
        }
        if let Some(user) = user {
            one_user(&users, &user, cancel)?;
        }
        for name in ["system.reg", "user.reg"] {
            let (from, to) = (prefix.join(name), coming.join(name));
            let old = fs::read(&from).map_err(write_error(&from))?;
            let new = fs::read(&to).map_err(write_error(&to))?;
            fs::write(&to, with_registry_of(&old, new)).map_err(write_error(&to))?;
        }
        tell(at(Step::SetUpWine, 950));
        clear(&before)?;
        cancel.check()?;
        crate::patient::rename(prefix, &before).map_err(write_error(&before))?;
        crate::patient::rename(&coming, prefix).map_err(|error| {
            let _ = crate::patient::rename(&before, prefix);
            write_error(prefix)(error)
        })
    })();
    if moved.is_err() {
        end_with(build, &coming);
        let _ = clear(&coming);
        return moved;
    }
    // Everything in it is in the new one too.
    let _ = clear(&before);
    Ok(())
}

/// The folder of the one user of a Windows folder that is new.
fn user_in(users: &Path) -> Option<PathBuf> {
    others(users, None).into_iter().next()
}

/// The folders of users, without what is for all of them and without one.
fn others(users: &Path, not: Option<&Path>) -> Vec<PathBuf> {
    fs::read_dir(users)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|user| user.file_name() != "Public")
        .map(|user| user.path())
        .filter(|user| user.is_dir() && Some(user.as_path()) != not)
        .collect()
}

/// CodeWeavers' Wine calls its user "crossover", and the others take the
/// name from the Mac. What belonged to the one before is given to `user`,
/// else the game would begin as if it had never been played.
fn one_user(users: &Path, user: &Path, cancel: &Cancel) -> Result<(), InstallError> {
    for before in others(users, Some(user)) {
        add_missing(&before, user, false, cancel)?;
        fs::remove_dir_all(&before).map_err(write_error(&before))?;
    }
    Ok(())
}

/// The folders [`move_over`] works with, beside the one of the game.
fn beside_it(prefix: &Path) -> (PathBuf, PathBuf) {
    let name = prefix.file_name().unwrap_or_default().to_string_lossy();
    (
        prefix.with_file_name(format!("{COMING}{name}")),
        prefix.with_file_name(format!("{BEFORE}{name}")),
    )
}

/// Puts a game right whose move was cut off between its last two steps, as
/// by a power cut. Anything else that is left of one is cleared away.
fn mend(root: &Path, game: &str) {
    let prefix = root.join(game);
    let (coming, before) = beside_it(&prefix);
    if before.is_dir() {
        if prefix.join(READY).is_file() {
            let _ = fs::remove_dir_all(&before);
        } else if !prefix.exists() {
            let _ = crate::patient::rename(&before, &prefix);
        }
    }
    if coming.is_dir() {
        let _ = fs::remove_dir_all(&coming);
    }
}

/// The same for every game. For the start of Deck16, before it looks which
/// games there are.
pub fn mend_all(data_dir: &Path) {
    for game in QUICK_GAMES {
        mend(&data_dir.join(DIR_NAME), game);
    }
}

/// Everything as it is, and as a clone where the disk can do that. The tool
/// of Linux does so by itself.
const CLONE: &str = if cfg!(target_os = "macos") {
    "-Rcp"
} else {
    "-Rp"
};

/// Brings what one folder has and another lacks, and nothing over anything.
/// On the disks of a Mac a copy takes neither time nor room. `outer`: the
/// folder Windows is in, which every Wine has of its own.
fn add_missing(from: &Path, to: &Path, outer: bool, cancel: &Cancel) -> Result<(), InstallError> {
    for entry in fs::read_dir(from).into_iter().flatten() {
        cancel.check()?;
        let entry = entry.map_err(write_error(from))?;
        if outer && entry.file_name().eq_ignore_ascii_case("windows") {
            continue;
        }
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        match to.symlink_metadata() {
            Ok(there) => {
                if there.is_dir() && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    add_missing(&from, &to, false, cancel)?;
                }
            }
            Err(_) => {
                let mut copy = Command::new("/bin/cp");
                copy.arg(CLONE).arg(&from).arg(&to);
                if !run(copy, cancel)? {
                    return Err(InstallError::Write {
                        path: to,
                        source: std::io::Error::other("not everything could be copied"),
                    });
                }
            }
        }
    }
    Ok(())
}

/// Adds to one of the files Wine keeps its registry in what programs wrote
/// into that of another Wine. What Windows and Wine themselves have there
/// stays out.
fn with_registry_of(old: &[u8], mut new: Vec<u8>) -> Vec<u8> {
    const NOT: [&[u8]; 8] = [
        b"microsoft",
        b"wine",
        b"classes",
        b"policies",
        b"clients",
        b"khronos",
        b"odbc",
        b"registeredapplications",
    ];
    /// The name of the key a line begins, in small letters.
    fn key(line: &[u8]) -> Option<Vec<u8>> {
        let end = line.iter().rposition(|byte| *byte == b']')?;
        (line.first() == Some(&b'[')).then(|| line[1..end].to_ascii_lowercase())
    }
    let is_of_a_program = |key: &[u8]| {
        let Some(rest) = key.strip_prefix(br"software\\".as_slice()) else {
            return false;
        };
        let rest = rest
            .strip_prefix(br"wow6432node\\".as_slice())
            .unwrap_or(rest);
        let first = rest.split(|byte| *byte == b'\\').next().unwrap_or(rest);
        first != b"wow6432node" && !NOT.contains(&first)
    };
    let there: BTreeSet<Vec<u8>> = new.split(|byte| *byte == b'\n').filter_map(key).collect();
    let mut wanted = false;
    for line in old.split_inclusive(|byte| *byte == b'\n') {
        if let Some(key) = key(line) {
            wanted = is_of_a_program(&key) && !there.contains(&key);
            if wanted {
                new.push(b'\n');
            }
        }
        if wanted {
            new.extend_from_slice(line);
        }
    }
    new
}

/// Fetches a Wine and unpacks it into its folder.
fn fetch_wine(
    build: &Build,
    target: &Path,
    downloads: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    {
        let (size, sha256, _) = build.file;
        let from = (size, sha256, &*places(&build.file));
        let file = fetch_from(from, downloads, Step::LoadWine, cancel, &mut |now| {
            tell(Progress {
                overall: now.overall * 3 / 10,
                ..now
            });
        })?;
        let libraries = match build.libraries {
            Some((wanted, folder)) => {
                let file = fetch(wanted, downloads, Step::LoadWine, cancel, &mut |now| {
                    tell(Progress {
                        overall: 300 + now.overall * 2 / 10,
                        ..now
                    });
                })?;
                Some((file, folder))
            }
            None => None,
        };
        tell(at(Step::Unpack, 520));
        let scratch = Scratch::beside(target, "wine")?;
        // With the system's own tool: there are links among the libraries,
        // which Deck16 never makes from an archive. These files are known.
        unpack(&file, &scratch.0, None, cancel)?;
        if !scratch.0.join(build.program).is_file() {
            return Err(InstallError::WrongFile("github.com".to_owned()));
        }
        if let Some((file, folder)) = &libraries {
            unpack(file, &scratch.0, Some(folder), cancel)?;
            let to = scratch.0.join(LIBRARIES);
            crate::patient::rename(scratch.0.join(folder), &to).map_err(write_error(&to))?;
            // What was around the libraries, now empty.
            if let Some(around) = Path::new(folder).components().next() {
                let _ = fs::remove_dir_all(scratch.0.join(around));
            }
        }
        if target.symlink_metadata().is_ok() {
            fs::remove_dir_all(target).map_err(write_error(target))?;
        }
        crate::patient::rename(&scratch.0, target).map_err(write_error(target))?;
        let _ = fs::remove_file(file);
        if let Some((file, _)) = libraries {
            let _ = fs::remove_file(file);
        }
    }
    Ok(())
}

/// Where the parts of Wine lie that it loads by name.
fn libraries_of(wine: &Path, program: &str) -> Option<PathBuf> {
    let program = program
        .split('/')
        .fold(wine.to_owned(), |at, part| at.join(part));
    Some(program.parent()?.parent()?.join("lib/wine"))
}

/// One file of DXMT has to lie in the Windows folder of the game too, and
/// it has to be the one of the Wine that runs the game. So it is laid there
/// again whenever another version of that Wine is used. `false`: it is not
/// to be found.
fn fit(prefix: &Path) -> bool {
    let build = build_of(prefix);
    if std::ptr::eq(build, &LINUX) && prefix.join(READY).is_file() {
        return fit_dxvk(prefix);
    }
    if !std::ptr::eq(build, &METAL) || !prefix.join(READY).is_file() {
        return true;
    }
    let (wine, program) = place(prefix.parent().unwrap_or(prefix), build);
    let wanted = fs::read(wine.join(DXMT_READY)).unwrap_or_default();
    let mark = prefix.join(DXMT_READY);
    if !wanted.is_empty() && fs::read(&mark).is_ok_and(|there| there == wanted) {
        return true;
    }
    let Some(libraries) = libraries_of(&wine, &program) else {
        return false;
    };
    let from = libraries.join("x86_64-windows/winemetal.dll");
    let to = prefix.join(DRIVE).join("windows/system32/winemetal.dll");
    if !from.is_file() {
        return false;
    }
    // Not over the old file: it may be a link.
    let _ = fs::remove_file(&to);
    fs::copy(&from, &to).is_ok() && fs::write(mark, wanted).is_ok()
}

/// The same for DXVK, of which all has to lie in the Windows folder: in its
/// two folders for the system, one for programs of 32 bits.
fn fit_dxvk(prefix: &Path) -> bool {
    let (wine, _) = place(prefix.parent().unwrap_or(prefix), &LINUX);
    let wanted = fs::read(wine.join(DXVK_READY)).unwrap_or_default();
    let mark = prefix.join(DXVK_READY);
    if wanted.is_empty() {
        return false;
    }
    if fs::read(&mark).is_ok_and(|there| there == wanted) {
        return true;
    }
    let windows = prefix.join(DRIVE).join("windows");
    let all = [("x64", "system32"), ("x32", "syswow64")];
    let laid = all.iter().all(|(from, into)| {
        DXVK_PARTS.iter().all(|part| {
            let name = format!("{part}.dll");
            let to = windows.join(into).join(&name);
            // Not over the old file: it may be a link.
            let _ = fs::remove_file(&to);
            fs::copy(wine.join(DXVK_FOLDER).join(from).join(name), &to).is_ok()
        })
    });
    laid && fs::write(mark, wanted).is_ok()
}

/// The part of Wine that switches a 32-bit Windows program to 64-bit code
/// and back, for every call into the system. It does so with far jumps, and
/// Rosetta, which runs Wine on a Mac with Apple's own chips, now and then
/// misses such a jump: the program then crashes, Unreal Tournament 3 at
/// three of four starts. Far calls and far returns it does not miss, and
/// CodeWeavers' Wine takes those on such a Mac too. So the file of the one
/// Wine build this is known for is changed to do the same, 72 bytes.
const WOW64CPU: &str = "lib/wine/x86_64-windows/wow64cpu.dll";
const WOW64CPU_SHA256: (&str, &str) = (
    "cbbf4d054d5488e19d82ea24e7c280c3408ee43b00fce708d1b559acada9d21e",
    "4c52ab1f84e5fcf0b0c9bf6bc0cbd563ac2c4910627bdb66213daa542074a899",
);

/// The part of Wine that hands OpenGL to 32-bit programs. Those cannot
/// reach what OpenGL lays above their four gigabytes, so each buffer a
/// program opens is copied in, and copied out again when it is closed: the
/// whole of it, even where the program said that it only writes, and which
/// few bytes. Unreal Tournament 3 opens about 1200 buffers for one picture,
/// half a megabyte each. In the file of the one Wine build this is known
/// for, only what was announced is copied now. At the same place of a match
/// that doubles the pictures a second, or better.
const OPENGL32: &str = "lib/wine/x86_64-unix/opengl32.so";
const OPENGL32_SHA256: (&str, &str) = (
    "398802b46fa792cc416dfd0da491f5405188948ca320f750db741eb14c9cae97",
    "d6d84c30e178f3876dbac06a87dbfb64c77e0f0be9e0e633f2580e993420bb33",
);

/// Makes 32-bit programs steady and quicker in the Wine whose program is
/// `wine`, where that is needed and known. Changes nothing anywhere else.
fn steady(wine: &Path) {
    if Arch::current() != Arch::Arm64 {
        return;
    }
    // From bin/wine to the folder with lib.
    let Some(root) = wine.parent().and_then(Path::parent) else {
        return;
    };
    let changes: [(&str, Change); 2] = [(WOW64CPU, far_calls), (OPENGL32, fewer_copies)];
    for (name, change) in changes {
        let file = root.join(name);
        let Some(changed) = fs::read(&file).ok().and_then(change) else {
            continue;
        };
        // Beside it first, so that a half written file is never the one used.
        let new = file.with_extension("deck16");
        if fs::write(&new, changed).is_ok() {
            let _ = crate::patient::rename(&new, &file);
        }
    }
}

/// Gives the changed file, if the bytes are those it is known for.
type Change = fn(Vec<u8>) -> Option<Vec<u8>>;

/// See [`OPENGL32`].
fn fewer_copies(mut bytes: Vec<u8>) -> Option<Vec<u8>> {
    use sha2::{Digest, Sha256};
    let (before, after) = OPENGL32_SHA256;
    if crate::extract::hex(&Sha256::digest(&bytes)) != before {
        return None;
    }
    const PAGE: usize = 0x95000;
    let page = |bytes: &[u8]| Sha256::digest(&bytes[PAGE..PAGE + 0x1000]);
    let signed = page(&bytes);
    // What does not need the room of the old code is filled with "nothing".
    let mut lay = |at: usize, end: usize, code: &[u8]| {
        bytes[at..end].fill(0x90);
        bytes[at..at + code.len()].copy_from_slice(code);
    };
    // 1. Opening. On closing, all of it is written back only if the program
    //    writes and does not announce what (access & 0x12 == 2). It is not
    //    filled first if the program throws away what was in it (& 0xC), or
    //    only writes, and waits for nobody (& 0x31 == 0x30).
    lay(
        0x95018,
        0x95081,
        &[
            0x48, 0x8b, 0x45, 0xd0, // mov rax, [size]
            0x31, 0xc9, // xor ecx, ecx
            0x44, 0x89, 0xea, 0x83, 0xe2, 0x12, 0x83, 0xfa, 0x02, // access & 0x12 == 2
            0x48, 0x0f, 0x44, 0xc8, // cmove rcx, rax
            0x48, 0x89, 0x4b, 0x40, // what is written back
            0x41, 0xf6, 0xc5, 0x0c, // access & 0xC
            0x0f, 0x85, 0x8d, 0x00, 0x00, 0x00, // jne: do not fill
            0x44, 0x89, 0xea, 0x83, 0xe2, 0x31, 0x83, 0xfa, 0x30, // access & 0x31 == 0x30
            0x0f, 0x84, 0x7e, 0x00, 0x00, 0x00, // je: do not fill
            0xe9, 0x66, 0x00, 0x00, 0x00, // jmp: fill
        ],
    );
    // 2. Announcing: exactly that piece is copied out, in the room of code
    //    for Vulkan, which is never reached on a Mac.
    lay(
        0x95822,
        0x958be,
        &[
            0x4d, 0x89, 0xf5, // mov r13, r14: where it begins
            0x48, 0x8b, 0x5d, 0xc8, // mov rbx, [length]
            0x4c, 0x8b, 0x75, 0xd0, // mov r14, [rbp-0x30]
            0x49, 0x8b, 0x7c, 0x24, 0x30, // mov rdi, OpenGL's own
            0x49, 0x8b, 0x74, 0x24, 0x38, // mov rsi, the program's
            0x48, 0x39, 0xf7, // cmp rdi, rsi
            0x0f, 0x84, 0xb7, 0xff, 0xff, 0xff, // je: the same, nothing to do
            0x4c, 0x01, 0xef, 0x4c, 0x01, 0xee, // both from where it begins
            0x48, 0x89, 0xda, // mov rdx, rbx
            0xe8, 0x29, 0x14, 0x00, 0x00, // call memcpy
            0xe9, 0xa4, 0xff, 0xff, 0xff, // jmp: on as before
        ],
    );
    // 3. The sum of that page in the signature of the file, without which
    //    macOS does not load it.
    let sum = page(&bytes);
    let at = bytes.windows(32).position(|part| part == &signed[..])?;
    bytes[at..at + 32].copy_from_slice(&sum);
    (crate::extract::hex(&Sha256::digest(&bytes)) == after).then_some(bytes)
}

/// The changed file, if `bytes` is the one it is known for.
fn far_calls(mut bytes: Vec<u8>) -> Option<Vec<u8>> {
    use sha2::{Digest, Sha256};
    let (before, after) = WOW64CPU_SHA256;
    if crate::extract::hex(&Sha256::digest(&bytes)) != before {
        return None;
    }
    // Offsets in the file, which are those in .text as well.
    let relative = |from: i64, to: i64| ((to - from) as i32).to_le_bytes();
    let mut change = |at: usize, old: &[u8], new: &[u8]| -> Option<()> {
        (bytes.get(at..at + old.len())? == old && old.len() == new.len()).then(|| {
            bytes[at..at + new.len()].copy_from_slice(new);
        })
    };
    // 1. Where 64-bit code is entered: take off what the far call put on
    //    the stack, in the room before the entry of system calls.
    let mut entry = vec![0x83, 0xc4, 0x08, 0xe9];
    entry.extend(relative(0x110c, 0x1214));
    entry.extend([0x90, 0x83, 0xc4, 0x08]);
    change(0x1104, &[0x90; 12], &entry)?;
    // 2. The two ways in, built at start: far call instead of far jump.
    change(0x14c2, &[0xb9, 0xff, 0x2d, 0, 0], &[0xb9, 0xff, 0x1d, 0, 0])?;
    change(0x14f9, &[0xc6, 0x40, 0x01, 0x2d], &[0xc6, 0x40, 0x01, 0x1d])?;
    // 3. Where they lead: system calls to 0x110d, calls of Wine to 0x1104.
    let mut syscall = vec![0x48, 0x8d, 0x1d];
    syscall.extend(relative(0x13f6, 0x110d));
    change(
        0x13ef,
        &[0x48, 0x8d, 0x1d, 0x1a, 0xfd, 0xff, 0xff],
        &syscall,
    )?;
    let mut unix = vec![0x48, 0x8d, 0x0d];
    unix.extend(relative(0x152c, 0x1104));
    change(0x1525, &[0x48, 0x8d, 0x0d, 0xe8, 0xfc, 0xff, 0xff], &unix)?;
    // 4. Back to 32-bit with a far return, from a piece of code in the
    //    room after BTCpuResetToConsistentState.
    let back: [u8; 32] = [
        0x45, 0x8b, 0xb5, 0xc4, 0, 0, 0, // mov r14d, [r13+0xc4]
        0x4c, 0x87, 0xf4, // xchg rsp, r14
        0x48, 0x83, 0xec, 0x10, // sub rsp, 16
        0x41, 0x8b, 0x56, 0x04, // mov edx, [r14+4]
        0x48, 0x89, 0x54, 0x24, 0x08, // mov [rsp+8], rdx
        0x41, 0x8b, 0x16, // mov edx, [r14]
        0x48, 0x89, 0x14, 0x24, // mov [rsp], rdx
        0x48, 0xcb, // retfq
    ];
    change(0x1898, &[0x90; 32], &back)?;
    for at in [0x11a6, 0x128f] {
        let mut jump = vec![0xe9];
        jump.extend(relative(at as i64 + 5, 0x1898));
        jump.extend([0x90; 8]);
        let old = [
            0x45, 0x8b, 0xb5, 0xc4, 0, 0, 0, 0x4c, 0x87, 0xf4, 0x41, 0xff, 0x2e,
        ];
        change(at, &old, &jump)?;
    }
    (crate::extract::hex(&Sha256::digest(&bytes)) == after).then_some(bytes)
}

/// Puts DXMT where its makers say: its files take the place of Wine's own
/// Direct3D 11 in this Wine, which no other game uses. The one of them that
/// goes into the Windows folder of the game as well is laid by [`fit`].
fn add_metal(wine: &Path, downloads: &Path, cancel: &Cancel) -> Result<(), InstallError> {
    let file = fetch(DXMT, downloads, Step::LoadWine, cancel, &mut |_| {})?;
    let scratch = Scratch::beside(&wine.join("dxmt"), "dxmt")?;
    unpack(&file, &scratch.0, None, cancel)?;
    let from = scratch.0.join(DXMT_VERSION);
    let libraries = libraries_of(wine, METAL.program).ok_or(InstallError::NoPlace)?;
    let windows = from.join("x86_64-windows");
    let mut copies = vec![(
        from.join("x86_64-unix/winemetal.so"),
        libraries.join("x86_64-unix/winemetal.so"),
    )];
    for name in ["winemetal.dll", "d3d11.dll", "dxgi.dll", "d3d10core.dll"] {
        copies.push((
            windows.join(name),
            libraries.join("x86_64-windows").join(name),
        ));
    }
    for (from, to) in copies {
        if !from.is_file() {
            return Err(InstallError::WrongFile("github.com".to_owned()));
        }
        // Not over the old file: it may be a link.
        let _ = fs::remove_file(&to);
        fs::copy(&from, &to).map_err(write_error(&to))?;
    }
    let ready = wine.join(DXMT_READY);
    fs::write(&ready, DXMT_VERSION).map_err(write_error(&ready))?;
    let _ = fs::remove_file(file);
    Ok(())
}

/// Unpacks DXVK into this Wine, from where [`fit`] lays it into the Windows
/// folders.
fn add_dxvk(wine: &Path, downloads: &Path, cancel: &Cancel) -> Result<(), InstallError> {
    let (size, sha256, _) = DXVK;
    let from = (size, sha256, &*places(&DXVK));
    let file = fetch_from(from, downloads, Step::LoadWine, cancel, &mut |_| {})?;
    let to = wine.join(DXVK_FOLDER);
    let scratch = Scratch::beside(&to, "dxvk")?;
    unpack(&file, &scratch.0, None, cancel)?;
    let from = scratch.0.join(format!("dxvk-{DXVK_VERSION}"));
    if !from.join("x64/d3d11.dll").is_file() || !from.join("x32/d3d8.dll").is_file() {
        return Err(InstallError::WrongFile("github.com".to_owned()));
    }
    let _ = fs::remove_dir_all(&to);
    crate::patient::rename(&from, &to).map_err(write_error(&to))?;
    let ready = wine.join(DXVK_READY);
    fs::write(&ready, DXVK_VERSION).map_err(write_error(&ready))?;
    let _ = fs::remove_file(file);
    Ok(())
}

/// Lays the newer Direct3D over that of Mach9. The part for Direct3D 8 goes
/// where the other one looks for its own, and from there into every Windows
/// folder that is made.
fn add_mtld3d(wine: &Path, downloads: &Path, cancel: &Cancel) -> Result<(), InstallError> {
    let (size, sha256, _) = MTLD3D;
    let from = (size, sha256, &*places(&MTLD3D));
    let file = fetch_from(from, downloads, Step::LoadWine, cancel, &mut |_| {})?;
    let scratch = Scratch::beside(&wine.join("mtld3d"), "mtld3d")?;
    unpack(&file, &scratch.0, None, cancel)?;
    let libraries = libraries_of(wine, QUICK.program).ok_or(InstallError::NoPlace)?;
    let direct3d = libraries.join("d3d9/mtld3d");
    for (name, into) in [
        ("i386-windows/mtld3d.dll", &direct3d),
        ("i386-windows/d3d9.dll", &direct3d),
        ("i386-windows/d3d8.dll", &libraries),
        ("aarch64-windows/mtld3d.dll", &direct3d),
        ("aarch64-windows/d3d9.dll", &direct3d),
        ("aarch64-unix/mtld3d.so", &direct3d),
    ] {
        let (from, to) = (scratch.0.join("wine").join(name), into.join(name));
        if !from.is_file() || !to.is_file() {
            return Err(InstallError::WrongFile("github.com".to_owned()));
        }
        let _ = fs::remove_file(&to);
        fs::copy(&from, &to).map_err(write_error(&to))?;
    }
    let ready = wine.join(MTLD3D_READY);
    fs::write(&ready, MTLD3D_VERSION).map_err(write_error(&ready))?;
    let _ = fs::remove_file(file);
    Ok(())
}

/// Unpacks a file that is known, or one folder of it, with the system's own
/// tool.
fn unpack(
    file: &Path,
    into: &Path,
    only: Option<&str>,
    cancel: &Cancel,
) -> Result<(), InstallError> {
    let mut unpack = Command::new("/usr/bin/tar");
    unpack.arg("-xf").arg(file).arg("-C").arg(into);
    // What plays films is large, and no game here shows one with it.
    unpack.args(["--exclude", "GStreamer.framework"]);
    // Only for those who build programs with Mach9, or test it.
    for part in [
        "^wine/include",
        "^wine/lib/wine/tests",
        "^wine/lib/wine/*/*.a",
    ] {
        unpack.args(["--exclude", part]);
    }
    unpack.args(only);
    if run(unpack, cancel)? {
        Ok(())
    } else {
        Err(InstallError::WrongFile("github.com".to_owned()))
    }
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

    #[cfg(target_os = "macos")]
    #[test]
    fn a_build_is_held_back_with_all_it_starts() {
        let all = "    1     0  37 /sbin/launchd\n\
                   \x20 20     1  31 C:\\python.exe Z:\\Users\\a b\\Ports\\uc\\setup.py\n\
                   \x20 21    20  31 C:\\ninja.exe\n\
                   \x20 22    21   4 C:\\clang.exe x.c\n\
                   \x20 30     1  47 C:\\game.exe\n";
        let folder = "/Users/a b/ports/uc";
        assert_eq!(to_change(all, folder, true), [20, 21]);
        assert_eq!(to_change(all, folder, false), [22]);
        assert!(to_change(all, "/Users/other", true).is_empty());
    }

    #[test]
    fn our_library_is_laid_over_an_older_one_and_never_over_another() {
        let mark: Vec<u8> = NEARER_MARK
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let (old, new) = (
            [b"1".as_slice(), &mark].concat(),
            [b"2".as_slice(), &mark].concat(),
        );
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join(NEARER_NAME);
        assert!(laid(&old, &target, is_nearer));
        assert!(laid(&new, &target, is_nearer));
        assert_eq!(fs::read(&target).unwrap(), new);
        fs::write(&target, "somebody else's").unwrap();
        assert!(!laid(&new, &target, is_nearer));
        assert_eq!(fs::read(&target).unwrap(), b"somebody else's");
    }

    #[test]
    fn only_the_driver_that_is_known_is_changed_and_only_once() {
        let mut driver = vec![0; 0x16000];
        assert_eq!(for_every_screen(driver.clone()), None);
        for (at, was, _) in FIRST_SCREEN {
            driver[at..at + 4].copy_from_slice(&was);
        }
        let changed = for_every_screen(driver).unwrap();
        for (at, _, will) in FIRST_SCREEN {
            assert_eq!(changed[at..at + 4], will);
        }
        assert_eq!(for_every_screen(changed), None);
        assert_eq!(for_every_screen(Vec::new()), None);

        let (at, was, will) = IN_A_WINDOW;
        let mut library = vec![0; 0xa000];
        assert_eq!(with_windows(library.clone()), None);
        library[at..at + was.len()].copy_from_slice(&was);
        let changed = with_windows(library).unwrap();
        assert_eq!(changed[at..at + will.len()], will);
        assert_eq!(with_windows(changed), None);
    }

    /// A program of the Mac as small as it gets: one part with one piece
    /// that begins at `first`, and nothing but zeros up to there.
    fn small_program(first: u32) -> Vec<u8> {
        let mut program = vec![0; first as usize + 16];
        program[..4].copy_from_slice(&MACH_O_64);
        program[16..20].copy_from_slice(&1u32.to_le_bytes());
        program[20..24].copy_from_slice(&152u32.to_le_bytes());
        program[32..36].copy_from_slice(&SEGMENT_64.to_le_bytes());
        program[36..40].copy_from_slice(&152u32.to_le_bytes());
        program[96..100].copy_from_slice(&1u32.to_le_bytes());
        program[104 + 48..104 + 52].copy_from_slice(&first.to_le_bytes());
        program
    }

    #[test]
    fn a_program_of_the_mac_is_made_to_load_another_library() {
        let asked = "@loader_path/hold.dylib";
        let changed = with_library(small_program(256), asked).unwrap();
        assert_eq!(changed[16..20], 2u32.to_le_bytes());
        assert_eq!(changed[20..24], 200u32.to_le_bytes());
        assert_eq!(changed[184..188], LOAD_IF_THERE.to_le_bytes());
        assert_eq!(changed[188..192], 48u32.to_le_bytes());
        assert_eq!(changed[192..196], 24u32.to_le_bytes());
        assert_eq!(&changed[208..208 + asked.len()], asked.as_bytes());
        assert_eq!(changed[208 + asked.len()], 0);
        // What follows stays where it was, and so does its length.
        assert_eq!(changed.len(), small_program(256).len());
        // Once is enough.
        assert_eq!(with_library(changed.clone(), asked), None);
        assert!(with_library(changed, "@loader_path/other.dylib").is_none());
    }

    #[test]
    fn a_program_without_room_stays_as_it_is() {
        let asked = "@loader_path/hold.dylib";
        // 184 bytes are taken, 47 are left, 48 are needed.
        assert_eq!(with_library(small_program(231), asked), None);
        assert!(with_library(small_program(232), asked).is_some());
        // Something lies in the room already.
        let mut full = small_program(256);
        full[190] = 1;
        assert_eq!(with_library(full, asked), None);
        // Not a program of the Mac at all.
        assert_eq!(with_library(vec![0; 400], asked), None);
        assert_eq!(with_library(Vec::new(), asked), None);
    }

    #[test]
    fn only_a_driver_with_the_instructions_counts_as_known() {
        let mut driver = vec![0; 0x16000];
        assert!(!on_every_screen(&driver));
        for (at, _, will) in FIRST_SCREEN {
            driver[at..at + 4].copy_from_slice(&will);
        }
        assert!(on_every_screen(&driver));
        assert!(!on_every_screen(&[]));
    }

    #[test]
    fn paths_in_the_windows_folder_go_by_drive_c() {
        let inside = Path::new("/h/windows/ut3/drive_c/Games/.deck16-UT3/disc/UT3.msi");
        assert_eq!(
            windows_path(inside),
            "C:\\Games\\.deck16-UT3\\disc\\UT3.msi"
        );
        assert_eq!(windows_path(Path::new("/Users/a b/x")), "Z:\\Users\\a b\\x");
    }

    #[test]
    fn only_the_known_wow64cpu_is_changed() {
        assert_eq!(far_calls(Vec::new()), None);
        assert_eq!(far_calls(vec![0x90; 0x2000]), None);
        // The real one, where a test machine has it.
        if let Some(file) = std::env::var_os("DECK16_WOW64CPU") {
            let changed = far_calls(fs::read(file).unwrap()).unwrap();
            assert_eq!(changed.len() % 512, 0);
        }
    }

    #[test]
    fn only_the_known_opengl32_is_changed() {
        assert_eq!(fewer_copies(Vec::new()), None);
        assert_eq!(fewer_copies(vec![0x90; 0x10_0000]), None);
        if let Some(file) = std::env::var_os("DECK16_OPENGL32") {
            let before = fs::read(file).unwrap();
            let changed = fewer_copies(before.clone()).unwrap();
            assert_eq!(changed.len(), before.len());
            assert_eq!(fewer_copies(changed), None);
        }
    }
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
    fn values_go_into_the_registry_and_come_out_again() {
        let text = "WINE REGISTRY Version 2\n\n[Software\\\\Wow6432Node\\\\A] 17 5\n#time=1\n\"B\"=\"c\"\n\n[Software\\\\Z] 1\n\"B\"=\"z\"\n";
        let (a, new) = (machine_key("A"), machine_key("Some\\Key"));
        assert_eq!(value_in(text, &a, "b").as_deref(), Some("c"));
        assert_eq!(value_in(text, &a, "X"), None);
        let text = with_value(text, &a, "B", "d");
        let text = with_value(&text, &a, "Folder", r#"C:\Games\"x""#);
        let text = with_value(&text, &new, "B", "1-2");
        assert_eq!(value_in(&text, &a, "B").as_deref(), Some("d"));
        assert_eq!(
            value_in(&text, &a, "Folder").as_deref(),
            Some(r#"C:\Games\"x""#)
        );
        assert_eq!(value_in(&text, &new, "B").as_deref(), Some("1-2"));
        assert!(text.contains("[Software\\\\Z] 1\n\"B\"=\"z\"\n"), "{text}");
        assert!(text.contains("#time=1\n\"Folder\""), "{text}");
    }

    #[test]
    fn what_programs_wrote_into_the_registry_comes_along() {
        let old = br#"WINE REGISTRY Version 2

[Software\\Microsoft\\Windows] 1
"a"="stale"

[Software\\Wow6432Node\\Unreal Technology\\Installed Apps\\UT2003] 17 5
#time=1
"Folder"="C:\\Games"
"X"=hex:00,\
  01

[Software\\Wow6432Node\\Microsoft\\B] 1
"b"="stale"

[Software\\AGEIA Technologies] 2
"c"="d"

[System\\Z] 3
"z"="stale"
"#;
        let new = b"WINE REGISTRY Version 2\n\n[SOFTWARE\\\\Ageia Technologies] 4\n\"c\"=\"new\"\n";
        let text = String::from_utf8(with_registry_of(old, new.to_vec())).unwrap();
        assert!(text.contains("[Software\\\\Wow6432Node\\\\Unreal Technology"));
        assert!(text.contains("\"X\"=hex:00,\\\n  01\n"));
        assert!(!text.contains("stale") && !text.contains("\"d\""));
    }

    #[test]
    fn nothing_is_laid_over_anything_when_a_game_moves() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        for file in [
            "from/windows/system32/a.dll",
            "from/Games/UT2003/System/UT2003.ini",
            "from/users/me/My Games/save",
            "from/Program Files/Wine/b.exe",
            "to/windows/new.dll",
            "to/users/me/new",
            "to/Program Files/Wine/b.exe",
        ] {
            let file = folder.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, file.to_string_lossy().as_bytes()).unwrap();
        }
        add_missing(&from, &to, true, &Cancel::default()).unwrap();
        assert!(to.join("Games/UT2003/System/UT2003.ini").is_file());
        assert!(to.join("users/me/My Games/save").is_file() && to.join("users/me/new").is_file());
        assert!(!to.join("windows/system32").exists());
        let kept = fs::read_to_string(to.join("Program Files/Wine/b.exe")).unwrap();
        assert!(kept.contains("/to/"));
    }

    #[test]
    fn what_the_user_has_goes_to_the_name_of_the_new_one() {
        let root = tempfile::tempdir().unwrap();
        let users = root.path();
        let put = |file: &str, text: &str| {
            let file = users.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        put("Public/Documents/all", "");
        put("somebody/Documents/new", "");
        let user = user_in(users).unwrap();
        put("crossover/Documents/UnrealTournament/profile", "mine");
        one_user(users, &user, &Cancel::default()).unwrap();
        let mine = user.join("Documents/UnrealTournament/profile");
        assert_eq!(fs::read_to_string(mine).unwrap(), "mine");
        assert!(user.join("Documents/new").is_file());
        assert!(users.join("Public/Documents/all").is_file());
        assert!(!users.join("crossover").exists());
    }

    #[test]
    fn a_move_that_was_cut_off_is_put_right() {
        let root = tempfile::tempdir().unwrap();
        let (game, before) = (root.path().join("ut3"), root.path().join(".before-ut3"));
        let put = |folder: &Path| {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join(READY), VERSION).unwrap();
        };
        put(&before);
        put(&root.path().join(".coming-ut3"));
        mend(root.path(), "ut3");
        assert!(game.join(READY).is_file());
        put(&before);
        mend(root.path(), "ut3");
        assert!(game.join(READY).is_file());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    /// There is one Wine for all of them there.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_runs_with_the_one_wine_of_linux() {
        let ours = Path::new("/data/windows/ut2003/drive_c/Games/UT2003/System/UT2003.exe");
        let command = command(ours).unwrap();
        assert_eq!(
            Path::new(command.get_program()),
            Path::new("/data/windows")
                .join(LINUX.folder)
                .join(LINUX.program)
        );
        let given = |wanted: &str| {
            let mut all = command.get_envs();
            let found = all.find(|(name, _)| *name == wanted);
            found.and_then(|(_, value)| Some(value?.to_str()?.to_owned()))
        };
        assert_eq!(given("HOME").unwrap(), "/data/windows/ut2003/home");
        let libraries = given("WINEDLLOVERRIDES").unwrap();
        assert!(libraries.contains("d3d9"), "{libraries}");
        for other in ["/usr/bin/true", "/home/x/.wine/drive_c/UT2003/UT2003.exe"] {
            assert!(super::command(Path::new(other)).is_none());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_runs_with_the_wine_that_made_it() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("ut2003");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(READY), VERSION).unwrap();
        assert_eq!(build_of(&game).id, PLAIN.id);
        fs::write(game.join(READY), QUICK_MADE).unwrap();
        assert_eq!(build_of(&game).id, QUICK.id);
        let newer = root.path().join("ut4");
        fs::create_dir_all(&newer).unwrap();
        fs::write(newer.join(READY), VERSION).unwrap();
        assert_eq!(build_of(&newer).id, METAL.id);
        assert_eq!(numbers("26.5.1\n"), Some((26, 5)));
        assert!(numbers("27") > Some(QUICK_FROM) && numbers("26.3") < Some(QUICK_FROM));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_our_windows_folders_are_for_wine() {
        let ours = Path::new("/data/windows/another/drive_c/Games/Unreal2/System/Unreal2.exe");
        assert_eq!(prefix_of(ours), Some(Path::new("/data/windows/another")));
        let command = command(ours).unwrap();
        assert!(
            Path::new(command.get_program()).starts_with("/data/windows/wine-11.0/Wine Stable.app")
        );
        let home = command.get_envs().find(|(name, _)| *name == "HOME");
        assert_eq!(
            home.unwrap().1.unwrap(),
            "/data/windows/another/home",
            "a game must not see the user's own files"
        );
        let newer = Path::new(
            "/data/windows/ut4/drive_c/Games/UT4/Engine/Binaries/Win64/UE4-Win64-Shipping.exe",
        );
        let command = super::command(newer).unwrap();
        let wine = if is_quick_mac() { &QUICK } else { &METAL };
        assert!(
            Path::new(command.get_program())
                .starts_with(Path::new("/data/windows").join(wine.folder)),
            "Direct3D 11 needs a Wine that DXMT can work with"
        );
        for other in [
            "/Applications/UT2004.app/Contents/MacOS/UT2004",
            "/Users/x/Bottles/Steam/drive_c/UT2003/System/UT2003.exe",
        ] {
            assert_eq!(prefix_of(Path::new(other)), None, "{other}");
        }
    }

    #[test]
    fn the_game_is_told_from_what_starts_it_and_what_looks_after_it() {
        let game = "UE4-Win64-Shipping.exe";
        for (line, it) in [
            (
                r"7 /T//winetemp-7-0/UE4-Win64-Shipping.exe C:\G\UE4-Win64-Shipping.exe -x",
                true,
            ),
            (r"7 C:\G\UE4-Win64-Shipping.exe UnrealTournament", true),
            ("7 /U/a b/drive_c/UE4-Win64-Shipping.exe UnrealT", true),
            (
                "7 /T//winetemp-7-0/wine start.exe /exec /U/a b/drive_c/UE4-Win64-Shipping.exe",
                false,
            ),
            (
                "7 /U/wine/bin/wine /U/ut4/drive_c/UE4-Win64-Shipping.exe",
                false,
            ),
            (
                r"7 /T//w/hand.exe Z:\hand.exe UE4-Win64-Shipping.exe",
                false,
            ),
            (r"7 C:\windows\system32\explorer.exe /desktop", false),
            ("7 /usr/bin/pgrep -i -x UE4-Win64-Shipping.exe", false),
        ] {
            assert_eq!(is_it(line, game), it, "{line}");
        }
    }
}
