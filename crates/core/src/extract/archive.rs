// SPDX-License-Identifier: GPL-3.0-only

//! Unpacking with libarchive (ISO, zip, 7z, rar, tar, cab), also where an
//! archive comes in several parts.

use deck16_archive_sys as sys;
use sha2::{Digest, Sha256};
use std::ffi::CStr;
use std::fs;
use std::io::{self, Write};
use std::os::raw::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::ptr;

use super::iso;
use super::program;
use super::safe_path::{safe_relative_path, UnsafePath};
use super::{
    hex, prepare_destination, ExtractError, ExtractLimits, ExtractReport, ExtractedFile,
    SkipReason, SkippedEntry,
};

/// Block size libarchive reads the archive file with.
const READ_BLOCK: usize = 64 * 1024;

/// Version of the linked libarchive, for example `libarchive 3.8.11`.
pub fn libarchive_version() -> String {
    // SAFETY: returns a pointer to a static NUL-terminated string.
    unsafe { CStr::from_ptr(sys::archive_version_string()) }
        .to_string_lossy()
        .into_owned()
}

/// An open libarchive reader, closed when dropped.
struct Reader(*mut sys::archive, Option<ptr::NonNull<Within>>);

/// An archive that lies inside another file, behind a program for example:
/// for the library it is a file of its own.
struct Within {
    file: fs::File,
    start: u64,
    length: u64,
    at: u64,
    buffer: Vec<u8>,
}

/// Hands the library the next bytes. An error counts as the end of the
/// file, and the library then says that the archive is broken off.
unsafe extern "C" fn read_within(
    _: *mut sys::archive,
    data: *mut c_void,
    out: *mut *const c_void,
) -> isize {
    // SAFETY: `data` is the `Within` that the reader keeps as long as it is
    // open, and the library calls this from no other thread.
    let within = unsafe { &mut *data.cast::<Within>() };
    let left = within.length.saturating_sub(within.at);
    let most = left.min(within.buffer.len() as u64) as usize;
    let place = io::SeekFrom::Start(within.start + within.at);
    let read = io::Seek::seek(&mut within.file, place)
        .and_then(|_| io::Read::read(&mut within.file, &mut within.buffer[..most]))
        .unwrap_or(0);
    within.at += read as u64;
    // SAFETY: the library gives a place to write the address of the bytes
    // to, and reads them before it asks for the next.
    unsafe { *out = within.buffer.as_ptr().cast() };
    read as isize
}

unsafe extern "C" fn seek_within(
    _: *mut sys::archive,
    data: *mut c_void,
    offset: i64,
    from: c_int,
) -> i64 {
    // SAFETY: as in `read_within`.
    let within = unsafe { &mut *data.cast::<Within>() };
    let base = match from {
        0 => 0,
        1 => within.at,
        _ => within.length,
    };
    within.at = base.saturating_add_signed(offset).min(within.length);
    within.at as i64
}

/// Archives that programs for Windows carry behind them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Zip,
    SevenZip,
    Rar,
    Cab,
}

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: the pointer came from archive_read_new and is freed exactly once.
        unsafe {
            sys::archive_read_free(self.0);
        }
        if let Some(within) = self.1.take() {
            // SAFETY: it came from a box, and the only other one who knew
            // it was the library, which is done with it.
            drop(unsafe { Box::from_raw(within.as_ptr()) });
        }
    }
}

impl Reader {
    fn open(path: &Path) -> Result<Reader, ExtractError> {
        // SAFETY: archive_read_new has no preconditions.
        let raw = unsafe { sys::archive_read_new() };
        if raw.is_null() {
            return Err(ExtractError::Read("out of memory".to_owned()));
        }
        let reader = Reader(raw, None);

        // Each call must return ARCHIVE_OK. ARCHIVE_WARN would mean the filter
        // is not compiled in and libarchive would run an external program.
        type Enable = unsafe extern "C" fn(*mut sys::archive) -> c_int;
        let enable: [(&str, Enable); 11] = [
            ("gzip", sys::archive_read_support_filter_gzip),
            ("bzip2", sys::archive_read_support_filter_bzip2),
            ("xz", sys::archive_read_support_filter_xz),
            ("lzma", sys::archive_read_support_filter_lzma),
            ("cab", sys::archive_read_support_format_cab),
            ("iso9660", sys::archive_read_support_format_iso9660),
            ("zip", sys::archive_read_support_format_zip),
            ("7zip", sys::archive_read_support_format_7zip),
            ("rar", sys::archive_read_support_format_rar),
            ("rar5", sys::archive_read_support_format_rar5),
            ("tar", sys::archive_read_support_format_tar),
        ];
        // An archive of the RAR kind that holds a ZIP as it is ends like
        // that ZIP, and the library would take it for the ZIP: what else is
        // in it would be gone. How a file begins says more than how it ends.
        let rar = is_rar(path);
        for (name, function) in enable {
            if rar && name == "zip" {
                continue;
            }
            // SAFETY: `raw` is a valid reader that has not been opened yet.
            if unsafe { function(raw) } != sys::ARCHIVE_OK {
                return Err(ExtractError::Read(format!(
                    "{name} support is not built into libarchive"
                )));
            }
        }

        let formats: &[&CStr] = if rar { &[c"rar"] } else { &[c"zip", c"rar"] };
        names_of_dos(raw, formats)?;
        let result = open_files(raw, &volumes(path))?;
        if result != sys::ARCHIVE_OK {
            return Err(ExtractError::Open {
                path: path.to_owned(),
                message: reader.error(),
            });
        }
        Ok(reader)
    }

    /// Opens the archive of this kind that begins at `start` in a file.
    fn within(path: &Path, kind: Kind, start: u64) -> Result<Reader, ExtractError> {
        let unreadable = |error: io::Error| ExtractError::Open {
            path: path.to_owned(),
            message: error.to_string(),
        };
        let file = fs::File::open(path).map_err(unreadable)?;
        let length = file.metadata().map_err(unreadable)?.len();
        let within = Box::new(Within {
            file,
            start,
            length: length.saturating_sub(start),
            at: 0,
            buffer: vec![0; READ_BLOCK],
        });
        // SAFETY: archive_read_new has no preconditions.
        let raw = unsafe { sys::archive_read_new() };
        if raw.is_null() {
            return Err(ExtractError::Read("out of memory".to_owned()));
        }
        // From here on it belongs to the reader, which frees it.
        let data = ptr::NonNull::from(Box::leak(within));
        let reader = Reader(raw, Some(data));
        // SAFETY: `raw` is a valid reader that is not open yet. `data` is
        // freed after it.
        let states = unsafe {
            let formats = match kind {
                Kind::Zip => sys::archive_read_support_format_zip(raw),
                Kind::SevenZip => sys::archive_read_support_format_7zip(raw),
                Kind::Cab => sys::archive_read_support_format_cab(raw),
                Kind::Rar => sys::archive_read_support_format_rar(raw)
                    .min(sys::archive_read_support_format_rar5(raw)),
            };
            [
                formats,
                sys::archive_read_set_read_callback(raw, read_within),
                sys::archive_read_set_seek_callback(raw, seek_within),
                sys::archive_read_set_callback_data(raw, data.as_ptr().cast()),
            ]
        };
        match kind {
            Kind::Zip => names_of_dos(raw, &[c"zip"])?,
            Kind::Rar => names_of_dos(raw, &[c"rar"])?,
            Kind::SevenZip | Kind::Cab => {}
        }
        // SAFETY: as above, and now it is opened.
        let opened = unsafe { sys::archive_read_open1(raw) };
        if opened != sys::ARCHIVE_OK || states.iter().any(|state| *state != sys::ARCHIVE_OK) {
            return Err(ExtractError::Open {
                path: path.to_owned(),
                message: reader.error(),
            });
        }
        Ok(reader)
    }

    fn error(&self) -> String {
        // SAFETY: the reader is valid; the string belongs to it and is copied here.
        let message = unsafe { sys::archive_error_string(self.0) };
        cstr_lossy(message).unwrap_or_else(|| "unknown error".to_owned())
    }

    fn format_name(&self) -> String {
        // SAFETY: as above.
        let name = unsafe { sys::archive_format_name(self.0) };
        cstr_lossy(name).unwrap_or_else(|| "unknown".to_owned())
    }
}

#[cfg(unix)]
fn open_files(raw: *mut sys::archive, paths: &[PathBuf]) -> Result<c_int, ExtractError> {
    use std::os::unix::ffi::OsStrExt;
    let names = paths
        .iter()
        .map(|path| {
            std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| {
                ExtractError::UnsupportedPath {
                    path: path.to_owned(),
                    reason: "it contains a NUL byte",
                }
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut pointers: Vec<*const c_char> = names.iter().map(|name| name.as_ptr()).collect();
    pointers.push(ptr::null());
    // SAFETY: `raw` is valid; the names and the list of them, which ends with
    // a null pointer, outlive the call, and libarchive copies them.
    Ok(unsafe {
        match names.as_slice() {
            [one] => sys::archive_read_open_filename(raw, one.as_ptr(), READ_BLOCK),
            _ => sys::archive_read_open_filenames(raw, pointers.as_ptr(), READ_BLOCK),
        }
    })
}

#[cfg(windows)]
fn open_files(raw: *mut sys::archive, paths: &[PathBuf]) -> Result<c_int, ExtractError> {
    use std::os::windows::ffi::OsStrExt;
    let names = paths
        .iter()
        .map(|path| {
            let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
            if wide.contains(&0) {
                return Err(ExtractError::UnsupportedPath {
                    path: path.to_owned(),
                    reason: "it contains a NUL character",
                });
            }
            wide.push(0);
            Ok(wide)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut pointers: Vec<*const u16> = names.iter().map(|name| name.as_ptr()).collect();
    pointers.push(ptr::null());
    // SAFETY: as above, with NUL-terminated wide names.
    Ok(unsafe {
        match names.as_slice() {
            [one] => sys::archive_read_open_filename_w(raw, one.as_ptr(), READ_BLOCK),
            _ => sys::archive_read_open_filenames_w(raw, pointers.as_ptr(), READ_BLOCK),
        }
    })
}

/// The number at the end of the name of one part of an archive, and the name
/// without it: "game.part02.rar", "game.r01", "game.7z.003".
fn part_of(path: &Path) -> Option<(String, u32)> {
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    let (stem, ending) = name.rsplit_once('.')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if ending == "rar" {
        let (stem, part) = stem.rsplit_once(".part")?;
        return digits(part).then(|| Some((format!("{stem}.part*.rar"), part.parse().ok()?)))?;
    }
    if ending.len() == 3 && digits(ending) {
        return Some((format!("{stem}.*"), ending.parse().ok()?));
    }
    // The old way of RAR: ".rar" comes first, then ".r00", ".r01", ".s00".
    let (letter, number) = ending.split_at_checked(1)?;
    (ending.len() == 3 && matches!(letter, "r" | "s" | "t") && digits(number)).then(|| {
        let after = u32::from(letter.as_bytes()[0] - b'r') * 100;
        Some((
            format!("{stem}.r*"),
            after + number.parse::<u32>().ok()? + 1,
        ))
    })?
}

/// All files an archive is made of, beginning with `first`. One file for an
/// archive in one piece.
pub fn volumes(first: &Path) -> Vec<PathBuf> {
    let alone = || vec![first.to_owned()];
    let old_rar = first
        .extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case("rar"))
        && part_of(first).is_none();
    let family = match part_of(first) {
        Some((family, _)) => family,
        None if old_rar => {
            let name = first.file_stem().unwrap_or_default().to_string_lossy();
            format!("{}.r*", name.to_ascii_lowercase())
        }
        None => return alone(),
    };
    let Some(Ok(beside)) = first.parent().map(|folder| folder.read_dir()) else {
        return alone();
    };
    let mut parts: Vec<(u32, PathBuf)> = beside
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path != first && path.is_file())
        .filter_map(|path| {
            let (theirs, number) = part_of(&path)?;
            (theirs == family).then_some((number, path))
        })
        .collect();
    parts.push((
        part_of(first).map_or(0, |(_, number)| number),
        first.to_owned(),
    ));
    parts.sort();
    // Only from the asked one on, and only as far as they follow each other.
    let from = parts
        .iter()
        .position(|(_, path)| path == first)
        .unwrap_or(0);
    let mut together: Vec<(u32, PathBuf)> = Vec::new();
    for part in parts.split_off(from) {
        if together.last().is_none_or(|last| part.0 == last.0 + 1) {
            together.push(part);
        }
    }
    together.into_iter().map(|(_, path)| path).collect()
}

/// A part of an archive that is not its first one. Those are read together
/// with the first and mean nothing alone.
pub fn is_later_volume(path: &Path) -> bool {
    let Some((family, number)) = part_of(path) else {
        return false;
    };
    let first = if family.ends_with(".r*") { 0 } else { 1 };
    number > first
}

/// One file in an archive, as far as it was looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub path: String,
    /// Zero where the archive does not say it in front of the file.
    pub size: u64,
    /// As many of its first bytes as were asked for.
    pub start: Vec<u8>,
}

/// What is in an archive, without writing anything. `peek` says how many of
/// the first bytes of a file are wanted, by its name and size; `go_on` is
/// asked before every file and ends the work with false.
pub fn list_archive(
    archive: &Path,
    limits: &ExtractLimits,
    peek: &mut dyn FnMut(&str, u64) -> usize,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Vec<Listed>, ExtractError> {
    if let Some(carried) = program::carried(archive) {
        return carried.list(archive, limits, peek, go_on);
    }
    let listed = list_with_library(archive, limits, peek, go_on);
    if found_nothing(&listed, |files| files.is_empty()) && iso::is_image(archive) {
        return iso::list(archive, limits, peek, go_on);
    }
    listed
}

/// Whether the library found nothing to read in a file: it did not know
/// what the file is, or took it for something empty. An image of a disc may
/// then still be one we can read ourselves, see [`iso`].
fn found_nothing<T>(result: &Result<T, ExtractError>, is_empty: impl Fn(&T) -> bool) -> bool {
    match result {
        Ok(found) => is_empty(found),
        Err(ExtractError::Read(_) | ExtractError::Open { .. }) => true,
        Err(_) => false,
    }
}

/// The same for an archive inside another file.
pub(super) fn list_within(
    (archive, kind, start): (&Path, Kind, u64),
    limits: &ExtractLimits,
    peek: &mut dyn FnMut(&str, u64) -> usize,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Vec<Listed>, ExtractError> {
    let reader = || Reader::within(archive, kind, start);
    list_opened(&reader, kind == Kind::SevenZip, limits, peek, go_on)
}

fn list_with_library(
    archive: &Path,
    limits: &ExtractLimits,
    peek: &mut dyn FnMut(&str, u64) -> usize,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Vec<Listed>, ExtractError> {
    let reader = || Reader::open(archive);
    let together = packs_files_together(archive);
    list_opened(&reader, together, limits, peek, go_on)
}

fn list_opened(
    open: &dyn Fn() -> Result<Reader, ExtractError>,
    together: bool,
    limits: &ExtractLimits,
    peek: &mut dyn FnMut(&str, u64) -> usize,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Vec<Listed>, ExtractError> {
    if !together {
        return walk(
            open,
            limits,
            &mut |_, path, size| peek(path, size),
            go_on,
            None,
        );
    }
    // Such an archive has its list of files in one place, and reading it
    // costs nothing. But its files are packed as one stream: once a file
    // was read, every one after it has to be unpacked to get past it, which
    // takes minutes for a few gigabytes. So the names come first, and then
    // the stream is read only as far as the last file that is wanted.
    let mut listed = walk(open, limits, &mut |_, _, _| 0, go_on, None)?;
    let wanted: Vec<usize> = listed
        .iter()
        .map(|file| peek(&file.path, file.size))
        .collect();
    let Some(last) = wanted.iter().rposition(|&bytes| bytes > 0) else {
        return Ok(listed);
    };
    let mut want = |index: usize, _: &str, _: u64| wanted.get(index).copied().unwrap_or(0);
    let read = walk(open, limits, &mut want, go_on, Some(last + 1))?;
    for (file, read) in listed.iter_mut().zip(read) {
        // The same file both times, or the archive changed meanwhile.
        if file.path == read.path {
            file.start = read.start;
        }
    }
    Ok(listed)
}

/// Whether a file is an archive of the RAR kind, by its first bytes.
fn is_rar(archive: &Path) -> bool {
    let mut start = [0u8; 6];
    fs::File::open(archive)
        .and_then(|mut file| io::Read::read_exact(&mut file, &mut start))
        .is_ok_and(|()| start == *b"Rar!\x1a\x07")
}

/// Whether a file is an archive of RAR up to its fourth version whose files
/// were packed in one go ("solid"). The library reads those of the fifth
/// version, and of these at most the first file.
pub fn is_solid_rar(archive: &Path) -> bool {
    let mut start = [0u8; 12];
    fs::File::open(archive)
        .and_then(|mut file| io::Read::read_exact(&mut file, &mut start))
        .is_ok_and(|()| {
            start.starts_with(b"Rar!\x1a\x07\x00") && start[9] == 0x73 && start[10] & 0x08 != 0
        })
}

/// Whether a file is a 7z archive, by its first bytes.
fn packs_files_together(archive: &Path) -> bool {
    let mut start = [0u8; 6];
    fs::File::open(archive)
        .and_then(|mut file| io::Read::read_exact(&mut file, &mut start))
        .is_ok_and(|()| start == [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C])
}

/// Goes through the files of an archive, at most `until` of them. `peek`
/// is asked for each, with its place in the list.
fn walk(
    open: &dyn Fn() -> Result<Reader, ExtractError>,
    limits: &ExtractLimits,
    peek: &mut dyn FnMut(usize, &str, u64) -> usize,
    go_on: &mut dyn FnMut() -> bool,
    until: Option<usize>,
) -> Result<Vec<Listed>, ExtractError> {
    #[cfg(unix)]
    let _names = sys::Utf8Names::begin();
    let reader = open()?;
    let mut listed = Vec::new();
    while until.is_none_or(|until| listed.len() < until) {
        let mut entry: *mut sys::archive_entry = ptr::null_mut();
        // SAFETY: the reader is open; `entry` receives a pointer owned by the reader.
        match unsafe { sys::archive_read_next_header(reader.0, &mut entry) } {
            sys::ARCHIVE_EOF => break,
            sys::ARCHIVE_OK | sys::ARCHIVE_WARN => {}
            _ => return Err(ExtractError::Read(reader.error())),
        }
        if !go_on() {
            return Err(ExtractError::Read("stopped".to_owned()));
        }
        if listed.len() as u64 >= limits.max_entries {
            return Err(ExtractError::TooManyEntries {
                limit: limits.max_entries,
            });
        }
        // SAFETY: `entry` is valid until the next header is read.
        let file_type = unsafe { sys::archive_entry_filetype(entry) } & sys::AE_IFMT;
        if file_type != sys::AE_IFREG {
            continue;
        }
        let path = entry_name(entry)?;
        // SAFETY: as above.
        let size = if unsafe { sys::archive_entry_size_is_set(entry) } != 0 {
            unsafe { sys::archive_entry_size(entry) }.max(0) as u64
        } else {
            0
        };
        let mut start = vec![0u8; peek(listed.len(), &path, size)];
        let mut filled = 0;
        while filled < start.len() {
            let rest = &mut start[filled..];
            // SAFETY: `rest` is valid for its length.
            let read = unsafe {
                sys::archive_read_data(reader.0, rest.as_mut_ptr() as *mut c_void, rest.len())
            };
            if read < 0 {
                return Err(ExtractError::Read(reader.error()));
            }
            if read == 0 {
                break;
            }
            filled += read as usize;
        }
        start.truncate(filled);
        listed.push(Listed { path, size, start });
    }
    Ok(listed)
}

fn cstr_lossy(pointer: *const c_char) -> Option<String> {
    if pointer.is_null() {
        None
    } else {
        // SAFETY: libarchive returns NUL-terminated strings.
        Some(
            unsafe { CStr::from_ptr(pointer) }
                .to_string_lossy()
                .into_owned(),
        )
    }
}

/// Unpacks `archive` into `dest`, which must be a new or empty directory.
///
/// Only directories and regular files are written. Links and special files
/// are listed in the report as skipped. Every written file is hashed.
pub fn extract_archive(
    archive: &Path,
    dest: &Path,
    limits: &ExtractLimits,
) -> Result<ExtractReport, ExtractError> {
    extract_archive_watched(archive, dest, limits, &mut |_| true)
}

/// The same, and `watch` hears how much of the archive has been read. If it
/// answers with false, the work ends with an error.
pub fn extract_archive_watched(
    archive: &Path,
    dest: &Path,
    limits: &ExtractLimits,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<ExtractReport, ExtractError> {
    extract_some(archive, dest, limits, &mut |_| true, watch)
}

/// The same for the files `wanted` says yes to, by their names in the
/// archive. The others are passed over.
pub fn extract_some(
    archive: &Path,
    dest: &Path,
    limits: &ExtractLimits,
    wanted: &mut dyn FnMut(&str) -> bool,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<ExtractReport, ExtractError> {
    if let Some(carried) = program::carried(archive) {
        return carried.extract(archive, dest, limits, wanted, watch);
    }
    let reader = || Reader::open(archive);
    let done = extract_with_library(&reader, dest, limits, wanted, watch);
    let nothing = found_nothing(&done, |report| report.files.is_empty());
    if nothing && iso::is_image(archive) {
        return iso::extract(archive, dest, limits, wanted, watch);
    }
    done
}

/// The same for an archive inside another file.
pub(super) fn extract_within(
    (archive, kind, start): (&Path, Kind, u64),
    dest: &Path,
    limits: &ExtractLimits,
    wanted: &mut dyn FnMut(&str) -> bool,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<ExtractReport, ExtractError> {
    let reader = || Reader::within(archive, kind, start);
    extract_with_library(&reader, dest, limits, wanted, watch)
}

fn extract_with_library(
    open: &dyn Fn() -> Result<Reader, ExtractError>,
    dest: &Path,
    limits: &ExtractLimits,
    wanted: &mut dyn FnMut(&str) -> bool,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<ExtractReport, ExtractError> {
    #[cfg(unix)]
    let _names = sys::Utf8Names::begin();
    let reader = open()?;
    prepare_destination(dest)?;

    let mut report = ExtractReport {
        format: String::new(),
        files: Vec::new(),
        skipped: Vec::new(),
    };
    let mut entries: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut buffer = vec![0u8; READ_BLOCK];

    loop {
        let mut entry: *mut sys::archive_entry = ptr::null_mut();
        // SAFETY: the reader is open; `entry` receives a pointer owned by the reader.
        let status = unsafe { sys::archive_read_next_header(reader.0, &mut entry) };
        match status {
            sys::ARCHIVE_EOF => break,
            sys::ARCHIVE_OK | sys::ARCHIVE_WARN => {}
            _ => return Err(ExtractError::Read(reader.error())),
        }
        if report.format.is_empty() {
            report.format = reader.format_name();
        }
        entries += 1;
        if entries > limits.max_entries {
            return Err(ExtractError::TooManyEntries {
                limit: limits.max_entries,
            });
        }

        let name = entry_name(entry)?;
        // SAFETY: `entry` is valid until the next header is read.
        let file_type = unsafe { sys::archive_entry_filetype(entry) } & sys::AE_IFMT;
        let is_hardlink = !unsafe { sys::archive_entry_hardlink(entry) }.is_null();

        if file_type == sys::AE_IFDIR {
            match safe_relative_path(&name) {
                Ok((relative, _)) => {
                    let target = dest.join(relative);
                    fs::create_dir_all(&target).map_err(|source| ExtractError::Write {
                        path: target.clone(),
                        source,
                    })?;
                }
                // The root directory of an ISO image is stored as ".".
                Err(UnsafePath::Empty) => {}
                Err(reason) => return Err(ExtractError::UnsafePath { path: name, reason }),
            }
            continue;
        }
        if is_hardlink || file_type != sys::AE_IFREG {
            report.skipped.push(SkippedEntry {
                path: name,
                reason: if is_hardlink {
                    SkipReason::HardLink
                } else if file_type == sys::AE_IFLNK {
                    SkipReason::SymbolicLink
                } else {
                    SkipReason::NotARegularFile
                },
                leads_to: link_target(entry),
            });
            continue;
        }

        if !wanted(&name) {
            continue;
        }

        let (relative, display) =
            safe_relative_path(&name).map_err(|reason| ExtractError::UnsafePath {
                path: name.clone(),
                reason,
            })?;
        let target = dest.join(relative);
        let written = write_entry(
            &reader,
            &target,
            &mut buffer,
            limits,
            &mut total_bytes,
            watch,
        );
        match written {
            Ok((size, sha256)) => report.files.push(ExtractedFile {
                path: display,
                size,
                sha256,
            }),
            Err(error) => {
                // Never leave a partly written file behind.
                let _ = fs::remove_file(&target);
                return Err(error);
            }
        }
    }

    if report.format.is_empty() {
        report.format = reader.format_name();
    }
    Ok(report)
}

/// Where a symbolic link leads, if the entry is one and says so in UTF-8.
fn link_target(entry: *mut sys::archive_entry) -> Option<String> {
    // SAFETY: `entry` is valid; the call returns NULL or a NUL-terminated
    // string owned by the entry.
    let target = unsafe { sys::archive_entry_symlink(entry) };
    if target.is_null() {
        return None;
    }
    // SAFETY: as above, and it is not null.
    let target = unsafe { CStr::from_ptr(target) };
    target.to_str().ok().map(str::to_owned)
}

fn entry_name(entry: *mut sys::archive_entry) -> Result<String, ExtractError> {
    // SAFETY: `entry` is valid; both calls return NULL or a NUL-terminated string
    // owned by the entry.
    let utf8 = unsafe { sys::archive_entry_pathname_utf8(entry) };
    let pointer = if utf8.is_null() {
        unsafe { sys::archive_entry_pathname(entry) }
    } else {
        utf8
    };
    if pointer.is_null() {
        return Err(ExtractError::Read("an entry has no name".to_owned()));
    }
    // SAFETY: as above, and it is not null.
    let name = unsafe { CStr::from_ptr(pointer) };
    let name = name
        .to_str()
        .map_or_else(|_| from_dos(name.to_bytes()), str::to_owned);
    #[cfg(windows)]
    let name = from_unsaid(&name).unwrap_or(name);
    Ok(name)
}

/// On Windows libarchive takes a name that does not say its letters for one of
/// the language Windows runs in. It has to be told that they are of MS-DOS;
/// elsewhere such a name comes out as it is, see `from_dos`.
#[cfg(windows)]
fn names_of_dos(raw: *mut sys::archive, formats: &[&CStr]) -> Result<(), ExtractError> {
    for format in formats {
        // SAFETY: `raw` is a valid reader that is not open yet, and all three
        // texts end with a zero.
        let result = unsafe {
            sys::archive_read_set_format_option(
                raw,
                format.as_ptr(),
                c"hdrcharset".as_ptr(),
                c"CP437".as_ptr(),
            )
        };
        if result != sys::ARCHIVE_OK {
            return Err(ExtractError::Read(
                "libarchive does not know the letters of MS-DOS".to_owned(),
            ));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
#[allow(clippy::unnecessary_wraps)]
fn names_of_dos(_: *mut sys::archive, _: &[&CStr]) -> Result<(), ExtractError> {
    Ok(())
}

/// A name in UTF-8 that did not say so, read as one of MS-DOS.
#[cfg(windows)]
fn from_unsaid(name: &str) -> Option<String> {
    let byte = |letter: char| match letter {
        '\0'..='\u{7f}' => u8::try_from(letter).ok(),
        _ => DOS
            .chars()
            .position(|one| one == letter)
            .and_then(|at| u8::try_from(at + 0x80).ok()),
    };
    let bytes = name.chars().map(byte).collect::<Option<Vec<u8>>>()?;
    String::from_utf8(bytes).ok()
}

/// The upper half of the letters of MS-DOS, code page 437.
const DOS: &str = "\
ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐\
└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

/// A name as the programs of the time wrote it into a ZIP or a RAR. Neither
/// says which letters are meant; this is what ZIP lays down for it.
fn from_dos(name: &[u8]) -> String {
    let letter = |byte: &u8| match byte {
        0..=0x7f => char::from(*byte),
        _ => DOS.chars().nth(usize::from(byte - 0x80)).unwrap_or('_'),
    };
    name.iter().map(letter).collect()
}

/// Writes the data of the current entry to `target` and returns its size and SHA-256.
fn write_entry(
    reader: &Reader,
    target: &Path,
    buffer: &mut [u8],
    limits: &ExtractLimits,
    total_bytes: &mut u64,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<(u64, String), ExtractError> {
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

    let mut hasher = Sha256::new();
    let mut size: u64 = 0;
    loop {
        // SAFETY: the buffer is valid for `buffer.len()` bytes.
        let read = unsafe {
            sys::archive_read_data(reader.0, buffer.as_mut_ptr() as *mut c_void, buffer.len())
        };
        if read < 0 {
            return Err(ExtractError::Read(reader.error()));
        }
        if read == 0 {
            break;
        }
        let chunk = &buffer[..read as usize];
        *total_bytes += chunk.len() as u64;
        if *total_bytes > limits.max_total_bytes {
            return Err(ExtractError::TooLarge {
                limit: limits.max_total_bytes,
            });
        }
        file.write_all(chunk).map_err(write_error)?;
        hasher.update(chunk);
        size += chunk.len() as u64;
        // SAFETY: the reader is open. Filter -1 is the file itself.
        let done = unsafe { sys::archive_filter_bytes(reader.0, -1) };
        if !watch(done.max(0) as u64) {
            return Err(ExtractError::Read("stopped".to_owned()));
        }
    }
    file.flush().map_err(write_error)?;
    Ok((size, hex(&hasher.finalize())))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn checksum(bytes: &[u8]) -> u32 {
        let mut sum = u32::MAX;
        for byte in bytes {
            sum ^= u32::from(*byte);
            for _ in 0..8 {
                sum = (sum >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(sum & 1));
            }
        }
        !sum
    }

    /// An archive of the RAR kind as its fourth version writes it, with the
    /// files as they are, not made smaller: what "store" gives.
    pub(crate) fn stored_rar(files: &[(&str, &[u8])]) -> Vec<u8> {
        rar(&plain(files), false)
    }

    /// One that says its files were packed in one go.
    pub(crate) fn solid_rar(files: &[(&str, &[u8])]) -> Vec<u8> {
        rar(&plain(files), true)
    }

    fn plain<'a>(files: &[(&'a str, &'a [u8])]) -> Vec<(&'a [u8], &'a [u8])> {
        let files = files.iter();
        files
            .map(|(name, bytes)| (name.as_bytes(), *bytes))
            .collect()
    }

    /// A ZIP with the files as they are. `utf8`: it says of the names that
    /// they are UTF-8.
    fn stored_zip(files: &[(&[u8], &[u8])], utf8: bool) -> Vec<u8> {
        let (mut all, mut list) = (Vec::new(), Vec::new());
        let flags: u16 = if utf8 { 0x800 } else { 0 };
        for (name, bytes) in files {
            let at = all.len() as u32;
            let mut about = Vec::new();
            for part in [20, flags, 0, 0, 0x5a21] {
                about.extend(part.to_le_bytes());
            }
            let size = (bytes.len() as u32).to_le_bytes();
            about.extend(checksum(bytes).to_le_bytes());
            about.extend(size);
            about.extend(size);
            about.extend((name.len() as u16).to_le_bytes());
            about.extend([0; 2]);
            all.extend(b"PK\x03\x04");
            all.extend(&about);
            all.extend(*name);
            all.extend(*bytes);
            list.extend(b"PK\x01\x02\x14\x00");
            list.extend(&about);
            list.extend([0; 10]);
            list.extend(at.to_le_bytes());
            list.extend(*name);
        }
        let (at, long) = (all.len() as u32, list.len() as u32);
        let count = (files.len() as u16).to_le_bytes();
        all.extend(list);
        all.extend(b"PK\x05\x06\0\0\0\0");
        all.extend([count, count].concat());
        all.extend(long.to_le_bytes());
        all.extend(at.to_le_bytes());
        all.extend([0; 2]);
        all
    }

    fn rar(files: &[(&[u8], &[u8])], solid: bool) -> Vec<u8> {
        let block = |kind: u8, flags: u16, rest: &[u8]| {
            let mut body = vec![kind];
            body.extend(flags.to_le_bytes());
            body.extend((7 + rest.len() as u16).to_le_bytes());
            body.extend(rest);
            let sum = (checksum(&body) & 0xffff) as u16;
            [sum.to_le_bytes().to_vec(), body].concat()
        };
        let mut all = b"Rar!\x1a\x07\x00".to_vec();
        all.extend(block(0x73, if solid { 0x08 } else { 0 }, &[0; 6]));
        for (at, (name, bytes)) in files.iter().enumerate() {
            let mut file = Vec::new();
            file.extend((bytes.len() as u32).to_le_bytes());
            file.extend((bytes.len() as u32).to_le_bytes());
            // Written under MS-DOS.
            file.push(0);
            file.extend(checksum(bytes).to_le_bytes());
            file.extend(0x5a21_0000u32.to_le_bytes());
            // To be read from version 2.0 on, and stored.
            file.extend([20, 0x30]);
            file.extend((name.len() as u16).to_le_bytes());
            file.extend(0x20u32.to_le_bytes());
            file.extend(*name);
            // From the second on it goes on with what came before.
            let goes_on = if solid && at > 0 { 0x10 } else { 0 };
            all.extend(block(0x74, 0x8000 | goes_on, &file));
            all.extend(*bytes);
        }
        all.extend(block(0x7b, 0x4000, &[]));
        all
    }

    #[test]
    fn a_rar_that_ends_with_a_zip_is_still_that_rar() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("in");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("DM-One.ut2"), b"a map").unwrap();
        let zip = dir.path().join("one.zip");
        let packed = std::process::Command::new("tar")
            .args(["--format", "zip", "-cf"])
            .arg(&zip)
            .arg("-C")
            .arg(&folder)
            .arg("DM-One.ut2")
            .status();
        assert!(packed.is_ok_and(|status| status.success()));
        let zip = fs::read(&zip).unwrap();
        let rar = dir.path().join("both.rar");
        fs::write(
            &rar,
            stored_rar(&[("notes.txt", b"hello"), ("one.zip", &zip)]),
        )
        .unwrap();

        let limits = ExtractLimits::default();
        let listed = list_archive(&rar, &limits, &mut |_, _| 0, &mut || true).unwrap();
        let names: Vec<&str> = listed.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(names, ["notes.txt", "one.zip"]);

        let out = dir.path().join("out");
        let report = extract_archive(&rar, &out, &limits).unwrap();
        assert_eq!(report.files.len(), 2);
        assert_eq!(fs::read(out.join("notes.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(out.join("one.zip")).unwrap(), zip);
    }

    #[test]
    fn names_with_letters_of_other_languages_are_read() {
        let dir = tempfile::tempdir().unwrap();
        // The same two maps as MS-DOS wrote their names and as UTF-8.
        let dos: [(&[u8], &[u8]); 2] = [(b"DM-Gro\xe1.unr", b"one"), (b"DK\xabDark.unr", b"two")];
        let utf8 = ["DM-Groß.unr", "DK½Dark.unr"];
        let new = [
            (utf8[0].as_bytes(), dos[0].1),
            (utf8[1].as_bytes(), dos[1].1),
        ];
        let archives = [
            ("dos.zip", stored_zip(&dos, false)),
            ("new.zip", stored_zip(&new, true)),
            ("unsaid.zip", stored_zip(&new, false)),
            ("dos.rar", rar(&dos, false)),
        ];
        let limits = ExtractLimits::default();
        for (name, bytes) in archives {
            let file = dir.path().join(name);
            fs::write(&file, bytes).unwrap();
            let listed = list_archive(&file, &limits, &mut |_, _| 3, &mut || true).unwrap();
            let names: Vec<&str> = listed.iter().map(|file| file.path.as_str()).collect();
            assert_eq!(names, utf8, "{name}");
            assert_eq!(listed[1].start, b"two", "{name}");
            let out = dir.path().join(format!("{name} out"));
            extract_archive(&file, &out, &limits).unwrap();
            assert_eq!(fs::read(out.join(utf8[0])).unwrap(), b"one", "{name}");
        }
        assert_eq!(DOS.chars().count(), 128);
        assert_eq!(from_dos(b"Sch\x94n \x81ber \x8e"), "Schön über Ä");
    }
}
