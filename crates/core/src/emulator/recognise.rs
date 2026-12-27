// SPDX-License-Identifier: GPL-3.0-only

//! What a file the user brings is: which game for which console, or which
//! system file. Only looks at what is in it, reads little and changes
//! nothing.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Console {
    Xbox,
    /// Written without a break, like the PlayStations.
    #[serde(rename = "xbox360")]
    Xbox360,
    PlayStation2,
    PlayStation3,
    Dreamcast,
}

/// The files of a console that its games do not start without.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SystemFile {
    XboxBootRom,
    XboxBios,
    #[serde(rename = "playstation2-bios")]
    PlayStation2Bios,
    /// Only for those who want it: Flycast has its own replacement.
    DreamcastBios,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum Found {
    /// A title Deck16 has a page for, by the name of that page.
    Game {
        title: &'static str,
        console: Console,
        /// The image has the film part of the disc in front, which has to be
        /// left out for the emulator. This is where the game begins.
        #[serde(skip_serializing_if = "Option::is_none")]
        begins: Option<u64>,
    },
    /// A disc of a console Deck16 knows, but none of its titles.
    OtherGame {
        console: Console,
        name: String,
    },
    System {
        file: SystemFile,
    },
}

const SECTOR: u64 = 2048;
/// Where the file system of an Xbox disc says what it is.
const XBOX_MARK: &[u8; 20] = b"MICROSOFT*XBOX*MEDIA";
const XBOX_HEADER: u64 = 32 * SECTOR;
/// The game behind the film part, on a complete image of the disc.
const XBOX_GAME_PART: u64 = 0x1830_0000;
/// The same on the two kinds of disc of the Xbox 360.
const XBOX_360_GAME_PARTS: [u64; 2] = [0x0fd9_0000, 0x0208_0000];
/// Unreal Tournament 3, as its program for the Xbox 360 calls itself.
const UT3_FOR_XBOX_360: u32 = 0x4d57_07db;
const MEGABYTE: u64 = 1024 * 1024;
/// Nothing Deck16 reads from a disc is larger.
const MOST: u64 = 8 * MEGABYTE;

/// What a file is, and the file the emulator has to be given, which can be
/// another one of the same game.
pub fn identify(path: &Path) -> io::Result<Option<(Found, PathBuf)>> {
    let ending = ending(path);
    if matches!(ending.as_deref(), Some("gdi" | "cue")) {
        for track in tracks(path)? {
            if let Some(found) = look(&track)? {
                // Flycast reads the list, PCSX2 only the track.
                let list = console(&found) == Some(Console::Dreamcast);
                return Ok(Some((found, if list { path.to_owned() } else { track })));
            }
        }
        return Ok(None);
    }
    let Some(found) = look(path)? else {
        return Ok(None);
    };
    if console(&found) == Some(Console::PlayStation3) {
        // A game of the PlayStation 3 is a folder. What says which game it
        // is lies beside the folder with the program RPCS3 starts.
        let program = path.with_file_name("USRDIR").join("EBOOT.BIN");
        return Ok(program.is_file().then_some((found, program)));
    }
    if console(&found) == Some(Console::Dreamcast) {
        // A single track. The whole game needs the list beside it.
        let beside = path.parent().and_then(|folder| folder.read_dir().ok());
        for list in beside.into_iter().flatten().flatten() {
            let list = list.path();
            let kind = self::ending(&list);
            if matches!(kind.as_deref(), Some("gdi" | "cue"))
                && tracks(&list).is_ok_and(|tracks| tracks.iter().any(|track| track == path))
            {
                return Ok(Some((found, list)));
            }
        }
    }
    Ok(Some((found, path.to_owned())))
}

fn ending(path: &Path) -> Option<String> {
    path.extension()
        .map(|ending| ending.to_string_lossy().to_ascii_lowercase())
}

/// The console of a game. `None` for a system file.
pub fn console(found: &Found) -> Option<Console> {
    match found {
        Found::Game { console, .. } | Found::OtherGame { console, .. } => Some(*console),
        Found::System { .. } => None,
    }
}

/// What a file is. `None`: nothing Deck16 knows.
pub fn recognise(path: &Path) -> io::Result<Option<Found>> {
    Ok(identify(path)?.map(|(found, _)| found))
}

/// Anything that can be read from any place in it: a file, or the beginning
/// of one that is still packed.
trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

fn look(path: &Path) -> io::Result<Option<Found>> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    look_in(&mut file, size, path)
}

/// How much of a file in an archive [`glance`] wants to see.
pub fn glance_wants(name: &str, size: u64) -> usize {
    let ending = ending(Path::new(name));
    let small = matches!(size, 512 | 262_144 | MEGABYTE | 2_097_152 | 4_194_304);
    let image = matches!(
        ending.as_deref(),
        Some("iso" | "bin" | "img" | "mdf" | "chd" | "cdi" | "raw" | "xiso")
    );
    if small || is_description(name, size) {
        size as usize
    } else if image {
        MEGABYTE as usize
    } else {
        0
    }
}

/// The file in which a game of the PlayStation 3 says what it is.
pub const PS3_DESCRIPTION: &str = "PARAM.SFO";

fn is_description(name: &str, size: u64) -> bool {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    name.eq_ignore_ascii_case(PS3_DESCRIPTION) && size <= 64 * 1024
}

/// The folder of a game of the PlayStation 3, from its description or from
/// the program in it: the one with the mark of the disc if it has one.
pub fn playstation3_folder(file: &Path) -> Option<&Path> {
    let inner = file.ancestors().find(|folder| {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        name.eq_ignore_ascii_case("PS3_GAME")
    })?;
    let outer = inner.parent()?;
    Some(if outer.join("PS3_DISC.SFB").is_file() {
        outer
    } else {
        inner
    })
}

/// What a file is that is still in an archive, from its name, its size and
/// its first bytes. Less sure than [`recognise`]: what lies further back in
/// a disc cannot be seen, so a game may be told by its name alone.
pub fn glance(name: &str, size: u64, start: Vec<u8>) -> Option<Found> {
    let path = Path::new(name);
    let found = look_in(&mut Cursor::new(start), size, path).ok()??;
    let Found::OtherGame { console, .. } = &found else {
        return Some(found);
    };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    Some(match title_by_name(*console, &stem) {
        Some(title) => Found::Game {
            title,
            console: *console,
            begins: None,
        },
        None => found,
    })
}

/// The title a name stands for, on a console that is known already.
fn title_by_name(console: Console, name: &str) -> Option<&'static str> {
    let plain: String = name
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    match console {
        Console::Xbox => xbox_title(&plain),
        Console::Xbox360 => plain.contains("unrealtournament").then_some("ut3x360"),
        Console::Dreamcast => plain.contains("unrealtournament").then_some("dc"),
        Console::PlayStation2 => plain.contains("unrealtournament").then_some("ps2"),
        Console::PlayStation3 => plain.contains("unrealtournament").then_some("ut3ps3"),
    }
}

/// The name of a disc for computers and the PlayStation, from its beginning.
pub fn disc_label(start: &[u8]) -> Option<String> {
    [(2048, 0), (2352, 24), (2352, 16)]
        .into_iter()
        .find_map(|(whole, offset)| {
            let volume = start.get(16 * whole + offset..)?.get(..SECTOR as usize)?;
            volume
                .starts_with(b"\x01CD001")
                .then(|| text(&volume[40..72]))
        })
}

fn look_in(file: &mut dyn Source, size: u64, path: &Path) -> io::Result<Option<Found>> {
    if let Some(system) = system_file(file, size, path)? {
        return Ok(Some(Found::System { file: system }));
    }
    if let Some(found) = packed(file, path)? {
        return Ok(Some(found));
    }
    if is_description(&path.to_string_lossy(), size) {
        return Ok(playstation3(&read_at(file, 0, size)?));
    }
    let [second, third] = XBOX_360_GAME_PARTS;
    for begins in [0, XBOX_GAME_PART, second, third] {
        if read_at(file, begins + XBOX_HEADER, 20)? == XBOX_MARK {
            return xbox(file, begins).map(Some);
        }
    }
    if let Some(name) = dreamcast_name(file)? {
        let title = name.to_ascii_uppercase().contains("UNREAL TOURNAMENT");
        return Ok(Some(named(Console::Dreamcast, title.then_some("dc"), name)));
    }
    if let Some((program, volume)) = playstation2_names(file)? {
        let title = is_playstation2_title(&program, &volume);
        let name = if volume.is_empty() { program } else { volume };
        if name.is_empty() {
            return Ok(None);
        }
        return Ok(Some(named(
            Console::PlayStation2,
            title.then_some("ps2"),
            name,
        )));
    }
    Ok(None)
}

/// A game of the PlayStation 3, from its description. Saves and add-ons
/// have one too and are nothing to start.
fn playstation3(description: &[u8]) -> Option<Found> {
    if !description.starts_with(b"\0PSF") {
        return None;
    }
    let number = |at: usize, length: usize| {
        let bytes = description.get(at..at + length)?;
        Some(
            bytes
                .iter()
                .rev()
                .fold(0usize, |all, byte| all << 8 | usize::from(*byte)),
        )
    };
    let (keys, values, entries) = (number(8, 4)?, number(12, 4)?, number(16, 4)?);
    let value = |wanted: &str| {
        (0..entries.min(64)).find_map(|entry| {
            let at = 20 + entry * 16;
            let key = description.get(keys + number(at, 2)?..)?;
            let key = key.split(|byte| *byte == 0).next()?;
            let from = values + number(at + 12, 4)?;
            let value = description.get(from..from + number(at + 4, 4)?)?;
            (key == wanted.as_bytes()).then(|| text(value))
        })
    };
    // On a disc, or put on the hard disk from one.
    if !matches!(value("CATEGORY")?.as_str(), "DG" | "HG") {
        return None;
    }
    let id = value("TITLE_ID").unwrap_or_default();
    let name = value("TITLE").unwrap_or_default();
    let title = matches!(id.as_str(), "BLES00200" | "BLUS30086")
        || name.to_ascii_uppercase().contains("UNREAL TOURNAMENT");
    let name = if name.is_empty() { id } else { name };
    (!name.is_empty()).then(|| named(Console::PlayStation3, title.then_some("ut3ps3"), name))
}

fn named(console: Console, title: Option<&'static str>, name: String) -> Found {
    match title {
        Some(title) => Found::Game {
            title,
            console,
            begins: None,
        },
        None => Found::OtherGame { console, name },
    }
}

/// Up to `length` bytes; fewer where the file ends.
fn read_at(file: &mut dyn Source, from: u64, length: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    Read::take(&mut *file, length.min(MOST)).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn number(bytes: &[u8], at: usize) -> Option<u64> {
    let four = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes(four.try_into().ok()?).into())
}

fn text(bytes: &[u8]) -> String {
    let text: String = bytes
        .iter()
        .take_while(|byte| **byte != 0)
        .map(|byte| {
            if byte.is_ascii_graphic() {
                char::from(*byte)
            } else {
                ' '
            }
        })
        .collect();
    text.trim().to_owned()
}

fn contains(bytes: &[u8], wanted: &[u8]) -> bool {
    bytes.windows(wanted.len()).any(|part| part == wanted)
}

fn system_file(file: &mut dyn Source, size: u64, path: &Path) -> io::Result<Option<SystemFile>> {
    Ok(match size {
        512 => {
            let rom = read_at(file, 0, 512)?;
            (rom.starts_with(&[0x33, 0xc0]) && rom.ends_with(&[0x02, 0xee]))
                .then_some(SystemFile::XboxBootRom)
        }
        // Many things are this large, so the name has to say it as well.
        262_144 | MEGABYTE => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let name = name.to_ascii_lowercase();
            let names = ["complex", "4627", "xbox", "cerbios", "evox", "xecuter"];
            let known = names.iter().any(|known| name.contains(known));
            let kind = name.ends_with(".bin") || name.ends_with(".rom");
            (known && kind).then_some(SystemFile::XboxBios)
        }
        2_097_152 => {
            let rom = read_at(file, 0, size)?;
            contains(&rom, b"SEGA SEGAKATANA").then_some(SystemFile::DreamcastBios)
        }
        4_194_304 => {
            // The list of what is in it begins with these names.
            let rom = read_at(file, 0, 512 * 1024)?;
            (contains(&rom, b"RESET\0\0\0\0\0") && contains(&rom, b"ROMDIR\0\0\0\0"))
                .then_some(SystemFile::PlayStation2Bios)
        }
        _ => None,
    })
}

/// Images packed in a way that only the emulators read. What kind of disc it
/// is can be told, but not which game, so that is up to the name.
fn packed(file: &mut dyn Source, path: &Path) -> io::Result<Option<Found>> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let console = if read_at(file, 0, 8)? == b"MComprHD" {
        let start = read_at(file, 0, 64)?;
        let Some(at) = start.get(48..56).and_then(|at| at.try_into().ok()) else {
            return Ok(None);
        };
        match read_at(file, u64::from_be_bytes(at), 4)?.as_slice() {
            b"CHGD" | b"CHGT" => Console::Dreamcast,
            b"CHT2" | b"CHTR" | b"CHCD" | b"DVD " => Console::PlayStation2,
            _ => return Ok(None),
        }
    } else if ending(path).as_deref() == Some("cdi") {
        Console::Dreamcast
    } else {
        return Ok(None);
    };
    let title = name.to_ascii_lowercase().replace(['_', '.', '-'], " ");
    let ours = title
        .contains("unreal tournament")
        .then_some(match console {
            Console::Dreamcast => "dc",
            _ => "ps2",
        });
    Ok(Some(named(console, ours, name.into_owned())))
}

// -------------------------------------------------------------------- Xbox

/// Copies the files `wanted` names, by their path on the disc, from an Xbox
/// disc image to below `to`. One that is there in full stays. `go_on` is asked
/// before each.
pub(crate) fn copy_from_xbox(
    image: &Path,
    wanted: &dyn Fn(&str) -> bool,
    to: &Path,
    go_on: &mut dyn FnMut() -> bool,
) -> io::Result<()> {
    let mut file = File::open(image)?;
    let mut begins = None;
    for place in [0, XBOX_GAME_PART] {
        if read_at(&mut file, place + XBOX_HEADER, 20)? == XBOX_MARK {
            begins = Some(place);
            break;
        }
    }
    let begins = begins.ok_or(io::ErrorKind::InvalidData)?;
    let header = read_at(&mut file, begins + XBOX_HEADER, 28)?;
    let (Some(sector), Some(size)) = (number(&header, 20), number(&header, 24)) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let mut folders = vec![(String::new(), sector, size)];
    let mut seen = 0;
    while let Some((above, sector, size)) = folders.pop() {
        let folder = read_at(&mut file, begins + sector * SECTOR, size)?;
        let mut open = vec![0];
        while let Some(at) = open.pop() {
            seen += 1;
            if seen > 16 * MOST_ENTRIES {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let Some(entry) = folder.get(at..at + 14) else {
                continue;
            };
            for link in [&entry[0..2], &entry[2..4]] {
                let link = usize::from(u16::from_le_bytes([link[0], link[1]]));
                if link != 0 && link != 0xffff {
                    open.push(link * 4);
                }
            }
            let length = usize::from(entry[13]);
            let name = folder.get(at + 14..at + 14 + length).unwrap_or_default();
            let name = String::from_utf8_lossy(name);
            // Nothing on a disc leads out of the folder it goes to.
            if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':']) {
                continue;
            }
            let (Some(start), Some(size)) = (number(entry, 4), number(entry, 8)) else {
                continue;
            };
            if entry[12] & 0x10 != 0 {
                folders.push((format!("{above}{name}/"), start, size));
                continue;
            }
            let path = format!("{above}{name}");
            if !wanted(&path) {
                continue;
            }
            if !go_on() {
                return Ok(());
            }
            let target = to.join(&above).join(&*name);
            if target.metadata().is_ok_and(|there| there.len() == size) {
                continue;
            }
            if let Some(folder) = target.parent() {
                std::fs::create_dir_all(folder)?;
            }
            file.seek(io::SeekFrom::Start(begins + start * SECTOR))?;
            io::copy(&mut (&mut file).take(size), &mut File::create(&target)?)?;
        }
    }
    Ok(())
}

/// Entries looked at in the first folder of a disc. It has a few dozen.
const MOST_ENTRIES: usize = 4096;

fn xbox(file: &mut dyn Source, begins: u64) -> io::Result<Found> {
    let name = match xbox_program(file, begins)? {
        Some(Program::Xbox360(id)) => {
            // Xenia finds the game on a complete image itself.
            let console = Console::Xbox360;
            return Ok(if id == UT3_FOR_XBOX_360 {
                Found::Game {
                    title: "ut3x360",
                    console,
                    begins: None,
                }
            } else {
                // Four letters and digits say more than nothing at all.
                let name = format!("{id:08X}");
                Found::OtherGame { console, name }
            });
        }
        Some(Program::Xbox(name)) => name,
        None => String::new(),
    };
    let plain: String = name
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let Some(title) = xbox_title(&plain) else {
        let console = Console::Xbox;
        return Ok(Found::OtherGame { console, name });
    };
    Ok(Found::Game {
        title,
        console: Console::Xbox,
        begins: (begins > 0).then_some(begins),
    })
}

/// The title for the Xbox that a name without spaces stands for.
fn xbox_title(plain: &str) -> Option<&'static str> {
    if plain.contains("championship2") || plain.contains("liandriconflict") {
        Some("uc2")
    } else if plain.contains("unrealchampionship") {
        Some("uc")
    } else if plain.contains("unrealii") || plain.contains("unreal2") {
        Some("u2x")
    } else {
        None
    }
}

/// What starts a disc of one of the two consoles.
enum Program {
    /// With the name it gives itself.
    Xbox(String),
    /// With the number of its title.
    Xbox360(u32),
}

/// The program of a disc and what it says about itself.
fn xbox_program(file: &mut dyn Source, begins: u64) -> io::Result<Option<Program>> {
    let header = read_at(file, begins + XBOX_HEADER, 28)?;
    let (Some(sector), Some(size)) = (number(&header, 20), number(&header, 24)) else {
        return Ok(None);
    };
    let folder = read_at(file, begins + sector * SECTOR, size)?;
    // The entries form a tree, linked by offsets in units of four bytes.
    let mut open = vec![0];
    let mut seen = 0;
    while let Some(at) = open.pop() {
        seen += 1;
        if seen > MOST_ENTRIES {
            return Ok(None);
        }
        let Some(entry) = folder.get(at..at + 14) else {
            continue;
        };
        for link in [&entry[0..2], &entry[2..4]] {
            let link = usize::from(u16::from_le_bytes([link[0], link[1]]));
            if link != 0 && link != 0xffff {
                open.push(link * 4);
            }
        }
        let length = usize::from(entry[13]);
        let name = folder.get(at + 14..at + 14 + length).unwrap_or_default();
        let newer = name.eq_ignore_ascii_case(b"default.xex");
        if !newer && !name.eq_ignore_ascii_case(b"default.xbe") {
            continue;
        }
        let start = begins + number(entry, 4).unwrap_or(0) * SECTOR;
        let program = read_at(file, start, 64 * 1024)?;
        return Ok(if newer {
            title_number(&program).map(Program::Xbox360)
        } else {
            program_name(&program).map(Program::Xbox)
        });
    }
    Ok(None)
}

/// Whether an image of a disc for the Xbox or the Xbox 360 ends before the
/// files its folders name do. Only the folders are read for this.
pub(crate) fn is_cut_short(path: &Path) -> bool {
    File::open(path)
        .and_then(|mut file| {
            let size = file.metadata()?.len();
            ends_too_early(&mut file, size)
        })
        .unwrap_or(false)
}

fn ends_too_early(file: &mut dyn Source, size: u64) -> io::Result<bool> {
    let [second, third] = XBOX_360_GAME_PARTS;
    let mut begins = None;
    for place in [0, XBOX_GAME_PART, second, third] {
        if read_at(file, place + XBOX_HEADER, 20)? == XBOX_MARK {
            begins = Some(place);
            break;
        }
    }
    let Some(begins) = begins else {
        return Ok(false);
    };
    let header = read_at(file, begins + XBOX_HEADER, 28)?;
    let (Some(root), Some(length)) = (number(&header, 20), number(&header, 24)) else {
        return Ok(true);
    };
    let mut folders = vec![(root, length)];
    let mut known = HashSet::from([root]);
    while let Some((sector, length)) = folders.pop() {
        let start = begins + sector * SECTOR;
        if start + length > size {
            return Ok(true);
        }
        let folder = read_at(file, start, length)?;
        let mut open = vec![0];
        let mut seen = HashSet::new();
        while let Some(at) = open.pop() {
            let Some(entry) = folder.get(at..at + 14).filter(|_| seen.insert(at)) else {
                continue;
            };
            for link in [&entry[0..2], &entry[2..4]] {
                let link = usize::from(u16::from_le_bytes([link[0], link[1]]));
                if link != 0 && link != 0xffff {
                    open.push(link * 4);
                }
            }
            let (Some(sector), Some(length)) = (number(entry, 4), number(entry, 8)) else {
                continue;
            };
            // Without a name it is the empty end of a list.
            if entry[13] == 0 || entry[13] == 0xff || length == 0 {
                continue;
            }
            if entry[12] & 0x10 == 0 {
                if begins + sector * SECTOR + length > size {
                    return Ok(true);
                }
            } else if known.len() < MOST_ENTRIES && known.insert(sector) {
                folders.push((sector, length));
            }
        }
    }
    Ok(false)
}

/// The number of the title in a program for the Xbox 360. Everything in it
/// is written with the large end first.
fn title_number(program: &[u8]) -> Option<u32> {
    let large = |at: usize| -> Option<usize> {
        let four = program.get(at..at.checked_add(4)?)?;
        usize::try_from(u32::from_be_bytes([four[0], four[1], four[2], four[3]])).ok()
    };
    if !program.starts_with(b"XEX2") {
        return None;
    }
    // A list of keys and places; this key is "what is run".
    let run = (0..large(20)?.min(256))
        .map(|entry| 24 + entry * 8)
        .find(|at| large(*at) == Some(0x0004_0006))?;
    let id = large(large(run + 4)?.checked_add(12)?)?;
    u32::try_from(id).ok()
}

/// The title in the certificate of an Xbox program.
fn program_name(program: &[u8]) -> Option<String> {
    if !program.starts_with(b"XBEH") {
        return None;
    }
    let base = number(program, 0x104)?;
    let certificate = number(program, 0x118)?.checked_sub(base)?;
    let at = usize::try_from(certificate).ok()?.checked_add(12)?;
    let letters: Vec<u16> = program
        .get(at..at.checked_add(80)?)?
        .chunks_exact(2)
        .map(|two| u16::from_le_bytes([two[0], two[1]]))
        .take_while(|letter| *letter != 0)
        .collect();
    Some(String::from_utf16_lossy(&letters).trim().to_owned())
}

// --------------------------------------------------------------- Dreamcast

/// The name in front of the first sector, with or without the bytes around
/// it that an image of whole sectors has.
fn dreamcast_name(file: &mut dyn Source) -> io::Result<Option<String>> {
    let start = read_at(file, 0, 512)?;
    for at in [0, 16] {
        if let Some(header) = start.get(at..at + 256) {
            if header.starts_with(b"SEGA SEGAKATANA") {
                return Ok(Some(text(&header[128..256])));
            }
        }
    }
    Ok(None)
}

/// The files that a list of tracks names, beside it.
pub fn tracks(list: &Path) -> io::Result<Vec<PathBuf>> {
    let mut words = String::new();
    File::open(list)?
        .take(64 * 1024)
        .read_to_string(&mut words)?;
    let folder = list.parent().unwrap_or(Path::new(""));
    Ok(words
        .lines()
        .filter_map(|line| {
            let name = match line.split('"').nth(1) {
                Some(quoted) => quoted,
                None => line.split_whitespace().nth(4)?,
            };
            // Only what lies beside the list.
            let name = Path::new(name).file_name()?;
            Some(folder.join(name)).filter(|track| track.is_file())
        })
        .collect())
}

// ------------------------------------------------------------ PlayStation 2

/// The program a disc starts, from its file `SYSTEM.CNF`.
fn playstation2_program(start: &str) -> Option<String> {
    start.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "BOOT2").then(|| {
            let name = value.rsplit(['\\', '/', ':']).next().unwrap_or(value);
            name.split(';').next().unwrap_or(name).trim().to_owned()
        })
    })
}

fn is_playstation2_title(program: &str, volume: &str) -> bool {
    matches!(
        program.replace(['_', '.', '-'], "").as_str(),
        "SLUS20034" | "SLES50074"
    ) || volume.to_ascii_uppercase().contains("UNREAL")
}

/// The title on a disc in a drive, from its `SYSTEM.CNF` and its name.
pub(crate) fn playstation2_title(start: &str, volume: &str) -> Option<&'static str> {
    let program = playstation2_program(start)?;
    is_playstation2_title(&program, volume).then_some("ps2")
}

/// The name of the program the disc starts, and the name of the disc.
fn playstation2_names(file: &mut dyn Source) -> io::Result<Option<(String, String)>> {
    // ISO 9660, with plain sectors or whole ones as on a CD.
    for (whole, offset) in [(SECTOR, 0), (2352, 24), (2352, 16)] {
        let sector = |file: &mut dyn Source, at: u64| read_at(file, at * whole + offset, SECTOR);
        let volume = sector(file, 16)?;
        if !volume.starts_with(b"\x01CD001") || volume.len() < 190 {
            continue;
        }
        let (Some(root), Some(size)) = (number(&volume, 158), number(&volume, 166)) else {
            continue;
        };
        for part in 0..(size / SECTOR).clamp(1, 16) {
            let folder = sector(file, root + part)?;
            let mut at = 0;
            while let Some(&length) = folder.get(at).filter(|length| **length > 33) {
                let Some(entry) = folder.get(at..at + usize::from(length)) else {
                    break;
                };
                at += usize::from(length);
                let name = entry.get(33..33 + usize::from(entry[32]));
                if !name.is_some_and(|name| name.starts_with(b"SYSTEM.CNF")) {
                    continue;
                }
                let start = sector(file, number(entry, 2).unwrap_or(0))?;
                let start = String::from_utf8_lossy(&start);
                let program = playstation2_program(&start);
                // Of a file that is still packed only the beginning is there,
                // and the program may lie behind it. The disc is known then.
                let volume = text(&volume[40..72]);
                return Ok(Some((program.unwrap_or_default(), volume)));
            }
        }
    }
    Ok(None)
}

/// The letter for the region in the version of a BIOS, such as 'J' in
/// "0170JC20030206".
pub fn playstation2_region(bios: &Path) -> Option<char> {
    let mut file = File::open(bios).ok()?;
    let rom = read_at(&mut file, 0, 4 * MEGABYTE).ok()?;
    rom.windows(14)
        .find(|part| {
            part[..4].iter().all(u8::is_ascii_digit)
                && part[4].is_ascii_uppercase()
                && matches!(part[5], b'C' | b'D')
                && part[6..].iter().all(u8::is_ascii_digit)
        })
        .map(|part| char::from(part[4]))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    /// The description of a game of the PlayStation 3.
    pub(crate) fn description(category: &str, id: &str, title: &str) -> Vec<u8> {
        let entries = [("CATEGORY", category), ("TITLE", title), ("TITLE_ID", id)];
        let mut index = Vec::new();
        let (mut keys, mut values) = (Vec::new(), Vec::new());
        for (key, value) in entries {
            index.extend((keys.len() as u16).to_le_bytes());
            index.extend(0x0204u16.to_le_bytes());
            index.extend((value.len() as u32 + 1).to_le_bytes());
            index.extend((value.len() as u32 + 4).to_le_bytes());
            index.extend((values.len() as u32).to_le_bytes());
            keys.extend(key.bytes().chain([0]));
            values.extend(value.bytes().chain([0; 4]));
        }
        let mut all = b"\0PSF\x01\x01\0\0".to_vec();
        let from = 20 + index.len() as u32;
        all.extend(from.to_le_bytes());
        all.extend((from + keys.len() as u32).to_le_bytes());
        all.extend((entries.len() as u32).to_le_bytes());
        [all, index, keys, values].concat()
    }

    fn put(bytes: &mut Vec<u8>, at: usize, part: &[u8]) {
        if bytes.len() < at + part.len() {
            bytes.resize(at + part.len(), 0);
        }
        bytes[at..at + part.len()].copy_from_slice(part);
    }

    fn look_at(name: &str, bytes: &[u8]) -> Option<Found> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        recognise(&path).unwrap()
    }

    fn xbox_disc(title: &str) -> Vec<u8> {
        let mut disc = Vec::new();
        let header = XBOX_HEADER as usize;
        put(&mut disc, header, XBOX_MARK);
        put(&mut disc, header + 20, &40u32.to_le_bytes());
        put(&mut disc, header + 24, &2048u32.to_le_bytes());
        // Two entries: the first one points to the one that counts.
        let folder = 40 * 2048;
        put(&mut disc, folder, &[0, 0, 8, 0]);
        put(&mut disc, folder + 13, b"\x05media");
        put(&mut disc, folder + 36, &41u32.to_le_bytes());
        put(&mut disc, folder + 32 + 13, b"\x0bdefault.xbe");
        let program = 41 * 2048;
        put(&mut disc, program, b"XBEH");
        put(&mut disc, program + 0x104, &0x10000u32.to_le_bytes());
        put(&mut disc, program + 0x118, &0x10178u32.to_le_bytes());
        let letters: Vec<u8> = title.encode_utf16().flat_map(u16::to_le_bytes).collect();
        put(&mut disc, program + 0x178 + 12, &letters);
        disc.resize(64 * 2048, 0);
        disc
    }

    #[test]
    fn xbox_games_are_told_apart() {
        for (name, title) in [
            ("Unreal Championship", "uc"),
            ("Unreal Championship 2", "uc2"),
            ("Unreal II: The Awakening", "u2x"),
        ] {
            let game = Found::Game {
                title,
                console: Console::Xbox,
                begins: None,
            };
            assert_eq!(look_at("x.iso", &xbox_disc(name)), Some(game), "{name}");
        }
        let other = Found::OtherGame {
            console: Console::Xbox,
            name: "Halo".into(),
        };
        assert_eq!(look_at("x.iso", &xbox_disc("Halo")), Some(other));
    }

    /// A disc of the Xbox 360 with the game where a complete image has it.
    fn xbox_360_disc(begins: usize, id: u32) -> Vec<u8> {
        let mut disc = Vec::new();
        let header = begins + XBOX_HEADER as usize;
        put(&mut disc, header, XBOX_MARK);
        put(&mut disc, header + 20, &40u32.to_le_bytes());
        put(&mut disc, header + 24, &2048u32.to_le_bytes());
        let folder = begins + 40 * 2048;
        put(&mut disc, folder + 4, &41u32.to_le_bytes());
        put(&mut disc, folder + 13, b"\x0bdefault.xex");
        let program = begins + 41 * 2048;
        put(&mut disc, program, b"XEX2");
        put(&mut disc, program + 20, &2u32.to_be_bytes());
        put(&mut disc, program + 24, &0x0001_0100u32.to_be_bytes());
        put(&mut disc, program + 32, &0x0004_0006u32.to_be_bytes());
        put(&mut disc, program + 36, &0x100u32.to_be_bytes());
        put(&mut disc, program + 0x100 + 12, &id.to_be_bytes());
        disc.resize(begins + 64 * 2048, 0);
        disc
    }

    #[test]
    fn a_disc_of_the_xbox_360_is_known_by_the_number_of_its_title() {
        let game = Found::Game {
            title: "ut3x360",
            console: Console::Xbox360,
            begins: None,
        };
        for begins in [0, XBOX_360_GAME_PARTS[1] as usize] {
            let disc = xbox_360_disc(begins, UT3_FOR_XBOX_360);
            assert_eq!(look_at("x.iso", &disc), Some(game.clone()), "{begins}");
        }
        let other = Found::OtherGame {
            console: Console::Xbox360,
            name: "4D5307E6".into(),
        };
        assert_eq!(
            look_at("x.iso", &xbox_360_disc(0, 0x4d53_07e6)),
            Some(other)
        );
        // A program that ends too early says nothing, and nothing falls over.
        let mut cut = xbox_360_disc(0, UT3_FOR_XBOX_360);
        cut.truncate(41 * 2048 + 30);
        cut.resize(64 * 2048, 0xff);
        let nameless = Found::OtherGame {
            console: Console::Xbox,
            name: String::new(),
        };
        assert_eq!(look_at("x.iso", &cut), Some(nameless));
        assert_eq!(
            serde_json::to_string(&Console::Xbox360).unwrap(),
            "\"xbox360\""
        );
    }

    #[test]
    fn half_a_disc_of_an_xbox_is_told_from_a_whole_one() {
        let short =
            |disc: &[u8]| ends_too_early(&mut Cursor::new(disc), disc.len() as u64).unwrap();
        for begins in [0, XBOX_360_GAME_PARTS[1] as usize] {
            let mut disc = xbox_360_disc(begins, UT3_FOR_XBOX_360);
            let folder = begins + 40 * 2048;
            // The program has a length, and a folder beside it a film.
            put(&mut disc, folder, &[8, 0, 0, 0]);
            put(&mut disc, folder + 8, &4096u32.to_le_bytes());
            put(&mut disc, folder + 32 + 4, &50u32.to_le_bytes());
            put(&mut disc, folder + 32 + 8, &2048u32.to_le_bytes());
            put(&mut disc, folder + 32 + 12, b"\x10\x06Movies");
            let movies = begins + 50 * 2048;
            put(&mut disc, movies + 4, &60u32.to_le_bytes());
            put(&mut disc, movies + 8, &2500u32.to_le_bytes());
            put(&mut disc, movies + 13, b"\x09intro.bik");
            // Whole, and whole without the empty end of the disc.
            assert!(!short(&disc));
            assert!(!short(&disc[..begins + 60 * 2048 + 2500]));
            // The film, the folder and the first folder end too early.
            assert!(short(&disc[..begins + 60 * 2048 + 2499]));
            assert!(short(&disc[..begins + 50 * 2048 + 100]));
            assert!(short(&disc[..begins + 40 * 2048 + 100]));
        }
        assert!(!short(&[0; 4096]));
        assert!(!short(b""));
    }

    #[test]
    fn a_damaged_folder_never_goes_round_in_circles() {
        let mut disc = xbox_disc("Halo");
        let folder = 40 * 2048;
        put(&mut disc, folder + 32, &[8, 0, 8, 0]);
        put(&mut disc, folder + 32 + 13, b"\x0bsomethingxx");
        let Some(Found::OtherGame { name, .. }) = look_at("x.iso", &disc) else {
            panic!("it is still a disc of the Xbox");
        };
        assert_eq!(name, "");
        disc.truncate(folder + 20);
        assert!(look_at("x.iso", &disc).is_some());
    }

    #[test]
    fn dreamcast_games_are_found_through_the_list_of_tracks() {
        let dir = tempfile::tempdir().unwrap();
        let mut track = Vec::new();
        put(&mut track, 16, b"SEGA SEGAKATANA ");
        put(&mut track, 16 + 128, b"UNREAL TOURNAMENT      ");
        track.resize(4096, 0);
        fs::write(dir.path().join("track03.bin"), &track).unwrap();
        fs::write(dir.path().join("track01.bin"), vec![1; 4096]).unwrap();
        let list = dir.path().join("UT.gdi");
        fs::write(
            &list,
            "2\n1 0 4 2352 track01.bin 0\n3 45000 4 2352 \"track03.bin\" 0\n",
        )
        .unwrap();
        let Some(Found::Game { title, .. }) = recognise(&list).unwrap() else {
            panic!("not recognised");
        };
        assert_eq!(title, "dc");
    }

    #[test]
    fn playstation_2_games_are_found_by_what_they_start() {
        let mut disc = Vec::new();
        let volume = 16 * 2048;
        put(&mut disc, volume, b"\x01CD001\x01");
        put(&mut disc, volume + 40, b"UNREAL                          ");
        put(&mut disc, volume + 158, &20u32.to_le_bytes());
        put(&mut disc, volume + 166, &2048u32.to_le_bytes());
        let entry = 20 * 2048;
        put(&mut disc, entry, &[46]);
        put(&mut disc, entry + 2, &21u32.to_le_bytes());
        put(&mut disc, entry + 32, b"\x0cSYSTEM.CNF;1");
        put(
            &mut disc,
            21 * 2048,
            b"BOOT2 = cdrom0:\\SLUS_200.34;1\r\nVER = 1.00\r\n",
        );
        disc.resize(24 * 2048, 0);
        let Some(Found::Game { title, console, .. }) = look_at("ut.iso", &disc) else {
            panic!("not recognised");
        };
        assert_eq!((title, console), ("ps2", Console::PlayStation2));
        put(&mut disc, volume + 40, b"OTHER ");
        put(&mut disc, 21 * 2048, b"BOOT2 = cdrom0:\\SLUS_999.99;1\r\n");
        let Some(Found::OtherGame { name, .. }) = look_at("ut.iso", &disc) else {
            panic!("taken for the wrong game");
        };
        assert_eq!(name, "OTHER");
    }

    #[test]
    fn system_files_are_known_by_what_is_in_them() {
        let system = |name: &str, bytes: &[u8]| match look_at(name, bytes) {
            Some(Found::System { file }) => Some(file),
            _ => None,
        };
        let mut rom = vec![0; 512];
        assert_eq!(system("mcpx_1.0.bin", &rom), None);
        rom[..2].copy_from_slice(&[0x33, 0xc0]);
        rom[510..].copy_from_slice(&[0x02, 0xee]);
        assert_eq!(system("any.bin", &rom), Some(SystemFile::XboxBootRom));
        let bios = vec![0; 262_144];
        let name = "Complex_4627.bin";
        assert_eq!(system(name, &bios), Some(SystemFile::XboxBios));
        assert_eq!(system("holiday.bin", &bios), None);
        let mut bios = vec![0; 4_194_304];
        assert_eq!(system("ps2.bin", &bios), None);
        put(&mut bios, 9000, b"RESET\0\0\0\0\0");
        put(&mut bios, 9016, b"ROMDIR\0\0\0\0");
        assert_eq!(system("ps2.bin", &bios), Some(SystemFile::PlayStation2Bios));
    }

    #[test]
    fn packed_images_are_told_apart_by_kind_and_name() {
        let mut image = b"MComprHD".to_vec();
        put(&mut image, 48, &124u64.to_be_bytes());
        put(&mut image, 124, b"CHGD");
        let title = |name: &str, image: &[u8]| match look_at(name, image) {
            Some(Found::Game { title, .. }) => Some(title),
            _ => None,
        };
        assert_eq!(title("Unreal Tournament (USA).chd", &image), Some("dc"));
        put(&mut image, 124, b"DVD ");
        assert_eq!(title("Unreal Tournament (USA).chd", &image), Some("ps2"));
        assert_eq!(title("Crazy Taxi.chd", &image), None);
    }

    #[test]
    fn the_emulator_gets_the_file_it_can_read() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let mut track = Vec::new();
        put(&mut track, 0, b"SEGA SEGAKATANA ");
        put(&mut track, 128, b"UNREAL TOURNAMENT      ");
        track.resize(4096, 0);
        fs::write(at("track03.bin"), &track).unwrap();
        assert_eq!(
            identify(&at("track03.bin")).unwrap().unwrap().1,
            at("track03.bin")
        );
        fs::write(at("UT.gdi"), "1\n3 45000 4 2048 track03.bin 0\n").unwrap();
        assert_eq!(
            identify(&at("track03.bin")).unwrap().unwrap().1,
            at("UT.gdi")
        );
        assert_eq!(identify(&at("UT.gdi")).unwrap().unwrap().1, at("UT.gdi"));
    }

    #[test]
    fn a_game_of_the_playstation_3_says_itself_what_it_is() {
        let ours = description("DG", "BLES00200", "Unreal Tournament 3");
        // Without the program beside it, as when it is still packed.
        let look_at = |name: &str, bytes: &[u8]| glance(name, bytes.len() as u64, bytes.to_vec());
        assert_eq!(
            look_at("PARAM.SFO", &ours),
            Some(Found::Game {
                title: "ut3ps3",
                console: Console::PlayStation3,
                begins: None
            })
        );
        assert_eq!(
            glance_wants("X/PS3_GAME/param.sfo", ours.len() as u64),
            ours.len()
        );
        assert_eq!(
            look_at("param.sfo", &description("HG", "NPUB30000", "Other Game")),
            Some(Found::OtherGame {
                console: Console::PlayStation3,
                name: "Other Game".to_owned()
            })
        );
        // A save has a description too, and so has many another file a name.
        assert_eq!(
            look_at(
                "PARAM.SFO",
                &description("SD", "BLES00200", "Unreal Tournament 3")
            ),
            None
        );
        assert_eq!(look_at("PARAM.SFO", b"\0PSF"), None);
        assert_eq!(look_at("PARAM.SFO", b"nothing of the kind"), None);
        assert_eq!(look_at("OTHER.SFO", &ours), None);

        // What RPCS3 starts lies beside it, and the folder is the game.
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("My Game");
        let inner = game.join("PS3_GAME");
        fs::create_dir_all(inner.join("USRDIR")).unwrap();
        fs::write(inner.join("PARAM.SFO"), &ours).unwrap();
        assert_eq!(identify(&inner.join("PARAM.SFO")).unwrap(), None);
        let program = inner.join("USRDIR").join("EBOOT.BIN");
        fs::write(&program, b"SCE\0").unwrap();
        let (found, start) = identify(&inner.join("PARAM.SFO")).unwrap().unwrap();
        assert_eq!(
            (console(&found), &start),
            (Some(Console::PlayStation3), &program)
        );
        assert_eq!(playstation3_folder(&program), Some(inner.as_path()));
        fs::write(game.join("PS3_DISC.SFB"), b".SFB").unwrap();
        assert_eq!(playstation3_folder(&program), Some(game.as_path()));
        assert_eq!(playstation3_folder(dir.path()), None);
    }

    #[test]
    fn anything_else_is_nothing() {
        assert_eq!(look_at("empty.iso", b""), None);
        assert_eq!(look_at("notes.txt", b"nothing of the kind"), None);
        assert_eq!(look_at("list.gdi", b"1\n1 0 4 2352 gone.bin 0\n"), None);
    }
}
