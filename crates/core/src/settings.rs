// SPDX-License-Identifier: GPL-3.0-only

//! What the user has chosen, kept in one small file in the data directory.
//!
//! The settings belong to the core and not to a front end, so that they
//! survive when the front end is replaced. A front end reads and changes
//! them through [`load_at_start`], [`load`] and [`set`] and never touches
//! the file.
//!
//! Two kinds of values live here:
//!
//! * Settings the core knows and checks, such as [`Settings::language`].
//! * [`Settings::interface`]: a small drawer for whatever a front end wants
//!   to remember for itself (the last page, a layout choice). The core
//!   stores these values and does not interpret them.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::catalog::is_language_tag;
use crate::screen::Screen;

/// File name of the settings inside the Deck16 data directory.
pub const SETTINGS_FILE_NAME: &str = "settings.json";
/// Layout version of the settings file this build writes.
pub const SETTINGS_VERSION: u32 = 1;
/// Upper bound for the settings file. Settings are a handful of short
/// values; the limit keeps a front end from using the drawer as a database.
pub const MAX_SETTINGS_BYTES: usize = 64 * 1024;
/// Longest name of a value in [`Settings::interface`].
pub const MAX_INTERFACE_KEY_LENGTH: usize = 64;

/// The key of the interface language for [`set`].
pub const KEY_LANGUAGE: &str = "language";
/// The key for how games open, see [`Settings::screen`], for [`set`].
pub const KEY_SCREEN: &str = "screen";
/// The key for the daily look for newer versions, see
/// [`Settings::daily_versions`], for [`set`].
pub const KEY_DAILY_VERSIONS: &str = "daily-versions";
/// Prefix of the keys in the front end's drawer for [`set`].
pub const KEY_INTERFACE_PREFIX: &str = "interface.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Layout version of the file.
    pub version: u32,
    /// Language of the interface as a standard tag (`de`, `en`, `pt-BR`).
    /// `None` follows the system.
    #[serde(default)]
    pub language: Option<String>,
    /// How games open. `None` as long as the user has not decided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<Screen>,
    /// Whether Deck16 asks its own page once a day for newer versions.
    /// `None` as long as nobody has said: then it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_versions: Option<bool>,
    /// Values a front end keeps for itself. Not interpreted by the core.
    #[serde(default)]
    pub interface: BTreeMap<String, serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: SETTINGS_VERSION,
            language: None,
            screen: None,
            daily_versions: None,
            interface: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// Whether Deck16's page may be asked for newer versions.
    pub fn asks_for_versions(&self) -> bool {
        self.daily_versions != Some(false)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("{path} is damaged: {message}")]
    Damaged { path: PathBuf, message: String },
    #[error("{path} was written by a newer Deck16 (settings version {found}; this build reads version {supported})")]
    TooNew {
        path: PathBuf,
        found: u32,
        supported: u32,
    },
    #[error("there is no setting \"{key}\"")]
    UnknownKey { key: String },
    #[error("\"{value}\" is not a valid value for the setting \"{key}\": {expected}")]
    InvalidValue {
        key: String,
        value: String,
        expected: &'static str,
    },
    #[error("the settings would be larger than the allowed {limit} bytes")]
    TooLarge { limit: usize },
}

stable_codes! {
    /// Stable identifier of the failure.
    SettingsError {
        SettingsError::Read { .. } => "settings-unreadable",
        SettingsError::Write { .. } => "settings-not-writable",
        SettingsError::Damaged { .. } => "settings-damaged",
        SettingsError::TooNew { .. } => "settings-too-new",
        SettingsError::UnknownKey { .. } => "unknown-setting",
        SettingsError::InvalidValue { .. } => "invalid-setting-value",
        SettingsError::TooLarge { .. } => "settings-too-large",
    }
}

/// The settings for a start of the app, and why the stored ones were not
/// used if they were not.
#[derive(Debug)]
pub struct StartSettings {
    pub settings: Settings,
    /// Set when the file could not be used and the defaults are in effect.
    /// The file is left as it is until the next change is saved.
    pub problem: Option<SettingsError>,
}

/// The path of the settings file inside `data_directory`.
pub fn settings_file(data_directory: &Path) -> PathBuf {
    data_directory.join(SETTINGS_FILE_NAME)
}

/// Reads the settings. A missing file gives the defaults; anything else that
/// is wrong with the file is an error.
pub fn load(data_directory: &Path) -> Result<Settings, SettingsError> {
    let path = settings_file(data_directory);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(source) => return Err(SettingsError::Read { path, source }),
    };
    let damaged = |message: String| SettingsError::Damaged {
        path: path.clone(),
        message,
    };
    if bytes.len() > MAX_SETTINGS_BYTES {
        return Err(damaged(format!(
            "{} bytes, more than the allowed {MAX_SETTINGS_BYTES}",
            bytes.len()
        )));
    }

    // The version is read first, so that a file from a newer Deck16 is named
    // as such and not as damaged.
    #[derive(Deserialize)]
    struct Header {
        version: u32,
    }
    let header: Header = serde_json::from_slice(&bytes).map_err(|e| damaged(e.to_string()))?;
    if header.version > SETTINGS_VERSION {
        return Err(SettingsError::TooNew {
            path,
            found: header.version,
            supported: SETTINGS_VERSION,
        });
    }
    let mut settings: Settings =
        serde_json::from_slice(&bytes).map_err(|e| damaged(e.to_string()))?;
    settings.version = SETTINGS_VERSION;
    check(&settings).map_err(|error| damaged(error.to_string()))?;
    Ok(settings)
}

/// The settings to start the app with. Never fails: if the file cannot be
/// used, the defaults apply and [`StartSettings::problem`] says why, so that
/// a damaged file does not keep the app from starting.
pub fn load_at_start(data_directory: &Path) -> StartSettings {
    match load(data_directory) {
        Ok(settings) => StartSettings {
            settings,
            problem: None,
        },
        Err(problem) => StartSettings {
            settings: Settings::default(),
            problem: Some(problem),
        },
    }
}

/// Checks and writes the settings. The file is replaced in one step.
pub fn save(data_directory: &Path, settings: &Settings) -> Result<(), SettingsError> {
    check(settings)?;
    let mut text = serde_json::to_string_pretty(settings).expect("settings serialise");
    text.push('\n');
    if text.len() > MAX_SETTINGS_BYTES {
        return Err(SettingsError::TooLarge {
            limit: MAX_SETTINGS_BYTES,
        });
    }
    let path = settings_file(data_directory);
    let write_error = |source| SettingsError::Write {
        path: path.clone(),
        source,
    };
    fs::create_dir_all(data_directory).map_err(write_error)?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text).map_err(write_error)?;
    crate::patient::rename(&temporary, &path).map_err(write_error)
}

/// Changes one setting and saves. `value` `None` puts the setting back to
/// its default (or removes it from the front end's drawer).
///
/// Keys: [`KEY_LANGUAGE`] with a language tag, [`KEY_SCREEN`] with
/// `fullscreen` or `window`, [`KEY_DAILY_VERSIONS`] with `on` or `off`,
/// and `interface.<name>` with
/// any JSON value (text that is not JSON is stored as a string).
///
/// If the stored settings cannot be read, the change is applied to the
/// defaults and the unusable file is replaced: changing a setting is how a
/// damaged file gets repaired.
pub fn set(
    data_directory: &Path,
    key: &str,
    value: Option<&str>,
) -> Result<Settings, SettingsError> {
    // Read, change, write: two changes at once would share the temporary
    // file, and the later would undo the earlier.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut settings = load_at_start(data_directory).settings;
    if key == KEY_LANGUAGE {
        settings.language = value.map(str::to_owned);
    } else if key == KEY_SCREEN {
        settings.screen = value
            .map(|text| {
                text.parse().map_err(|()| SettingsError::InvalidValue {
                    key: key.to_owned(),
                    value: text.to_owned(),
                    expected: "\"fullscreen\" or \"window\"",
                })
            })
            .transpose()?;
    } else if key == KEY_DAILY_VERSIONS {
        settings.daily_versions = match value {
            None => None,
            Some("on") => Some(true),
            Some("off") => Some(false),
            Some(text) => {
                return Err(SettingsError::InvalidValue {
                    key: key.to_owned(),
                    value: text.to_owned(),
                    expected: "\"on\" or \"off\"",
                })
            }
        };
    } else if let Some(name) = key.strip_prefix(KEY_INTERFACE_PREFIX) {
        match value {
            Some(text) => {
                let parsed = serde_json::from_str(text)
                    .unwrap_or_else(|_| serde_json::Value::String(text.to_owned()));
                settings.interface.insert(name.to_owned(), parsed);
            }
            None => {
                settings.interface.remove(name);
            }
        }
    } else {
        return Err(SettingsError::UnknownKey {
            key: key.to_owned(),
        });
    }
    save(data_directory, &settings)?;
    Ok(settings)
}

fn check(settings: &Settings) -> Result<(), SettingsError> {
    if let Some(language) = &settings.language {
        if !is_language_tag(language) {
            return Err(SettingsError::InvalidValue {
                key: KEY_LANGUAGE.to_owned(),
                value: language.clone(),
                expected: "a language tag like \"de\" or \"pt-BR\"",
            });
        }
    }
    for name in settings.interface.keys() {
        if !is_interface_key(name) {
            return Err(SettingsError::InvalidValue {
                key: format!("{KEY_INTERFACE_PREFIX}{name}"),
                value: name.clone(),
                expected:
                    "a name of at most 64 lower-case letters, digits, dots, hyphens and underscores, starting with a letter or digit",
            });
        }
    }
    Ok(())
}

fn is_interface_key(name: &str) -> bool {
    let mut characters = name.chars();
    let first_ok = characters
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    first_ok
        && name.len() <= MAX_INTERFACE_KEY_LENGTH
        && characters
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn changes_at_the_same_time_are_all_kept() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().to_path_buf();
        let threads: Vec<_> = (0..8)
            .map(|n| {
                let data = data.clone();
                std::thread::spawn(move || {
                    set(&data, &format!("interface.k{n}"), Some("1")).unwrap()
                })
            })
            .collect();
        threads
            .into_iter()
            .for_each(|thread| drop(thread.join().unwrap()));
        assert_eq!(load_at_start(&data).settings.interface.len(), 8);
    }

    #[test]
    fn how_games_open_is_remembered_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        let settings = set(dir.path(), KEY_SCREEN, Some("window")).unwrap();
        assert_eq!(settings.screen, Some(Screen::Window));
        assert_eq!(load(dir.path()).unwrap().screen, Some(Screen::Window));
        let error = set(dir.path(), KEY_SCREEN, Some("half")).unwrap_err();
        assert_eq!(error.code(), "invalid-setting-value");
        assert_eq!(set(dir.path(), KEY_SCREEN, None).unwrap().screen, None);
    }

    #[test]
    fn the_daily_look_for_versions_is_on_until_somebody_turns_it_off() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).unwrap().asks_for_versions());
        let settings = set(dir.path(), KEY_DAILY_VERSIONS, Some("off")).unwrap();
        assert!(!settings.asks_for_versions());
        assert!(!load(dir.path()).unwrap().asks_for_versions());
        let error = set(dir.path(), KEY_DAILY_VERSIONS, Some("weekly")).unwrap_err();
        assert_eq!(error.code(), "invalid-setting-value");
        assert!(!load(dir.path()).unwrap().asks_for_versions());
        assert!(set(dir.path(), KEY_DAILY_VERSIONS, Some("on"))
            .unwrap()
            .asks_for_versions());
        let settings = set(dir.path(), KEY_DAILY_VERSIONS, None).unwrap();
        assert_eq!(settings.daily_versions, None);
        assert!(settings.asks_for_versions());
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap(), Settings::default());
        assert!(!settings_file(dir.path()).exists());
    }

    #[test]
    fn settings_are_saved_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("not-there-yet");
        set(&data, "language", Some("de")).unwrap();
        set(&data, "interface.last-page", Some("library")).unwrap();
        let settings = set(&data, "interface.sidebar", Some("{\"wide\":true}")).unwrap();
        assert_eq!(settings.language.as_deref(), Some("de"));
        assert_eq!(settings.interface["last-page"], json!("library"));
        assert_eq!(settings.interface["sidebar"], json!({ "wide": true }));
        assert_eq!(load(&data).unwrap(), settings);

        let settings = set(&data, "language", None).unwrap();
        assert_eq!(settings.language, None);
        let settings = set(&data, "interface.sidebar", None).unwrap();
        assert!(!settings.interface.contains_key("sidebar"));
        assert_eq!(load(&data).unwrap(), settings);
    }

    #[test]
    fn wrong_values_and_unknown_keys_are_refused_and_nothing_is_written() {
        let dir = tempfile::tempdir().unwrap();
        for (key, value, code) in [
            ("language", "deutsch", "invalid-setting-value"),
            ("language", "", "invalid-setting-value"),
            ("interface.Has Space", "1", "invalid-setting-value"),
            ("interface.", "1", "invalid-setting-value"),
            ("colour", "red", "unknown-setting"),
        ] {
            let error = set(dir.path(), key, Some(value)).unwrap_err();
            assert_eq!(error.code(), code, "{key}={value}");
        }
        assert!(!settings_file(dir.path()).exists());
    }

    #[test]
    fn a_damaged_file_does_not_stop_the_start_and_is_repaired_by_the_next_change() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(settings_file(dir.path()), "{ not json").unwrap();
        assert_eq!(load(dir.path()).unwrap_err().code(), "settings-damaged");

        let start = load_at_start(dir.path());
        assert_eq!(start.settings, Settings::default());
        assert_eq!(start.problem.unwrap().code(), "settings-damaged");
        // Looking does not change the file.
        assert_eq!(
            fs::read_to_string(settings_file(dir.path())).unwrap(),
            "{ not json"
        );

        set(dir.path(), "language", Some("en")).unwrap();
        assert_eq!(load(dir.path()).unwrap().language.as_deref(), Some("en"));
    }

    #[test]
    fn a_file_from_a_newer_version_is_named_as_such() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            settings_file(dir.path()),
            r#"{ "version": 99, "language": 5 }"#,
        )
        .unwrap();
        assert_eq!(load(dir.path()).unwrap_err().code(), "settings-too-new");
    }

    #[test]
    fn a_stored_value_that_breaks_a_rule_counts_as_damage() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            settings_file(dir.path()),
            r#"{ "version": 1, "language": "../../etc" }"#,
        )
        .unwrap();
        assert_eq!(load(dir.path()).unwrap_err().code(), "settings-damaged");
    }

    #[test]
    fn the_drawer_cannot_grow_without_limit() {
        let dir = tempfile::tempdir().unwrap();
        let huge = "x".repeat(MAX_SETTINGS_BYTES);
        let error = set(dir.path(), "interface.blob", Some(&huge)).unwrap_err();
        assert_eq!(error.code(), "settings-too-large");
        assert!(!settings_file(dir.path()).exists());
    }

    #[test]
    fn unknown_fields_of_the_same_version_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            settings_file(dir.path()),
            r#"{ "version": 1, "language": "de", "added-later": true }"#,
        )
        .unwrap();
        assert_eq!(load(dir.path()).unwrap().language.as_deref(), Some("de"));
    }
}
