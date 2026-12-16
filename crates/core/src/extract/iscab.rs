//! Unpacking InstallShield cabinets (`data1.cab` with `data1.hdr`) with unshield.
//!
//! unshield parses the cabinet header with little bounds checking. Deck16
//! therefore only ever hands it cabinets whose SHA-256 matches the catalog,
//! never arbitrary files from the internet.

use deck16_archive_sys as sys;
use sha2::{Digest, Sha256};
use std::ffi::{CStr, CString};
use std::fs;
use std::io::{self, Read};
use std::os::raw::c_int;
use std::path::Path;

use super::safe_path::safe_relative_path;
use super::{
    hex, prepare_destination, ExtractError, ExtractLimits, ExtractReport, ExtractedFile,
    SkippedEntry,
};

/// Version of the bundled unshield, for example `1.6.2`.
pub fn unshield_version() -> &'static str {
    sys::UNSHIELD_VERSION
}

/// An open cabinet, closed when dropped.
struct Cabinet(*mut sys::Unshield);

impl Drop for Cabinet {
    fn drop(&mut self) {
        // SAFETY: the handle came from unshield_open and is closed exactly once.
        unsafe { sys::unshield_close(self.0) }
    }
}

/// Unpacks the cabinet set that `cabinet` belongs to into `dest`, which must
/// be a new or empty directory. `cabinet` is the path of `data1.cab` or
/// `data1.hdr`; the other volumes are found next to it.
pub fn extract_installshield_cab(
    cabinet: &Path,
    dest: &Path,
    limits: &ExtractLimits,
) -> Result<ExtractReport, ExtractError> {
    if !cabinet.is_file() {
        return Err(ExtractError::Open {
            path: cabinet.to_owned(),
            message: "no such file".to_owned(),
        });
    }
    let c_cabinet = path_for_c(cabinet)?;

    // SAFETY: setting the log level has no preconditions. unshield prints to
    // stderr by default; Deck16 reports errors itself.
    unsafe { sys::unshield_set_log_level(sys::UNSHIELD_LOG_LEVEL_LOWEST) };
    // SAFETY: `c_cabinet` is a valid NUL-terminated string.
    let raw = unsafe { sys::unshield_open(c_cabinet.as_ptr()) };
    if raw.is_null() {
        return Err(ExtractError::Open {
            path: cabinet.to_owned(),
            message: "not an InstallShield cabinet, or its header file is missing".to_owned(),
        });
    }
    let cab = Cabinet(raw);
    prepare_destination(dest)?;

    // SAFETY: the handle is valid for all calls below.
    let count = unsafe { sys::unshield_file_count(cab.0) };
    if count < 0 {
        return Err(ExtractError::Read(
            "the file table cannot be read".to_owned(),
        ));
    }
    if count as u64 > limits.max_entries {
        return Err(ExtractError::TooManyEntries {
            limit: limits.max_entries,
        });
    }

    let mut report = ExtractReport {
        format: "InstallShield cabinet".to_owned(),
        files: Vec::new(),
        skipped: Vec::new(),
    };
    let mut total_bytes: u64 = 0;

    for index in 0..count {
        let name = file_path_in_cabinet(&cab, index)?;
        if !unsafe { sys::unshield_file_is_valid(cab.0, index) } {
            report.skipped.push(SkippedEntry {
                path: name,
                reason: "marked invalid in the cabinet",
            });
            continue;
        }
        let (relative, display) =
            safe_relative_path(&name).map_err(|reason| ExtractError::UnsafePath {
                path: name.clone(),
                reason,
            })?;

        // The declared size is checked before anything is written. unshield
        // itself fails if the unpacked data does not have exactly this size.
        let declared = unsafe { sys::unshield_file_size(cab.0, index) } as u64;
        total_bytes = total_bytes.saturating_add(declared);
        if total_bytes > limits.max_total_bytes {
            return Err(ExtractError::TooLarge {
                limit: limits.max_total_bytes,
            });
        }

        let target = dest.join(relative);
        let write_error = |source: io::Error| ExtractError::Write {
            path: target.clone(),
            source,
        };
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(write_error)?;
        }
        if target.symlink_metadata().is_ok() {
            return Err(ExtractError::AlreadyExists { path: target });
        }
        let c_target = path_for_c(&target)?;
        // SAFETY: valid handle, index in range, valid NUL-terminated path.
        let saved = unsafe { sys::unshield_file_save(cab.0, index, c_target.as_ptr()) };
        if !saved {
            let _ = fs::remove_file(&target);
            return Err(ExtractError::Read(format!(
                "\"{display}\" could not be unpacked (damaged data or checksum mismatch)"
            )));
        }

        let (size, sha256) = hash_file(&target).map_err(write_error)?;
        if size != declared {
            let _ = fs::remove_file(&target);
            return Err(ExtractError::Read(format!(
                "\"{display}\" has {size} bytes, the cabinet declares {declared}"
            )));
        }
        report.files.push(ExtractedFile {
            path: display,
            size,
            sha256,
        });
    }
    Ok(report)
}

/// `directory/file` as stored in the cabinet.
fn file_path_in_cabinet(cab: &Cabinet, index: c_int) -> Result<String, ExtractError> {
    let text = |pointer: *const std::os::raw::c_char| -> Result<Option<String>, ExtractError> {
        if pointer.is_null() {
            return Ok(None);
        }
        // SAFETY: unshield returns NUL-terminated strings owned by the handle.
        unsafe { CStr::from_ptr(pointer) }
            .to_str()
            .map(|s| Some(s.to_owned()))
            .map_err(|_| ExtractError::Read("a file name is not valid UTF-8".to_owned()))
    };
    // SAFETY: valid handle and index in range.
    let name = text(unsafe { sys::unshield_file_name(cab.0, index) })?
        .ok_or_else(|| ExtractError::Read(format!("file {index} has no name")))?;
    let directory_index = unsafe { sys::unshield_file_directory(cab.0, index) };
    let directory_count = unsafe { sys::unshield_directory_count(cab.0) };
    let directory = if directory_index >= 0 && directory_index < directory_count {
        text(unsafe { sys::unshield_directory_name(cab.0, directory_index) })?
    } else {
        return Err(ExtractError::Read(format!(
            "file \"{name}\" refers to a directory that does not exist"
        )));
    };
    Ok(match directory.as_deref() {
        Some(dir) if !dir.is_empty() => format!("{dir}/{name}"),
        _ => name,
    })
}

fn hash_file(path: &Path) -> io::Result<(u64, String)> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
    Ok((size, hex(&hasher.finalize())))
}

/// unshield opens files with the C library's `fopen`.
#[cfg(unix)]
fn path_for_c(path: &Path) -> Result<CString, ExtractError> {
    use std::os::unix::ffi::OsStrExt;
    CString::new(path.as_os_str().as_bytes()).map_err(|_| ExtractError::UnsupportedPath {
        path: path.to_owned(),
        reason: "it contains a NUL byte",
    })
}

/// On Windows `fopen` interprets the name in the system code page, so only
/// ASCII paths are safe to pass. Paths with other characters are refused here
/// instead of being unpacked to a wrong name. (Lifting this limit needs
/// unshield's I/O callbacks and is part of the UT2004 installer work.)
#[cfg(windows)]
fn path_for_c(path: &Path) -> Result<CString, ExtractError> {
    let text =
        path.to_str()
            .filter(|s| s.is_ascii())
            .ok_or_else(|| ExtractError::UnsupportedPath {
                path: path.to_owned(),
                reason: "unshield only handles ASCII paths on Windows",
            })?;
    CString::new(text).map_err(|_| ExtractError::UnsupportedPath {
        path: path.to_owned(),
        reason: "it contains a NUL character",
    })
}
