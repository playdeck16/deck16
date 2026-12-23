// SPDX-License-Identifier: GPL-3.0-only

//! The signed game catalog.
//!
//! A catalog travels as a *signed envelope* (see [`envelope`]): one JSON file
//! holding the catalog document and one or more Ed25519 signatures over
//! exactly those bytes. [`verify_catalog`] is the only way to turn such a file
//! into a [`Catalog`]; it rejects anything tampered with, older than what the
//! app has already seen, or too new for this build.
//!
//! The app works through a [`CatalogStore`]: it picks the catalog to start
//! with (the one built into the app or a newer kept copy) and accepts
//! catalogs that arrive later, keeping the record of the last accepted one.
//! [`overview`] then says what each game means for one machine.
//! [`verify_catalog`] alone is for tools that must not leave a trace, such as
//! the signing tool.

mod accept;
pub mod envelope;
pub mod keys;
pub mod model;
mod overview;
pub mod state;
mod store;
mod validate;
mod verify;

pub use accept::{accept_catalog, AcceptError};
pub use envelope::{sign_payload, SignedEnvelope, CONTENT_TYPE_CATALOG, ENVELOPE_FORMAT};
pub use keys::{key_id, test_key_trusted, trusted_catalog_keys, TrustedKey};
pub use model::*;
pub use overview::{
    overview, overview_for_this_machine, BuildOverview, GameOverview, MachineOverview,
    SystemOverview, UnavailableReason,
};
pub use store::{
    bundled_catalog, CatalogSource, CatalogStore, StartCatalog, StartError, StartNote,
    StartNoteKind, STORED_CATALOG_FILE_NAME,
};
pub(crate) use validate::is_language_tag;
pub use validate::validate;
pub(crate) use verify::open_envelope;
pub use verify::{verify_catalog, CatalogError, VerifiedCatalog, VerifyPolicy, MAX_ENVELOPE_BYTES};
