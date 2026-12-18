// SPDX-License-Identifier: GPL-3.0-only

//! The music in the packages of Unreal Tournament 3: each piece is an object
//! of the class `SoundNodeWave`, and in it an Ogg Vorbis recording as it is.
//! Only what is needed to find them is read: the names, the imports for the
//! classes and the exports for where each object lies. Packages that are
//! compressed are left alone; the music of UT3 on the PC is not.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const TAG: u32 = 0x9E2A_83C1;
/// The version of UT3's packages. Others are laid out differently.
const VERSION: u16 = 512;
/// The package's tables are within this much of its start; more is refused.
const MOST_HEADER: u64 = 16 * 1024 * 1024;
const COMPRESSED: u32 = 0x0200_0000;

/// One recording in a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wave {
    pub name: String,
    /// Where the object lies in the file, and how long it is.
    pub offset: u64,
    pub size: u64,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

/// Reads little-endian values from the package's header.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, count: usize) -> io::Result<&[u8]> {
        let end = self
            .at
            .checked_add(count)
            .filter(|&end| end <= self.bytes.len());
        let end = end.ok_or_else(|| bad("the package ends too soon"))?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn i32(&mut self) -> io::Result<i32> {
        Ok(self.u32()? as i32)
    }

    fn count(&mut self) -> io::Result<usize> {
        usize::try_from(self.i32()?).map_err(|_| bad("a count below zero"))
    }

    /// A text: its length with the ending zero, negative if in UTF-16.
    fn text(&mut self) -> io::Result<String> {
        let length = self.i32()?;
        let (wide, length) = (length < 0, length.unsigned_abs() as usize);
        if length > 4096 {
            return Err(bad("a name too long"));
        }
        let text = if wide {
            let units: Vec<u16> = self
                .take(length * 2)?
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            self.take(length)?
                .iter()
                .map(|&byte| byte as char)
                .collect()
        };
        Ok(text.trim_end_matches('\0').to_owned())
    }

    /// A name: its place in the table and a number, written after it.
    fn name(&mut self, names: &[String]) -> io::Result<String> {
        let index = self.count()?;
        let number = self.i32()?;
        let name = names
            .get(index)
            .ok_or_else(|| bad("a name not in the table"))?;
        Ok(if number > 0 {
            format!("{name}_{}", number - 1)
        } else {
            name.clone()
        })
    }
}

/// The recordings of a package, in the order of its objects.
pub fn waves(path: &Path) -> io::Result<Vec<Wave>> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let mut start = [0; 4096];
    let read = file.read(&mut start)?;
    let mut head = Reader {
        bytes: &start[..read],
        at: 0,
    };
    if head.u32()? != TAG {
        return Err(bad("not an Unreal package"));
    }
    if head.u32()? as u16 != VERSION {
        return Err(bad("not a package of Unreal Tournament 3"));
    }
    let header_size = u64::from(head.u32()?);
    head.text()?;
    let flags = head.u32()?;
    if flags & COMPRESSED != 0 {
        return Err(bad("a compressed package"));
    }
    let (name_count, name_offset) = (head.count()?, head.u32()?);
    let (export_count, export_offset) = (head.count()?, head.u32()?);
    let (import_count, import_offset) = (head.count()?, head.u32()?);
    if header_size > MOST_HEADER.min(length) {
        return Err(bad("the tables are too large"));
    }
    let mut tables = vec![0; header_size as usize];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut tables)?;
    let at = |offset: u32| Reader {
        bytes: &tables,
        at: offset as usize,
    };

    let mut reader = at(name_offset);
    let names = (0..name_count)
        .map(|_| {
            let name = reader.text()?;
            reader.take(8)?;
            Ok(name)
        })
        .collect::<io::Result<Vec<_>>>()?;

    let mut reader = at(import_offset);
    let imports = (0..import_count)
        .map(|_| {
            reader.take(16)?;
            reader.take(4)?;
            reader.name(&names)
        })
        .collect::<io::Result<Vec<_>>>()?;

    let mut reader = at(export_offset);
    let mut waves = Vec::new();
    for _ in 0..export_count {
        let class = reader.i32()?;
        reader.take(8)?;
        let name = reader.name(&names)?;
        reader.take(4 + 8)?;
        let (size, offset) = (reader.u32()?, reader.u32()?);
        let components = reader.count()?;
        reader.take(components.checked_mul(12).ok_or_else(|| bad("too many"))?)?;
        reader.take(4)?;
        let generations = reader.count()?;
        reader.take(generations.checked_mul(4).ok_or_else(|| bad("too many"))?)?;
        reader.take(16 + 4)?;
        let is_wave = class < 0
            && imports
                .get((-(class + 1)) as usize)
                .is_some_and(|class| class == "SoundNodeWave");
        let (offset, size) = (u64::from(offset), u64::from(size));
        if is_wave && size > 0 && offset + size <= length {
            waves.push(Wave { name, offset, size });
        }
    }
    Ok(waves)
}

/// The Ogg recording in a wave: from its first page to the one that ends it.
pub fn recording(path: &Path, wave: &Wave) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(wave.offset))?;
    let mut bytes = vec![0; wave.size as usize];
    file.read_exact(&mut bytes)?;
    ogg_in(&bytes)
        .map(<[u8]>::to_vec)
        .ok_or_else(|| bad("no recording in it"))
}

/// The first whole Ogg stream in `bytes`.
pub(super) fn ogg_in(bytes: &[u8]) -> Option<&[u8]> {
    let start = bytes.windows(4).position(|four| four == b"OggS")?;
    let mut at = start;
    loop {
        let page = bytes.get(at..)?;
        if page.len() < 27 || &page[..4] != b"OggS" {
            return None;
        }
        let segments = page[26] as usize;
        let table = page.get(27..27 + segments)?;
        let end = at + 27 + segments + table.iter().map(|&size| size as usize).sum::<usize>();
        if end > bytes.len() {
            return None;
        }
        if page[5] & 4 != 0 {
            return Some(&bytes[start..end]);
        }
        at = end;
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A recording of two pages: the first and the last.
    pub(in crate::music) fn two_pages() -> Vec<u8> {
        [page(2, b"head"), page(4, b"tail")].concat()
    }

    fn page(flags: u8, body: &[u8]) -> Vec<u8> {
        let mut page = b"OggS".to_vec();
        page.extend([0, flags]);
        page.extend([0; 20]);
        page.push(1);
        page.push(body.len() as u8);
        page.extend(body);
        page
    }

    #[test]
    fn the_recording_is_cut_from_first_page_to_last() {
        let first = page(2, b"head");
        let last = page(4, b"tail");
        let mut bytes = b"properties of the object".to_vec();
        bytes.extend(&first);
        bytes.extend(&last);
        bytes.extend(b"what follows");
        let mut wanted = first.clone();
        wanted.extend(&last);
        assert_eq!(ogg_in(&bytes), Some(&wanted[..]));
        assert_eq!(ogg_in(&bytes[..bytes.len() - 20]), None, "cut short");
        assert_eq!(ogg_in(b"nothing"), None);
    }

    /// A package as UT3 writes one: names, one import, two exports.
    fn package(compressed: bool) -> Vec<u8> {
        let text = |text: &str| {
            let mut bytes = ((text.len() + 1) as i32).to_le_bytes().to_vec();
            bytes.extend(text.as_bytes());
            bytes.push(0);
            bytes
        };
        let mut names = Vec::new();
        for name in ["None", "SoundNodeWave", "A_Music_Test", "Other"] {
            names.extend(text(name));
            names.extend([0; 8]);
        }
        let mut import = [0u8; 20].to_vec();
        import.extend(1i32.to_le_bytes());
        import.extend(0i32.to_le_bytes());
        let recording = [page(2, b"a"), page(4, b"b")].concat();
        let export = |class: i32, name: i32, size: u32, offset: u32| {
            let mut bytes = Vec::new();
            bytes.extend(class.to_le_bytes());
            bytes.extend([0; 8]);
            bytes.extend(name.to_le_bytes());
            bytes.extend(0i32.to_le_bytes());
            bytes.extend([0; 12]);
            bytes.extend(size.to_le_bytes());
            bytes.extend(offset.to_le_bytes());
            bytes.extend(0i32.to_le_bytes());
            bytes.extend([0; 4]);
            bytes.extend(0i32.to_le_bytes());
            bytes.extend([0; 20]);
            bytes
        };
        let summary_size = 4 + 4 + 4 + text("None").len() + 4 + 6 * 4;
        let names_at = summary_size;
        let imports_at = names_at + names.len();
        let exports_at = imports_at + import.len();
        let export_size = export(0, 0, 0, 0).len();
        let data_at = exports_at + 2 * export_size;
        let mut bytes = Vec::new();
        bytes.extend(TAG.to_le_bytes());
        bytes.extend((u32::from(VERSION) | 30 << 16).to_le_bytes());
        bytes.extend((data_at as u32).to_le_bytes());
        bytes.extend(text("None"));
        bytes.extend((if compressed { COMPRESSED } else { 8 }).to_le_bytes());
        for (count, at) in [(4i32, names_at), (2, exports_at), (1, imports_at)] {
            bytes.extend(count.to_le_bytes());
            bytes.extend((at as u32).to_le_bytes());
        }
        bytes.extend(names);
        bytes.extend(import);
        let size = 9 + recording.len() as u32;
        bytes.extend(export(-1, 2, size, data_at as u32));
        bytes.extend(export(0, 3, 4, data_at as u32));
        bytes.extend(b"propertie");
        bytes.extend(recording);
        bytes
    }

    #[test]
    fn the_waves_of_a_package_are_found_by_their_class() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("A_Music_Test.upk");
        std::fs::write(&path, package(false)).unwrap();
        let found = waves(&path).unwrap();
        assert_eq!(found.len(), 1, "only the object of the class SoundNodeWave");
        assert_eq!(found[0].name, "A_Music_Test");
        let recording = recording(&path, &found[0]).unwrap();
        assert!(recording.starts_with(b"OggS") && recording.ends_with(b"b"));

        std::fs::write(&path, package(true)).unwrap();
        assert!(waves(&path).is_err(), "compressed is not read");
        std::fs::write(&path, b"short").unwrap();
        assert!(waves(&path).is_err());
    }
}
