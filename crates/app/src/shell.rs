// SPDX-License-Identifier: GPL-3.0-only

//! What the app window can ask for, without any window in sight.
//!
//! Everything here is a direct call into the core. The Tauri commands in
//! `lib.rs` only pass arguments and results through, so the tests of this
//! module cover what the interface gets.

use deck16_core::api::{build_info, BuildInfo, ErrorInfo};
use deck16_core::art::{Art, ArtLibrary};
use deck16_core::catalog::{overview_for_this_machine, CatalogStore, MachineOverview};
use deck16_core::diagnostics::{diagnostics, CatalogStatus, Diagnostics};
use deck16_core::log::{Level, Log};
use deck16_core::settings::{self, Settings};
use serde::Serialize;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::graphics;

/// Every page outside the app the interface can have opened, by name. The
/// interface sends the name and never an address.
const LINKS: &str = include_str!("../links.json");

/// Codes of the errors that come from this shell and not from the core.
pub const ERROR_CODES: [&str; 2] = ["link-not-opened", "unknown-link"];

/// Problems the interface may write into the log per run. A loop in the
/// interface must not flush everything else out of the log.
const MAX_REPORTED_PROBLEMS: u32 = 50;

/// What the interface needs to draw its first screen, in one answer.
#[derive(Debug, Serialize)]
pub struct Start {
    pub build: BuildInfo,
    pub catalog: CatalogStatus,
    pub machine: MachineOverview,
    pub settings: Settings,
    /// Why the stored settings are not in use, if they are not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings_problem: Option<ErrorInfo>,
    /// The names of all pictures that can be loaded.
    pub art: Vec<String>,
}

pub struct Shell {
    data_dir: PathBuf,
    built_in_catalog: Cow<'static, [u8]>,
    art: ArtLibrary,
    log: Log,
    reported: AtomicU32,
}

impl Shell {
    pub fn new(
        data_dir: PathBuf,
        built_in_catalog: Cow<'static, [u8]>,
        art_folders: Vec<PathBuf>,
    ) -> Self {
        Shell {
            log: Log::in_data_dir(&data_dir),
            art: ArtLibrary::new(art_folders),
            data_dir,
            built_in_catalog,
            reported: AtomicU32::new(0),
        }
    }

    pub fn start(&self) -> Result<Start, ErrorInfo> {
        let catalog = CatalogStore::new(&self.data_dir)
            .load_at_start(&self.built_in_catalog)
            .map_err(|error| self.logged("no-catalog", ErrorInfo::from(&error)))?;
        for note in &catalog.notes {
            self.write(Level::Warning, "catalog-note", &note.message);
        }
        let stored = settings::load_at_start(&self.data_dir);
        let settings_problem = stored
            .problem
            .map(|error| self.logged("settings-not-used", ErrorInfo::from(&error)));

        let start = Start {
            build: build_info(),
            machine: overview_for_this_machine(&catalog.verified.catalog),
            catalog: catalog.into(),
            settings: stored.settings,
            settings_problem,
            art: self.art.names(),
        };
        self.write(Level::Info, graphics::READY, deck16_core::APP_VERSION);
        Ok(start)
    }

    pub fn set_setting(&self, key: &str, value: Option<&str>) -> Result<Settings, ErrorInfo> {
        settings::set(&self.data_dir, key, value)
            .map_err(|error| self.logged("setting-not-saved", ErrorInfo::from(&error)))
    }

    pub fn diagnostics(&self) -> Diagnostics {
        diagnostics(&self.data_dir, &self.built_in_catalog)
    }

    pub fn art(&self, name: &str) -> Option<Art> {
        self.art.read(name)
    }

    pub fn report_problem(&self, message: &str) {
        if self.reported.fetch_add(1, Ordering::Relaxed) < MAX_REPORTED_PROBLEMS {
            self.write(Level::Error, "interface-problem", message);
        }
    }

    /// Opens a page from the fixed list with `open`, which gets the address.
    pub fn open_link(
        &self,
        name: &str,
        open: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Result<(), ErrorInfo> {
        let links = links();
        let address = links.get(name).ok_or_else(|| {
            self.logged(
                "link-refused",
                ErrorInfo {
                    code: "unknown-link",
                    message: format!("there is no link \"{name}\""),
                    details: Vec::new(),
                },
            )
        })?;
        open(address).map_err(|error| {
            self.logged(
                "link-not-opened",
                ErrorInfo {
                    code: "link-not-opened",
                    message: format!("cannot open {address} in the browser: {error}"),
                    details: Vec::new(),
                },
            )
        })
    }

    /// Writes to the log. The app goes on if that fails: a full disk is no
    /// reason not to start.
    pub fn write(&self, level: Level, event: &str, message: &str) {
        let _ = self.log.write(level, event, message);
    }

    fn logged(&self, event: &str, error: ErrorInfo) -> ErrorInfo {
        let message = format!("[{}] {}", error.code, error.message);
        self.write(Level::Error, event, &message);
        error
    }
}

pub fn links() -> BTreeMap<String, String> {
    serde_json::from_str(LINKS).expect("links.json is a list of names and addresses")
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck16_core::catalog::bundled_catalog;
    use std::fs;

    fn shell(dir: &tempfile::TempDir) -> Shell {
        Shell::new(
            dir.path().join("data"),
            Cow::Borrowed(bundled_catalog()),
            vec![dir.path().join("art")],
        )
    }

    #[test]
    fn the_first_answer_has_everything_for_the_first_screen() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("art/box")).unwrap();
        fs::write(dir.path().join("art/box/x.jpg"), b"x").unwrap();
        let start = shell(&dir).start().unwrap();
        assert!(start.machine.games.iter().any(|game| game.id == "ut99"));
        assert_eq!(start.art, ["box/x.jpg"]);
        assert!(start.settings_problem.is_none());

        let json = serde_json::to_value(&start).unwrap();
        for part in ["build", "catalog", "machine", "settings", "art"] {
            assert!(json.get(part).is_some(), "{part}");
        }
    }

    #[test]
    fn a_damaged_settings_file_does_not_stop_the_start() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("data")).unwrap();
        fs::write(dir.path().join("data/settings.json"), b"{").unwrap();
        let shell = shell(&dir);
        let start = shell.start().unwrap();
        assert_eq!(start.settings_problem.unwrap().code, "settings-damaged");
        // Changing a setting repairs the file.
        shell.set_setting("language", Some("de")).unwrap();
        let start = shell.start().unwrap();
        assert!(start.settings_problem.is_none());
        assert_eq!(start.settings.language.as_deref(), Some("de"));
    }

    #[test]
    fn a_catalog_that_fails_the_checks_is_an_error_with_a_code() {
        let dir = tempfile::tempdir().unwrap();
        let shell = Shell::new(dir.path().into(), Cow::Borrowed(b"{}"), Vec::new());
        assert_eq!(shell.start().unwrap_err().code, "no-usable-catalog");
    }

    #[test]
    fn settings_errors_reach_the_interface_as_codes() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell(&dir);
        assert_eq!(
            shell.set_setting("nonsense", Some("1")).unwrap_err().code,
            "unknown-setting"
        );
        assert_eq!(
            shell.set_setting("language", Some("<b>")).unwrap_err().code,
            "invalid-setting-value"
        );
    }

    #[test]
    fn only_listed_links_are_opened() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell(&dir);
        let mut opened = None;
        shell
            .open_link("oldunreal", |address| {
                opened = Some(address.to_owned());
                Ok(())
            })
            .unwrap();
        assert!(opened.unwrap().starts_with("https://www.oldunreal.com/"));

        for name in ["", "https://example.org", "file:///etc/hosts", "Oldunreal"] {
            let error = shell
                .open_link(name, |_| panic!("must not be opened"))
                .unwrap_err();
            assert_eq!(error.code, "unknown-link");
        }
        let error = shell
            .open_link("epic", |_| Err(std::io::Error::other("no browser")))
            .unwrap_err();
        assert_eq!(error.code, "link-not-opened");
        for code in ["unknown-link", "link-not-opened"] {
            assert!(ERROR_CODES.contains(&code));
        }
    }

    #[test]
    fn every_link_is_an_encrypted_web_address() {
        for (name, address) in links() {
            assert!(address.starts_with("https://"), "{name}: {address}");
            assert!(!address.contains(char::is_whitespace), "{name}");
        }
    }

    #[test]
    fn the_interface_cannot_flood_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell(&dir);
        for _ in 0..500 {
            shell.report_problem("again");
        }
        let entries = shell.log.read_last(1000).unwrap();
        assert_eq!(entries.len(), MAX_REPORTED_PROBLEMS as usize);
    }
}
