// SPDX-License-Identifier: GPL-3.0-only

//! The catalog the app works with, from start to start.
//!
//! Two catalogs can be at hand when the app starts: the one built into it
//! and a copy of the newest one it has accepted since. [`CatalogStore`]
//! picks between them, so that every front end gets the same answer:
//!
//! * The newer of the two is used. Both are checked like any other catalog:
//!   signature, schema version, app version, consistency.
//! * A kept copy that is missing, damaged or meant for a newer app is not an
//!   error. The built-in catalog is used and a note says why.
//! * The app is never locked out by its own record. If the record names a
//!   higher sequence number than the best catalog at hand (the copy is gone
//!   and the built-in catalog is older), that catalog is still used and
//!   [`StartCatalog::older_than_accepted`] is set. The record keeps its
//!   number, so a catalog that arrives later must still be at least that new.
//!
//! The last point does not weaken the protection against old catalogs. That
//! protection is against catalogs that arrive from outside. The built-in
//! catalog is part of the app, and whoever can remove the kept copy from the
//! data directory can remove the record next to it just as well.

use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::accept::{accept_with, AcceptError};
use super::state::{load_sequence, store_sequence, StateError, STATE_FILE_NAME};
use super::verify::{verify_catalog, CatalogError, VerifiedCatalog, VerifyPolicy};

/// File name of the kept copy inside the Deck16 data directory.
pub const STORED_CATALOG_FILE_NAME: &str = "catalog.signed.json";

/// The signed catalog that is built into this app: the newest file in
/// `catalog/signed/` at build time.
pub fn bundled_catalog() -> &'static [u8] {
    include_bytes!(env!("DECK16_BUNDLED_CATALOG"))
}

/// Where a catalog came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CatalogSource {
    /// Built into the app.
    Bundled,
    /// The copy kept in the data directory.
    Stored,
}

impl CatalogSource {
    pub fn as_str(self) -> &'static str {
        match self {
            CatalogSource::Bundled => "bundled",
            CatalogSource::Stored => "stored",
        }
    }
}

/// Something worth knowing about how the catalog was chosen. None of these
/// stops the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartNoteKind {
    /// The record of the last accepted catalog cannot be read. Catalogs that
    /// arrive later are refused until it is repaired.
    RecordUnusable,
    /// The record could not be brought up to the catalog now in use.
    RecordNotUpdated,
    /// The kept copy exists but cannot be read.
    StoredCopyUnreadable,
    /// The kept copy did not pass the checks.
    StoredCopyRejected,
    /// The catalog in use is older than one accepted earlier.
    OlderThanAccepted,
}

stable_codes! {
    /// Stable identifier of the note.
    StartNoteKind {
        StartNoteKind::RecordUnusable => "record-unusable",
        StartNoteKind::RecordNotUpdated => "record-not-updated",
        StartNoteKind::StoredCopyUnreadable => "stored-copy-unreadable",
        StartNoteKind::StoredCopyRejected => "stored-copy-rejected",
        StartNoteKind::OlderThanAccepted => "older-than-accepted",
    }
}

/// One note about the start, in the same shape as an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartNote {
    /// Stable identifier, one of [`StartNoteKind::CODES`].
    pub code: StartNoteKind,
    /// The code of the error behind it, where there is one (`bad-signature`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<&'static str>,
    /// English description for logs and the command line.
    pub message: String,
}

/// The catalog the app starts with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartCatalog {
    #[serde(flatten)]
    pub verified: VerifiedCatalog,
    pub source: CatalogSource,
    /// The sequence number on record before this start. `None` if the record
    /// could not be read.
    pub last_accepted_sequence: Option<u64>,
    /// The catalog in use is older than the one on record.
    pub older_than_accepted: bool,
    pub notes: Vec<StartNote>,
}

/// No catalog could be used at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartError {
    /// The built-in catalog did not pass the checks and there is no usable
    /// copy either. With a correctly built app this cannot happen.
    #[error("the catalog built into this app cannot be used ({}) and there is no usable copy of a newer one", .bundled)]
    NoUsableCatalog {
        bundled: CatalogError,
        notes: Vec<StartNote>,
    },
}

stable_codes! {
    /// Stable identifier of the failure.
    StartError {
        StartError::NoUsableCatalog { .. } => "no-usable-catalog",
    }
}

/// The catalog files of one data directory.
#[derive(Debug, Clone)]
pub struct CatalogStore {
    directory: PathBuf,
}

impl CatalogStore {
    /// The store inside `data_directory`. Nothing is created until a catalog
    /// is accepted.
    pub fn new(data_directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: data_directory.into(),
        }
    }

    /// The record of the last accepted sequence number.
    pub fn state_file(&self) -> PathBuf {
        self.directory.join(STATE_FILE_NAME)
    }

    /// The kept copy of the last accepted catalog.
    pub fn stored_file(&self) -> PathBuf {
        self.directory.join(STORED_CATALOG_FILE_NAME)
    }

    /// The catalog to start the app with: the newer of `bundled` and the
    /// kept copy. Brings the record up to it.
    pub fn load_at_start(&self, bundled: &[u8]) -> Result<StartCatalog, StartError> {
        self.choose(bundled, true)
    }

    /// What [`load_at_start`](Self::load_at_start) would return, without
    /// writing anything. For reports and tools.
    pub fn look(&self, bundled: &[u8]) -> Result<StartCatalog, StartError> {
        self.choose(bundled, false)
    }

    /// Checks a catalog that arrived from outside against the record, keeps
    /// a copy of it and records its sequence number, in that order: a crash
    /// in between leaves a copy that is newer than the record, which the
    /// next start puts right.
    pub fn accept(&self, envelope_bytes: &[u8]) -> Result<VerifiedCatalog, AcceptError> {
        accept_with(envelope_bytes, &self.state_file(), |_| {
            replace_file(&self.stored_file(), envelope_bytes)
        })
    }

    fn choose(&self, bundled: &[u8], record: bool) -> Result<StartCatalog, StartError> {
        let mut notes = Vec::new();
        let state_file = self.state_file();

        let last_accepted = match load_sequence(&state_file) {
            Ok(sequence) => Some(sequence),
            Err(error) => {
                notes.push(StartNote {
                    code: StartNoteKind::RecordUnusable,
                    cause: Some(error.code()),
                    message: error.to_string(),
                });
                None
            }
        };

        // Which of the two is newer is decided here, so both are checked
        // without a lower bound for the sequence number.
        let policy = VerifyPolicy::for_this_build(0);
        let stored = self.read_stored(&policy, &mut notes);
        let chosen = match (verify_catalog(bundled, &policy), stored) {
            (Ok(bundled), Some(stored)) if stored.catalog.sequence > bundled.catalog.sequence => {
                (stored, CatalogSource::Stored)
            }
            (Ok(bundled), _) => (bundled, CatalogSource::Bundled),
            (Err(_), Some(stored)) => (stored, CatalogSource::Stored),
            (Err(bundled), None) => return Err(StartError::NoUsableCatalog { bundled, notes }),
        };
        let (verified, source) = chosen;
        let sequence = verified.catalog.sequence;

        let older_than_accepted = last_accepted.is_some_and(|seen| sequence < seen);
        if let Some(seen) = last_accepted.filter(|seen| sequence < *seen) {
            notes.push(StartNote {
                code: StartNoteKind::OlderThanAccepted,
                cause: None,
                message: format!(
                    "the catalog in use has sequence {sequence}, but sequence {seen} was accepted \
                     earlier and its copy is not available"
                ),
            });
        }
        if record && last_accepted.is_some_and(|seen| sequence > seen) {
            if let Err(error) = store_sequence(&state_file, sequence) {
                notes.push(StartNote {
                    code: StartNoteKind::RecordNotUpdated,
                    cause: Some(error.code()),
                    message: error.to_string(),
                });
            }
        }

        Ok(StartCatalog {
            verified,
            source,
            last_accepted_sequence: last_accepted,
            older_than_accepted,
            notes,
        })
    }

    /// The kept copy, if there is one and it passes the checks.
    fn read_stored(
        &self,
        policy: &VerifyPolicy,
        notes: &mut Vec<StartNote>,
    ) -> Option<VerifiedCatalog> {
        let path = self.stored_file();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => {
                notes.push(StartNote {
                    code: StartNoteKind::StoredCopyUnreadable,
                    cause: None,
                    message: format!("cannot read {}: {error}", path.display()),
                });
                return None;
            }
        };
        match verify_catalog(&bytes, policy) {
            Ok(verified) => Some(verified),
            Err(error) => {
                notes.push(StartNote {
                    code: StartNoteKind::StoredCopyRejected,
                    cause: Some(error.code()),
                    message: format!("the kept copy {} was not used: {error}", path.display()),
                });
                None
            }
        }
    }
}

/// Writes `bytes` to `path` in one step, so that a crash cannot leave half
/// a file.
fn replace_file(path: &Path, bytes: &[u8]) -> Result<(), StateError> {
    let write_error = |source| StateError::Write {
        path: path.to_owned(),
        source,
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(write_error)?;
    }
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, bytes).map_err(write_error)?;
    crate::patient::rename(&temporary, path).map_err(write_error)
}
