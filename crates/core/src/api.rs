// SPDX-License-Identifier: GPL-3.0-only

//! The shapes in which results and errors leave the core.
//!
//! Every front end (the command line tool now, the app window later) talks to
//! the core through plain data that can be written as JSON. Nothing here says
//! how something is displayed.
//!
//! Two rules keep front ends replaceable:
//!
//! * Results are structs that implement `Serialize`. A front end may show any
//!   part of them in any layout.
//! * Errors become an [`ErrorInfo`]: a stable `code` to branch on and to
//!   translate, plus an English `message` for logs and for the command line.
//!   Codes are part of the interface and are not renamed once released.

use serde::Serialize;

use crate::catalog::state::StateError;
use crate::catalog::{
    trusted_catalog_keys, AcceptError, CatalogError, StartError, StartNoteKind, UnavailableReason,
    SCHEMA_VERSION,
};
use crate::disc::DiscError;
use crate::extract::{ExtractError, SkipReason};
use crate::install::InstallError;
use crate::log::LogError;
use crate::mods::ModError;
use crate::paths::PathError;
use crate::platform::{Arch, Os};
use crate::play::PlayError;
use crate::remove::RemoveError;
use crate::servers::ServerError;
use crate::settings::SettingsError;
use crate::versions::VersionError;
use crate::web::WebError;

/// An error in the form every front end receives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorInfo {
    /// Stable identifier such as `rollback` or `unsafe-path`.
    pub code: &'static str,
    /// English description for logs and the command line. Front ends with
    /// translations show their own text for `code` instead.
    pub message: String,
    /// Individual findings, where an error consists of several
    /// (the consistency problems of a catalog).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
}

impl From<&CatalogError> for ErrorInfo {
    fn from(error: &CatalogError) -> Self {
        let details = match error {
            CatalogError::Invalid(problems) => problems.clone(),
            _ => Vec::new(),
        };
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details,
        }
    }
}

impl From<&AcceptError> for ErrorInfo {
    fn from(error: &AcceptError) -> Self {
        match error {
            AcceptError::Rejected(error) => error.into(),
            AcceptError::State(error) => error.into(),
        }
    }
}

impl From<&ExtractError> for ErrorInfo {
    fn from(error: &ExtractError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&PathError> for ErrorInfo {
    fn from(error: &PathError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&StateError> for ErrorInfo {
    fn from(error: &StateError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&StartError> for ErrorInfo {
    fn from(error: &StartError) -> Self {
        let StartError::NoUsableCatalog { bundled, notes } = error;
        let mut details = vec![format!("built-in catalog [{}]: {bundled}", bundled.code())];
        details.extend(
            notes
                .iter()
                .map(|note| format!("[{}] {}", note.code.code(), note.message)),
        );
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details,
        }
    }
}

impl From<&SettingsError> for ErrorInfo {
    fn from(error: &SettingsError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&LogError> for ErrorInfo {
    fn from(error: &LogError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&ModError> for ErrorInfo {
    fn from(error: &ModError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&InstallError> for ErrorInfo {
    fn from(error: &InstallError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&DiscError> for ErrorInfo {
    fn from(error: &DiscError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&PlayError> for ErrorInfo {
    fn from(error: &PlayError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&RemoveError> for ErrorInfo {
    fn from(error: &RemoveError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&VersionError> for ErrorInfo {
    fn from(error: &VersionError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

impl From<&ServerError> for ErrorInfo {
    fn from(error: &ServerError) -> Self {
        ErrorInfo {
            code: error.code(),
            message: error.to_string(),
            details: Vec::new(),
        }
    }
}

/// Every stable code the core can hand to a front end, by kind.
///
/// A front end that translates codes checks its translations against these
/// lists: a code without a text is then a failing test, not a blank spot on
/// the screen. The lists are generated from the same tables as the codes
/// themselves, so they cannot be incomplete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CodeLists {
    /// Codes of [`ErrorInfo::code`].
    pub errors: Vec<&'static str>,
    /// Why a game cannot be used on a machine (`GameOverview::reason`).
    pub unavailable_reasons: Vec<&'static str>,
    /// Notes about how the catalog was chosen at start (`StartNote::code`).
    pub start_notes: Vec<&'static str>,
    /// Why an entry was skipped while unpacking (`SkippedEntry::reason`).
    pub skip_reasons: Vec<&'static str>,
}

/// The codes of this build. Each list is sorted and has no duplicates.
pub fn code_lists() -> CodeLists {
    let sorted = |lists: &[&[&'static str]]| {
        let mut codes: Vec<&'static str> = lists.concat();
        codes.sort_unstable();
        codes.dedup();
        codes
    };
    CodeLists {
        errors: sorted(&ERROR_CODE_LISTS),
        unavailable_reasons: sorted(&[UnavailableReason::CODES]),
        start_notes: sorted(&[StartNoteKind::CODES]),
        skip_reasons: sorted(&[SkipReason::CODES]),
    }
}

/// The code lists of every error type that becomes an [`ErrorInfo`].
const ERROR_CODE_LISTS: [&[&str]; 15] = [
    RemoveError::CODES,
    VersionError::CODES,
    CatalogError::CODES,
    StateError::CODES,
    StartError::CODES,
    ExtractError::CODES,
    PathError::CODES,
    SettingsError::CODES,
    LogError::CODES,
    InstallError::CODES,
    ModError::CODES,
    DiscError::CODES,
    PlayError::CODES,
    ServerError::CODES,
    WebError::CODES,
];

/// A key this build accepts catalog signatures from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyInfo {
    pub name: &'static str,
    pub key_id: String,
}

/// What this build is and what it trusts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildInfo {
    /// The app's identifier in reverse domain form ([`crate::APP_ID`]).
    pub app_id: &'static str,
    pub app_version: &'static str,
    /// See [`crate::TEST_BUILD`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test_build: Option<&'static str>,
    pub os: Os,
    pub arch: Arch,
    /// `debug` or `release`. Only debug builds accept the test key.
    pub profile: &'static str,
    pub accepts_test_key: bool,
    pub trusted_keys: Vec<KeyInfo>,
    /// The catalog schema version this build reads.
    pub schema_version: u32,
    pub libarchive: String,
    pub unshield: &'static str,
}

/// Describes the running build.
pub fn build_info() -> BuildInfo {
    BuildInfo {
        app_id: crate::APP_ID,
        app_version: crate::APP_VERSION,
        test_build: crate::TEST_BUILD,
        os: Os::current(),
        arch: Arch::current(),
        profile: if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        accepts_test_key: crate::catalog::test_key_trusted(),
        trusted_keys: trusted_catalog_keys()
            .iter()
            .map(|key| KeyInfo {
                name: key.name,
                key_id: key.key_id(),
            })
            .collect(),
        schema_version: SCHEMA_VERSION,
        libarchive: crate::extract::libarchive_version(),
        unshield: crate::extract::unshield_version(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_keep_their_code_and_details() {
        let info = ErrorInfo::from(&CatalogError::Invalid(vec![
            "first".to_owned(),
            "second".to_owned(),
        ]));
        assert_eq!(info.code, "invalid-content");
        assert_eq!(info.details, ["first", "second"]);

        let info = ErrorInfo::from(&CatalogError::Rollback { found: 1, seen: 2 });
        assert_eq!(info.code, "rollback");
        assert!(info.details.is_empty());
        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(json["code"], "rollback");
        assert!(json.get("details").is_none());
    }

    #[test]
    fn no_code_means_two_things() {
        // An interface looks a code up in one table per kind. Two errors
        // with the same code would have to share one text.
        let total: usize = ERROR_CODE_LISTS.iter().map(|list| list.len()).sum();
        let lists = code_lists();
        assert_eq!(lists.errors.len(), total, "two errors share a code");
        for list in [
            &lists.errors,
            &lists.unavailable_reasons,
            &lists.start_notes,
            &lists.skip_reasons,
        ] {
            assert!(!list.is_empty());
            for code in list {
                assert!(
                    code.starts_with(|c: char| c.is_ascii_lowercase())
                        && code
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                    "{code} is not a lower-case key"
                );
            }
        }
    }

    #[test]
    fn codes_are_written_the_same_way_in_json() {
        // Types that are serialised directly must give the code that
        // `code()` gives, or the lists would not match what arrives.
        fn check<T: Serialize>(value: T, code: &str) {
            assert_eq!(serde_json::to_value(value).unwrap(), code);
        }
        for (reason, code) in [
            (UnavailableReason::WindowsOnly, "windows-only"),
            (UnavailableReason::NotOffered, "not-offered"),
            (
                UnavailableReason::NoBuildForThisProcessor,
                "no-build-for-this-processor",
            ),
            (UnavailableReason::UnsupportedSystem, "unsupported-system"),
        ] {
            assert_eq!(reason.code(), code);
            check(reason, code);
        }
        assert_eq!(UnavailableReason::CODES.len(), 4);
        for (note, code) in [
            (StartNoteKind::RecordUnusable, "record-unusable"),
            (StartNoteKind::RecordNotUpdated, "record-not-updated"),
            (
                StartNoteKind::StoredCopyUnreadable,
                "stored-copy-unreadable",
            ),
            (StartNoteKind::StoredCopyRejected, "stored-copy-rejected"),
            (StartNoteKind::OlderThanAccepted, "older-than-accepted"),
        ] {
            assert_eq!(note.code(), code);
            check(note, code);
        }
        assert_eq!(StartNoteKind::CODES.len(), 5);
    }

    #[test]
    fn build_info_matches_the_profile() {
        let info = build_info();
        assert_eq!(info.app_id, "io.github.playdeck16.Deck16");
        assert_eq!(info.accepts_test_key, cfg!(debug_assertions));
        assert_eq!(
            info.trusted_keys
                .iter()
                .any(|k| k.key_id == crate::catalog::keys::TEST_CATALOG_KEY_ID),
            cfg!(debug_assertions)
        );
        assert!(info.libarchive.starts_with("libarchive 3."));
        assert!(!info.unshield.is_empty());
    }
}
