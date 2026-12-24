// SPDX-License-Identifier: GPL-3.0-only

//! Reading `.umod` packages and their later brothers `.ut2mod` and
//! `.ut4mod`: what the setup program of the games used to open.
//!
//! The files lie one after the other as they are. Behind them is a list of
//! names, places and lengths, and the last twenty bytes say where the list
//! begins. The setup instructions inside are not followed; only the files
//! are of interest.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const MARK: u32 = 0x9FE3_C5A3;
const FOOTER: u64 = 20;
/// Bounds for the list, so that a broken package cannot ask for the moon.
const MAX_LIST: u64 = 8 * 1024 * 1024;
const MAX_FILES: usize = 20_000;

/// A file in the package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// With forward slashes, `System/ChaosUT.u`.
    pub name: String,
    offset: u64,
    pub size: u64,
}

pub fn is_package(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ending)| {
        ["umod", "ut2mod", "ut4mod"]
            .iter()
            .any(|known| ending.eq_ignore_ascii_case(known))
    })
}

fn broken(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// What is in the package.
pub fn list(path: &Path) -> io::Result<Vec<Item>> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    if length < FOOTER {
        return Err(broken("too short for a package"));
    }
    file.seek(SeekFrom::Start(length - FOOTER))?;
    let mut footer = [0; FOOTER as usize];
    file.read_exact(&mut footer)?;
    let number = |at: usize| {
        u32::from_le_bytes([footer[at], footer[at + 1], footer[at + 2], footer[at + 3]])
    };
    let start = u64::from(number(4));
    if number(0) != MARK || start > length - FOOTER || length - FOOTER - start > MAX_LIST {
        return Err(broken("not a package"));
    }
    file.seek(SeekFrom::Start(start))?;
    let mut list = vec![0; (length - FOOTER - start) as usize];
    file.read_exact(&mut list)?;
    let mut list = list.as_slice();
    let count = usize::try_from(index(&mut list)?).map_err(|_| broken("a wrong count"))?;
    if count > MAX_FILES {
        return Err(broken("too many files"));
    }
    (0..count)
        .map(|_| {
            let length = usize::try_from(index(&mut list)?).map_err(|_| broken("a wrong name"))?;
            let name = bytes(&mut list, length)?;
            let name: String = name
                .iter()
                .take_while(|byte| **byte != 0)
                .map(|byte| match byte {
                    b'\\' => '/',
                    byte => char::from(*byte),
                })
                .collect();
            let mut number = || -> io::Result<u64> {
                let bytes = bytes(&mut list, 4)?;
                Ok(u64::from(u32::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3],
                ])))
            };
            let (offset, size, _flags) = (number()?, number()?, number()?);
            if offset + size > start {
                return Err(broken("a file outside the package"));
            }
            Ok(Item { name, offset, size })
        })
        .collect()
}

/// The first bytes of a file in the package.
pub fn start(package: &Path, item: &Item, most: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(package)?;
    file.seek(SeekFrom::Start(item.offset))?;
    let mut start = Vec::new();
    file.take(item.size.min(most)).read_to_end(&mut start)?;
    Ok(start)
}

/// Copies a file out of the package.
pub fn take(package: &Path, item: &Item, target: &Path) -> io::Result<()> {
    let mut file = File::open(package)?;
    file.seek(SeekFrom::Start(item.offset))?;
    let mut target = File::create(target)?;
    let copied = io::copy(&mut file.take(item.size), &mut target)?;
    if copied != item.size {
        return Err(broken("the package ends early"));
    }
    Ok(())
}

fn bytes<'a>(list: &mut &'a [u8], count: usize) -> io::Result<&'a [u8]> {
    let (bytes, rest) = list
        .split_at_checked(count)
        .ok_or_else(|| broken("the list ends early"))?;
    *list = rest;
    Ok(bytes)
}

/// The engine's own way to write a number: short where it is small.
fn index(list: &mut &[u8]) -> io::Result<i64> {
    let first = bytes(list, 1)?[0];
    let mut value = i64::from(first & 0x3f);
    let mut more = first & 0x40 != 0;
    let mut shift = 6;
    while more {
        if shift > 27 {
            return Err(broken("a number that does not end"));
        }
        let byte = bytes(list, 1)?[0];
        value |= i64::from(byte & 0x7f) << shift;
        more = byte & 0x80 != 0;
        shift += 7;
    }
    Ok(if first & 0x80 != 0 { -value } else { value })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A package as the tool of the games makes it.
    pub fn package(files: &[(&str, &[u8])]) -> Vec<u8> {
        let number = |mut value: usize| {
            let mut out = vec![(value & 0x3f) as u8];
            value >>= 6;
            while value > 0 {
                let last = out.len() - 1;
                out[last] |= if last == 0 { 0x40 } else { 0x80 };
                out.push((value & 0x7f) as u8);
                value >>= 7;
            }
            out
        };
        let mut out = Vec::new();
        let mut list = number(files.len());
        for (name, bytes) in files {
            list.extend(number(name.len() + 1));
            list.extend(name.as_bytes());
            list.push(0);
            list.extend((out.len() as u32).to_le_bytes());
            list.extend((bytes.len() as u32).to_le_bytes());
            list.extend(0u32.to_le_bytes());
            out.extend(*bytes);
        }
        let start = out.len() as u32;
        out.extend(list);
        let size = out.len() as u32 + 20;
        for value in [MARK, start, size, 1, 0] {
            out.extend(value.to_le_bytes());
        }
        out
    }

    #[test]
    fn the_files_of_a_package_come_out_as_they_went_in() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.umod");
        let long = format!("System\\{}.u", "a".repeat(200));
        let bytes = package(&[("System\\A.u", b"abc"), (&long, &[7; 9000]), ("B.int", b"")]);
        std::fs::write(&path, &bytes).unwrap();
        let items = list(&path).unwrap();
        assert_eq!(items[0].name, "System/A.u");
        assert_eq!(items[1].name.len(), 209);
        assert_eq!(items[1].size, 9000);
        let out = dir.path().join("out");
        take(&path, &items[1], &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), [7; 9000]);
        take(&path, &items[2], &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"");
    }

    #[test]
    fn broken_packages_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.umod");
        let whole = package(&[("System\\A.u", b"abc")]);
        for length in 0..whole.len() {
            std::fs::write(&path, &whole[..length]).unwrap();
            assert!(list(&path).is_err(), "{length}");
        }
        // A file that would reach into the list.
        let mut wrong = whole.clone();
        let size = whole.len() - 20 - 8;
        wrong[size] = 0xff;
        std::fs::write(&path, wrong).unwrap();
        assert!(list(&path).is_err());
    }

    #[test]
    fn packages_are_known_by_their_ending() {
        assert!(is_package("ChaosUT.UMOD"));
        assert!(is_package("x.ut4mod"));
        assert!(!is_package("umod"));
        assert!(!is_package("x.zip"));
    }
}
