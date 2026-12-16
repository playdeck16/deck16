// SPDX-License-Identifier: GPL-3.0-only

//! Unpacking with libarchive (ISO, zip, 7z, rar, tar).

use deck16_archive_sys as sys;
use sha2::{Digest, Sha256};
use std::ffi::CStr;
use std::fs;
use std::io::{self, Write};
use std::os::raw::{c_char, c_int, c_void};
use std::path::Path;
use std::ptr;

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
struct Reader(*mut sys::archive);

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: the pointer came from archive_read_new and is freed exactly once.
        unsafe {
            sys::archive_read_free(self.0);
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
        let reader = Reader(raw);

        // Each call must return ARCHIVE_OK. ARCHIVE_WARN would mean the filter
        // is not compiled in and libarchive would run an external program.
        type Enable = unsafe extern "C" fn(*mut sys::archive) -> c_int;
        let enable: [(&str, Enable); 9] = [
            ("gzip", sys::archive_read_support_filter_gzip),
            ("bzip2", sys::archive_read_support_filter_bzip2),
            ("xz", sys::archive_read_support_filter_xz),
            ("iso9660", sys::archive_read_support_format_iso9660),
            ("zip", sys::archive_read_support_format_zip),
            ("7zip", sys::archive_read_support_format_7zip),
            ("rar", sys::archive_read_support_format_rar),
            ("rar5", sys::archive_read_support_format_rar5),
            ("tar", sys::archive_read_support_format_tar),
        ];
        for (name, function) in enable {
            // SAFETY: `raw` is a valid reader that has not been opened yet.
            if unsafe { function(raw) } != sys::ARCHIVE_OK {
                return Err(ExtractError::Read(format!(
                    "{name} support is not built into libarchive"
                )));
            }
        }

        let result = open_file(raw, path)?;
        if result != sys::ARCHIVE_OK {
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
fn open_file(raw: *mut sys::archive, path: &Path) -> Result<c_int, ExtractError> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        ExtractError::UnsupportedPath {
            path: path.to_owned(),
            reason: "it contains a NUL byte",
        }
    })?;
    // SAFETY: `raw` is valid and `c_path` outlives the call.
    Ok(unsafe { sys::archive_read_open_filename(raw, c_path.as_ptr(), READ_BLOCK) })
}

#[cfg(windows)]
fn open_file(raw: *mut sys::archive, path: &Path) -> Result<c_int, ExtractError> {
    use std::os::windows::ffi::OsStrExt;
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(ExtractError::UnsupportedPath {
            path: path.to_owned(),
            reason: "it contains a NUL character",
        });
    }
    wide.push(0);
    // SAFETY: `raw` is valid and `wide` is NUL-terminated and outlives the call.
    Ok(unsafe { sys::archive_read_open_filename_w(raw, wide.as_ptr(), READ_BLOCK) })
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
    let reader = Reader::open(archive)?;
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
            });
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
    unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .map(str::to_owned)
        .map_err(|_| ExtractError::Read("an entry name is not valid UTF-8".to_owned()))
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
