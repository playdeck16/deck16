// SPDX-License-Identifier: GPL-3.0-only

//! Setups made with NSIS, the installer of Nullsoft, read like an archive.
//!
//! Many mods from the years after 2002 come as such a program. Behind the
//! program lies a list of steps, packed, and behind that the files. Nothing
//! is run and no step is followed but two: which folder is meant from here
//! on, and which file is laid there. The folder the user would choose is the
//! root of what comes out; files for other places, like the plugins of the
//! setup itself, are left out.
//!
//! Read are the versions from 2.0 on, in both ways of writing text, with all
//! three kinds of packing.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use super::packed::{unpack, Method};
use super::{
    hex, prepare_destination, safe_relative_path, ExtractError, ExtractLimits, ExtractReport,
    ExtractedFile, Listed,
};

const MARK: &[u8; 16] = b"\xef\xbe\xad\xdeNullsoftInst";
/// The mark stands at the start of a sector, behind the program.
const SECTOR: usize = 512;
/// The program in front is smaller than this.
const FRONT: u64 = 8 * 1024 * 1024;
/// Set for the program that takes everything away again.
const UNINSTALLER: u32 = 1;
/// More no list of steps takes, unpacked.
const LIST: u32 = 64 * 1024 * 1024;
const STEP: usize = 28;
/// No text and no path is longer; the setups themselves stop at 8192.
const TEXT: usize = 8192;
/// How a file of a setup is called where the setup is broken off.
const PACKED: u32 = 0x8000_0000;

// The steps that matter, the same in all versions since 2.0.
const FOLDER: u32 = 11;
const FILE: u32 = 20;
const ASSIGN: u32 = 25;

// Places by their numbers, the same as well.
const CURRENT: u32 = 22;
const TEMPORARY: u32 = 25;
const PLUGINS: u32 = 26;

/// A setup that can be read.
#[derive(Debug)]
pub(super) struct Setup {
    /// Where the packed files begin; the list of steps in one stream with
    /// them counts as in front.
    data: u64,
    method: Method,
    /// All files in one stream.
    solid: bool,
    /// Where the file ends for the setup.
    end: u64,
    items: Vec<Item>,
    /// What its makers measured that it takes, in bytes.
    pub announced: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    path: String,
    /// Behind the start of the files.
    at: u32,
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn damaged(what: &str) -> ExtractError {
    ExtractError::Read(format!("setup of NSIS: {what}"))
}

/// Where the setup begins behind the program, if the file is one.
pub(super) fn begins(file: &Path) -> Option<u64> {
    let mut front = Vec::new();
    File::open(file)
        .ok()?
        .take(FRONT)
        .read_to_end(&mut front)
        .ok()?;
    front
        .chunks(SECTOR)
        .position(|sector| {
            sector.get(4..20) == Some(MARK)
                && number(sector, 0).is_some_and(|f| f & UNINSTALLER == 0)
        })
        .map(|sector| (sector * SECTOR) as u64)
}

/// Whether all of the setup that begins at `at` is there.
pub(super) fn is_whole(path: &Path, at: u64) -> bool {
    let whole = || {
        let mut file = File::open(path).ok()?;
        let length = file.metadata().ok()?.len();
        let mut size = [0; 4];
        file.seek(SeekFrom::Start(at + 24)).ok()?;
        file.read_exact(&mut size).ok()?;
        Some(at + u64::from(u32::from_le_bytes(size)) <= length)
    };
    whole().unwrap_or(false)
}

impl Setup {
    /// Reads what is in the setup that begins at `at`.
    pub fn open(file: &Path, at: u64) -> Result<Setup, ExtractError> {
        let unreadable = |error: io::Error| damaged(&error.to_string());
        let mut source = File::open(file).map_err(|error| ExtractError::Open {
            path: file.to_owned(),
            message: error.to_string(),
        })?;
        let length = source.metadata().map_err(unreadable)?.len();
        source.seek(SeekFrom::Start(at)).map_err(unreadable)?;
        let mut head = [0; 28 + 4 + 8];
        source.read_exact(&mut head).map_err(unreadable)?;
        let size = number(&head, 20).unwrap_or_default();
        let whole = number(&head, 24).unwrap_or_default();
        let end = at + u64::from(whole);
        if end > length {
            // Only a part of it was fetched.
            return Err(damaged("the file ends early"));
        }
        if !(4 + 64..=LIST).contains(&size) {
            return Err(damaged("a wrong length"));
        }
        let begin = at + 28;
        let first = number(&head, 28).unwrap_or_default();
        // A length in front of each piece, or one stream for everything.
        // Such a stream may begin with bytes that look like a length, so
        // where the one cannot be read the other is tried.
        let mut ways = Vec::new();
        if first == size {
            ways.push((false, Method::Deflate, begin + 4 + u64::from(size)));
        } else {
            let data = begin + 4 + u64::from(first & !PACKED);
            if first & 0xff00_0000 == PACKED && data <= end {
                ways.push((false, Method::of(&head[32..]), data));
            }
            ways.push((true, Method::of(&head[28..]), begin));
        }
        let mut why = damaged("a wrong length");
        for (solid, method, data) in ways {
            let list = if first == size {
                let mut list = vec![0; size as usize];
                let place = source.seek(SeekFrom::Start(begin + 4));
                place
                    .and_then(|_| source.read_exact(&mut list))
                    .map(|()| list)
                    .map_err(unreadable)
            } else {
                let (from, until) = match solid {
                    true => (begin, end),
                    false => (begin + 4, data),
                };
                source.seek(SeekFrom::Start(from)).map_err(unreadable)?;
                let mut packed = BufReader::new((&source).take(until - from));
                first_list(method, &mut packed, solid, size)
            };
            match list.and_then(|list| read(&list).ok_or_else(|| damaged("steps nobody can read")))
            {
                Ok((items, announced)) => {
                    return Ok(Setup {
                        data,
                        method,
                        solid,
                        end,
                        items,
                        announced,
                    })
                }
                Err(error) => why = error,
            }
        }
        Err(why)
    }

    /// What is in it. The sizes are not said in front of the files, so they
    /// are 0 but for those of which the first bytes are wanted.
    pub fn list(
        &self,
        file: &Path,
        limits: &ExtractLimits,
        peek: &mut dyn FnMut(&str, u64) -> usize,
        go_on: &mut dyn FnMut() -> bool,
    ) -> Result<Vec<Listed>, ExtractError> {
        self.few_enough(limits)?;
        let mut listed: Vec<Listed> = Vec::with_capacity(self.items.len());
        // Which of them begin at a place, and how much of each is wanted.
        let mut wanted: BTreeMap<u32, usize> = BTreeMap::new();
        for item in &self.items {
            let bytes = peek(&item.path, 0);
            if bytes > 0 {
                let most = wanted.entry(item.at).or_default();
                *most = bytes.max(*most);
            }
            listed.push(Listed {
                path: item.path.clone(),
                size: 0,
                start: Vec::new(),
            });
        }
        let mut starts: HashMap<u32, Vec<u8>> = HashMap::new();
        let places: Vec<u32> = wanted.keys().copied().collect();
        self.walk(file, &places, &mut |at, piece| {
            if !go_on() {
                return Err(ExtractError::Read("stopped".to_owned()));
            }
            let start = starts.entry(at).or_default();
            if let Piece::Bytes(bytes, _) = piece {
                let missing = wanted[&at] - start.len();
                start.extend_from_slice(&bytes[..bytes.len().min(missing)]);
            }
            Ok(start.len() < wanted[&at])
        })?;
        for (item, listed) in self.items.iter().zip(&mut listed) {
            if let Some(start) = starts.get(&item.at) {
                listed.start.clone_from(start);
            }
        }
        Ok(listed)
    }

    fn few_enough(&self, limits: &ExtractLimits) -> Result<(), ExtractError> {
        if self.items.len() as u64 > limits.max_entries {
            return Err(ExtractError::TooManyEntries {
                limit: limits.max_entries,
            });
        }
        Ok(())
    }

    /// Unpacks the files `wanted` says yes to, as
    /// [`super::extract_some`] does.
    pub fn extract(
        &self,
        file: &Path,
        dest: &Path,
        limits: &ExtractLimits,
        wanted: &mut dyn FnMut(&str) -> bool,
        watch: &mut dyn FnMut(u64) -> bool,
    ) -> Result<ExtractReport, ExtractError> {
        self.few_enough(limits)?;
        prepare_destination(dest)?;
        // Two names for one file share its place.
        let mut names: BTreeMap<u32, Vec<&str>> = BTreeMap::new();
        for item in self.items.iter().filter(|item| wanted(&item.path)) {
            names.entry(item.at).or_default().push(&item.path);
        }
        let mut report = ExtractReport {
            format: "NSIS".to_owned(),
            files: Vec::new(),
            skipped: Vec::new(),
        };
        let places: Vec<u32> = names.keys().copied().collect();
        let mut total = 0u64;
        let mut open: Option<Writing> = None;
        let result = self.walk(file, &places, &mut |at, piece| {
            match piece {
                Piece::Begin => open = Some(Writing::begin(dest, names[&at][0])?),
                Piece::Bytes(bytes, read) => {
                    total += bytes.len() as u64;
                    if total > limits.max_total_bytes {
                        return Err(ExtractError::TooLarge {
                            limit: limits.max_total_bytes,
                        });
                    }
                    if let Some(writing) = &mut open {
                        writing.add(bytes)?;
                    }
                    if !watch(read) {
                        return Err(ExtractError::Read("stopped".to_owned()));
                    }
                }
                Piece::End => {
                    let Some(done) = open.take() else {
                        return Ok(true);
                    };
                    let first = done.end()?;
                    for name in &names[&at][1..] {
                        total += first.size;
                        if total > limits.max_total_bytes {
                            return Err(ExtractError::TooLarge {
                                limit: limits.max_total_bytes,
                            });
                        }
                        let mut again = Writing::begin(dest, name)?;
                        let from = dest.join(&first.path);
                        let copied = fs::copy(&from, &again.target);
                        copied.map_err(write_error(&again.target))?;
                        again.size = first.size;
                        report.files.push(ExtractedFile {
                            path: std::mem::take(&mut again.path),
                            ..first.clone()
                        });
                    }
                    report.files.push(first);
                }
            }
            Ok(true)
        });
        if let Err(error) = result {
            // Never leave a partly written file behind.
            if let Some(half) = open {
                let _ = fs::remove_file(half.target);
            }
            return Err(error);
        }
        Ok(report)
    }

    /// Hands on the files that begin at these places, which are in order,
    /// piece by piece. With false as the answer the rest of a file is
    /// passed over.
    fn walk(
        &self,
        file: &Path,
        places: &[u32],
        each: &mut dyn FnMut(u32, Piece) -> Result<bool, ExtractError>,
    ) -> Result<(), ExtractError> {
        if places.is_empty() {
            return Ok(());
        }
        let unreadable = |error: io::Error| damaged(&error.to_string());
        let mut source = File::open(file).map_err(unreadable)?;
        if self.solid {
            return self.walk_stream(&source, places, each);
        }
        for &at in places {
            let start = self.data + u64::from(at);
            source.seek(SeekFrom::Start(start)).map_err(unreadable)?;
            let mut size = [0; 4];
            source.read_exact(&mut size).map_err(unreadable)?;
            let size = u32::from_le_bytes(size);
            let length = u64::from(size & !PACKED);
            let begin = start + 4;
            if begin + length > self.end {
                return Err(damaged("a file outside the setup"));
            }
            let mut wants = each(at, Piece::Begin)?;
            let packed = Counted {
                from: RefCell::new(BufReader::new((&source).take(length))),
                read: Cell::new(begin),
            };
            if size & PACKED == 0 {
                let mut buffer = vec![0; 256 * 1024];
                let mut left = length;
                while wants && left > 0 {
                    let read = (&packed).read(&mut buffer).map_err(unreadable)?;
                    if read == 0 {
                        return Err(damaged("the file ends early"));
                    }
                    left -= read as u64;
                    wants = each(at, Piece::Bytes(&buffer[..read], begin + length - left))?;
                }
            } else {
                let mut start = Vec::with_capacity(8);
                (&packed)
                    .take(8)
                    .read_to_end(&mut start)
                    .map_err(unreadable)?;
                let method = Method::of(&start);
                let mut failed = None;
                // How far it is, is said by the place in the packed file.
                let mut all = io::Cursor::new(start).chain(&packed);
                let done = unpack(method, &mut all, &mut |bytes| match each(
                    at,
                    Piece::Bytes(bytes, packed.read.get()),
                ) {
                    Ok(true) => Ok(()),
                    Ok(false) => {
                        wants = false;
                        Err(io::ErrorKind::Other.into())
                    }
                    Err(error) => {
                        failed = Some(error);
                        Err(io::ErrorKind::Other.into())
                    }
                });
                if let Some(error) = failed {
                    return Err(error);
                }
                if wants {
                    done.map_err(unreadable)?;
                }
            }
            each(at, Piece::End)?;
        }
        Ok(())
    }

    /// The same where all files are one stream: it is unpacked from its
    /// start to the end of the last wanted one.
    fn walk_stream(
        &self,
        mut source: &File,
        places: &[u32],
        each: &mut dyn FnMut(u32, Piece) -> Result<bool, ExtractError>,
    ) -> Result<(), ExtractError> {
        let unreadable = |error: io::Error| damaged(&error.to_string());
        source
            .seek(SeekFrom::Start(self.data))
            .map_err(unreadable)?;
        let packed = Counted {
            from: RefCell::new(BufReader::new(source.take(self.end - self.data))),
            read: Cell::new(self.data),
        };
        // The list of steps lies in front, behind its length.
        let mut length = Vec::new();
        let mut front: Option<u64> = None;
        let mut seen = 0u64;
        let mut places = places.iter().copied().peekable();
        let mut size = Vec::with_capacity(4);
        let mut left: Option<u64> = None;
        let mut wants = true;
        let mut failed = None;
        let mut shared = &packed;
        let done = unpack(self.method, &mut shared, &mut |mut bytes| {
            let mut step = || -> Result<bool, ExtractError> {
                while !bytes.is_empty() {
                    let Some(front) = front else {
                        let (one, rest) = bytes.split_at(1);
                        length.extend_from_slice(one);
                        (bytes, seen) = (rest, seen + 1);
                        front = number(&length, 0).map(|length| 4 + u64::from(length));
                        continue;
                    };
                    let Some(&at) = places.peek() else {
                        return Ok(false);
                    };
                    let start = front + u64::from(at);
                    if left.is_none() && seen < start {
                        let skip = (start - seen).min(bytes.len() as u64);
                        bytes = &bytes[skip as usize..];
                        seen += skip;
                        continue;
                    }
                    let Some(more) = left else {
                        if seen > start + size.len() as u64 {
                            return Err(damaged("a file inside another"));
                        }
                        size.push(bytes[0]);
                        (bytes, seen) = (&bytes[1..], seen + 1);
                        if let Some(length) = number(&size, 0) {
                            size.clear();
                            wants = each(at, Piece::Begin)?;
                            if length == 0 {
                                each(at, Piece::End)?;
                                places.next();
                            } else {
                                left = Some(length.into());
                            }
                        }
                        continue;
                    };
                    let taken = more.min(bytes.len() as u64);
                    let (one, rest) = bytes.split_at(taken as usize);
                    if wants {
                        wants = each(at, Piece::Bytes(one, packed.read.get()))?;
                    }
                    (bytes, seen) = (rest, seen + taken);
                    left = Some(more - taken).filter(|left| *left > 0);
                    if left.is_none() {
                        each(at, Piece::End)?;
                        places.next();
                    }
                }
                Ok(places.peek().is_some())
            };
            match step() {
                Ok(true) => Ok(()),
                Ok(false) => Err(io::ErrorKind::Other.into()),
                Err(error) => {
                    failed = Some(error);
                    Err(io::ErrorKind::Other.into())
                }
            }
        });
        if let Some(error) = failed {
            return Err(error);
        }
        if places.peek().is_some() {
            done.map_err(unreadable)?;
            return Err(damaged("the files end early"));
        }
        Ok(())
    }
}

/// Unpacks the list of steps, `size` bytes of it, and no more than that. In
/// one stream with the files its length stands in front.
fn first_list(
    method: Method,
    packed: &mut dyn Read,
    solid: bool,
    size: u32,
) -> Result<Vec<u8>, ExtractError> {
    let wanted = size as usize + if solid { 4 } else { 0 };
    let mut list = Vec::new();
    // Broken off on purpose once it is all there.
    let done = unpack(method, packed, &mut |bytes| {
        list.extend_from_slice(&bytes[..bytes.len().min(wanted - list.len())]);
        match list.len() == wanted {
            true => Err(io::ErrorKind::Other.into()),
            false => Ok(()),
        }
    });
    if list.len() != wanted {
        let why = done.err().map(|error| error.to_string());
        return Err(damaged(why.as_deref().unwrap_or("the list ends early")));
    }
    if solid {
        if number(&list, 0) != Some(size) {
            return Err(damaged("a wrong length"));
        }
        list.drain(..4);
    }
    Ok(list)
}

/// What a walk hands on of one file.
enum Piece<'a> {
    Begin,
    /// Some of its bytes, and how far the setup is read.
    Bytes(&'a [u8], u64),
    End,
}

/// Counts what is read, for whoever holds it as well.
struct Counted<R> {
    from: RefCell<R>,
    read: Cell<u64>,
}

impl<R: Read> Read for &Counted<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.from.borrow_mut().read(buffer)?;
        self.read.set(self.read.get() + read as u64);
        Ok(read)
    }
}

struct Writing {
    file: File,
    target: std::path::PathBuf,
    path: String,
    sum: Sha256,
    size: u64,
}

fn write_error(path: &Path) -> impl Fn(io::Error) -> ExtractError + '_ {
    move |source| ExtractError::Write {
        path: path.to_owned(),
        source,
    }
}

impl Writing {
    fn begin(dest: &Path, name: &str) -> Result<Writing, ExtractError> {
        let (relative, path) =
            safe_relative_path(name).map_err(|reason| ExtractError::UnsafePath {
                path: name.to_owned(),
                reason,
            })?;
        let target = dest.join(relative);
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder).map_err(write_error(folder))?;
        }
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|source| match source.kind() {
                io::ErrorKind::AlreadyExists => ExtractError::AlreadyExists {
                    path: target.clone(),
                },
                _ => write_error(&target)(source),
            })?;
        Ok(Writing {
            file,
            target,
            path,
            sum: Sha256::new(),
            size: 0,
        })
    }

    fn add(&mut self, bytes: &[u8]) -> Result<(), ExtractError> {
        let written = self.file.write_all(bytes);
        written.map_err(write_error(&self.target))?;
        self.sum.update(bytes);
        self.size += bytes.len() as u64;
        Ok(())
    }

    fn end(self) -> Result<ExtractedFile, ExtractError> {
        Ok(ExtractedFile {
            path: self.path,
            size: self.size,
            sha256: hex(&self.sum.finalize()),
        })
    }
}

/// The files, from the list of steps, and how much its makers say there is.
fn read(list: &[u8]) -> Option<(Vec<Item>, u64)> {
    // Where each part of the list begins and how much is in it: pages,
    // sections, steps, texts and more.
    let part = |index: usize| {
        let at = number(list, 4 + 8 * index)? as usize;
        Some((at, number(list, 8 + 8 * index)? as usize))
    };
    let (sections, section_count) = part(1)?;
    let (steps, step_count) = part(2)?;
    let (texts, _) = part(3)?;
    let (tables, _) = part(4)?;
    let texts = Texts::new(list.get(texts..tables.max(texts))?);
    if step_count > list.len() / STEP {
        return None;
    }
    // A section says its size behind five other numbers, in kilobytes.
    let section = steps.checked_sub(sections)?.checked_div(section_count)?;
    let announced = (0..section_count)
        .filter_map(|index| number(list, sections + index * section + 20))
        .filter(|size| *size < 64 * 1024 * 1024)
        .map(|size| u64::from(size) * 1024)
        .sum();
    let mut current: Option<String> = Some(String::new());
    let mut places: HashMap<u32, Option<String>> = HashMap::new();
    let mut items: Vec<Item> = Vec::new();
    let mut known: HashMap<String, usize> = HashMap::new();
    for index in 0..step_count {
        let step = steps + index * STEP;
        let value = |at: usize| number(list, step + 4 * at);
        match value(0)? {
            FOLDER if value(2)? != 0 => {
                current = texts.place(value(1)?, &current, &places);
            }
            // `File /r` keeps the folder it began in, in a place of its own.
            ASSIGN if texts.is_place(value(2)?, CURRENT) => {
                places.insert(value(1)?, current.clone());
            }
            FILE => {
                // One whose name is only known when the setup runs is left
                // out as well.
                let named = |part: &Part| matches!(part, Part::Letters(_));
                let parts = texts.parts(value(2)?).unwrap_or_default();
                let place = texts.place(value(2)?, &current, &places);
                let Some(path) = place.filter(|_| parts.iter().any(named)) else {
                    continue;
                };
                let item = Item {
                    path,
                    at: value(3)?,
                };
                // Laid twice, the later one stays.
                match known.get(&item.path.to_lowercase()) {
                    Some(&before) => items[before] = item,
                    None => {
                        known.insert(item.path.to_lowercase(), items.len());
                        items.push(item);
                    }
                }
            }
            _ => {}
        }
    }
    Some((items, announced))
}

/// A part of a text: letters, or something the setup puts in.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Letters(String),
    Variable(u32),
    /// A folder of Windows. `programs`: where programs are installed.
    Windows {
        programs: bool,
    },
    Language,
}

/// How the texts of a setup are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Written {
    /// One byte for a letter, and marks from 252 on.
    Old,
    /// One byte for a letter, and marks up to 4.
    New,
    /// Two bytes for a letter, and marks up to 4.
    Wide,
    /// Two bytes, and marks where Unicode has none: a version by others.
    WideOld,
}

struct Texts<'a> {
    bytes: &'a [u8],
    written: Written,
}

impl<'a> Texts<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        // The first text is empty.
        let wide = bytes.starts_with(&[0, 0]);
        let written = if wide {
            let old = bytes
                .chunks_exact(2)
                .any(|one| (0xe000..=0xe003).contains(&u16::from_le_bytes([one[0], one[1]])));
            let new = bytes
                .chunks_exact(2)
                .any(|one| one[1] == 0 && (1..=4).contains(&one[0]));
            if old && !new {
                Written::WideOld
            } else {
                Written::Wide
            }
        } else if bytes.iter().any(|byte| (1..=4).contains(byte)) {
            Written::New
        } else {
            Written::Old
        };
        Texts { bytes, written }
    }

    /// One text in its parts. `None`: it is outside, or of a language.
    fn parts(&self, at: u32) -> Option<Vec<Part>> {
        let wide = matches!(self.written, Written::Wide | Written::WideOld);
        let at = usize::try_from(i32::try_from(at).ok()?).ok()?;
        let units: Box<dyn Iterator<Item = u16> + 'a> = if wide {
            let bytes = self.bytes.get(at.checked_mul(2)?..)?;
            Box::new(
                bytes
                    .chunks_exact(2)
                    .map(|one| u16::from_le_bytes([one[0], one[1]])),
            )
        } else {
            Box::new(self.bytes.get(at..)?.iter().map(|byte| u16::from(*byte)))
        };
        let mut units = units.take(TEXT).take_while(|unit| *unit != 0);
        let mut parts = Vec::new();
        let mut letters: Vec<u16> = Vec::new();
        let told = |letters: &mut Vec<u16>, parts: &mut Vec<Part>| {
            if !letters.is_empty() {
                let text = if wide {
                    String::from_utf16_lossy(letters)
                } else {
                    // Before Unicode: each byte is a letter of Western Europe.
                    letters
                        .iter()
                        .filter_map(|unit| char::from_u32((*unit).into()))
                        .collect()
                };
                parts.push(Part::Letters(text));
                letters.clear();
            }
        };
        while let Some(unit) = units.next() {
            // 1 language, 2 Windows, 3 variable, 4 the next letter as it is.
            let mark = match (self.written, unit) {
                (Written::Old, 252..=255) => 256 - unit,
                (Written::Old, _) => 0,
                (Written::WideOld, 0xe000..=0xe003) => 0xe004 - unit,
                (Written::WideOld, _) => 0,
                (_, 1..=4) => unit,
                _ => 0,
            };
            if mark == 0 {
                letters.push(unit);
                continue;
            }
            if mark == 4 {
                letters.extend(units.next());
                continue;
            }
            told(&mut letters, &mut parts);
            let one = units.next()?;
            // Two bytes behind the mark, or one letter of two bytes.
            let (low, high) = match wide {
                true => (one & 0xff, one >> 8),
                false => (one, units.next()?),
            };
            parts.push(match mark {
                3 if self.written == Written::WideOld => Part::Variable((one & 0x7fff).into()),
                3 => Part::Variable(u32::from(low & 0x7f) | u32::from(high & 0x7f) << 7),
                2 => Part::Windows {
                    programs: low & 0x80 != 0,
                },
                _ => Part::Language,
            });
        }
        told(&mut letters, &mut parts);
        Some(parts)
    }

    fn is_place(&self, at: u32, variable: u32) -> bool {
        self.parts(at)
            .is_some_and(|parts| parts == [Part::Variable(variable)])
    }

    /// The folder or file a text means, below the one the user chooses.
    /// `None`: somewhere else.
    fn place(
        &self,
        at: u32,
        current: &Option<String>,
        places: &HashMap<u32, Option<String>>,
    ) -> Option<String> {
        let parts = self.parts(at)?;
        let mut rest = parts.as_slice();
        let base = match parts.first() {
            Some(Part::Letters(text)) => {
                let mut start = text.chars();
                let drive = start.next().is_some_and(|c| c.is_ascii_alphabetic())
                    && start.next() == Some(':');
                match drive {
                    true => String::new(),
                    false => current.clone()?,
                }
            }
            Some(part) => {
                rest = &parts[1..];
                match part {
                    // Told above.
                    Part::Letters(_) => return None,
                    Part::Variable(CURRENT) => current.clone()?,
                    Part::Variable(TEMPORARY | PLUGINS) | Part::Language => return None,
                    Part::Windows { programs: false } => return None,
                    Part::Variable(other) => match places.get(other) {
                        Some(place) => place.clone()?,
                        None => String::new(),
                    },
                    Part::Windows { programs: true } => String::new(),
                }
            }
            None => current.clone()?,
        };
        let mut text = String::new();
        for part in rest {
            if let Part::Letters(letters) = part {
                text.push_str(letters);
            }
        }
        let mut names: Vec<&str> = base.split('/').filter(|name| !name.is_empty()).collect();
        for (index, name) in text.split(['\\', '/']).enumerate() {
            match name {
                "" | "." => {}
                // Above the chosen folder there is nothing.
                ".." => {
                    names.pop();
                }
                drive if index == 0 && drive.ends_with(':') => {}
                name => names.push(name),
            }
        }
        let path = names.join("/");
        (path.len() <= TEXT).then_some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn setups() -> Vec<PathBuf> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/setups");
        let mut all: Vec<PathBuf> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        all.sort();
        assert_eq!(all.len(), 14);
        all
    }

    fn open(file: &Path) -> Result<Setup, ExtractError> {
        Setup::open(file, begins(file).expect("a setup"))
    }

    fn unpacked(file: &Path, dest: &Path) -> Result<ExtractReport, ExtractError> {
        let limits = ExtractLimits::default();
        open(file)?.extract(file, dest, &limits, &mut |_| true, &mut |_| true)
    }

    /// The names of the setups in testdata, in the order they are laid.
    fn expected(file: &Path) -> Vec<String> {
        let wide = file.to_string_lossy().contains("unicode");
        let help = if wide {
            "H\u{e9}lp \u{2603} $5"
        } else {
            "Help $5"
        };
        vec![
            "Cool/empty.txt".to_owned(),
            "Cool/readme.txt".to_owned(),
            "Cool/UT2K4Mod.ini".to_owned(),
            "Cool/Maps/DM-Cool.ut2".to_owned(),
            "Cool/System/Cool.int".to_owned(),
            "Cool/System/Cool.u".to_owned(),
            format!("{help}/readme.txt"),
            "System/Beside.int".to_owned(),
        ]
    }

    #[test]
    fn every_kind_of_packing_and_of_text_is_read() {
        let map = [
            &b"\xc1\x83\x2a\x9e\x80\x00\x1d\x00"[..],
            &b"aaaaaaaaab".repeat(3000),
        ]
        .concat();
        let mut sums: Option<Vec<String>> = None;
        for file in setups() {
            let name = file.display().to_string();
            let setup = open(&file).unwrap();
            let mut names: Vec<String> = setup.items.iter().map(|one| one.path.clone()).collect();
            let mut wanted = expected(&file);
            names.sort();
            wanted.sort();
            // The plugin of the setup and what goes to a passing folder
            // are left out.
            assert_eq!(names, wanted, "{name}");
            assert!((36_000..80_000).contains(&setup.announced), "{name}");

            let dir = tempfile::tempdir().unwrap();
            let report = unpacked(&file, dir.path()).unwrap();
            assert_eq!(report.files.len(), 8, "{name}");
            let read = |path: &str| fs::read(dir.path().join(path)).unwrap();
            assert_eq!(read("Cool/readme.txt"), b"Read me\r\n", "{name}");
            assert_eq!(read(&wanted[5]), b"Read me\r\n", "{name}");
            assert_eq!(read("Cool/empty.txt"), b"", "{name}");
            assert!(read("Cool/Maps/DM-Cool.ut2").starts_with(&map), "{name}");
            let text = read("System/Beside.int");
            assert_eq!(text, read("Cool/System/Cool.int"), "{name}");
            assert_eq!(text.len(), 10 + 200 * 22, "{name}");
            assert_eq!(read("Cool/System/Cool.u").len(), 3208, "{name}");
            // However it is packed, the same comes out.
            let mut all: Vec<String> = report.files.iter().map(|one| one.sha256.clone()).collect();
            all.sort();
            assert_eq!(*sums.get_or_insert(all.clone()), all, "{name}");
        }
    }

    #[test]
    fn the_first_bytes_of_a_file_can_be_had_without_the_rest() {
        for file in setups() {
            let limits = ExtractLimits::default();
            let mut peek = |path: &str, _: u64| if path.ends_with(".u") { 4 } else { 0 };
            let listed = open(&file)
                .unwrap()
                .list(&file, &limits, &mut peek, &mut || true)
                .unwrap();
            for one in listed {
                let start: &[u8] = match one.path.ends_with(".u") {
                    true => b"\xc1\x83\x2a\x9e",
                    false => b"",
                };
                assert_eq!(one.start, start, "{} {}", file.display(), one.path);
            }
        }
    }

    #[test]
    fn limits_hold_and_nothing_half_is_left() {
        for file in setups() {
            let setup = open(&file).unwrap();
            let few = ExtractLimits {
                max_entries: 7,
                ..ExtractLimits::default()
            };
            let small = ExtractLimits {
                max_total_bytes: 20_000,
                ..ExtractLimits::default()
            };
            let dir = tempfile::tempdir().unwrap();
            let into = dir.path().join("a");
            let done = setup.extract(&file, &into, &few, &mut |_| true, &mut |_| true);
            assert!(matches!(done, Err(ExtractError::TooManyEntries { .. })));
            let done = setup.extract(&file, &into, &small, &mut |_| true, &mut |_| true);
            assert!(matches!(done, Err(ExtractError::TooLarge { .. })));
            assert!(!into.join("Cool/Maps/DM-Cool.ut2").exists());
            // Stopped by the user.
            let into = dir.path().join("b");
            let done = setup.extract(
                &file,
                &into,
                &ExtractLimits::default(),
                &mut |_| true,
                &mut |_| false,
            );
            assert!(done.is_err());
        }
    }

    #[test]
    fn broken_setups_are_refused_and_never_crash() {
        let dir = tempfile::tempdir().unwrap();
        for file in setups() {
            let whole = fs::read(&file).unwrap();
            let broken = dir.path().join("broken.exe");
            // A download that ended early.
            for length in (0..whole.len()).step_by(whole.len() / 23) {
                fs::write(&broken, &whole[..length]).unwrap();
                if let Some(at) = begins(&broken) {
                    assert!(Setup::open(&broken, at).is_err(), "{length}");
                }
            }
            // One byte is wrong: it may be refused or come out wrong, but
            // it stays in its folder.
            for round in 0..60 {
                let mut wrong = whole.clone();
                let place = 512 + 28 + (round * 7919) % (whole.len() - 540);
                wrong[place] ^= 1 << (round % 8);
                fs::write(&broken, &wrong).unwrap();
                let into = dir.path().join("into");
                let limits = ExtractLimits {
                    max_total_bytes: 1024 * 1024,
                    max_entries: 100,
                };
                if let Ok(setup) = open(&broken) {
                    let _ = setup.extract(&broken, &into, &limits, &mut |_| true, &mut |_| true);
                }
                let _ = fs::remove_dir_all(&into);
                assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
            }
        }
    }

    /// The texts of a setup, one behind the other, and where each begins.
    fn texts(all: &[&[u8]]) -> (Vec<u8>, Vec<u32>) {
        let mut bytes = vec![0];
        let mut places = Vec::new();
        for one in all {
            places.push(bytes.len() as u32);
            bytes.extend_from_slice(one);
            bytes.push(0);
        }
        (bytes, places)
    }

    #[test]
    fn the_places_of_the_older_versions_are_understood() {
        // As versions 2.x write them: 253 and two bytes for a variable.
        let (bytes, at) = texts(&[
            b"\xfd\x95\x80\\Maps",
            b"\xfd\x9d\x80\\deathball\\System",
            b"\xfd\x99\x80\\x.u",
            b"\xfd\x95\x80\\..\\..\\..\\System",
            b"C:\\UT2003\\Maps",
            b"Mus\xefc",
            b"\xfe\x26\x26\\UT",
            b"\xfe\xa6\x26\\UT",
            b"\xfe\x24\x24\\System",
            b"a\xfc\xfdb",
        ]);
        let texts = Texts::new(&bytes);
        assert_eq!(texts.written, Written::Old);
        let mut places = HashMap::new();
        places.insert(29, Some("Mod".to_owned()));
        let current = Some("Here".to_owned());
        let place = |index: usize| texts.place(at[index], &current, &places);
        assert_eq!(place(0).unwrap(), "Maps");
        assert_eq!(place(1).unwrap(), "Mod/deathball/System");
        assert_eq!(place(2), None);
        assert_eq!(place(3).unwrap(), "System");
        assert_eq!(place(4).unwrap(), "UT2003/Maps");
        assert_eq!(place(5).unwrap(), "Here/Mus\u{ef}c");
        assert_eq!(place(6), None);
        assert_eq!(place(7).unwrap(), "UT");
        assert_eq!(place(8), None);
        assert_eq!(place(9).unwrap(), "Here/a\u{fd}b");
        assert_eq!(texts.place(u32::MAX, &current, &places), None);
        assert_eq!(texts.place(1 << 30, &current, &places), None);
    }

    #[test]
    fn the_places_of_the_wide_version_by_others_are_understood() {
        let units: Vec<u16> = [
            &[0u16][..],
            &[0xe001, 21 | 0x8000],
            &"\\Maps\0".encode_utf16().collect::<Vec<_>>(),
        ]
        .concat();
        let bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        let texts = Texts::new(&bytes);
        assert_eq!(texts.written, Written::WideOld);
        assert_eq!(texts.place(1, &None, &HashMap::new()).unwrap(), "Maps");
    }

    /// With a setup of one's own, which is only read:
    /// `DECK16_SETUP=... DECK16_INTO=... cargo test -- --ignored`.
    #[test]
    #[ignore = "needs a setup"]
    fn a_whole_setup_is_unpacked() {
        let file = PathBuf::from(std::env::var_os("DECK16_SETUP").unwrap());
        let into = PathBuf::from(std::env::var_os("DECK16_INTO").unwrap());
        let begun = std::time::Instant::now();
        let setup = open(&file).unwrap();
        println!("{:?} read, announced {}", begun.elapsed(), setup.announced);
        let report = unpacked(&file, &into).unwrap();
        println!(
            "{:?}, {} files, {} bytes",
            begun.elapsed(),
            report.files.len(),
            report.total_bytes()
        );
    }
}
