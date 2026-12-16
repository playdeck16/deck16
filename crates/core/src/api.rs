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
use crate::catalog::{trusted_catalog_keys, AcceptError, CatalogError, SCHEMA_VERSION};
use crate::extract::ExtractError;
use crate::paths::PathError;
use crate::platform::{Arch, Os};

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

/// A key this build accepts catalog signatures from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyInfo {
    pub name: &'static str,
    pub key_id: String,
}

/// What this build is and what it trusts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildInfo {
    pub app_version: &'static str,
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
        app_version: crate::APP_VERSION,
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
    fn build_info_matches_the_profile() {
        let info = build_info();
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
