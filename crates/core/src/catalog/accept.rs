// SPDX-License-Identifier: GPL-3.0-only

//! Accepting a catalog the way the app does: one call that reads what was
//! accepted before, checks the new catalog against it and remembers the
//! result.
//!
//! Front ends call [`accept_catalog`] and nothing else. The order of the
//! three steps is what keeps an old catalog out, so it lives here and not in
//! each front end.

use std::path::Path;

use super::state::{load_sequence, store_sequence, StateError};
use super::verify::{verify_catalog, CatalogError, VerifiedCatalog, VerifyPolicy};

/// Why a catalog was not accepted.
#[derive(Debug, thiserror::Error)]
pub enum AcceptError {
    /// The catalog itself was refused. Nothing was stored.
    #[error(transparent)]
    Rejected(#[from] CatalogError),
    /// The record of what was accepted before could not be read or written.
    /// The catalog counts as not accepted: without that record an old catalog
    /// could not be told from a new one.
    #[error(transparent)]
    State(#[from] StateError),
}

impl AcceptError {
    /// Stable identifier of the failure.
    pub fn code(&self) -> &'static str {
        match self {
            AcceptError::Rejected(error) => error.code(),
            AcceptError::State(error) => error.code(),
        }
    }

    /// Whether the catalog was refused, as opposed to the record failing.
    pub fn is_rejection(&self) -> bool {
        matches!(self, AcceptError::Rejected(_))
    }
}

/// Checks a signed catalog against the sequence number recorded in
/// `state_file` and, if it passes, records its sequence number there.
///
/// A missing state file means "nothing accepted yet". A damaged or
/// unreadable one is an error and the catalog is not accepted.
pub fn accept_catalog(
    envelope_bytes: &[u8],
    state_file: &Path,
) -> Result<VerifiedCatalog, AcceptError> {
    let seen = load_sequence(state_file)?;
    let verified = verify_catalog(envelope_bytes, &VerifyPolicy::for_this_build(seen))?;
    store_sequence(state_file, verified.catalog.sequence)?;
    Ok(verified)
}
