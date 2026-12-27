// SPDX-License-Identifier: GPL-3.0-only

//! The app's own log: a small text file in the data directory that says
//! what happened, for the user to read and to attach to a bug report.
//!
//! * One entry per line, each a JSON object ([`LogEntry`]), so a front end
//!   can show the entries any way it likes and a person can still read the
//!   file.
//! * Entries name what happened with a stable `event` key; the English
//!   `message` is for people reading the file.
//! * Nothing leaves the machine. The log is only ever written to the data
//!   directory. The path of the home directory is replaced by `~` before an
//!   entry is written, so that a log passed on does not carry the user's
//!   account name.
//! * The log cannot fill the disk: at [`MAX_LOG_BYTES`] the file becomes
//!   `deck16.1.log` (replacing the one before) and a new one is started.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Directory of the log files inside the Deck16 data directory.
pub const LOG_DIR_NAME: &str = "logs";
/// The log file being written.
pub const LOG_FILE_NAME: &str = "deck16.log";
/// The file before it.
pub const PREVIOUS_LOG_FILE_NAME: &str = "deck16.1.log";
/// Size at which a new log file is started.
pub const MAX_LOG_BYTES: u64 = 1024 * 1024;
/// Longest message of one entry, in characters. Longer ones are cut.
pub const MAX_MESSAGE_CHARS: usize = 4000;
/// Longest event key.
pub const MAX_EVENT_LENGTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Info, Level::Warning, Level::Error];

    pub fn as_str(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Warning => "warning",
            Level::Error => "error",
        }
    }

    pub fn parse(text: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|level| level.as_str() == text)
    }
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    /// When, in UTC (`2026-12-16T03:21:05Z`).
    pub time: String,
    pub level: Level,
    /// What happened, as a stable key (`catalog-accepted`).
    pub event: String,
    /// English description.
    pub message: String,
}

#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("\"{event}\" is not a valid event key: expected at most 64 lower-case letters, digits and hyphens, starting with a letter")]
    InvalidEvent { event: String },
}

stable_codes! {
    /// Stable identifier of the failure.
    LogError {
        LogError::Read { .. } => "log-unreadable",
        LogError::Write { .. } => "log-not-writable",
        LogError::InvalidEvent { .. } => "invalid-log-event",
    }
}

/// The log of one data directory.
#[derive(Debug, Clone)]
pub struct Log {
    directory: PathBuf,
    home: Option<String>,
    max_bytes: u64,
}

impl Log {
    /// The log inside `data_directory`. Nothing is created until the first
    /// entry is written.
    pub fn in_data_dir(data_directory: &Path) -> Self {
        Self {
            directory: data_directory.join(LOG_DIR_NAME),
            home: home_directory(),
            max_bytes: MAX_LOG_BYTES,
        }
    }

    /// The same log with another home directory to hide and another size
    /// limit. For tests.
    pub fn with(mut self, home: Option<&str>, max_bytes: u64) -> Self {
        self.home = home.map(str::to_owned);
        self.max_bytes = max_bytes;
        self
    }

    /// The file being written.
    pub fn file(&self) -> PathBuf {
        self.directory.join(LOG_FILE_NAME)
    }

    /// The file before it.
    pub fn previous_file(&self) -> PathBuf {
        self.directory.join(PREVIOUS_LOG_FILE_NAME)
    }

    /// Appends an entry with the current time and returns it as written.
    pub fn write(&self, level: Level, event: &str, message: &str) -> Result<LogEntry, LogError> {
        self.write_at(SystemTime::now(), level, event, message)
    }

    /// [`write`](Self::write) with a given time.
    pub fn write_at(
        &self,
        time: SystemTime,
        level: Level,
        event: &str,
        message: &str,
    ) -> Result<LogEntry, LogError> {
        if !is_event_key(event) {
            return Err(LogError::InvalidEvent {
                event: event.to_owned(),
            });
        }
        let entry = LogEntry {
            time: utc_timestamp(time),
            level,
            event: event.to_owned(),
            message: shorten(&hide_home(message, self.home.as_deref())),
        };
        let mut line = serde_json::to_string(&entry).expect("a log entry serialises");
        line.push('\n');

        let path = self.file();
        let write_error = |source| LogError::Write {
            path: path.clone(),
            source,
        };
        fs::create_dir_all(&self.directory).map_err(write_error)?;
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size > 0 && size + line.len() as u64 > self.max_bytes {
            crate::patient::rename(&path, self.previous_file()).map_err(write_error)?;
        } else if size > 0 && !ends_with_line_break(&path) {
            // The last entry was cut short by a crash. Start on a line of
            // its own, or this entry would be lost with it.
            line.insert(0, '\n');
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(write_error)?;
        file.write_all(line.as_bytes()).map_err(write_error)?;
        Ok(entry)
    }

    /// The newest `count` entries, oldest first, across the current file and
    /// the one before. Lines that are not entries (a line cut short by a
    /// crash) are left out.
    pub fn read_last(&self, count: usize) -> Result<Vec<LogEntry>, LogError> {
        let mut entries = Vec::new();
        for path in [self.previous_file(), self.file()] {
            let text = match fs::read(&path) {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(source) => return Err(LogError::Read { path, source }),
            };
            entries.extend(
                text.lines()
                    .filter_map(|line| serde_json::from_str::<LogEntry>(line).ok()),
            );
        }
        let skip = entries.len().saturating_sub(count);
        Ok(entries.split_off(skip))
    }
}

fn ends_with_line_break(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let mut last = [0u8; 1];
    fs::File::open(path)
        .and_then(|mut file| {
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut last)
        })
        .is_ok_and(|()| last[0] == b'\n')
}

/// The home directory of the current user, as text.
pub(crate) fn home_directory() -> Option<String> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var(name)
        .ok()
        .filter(|home| home.len() > 1 && Path::new(home).is_absolute())
}

/// Replaces the home directory in `text` by `~`. On Windows the path is
/// found with either kind of slash. A longer name that merely starts the
/// same way (`/Users/xanthippe` for the home `/Users/xan`) is left alone.
pub fn hide_home(text: &str, home: Option<&str>) -> String {
    let Some(home) = home.map(|h| h.trim_end_matches(['/', '\\'])) else {
        return text.to_owned();
    };
    if home.is_empty() {
        return text.to_owned();
    }
    let mut result = replace_path(text, home);
    if home.contains('\\') {
        result = replace_path(&result, &home.replace('\\', "/"));
    }
    result
}

/// Replaces `path` by `~` wherever it stands as a whole path or as the
/// start of a longer one.
fn replace_path(text: &str, path: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(position) = rest.find(path) {
        let after = &rest[position + path.len()..];
        let whole =
            !after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
        result.push_str(&rest[..position]);
        result.push_str(if whole { "~" } else { path });
        rest = after;
    }
    result.push_str(rest);
    result
}

fn shorten(message: &str) -> String {
    match message.char_indices().nth(MAX_MESSAGE_CHARS) {
        Some((index, _)) => format!("{} [cut]", &message[..index]),
        None => message.to_owned(),
    }
}

fn is_event_key(event: &str) -> bool {
    event.len() <= MAX_EVENT_LENGTH
        && event.starts_with(|c: char| c.is_ascii_lowercase())
        && event
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `time` in UTC as `YYYY-MM-DDTHH:MM:SSZ`. Times before 1970 are given as
/// the start of 1970.
/// The seconds since 1970 of a time written by [`utc_timestamp`].
pub fn seconds_of(timestamp: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| timestamp.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    // Days since 1970, counted from March so that the leap day comes last.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    u64::try_from(days * 86_400 + hour * 3600 + minute * 60 + second).ok()
}

pub fn utc_timestamp(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Calendar date of a day count since 1970-01-01 (proleptic Gregorian
/// calendar; the well-known "days to civil" calculation).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn timestamps_are_utc_calendar_times() {
        for (seconds, expected) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_709_251_199, "2024-02-29T23:59:59Z"),
            (1_709_251_200, "2024-03-01T00:00:00Z"),
            (1_797_391_265, "2026-12-16T03:21:05Z"),
            (4_102_444_799, "2099-12-31T23:59:59Z"),
        ] {
            assert_eq!(utc_timestamp(at(seconds)), expected);
            assert_eq!(seconds_of(expected), Some(seconds));
        }
    }

    #[test]
    fn entries_are_appended_and_read_back_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::in_data_dir(dir.path());
        assert!(log.read_last(10).unwrap().is_empty());
        assert!(!dir.path().join(LOG_DIR_NAME).exists());

        log.write_at(at(1), Level::Info, "app-started", "first")
            .unwrap();
        log.write_at(at(2), Level::Warning, "catalog-note", "second\nline")
            .unwrap();
        log.write_at(at(3), Level::Error, "download-failed", "third")
            .unwrap();

        let all = log.read_last(10).unwrap();
        assert_eq!(
            all.iter().map(|e| e.message.as_str()).collect::<Vec<_>>(),
            ["first", "second\nline", "third"]
        );
        assert_eq!(all[1].level, Level::Warning);
        assert_eq!(all[2].time, "1970-01-01T00:00:03Z");
        let last = log.read_last(2).unwrap();
        assert_eq!(last[0].event, "catalog-note");
        // One entry per line, whatever the message contains.
        assert_eq!(fs::read_to_string(log.file()).unwrap().lines().count(), 3);
    }

    #[test]
    fn the_home_directory_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::in_data_dir(dir.path()).with(Some("/Users/xan"), MAX_LOG_BYTES);
        log.write(
            Level::Info,
            "game-installed",
            "installed to /Users/xan/Applications/UT.app",
        )
        .unwrap();
        let text = fs::read_to_string(log.file()).unwrap();
        assert!(text.contains("~/Applications/UT.app"), "{text}");
        assert!(!text.contains("xan"), "{text}");

        assert_eq!(
            hide_home(
                "C:/Users/xan/x and C:\\Users\\xan\\y",
                Some("C:\\Users\\xan\\")
            ),
            "~/x and ~\\y"
        );
        assert_eq!(hide_home("/Users/xan/x", None), "/Users/xan/x");
        assert_eq!(
            hide_home(
                "/Users/xanthippe/x, /Users/xan, /Users/xan.",
                Some("/Users/xan")
            ),
            "/Users/xanthippe/x, ~, /Users/xan."
        );
    }

    #[test]
    fn a_full_log_starts_a_new_file_and_keeps_one_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::in_data_dir(dir.path()).with(None, 300);
        for number in 0..20 {
            log.write_at(at(number), Level::Info, "tick", &format!("entry {number}"))
                .unwrap();
        }
        assert!(fs::metadata(log.file()).unwrap().len() <= 300);
        assert!(fs::metadata(log.previous_file()).unwrap().len() <= 300);
        let entries = log.read_last(100).unwrap();
        assert!(entries.len() < 20, "old entries are dropped");
        assert_eq!(entries.last().unwrap().message, "entry 19");
        // Still in order across the two files.
        let numbers: Vec<&str> = entries.iter().map(|e| e.time.as_str()).collect();
        let mut sorted = numbers.clone();
        sorted.sort();
        assert_eq!(numbers, sorted);
    }

    #[test]
    fn long_messages_are_cut_and_bad_event_keys_refused() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::in_data_dir(dir.path());
        let entry = log
            .write(Level::Info, "long", &"ä".repeat(MAX_MESSAGE_CHARS + 10))
            .unwrap();
        assert_eq!(entry.message.chars().count(), MAX_MESSAGE_CHARS + 6);
        assert!(entry.message.ends_with(" [cut]"));

        for event in ["", "Has Space", "-x", "ümlaut", &"x".repeat(65)] {
            let error = log.write(Level::Info, event, "x").unwrap_err();
            assert_eq!(error.code(), "invalid-log-event", "{event:?}");
        }
        assert_eq!(log.read_last(10).unwrap().len(), 1);
    }

    #[test]
    fn a_line_cut_short_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::in_data_dir(dir.path());
        log.write(Level::Info, "ok", "whole").unwrap();
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(log.file())
            .unwrap();
        file.write_all(b"{\"time\":\"2026").unwrap();
        drop(file);
        assert_eq!(log.read_last(10).unwrap().len(), 1);
        // The next entry is not lost with the broken line.
        log.write(Level::Info, "ok", "after the crash").unwrap();
        let entries = log.read_last(10).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].message, "after the crash");
    }
}
