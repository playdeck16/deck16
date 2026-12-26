// SPDX-License-Identifier: GPL-3.0-only

//! Reading an ISO 9660 image ourselves, for the ones libarchive turns away.
//!
//! A program that rebuilds an image, to add a file or to take one out, may
//! leave small faults in its description. Fields that have to be empty are
//! not, for example, and libarchive then does not take the file for an image
//! at all. Windows and every drive read such a disc without a word. Little is
//! asked of this reader: the names of the files, the long ones of Joliet
//! where there are any, where each one begins and how long it is.

use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use super::archive::Listed;
use super::{
    hex, prepare_destination, safe_relative_path, ExtractError, ExtractLimits, ExtractReport,
    ExtractedFile,
};

const SECTOR: u64 = 2048;
/// Where the descriptions of the volume begin, and how many are looked at.
const FIRST: u64 = 16;
const MOST_DESCRIPTIONS: u64 = 32;
/// Folders in folders. The standard allows eight.
const DEEPEST: usize = 32;
/// No list of one folder is longer.
const LONGEST_LIST: u64 = 16 * 1024 * 1024;
const FORMAT: &str = "ISO 9660, read by Deck16";

/// A file on the disc.
struct Entry {
    path: String,
    /// Where it begins, in bytes.
    at: u64,
    size: u64,
}

fn damaged(what: &str) -> ExtractError {
    ExtractError::Read(format!("the image is damaged: {what}"))
}

fn opened(path: &Path) -> Result<File, ExtractError> {
    File::open(path).map_err(|error| ExtractError::Open {
        path: path.to_owned(),
        message: error.to_string(),
    })
}

fn read_at(file: &mut File, at: u64, length: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; length];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn number(bytes: &[u8], at: usize) -> u64 {
    u64::from(u32::from_le_bytes([
        bytes[at],
        bytes[at + 1],
        bytes[at + 2],
        bytes[at + 3],
    ]))
}

/// Whether a file says of itself that it is such an image.
pub(crate) fn is_image(path: &Path) -> bool {
    File::open(path)
        .and_then(|mut file| read_at(&mut file, FIRST * SECTOR, 6))
        .is_ok_and(|start| &start[1..] == b"CD001")
}

/// Whether an image ends well before the disc it is of does.
pub(crate) fn is_cut_short(path: &Path) -> bool {
    /// What may be missing: the empty sectors at the end of a disc.
    const SPARE: u64 = 1024 * 1024;
    let volume = File::open(path).and_then(|mut file| {
        let length = file.metadata()?.len();
        Ok((read_at(&mut file, FIRST * SECTOR, SECTOR as usize)?, length))
    });
    // How many sectors the disc has, and how large they are.
    volume.is_ok_and(|(volume, length)| {
        let sector = u64::from(u16::from_le_bytes([volume[128], volume[129]]));
        volume[0] == 1 && &volume[1..6] == b"CD001" && number(&volume, 80) * sector > length + SPARE
    })
}

/// The root folder (where its list begins, how long that is) and whether the
/// names are Joliet's.
fn root(file: &mut File) -> Result<(u64, u64, bool), ExtractError> {
    let mut plain = None;
    let mut joliet = None;
    for sector in FIRST..FIRST + MOST_DESCRIPTIONS {
        let Ok(volume) = read_at(file, sector * SECTOR, SECTOR as usize) else {
            break;
        };
        if &volume[1..6] != b"CD001" || volume[0] == 255 {
            break;
        }
        let place = (number(&volume, 158), number(&volume, 166));
        let long_names = [b"%/@", b"%/C", b"%/E"].contains(&&[volume[88], volume[89], volume[90]]);
        match volume[0] {
            1 if plain.is_none() => plain = Some(place),
            2 if long_names && joliet.is_none() => joliet = Some(place),
            _ => {}
        }
    }
    match (joliet, plain) {
        (Some((at, size)), _) => Ok((at, size, true)),
        (None, Some((at, size))) => Ok((at, size, false)),
        (None, None) => Err(damaged("it has no description of its volume")),
    }
}

fn name_of(bytes: &[u8], joliet: bool) -> String {
    let name: String = if joliet {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        bytes.iter().map(|byte| char::from(*byte)).collect()
    };
    // "NAME.EXT;1": the number is the version, and a name without an ending
    // still has the dot.
    let name = match name.rsplit_once(';') {
        Some((name, version)) if version.bytes().all(|byte| byte.is_ascii_digit()) => name,
        _ => &name,
    };
    if joliet {
        name.to_owned()
    } else {
        name.trim_end_matches('.').to_owned()
    }
}

/// Every file of the image.
fn entries(file: &mut File, limits: &ExtractLimits) -> Result<Vec<Entry>, ExtractError> {
    let length = file.metadata().map_or(0, |data| data.len());
    let (at, size, joliet) = root(file)?;
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut folders = vec![(at, size, String::new(), 0)];
    while let Some((sector, size, path, depth)) = folders.pop() {
        // A folder that leads back to one above would never end.
        if !seen.insert(sector) {
            continue;
        }
        let begins = sector.saturating_mul(SECTOR);
        if depth > DEEPEST || size > LONGEST_LIST || begins.saturating_add(size) > length {
            return Err(damaged("a folder is not where it should be"));
        }
        let list = read_at(file, begins, size as usize).map_err(|_| damaged("a folder ends"))?;
        let mut at = 0;
        while at + 34 <= list.len() {
            let record = usize::from(list[at]);
            if record == 0 {
                // Nothing more in this sector.
                at = (at / SECTOR as usize + 1) * SECTOR as usize;
                continue;
            }
            let named = usize::from(list[at + 32]);
            if record < 34 || at + record > list.len() || 33 + named > record {
                return Err(damaged("an entry of a folder is cut off"));
            }
            let entry = &list[at..at + record];
            at += record;
            let name = &entry[33..33 + named];
            let flags = entry[25];
            // The folder itself, the one above, and what only belongs to
            // another file.
            if name == [0] || name == [1] || flags & 4 != 0 {
                continue;
            }
            if flags & 0x80 != 0 {
                return Err(damaged("a file in several parts"));
            }
            let (begins, size) = (number(entry, 2) + u64::from(entry[1]), number(entry, 10));
            let path = format!("{path}{}", name_of(name, joliet));
            if flags & 2 != 0 {
                folders.push((begins, size, path + "/", depth + 1));
                continue;
            }
            if begins.saturating_mul(SECTOR).saturating_add(size) > length {
                return Err(damaged("a file goes beyond the end"));
            }
            if files.len() as u64 >= limits.max_entries {
                return Err(ExtractError::TooManyEntries {
                    limit: limits.max_entries,
                });
            }
            files.push(Entry {
                path,
                at: begins * SECTOR,
                size,
            });
        }
    }
    files.sort_by_key(|file| file.at);
    Ok(files)
}

/// What is in the image, as [`super::list_archive`] tells it.
pub(crate) fn list(
    image: &Path,
    limits: &ExtractLimits,
    peek: &mut dyn FnMut(&str, u64) -> usize,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Vec<Listed>, ExtractError> {
    let mut file = opened(image)?;
    let mut listed = Vec::new();
    for entry in entries(&mut file, limits)? {
        if !go_on() {
            return Err(ExtractError::Read("stopped".to_owned()));
        }
        let wanted = (peek(&entry.path, entry.size) as u64).min(entry.size) as usize;
        let start = read_at(&mut file, entry.at, wanted).map_err(|_| damaged("a file ends"))?;
        listed.push(Listed {
            path: entry.path,
            size: entry.size,
            start,
        });
    }
    Ok(listed)
}

/// Unpacks the image, as [`super::extract_some`] does.
pub(crate) fn extract(
    image: &Path,
    dest: &Path,
    limits: &ExtractLimits,
    wanted: &mut dyn FnMut(&str) -> bool,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<ExtractReport, ExtractError> {
    let mut file = opened(image)?;
    let entries = entries(&mut file, limits)?;
    prepare_destination(dest)?;
    let mut report = ExtractReport {
        format: FORMAT.to_owned(),
        files: Vec::new(),
        skipped: Vec::new(),
    };
    let mut total: u64 = 0;
    let mut buffer = vec![0u8; 1024 * 1024];
    for entry in entries {
        if !wanted(&entry.path) {
            continue;
        }
        let (relative, display) =
            safe_relative_path(&entry.path).map_err(|reason| ExtractError::UnsafePath {
                path: entry.path.clone(),
                reason,
            })?;
        total += entry.size;
        if total > limits.max_total_bytes {
            return Err(ExtractError::TooLarge {
                limit: limits.max_total_bytes,
            });
        }
        let target = dest.join(relative);
        let written = write(&mut file, &entry, &target, &mut buffer, watch);
        match written {
            Ok(sha256) => report.files.push(ExtractedFile {
                path: display,
                size: entry.size,
                sha256,
            }),
            Err(error) => {
                // Never leave a partly written file behind.
                let _ = fs::remove_file(&target);
                return Err(error);
            }
        }
    }
    Ok(report)
}

fn write(
    image: &mut File,
    entry: &Entry,
    target: &Path,
    buffer: &mut [u8],
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<String, ExtractError> {
    let write_error = |source: io::Error| ExtractError::Write {
        path: target.to_owned(),
        source,
    };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(write_error)?;
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|source| {
            if source.kind() == io::ErrorKind::AlreadyExists {
                ExtractError::AlreadyExists {
                    path: target.to_owned(),
                }
            } else {
                write_error(source)
            }
        })?;
    image
        .seek(SeekFrom::Start(entry.at))
        .map_err(|_| damaged("a file is not there"))?;
    let mut hasher = Sha256::new();
    let mut left = entry.size;
    while left > 0 {
        let length = left.min(buffer.len() as u64) as usize;
        let part = &mut buffer[..length];
        image.read_exact(part).map_err(|_| damaged("a file ends"))?;
        file.write_all(part).map_err(write_error)?;
        hasher.update(&*part);
        left -= part.len() as u64;
        if !watch(entry.at + entry.size - left) {
            return Err(ExtractError::Read("stopped".to_owned()));
        }
    }
    file.flush().map_err(write_error)?;
    Ok(hex(&hasher.finalize()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn both(value: u32) -> Vec<u8> {
        [value.to_le_bytes(), value.to_be_bytes()].concat()
    }

    fn record(name: &[u8], sector: u32, size: u32, folder: bool) -> Vec<u8> {
        let mut record = vec![0u8; 33];
        record[2..10].copy_from_slice(&both(sector));
        record[10..18].copy_from_slice(&both(size));
        record[25] = if folder { 2 } else { 0 };
        record[32] = name.len() as u8;
        record.extend(name);
        if record.len() % 2 == 1 {
            record.push(0);
        }
        record[0] = record.len() as u8;
        record
    }

    fn long(name: &str) -> Vec<u8> {
        name.encode_utf16().flat_map(u16::to_be_bytes).collect()
    }

    fn put(image: &mut Vec<u8>, sector: usize, bytes: &[u8]) {
        let at = sector * SECTOR as usize;
        if image.len() < at + bytes.len() {
            image.resize(at + bytes.len(), 0);
        }
        image[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn volume(kind: u8, root: u32, joliet: bool) -> Vec<u8> {
        let mut volume = vec![0u8; SECTOR as usize];
        volume[0] = kind;
        volume[1..6].copy_from_slice(b"CD001");
        volume[6] = 1;
        if joliet {
            volume[88..91].copy_from_slice(b"%/@");
        }
        let record = record(&[0], root, SECTOR as u32, true);
        volume[156..156 + record.len()].copy_from_slice(&record);
        volume
    }

    /// A small disc with short and long names: a setup, a program in
    /// `System`, and a folder `Crack` with another program. `sloppy` leaves
    /// the mark of the long names in the first description too, as the image
    /// did that this reader was written for.
    pub(crate) fn image(sloppy: bool) -> Vec<u8> {
        let mut image = Vec::new();
        put(&mut image, 16, &volume(1, 20, sloppy));
        put(&mut image, 17, &volume(2, 24, true));
        put(&mut image, 18, &volume(255, 0, false));
        let me = |sector| {
            [
                record(&[0], sector, 2048, true),
                record(&[1], 20, 2048, true),
            ]
            .concat()
        };
        // Short names.
        let root = [
            me(20),
            record(b"SETUP.EXE;1", 30, 5, false),
            record(b"SYSTEM", 21, 2048, true),
            record(b"CRACK", 22, 2048, true),
        ];
        put(&mut image, 20, &root.concat());
        let system = [me(21), record(b"UT2003.EXE;1", 31, 8, false)];
        put(&mut image, 21, &system.concat());
        let crack = [me(22), record(b"UT2003.EXE;1", 32, 7, false)];
        put(&mut image, 22, &crack.concat());
        // Long names.
        let root = [
            me(24),
            record(&long("Setup.exe;1"), 30, 5, false),
            record(&long("System"), 25, 2048, true),
            record(&long("Crack"), 26, 2048, true),
        ];
        put(&mut image, 24, &root.concat());
        let system = [me(25), record(&long("UT2003.exe;1"), 31, 8, false)];
        put(&mut image, 25, &system.concat());
        // A folder that leads back to the root must not go round in circles.
        let crack = [
            me(26),
            record(&long("UT2003.exe;1"), 32, 7, false),
            record(&long("again"), 24, 2048, true),
        ];
        put(&mut image, 26, &crack.concat());
        put(&mut image, 30, b"setup");
        put(&mut image, 31, b"original");
        put(&mut image, 32, b"cracked");
        put(&mut image, 33, &[0]);
        image
    }

    #[test]
    fn an_image_with_a_sloppy_description_is_read_with_its_long_names() {
        let dir = tempfile::tempdir().unwrap();
        for sloppy in [false, true] {
            let path = dir.path().join(format!("disc-{sloppy}.iso"));
            fs::write(&path, image(sloppy)).unwrap();
            assert!(is_image(&path));
            let limits = ExtractLimits::default();
            let listed = list(&path, &limits, &mut |_, _| 3, &mut || true).unwrap();
            let seen: Vec<(&str, u64, &[u8])> = listed
                .iter()
                .map(|file| (file.path.as_str(), file.size, file.start.as_slice()))
                .collect();
            assert_eq!(
                seen,
                [
                    ("Setup.exe", 5, &b"set"[..]),
                    ("System/UT2003.exe", 8, b"ori"),
                    ("Crack/UT2003.exe", 7, b"cra"),
                ]
            );

            // Through the same door as every archive.
            let dest = dir.path().join(format!("out-{sloppy}"));
            let mut wanted = |name: &str| !name.starts_with("Crack/");
            let report =
                super::super::extract_some(&path, &dest, &limits, &mut wanted, &mut |_| true)
                    .unwrap();
            assert_eq!(report.files.len(), 2);
            assert_eq!(
                fs::read(dest.join("System/UT2003.exe")).unwrap(),
                b"original"
            );
            assert!(!dest.join("Crack").exists());
        }
    }

    #[test]
    fn short_names_lose_their_version_and_damage_is_said() {
        let dir = tempfile::tempdir().unwrap();
        let mut only_short = image(false);
        put(&mut only_short, 17, &volume(255, 0, false));
        let path = dir.path().join("short.iso");
        fs::write(&path, &only_short).unwrap();
        let limits = ExtractLimits::default();
        let listed = list(&path, &limits, &mut |_, _| 0, &mut || true).unwrap();
        let names: Vec<&str> = listed.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(
            names,
            ["SETUP.EXE", "SYSTEM/UT2003.EXE", "CRACK/UT2003.EXE"]
        );

        // A file that would lie behind the end of the image.
        let mut cut = image(true);
        cut.truncate(31 * SECTOR as usize);
        fs::write(&path, &cut).unwrap();
        assert!(list(&path, &limits, &mut |_, _| 0, &mut || true).is_err());
        assert!(!is_image(&dir.path().join("none.iso")));
        fs::write(&path, b"no image").unwrap();
        assert!(!is_image(&path));
    }
}
