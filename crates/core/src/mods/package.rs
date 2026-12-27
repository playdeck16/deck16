// SPDX-License-Identifier: GPL-3.0-only

//! What a package of the first two engines names of others; [`newer`] reads
//! those after them. Without one of those the game ends with an error or
//! stays where it is, so it is good to know before the start.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::newer;

const TAG: u32 = 0x9e2a_83c1;
/// The third engine writes 180 and more, and everything in another order.
const NEWEST: u32 = 159;
/// More of anything has no package that is one.
const MOST: u32 = 1 << 20;
const LONGEST_NAME: usize = 1024;

/// The packages another one needs, by their names. An error for a file that
/// is none or is not to be read; nothing is said of what it needs then.
pub fn needs(file: &Path) -> io::Result<Vec<String>> {
    read(&mut BufReader::new(File::open(file)?)).or_else(|_| newer::needs(file))
}

/// Which of these packages the texts in another one name. What is loaded by
/// its name during a match, a weapon as `ChaosUT.Crossbow`, is not among
/// what the file says it needs. The names are in small letters.
pub fn names_in_texts(file: &Path, packages: &[String]) -> io::Result<Vec<String>> {
    let mut all = std::fs::read(file)?;
    all.make_ascii_lowercase();
    let mut named = Vec::new();
    for (dot, _) in all.iter().enumerate().filter(|(_, byte)| **byte == b'.') {
        // How long the text is stands right before it and may look like a
        // letter: only the end counts.
        let before = &all[..dot];
        for name in packages {
            if before.ends_with(name.as_bytes()) && !named.contains(name) {
                named.push(name.clone());
            }
        }
    }
    Ok(named)
}

/// To which of these maps a level leads: the way out of it names the next
/// one, as `Ortican2#start` or by the name alone.
pub fn leads_to(file: &Path, maps: &[String]) -> io::Result<Vec<usize>> {
    let mut all = std::fs::read(file)?;
    all.make_ascii_lowercase();
    let within = |byte: Option<&u8>| {
        byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(byte))
    };
    let names: Vec<String> = maps.iter().map(|map| map.to_ascii_lowercase()).collect();
    // A file has millions of places where a name could end, and hardly one of
    // them comes after a letter one of the names ends with.
    let mut last = [false; 256];
    for byte in names.iter().filter_map(|name| name.as_bytes().last()) {
        last[usize::from(*byte)] = true;
    }
    let mut found = vec![false; names.len()];
    for (at, pair) in all.windows(2).enumerate() {
        if !last[usize::from(pair[0])] || !matches!(pair[1], 0 | b'#' | b'?' | b'.') {
            continue;
        }
        let before = &all[..=at];
        for (name, found) in names.iter().zip(&mut found) {
            *found |= !name.is_empty()
                && before
                    .strip_suffix(name.as_bytes())
                    .is_some_and(|rest| !within(rest.last()));
        }
    }
    Ok((0..names.len()).filter(|at| found[*at]).collect())
}

/// The number a package was written with, and the one of its makers. `None`
/// for a file that is none.
pub fn version(start: &[u8]) -> Option<(u16, u16)> {
    let two = |at: usize| Some(u16::from_le_bytes([*start.get(at)?, *start.get(at + 1)?]));
    start.starts_with(&TAG.to_le_bytes()).then_some(())?;
    Some((two(4)?, two(6)?))
}

/// All names in a package, of which its beginning is enough.
pub fn names(file: &mut (impl Read + Seek)) -> io::Result<Vec<String>> {
    if number(file)? != TAG {
        return Err(broken());
    }
    let version = number(file)? & 0xffff;
    if version > NEWEST {
        return Err(broken());
    }
    let _flags = number(file)?;
    let (names, names_at) = (count(file)?, number(file)?);
    file.seek(SeekFrom::Start(names_at.into()))?;
    let mut all = Vec::new();
    for _ in 0..names {
        all.push(name(file, version)?);
        let _flags = number(file)?;
    }
    Ok(all)
}

/// Where the list of exports begins, which nobody here asks for.
const EXPORTS_AT: u64 = 20;

fn read(file: &mut (impl Read + Seek)) -> io::Result<Vec<String>> {
    let all = names(file)?;
    file.seek(SeekFrom::Start(EXPORTS_AT))?;
    let (_exports, _exports_at) = (number(file)?, number(file)?);
    let (imports, imports_at) = (count(file)?, number(file)?);
    let name = |at: i32| {
        let at = usize::try_from(at).map_err(|_| broken())?;
        all.get(at).ok_or_else(broken)
    };

    file.seek(SeekFrom::Start(imports_at.into()))?;
    let mut needs: Vec<String> = Vec::new();
    for _ in 0..imports {
        let _package_of_class = index(file)?;
        let class = index(file)?;
        let within = number(file)?;
        let object = index(file)?;
        // What lies in nothing else is a package of its own.
        if within == 0 && name(class)?.eq_ignore_ascii_case("Package") {
            let object = name(object)?;
            if !needs.iter().any(|one| one.eq_ignore_ascii_case(object)) {
                needs.push(object.clone());
            }
        }
    }
    Ok(needs)
}

fn broken() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "not a package that can be read")
}

fn byte(file: &mut impl Read) -> io::Result<u8> {
    let mut one = [0];
    file.read_exact(&mut one)?;
    Ok(one[0])
}

fn number(file: &mut impl Read) -> io::Result<u32> {
    let mut four = [0; 4];
    file.read_exact(&mut four)?;
    Ok(u32::from_le_bytes(four))
}

fn count(file: &mut impl Read) -> io::Result<u32> {
    number(file).and_then(|count| {
        if count > MOST {
            Err(broken())
        } else {
            Ok(count)
        }
    })
}

/// A number in as few bytes as it takes: the first has six bits of it and
/// the sign, each further one seven.
fn index(file: &mut impl Read) -> io::Result<i32> {
    let first = byte(file)?;
    let mut value = i64::from(first & 0x3f);
    let mut more = first & 0x40 != 0;
    let mut shift = 6;
    while more {
        if shift > 27 {
            return Err(broken());
        }
        let next = byte(file)?;
        value |= i64::from(next & 0x7f) << shift;
        shift += 7;
        more = next & 0x80 != 0;
    }
    let value = if first & 0x80 != 0 { -value } else { value };
    i32::try_from(value).map_err(|_| broken())
}

fn name(file: &mut impl Read, version: u32) -> io::Result<String> {
    let mut bytes = Vec::new();
    if version >= 64 {
        let length = usize::try_from(index(file)?).map_err(|_| broken())?;
        if length > LONGEST_NAME {
            return Err(broken());
        }
        bytes.resize(length, 0);
        file.read_exact(&mut bytes)?;
        if bytes.last() == Some(&0) {
            bytes.pop();
        }
    } else {
        loop {
            match byte(file)? {
                0 => break,
                _ if bytes.len() > LONGEST_NAME => return Err(broken()),
                one => bytes.push(one),
            }
        }
    }
    Ok(bytes.into_iter().map(char::from).collect())
}

/// A package that needs others and has nothing in it, for the tests.
#[cfg(test)]
pub(super) fn package(needs: &[&str]) -> Vec<u8> {
    package_of(121, 0, needs)
}

/// The same, written by one of the games.
#[cfg(test)]
pub(crate) fn package_of(version: u16, by: u16, needs: &[&str]) -> Vec<u8> {
    let mut names = vec!["Core", "Package"];
    names.extend(needs);
    let mut table = Vec::new();
    for name in &names {
        table.push(name.len() as u8 + 1);
        table.extend(name.as_bytes());
        table.extend([0; 5]);
    }
    let mut imports = Vec::new();
    for at in 0..needs.len() {
        imports.extend([0, 1, 0, 0, 0, 0, at as u8 + 2]);
    }
    let head = [
        TAG,
        u32::from(version) | u32::from(by) << 16,
        0,
        names.len() as u32,
        36,
        0,
        0,
        needs.len() as u32,
        36 + table.len() as u32,
    ];
    let mut bytes: Vec<u8> = head.iter().flat_map(|one| one.to_le_bytes()).collect();
    bytes.extend(table);
    bytes.extend(imports);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_level_says_where_its_way_out_leads() {
        let maps = ["End", "Level", "Level2", "Lev"].map(str::to_owned);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Level.unr");
        // The next one, its own name inside a longer one, and one that is
        // only a part of a word.
        std::fs::write(&file, b"\x06level2#start\0MyLevel.Texture\0EndGame\0").unwrap();
        assert_eq!(leads_to(&file, &maps).unwrap(), [2]);
        std::fs::write(&file, b"\x04END\0").unwrap();
        assert_eq!(leads_to(&file, &maps).unwrap(), [0]);
    }

    #[test]
    fn a_package_names_the_ones_it_needs() {
        let bytes = package(&["Engine", "SkaarjPack", "engine"]);
        assert_eq!(
            read(&mut Cursor::new(&bytes)).unwrap(),
            ["Engine", "SkaarjPack"]
        );
        // Cut off anywhere it is an error, never a wrong answer.
        for end in 0..bytes.len() {
            assert!(read(&mut Cursor::new(&bytes[..end])).is_err(), "{end}");
        }
        assert!(read(&mut Cursor::new(
            b"no package at all, but long enough to be read"
        ))
        .is_err());
    }

    #[test]
    fn numbers_take_as_many_bytes_as_they_need() {
        let of = |bytes: &[u8]| index(&mut Cursor::new(bytes)).ok();
        assert_eq!(of(&[0x05]), Some(5));
        assert_eq!(of(&[0x85]), Some(-5));
        assert_eq!(of(&[0x40, 0x01]), Some(64));
        assert_eq!(of(&[0x7f, 0xff, 0x01]), Some(63 + (127 << 6) + (1 << 13)));
        assert_eq!(of(&[0x40, 0xff, 0xff, 0xff, 0xff, 0x01]), None);
    }
}
