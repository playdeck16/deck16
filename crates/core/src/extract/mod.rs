// SPDX-License-Identifier: GPL-3.0-only

//! Unpacking archives.
//!
//! Two libraries do the work, both built from pinned sources and linked
//! statically (see the `deck16-archive-sys` crate):
//!
//! * **libarchive** for ISO images, zip, 7z, rar and tar archives,
//! * **unshield** for the InstallShield cabinets on the UT2004 discs.
//!
//! unshield reads cabinet headers with little bounds checking; a crafted
//! header can crash it. It therefore never sees a file whose SHA-256 has not
//! been checked first: [`extract_installshield_cab`] only accepts a
//! [`VerifiedCabinetSet`], and the only way to get one is
//! [`VerifiedCabinetSet::verify`].
//!
//! A program for Windows that carries files behind it, as mods were often
//! given out, is read like an archive and never started, see [`program`].
//!
//! This module proves that both libraries build and unpack on every target.
//! It already refuses the classic archive attacks that are cheap to refuse
//! (paths that leave the destination, absolute paths, links, overwriting,
//! unbounded output). The complete hardening (Windows device names, overlong
//! paths, names differing only in case, non-ASCII names) is part of the
//! installer work and builds on this.
//!
//! Known gaps, to be closed with the installer work:
//!
//! * zip entries whose names contain umlauts or other non-ASCII characters
//!   stored in a legacy code page are refused ("an entry has no name")
//!   instead of being unpacked,
//! * when an extraction fails, the files written up to that point stay in
//!   the destination; the caller has to remove the directory,
//! * execute permissions stored in an archive are not applied.

mod archive;
mod iscab;
pub(crate) mod iso;
mod nsis;
mod packed;
pub mod program;
mod safe_path;

#[cfg(test)]
pub(crate) use archive::tests::{solid_rar, stored_rar};
pub use archive::{
    extract_archive, extract_archive_watched, extract_some, is_later_volume, is_solid_rar,
    libarchive_version, list_archive, volumes, Listed,
};
pub use iscab::{
    extract_installshield_cab, extract_installshield_groups, unshield_version, ExpectedFile,
    VerifiedCabinetSet, MAX_CABINET_PATH_BYTES,
};
pub use safe_path::{safe_relative_path, UnsafePath};

use std::io;
use std::path::PathBuf;

/// Bounds for one extraction, so that a small archive cannot fill the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractLimits {
    /// Most bytes that may be written in total.
    pub max_total_bytes: u64,
    /// Most entries (files and directories) an archive may contain.
    pub max_entries: u64,
}

impl Default for ExtractLimits {
    /// Generous for a game disc (a UT2004 installation is about 6 GB).
    fn default() -> Self {
        Self {
            max_total_bytes: 16 * 1024 * 1024 * 1024,
            max_entries: 200_000,
        }
    }
}

/// One file written by an extraction.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ExtractedFile {
    /// Path below the destination, with forward slashes.
    pub path: String,
    pub size: u64,
    /// SHA-256 of the written bytes, lower-case hex.
    pub sha256: String,
}

/// An entry that was deliberately not written.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SkippedEntry {
    pub path: String,
    pub reason: SkipReason,
    /// Where a symbolic link leads, as the archive has it. Nobody has looked
    /// at that yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leads_to: Option<String>,
}

/// Why an entry was not written. Written to JSON as the stable code that
/// [`SkipReason::code`] returns; the wording shown to people is up to the
/// front end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkipReason {
    /// A symbolic link. Links are never created.
    SymbolicLink,
    /// A hard link. Links are never created.
    HardLink,
    /// A device, pipe or other special entry.
    NotARegularFile,
    /// The cabinet itself marks the file as invalid.
    MarkedInvalid,
}

stable_codes! {
    /// Stable identifier. Not renamed once released.
    SkipReason {
        SkipReason::SymbolicLink => "symbolic-link",
        SkipReason::HardLink => "hard-link",
        SkipReason::NotARegularFile => "not-a-regular-file",
        SkipReason::MarkedInvalid => "marked-invalid",
    }
}

/// What an extraction did.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ExtractReport {
    /// Format as the library names it (`ISO9660`, `InstallShield cabinet`).
    pub format: String,
    pub files: Vec<ExtractedFile>,
    pub skipped: Vec<SkippedEntry>,
}

impl ExtractReport {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExtractError {
    #[error("cannot open {path}: {message}")]
    Open { path: PathBuf, message: String },
    #[error("the archive is damaged or not a supported format: {0}")]
    Read(String),
    #[error("the archive contains an unsafe path \"{path}\": {reason}")]
    UnsafePath { path: String, reason: UnsafePath },
    #[error("the archive would unpack to more than the allowed {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("the archive has more than the allowed {limit} entries")]
    TooManyEntries { limit: u64 },
    #[error("the destination {path} must be a new or empty directory")]
    DestinationNotEmpty { path: PathBuf },
    #[error("{path} already exists; nothing is overwritten")]
    AlreadyExists { path: PathBuf },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("the path {path} cannot be passed to the unpacking library: {reason}")]
    UnsupportedPath { path: PathBuf, reason: &'static str },
    #[error("{path} does not have the expected checksum (SHA-256 {actual}, expected {expected})")]
    ChecksumMismatch {
        path: PathBuf,
        expected: String,
        actual: String,
    },
    #[error("{path} belongs to the cabinet set but no checksum is known for it")]
    UnverifiedFile { path: PathBuf },
    #[error("the list of cabinet files is not usable: {0}")]
    InvalidCabinetSet(String),
}

stable_codes! {
    /// Stable identifier of the failure, for scripts and translated messages.
    ExtractError {
        ExtractError::Open { .. } => "cannot-open",
        ExtractError::Read(_) => "damaged-archive",
        ExtractError::UnsafePath { .. } => "unsafe-path",
        ExtractError::TooLarge { .. } => "too-large",
        ExtractError::TooManyEntries { .. } => "too-many-entries",
        ExtractError::DestinationNotEmpty { .. } => "destination-not-empty",
        ExtractError::AlreadyExists { .. } => "already-exists",
        ExtractError::Write { .. } => "write-failed",
        ExtractError::UnsupportedPath { .. } => "unsupported-path",
        ExtractError::ChecksumMismatch { .. } => "checksum-mismatch",
        ExtractError::UnverifiedFile { .. } => "unverified-file",
        ExtractError::InvalidCabinetSet(_) => "invalid-cabinet-set",
    }
}

/// Makes sure the destination is a directory with nothing in it.
///
/// Extraction always goes into a fresh directory. That way nothing can be
/// overwritten and no existing link inside the destination can redirect a
/// file to somewhere else.
fn prepare_destination(dest: &std::path::Path) -> Result<(), ExtractError> {
    let write_error = |source| ExtractError::Write {
        path: dest.to_owned(),
        source,
    };
    match std::fs::read_dir(dest) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                return Err(ExtractError::DestinationNotEmpty {
                    path: dest.to_owned(),
                });
            }
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            std::fs::create_dir_all(dest).map_err(write_error)
        }
        Err(e) if dest.exists() => {
            // Exists but is not a readable directory (for example a file).
            let _ = e;
            Err(ExtractError::DestinationNotEmpty {
                path: dest.to_owned(),
            })
        }
        Err(e) => Err(write_error(e)),
    }
}

/// Lower-case hex of a SHA-256 digest.
pub(crate) fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}
