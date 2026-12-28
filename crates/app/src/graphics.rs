// SPDX-License-Identifier: GPL-3.0-only

//! A fallback for Linux systems on which the window stays empty.
//!
//! WebKitGTK has known trouble with some graphics drivers: the window opens
//! and stays blank, or the process ends. The app cannot see that from the
//! inside, but it can see it afterwards: every start writes "window-opening"
//! to the log, and "window-ready" once the interface has asked for its first
//! data. An opening without a ready means the last start went wrong, and the
//! next one uses plain, slower drawing. It stays that way until the app is
//! updated or the user decides otherwise with `DECK16_GRAPHICS=normal`.

use deck16_core::log::LogEntry;

/// Log event before the window is made. The message is the mode and the version.
pub const OPENING: &str = "window-opening";
/// Log event once the interface is alive.
pub const READY: &str = "window-ready";

/// Newest log entries looked at.
pub const ENTRIES_TO_READ: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    /// No GPU compositing in the web view.
    Safe,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Normal => "normal",
            Mode::Safe => "safe",
        }
    }
}

/// The message of an [`OPENING`] entry.
pub fn opening_message(mode: Mode, version: &str) -> String {
    format!("{} {version}", mode.as_str())
}

/// The mode for the next start. `wish` is the value of `DECK16_GRAPHICS`.
pub fn choose(wish: Option<&str>, entries: &[LogEntry], version: &str) -> Mode {
    match wish {
        Some("normal") => return Mode::Normal,
        Some("safe") => return Mode::Safe,
        _ => {}
    }
    let Some(last) = entries.iter().rposition(|entry| entry.event == OPENING) else {
        return Mode::Normal;
    };
    let Some((mode, opened_by)) = entries[last].message.split_once(' ') else {
        return Mode::Normal;
    };
    // A new version gets a fresh chance.
    if opened_by != version {
        return Mode::Normal;
    }
    let became_ready = entries[last..].iter().any(|entry| entry.event == READY);
    if became_ready && mode == Mode::Normal.as_str() {
        Mode::Normal
    } else {
        Mode::Safe
    }
}

/// The environment variables WebKitGTK reads, for a mode.
/// `nvidia`: the proprietary NVIDIA driver is loaded.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn webkit_variables(mode: Mode, nvidia: bool) -> &'static [&'static str] {
    match (mode, nvidia) {
        (Mode::Safe, _) => &[
            "WEBKIT_DISABLE_DMABUF_RENDERER",
            "WEBKIT_DISABLE_COMPOSITING_MODE",
        ],
        (Mode::Normal, true) => &["WEBKIT_DISABLE_DMABUF_RENDERER"],
        (Mode::Normal, false) => &[],
    }
}

/// Whether the interface is drawn without the graphics card: after a start
/// that never came to its end, or where somebody has told WebKit so.
pub fn is_flat() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_some()
}

/// Sets the variables for this process. Must run before the window system is
/// touched. What the user has set themselves is left alone.
#[cfg(target_os = "linux")]
pub fn prepare(mode: Mode) {
    // By way of X11 also on a Wayland desktop: only there may a program come
    // to the front by itself, to ask whether the game is to be left, and may
    // bring the game back.
    let is = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if is("DISPLAY") && !is("GDK_BACKEND") {
        std::env::set_var("GDK_BACKEND", "x11");
    }
    let nvidia = std::path::Path::new("/proc/driver/nvidia/version").exists();
    for variable in webkit_variables(mode, nvidia) {
        if std::env::var_os(variable).is_none() {
            std::env::set_var(variable, "1");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck16_core::log::Level;

    fn entry(event: &str, message: &str) -> LogEntry {
        LogEntry {
            time: "2026-12-16T00:00:00Z".to_owned(),
            level: Level::Info,
            event: event.to_owned(),
            message: message.to_owned(),
        }
    }

    #[test]
    fn a_start_that_never_became_ready_is_followed_by_a_safe_one() {
        let version = "1.0.0";
        assert_eq!(choose(None, &[], version), Mode::Normal);

        let good = [entry(OPENING, "normal 1.0.0"), entry(READY, "1.0.0")];
        assert_eq!(choose(None, &good, version), Mode::Normal);

        let mut log = good.to_vec();
        log.push(entry(OPENING, "normal 1.0.0"));
        assert_eq!(choose(None, &log, version), Mode::Safe);

        // It worked in safe mode: stay there.
        log.push(entry(OPENING, "safe 1.0.0"));
        log.push(entry(READY, "1.0.0"));
        assert_eq!(choose(None, &log, version), Mode::Safe);
        // Until there is a new version, or the user says otherwise.
        assert_eq!(choose(None, &log, "1.1.0"), Mode::Normal);
        assert_eq!(choose(Some("normal"), &log, version), Mode::Normal);
        assert_eq!(choose(Some("safe"), &good, version), Mode::Safe);
        assert_eq!(choose(Some("nonsense"), &good, version), Mode::Normal);
    }

    #[test]
    fn the_message_written_is_the_message_read() {
        let log = [entry(OPENING, &opening_message(Mode::Normal, "1.0.0"))];
        assert_eq!(choose(None, &log, "1.0.0"), Mode::Safe);
    }

    #[test]
    fn nvidia_drivers_get_the_documented_setting() {
        assert!(webkit_variables(Mode::Normal, false).is_empty());
        assert_eq!(webkit_variables(Mode::Normal, true).len(), 1);
        assert_eq!(webkit_variables(Mode::Safe, false).len(), 2);
    }
}
