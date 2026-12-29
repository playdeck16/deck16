// SPDX-License-Identifier: GPL-3.0-only

//! Unpacks the setups of GOG, so that a game from there needs no windows to
//! click through under Wine. The setup's own silent mode gives up at its
//! first page, the one with the licence; Deck16 shows that licence itself.
//!
//! The setups are made with Inno Setup. Behind the program follow lists of
//! everything there is to install, packed with LZMA, and then the files. GOG
//! packs each file once more by itself, in parts of some megabytes, and has
//! the setup put them together again: which parts belong to which file is in
//! calls like `before_install('<md5>', 'System/Game.exe', 2)`, the part
//! itself is `after_install('<md5>', <packed>, <size>)`.
//!
//! Only the version of these lists is read that was tried, 5.5.7. With
//! anything else Deck16 opens the setup as before.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use md5::{Digest, Md5};

use super::common::write_error;
use super::{Cancel, InstallError};
use crate::extract::safe_relative_path;

/// Where the program of the setup says where everything is.
const TABLE: &[u8] = b"rDlPtS\xcd\xe6\xd7\x7b\x0b\x2a";
const VERSION: &[u8] = b"Inno Setup Setup Data (5.5.7) (u)";
/// The program in front is smaller than this.
const FRONT: u64 = 4 * 1024 * 1024;
/// More no list takes, unpacked.
const LISTS: usize = 256 * 1024 * 1024;
/// How long an entry about a packed piece is.
const PIECE: usize = 74;
/// No part of a file is larger than this.
const PART: u64 = 1024 * 1024 * 1024;

/// What is in a setup of GOG.
#[derive(Debug)]
pub struct Setup {
    file: PathBuf,
    /// Where the packed pieces begin.
    pieces: u64,
    files: Vec<Wanted>,
    /// Where its makers install it.
    pub name: String,
}

/// A file of the game with its parts in order.
#[derive(Debug, PartialEq, Eq)]
struct Wanted {
    path: String,
    md5: String,
    parts: Vec<Part>,
}

#[derive(Debug, PartialEq, Eq)]
struct Part {
    /// Behind the start of the pieces.
    at: u64,
    packed: u64,
    size: u64,
}

/// Reads one of the lists from its front to its end.
struct List<'a>(&'a [u8]);

impl<'a> List<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn number(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let length = self.number()?;
        self.take(length as usize)
    }

    fn text(&mut self) -> Option<String> {
        let units: Vec<u16> = self
            .bytes()?
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units).ok()
    }

    fn texts(&mut self, count: usize) -> Option<Vec<String>> {
        (0..count).map(|_| self.text()).collect()
    }
}

/// The folder on the drive the setups of GOG put all their games into.
pub(crate) const GAMES: &str = "GOG Games";

/// Whether a setup made with Inno Setup ends before it says it does. A
/// signature behind it may make it longer, never shorter.
pub(crate) fn is_cut_short(file: &Path) -> bool {
    let mut front = Vec::new();
    let Ok(length) = File::open(file).and_then(|file| {
        let length = file.metadata()?.len();
        file.take(FRONT).read_to_end(&mut front)?;
        Ok(length)
    }) else {
        return false;
    };
    let Some(at) = front.windows(TABLE.len()).position(|bytes| bytes == TABLE) else {
        return false;
    };
    let mut table = List(&front[at + TABLE.len()..]);
    // Another revision may have its numbers in other places.
    table.number() == Some(1) && table.number().is_some_and(|all| u64::from(all) > length)
}

/// Looks whether a file is such a setup. `None`: it is none, or one of a
/// kind Deck16 does not know.
pub fn open(file: &Path) -> Option<Setup> {
    let mut setup = File::open(file).ok()?;
    let mut front = Vec::new();
    (&mut setup).take(FRONT).read_to_end(&mut front).ok()?;
    let at = front
        .windows(TABLE.len())
        .position(|bytes| bytes == TABLE)?;
    let mut table = List(&front[at + TABLE.len()..]);
    // Revision, size of all, then the program: place, size and its sum.
    table.take(5 * 4)?;
    let (lists, pieces) = (table.number()?, table.number()?);
    setup.seek(SeekFrom::Start(lists.into())).ok()?;
    let mut version = [0; 64];
    setup.read_exact(&mut version).ok()?;
    if !version.starts_with(VERSION) {
        return None;
    }
    let what = block(&mut setup)?;
    let where_ = block(&mut setup)?;
    let (name, files) = read(&what, &where_)?;
    Some(Setup {
        file: file.to_owned(),
        pieces: pieces.into(),
        files,
        name,
    })
}

/// A packed list: its length, and then pieces of 4096 bytes, each behind a
/// sum of its own.
fn block(file: &mut File) -> Option<Vec<u8>> {
    let mut head = [0; 9];
    file.read_exact(&mut head).ok()?;
    let size = u32::from_le_bytes(head[4..8].try_into().ok()?);
    let mut raw = Vec::new();
    file.take(size.into()).read_to_end(&mut raw).ok()?;
    if raw.len() != size as usize {
        return None;
    }
    let mut packed = Vec::with_capacity(raw.len());
    for piece in raw.chunks(4100) {
        packed.extend_from_slice(piece.get(4..)?);
    }
    if head[8] == 0 {
        return Some(packed);
    }
    let properties = packed.get(..5)?.try_into().ok()?;
    deck16_archive_sys::unpack_lzma(properties, &packed[5..], LISTS)
}

/// The name of the game and its files, from the two lists.
fn read(what: &[u8], pieces: &[u8]) -> Option<(String, Vec<Wanted>)> {
    let mut list = List(what);
    let about = list.texts(28)?;
    // Licence, two more texts and the program of the setup.
    for _ in 0..4 {
        list.bytes()?;
    }
    let mut counts = [0usize; 16];
    for count in &mut counts {
        *count = list.number()? as usize;
    }
    let [languages, messages, permissions, types, components, tasks, folders, files, ..] = counts;
    // None of the setups of GOG has tasks.
    if tasks != 0 {
        return None;
    }
    // How the setup looks and what it needs.
    list.take(93)?;
    for _ in 0..languages {
        list.texts(6)?;
        for _ in 0..4 {
            list.bytes()?;
        }
        list.take(21)?;
    }
    for _ in 0..messages {
        list.bytes()?;
        list.bytes()?;
        list.take(4)?;
    }
    for _ in 0..permissions {
        list.bytes()?;
    }
    for _ in 0..types {
        list.texts(4)?;
        list.take(30)?;
    }
    for _ in 0..components {
        list.texts(5)?;
        list.take(42)?;
    }
    for _ in 0..folders {
        list.texts(7)?;
        list.take(27)?;
    }
    let mut wanted: Vec<Wanted> = Vec::new();
    // How many parts are still to come.
    let mut missing = 0;
    for _ in 0..files {
        let texts = list.texts(10)?;
        list.take(20)?;
        let piece = list.number()? as usize;
        // Attributes, size, permission, options and kind.
        list.take(4 + 8 + 2 + 4 + 1)?;
        let Some(after) = call(&texts[8], "after_install") else {
            continue;
        };
        if let Some(before) = call(&texts[9], "before_install") {
            let [md5, path, parts] = before.as_slice() else {
                return None;
            };
            if missing != 0 {
                return None;
            }
            missing = parts.parse().ok()?;
            wanted.push(Wanted {
                path: path.clone(),
                md5: md5.clone(),
                parts: Vec::new(),
            });
        }
        let [_, packed, size] = after.as_slice() else {
            return None;
        };
        missing = u32::checked_sub(missing, 1)?;
        let mut entry = List(pieces.get(piece.checked_mul(PIECE)?..)?.get(..PIECE)?);
        // Only setups in a single file.
        if (entry.number()?, entry.number()?) != (0, 0) {
            return None;
        }
        let at = entry.number()?.into();
        wanted.last_mut()?.parts.push(Part {
            at,
            packed: packed.parse().ok()?,
            size: size.parse().ok()?,
        });
    }
    (missing == 0 && !wanted.is_empty()).then(|| (about[0].clone(), wanted))
}

/// What is in the brackets of a call: `name('a', 'b', 3)`.
fn call(text: &str, name: &str) -> Option<Vec<String>> {
    let inside = text.strip_prefix(name)?.strip_prefix('(')?;
    let mut inside = inside.strip_suffix(')')?;
    let mut all = Vec::new();
    loop {
        inside = inside.trim_start();
        let rest = if let Some(quoted) = inside.strip_prefix('\'') {
            let (value, rest) = quoted.split_once('\'')?;
            all.push(value.to_owned());
            rest.trim_start()
        } else {
            let end = inside.find(',').unwrap_or(inside.len());
            all.push(inside[..end].trim().to_owned());
            &inside[end..]
        };
        if rest.is_empty() {
            return Some(all);
        }
        inside = rest.strip_prefix(',')?;
    }
}

impl Setup {
    /// What the game takes when it is unpacked.
    pub fn size(&self) -> u64 {
        let parts = self.files.iter().flat_map(|file| &file.parts);
        parts.fold(0, |sum, part| sum.saturating_add(part.size))
    }

    /// Puts all files of the game into `into`, each checked by its sum.
    /// `tell` hears how many bytes are there.
    pub fn unpack(
        &self,
        into: &Path,
        cancel: &Cancel,
        tell: &mut dyn FnMut(u64),
    ) -> Result<(), InstallError> {
        let damaged = || {
            let name = self.file.file_name().unwrap_or_default();
            InstallError::WrongFile(name.to_string_lossy().into_owned())
        };
        let mut setup = File::open(&self.file).map_err(|_| damaged())?;
        let mut done = 0;
        let mut spelling = Spelling::default();
        for file in &self.files {
            // The settings that a player changes, such as the keys, come from
            // a folder beside the game. XMP hears no key without them.
            let path = file
                .path
                .strip_prefix("__support/app/")
                .unwrap_or(&file.path);
            // What GOG's own programs need beside the game.
            if path.starts_with("__") {
                continue;
            }
            let (path, _) = safe_relative_path(path).map_err(|_| damaged())?;
            let target = into.join(spelling.of(&path));
            if let Some(folder) = target.parent() {
                fs::create_dir_all(folder).map_err(write_error(folder))?;
            }
            let mut out = File::create(&target).map_err(write_error(&target))?;
            let mut sum = Md5::new();
            for part in &file.parts {
                cancel.check()?;
                let bytes = self.part(&mut setup, part).ok_or_else(damaged)?;
                sum.update(&bytes);
                out.write_all(&bytes).map_err(write_error(&target))?;
                done += bytes.len() as u64;
                tell(done);
            }
            if crate::extract::hex(&sum.finalize()) != file.md5.to_ascii_lowercase() {
                return Err(damaged());
            }
        }
        Ok(())
    }

    fn part(&self, setup: &mut File, part: &Part) -> Option<Vec<u8>> {
        if part.size > PART {
            return None;
        }
        setup.seek(SeekFrom::Start(self.pieces + part.at)).ok()?;
        let mut mark = [0; 4];
        setup.read_exact(&mut mark).ok()?;
        if &mark != b"zlb\x1a" {
            return None;
        }
        unpack_zlib(setup.take(part.packed), part.size).ok()
    }
}

/// Every folder and file by one name. The setup writes `SYSTEM` and `system`
/// for the same folder, which Windows and macOS take for one and Linux for
/// two: the keys of XMP lay beside the game then, and the game was not found.
#[derive(Default)]
struct Spelling(BTreeMap<String, String>);

impl Spelling {
    /// A path the way its parts were first written.
    fn of(&mut self, path: &Path) -> PathBuf {
        let mut below = String::new();
        let mut spelled = PathBuf::new();
        for part in path {
            let part = part.to_string_lossy();
            let lower = part.to_lowercase();
            below += "/";
            below += &lower;
            spelled.push(self.0.entry(below.clone()).or_insert_with(|| {
                // As the rest of Deck16 and all these games call it.
                match lower.as_str() {
                    "system" => "System".to_owned(),
                    _ => part.into_owned(),
                }
            }));
        }
        spelled
    }
}

/// Unpacks one stream that has to come out at exactly `size` bytes.
pub(super) fn unpack_zlib(from: impl Read, size: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(size.min(PART) as usize);
    flate2::read::ZlibDecoder::new(from)
        .take(size.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 == size {
        Ok(bytes)
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calls_of_the_setup_are_read() {
        let all = call(
            "before_install('ab', 'System/A (1), b.exe', 3)",
            "before_install",
        );
        assert_eq!(all.unwrap(), ["ab", "System/A (1), b.exe", "3"]);
        assert_eq!(call("after_install('x', 1, 2)", "before_install"), None);
        assert_eq!(
            call("before_install_dependency('x', 'y', 1)", "before_install"),
            None
        );
        assert_eq!(call("after_install('x", "after_install"), None);
    }

    #[test]
    fn a_folder_written_in_two_ways_is_one() {
        let mut spelling = Spelling::default();
        let mut of = |path: &str| {
            let one = spelling.of(Path::new(path));
            one.to_string_lossy().replace('\\', "/")
        };
        assert_eq!(
            of("multiplayer/system/User.ini"),
            "multiplayer/System/User.ini"
        );
        assert_eq!(
            of("multiplayer/SYSTEM/U2XMP.exe"),
            "multiplayer/System/U2XMP.exe"
        );
        assert_eq!(
            of("multiplayer/SYSTEM/user.INI"),
            "multiplayer/System/User.ini"
        );
        assert_eq!(of("multiplayer/PARTICLES/a"), "multiplayer/PARTICLES/a");
        assert_eq!(of("multiplayer/Particles/b"), "multiplayer/PARTICLES/b");
        assert_eq!(of("singleplayer/Particles/b"), "singleplayer/Particles/b");
    }

    #[test]
    fn what_is_no_such_setup_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("setup.exe");
        assert!(open(&file).is_none());
        fs::write(&file, b"MZ").unwrap();
        assert!(open(&file).is_none());
        // Only the mark, and then nonsense.
        fs::write(&file, [TABLE, &[0xff; 64]].concat()).unwrap();
        assert!(open(&file).is_none());
        fs::write(&file, [TABLE, &[0; 300]].concat()).unwrap();
        assert!(open(&file).is_none());
        assert!(read(&[0xff; 64], &[]).is_none());
    }

    #[test]
    fn half_a_setup_is_told_from_a_whole_one() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("setup.exe");
        assert!(!is_cut_short(&file));
        let setup = |revision: u32, all: u32, length: usize| {
            let numbers = [revision.to_le_bytes(), all.to_le_bytes()].concat();
            let mut bytes = [b"MZ", TABLE, &numbers].concat();
            bytes.resize(length, 0);
            fs::write(&file, bytes).unwrap();
            is_cut_short(&file)
        };
        assert!(setup(1, 5000, 4999));
        assert!(!setup(1, 5000, 5000));
        // With a signature behind it.
        assert!(!setup(1, 5000, 7000));
        assert!(!setup(2, 5000, 4999));
        fs::write(&file, b"MZ").unwrap();
        assert!(!is_cut_short(&file));
    }

    /// With a setup of one's own: `DECK16_GOG_SETUP=... cargo test -- --ignored`.
    #[test]
    #[ignore = "needs a setup of GOG"]
    fn a_whole_setup_is_unpacked() {
        let setup = open(Path::new(&std::env::var_os("DECK16_GOG_SETUP").unwrap())).unwrap();
        let into = PathBuf::from(std::env::var_os("DECK16_INTO").unwrap());
        println!(
            "{} files, {} bytes, {}",
            setup.files.len(),
            setup.size(),
            setup.name
        );
        setup
            .unpack(&into, &Cancel::default(), &mut |_| {})
            .unwrap();
    }
}
