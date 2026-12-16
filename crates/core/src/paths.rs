// SPDX-License-Identifier: GPL-3.0-only

//! Where Deck16 keeps its own data (settings, state, logs, downloads in progress).
//!
//! | System  | Directory                                                    |
//! |---------|--------------------------------------------------------------|
//! | macOS   | `~/Library/Application Support/Deck16`                       |
//! | Windows | `%APPDATA%\Deck16`                                           |
//! | Linux   | `$XDG_DATA_HOME/deck16`, by default `~/.local/share/deck16`  |
//! | Flatpak | the sandbox data directory, `~/.var/app/<app id>/data/deck16` |
//!
//! Inside a Flatpak sandbox `XDG_DATA_HOME` already points into the sandbox,
//! so the Linux rule gives the right place without special handling; the
//! sandbox is only detected so that it can be reported.

use crate::platform::Os;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Directory name on macOS and Windows.
pub const DIR_NAME: &str = "Deck16";
/// Directory name on Linux, lower case as XDG directories usually are.
pub const DIR_NAME_XDG: &str = "deck16";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum DataDirKind {
    #[serde(rename = "macos-application-support")]
    MacApplicationSupport,
    #[serde(rename = "windows-appdata")]
    WindowsRoamingAppData,
    #[serde(rename = "linux-xdg")]
    LinuxXdg,
    #[serde(rename = "linux-flatpak")]
    LinuxFlatpak,
}

impl DataDirKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DataDirKind::MacApplicationSupport => "macos-application-support",
            DataDirKind::WindowsRoamingAppData => "windows-appdata",
            DataDirKind::LinuxXdg => "linux-xdg",
            DataDirKind::LinuxFlatpak => "linux-flatpak",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DataDir {
    pub path: PathBuf,
    pub kind: DataDirKind,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("the home directory is unknown: {0} is not set to an absolute path")]
    NoHome(&'static str),
    #[error("this system is not supported")]
    UnsupportedSystem,
}

impl PathError {
    /// Stable identifier of the failure.
    pub fn code(&self) -> &'static str {
        match self {
            PathError::NoHome(_) => "no-home",
            PathError::UnsupportedSystem => "unsupported-system",
        }
    }
}

/// The data directory for the running system and environment.
/// The directory is not created.
pub fn data_dir() -> Result<DataDir, PathError> {
    data_dir_for(Os::current(), &|name| std::env::var_os(name))
}

/// The data directory for `os`, reading environment variables through `env`.
/// Separate from [`data_dir`] so that every system's rule can be tested anywhere.
pub fn data_dir_for(os: Os, env: &dyn Fn(&str) -> Option<OsString>) -> Result<DataDir, PathError> {
    // Only absolute paths count. The XDG specification says relative values
    // must be ignored, and a relative home directory would make the location
    // depend on where the app was started.
    let absolute = |name: &str| -> Option<PathBuf> {
        env(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| is_absolute_for(os, path))
    };

    match os {
        Os::Macos => {
            let home = absolute("HOME").ok_or(PathError::NoHome("HOME"))?;
            Ok(DataDir {
                path: home
                    .join("Library")
                    .join("Application Support")
                    .join(DIR_NAME),
                kind: DataDirKind::MacApplicationSupport,
            })
        }
        Os::Windows => {
            let base = absolute("APPDATA")
                .or_else(|| absolute("USERPROFILE").map(|p| p.join("AppData").join("Roaming")))
                .ok_or(PathError::NoHome("APPDATA"))?;
            Ok(DataDir {
                path: base.join(DIR_NAME),
                kind: DataDirKind::WindowsRoamingAppData,
            })
        }
        Os::Linux => {
            let flatpak_id = env("FLATPAK_ID").filter(|id| !id.is_empty());
            let kind = if flatpak_id.is_some() {
                DataDirKind::LinuxFlatpak
            } else {
                DataDirKind::LinuxXdg
            };
            let base = match absolute("XDG_DATA_HOME") {
                Some(path) => path,
                None => {
                    let home = absolute("HOME").ok_or(PathError::NoHome("HOME"))?;
                    match &flatpak_id {
                        // Flatpak always sets XDG_DATA_HOME; this is only a safety net.
                        Some(id) => home.join(".var").join("app").join(id).join("data"),
                        None => home.join(".local").join("share"),
                    }
                }
            };
            Ok(DataDir {
                path: base.join(DIR_NAME_XDG),
                kind,
            })
        }
        Os::Unknown => Err(PathError::UnsupportedSystem),
    }
}

/// Whether `path` is absolute by the rules of `os`, independent of the system
/// this code runs on (so Windows rules can be tested on a Mac).
fn is_absolute_for(os: Os, path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return path.is_absolute();
    };
    match os {
        Os::Windows => {
            let bytes = text.as_bytes();
            let drive = bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && (bytes[2] == b'\\' || bytes[2] == b'/');
            drive || text.starts_with("\\\\")
        }
        _ => text.starts_with('/'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_of(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), OsString::from(v)))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn macos_uses_application_support() {
        let dir = data_dir_for(Os::Macos, &env_of(&[("HOME", "/Users/xan")])).unwrap();
        assert_eq!(
            dir.path,
            Path::new("/Users/xan")
                .join("Library")
                .join("Application Support")
                .join("Deck16")
        );
        assert_eq!(dir.kind, DataDirKind::MacApplicationSupport);
    }

    #[test]
    fn windows_uses_roaming_appdata() {
        let env = env_of(&[
            ("APPDATA", "C:\\Users\\xan\\AppData\\Roaming"),
            ("USERPROFILE", "C:\\Users\\xan"),
        ]);
        let dir = data_dir_for(Os::Windows, &env).unwrap();
        assert_eq!(
            dir.path,
            PathBuf::from("C:\\Users\\xan\\AppData\\Roaming").join("Deck16")
        );
        assert_eq!(dir.kind, DataDirKind::WindowsRoamingAppData);
    }

    #[test]
    fn windows_falls_back_to_the_user_profile() {
        let dir = data_dir_for(Os::Windows, &env_of(&[("USERPROFILE", "C:\\Users\\xan")])).unwrap();
        assert_eq!(
            dir.path,
            PathBuf::from("C:\\Users\\xan")
                .join("AppData")
                .join("Roaming")
                .join("Deck16")
        );
    }

    #[test]
    fn linux_defaults_to_local_share() {
        let dir = data_dir_for(Os::Linux, &env_of(&[("HOME", "/home/xan")])).unwrap();
        assert_eq!(dir.path, Path::new("/home/xan/.local/share/deck16"));
        assert_eq!(dir.kind, DataDirKind::LinuxXdg);
    }

    #[test]
    fn linux_honours_xdg_data_home() {
        let env = env_of(&[("HOME", "/home/xan"), ("XDG_DATA_HOME", "/data/xdg")]);
        let dir = data_dir_for(Os::Linux, &env).unwrap();
        assert_eq!(dir.path, Path::new("/data/xdg/deck16"));
        assert_eq!(dir.kind, DataDirKind::LinuxXdg);
    }

    #[test]
    fn linux_ignores_a_relative_xdg_data_home() {
        let env = env_of(&[("HOME", "/home/xan"), ("XDG_DATA_HOME", "relative/dir")]);
        let dir = data_dir_for(Os::Linux, &env).unwrap();
        assert_eq!(dir.path, Path::new("/home/xan/.local/share/deck16"));
    }

    #[test]
    fn flatpak_stays_inside_the_sandbox() {
        let env = env_of(&[
            ("HOME", "/home/xan"),
            ("FLATPAK_ID", "io.github.deck16.Deck16"),
            (
                "XDG_DATA_HOME",
                "/home/xan/.var/app/io.github.deck16.Deck16/data",
            ),
        ]);
        let dir = data_dir_for(Os::Linux, &env).unwrap();
        assert_eq!(
            dir.path,
            Path::new("/home/xan/.var/app/io.github.deck16.Deck16/data/deck16")
        );
        assert_eq!(dir.kind, DataDirKind::LinuxFlatpak);
    }

    #[test]
    fn flatpak_without_xdg_data_home_still_stays_inside_the_sandbox() {
        let env = env_of(&[
            ("HOME", "/home/xan"),
            ("FLATPAK_ID", "io.github.deck16.Deck16"),
        ]);
        let dir = data_dir_for(Os::Linux, &env).unwrap();
        assert_eq!(
            dir.path,
            Path::new("/home/xan/.var/app/io.github.deck16.Deck16/data/deck16")
        );
        assert_eq!(dir.kind, DataDirKind::LinuxFlatpak);
    }

    #[test]
    fn missing_or_relative_home_is_an_error() {
        assert_eq!(
            data_dir_for(Os::Macos, &env_of(&[])),
            Err(PathError::NoHome("HOME"))
        );
        assert_eq!(
            data_dir_for(Os::Linux, &env_of(&[("HOME", "xan")])),
            Err(PathError::NoHome("HOME"))
        );
        assert_eq!(
            data_dir_for(Os::Windows, &env_of(&[("APPDATA", "AppData\\Roaming")])),
            Err(PathError::NoHome("APPDATA"))
        );
        assert_eq!(
            data_dir_for(Os::Unknown, &env_of(&[("HOME", "/home/xan")])),
            Err(PathError::UnsupportedSystem)
        );
    }

    #[test]
    fn the_running_system_has_a_data_directory() {
        let dir = data_dir().unwrap();
        assert!(dir.path.is_absolute());
        let last = dir.path.file_name().unwrap().to_str().unwrap();
        assert!(last == DIR_NAME || last == DIR_NAME_XDG);
    }
}
