// SPDX-License-Identifier: GPL-3.0-only

//! What the packages of the third and the fourth engine need besides
//! themselves, for Unreal Tournament 3 and the Unreal Tournament of 2014.
//!
//! A package of the third engine begins like those before it, but its lists
//! are mostly packed (LZO). One of the fourth (`.pak`) is a whole folder of
//! small packages, each of which names others by where they lie in the
//! game: `/Game/Maps/DM-New`.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use super::later::{long, number, skip, text};

const TAG: u32 = 0x9e2a_83c1;
/// The third engine counts its packages from here up to the fourth.
const THIRD: std::ops::Range<u32> = 178..900;
/// More of anything than this is no package of these games.
const MOST: u32 = 1 << 20;
const MOST_BYTES: u64 = 64 * 1024 * 1024;
/// An entry in the list of what a package takes from others: the package
/// and the name of its class, what it lies in, and its name.
const IMPORT: usize = 28;

fn broken() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "not a package that can be read")
}

fn few(from: &mut &[u8]) -> io::Result<usize> {
    match number(from)? {
        count if count <= MOST => Ok(count as usize),
        _ => Err(broken()),
    }
}

fn read_at(file: &mut (impl Read + Seek), at: u64, size: u64) -> io::Result<Vec<u8>> {
    if size > MOST_BYTES {
        return Err(broken());
    }
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = Vec::new();
    file.take(size).read_to_end(&mut bytes)?;
    if bytes.len() as u64 == size {
        Ok(bytes)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

/// Where the names and the list of what is taken from others are.
struct Lists {
    names: (usize, usize),
    imports: (usize, usize),
    /// What stands behind each name.
    after_name: usize,
}

/// The packages these lists name, each once.
fn named(bytes: &[u8], lists: &Lists) -> io::Result<Vec<String>> {
    let (count, at) = lists.names;
    let mut from = bytes.get(at..).ok_or_else(broken)?;
    let mut names = Vec::new();
    for _ in 0..count {
        names.push(text(&mut from)?);
        skip(&mut from, lists.after_name)?;
    }
    let (count, at) = lists.imports;
    let end = at.checked_add(count * IMPORT).ok_or_else(broken)?;
    let imports = bytes.get(at..end).ok_or(io::ErrorKind::UnexpectedEof)?;
    let mut needs: Vec<String> = Vec::new();
    for mut one in imports.chunks_exact(IMPORT) {
        skip(&mut one, 8)?;
        let class = number(&mut one)? as usize;
        skip(&mut one, 4)?;
        let within = number(&mut one)?;
        let (object, copy) = (number(&mut one)? as usize, number(&mut one)?);
        let class = names.get(class).ok_or_else(broken)?;
        // What lies in nothing else is a package of its own.
        if within != 0 || !class.eq_ignore_ascii_case("Package") {
            continue;
        }
        let mut name = names.get(object).ok_or_else(broken)?.clone();
        if copy > 0 {
            name += &format!("_{}", copy - 1);
        }
        if !needs.iter().any(|need| need.eq_ignore_ascii_case(&name)) {
            needs.push(name);
        }
    }
    Ok(needs)
}

// ------------------------------------------------------- the third engine

/// The packages one of Unreal Tournament 3 needs, by their names. An error
/// for a file that is none or is packed in a way the game does not use.
pub fn needs(file: &Path) -> io::Result<Vec<String>> {
    let mut file = BufReader::new(File::open(file)?);
    let size = file.seek(SeekFrom::End(0))?;
    // The beginning is never packed. It has a list of its own that is only
    // long for a package that was saved a thousand times.
    let start = read_at(&mut file, 0, size.min(64 * 1024))?;
    let mut from = &start[..];
    if number(&mut from)? != TAG || !THIRD.contains(&(number(&mut from)? & 0xffff)) {
        return Err(broken());
    }
    skip(&mut from, 4)?;
    text(&mut from)?;
    skip(&mut from, 4)?;
    let names = (few(&mut from)?, number(&mut from)? as usize);
    skip(&mut from, 8)?;
    let imports = (few(&mut from)?, number(&mut from)? as usize);
    // The rest of the lists and the number of the package.
    skip(&mut from, 4 + 16)?;
    let saved = few(&mut from)?;
    skip(&mut from, saved * 12 + 8)?;
    let packed = number(&mut from)?;
    let chunks = few(&mut from)?;
    let lists = Lists {
        names,
        imports,
        after_name: 8,
    };
    let end = (imports.1 + imports.0 * IMPORT).max(names.1);
    if end as u64 > MOST_BYTES {
        return Err(broken());
    }
    let bytes = match packed {
        // Not packed; the names may go on behind the other list.
        0 => read_at(&mut file, 0, size.min(MOST_BYTES))?,
        2 => {
            let mut all = Vec::new();
            for at in 0..chunks {
                let to = number(&mut from)? as usize;
                skip(&mut from, 4)?;
                let (place, length) = (number(&mut from)?, number(&mut from)?);
                if at == 0 {
                    all.extend(start.get(..to).ok_or_else(broken)?);
                }
                if all.len() >= end {
                    break;
                }
                if all.len() != to {
                    return Err(broken());
                }
                let chunk = read_at(&mut file, place.into(), length.into())?;
                unpack(&chunk, &mut all)?;
            }
            all
        }
        _ => return Err(broken()),
    };
    named(&bytes, &lists)
}

/// Unpacks one piece of a package, which is itself made of blocks.
fn unpack(chunk: &[u8], all: &mut Vec<u8>) -> io::Result<()> {
    let mut from = chunk;
    let (tag, block) = (number(&mut from)?, number(&mut from)?);
    let (_, size) = (number(&mut from)?, number(&mut from)?);
    if tag != TAG || block == 0 || u64::from(size) > MOST_BYTES {
        return Err(broken());
    }
    let mut sizes = Vec::new();
    for _ in 0..size.div_ceil(block) {
        sizes.push((number(&mut from)? as usize, number(&mut from)? as usize));
    }
    for (packed, whole) in sizes {
        let bytes = from.get(..packed).ok_or(io::ErrorKind::UnexpectedEof)?;
        if whole > block as usize {
            return Err(broken());
        }
        all.extend(lzo(bytes, whole).ok_or_else(broken)?);
        skip(&mut from, packed)?;
    }
    Ok(())
}

/// Unpacks a block of LZO1X. `None` for anything that is not exactly `size`
/// bytes in the end.
fn lzo(from: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(size);
    let mut at = 0;
    let next = |at: &mut usize| {
        let byte = from.get(*at).copied().map(usize::from);
        *at += 1;
        byte
    };
    // A length that did not fit: every zero stands for 255 more.
    let longer = |at: &mut usize, base: usize| {
        let mut length = base;
        loop {
            match next(at)? {
                0 => length += 255,
                last => return Some(length + last),
            }
            if length > size + 512 {
                return None;
            }
        }
    };
    let plain = |out: &mut Vec<u8>, at: &mut usize, length: usize| {
        let end = at.checked_add(length)?;
        out.extend(from.get(*at..end)?);
        *at = end;
        (out.len() <= size).then_some(())
    };
    // How many bytes were taken over as they are before this step: none, one
    // to three, or a run (4).
    let mut before = 0;
    let first = usize::from(*from.first()?);
    if first > 17 {
        at = 1;
        plain(&mut out, &mut at, first - 17)?;
        before = (first - 17).min(4);
    }
    loop {
        let step = next(&mut at)?;
        let (back, length, then);
        if step < 16 {
            if before == 0 {
                let run = if step == 0 {
                    longer(&mut at, 18)?
                } else {
                    step + 3
                };
                plain(&mut out, &mut at, run)?;
                before = 4;
                continue;
            }
            let far = (step >> 2) + (next(&mut at)? << 2);
            (back, length) = if before == 4 {
                (far + 2049, 3)
            } else {
                (far + 1, 2)
            };
            then = step & 3;
        } else if step >= 64 {
            back = ((step >> 2) & 7) + (next(&mut at)? << 3) + 1;
            length = (step >> 5) + 1;
            then = step & 3;
        } else {
            let (mask, base) = if step >= 32 { (31, 33) } else { (7, 9) };
            length = match step & mask {
                0 => longer(&mut at, base)?,
                few => few + 2,
            };
            let two = next(&mut at)? | next(&mut at)? << 8;
            then = two & 3;
            back = if step >= 32 {
                (two >> 2) + 1
            } else {
                let far = ((step & 8) << 11) + (two >> 2);
                if far == 0 {
                    // The end.
                    return (out.len() == size).then_some(out);
                }
                far + 0x4000
            };
        }
        if out.len() + length > size {
            return None;
        }
        let start = out.len().checked_sub(back)?;
        for i in start..start + length {
            out.push(out[i]);
        }
        plain(&mut out, &mut at, then)?;
        before = then;
    }
}

// ------------------------------------------------------ the fourth engine

/// How a package of the fourth engine ends.
pub(super) const PAK_MAGIC: u32 = 0x5A6F_12E1;
/// Magic, version, where the list is, how long it is, and its SHA-1.
const PAK_END: u64 = 4 + 4 + 8 + 8 + 20;

/// One file in a package of the fourth engine.
struct Packed {
    /// Its whole path, from the folder of the game.
    path: String,
    at: u64,
    size: u64,
    /// Where its packed blocks begin and end. Nothing for one as it is.
    blocks: Vec<(u64, u64)>,
    /// What stands before it once more.
    head: u64,
    /// It is packed by a way we do not read, or locked.
    closed: bool,
}

impl Packed {
    /// What the engine calls it: `/Game/Maps/DM-New`. Nothing for files that
    /// are none of its packages.
    fn name(&self) -> Option<String> {
        let stem = [".umap", ".uasset"]
            .iter()
            .find_map(|ending| self.path.strip_suffix(ending))?;
        let (before, within) = stem.split_once("/Content/")?;
        let last = before.rsplit('/').next().unwrap_or(before);
        let root = if last == "Engine" || before.contains("/Plugins/") {
            last
        } else {
            "Game"
        };
        Some(format!("/{root}/{within}"))
    }
}

/// The list at the end of such a package. An error for what is none, or one
/// whose list is locked.
fn list(file: &mut (impl Read + Seek)) -> io::Result<Vec<Packed>> {
    let size = file.seek(SeekFrom::End(0))?;
    let end = size.checked_sub(PAK_END).ok_or_else(broken)?;
    let end = read_at(file, end, PAK_END)?;
    let mut end = &end[..];
    let (magic, version) = (number(&mut end)?, number(&mut end)?);
    let (at, length) = (long(&mut end)?, long(&mut end)?);
    let inside = at.checked_add(length).is_some_and(|end| end <= size);
    if magic != PAK_MAGIC || !(1..=4).contains(&version) || !inside {
        return Err(broken());
    }
    let list = read_at(file, at, length)?;
    let mut list = &list[..];
    let base = text(&mut list)?;
    let count = number(&mut list)?;
    let mut all = Vec::new();
    for _ in 0..count {
        let path = base.clone() + &text(&mut list)?;
        let (at, _, size) = (long(&mut list)?, long(&mut list)?, long(&mut list)?);
        let way = number(&mut list)?;
        let date = if version == 1 { 8 } else { 0 };
        skip(&mut list, date + 20)?;
        let mut head = 8 + 8 + 8 + 4 + date as u64 + 20;
        let mut blocks = Vec::new();
        let mut locked = false;
        if version >= 3 {
            if way != 0 {
                for _ in 0..few(&mut list)? {
                    blocks.push((long(&mut list)?, long(&mut list)?));
                }
            }
            locked = list.first().is_some_and(|byte| *byte != 0);
            skip(&mut list, 1 + 4)?;
            head += 1 + 4;
        }
        all.push(Packed {
            path,
            at,
            size,
            closed: locked || way > 1 || (way == 1 && blocks.is_empty()),
            blocks,
            head,
        });
    }
    Ok(all)
}

/// The maps in a package for the game of 2014, as the engine calls them.
pub fn maps_in_pak(file: &Path) -> io::Result<Vec<String>> {
    let all = list(&mut BufReader::new(File::open(file)?))?;
    let maps = all.iter().filter(|one| one.path.ends_with(".umap"));
    let mut maps: Vec<String> = maps
        .filter_map(|map| {
            let (_, within) = map.path.strip_suffix(".umap")?.split_once("/Content/")?;
            Some(format!("/Game/{within}"))
        })
        .collect();
    maps.sort();
    maps.dedup();
    Ok(maps)
}

/// The packages in such a file, in small letters. Kept as long as the file
/// stays the same: that of the game has fifteen thousand.
pub fn within_pak(file: &Path) -> io::Result<Arc<HashSet<String>>> {
    type Known = HashMap<PathBuf, (u64, Option<SystemTime>, Arc<HashSet<String>>)>;
    static READ: Mutex<Option<Known>> = Mutex::new(None);
    let about = fs::metadata(file)?;
    let (size, date) = (about.len(), about.modified().ok());
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    let read = read.get_or_insert_default();
    if let Some((_, _, names)) = read
        .get(file)
        .filter(|known| (known.0, known.1) == (size, date))
    {
        return Ok(names.clone());
    }
    let all = list(&mut BufReader::new(File::open(file)?))?;
    let names = all.iter().filter_map(Packed::name);
    let names: HashSet<String> = names.map(|name| name.to_lowercase()).collect();
    let names = Arc::new(names);
    read.insert(file.to_owned(), (size, date, names.clone()));
    Ok(names)
}

/// The packages that what is in such a file needs and that are not in it.
/// Code (`/Script/`) is not told: that is in the game or in a library.
pub fn needs_of_pak(file: &Path) -> io::Result<Vec<String>> {
    let own = within_pak(file)?;
    let mut file = BufReader::new(File::open(file)?);
    let mut seen = HashSet::new();
    let mut needs = Vec::new();
    for one in list(&mut file)? {
        if one.closed || one.name().is_none() {
            continue;
        }
        // The lists are at the beginning; how long they are they say there.
        let few = beginning(&mut file, &one, 256 * 1024).and_then(|bytes| needs_of_asset(&bytes));
        let of = few.or_else(|_| {
            let all = beginning(&mut file, &one, MOST_BYTES)?;
            needs_of_asset(&all)
        });
        // One that cannot be read says nothing about the others.
        for need in of.unwrap_or_default() {
            let small = need.to_lowercase();
            let is_place = small.starts_with('/')
                && !["/script/", "/temp/", "/memory/"]
                    .iter()
                    .any(|no| small.starts_with(no));
            if is_place && !own.contains(&small) && seen.insert(small) {
                needs.push(need);
            }
        }
    }
    Ok(needs)
}

fn beginning(file: &mut (impl Read + Seek), of: &Packed, most: u64) -> io::Result<Vec<u8>> {
    if of.blocks.is_empty() {
        return read_at(file, of.at + of.head, of.size.min(most));
    }
    let mut all = Vec::new();
    for (start, end) in &of.blocks {
        let size = end.checked_sub(*start).ok_or_else(broken)?;
        let block = read_at(file, *start, size)?;
        let unpacked = flate2::read::ZlibDecoder::new(&block[..]);
        unpacked.take(MOST_BYTES).read_to_end(&mut all)?;
        if all.len() as u64 >= most {
            break;
        }
    }
    Ok(all)
}

/// The packages a package of the fourth engine names.
fn needs_of_asset(bytes: &[u8]) -> io::Result<Vec<String>> {
    let mut from = bytes;
    // It counts its own versions below zero.
    if number(&mut from)? != TAG || !(-9..0).contains(&(number(&mut from)? as i32)) {
        return Err(broken());
    }
    skip(&mut from, 4 + 4 + 4)?;
    let versions = few(&mut from)?;
    skip(&mut from, versions * 20 + 4)?;
    text(&mut from)?;
    skip(&mut from, 4)?;
    let names = (few(&mut from)?, number(&mut from)? as usize);
    // Texts to be translated, and what it has itself.
    skip(&mut from, 8 + 8)?;
    let imports = (few(&mut from)?, number(&mut from)? as usize);
    let lists = Lists {
        names,
        imports,
        after_name: 4,
    };
    named(bytes, &lists)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A block of LZO that only takes over what is there.
    fn stored(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        match bytes.len() {
            0 => {}
            // The first byte has a meaning of its own.
            few @ 1..=238 => out.push(few as u8 + 17),
            many => {
                out.push(0);
                let mut rest = many - 18;
                while rest > 255 {
                    out.push(0);
                    rest -= 255;
                }
                out.push(rest as u8);
            }
        }
        out.extend(bytes);
        out.extend([0x11, 0, 0]);
        out
    }

    fn put_text(text: &str, to: &mut Vec<u8>) {
        to.extend((text.len() as u32 + 1).to_le_bytes());
        to.extend(text.as_bytes());
        to.push(0);
    }

    fn put(numbers: &[u32], to: &mut Vec<u8>) {
        to.extend(numbers.iter().flat_map(|one| one.to_le_bytes()));
    }

    /// The lists of names and of what is needed, as both engines have them.
    fn lists(needs: &[&str], after_name: usize) -> (Vec<u8>, Vec<u8>) {
        let mut names = Vec::new();
        for name in ["Core", "Package"].iter().chain(needs) {
            put_text(name, &mut names);
            names.extend(vec![0; after_name]);
        }
        let mut imports = Vec::new();
        for at in 0..needs.len() as u32 {
            put(&[0, 0, 1, 0, 0, at + 2, 0], &mut imports);
        }
        (names, imports)
    }

    /// A package of Unreal Tournament 3 that needs these.
    pub(in crate::mods) fn package(needs: &[&str], packed: bool) -> Vec<u8> {
        let (names, imports) = lists(needs, 8);
        let count = needs.len() as u32;
        let start = |chunks: &[u32]| {
            let mut head = Vec::new();
            put(&[TAG, 512, 0], &mut head);
            put_text("None", &mut head);
            // One chunk more is sixteen bytes more.
            let at = 105 + chunks.len() as u32 * 4;
            put(&[0, count + 2, at, 0, 0, count], &mut head);
            put(&[at + names.len() as u32, 0, 0, 0, 0, 0], &mut head);
            put(&[1, 0, 0, 0, 3809, 57], &mut head);
            put(&[if packed { 2 } else { 0 }], &mut head);
            put(&[chunks.len() as u32 / 4], &mut head);
            put(chunks, &mut head);
            put(&[0], &mut head);
            assert_eq!(head.len() as u32, at);
            head
        };
        let body = [names.clone(), imports].concat();
        if !packed {
            return [start(&[]), body].concat();
        }
        let block = stored(&body);
        let mut chunk = Vec::new();
        let (small, large) = (block.len() as u32, body.len() as u32);
        put(&[TAG, 0x20000, small, large, small, large], &mut chunk);
        chunk.extend(block);
        let at = 105 + 16;
        [start(&[at, large, at, chunk.len() as u32]), chunk].concat()
    }

    /// A package of the game of 2014 with these files, and what each needs.
    pub(in crate::mods) fn pak(files: &[(&str, &[&str])]) -> Vec<u8> {
        let (mut all, mut list) = (Vec::new(), Vec::new());
        put_text("../../../UnrealTournament/", &mut list);
        put(&[files.len() as u32], &mut list);
        for (path, needs) in files {
            let (names, imports) = lists(needs, 4);
            let count = needs.len() as u32;
            let mut asset = Vec::new();
            put(&[TAG, -7i32 as u32, 0, 0, 0, 0, 0], &mut asset);
            put_text("None", &mut asset);
            let at = asset.len() as u32 + 40;
            let imports_at = at + names.len() as u32;
            put(&[0, count + 2, at, 0, 0, 0, 0], &mut asset);
            put(&[count, imports_at, 0], &mut asset);
            asset.extend(names);
            asset.extend(imports);
            let mut about = Vec::new();
            about.extend((all.len() as u64).to_le_bytes());
            about.extend((asset.len() as u64).to_le_bytes());
            about.extend((asset.len() as u64).to_le_bytes());
            about.extend([0; 4 + 20 + 1 + 4]);
            put_text(path, &mut list);
            list.extend(&about);
            all.extend(about);
            all.extend(asset);
        }
        let at = all.len() as u64;
        all.extend(&list);
        put(&[PAK_MAGIC, 3], &mut all);
        all.extend(at.to_le_bytes());
        all.extend((list.len() as u64).to_le_bytes());
        all.extend([0; 20]);
        all
    }

    #[test]
    fn a_package_of_ut3_names_the_ones_it_needs() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("DM-New.ut3");
        for packed in [false, true] {
            let bytes = package(&["Engine", "BombingRun", "engine"], packed);
            fs::write(&file, &bytes).unwrap();
            assert_eq!(needs(&file).unwrap(), ["Engine", "BombingRun"]);
            for end in 0..bytes.len() {
                fs::write(&file, &bytes[..end]).unwrap();
                assert!(needs(&file).is_err(), "{packed} {end}");
            }
        }
        // An older one is for the reader of the older ones.
        fs::write(&file, super::super::package::package(&["Engine"])).unwrap();
        assert!(needs(&file).is_err());
    }

    #[test]
    fn lzo_takes_from_before_what_comes_again() {
        // Four letters, then eight bytes from four back, then the end.
        let again = [21, b'D', b'e', b'c', b'k', 0xec, 0, 0x11, 0, 0];
        assert_eq!(lzo(&again, 12).unwrap(), b"DeckDeckDeck");
        assert_eq!(lzo(&again, 11), None);
        assert_eq!(lzo(&again, 13), None);
        // From before the beginning.
        assert_eq!(lzo(&[18, b'D', 0xec, 0, 0x11, 0, 0], 9), None);
        for long in [1, 3, 4, 17, 238, 239, 273, 274, 5000] {
            let bytes: Vec<u8> = (0..long).map(|i| (i % 251) as u8).collect();
            assert_eq!(lzo(&stored(&bytes), long).as_deref(), Some(&bytes[..]));
        }
    }

    #[test]
    fn a_package_of_ut4_names_the_ones_it_needs() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("DM-New.pak");
        let bytes = pak(&[
            (
                "Content/Maps/DM-New.umap",
                &["/Script/Engine", "/Game/New/Wall", "/Game/Far/Floor"],
            ),
            ("Content/New/Wall.uasset", &["/Engine/Basic/Cube"]),
            ("Plugins/Cross/Content/A.uasset", &["/Game/far/floor"]),
        ]);
        fs::write(&file, &bytes).unwrap();
        assert_eq!(
            needs_of_pak(&file).unwrap(),
            ["/Game/Far/Floor", "/Engine/Basic/Cube"]
        );
        assert_eq!(maps_in_pak(&file).unwrap(), ["/Game/Maps/DM-New"]);
        let within = within_pak(&file).unwrap();
        assert!(within.contains("/cross/a") && within.contains("/game/new/wall"));
        fs::write(&file, &bytes[..bytes.len() - 1]).unwrap();
        assert!(needs_of_pak(&file).is_err());
    }
}
