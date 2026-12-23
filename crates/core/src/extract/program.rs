// SPDX-License-Identifier: GPL-3.0-only

//! Programs for Windows that carry files, read like archives.
//!
//! Mods were often given out as a program that unpacks itself. Such a file
//! is only ever read here, never started. What can be read: archives of the
//! ZIP, 7z, RAR and CAB kind behind or inside a program, and setups made
//! with NSIS. Of the others Deck16 can at least say what they are.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::archive::{extract_within, list_within, Kind};
use super::nsis;
use super::{ExtractError, ExtractLimits, ExtractReport, Listed};

/// The program in front of an archive is smaller than this. The largest
/// seen, of the Titan Pack for Unreal Tournament 3, has 182,784 bytes.
const FRONT: u64 = 16 * 1024 * 1024;
/// How far from its end a ZIP says that it is one: a comment, and what a
/// signature takes behind it.
const BACK: u64 = 256 * 1024;

/// How a program carries its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Carried {
    /// An archive that begins at this place.
    Archive(Kind, u64),
    Nsis(u64),
}

/// What made a setup that Deck16 cannot read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Maker {
    #[serde(rename = "Inno Setup")]
    Inno,
    #[serde(rename = "InstallShield")]
    InstallShield,
    #[serde(rename = "NSIS")]
    Nsis,
    #[serde(rename = "Setup Factory")]
    SetupFactory,
    #[serde(rename = "Wise")]
    Wise,
}

/// What a program for Windows is, as far as its files go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kinds {
    /// Its files can be listed and unpacked.
    Readable,
    /// It carries files, but not all of it is there.
    Broken,
    /// A setup of a kind that is not read.
    Setup(Maker),
    /// None of the setups that are known, or no setup at all.
    Program,
}

/// Whether a file is a program for Windows, by its first bytes.
fn is_program(file: &mut File) -> bool {
    let mut start = [0; 2];
    file.read_exact(&mut start).is_ok() && start == *b"MZ"
}

/// How a program carries files, if it does. `None` for anything else.
pub(super) fn carried(path: &Path) -> Option<Carried> {
    let mut file = File::open(path).ok()?;
    if !is_program(&mut file) {
        return None;
    }
    if let Some(at) = nsis::begins(path) {
        return Some(Carried::Nsis(at));
    }
    if is_zip(&mut file).unwrap_or(false) {
        // The places in it count from the start of the archive or of the
        // whole file; the library finds out which.
        return Some(Carried::Archive(Kind::Zip, 0));
    }
    let length = file.metadata().ok()?.len();
    let mut front = Vec::new();
    file.seek(SeekFrom::Start(0)).ok()?;
    file.take(FRONT).read_to_end(&mut front).ok()?;
    (0..front.len()).find_map(|at| {
        let kind = begins(&front[at..], length - at as u64)?;
        Some(Carried::Archive(kind, at as u64))
    })
}

/// Whether the end of a file says that it is a ZIP with files in it.
fn is_zip(file: &mut File) -> std::io::Result<bool> {
    let length = file.metadata()?.len();
    let from = length.saturating_sub(BACK);
    file.seek(SeekFrom::Start(from))?;
    let mut back = Vec::new();
    file.take(BACK).read_to_end(&mut back)?;
    Ok(back.windows(22).enumerate().any(|(at, end)| {
        let number =
            |at: usize| u32::from_le_bytes([end[at], end[at + 1], end[at + 2], end[at + 3]]);
        let files = u16::from_le_bytes([end[10], end[11]]);
        let (list, start) = (u64::from(number(12)), u64::from(number(16)));
        end.starts_with(b"PK\x05\x06")
            && number(4) == 0
            && files > 0
            && list > 0
            && list + start <= from + at as u64
    }))
}

/// The archive that begins with these bytes. The marks alone stand in the
/// programs too, so what comes behind them has to be right as well. `left`
/// is how much of the file there is from here on.
fn begins(bytes: &[u8], left: u64) -> Option<Kind> {
    let number = |at: usize| {
        let bytes = bytes.get(at..at + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    match bytes.first()? {
        b'7' if bytes.starts_with(b"7z\xbc\xaf\x27\x1c\x00") => {
            (number(8)? == sum(bytes.get(12..32)?)).then_some(Kind::SevenZip)
        }
        b'R' if bytes.starts_with(b"Rar!\x1a\x07\x00") => {
            // The first block is about the archive, with a sum in front.
            let block = bytes.get(9..20)?;
            let right = u16::from_le_bytes([bytes[7], bytes[8]]) == sum(block) as u16;
            (right && block[0] == 0x73).then_some(Kind::Rar)
        }
        b'R' if bytes.starts_with(b"Rar!\x1a\x07\x01\x00") => {
            let size = usize::from(*bytes.get(12)?);
            let right = number(8)? == sum(bytes.get(12..13 + size)?);
            (right && size > 0).then_some(Kind::Rar)
        }
        b'M' if bytes.starts_with(b"MSCF\0\0\0\0") => {
            let size = u64::from(number(8)?);
            let list = u64::from(number(16)?);
            let version = bytes.get(24..26)?;
            let right = version == [3, 1] && number(12)? == 0 && (36..size).contains(&list);
            (right && size <= left).then_some(Kind::Cab)
        }
        _ => None,
    }
}

/// CRC-32, as all of these use it.
fn sum(bytes: &[u8]) -> u32 {
    let mut sum = flate2::Crc::new();
    sum.update(bytes);
    sum.sum()
}

impl Carried {
    pub fn list(
        self,
        file: &Path,
        limits: &ExtractLimits,
        peek: &mut dyn FnMut(&str, u64) -> usize,
        go_on: &mut dyn FnMut() -> bool,
    ) -> Result<Vec<Listed>, ExtractError> {
        match self {
            Carried::Archive(kind, at) => list_within((file, kind, at), limits, peek, go_on),
            Carried::Nsis(at) => nsis::Setup::open(file, at)?.list(file, limits, peek, go_on),
        }
    }

    pub fn extract(
        self,
        file: &Path,
        dest: &Path,
        limits: &ExtractLimits,
        wanted: &mut dyn FnMut(&str) -> bool,
        watch: &mut dyn FnMut(u64) -> bool,
    ) -> Result<ExtractReport, ExtractError> {
        match self {
            Carried::Archive(kind, at) => {
                extract_within((file, kind, at), dest, limits, wanted, watch)
            }
            Carried::Nsis(at) => {
                nsis::Setup::open(file, at)?.extract(file, dest, limits, wanted, watch)
            }
        }
    }
}

/// What kind of program a file is. `None` if it is none.
pub fn kind(path: &Path) -> Option<Kinds> {
    let mut file = File::open(path).ok()?;
    if !is_program(&mut file) {
        return None;
    }
    let maker = || {
        let mut front = Vec::new();
        file.seek(SeekFrom::Start(0)).ok()?;
        file.take(FRONT).read_to_end(&mut front).ok()?;
        maker(&front)
    };
    Some(match carried(path) {
        Some(Carried::Nsis(at)) => match nsis::Setup::open(path, at) {
            Ok(_) => Kinds::Readable,
            Err(_) => match nsis::is_whole(path, at) {
                true => Kinds::Setup(Maker::Nsis),
                false => Kinds::Broken,
            },
        },
        Some(Carried::Archive(kind, at)) => {
            let limits = ExtractLimits::default();
            match list_within((path, kind, at), &limits, &mut |_, _| 0, &mut || true) {
                Ok(_) => Kinds::Readable,
                Err(_) => Kinds::Broken,
            }
        }
        None => maker().map_or(Kinds::Program, Kinds::Setup),
    })
}

/// How much there is in a program unpacked, where it says so without its
/// files saying it.
pub fn announced(path: &Path) -> Option<u64> {
    match carried(path)? {
        Carried::Nsis(at) => Some(nsis::Setup::open(path, at).ok()?.announced),
        Carried::Archive(..) => None,
    }
}

/// What made a setup, by the names its makers left in it.
fn maker(front: &[u8]) -> Option<Maker> {
    const NAMES: [(&str, Maker); 7] = [
        ("Inno Setup", Maker::Inno),
        ("InstallShield", Maker::InstallShield),
        ("Setup Factory", Maker::SetupFactory),
        ("WiseMain", Maker::Wise),
        ("Wise Installation", Maker::Wise),
        ("Nullsoft Install", Maker::Nsis),
        ("NullsoftInst", Maker::Nsis),
    ];
    let has = |name: &[u8]| {
        let first = name[0];
        front
            .iter()
            .enumerate()
            .any(|(at, byte)| *byte == first && front[at..].starts_with(name))
    };
    NAMES.into_iter().find_map(|(name, maker)| {
        let wide: Vec<u8> = name.bytes().flat_map(|byte| [byte, 0]).collect();
        (has(name.as_bytes()) || has(&wide)).then_some(maker)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::extract::archive::tests::stored_rar;
    use crate::extract::{extract_archive, list_archive};
    use std::fs;
    use std::path::PathBuf;

    /// Not a program, but it begins like one, and like the programs in
    /// front of archives it holds the marks it looks for.
    pub(crate) fn front() -> Vec<u8> {
        let mut front = b"MZ".to_vec();
        front.resize(700, 0);
        front.extend_from_slice(b"Rar!\x1a\x07\x00 7z\xbc\xaf\x27\x1c\x00 MSCF PK\x03\x04");
        front.resize(3001, 7);
        front
    }

    fn testdata(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata")
            .join(name)
    }

    /// A cabinet with one file that is not made smaller.
    fn cabinet(name: &str, bytes: &[u8]) -> Vec<u8> {
        let folder = 36 + 8;
        let data = folder + 16 + name.len() + 1;
        let whole = data + 8 + bytes.len();
        let mut out = b"MSCF\0\0\0\0".to_vec();
        out.extend((whole as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend((folder as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend([3, 1, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        // The one folder: where its data is, one piece, stored.
        out.extend((data as u32).to_le_bytes());
        out.extend([1, 0, 0, 0]);
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend([0, 0, 0x21, 0x5a, 0, 0, 0x20, 0]);
        out.extend(name.as_bytes());
        out.push(0);
        out.extend([0; 4]);
        out.extend((bytes.len() as u16).to_le_bytes());
        out.extend((bytes.len() as u16).to_le_bytes());
        out.extend(bytes);
        out
    }

    #[test]
    fn archives_behind_a_program_are_unpacked() {
        let dir = tempfile::tempdir().unwrap();
        let rar = stored_rar(&[("Maps/DM-One.ut2", b"a map")]);
        let archives: [(&str, Vec<u8>, Kind); 4] = [
            (
                "zip",
                fs::read(testdata("archives/deck16-test.zip")).unwrap(),
                Kind::Zip,
            ),
            (
                "7z",
                fs::read(testdata("archives/deck16-test.7z")).unwrap(),
                Kind::SevenZip,
            ),
            ("rar", rar, Kind::Rar),
            ("cab", cabinet("DM-One.ut2", b"a map"), Kind::Cab),
        ];
        for (name, archive, kind) in archives {
            let plain = dir.path().join(format!("plain.{name}"));
            fs::write(&plain, &archive).unwrap();
            let file = dir.path().join(format!("{name}.exe"));
            fs::write(&file, [front(), archive].concat()).unwrap();
            let at = if kind == Kind::Zip { 0 } else { 3001 };
            assert_eq!(carried(&file), Some(Carried::Archive(kind, at)), "{name}");
            assert_eq!(carried(&plain), None, "{name}");
            assert_eq!(super::kind(&file), Some(Kinds::Readable), "{name}");
            let limits = ExtractLimits::default();
            let into = |what: &str| dir.path().join(format!("{name}-{what}"));
            let same = extract_archive(&plain, &into("plain"), &limits).unwrap();
            let report = extract_archive(&file, &into("exe"), &limits).unwrap();
            assert!(!report.files.is_empty(), "{name}");
            assert_eq!(report.files, same.files, "{name}");
            let listed = list_archive(&file, &limits, &mut |_, _| 3, &mut || true).unwrap();
            assert_eq!(listed.len(), report.files.len(), "{name}");
            let first = fs::read(into("exe").join(&listed[0].path)).unwrap();
            assert_eq!(listed[0].start, first[..first.len().min(3)], "{name}");
        }
    }

    #[test]
    fn an_archive_behind_a_program_cannot_leave_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let hostile = fs::read(testdata("archives/hostile-parent-dir.zip")).unwrap();
        let file = dir.path().join("hostile.exe");
        fs::write(&file, [front(), hostile].concat()).unwrap();
        let into = dir.path().join("deep/into");
        let done = extract_archive(&file, &into, &ExtractLimits::default());
        assert!(matches!(done, Err(ExtractError::UnsafePath { .. })));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn what_cannot_be_read_is_at_least_named() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.exe");
        let told = |bytes: Vec<u8>| {
            fs::write(&file, bytes).unwrap();
            kind(&file)
        };
        assert_eq!(told(front()), Some(Kinds::Program));
        assert_eq!(told(b"no program".to_vec()), None);
        assert_eq!(told(Vec::new()), None);
        let with = |text: &[u8]| told([&front(), text].concat());
        let setup = |maker| Some(Kinds::Setup(maker));
        assert_eq!(with(b"Inno Setup Setup Data (5.1.5)"), setup(Maker::Inno));
        assert_eq!(with(b"WiseMain"), setup(Maker::Wise));
        assert_eq!(with(b"Nullsoft Install System v1.98"), setup(Maker::Nsis));
        let wide: Vec<u8> = "InstallShield".bytes().flat_map(|byte| [byte, 0]).collect();
        assert_eq!(with(&wide), setup(Maker::InstallShield));
        // A setup that is there in part.
        let whole = fs::read(testdata("setups/lzma-solid-ansi.exe")).unwrap();
        assert_eq!(told(whole[..3000].to_vec()), Some(Kinds::Broken));
        assert_eq!(told(whole), Some(Kinds::Readable));
    }
}
