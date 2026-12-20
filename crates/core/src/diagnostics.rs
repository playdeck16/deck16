// SPDX-License-Identifier: GPL-3.0-only

//! A report of the app's own state, for the user to read and to attach to a
//! bug report: what this build is, where its data lives, which catalog it
//! works with, what each game means for this machine, the settings and the
//! last log entries.
//!
//! Making the report changes nothing. It contains no secrets and nothing
//! about the user except what they chose in the app; the path of the home
//! directory is replaced by `~`.

use serde::Serialize;
use std::path::Path;
use std::time::SystemTime;

use crate::api::{build_info, BuildInfo, ErrorInfo};
use crate::card::{cards, Card};
use crate::catalog::{
    overview_for_this_machine, CatalogSource, CatalogStore, GameOverview, StartCatalog, StartNote,
};
use crate::log::{hide_home, home_directory, utc_timestamp, Log, LogEntry};
use crate::settings::{self, Settings};

/// Number of log entries a report carries.
pub const LOG_ENTRIES_IN_REPORT: usize = 50;

/// The catalog the app would start with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogStatus {
    pub source: CatalogSource,
    pub sequence: u64,
    pub published: String,
    pub signed_by: &'static str,
    pub key_id: String,
    pub last_accepted_sequence: Option<u64>,
    pub older_than_accepted: bool,
    pub notes: Vec<StartNote>,
}

impl From<StartCatalog> for CatalogStatus {
    fn from(start: StartCatalog) -> Self {
        CatalogStatus {
            source: start.source,
            sequence: start.verified.catalog.sequence,
            published: start.verified.catalog.published,
            signed_by: start.verified.signed_by,
            key_id: start.verified.key_id,
            last_accepted_sequence: start.last_accepted_sequence,
            older_than_accepted: start.older_than_accepted,
            notes: start.notes,
        }
    }
}

/// A part of the report: either the value or the reason it is missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Part<T> {
    Ok(T),
    Error(ErrorInfo),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostics {
    /// When the report was made, in UTC.
    pub created: String,
    pub build: BuildInfo,
    /// The data directory, with the home directory written as `~`.
    pub data_dir: String,
    pub catalog: Part<CatalogStatus>,
    /// The graphics cards and their drivers, on Windows.
    pub cards: Vec<Card>,
    /// The games as they stand for this machine. Empty without a catalog.
    pub games: Vec<GameOverview>,
    pub settings: Part<Settings>,
    /// The newest log entries, oldest first.
    pub log: Part<Vec<LogEntry>>,
}

/// Makes the report for the app whose data lives in `data_directory` and
/// whose built-in catalog is `bundled_catalog`.
pub fn diagnostics(data_directory: &Path, bundled_catalog: &[u8]) -> Diagnostics {
    let home = home_directory();
    let hide = |text: &str| hide_home(text, home.as_deref());
    let hide_error = |mut error: ErrorInfo| {
        error.message = hide(&error.message);
        error
    };

    let (catalog, games) = match CatalogStore::new(data_directory).look(bundled_catalog) {
        Ok(start) => {
            let games = overview_for_this_machine(&start.verified.catalog).games;
            let mut status = CatalogStatus::from(start);
            for note in &mut status.notes {
                note.message = hide(&note.message);
            }
            (Part::Ok(status), games)
        }
        Err(error) => (Part::Error(hide_error(ErrorInfo::from(&error))), Vec::new()),
    };

    Diagnostics {
        created: utc_timestamp(SystemTime::now()),
        build: build_info(),
        data_dir: hide(&data_directory.display().to_string()),
        catalog,
        cards: cards(),
        games,
        settings: match settings::load(data_directory) {
            Ok(settings) => Part::Ok(settings),
            Err(error) => Part::Error(hide_error(ErrorInfo::from(&error))),
        },
        log: match Log::in_data_dir(data_directory).read_last(LOG_ENTRIES_IN_REPORT) {
            Ok(entries) => Part::Ok(entries),
            Err(error) => Part::Error(hide_error(ErrorInfo::from(&error))),
        },
    }
}
