// SPDX-License-Identifier: GPL-3.0-only

//! The music in the archive of the Unreal Tournament pre-alpha (UT4): one
//! `.pak` file with every asset of the game, and among them the pieces of
//! music, each an asset with an Ogg Vorbis recording in it as it is. Only
//! the archive's index is read, to find the assets in folders named
//! `Music`. Assets that are compressed or encrypted are left alone; the
//! game's music is neither.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

pub(crate) const MAGIC: u32 = 0x5A6F_12E1;
/// The footer: magic, version, where the index is and how long, its hash.
const FOOTER: u64 = 4 + 4 + 8 + 8 + 20;
/// The index of UT4's archive is about 2 MB; more is refused.
const MOST_INDEX: u64 = 64 * 1024 * 1024;
/// Shorter pieces are calls and jingles, not music to listen to.
const LEAST_MUSIC: u64 = 512 * 1024;
/// What comes before an asset's bytes: its entry once more, uncompressed.
const ENTRY: u64 = 8 + 8 + 8 + 4 + 20 + 1 + 4;

/// One piece of music in the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// The name of the asset, without its folders and ending.
    pub name: String,
    pub offset: u64,
    pub size: u64,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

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
        let end = end.ok_or_else(|| bad("the index ends too soon"))?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }

    fn count(&mut self) -> io::Result<usize> {
        usize::try_from(self.u32()? as i32).map_err(|_| bad("a count below zero"))
    }

    fn text(&mut self) -> io::Result<String> {
        let length = self.u32()? as i32;
        if !(0..=4096).contains(&length) {
            return Err(bad("a path the archive cannot have"));
        }
        let bytes = self.take(length as usize)?;
        Ok(String::from_utf8_lossy(bytes)
            .trim_end_matches('\0')
            .to_owned())
    }
}

/// The pieces of music in an archive, in the order of its index.
pub fn music(path: &Path) -> io::Result<Vec<Asset>> {
    let wanted = |name: &str| {
        name.rsplit('/')
            .nth(1)
            .is_some_and(|folder| folder.eq_ignore_ascii_case("Music"))
            && name.to_ascii_lowercase().ends_with(".uasset")
    };
    let mut found = plain_files(path, &wanted)?;
    found.retain(|asset| asset.size >= LEAST_MUSIC);
    for asset in &mut found {
        let file_name = asset.name.rsplit('/').next().unwrap_or_default();
        let stem = file_name
            .rsplit_once('.')
            .map_or(file_name, |(stem, _)| stem);
        asset.name = stem.to_owned();
    }
    Ok(found)
}

/// Files in an archive that lie in it as they are, with their whole paths.
pub(crate) fn plain_files(path: &Path, wanted: &dyn Fn(&str) -> bool) -> io::Result<Vec<Asset>> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    if length < FOOTER {
        return Err(bad("too short for an archive"));
    }
    file.seek(SeekFrom::Start(length - FOOTER))?;
    let mut footer = [0; FOOTER as usize];
    file.read_exact(&mut footer)?;
    let mut reader = Reader {
        bytes: &footer,
        at: 0,
    };
    if reader.u32()? != MAGIC {
        return Err(bad("not an archive of Unreal Engine 4"));
    }
    let version = reader.u32()?;
    if !(2..=4).contains(&version) {
        return Err(bad("an archive of another version"));
    }
    let (index_at, index_size) = (reader.u64()?, reader.u64()?);
    if index_size > MOST_INDEX || index_at.saturating_add(index_size) > length {
        return Err(bad("the index is not where it should be"));
    }
    let mut index = vec![0; index_size as usize];
    file.seek(SeekFrom::Start(index_at))?;
    file.read_exact(&mut index)?;
    let mut reader = Reader {
        bytes: &index,
        at: 0,
    };
    reader.text()?;
    let count = reader.count()?;
    let mut found = Vec::new();
    for _ in 0..count {
        let name = reader.text()?;
        let offset = reader.u64()?;
        let size = reader.u64()?;
        reader.u64()?;
        let compression = reader.u32()?;
        reader.take(20)?;
        if version >= 3 {
            if compression != 0 {
                let blocks = reader.count()?;
                reader.take(blocks.checked_mul(16).ok_or_else(|| bad("too many"))?)?;
            }
            let encrypted = reader.take(1)?[0] != 0;
            reader.u32()?;
            if encrypted {
                continue;
            }
        }
        let whole = offset.saturating_add(ENTRY).saturating_add(size) <= length;
        if compression == 0 && whole && wanted(&name) {
            found.push(Asset {
                name,
                offset: offset + ENTRY,
                size,
            });
        }
    }
    Ok(found)
}

/// The Ogg recording in an asset.
pub fn recording(path: &Path, asset: &Asset) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(asset.offset))?;
    let mut bytes = vec![0; asset.size as usize];
    file.read_exact(&mut bytes)?;
    super::ue3::ogg_in(&bytes)
        .map(<[u8]>::to_vec)
        .ok_or_else(|| bad("no recording in it"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Vec<u8> {
        let mut bytes = ((text.len() + 1) as i32).to_le_bytes().to_vec();
        bytes.extend(text.as_bytes());
        bytes.push(0);
        bytes
    }

    fn entry(offset: u64, size: u64, encrypted: bool) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend(offset.to_le_bytes());
        bytes.extend(size.to_le_bytes());
        bytes.extend(size.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
        bytes.extend([0; 20]);
        bytes.push(u8::from(encrypted));
        bytes.extend(0u32.to_le_bytes());
        bytes
    }

    #[test]
    fn music_is_found_in_folders_named_music_and_read() {
        let recording_bytes = super::super::ue3::tests::two_pages();
        let mut asset = b"properties".to_vec();
        asset.extend(&recording_bytes);
        asset.resize(LEAST_MUSIC as usize, 0);
        let size = asset.len() as u64;

        let mut archive = entry(0, size, false);
        archive.extend(&asset);
        let index_at = archive.len() as u64;
        let mut index = text("../../../");
        index.extend(4i32.to_le_bytes());
        for (name, encrypted) in [
            ("Game/Content/Audio/Music/Music_GoDown.uasset", false),
            ("Game/Content/Audio/Music/Music_Hidden.uasset", true),
            ("Game/Content/Audio/SoundClasses/Music.uasset", false),
            ("Game/Content/Audio/Music/Music_GoDown.uexp", false),
        ] {
            index.extend(text(name));
            index.extend(entry(0, size, encrypted));
        }
        archive.extend(&index);
        archive.extend(MAGIC.to_le_bytes());
        archive.extend(3u32.to_le_bytes());
        archive.extend(index_at.to_le_bytes());
        archive.extend((index.len() as u64).to_le_bytes());
        archive.extend([0; 20]);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Game.pak");
        std::fs::write(&path, archive).unwrap();
        let found = music(&path).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Music_GoDown");
        assert_eq!(recording(&path, &found[0]).unwrap(), recording_bytes);

        std::fs::write(
            &path,
            b"not an archive at all, long enough to have a footer",
        )
        .unwrap();
        assert!(music(&path).is_err());
    }
}
