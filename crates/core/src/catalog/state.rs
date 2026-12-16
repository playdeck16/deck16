// SPDX-License-Identifier: GPL-3.0-only

//! Remembers the highest catalog sequence number the app has accepted, so that
//! an older catalog can never be played back to it later.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// File name of the state inside the Deck16 data directory.
pub const STATE_FILE_NAME: &str = "catalog-state.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StateFile {
    catalog_sequence: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    /// A damaged file is an error, not "nothing seen yet": treating it as zero
    /// would let an old catalog back in.
    #[error("{path} is damaged: {message}")]
    Damaged { path: PathBuf, message: String },
}

impl StateError {
    /// Stable identifier of the failure.
    pub fn code(&self) -> &'static str {
        match self {
            StateError::Read { .. } => "state-unreadable",
            StateError::Write { .. } => "state-not-writable",
            StateError::Damaged { .. } => "state-damaged",
        }
    }
}

/// The last accepted sequence number, or 0 if nothing has been accepted yet.
pub fn load_sequence(path: &Path) -> Result<u64, StateError> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<StateFile>(&bytes)
            .map(|s| s.catalog_sequence)
            .map_err(|e| StateError::Damaged {
                path: path.to_owned(),
                message: e.to_string(),
            }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(source) => Err(StateError::Read {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Records `sequence` as accepted. The stored number never goes down.
/// The file is replaced in one step so that a crash cannot leave it half written.
pub fn store_sequence(path: &Path, sequence: u64) -> Result<u64, StateError> {
    let current = load_sequence(path)?;
    let next = current.max(sequence);
    if next == current && path.exists() {
        return Ok(current);
    }
    let write_error = |source| StateError::Write {
        path: path.to_owned(),
        source,
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(write_error)?;
    }
    let mut text = serde_json::to_string_pretty(&StateFile {
        catalog_sequence: next,
    })
    .expect("state serialises");
    text.push('\n');
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text).map_err(write_error)?;
    fs::rename(&temporary, path).map_err(write_error)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_means_nothing_seen() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_sequence(&dir.path().join(STATE_FILE_NAME)).unwrap(), 0);
    }

    #[test]
    fn sequence_is_stored_and_never_decreases() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join(STATE_FILE_NAME);
        assert_eq!(store_sequence(&path, 5).unwrap(), 5);
        assert_eq!(load_sequence(&path).unwrap(), 5);
        assert_eq!(store_sequence(&path, 3).unwrap(), 5);
        assert_eq!(load_sequence(&path).unwrap(), 5);
        assert_eq!(store_sequence(&path, 9).unwrap(), 9);
        assert_eq!(load_sequence(&path).unwrap(), 9);
    }

    #[test]
    fn damaged_file_is_an_error_not_zero() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STATE_FILE_NAME);
        fs::write(&path, "{ not json").unwrap();
        assert!(matches!(
            load_sequence(&path),
            Err(StateError::Damaged { .. })
        ));
        assert!(store_sequence(&path, 1).is_err());
    }
}
