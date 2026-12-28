// SPDX-License-Identifier: GPL-3.0-only

//! The profiles of Unreal Tournament 3 and of the Unreal Tournament of 2014.
//!
//! Both games keep the mouse and the angle of view not in their settings
//! files but in one of their own, beside the keys of the player. Here such a
//! file is read as if it were a settings file with one section, and only the
//! numbers that change are written back: everything else stays byte for byte.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

/// The one section of the text made of a profile.
pub(crate) const SECTION: &str = "Profile";
/// Far more than any profile holds.
const MAX_BYTES: usize = 8 * 1024 * 1024;

/// The numbers in the profile of the Unreal Tournament of 2014 that are
/// shown, by the names the game gives them.
const NAMES: [&str; 4] = [
    "PlayerFOV",
    "MouseSensitivity",
    "MouseAcceleration",
    "MouseAccelerationMax",
];

pub(crate) fn is_profile(file: &Path) -> bool {
    let name = file.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| {
        name.to_ascii_lowercase().ends_with(".ue3profile") || name.starts_with("user_profile_")
    })
}

/// The one Unreal Tournament 3 keeps for somebody without a name. It makes
/// it anew at every start and takes nothing from what was there.
const NOBODY: [&str; 2] = ["player.ue3profile", ".ue3profile"];

/// The profiles beside the settings in `folders` that their game reads.
pub(crate) fn beside(game: &str, folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = folders
        .iter()
        .filter_map(|folder| match game {
            "ut3" => Some(folder.parent()?.join("SaveData")),
            "ut4" => Some(folder.parent()?.parent()?.to_owned()),
            _ => None,
        })
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|file| file.is_file() && is_profile(file) && !is_nobodys(file))
        .collect();
    found.sort();
    found
}

/// Who played Unreal Tournament 3 last, by the name of the profile. A game
/// that goes straight to a server is there before it has signed the player
/// in, and would call them "Player" for the whole match.
pub(crate) fn last_player(folders: &[PathBuf]) -> Option<String> {
    let changed = |file: &PathBuf| fs::metadata(file).and_then(|file| file.modified()).ok();
    let file = beside("ut3", folders).into_iter().max_by_key(changed)?;
    let name = file.file_stem()?.to_str()?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-.[]".contains(c);
    name.chars().all(plain).then(|| name.to_owned())
}

fn is_nobodys(file: &Path) -> bool {
    let name = file.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| NOBODY.contains(&name.to_ascii_lowercase().as_str()))
}

/// The numbers of a profile as the text of a settings file.
pub(crate) fn read(file: &Path) -> io::Result<String> {
    if fs::metadata(file)?.len() > MAX_BYTES as u64 {
        return Err(unreadable());
    }
    let bytes = fs::read(file)?;
    let numbers = if is_third(file) {
        let plain = unpack(&bytes).ok_or_else(unreadable)?;
        third(&plain)
            .ok_or_else(unreadable)?
            .into_iter()
            .map(|(id, at)| (id.to_string(), whole(&plain, at).to_string()))
            .collect::<Vec<_>>()
    } else {
        NAMES
            .iter()
            .filter_map(|name| {
                let at = fourth(&bytes, name)?;
                let four = bytes[at..at + 4].try_into().ok()?;
                Some((name.to_string(), f32::from_le_bytes(four).to_string()))
            })
            .collect()
    };
    let lines: String = numbers
        .iter()
        .map(|(key, value)| format!("{key}={value}\r\n"))
        .collect();
    Ok(format!("[{SECTION}]\r\n{lines}"))
}

/// Writes the numbers of `text` into the profile. What the profile does not
/// have is left out: the game would not know it.
pub(crate) fn write(file: &Path, text: &str) -> io::Result<()> {
    let old = fs::read(file)?;
    let value = |key: &str| crate::screen::value_of(text, SECTION, key);
    let new = if is_third(file) {
        let mut plain = unpack(&old).ok_or_else(unreadable)?;
        for (id, at) in third(&plain).ok_or_else(unreadable)? {
            if let Some(number) = value(&id.to_string()).and_then(|text| text.parse::<i32>().ok()) {
                plain[at..at + 4].copy_from_slice(&number.to_be_bytes());
            }
        }
        let new = pack(&plain);
        // Never a file the game could not read.
        if unpack(&new).as_ref() != Some(&plain) {
            return Err(unreadable());
        }
        new
    } else {
        let mut new = old.clone();
        for name in NAMES {
            let number = value(name).and_then(|text| text.parse::<f32>().ok());
            if let (Some(number), Some(at)) = (number, fourth(&old, name)) {
                new[at..at + 4].copy_from_slice(&number.to_le_bytes());
            }
        }
        new
    };
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(".deck16-tmp");
    let half = file.with_file_name(name);
    let written = fs::write(&half, new).and_then(|()| {
        fs::set_permissions(&half, fs::metadata(file)?.permissions())?;
        crate::patient::rename(&half, file)
    });
    if written.is_err() {
        let _ = fs::remove_file(&half);
    }
    written
}

fn unreadable() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the profile cannot be read")
}

fn is_third(file: &Path) -> bool {
    file.extension()
        .is_some_and(|end| end.eq_ignore_ascii_case("ue3profile"))
}

/// Where the number of a name stands: the name, its kind, how long it is,
/// and the number after that.
fn fourth(bytes: &[u8], name: &str) -> Option<usize> {
    let mut head = Vec::new();
    for text in [name, "FloatProperty"] {
        head.extend((text.len() as u32 + 1).to_le_bytes());
        head.extend(text.as_bytes());
        head.push(0);
    }
    head.extend([4, 0, 0, 0, 0, 0, 0, 0, 0]);
    let mut places = bytes
        .windows(head.len())
        .enumerate()
        .filter(|(_, window)| *window == head)
        .map(|(at, _)| at + head.len())
        .filter(|at| at + 4 <= bytes.len());
    let only = places.next()?;
    // Twice would mean that this is not understood.
    places.next().is_none().then_some(only)
}

fn whole(plain: &[u8], at: usize) -> i32 {
    i32::from_be_bytes([plain[at], plain[at + 1], plain[at + 2], plain[at + 3]])
}

/// The whole numbers of an unpacked profile of the third game: the number of
/// each setting, and where its value stands.
fn third(plain: &[u8]) -> Option<Vec<(u32, usize)>> {
    let four = |at: usize| Some(u32::from_be_bytes(plain.get(at..at + 4)?.try_into().ok()?));
    let count = four(0)?;
    let mut at = 4;
    let mut found = Vec::new();
    for _ in 0..count {
        // Who it belongs to, its number and the kind of its value.
        let id = four(at + 1)?;
        let kind = *plain.get(at + 5)?;
        at += 6;
        let long = match kind {
            0 => 0,
            1 | 5 => 4,
            2 | 3 | 7 => 8,
            4 | 6 => 4 + four(at)? as usize,
            _ => return None,
        };
        if kind == 1 {
            found.push((id, at));
        }
        // And one more byte: who may see it.
        at = at.checked_add(long + 1)?;
        if at > plain.len() {
            return None;
        }
    }
    (at == plain.len()).then_some(found)
}

/// A checksum, how long the rest is, and the rest in the packing called LZO.
fn unpack(bytes: &[u8]) -> Option<Vec<u8>> {
    let (sum, rest) = bytes.split_at_checked(20)?;
    if Sha1::digest(rest).as_slice() != sum {
        return None;
    }
    let long = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    if long > MAX_BYTES {
        return None;
    }
    let plain = unpack_lzo(rest.get(4..)?, long)?;
    (plain.len() == long).then_some(plain)
}

fn pack(plain: &[u8]) -> Vec<u8> {
    let mut rest = (plain.len() as u32).to_be_bytes().to_vec();
    rest.extend(pack_lzo(plain));
    let mut bytes = Sha1::digest(&rest).to_vec();
    bytes.extend(rest);
    bytes
}

/// One run of bytes as they are, and the end. That is valid, only not small.
fn pack_lzo(plain: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(plain.len() + 16);
    match plain.len() {
        0 => {}
        long @ 1..=238 => out.push(long as u8 + 17),
        long => {
            let mut more = long - 18;
            out.push(0);
            while more > 255 {
                out.push(0);
                more -= 255;
            }
            out.push(more as u8);
        }
    }
    out.extend(plain);
    out.extend([17, 0, 0]);
    out
}

fn unpack_lzo(from: &[u8], most: usize) -> Option<Vec<u8>> {
    struct In<'a>(&'a [u8], usize);
    impl In<'_> {
        fn byte(&mut self) -> Option<usize> {
            self.1 += 1;
            self.0.get(self.1 - 1).map(|&byte| usize::from(byte))
        }
        /// A length that goes on as long as there are zeros.
        fn long(&mut self, base: usize) -> Option<usize> {
            let mut long = base;
            loop {
                match self.byte()? {
                    0 => long += 255,
                    last => return Some(long + last),
                }
            }
        }
        fn copy(&mut self, count: usize, out: &mut Vec<u8>) -> Option<()> {
            out.extend(self.0.get(self.1..self.1.checked_add(count)?)?);
            self.1 += count;
            Some(())
        }
    }
    let mut input = In(from, 0);
    let mut out = Vec::new();
    // How many bytes were just taken as they are: 4 stands for more.
    let mut before = 0;
    let mut code = input.byte()?;
    if code > 17 {
        input.copy(code - 17, &mut out)?;
        before = (code - 17).min(4);
        code = input.byte()?;
    }
    loop {
        if out.len() > most {
            return None;
        }
        let (back, long, after) = match code {
            0..=15 if before == 0 => {
                let count = if code == 0 { input.long(18)? } else { code + 3 };
                input.copy(count, &mut out)?;
                before = 4;
                code = input.byte()?;
                continue;
            }
            0..=15 => {
                let (base, long) = if before == 4 { (2049, 3) } else { (1, 2) };
                (base + (code >> 2) + (input.byte()? << 2), long, code & 3)
            }
            16..=63 => {
                let mask = if code >= 32 { 31 } else { 7 };
                let long = match code & mask {
                    0 => input.long(mask + 2)?,
                    short => short + 2,
                };
                let far = input.byte()? | input.byte()? << 8;
                let base = match code >= 32 {
                    true => 1,
                    false => 16_384 + ((code & 8) << 11),
                };
                let back = base + (far >> 2);
                if code < 32 && back == 16_384 {
                    return Some(out);
                }
                (back, long, far & 3)
            }
            _ => {
                let back = 1 + ((code >> 2) & 7) + (input.byte()? << 3);
                (back, (code >> 5) + 1, code & 3)
            }
        };
        let start = out.len().checked_sub(back)?;
        if out.len() + long > most {
            return None;
        }
        for at in start..start + long {
            out.push(out[at]);
        }
        input.copy(after, &mut out)?;
        before = after;
        code = input.byte()?;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The profile a game would have, with these numbers.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub(crate) fn sample(third: bool, numbers: &[(&str, f32)]) -> Vec<u8> {
        if third {
            let numbers: Vec<_> = numbers
                .iter()
                .map(|(id, number)| (id.parse().unwrap(), *number as i32))
                .collect();
            return pack(&plain(&numbers));
        }
        numbers
            .iter()
            .flat_map(|(name, number)| one(name, *number))
            .collect()
    }

    fn one(name: &str, number: f32) -> Vec<u8> {
        let mut bytes = (name.len() as u32 + 1).to_le_bytes().to_vec();
        bytes.extend(name.as_bytes());
        bytes.extend(b"\0\x0e\0\0\0FloatProperty\0\x04\0\0\0\0\0\0\0\0");
        bytes.extend(number.to_le_bytes());
        bytes
    }

    /// A profile of the third game with whole numbers and one text.
    fn plain(numbers: &[(u32, i32)]) -> Vec<u8> {
        let mut plain = (numbers.len() as u32 + 1).to_be_bytes().to_vec();
        for (id, number) in numbers {
            plain.push(2);
            plain.extend(id.to_be_bytes());
            plain.push(1);
            plain.extend(number.to_be_bytes());
            plain.push(0);
        }
        plain.push(2);
        plain.extend(404u32.to_be_bytes());
        plain.push(4);
        plain.extend(3u32.to_be_bytes());
        plain.extend(b"abc\0");
        plain
    }

    #[test]
    fn a_profile_of_the_third_game_changes_in_one_number_only() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Player.ue3profile");
        // Short and long runs are packed differently.
        for many in [1, 40] {
            let mut numbers: Vec<(u32, i32)> = (0..many).map(|id| (id, -1)).collect();
            numbers.push((423, 2500));
            fs::write(&file, pack(&plain(&numbers))).unwrap();
            let text = read(&file).unwrap();
            assert!(text.contains("\r\n423=2500\r\n"), "{text}");
            write(&file, &text.replace("423=2500", "423=1234")).unwrap();
            numbers.last_mut().unwrap().1 = 1234;
            let after = unpack(&fs::read(&file).unwrap()).unwrap();
            assert_eq!(after, plain(&numbers));
        }
        // A file that is not whole stays as it is.
        let mut broken = fs::read(&file).unwrap();
        *broken.last_mut().unwrap() ^= 1;
        fs::write(&file, &broken).unwrap();
        assert!(read(&file).is_err());
        assert!(write(&file, "[Profile]\n423=1\n").is_err());
        assert_eq!(fs::read(&file).unwrap(), broken);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn packed_repetitions_are_read_and_nonsense_is_refused() {
        // "abcd", then eight bytes from four back, then the end.
        let packed = [21, b'a', b'b', b'c', b'd', 0x2c - 6, 12, 0, 17, 0, 0];
        assert_eq!(unpack_lzo(&packed, 100).unwrap(), b"abcdabcdabcd");
        assert!(unpack_lzo(&packed, 11).is_none());
        // From before the beginning, and cut off.
        assert!(unpack_lzo(&[18, b'a', 0x26, 12, 0, 17, 0, 0], 100).is_none());
        for end in 0..packed.len() {
            assert!(unpack_lzo(&packed[..end], 100).is_none());
        }
    }

    #[test]
    fn a_profile_of_the_newest_game_changes_in_one_number_only() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("user_profile_2.local");
        let all = |number| [one("PlayerFOV", 100.0), one("MouseSensitivity", number)].concat();
        fs::write(&file, all(0.05)).unwrap();
        let text = read(&file).unwrap();
        assert_eq!(
            text,
            "[Profile]\r\nPlayerFOV=100\r\nMouseSensitivity=0.05\r\n"
        );
        write(&file, &text.replace("0.05", "0.0371")).unwrap();
        assert_eq!(fs::read(&file).unwrap(), all(0.0371));
    }

    #[test]
    fn the_last_player_is_known_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let (config, saved) = (dir.path().join("Config"), dir.path().join("SaveData"));
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&saved).unwrap();
        let folders = [config];
        for name in ["Player", "", "What ever"] {
            fs::write(saved.join(format!("{name}.ue3profile")), "").unwrap();
        }
        assert_eq!(last_player(&folders), None);
        fs::remove_file(saved.join("What ever.ue3profile")).unwrap();
        fs::write(saved.join("Malcolm.ue3profile"), "").unwrap();
        assert_eq!(last_player(&folders).as_deref(), Some("Malcolm"));
    }
}
