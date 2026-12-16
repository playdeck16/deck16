// SPDX-License-Identifier: GPL-3.0-only

//! Accepting a catalog: one call that reads what was accepted before, checks
//! the new catalog against it and remembers the result.
//!
//! The order of the steps is what keeps an old catalog out, so it lives here
//! and not in each front end. The app uses [`CatalogStore::accept`]
//! (`super::store`), which also keeps a copy of the catalog;
//! [`accept_catalog`] only keeps the record.
//!
//! [`CatalogStore::accept`]: super::store::CatalogStore::accept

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
    accept_with(envelope_bytes, state_file, |_| Ok(()))
}

/// The steps of accepting a catalog in their fixed order. `keep` runs after
/// the catalog has passed every check and before its number is recorded; if
/// it fails, nothing is recorded.
pub(super) fn accept_with(
    envelope_bytes: &[u8],
    state_file: &Path,
    keep: impl FnOnce(&VerifiedCatalog) -> Result<(), StateError>,
) -> Result<VerifiedCatalog, AcceptError> {
    let seen = load_sequence(state_file)?;
    let verified = verify_catalog(envelope_bytes, &VerifyPolicy::for_this_build(seen))?;
    keep(&verified)?;
    store_sequence(state_file, verified.catalog.sequence)?;
    Ok(verified)
}
