// SPDX-License-Identifier: GPL-3.0-only

//! Unpacking InstallShield cabinets (`data1.cab` with `data1.hdr`) with unshield.
//!
//! unshield parses the cabinet header with little bounds checking; a crafted
//! or merely truncated header can crash the whole process. The rule is
//! therefore enforced by the types here, not left to the caller: unshield
//! only opens a [`VerifiedCabinetSet`], and such a set only comes from
//! [`VerifiedCabinetSet::verify`], which compares every file of the set with
//! its expected SHA-256 and refuses files in the same directory that unshield
//! would read but that nobody vouched for.
//!
//! One gap remains and is part of the caller's contract: the files are
//! checked and then opened by name, so the directory must be one that no
//! other program writes to in between (Deck16's own work directory).

use deck16_archive_sys as sys;
use sha2::{Digest, Sha256};
use std::ffi::{CStr, CString};
use std::fs;
use std::io::{self, Read};
use std::os::raw::c_int;
use std::path::{Path, PathBuf};

use super::safe_path::safe_relative_path;
use super::{
    hex, prepare_destination, ExtractError, ExtractLimits, ExtractReport, ExtractedFile,
    SkipReason, SkippedEntry,
};

/// Version of the bundled unshield, for example `1.6.2`.
pub fn unshield_version() -> &'static str {
    sys::UNSHIELD_VERSION
}

/// One file of a cabinet set and the checksum it must have.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExpectedFile {
    /// Plain file name, for example `data1.cab`.
    pub name: String,
    /// SHA-256 of the file, lower-case hex.
    pub sha256: String,
}

/// The files of one InstallShield cabinet set (`data1.hdr`, `data1.cab`,
/// `data2.cab`, ...) in a directory, each proven to have its expected SHA-256.
///
/// There is no other way to construct this type, and unshield accepts
/// nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedCabinetSet {
    directory: PathBuf,
    prefix: String,
    files: Vec<String>,
}

/// Longest path, in bytes, of the first cabinet file that unshield gets to
/// see. unshield builds the names of all files of a set in a buffer of 256
/// bytes and silently cuts off what does not fit; it would then look for a
/// different file than the one that was verified. 240 leaves room for the
/// volume number and the extension.
pub const MAX_CABINET_PATH_BYTES: usize = 240;

/// `data1.cab` -> (`data`, 1, `cab`). The prefix has no digit and no dot,
/// because unshield cuts the name at the first of either.
fn split_cabinet_name(name: &str) -> Option<(&str, u32, &str)> {
    let (stem, extension) = name.rsplit_once('.')?;
    let extension_ok =
        extension.eq_ignore_ascii_case("cab") || extension.eq_ignore_ascii_case("hdr");
    let digits_at = stem.find(|c: char| c.is_ascii_digit())?;
    let (prefix, number) = stem.split_at(digits_at);
    let prefix_ok = !prefix.is_empty()
        && prefix
            .chars()
            .all(|c| c.is_ascii_alphabetic() || c == '_' || c == '-');
    let number_ok = number.len() <= 3 && number.chars().all(|c| c.is_ascii_digit());
    if !(extension_ok && prefix_ok && number_ok) {
        return None;
    }
    Some((prefix, number.parse().ok()?, extension))
}

impl VerifiedCabinetSet {
    /// Checks the cabinet set in `directory` against `expected`.
    ///
    /// Fails unless every listed file is a regular file with exactly the
    /// listed SHA-256, and unless the directory holds no further file that
    /// unshield would treat as part of the set.
    pub fn verify(directory: &Path, expected: &[ExpectedFile]) -> Result<Self, ExtractError> {
        let invalid = |message: String| ExtractError::InvalidCabinetSet(message);
        if expected.is_empty() {
            return Err(invalid("it is empty".to_owned()));
        }

        let mut prefix: Option<String> = None;
        let mut has_first_volume = false;
        let mut seen_lower: Vec<String> = Vec::new();
        for file in expected {
            let Some((file_prefix, number, _)) = split_cabinet_name(&file.name) else {
                return Err(invalid(format!(
                    "\"{}\" is not a cabinet file name like data1.cab or data1.hdr",
                    file.name
                )));
            };
            match &prefix {
                None => prefix = Some(file_prefix.to_ascii_lowercase()),
                Some(known) if !known.eq_ignore_ascii_case(file_prefix) => {
                    return Err(invalid(format!(
                        "\"{}\" does not belong to the same set as the other files",
                        file.name
                    )))
                }
                Some(_) => {}
            }
            has_first_volume |= number == 1;
            let lower = file.name.to_ascii_lowercase();
            if seen_lower.contains(&lower) {
                return Err(invalid(format!("\"{}\" is listed twice", file.name)));
            }
            seen_lower.push(lower);
            let sha_ok = file.sha256.len() == 64
                && file
                    .sha256
                    .chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
            if !sha_ok {
                return Err(invalid(format!(
                    "the checksum of \"{}\" is not a SHA-256 in lower-case hex",
                    file.name
                )));
            }
        }
        let prefix = prefix.expect("the list is not empty");
        if !has_first_volume {
            return Err(invalid(format!(
                "the first volume ({prefix}1.cab or {prefix}1.hdr) is missing"
            )));
        }
        let first = directory.join(format!("{prefix}1.cab"));
        if first.as_os_str().as_encoded_bytes().len() > MAX_CABINET_PATH_BYTES {
            return Err(ExtractError::UnsupportedPath {
                path: directory.to_owned(),
                reason: "unshield cannot handle a cabinet path this long (limit: 240 bytes)",
            });
        }

        // Nothing unshield could pick up may be in the directory unchecked.
        // unshield looks files up without regard to upper and lower case.
        let open_error = |path: &Path, e: io::Error| ExtractError::Open {
            path: path.to_owned(),
            message: e.to_string(),
        };
        let entries = fs::read_dir(directory).map_err(|e| open_error(directory, e))?;
        for entry in entries {
            let entry = entry.map_err(|e| open_error(directory, e))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some((entry_prefix, _, _)) = split_cabinet_name(name) else {
                continue;
            };
            if entry_prefix.eq_ignore_ascii_case(&prefix)
                && !expected.iter().any(|file| file.name == name)
            {
                return Err(ExtractError::UnverifiedFile { path: entry.path() });
            }
        }

        for file in expected {
            let path = directory.join(&file.name);
            let metadata = fs::symlink_metadata(&path).map_err(|e| open_error(&path, e))?;
            if !metadata.file_type().is_file() {
                return Err(ExtractError::Open {
                    path,
                    message: "not a regular file".to_owned(),
                });
            }
            let (_, actual) = hash_file(&path).map_err(|e| open_error(&path, e))?;
            if actual != file.sha256 {
                return Err(ExtractError::ChecksumMismatch {
                    path,
                    expected: file.sha256.clone(),
                    actual,
                });
            }
        }

        Ok(Self {
            directory: directory.to_owned(),
            prefix,
            files: expected.iter().map(|file| file.name.clone()).collect(),
        })
    }

    /// The directory the set lies in.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The verified file names.
    pub fn file_names(&self) -> &[String] {
        &self.files
    }

    /// The name unshield derives all file names of the set from. The file
    /// itself need not exist (a set may consist of `data1.hdr` and
    /// `data2.cab` upwards); unshield only uses the part before the number.
    fn name_for_unshield(&self) -> PathBuf {
        self.directory.join(format!("{}1.cab", self.prefix))
    }
}

/// An open cabinet, closed when dropped.
struct Cabinet(*mut sys::Unshield);

impl Drop for Cabinet {
    fn drop(&mut self) {
        // SAFETY: the handle came from unshield_open and is closed exactly once.
        unsafe { sys::unshield_close(self.0) }
    }
}

/// Unpacks a verified cabinet set into `dest`, which must be a new or empty
/// directory.
pub fn extract_installshield_cab(
    set: &VerifiedCabinetSet,
    dest: &Path,
    limits: &ExtractLimits,
) -> Result<ExtractReport, ExtractError> {
    extract(set, None, dest, limits, &mut |_, _| true)
}

/// Unpacks only some of the file groups of a verified cabinet set, each into
/// a folder of its own named after the group. The same file name can occur
/// in several groups (one per language, for example), so this is the only
/// way to unpack such a set completely. A group that does not exist is an
/// error.
///
/// `go_on` hears before every file how many bytes of how many are done, and
/// stops the unpacking, which is then an error, by answering `false`.
pub fn extract_installshield_groups(
    set: &VerifiedCabinetSet,
    groups: &[&str],
    dest: &Path,
    limits: &ExtractLimits,
    go_on: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<ExtractReport, ExtractError> {
    extract(set, Some(groups), dest, limits, go_on)
}

fn extract(
    set: &VerifiedCabinetSet,
    groups: Option<&[&str]>,
    dest: &Path,
    limits: &ExtractLimits,
    go_on: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<ExtractReport, ExtractError> {
    let cabinet = set.name_for_unshield();
    let cabinet = cabinet.as_path();
    let c_cabinet = path_for_c(cabinet)?;

    // SAFETY: setting the log level has no preconditions. unshield prints to
    // stderr by default; Deck16 reports errors itself.
    unsafe { sys::unshield_set_log_level(sys::UNSHIELD_LOG_LEVEL_LOWEST) };
    // SAFETY: `c_cabinet` is a valid NUL-terminated string.
    let raw = unsafe { sys::unshield_open(c_cabinet.as_ptr()) };
    if raw.is_null() {
        return Err(ExtractError::Open {
            path: cabinet.to_owned(),
            message: "not an InstallShield cabinet".to_owned(),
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

    let files: Vec<(Option<&str>, c_int)> = match groups {
        None => (0..count).map(|index| (None, index)).collect(),
        Some(groups) => {
            let mut files = Vec::new();
            for group in groups {
                let range = files_of_group(&cab, group, count)?;
                files.extend(range.map(|index| (Some(*group), index)));
            }
            files
        }
    };

    // SAFETY: valid handle and indices in range, here and below.
    let size = |index: c_int| unsafe { sys::unshield_file_size(cab.0, index) } as u64;
    let all = files
        .iter()
        .fold(0u64, |sum, (_, index)| sum.saturating_add(size(*index)));

    for (group, index) in files {
        if !go_on(total_bytes, all) {
            return Err(ExtractError::Read("the unpacking was stopped".to_owned()));
        }
        let mut name = file_path_in_cabinet(&cab, index)?;
        if let Some(group) = group {
            name = format!("{group}/{name}");
        }
        if !unsafe { sys::unshield_file_is_valid(cab.0, index) } {
            report.skipped.push(SkippedEntry {
                path: name,
                reason: SkipReason::MarkedInvalid,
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
        let declared = size(index);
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

/// The numbers of the files in a group.
fn files_of_group(
    cab: &Cabinet,
    group: &str,
    count: c_int,
) -> Result<std::ops::Range<c_int>, ExtractError> {
    let missing = || ExtractError::Read(format!("there is no file group \"{group}\""));
    let name = CString::new(group).map_err(|_| missing())?;
    // SAFETY: valid handle and NUL-terminated name.
    let found = unsafe { sys::unshield_file_group_find(cab.0, name.as_ptr()) };
    // SAFETY: either null or a group that lives as long as the handle.
    let found = unsafe { found.as_ref() }.ok_or_else(missing)?;
    let (first, last) = (found.first_file, found.last_file);
    // An empty group has no valid numbers.
    if first == u32::MAX || last == u32::MAX {
        return Ok(0..0);
    }
    match (c_int::try_from(first), c_int::try_from(last)) {
        (Ok(first), Ok(last)) if first <= last && last < count => Ok(first..last + 1),
        _ => Err(ExtractError::Read(format!(
            "the file group \"{group}\" refers to files that do not exist"
        ))),
    }
}

/// Names are UTF-8 or, on the old discs, in the code page of Western
/// Windows. The few characters in which that differs from Latin-1 do not
/// occur in names and are refused.
fn decode_name(bytes: &[u8]) -> Result<String, ExtractError> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    if bytes.iter().any(|byte| (0x80..0xa0).contains(byte)) {
        return Err(ExtractError::Read(
            "a file name has an unknown encoding".to_owned(),
        ));
    }
    Ok(bytes.iter().map(|byte| char::from(*byte)).collect())
}

/// `directory/file` as stored in the cabinet.
fn file_path_in_cabinet(cab: &Cabinet, index: c_int) -> Result<String, ExtractError> {
    let text = |pointer: *const std::os::raw::c_char| -> Result<Option<String>, ExtractError> {
        if pointer.is_null() {
            return Ok(None);
        }
        // SAFETY: unshield returns NUL-terminated strings owned by the handle.
        decode_name(unsafe { CStr::from_ptr(pointer) }.to_bytes()).map(Some)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_names_are_read_as_western_windows_wrote_them() {
        assert_eq!(decode_name(b"a.int").unwrap(), "a.int");
        assert_eq!(decode_name("Spaß".as_bytes()).unwrap(), "Spaß");
        assert_eq!(decode_name(b"Espa\xf1ol.txt").unwrap(), "Español.txt");
        assert!(decode_name(b"\x93x\x94").is_err());
    }
}
