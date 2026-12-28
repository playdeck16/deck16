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
//! * [`disc`]: games that the setup on their own disc installs.
//! * [`drive`]: the real disc in the drive, and reading it.
//! * [`emulator`]: console titles, and what the files the user brings are.
//! * [`wine`]: games for Windows on a Mac.
//! * [`mods`]: maps, mutators and whole mods from the Unreal Archive, in a
//!   library of their own, switched on and off.
//! * [`settings`], [`log`], [`diagnostics`]: what the app remembers, what it
//!   writes down, and a report of its own state.
//! * [`art`]: pictures for an interface, read from a folder by name.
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

/// Gives a type its stable codes: the method `code()` and the list `CODES`,
/// both written from one table. The `match` has no catch-all arm, so a new
/// variant does not compile until it has a code, and the list cannot miss one.
macro_rules! stable_codes {
    ($(#[$attribute:meta])* $type:ty { $($pattern:pat => $code:literal,)+ }) => {
        impl $type {
            /// Every code this type can report.
            pub const CODES: &'static [&'static str] = &[$($code),+];

            $(#[$attribute])*
            pub fn code(&self) -> &'static str {
                match self {
                    $($pattern => $code,)+
                }
            }
        }
    };
}

pub mod api;
pub mod art;
pub mod card;
pub mod catalog;
pub mod cdkey;
pub mod classic;
pub mod controls;
pub mod demos;
pub mod diagnostics;
pub mod disc;
pub mod drive;
pub mod dropped;
pub mod early_pads;
pub mod emulator;
pub mod expert;
pub mod extract;
pub mod fine;
pub mod install;
pub mod known;
pub mod listed;
pub mod log;
pub mod measure;
pub mod mods;
pub mod music;
pub mod needs;
pub mod online;
pub mod patch;
pub mod patch_trial;
pub mod paths;
pub mod patient;
pub mod platform;
pub mod play;
mod profile;
pub mod quick;
pub mod ratings;
pub mod remove;
pub mod reports;
pub mod screen;
pub mod servers;
pub mod settings;
pub mod style;
pub mod tidy;
mod ut3_first;
pub mod ut4_menu;
mod ut4_sign_in;
pub mod vault;
pub mod versions;
pub mod web;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{card_asked_for, worked};
pub mod wine;
mod xmp_camera;

/// The identifier of the app wherever a system wants one in reverse domain
/// form: the Flatpak application id, the macOS bundle identifier, the
/// identifier of the app window. It names the project and no person, and
/// is not changed once a release is out, because systems file the app's data
/// and permissions under it.
pub const APP_ID: &str = "io.github.playdeck16.Deck16";

/// Version of this build of Deck16. Catalogs name the minimum version they need.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The number of a build that is only handed round to be tried. Several of
/// them have the same version.
pub const TEST_BUILD: Option<&str> = option_env!("DECK16_TEST");

/// Parsed [`APP_VERSION`].
pub fn app_version() -> semver::Version {
    semver::Version::parse(APP_VERSION).expect("CARGO_PKG_VERSION is a valid semantic version")
}
