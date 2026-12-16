//! The signed game catalog.
//!
//! A catalog travels as a *signed envelope* (see [`envelope`]): one JSON file
//! holding the catalog document and one or more Ed25519 signatures over
//! exactly those bytes. [`verify_catalog`] is the only way to turn such a file
//! into a [`Catalog`]; it rejects anything tampered with, older than what the
//! app has already seen, or too new for this build.

pub mod envelope;
pub mod keys;
pub mod model;
pub mod state;
mod validate;
mod verify;

pub use envelope::{sign_payload, SignedEnvelope, CONTENT_TYPE_CATALOG, ENVELOPE_FORMAT};
pub use keys::{key_id, test_key_trusted, trusted_catalog_keys, TrustedKey};
pub use model::*;
pub use validate::validate;
pub use verify::{verify_catalog, CatalogError, VerifiedCatalog, VerifyPolicy, MAX_ENVELOPE_BYTES};
