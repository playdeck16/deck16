// SPDX-License-Identifier: GPL-3.0-only

//! Deck16 core library.
//!
//! Everything the launcher does without a window lives here, so that it can be
//! tested from the command line tool on every supported system:
//!
//! * [`catalog`]: the signed game catalog (format, signature check, rules for
//!   rejecting tampered, outdated or too-new catalogs).
//! * [`paths`]: where Deck16 keeps its own data on each system.
//! * [`extract`]: unpacking archives with libarchive and InstallShield
//!   cabinets with unshield.
//! * [`api`]: the shapes in which results and errors leave the core.
//!
//! # The core knows nothing about the interface
//!
//! The core answers questions ("is this catalog valid?", "which build fits
//! this machine?", "what was unpacked?") with plain data and never decides
//! how anything looks. It has no notion of windows, pages, navigation, colours
//! or wording for the user: errors carry a stable code that the interface
//! translates. Whatever sits on top (the command line tool today, the app
//! window later) can therefore be replaced completely without touching this
//! crate. `docs/architecture.md` has the rules.

pub mod api;
pub mod catalog;
pub mod extract;
pub mod paths;
pub mod platform;

/// Version of this build of Deck16. Catalogs name the minimum version they need.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Parsed [`APP_VERSION`].
pub fn app_version() -> semver::Version {
    semver::Version::parse(APP_VERSION).expect("CARGO_PKG_VERSION is a valid semantic version")
}
