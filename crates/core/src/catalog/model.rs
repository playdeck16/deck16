// SPDX-License-Identifier: GPL-3.0-only

//! The catalog data model (schema version 1).
//!
//! The catalog is data, not code: everything Deck16 knows about a game (where
//! to download it, how to check it, where it lives on each system, which
//! languages and defaults it has) comes from here.
//!
//! # Names in the catalog
//!
//! The catalog carries no wording for the interface. Things the interface has
//! to name are identified by keys it translates itself: language tags,
//! preset ids, reason keys such as `windows-only`.
//!
//! The `name` fields that do exist (`Game::name`, `Game::edition`,
//! `Game::maintainer`, `GameVersion::name`, `DataPackage::name`,
//! `Terms::name`) are proper names of products, versions and documents.
//! They are the same in every language and are shown as they are.
//!
//! Compatibility rules for schema version 1:
//!
//! * Unknown JSON fields are ignored, so fields can be added without breaking
//!   older apps.
//! * Enums carry an `Unknown` fallback. An entry with a value an older app does
//!   not know is skipped by that app instead of making the whole catalog fail.
//! * Anything an older app would misread needs a higher `min_app_version` or a
//!   new `schema_version`; both make older apps reject the catalog cleanly.

use crate::platform::{Arch, Os, PerOs};
use serde::{Deserialize, Serialize};

/// The schema version this build reads.
pub const SCHEMA_VERSION: u32 = 1;

/// The three header fields every catalog carries, in every schema version.
/// They are read before anything else so that a catalog this build cannot
/// understand is rejected for the right reason.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CatalogHeader {
    pub schema_version: u32,
    pub sequence: u64,
    pub min_app_version: String,
}

/// A complete catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    /// Layout version of this document.
    pub schema_version: u32,
    /// Counts up with every published catalog. An app never accepts a catalog
    /// with a lower number than the last one it accepted.
    pub sequence: u64,
    /// Publication date (`YYYY-MM-DD`), for display only.
    pub published: String,
    /// The oldest app version that may use this catalog.
    pub min_app_version: String,
    pub games: Vec<Game>,
}

impl Catalog {
    pub fn game(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|g| g.id == id)
    }
}

/// How the maintainers of a patch line classify it themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stability {
    Stable,
    /// Shown with a "Testing" label, never presented as stable.
    Testing,
    #[serde(other)]
    Unknown,
}

/// One game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    /// Stable identifier, lower case (`ut99`).
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    /// Who maintains the patches (`OldUnreal`).
    pub maintainer: String,
    pub stability: Stability,
    /// Availability per system. Unsupported systems are shown greyed out.
    pub platforms: PerOs<PlatformSupport>,
    /// Terms the user confirms once before the first installation.
    pub terms: Terms,
    /// The version Deck16 installs by default. Chosen by us after testing,
    /// never derived from "latest release".
    pub recommended_version: String,
    pub versions: Vec<GameVersion>,
    /// Game data packages (disc images and add-ons).
    pub data: Vec<DataPackage>,
    /// Where the game lives on each system. `null` where unsupported.
    pub install: PerOs<Option<InstallLayout>>,
    /// First-start defaults per system. `null` where unsupported.
    pub defaults: PerOs<Option<Defaults>>,
    pub languages: Vec<Language>,
    #[serde(default)]
    pub graphics_presets: Vec<GraphicsPreset>,
    #[serde(default)]
    pub images: Images,
}

impl Game {
    pub fn version(&self, id: &str) -> Option<&GameVersion> {
        self.versions.iter().find(|v| v.id == id)
    }

    /// The version named by `recommended_version`.
    pub fn recommended(&self) -> Option<&GameVersion> {
        self.version(&self.recommended_version)
    }

    pub fn is_supported_on(&self, os: Os) -> bool {
        self.platforms.get(os).is_some_and(|p| p.supported)
    }
}

/// Whether a game exists for a system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformSupport {
    pub supported: bool,
    /// Why not, as a short key the interface translates (`windows-only`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Terms of use that apply to a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terms {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VersionKind {
    Final,
    ReleaseCandidate,
    Preview,
    #[serde(other)]
    Unknown,
}

/// One patch version of a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameVersion {
    pub id: String,
    pub name: String,
    pub kind: VersionKind,
    /// Release date (`YYYY-MM-DD`).
    pub released: String,
    /// Page a person can open to read about this release.
    pub release_page: String,
    /// Systems on which we installed and started this version ourselves.
    #[serde(default)]
    pub tested_on: Vec<Os>,
    pub builds: Vec<Build>,
}

impl GameVersion {
    /// The build to use on a system and architecture, if there is one.
    /// A build made for the architecture wins over one that only runs there
    /// through the system's emulation.
    pub fn build_for(&self, os: Os, arch: Arch) -> Option<BuildMatch<'_>> {
        if os == Os::Unknown || arch == Arch::Unknown {
            return None;
        }
        let on_os = || self.builds.iter().filter(move |b| b.os == os);
        on_os()
            .find(|b| b.arch.contains(&arch))
            .map(|build| BuildMatch {
                build,
                emulated: false,
            })
            .or_else(|| {
                on_os()
                    .find(|b| b.also_runs_on.contains(&arch))
                    .map(|build| BuildMatch {
                        build,
                        emulated: true,
                    })
            })
    }

    pub fn is_tested_on(&self, os: Os) -> bool {
        os != Os::Unknown && self.tested_on.contains(&os)
    }
}

/// The build chosen for a machine by [`GameVersion::build_for`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildMatch<'a> {
    pub build: &'a Build,
    /// The build is for another architecture and runs through the system's
    /// built-in emulation (for example a 32-bit Windows build on 64-bit Windows).
    pub emulated: bool,
}

/// A downloadable patch build for one system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
    pub os: Os,
    /// Architectures the binaries are built for.
    pub arch: Vec<Arch>,
    /// Further architectures the build runs on through the system's built-in
    /// emulation. Used only when no build for the architecture exists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_runs_on: Vec<Arch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_os_version: Option<String>,
    pub file: RemoteFile,
    /// Start file, relative to the install directory.
    pub executable: String,
    /// The UCC command line tool, relative to the install directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ucc: Option<String>,
    #[serde(default)]
    pub launch_args: Vec<String>,
    /// macOS only: the signature the downloaded app must carry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_signature: Option<CodeSignature>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveFormat {
    #[serde(rename = "dmg")]
    Dmg,
    #[serde(rename = "zip")]
    Zip,
    #[serde(rename = "tar.bz2")]
    TarBz2,
    #[serde(rename = "iso")]
    Iso,
    #[serde(rename = "7z")]
    SevenZip,
    #[serde(other, rename = "unknown")]
    Unknown,
}

/// A file Deck16 downloads, with everything needed to check it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFile {
    pub name: String,
    pub url: String,
    /// Size in bytes.
    pub size: u64,
    /// SHA-256, 64 lower-case hex digits.
    pub sha256: String,
    pub format: ArchiveFormat,
}

/// Identity of a macOS app signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeSignature {
    /// Apple Developer Team ID.
    pub team_id: String,
    pub bundle_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DataRole {
    /// Needed before the game can start.
    Base,
    /// Can be added later; the installation works without it.
    Optional,
    #[serde(other)]
    Unknown,
}

/// A package of game data, identified by its exact content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataPackage {
    pub id: String,
    pub name: String,
    pub role: DataRole,
    pub file: FileIdentity,
    /// Places Deck16 may download the file from. Empty means there is no
    /// source we are allowed to use; the user can still supply the file.
    pub sources: Vec<DataSource>,
    /// The disc carries an installer of this kind, and the game is inside
    /// its archives. Missing if the files lie openly on the disc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installer: Option<DiscInstaller>,
    /// Which folders of the package are installed, and under which name.
    /// Everything else stays out. Several may go into the same folder; of
    /// two files with the same name, the one listed first wins.
    /// Empty means `Maps`, `Music`, `Sounds` and `Textures`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<DataFolder>,
    /// Paths inside the package that are not installed (glob patterns).
    /// Upper and lower case count as the same.
    #[serde(default)]
    pub exclude: Vec<String>,
}

/// The kind of installer on a disc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiscInstaller {
    /// Cabinets (`data1.cab`, `data1.hdr`), possibly over several folders.
    Installshield,
    #[serde(other)]
    Unknown,
}

/// A folder of a data package and where it goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataFolder {
    /// Path inside the package. Upper and lower case count as the same.
    pub from: String,
    /// Name of the folder in the game's data directory.
    pub to: String,
}

/// What a file must be, wherever it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileIdentity {
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub format: ArchiveFormat,
}

/// A download location whose use is publicly permitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSource {
    /// Shown to the user (`archive.org`).
    pub provider: String,
    pub url: String,
    /// Page describing the item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

/// Where a game is installed and keeps its files on one system.
///
/// Paths may use the placeholders listed in [`PATH_PLACEHOLDERS`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallLayout {
    /// Candidate install directories in order of preference; the first one
    /// that is writable without administrator rights is used.
    pub install_dirs: Vec<String>,
    /// Where the game keeps user data.
    pub data_dir: String,
    /// Where the game's ini files are.
    pub ini_dir: String,
    /// Where the game stores files downloaded from servers.
    pub cache_dir: String,
    pub ini_files: IniFiles,
}

/// Placeholders allowed in [`InstallLayout`] paths.
pub const PATH_PLACEHOLDERS: [&str; 5] = [
    "{home}",
    "{xdg_data_home}",
    "{local_app_data}",
    "{install_dir}",
    "{data_dir}",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IniFiles {
    /// Engine and game settings.
    pub game: String,
    /// Player settings and key bindings.
    pub user: String,
}

/// Values used on first start, so that the user is asked nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Defaults {
    /// Render device class as written to the ini.
    pub renderer: String,
    /// Language code, one of the game's `languages`.
    pub language: String,
    pub fullscreen: bool,
    /// `desktop` or `<width>x<height>`.
    pub resolution: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Language {
    /// Code the game uses (`int`, `det`).
    pub code: String,
    /// The language as a standard tag (`en`, `de`, `pt-BR`). The interface
    /// uses it to name the language in the user's own language and to match
    /// it with the system language. The catalog carries no display name.
    pub locale: String,
    /// Whether the translation counts as checked. Only verified languages are
    /// preselected from the system language.
    pub verified: bool,
}

/// A graphics preset. The settings themselves arrive with the graphics work;
/// the catalog already records where a preset has been tested.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphicsPreset {
    /// The key the interface names and translates (`classic`).
    pub id: String,
    /// A preset is only offered on systems listed here.
    #[serde(default)]
    pub tested_on: Vec<Os>,
}

impl GraphicsPreset {
    pub fn is_offered_on(&self, os: Os) -> bool {
        os != Os::Unknown && self.tested_on.contains(&os)
    }
}

/// Artwork for a game. Every image is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Images {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<Image>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster: Option<Image>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero: Option<Image>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<Image>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub url: String,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    /// Where the image comes from and who holds the rights.
    pub origin: String,
}
