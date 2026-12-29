// SPDX-License-Identifier: GPL-3.0-only

//! What the catalog means for one machine: which games can be used there,
//! with which build, and if not, why not.
//!
//! This is a decision, so it is made here and not in a front end. A front
//! end shows the result; it never looks at `platforms` or `builds` itself.

use serde::Serialize;

use super::model::{Catalog, DataRole, Game, Stability};
use crate::platform::{Arch, Os};

/// Why a game cannot be used on a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnavailableReason {
    /// The catalog says the game exists for Windows only.
    WindowsOnly,
    /// The catalog says the game is not offered for this system and gives a
    /// reason this build does not know (a newer catalog). The catalog's own
    /// key is in [`GameOverview::catalog_reason`].
    NotOffered,
    /// The game is offered for this system, but there is no build for this
    /// machine's processor.
    NoBuildForThisProcessor,
    /// Deck16 does not know this system or processor.
    UnsupportedSystem,
}

stable_codes! {
    /// Stable identifier of the reason.
    UnavailableReason {
        UnavailableReason::WindowsOnly => "windows-only",
        UnavailableReason::NotOffered => "not-offered",
        UnavailableReason::NoBuildForThisProcessor => "no-build-for-this-processor",
        UnavailableReason::UnsupportedSystem => "unsupported-system",
    }
}

impl UnavailableReason {
    /// The reason behind a key from the catalog's `platforms` entry.
    fn from_catalog_key(key: &str) -> Self {
        match key {
            "windows-only" => UnavailableReason::WindowsOnly,
            _ => UnavailableReason::NotOffered,
        }
    }
}

/// Whether the catalog offers a game for a system at all, whatever the
/// machine. For the row of system names next to a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SystemOverview {
    pub os: Os,
    pub offered: bool,
}

/// The build a machine would get.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildOverview {
    /// Id of the recommended version (`469e`).
    pub version: String,
    /// Its proper name.
    pub version_name: String,
    pub released: String,
    /// File name and size of the download.
    pub file: String,
    pub size: u64,
    /// The build is for another processor and runs through the system's
    /// built-in emulation.
    pub emulated: bool,
    /// We installed and started this version on this system ourselves.
    pub tested: bool,
    /// The oldest system version the build runs on, as the catalog gives it.
    /// Not compared with the running system here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_os_version: Option<String>,
}

/// One game, as it stands for one machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameOverview {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    pub maintainer: String,
    pub stability: Stability,
    pub available: bool,
    /// Set exactly when `available` is false.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<UnavailableReason>,
    /// The catalog's own reason key, where the catalog gave one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_reason: Option<String>,
    /// Set exactly when `available` is true.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<BuildOverview>,
    /// There is no place Deck16 may fetch the original game from; the user
    /// brings an own copy.
    pub own_disc: bool,
    pub systems: Vec<SystemOverview>,
}

/// All games of a catalog for one machine, in catalog order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MachineOverview {
    pub os: Os,
    pub arch: Arch,
    pub games: Vec<GameOverview>,
}

/// The games of `catalog` as they stand for a machine with `os` and `arch`.
pub fn overview(catalog: &Catalog, os: Os, arch: Arch) -> MachineOverview {
    MachineOverview {
        os,
        arch,
        games: catalog
            .games
            .iter()
            .map(|game| game_overview(game, os, arch))
            .collect(),
    }
}

/// [`overview`] for the machine this runs on.
pub fn overview_for_this_machine(catalog: &Catalog) -> MachineOverview {
    overview(catalog, Os::current(), Arch::current())
}

fn game_overview(game: &Game, os: Os, arch: Arch) -> GameOverview {
    let mut catalog_reason = None;
    let mut build = None;

    let reason = if os == Os::Unknown || arch == Arch::Unknown {
        Some(UnavailableReason::UnsupportedSystem)
    } else if !game.is_supported_on(os) {
        catalog_reason = game.platforms.get(os).and_then(|p| p.reason.clone());
        Some(
            catalog_reason
                .as_deref()
                .map_or(UnavailableReason::NotOffered, |key| {
                    UnavailableReason::from_catalog_key(key)
                }),
        )
    } else {
        // A catalog that passed the checks always has its recommended version.
        let found = game
            .recommended()
            .and_then(|version| Some((version, version.build_for(os, arch)?)));
        match found {
            Some((version, chosen)) => {
                build = Some(BuildOverview {
                    version: version.id.clone(),
                    version_name: version.name.clone(),
                    released: version.released.clone(),
                    file: chosen.build.file.name.clone(),
                    size: chosen.build.file.size,
                    emulated: chosen.emulated,
                    tested: version.is_tested_on(os) || tried_since(&version.id, os),
                    min_os_version: chosen.build.min_os_version.clone(),
                });
                None
            }
            None => Some(UnavailableReason::NoBuildForThisProcessor),
        }
    };

    GameOverview {
        id: game.id.clone(),
        name: game.name.clone(),
        edition: game.edition.clone(),
        maintainer: game.maintainer.clone(),
        stability: game.stability,
        available: reason.is_none(),
        reason,
        catalog_reason,
        build,
        own_disc: game
            .data
            .iter()
            .any(|data| data.role == DataRole::Base && data.sources.is_empty()),
        systems: Os::ALL
            .into_iter()
            .map(|system| SystemOverview {
                os: system,
                offered: game.is_supported_on(system),
            })
            .collect(),
    }
}

/// Versions run by hand on a system after the catalogue was signed.
fn tried_since(version: &str, os: Os) -> bool {
    matches!(os, Os::Windows | Os::Linux) && ["469e", "227k-15", "3374-rc3"].contains(&version)
}
