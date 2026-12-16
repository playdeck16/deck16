// SPDX-License-Identifier: GPL-3.0-only

//! What a file the user brings is: which game for which console, or which
//! system file. Only looks at what is in it, reads little and changes
//! nothing.

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Console {
    Xbox,
    PlayStation2,
    Dreamcast,
}

/// The files of a console that its games do not start without.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SystemFile {
    XboxBootRom,
    XboxBios,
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
const MEGABYTE: u64 = 1024 * 1024;
/// Nothing Deck16 reads from a disc is larger.
const MOST: u64 = 8 * MEGABYTE;

/// What a file is. `None`: nothing Deck16 knows.
pub fn recognise(path: &Path) -> io::Result<Option<Found>> {
    let ending = path
        .extension()
        .map(|ending| ending.to_string_lossy().to_ascii_lowercase());
    if matches!(ending.as_deref(), Some("gdi" | "cue")) {
        // A small text that names the files with the content.
        for track in tracks(path)? {
            if let Some(found) = look(&track)? {
                return Ok(Some(found));
            }
        }
        return Ok(None);
    }
    look(path)
}

fn look(path: &Path) -> io::Result<Option<Found>> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    if let Some(system) = system_file(&mut file, size, path)? {
        return Ok(Some(Found::System { file: system }));
    }
    for begins in [0, XBOX_GAME_PART] {
        if read_at(&mut file, begins + XBOX_HEADER, 20)? == XBOX_MARK {
            return xbox(&mut file, begins).map(Some);
        }
    }
    if let Some(name) = dreamcast_name(&mut file)? {
        let title = name.to_ascii_uppercase().contains("UNREAL TOURNAMENT");
        return Ok(Some(named(Console::Dreamcast, title.then_some("dc"), name)));
    }
    if let Some((program, volume)) = playstation2_names(&mut file)? {
        let title = matches!(
            program.replace(['_', '.', '-'], "").as_str(),
            "SLUS20034" | "SLES50074"
        ) || volume.to_ascii_uppercase().contains("UNREAL");
        let name = if volume.is_empty() { program } else { volume };
        return Ok(Some(named(
            Console::PlayStation2,
            title.then_some("ps2"),
            name,
        )));
    }
    Ok(None)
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
fn read_at(file: &mut File, from: u64, length: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.take(length.min(MOST)).read_to_end(&mut bytes)?;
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

fn system_file(file: &mut File, size: u64, path: &Path) -> io::Result<Option<SystemFile>> {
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

// -------------------------------------------------------------------- Xbox

/// Entries looked at in the first folder of a disc. It has a few dozen.
const MOST_ENTRIES: usize = 4096;

fn xbox(file: &mut File, begins: u64) -> io::Result<Found> {
    let name = xbox_name(file, begins)?.unwrap_or_default();
    let plain: String = name
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let title = if plain.contains("championship2") || plain.contains("liandriconflict") {
        "uc2"
    } else if plain.contains("unrealchampionship") {
        "uc"
    } else if plain.contains("unrealii") || plain.contains("unreal2") {
        "u2x"
    } else {
        let console = Console::Xbox;
        return Ok(Found::OtherGame { console, name });
    };
    Ok(Found::Game {
        title,
        console: Console::Xbox,
        begins: (begins > 0).then_some(begins),
    })
}

/// The name the game's program gives itself.
fn xbox_name(file: &mut File, begins: u64) -> io::Result<Option<String>> {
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
        if !name.eq_ignore_ascii_case(b"default.xbe") {
            continue;
        }
        let start = begins + number(entry, 4).unwrap_or(0) * SECTOR;
        let program = read_at(file, start, 64 * 1024)?;
        return Ok(program_name(&program));
    }
    Ok(None)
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
fn dreamcast_name(file: &mut File) -> io::Result<Option<String>> {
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
fn tracks(list: &Path) -> io::Result<Vec<PathBuf>> {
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

/// The name of the program the disc starts, and the name of the disc.
fn playstation2_names(file: &mut File) -> io::Result<Option<(String, String)>> {
    // ISO 9660, with plain sectors or whole ones as on a CD.
    for (whole, offset) in [(SECTOR, 0), (2352, 24), (2352, 16)] {
        let sector = |file: &mut File, at: u64| read_at(file, at * whole + offset, SECTOR);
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
                let program = start.lines().find_map(|line| {
                    let (key, value) = line.split_once('=')?;
                    (key.trim() == "BOOT2").then(|| {
                        let name = value.rsplit(['\\', '/', ':']).next().unwrap_or(value);
                        name.split(';').next().unwrap_or(name).trim().to_owned()
                    })
                });
                return Ok(program.map(|program| (program, text(&volume[40..72]))));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
    fn anything_else_is_nothing() {
        assert_eq!(look_at("empty.iso", b""), None);
        assert_eq!(look_at("notes.txt", b"nothing of the kind"), None);
        assert_eq!(look_at("list.gdi", b"1\n1 0 4 2352 gone.bin 0\n"), None);
    }
}
