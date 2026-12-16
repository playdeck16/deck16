// SPDX-License-Identifier: GPL-3.0-only

//! Operating systems and CPU architectures as the catalog names them.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Operating system family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Macos,
    Windows,
    Linux,
    /// A value this build does not know. Entries carrying it never match the
    /// running system, so a newer catalog can mention new systems safely.
    #[serde(other)]
    Unknown,
}

impl Os {
    /// The three systems Deck16 supports, in display order.
    pub const ALL: [Os; 3] = [Os::Macos, Os::Windows, Os::Linux];

    /// The system this binary was built for.
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::Macos
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "linux") {
            Os::Linux
        } else {
            Os::Unknown
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Os::Macos => "macos",
            Os::Windows => "windows",
            Os::Linux => "linux",
            Os::Unknown => "unknown",
        }
    }
}

impl fmt::Display for Os {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// CPU architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Arch {
    #[serde(rename = "x86_64")]
    X86_64,
    #[serde(rename = "arm64")]
    Arm64,
    #[serde(rename = "x86")]
    X86,
    /// A value this build does not know; never matches the running system.
    #[serde(other, rename = "unknown")]
    Unknown,
}

impl Arch {
    /// The architecture this binary was built for.
    pub fn current() -> Arch {
        if cfg!(target_arch = "x86_64") {
            Arch::X86_64
        } else if cfg!(target_arch = "aarch64") {
            Arch::Arm64
        } else if cfg!(target_arch = "x86") {
            Arch::X86
        } else {
            Arch::Unknown
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Arch::X86_64 => "x86_64",
            Arch::Arm64 => "arm64",
            Arch::X86 => "x86",
            Arch::Unknown => "unknown",
        }
    }
}

impl fmt::Display for Arch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One value per supported operating system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerOs<T> {
    pub macos: T,
    pub windows: T,
    pub linux: T,
}

impl<T> PerOs<T> {
    /// The value for `os`, or `None` for [`Os::Unknown`].
    pub fn get(&self, os: Os) -> Option<&T> {
        match os {
            Os::Macos => Some(&self.macos),
            Os::Windows => Some(&self.windows),
            Os::Linux => Some(&self.linux),
            Os::Unknown => None,
        }
    }

    /// All three values with their system, in display order.
    pub fn iter(&self) -> impl Iterator<Item = (Os, &T)> {
        [
            (Os::Macos, &self.macos),
            (Os::Windows, &self.windows),
            (Os::Linux, &self.linux),
        ]
        .into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_values_parse_instead_of_failing() {
        let os: Os = serde_json::from_str("\"haiku\"").unwrap();
        assert_eq!(os, Os::Unknown);
        let arch: Arch = serde_json::from_str("\"riscv64\"").unwrap();
        assert_eq!(arch, Arch::Unknown);
    }

    #[test]
    fn known_values_round_trip() {
        for os in Os::ALL {
            let json = serde_json::to_string(&os).unwrap();
            assert_eq!(serde_json::from_str::<Os>(&json).unwrap(), os);
            assert_eq!(json, format!("\"{}\"", os.as_str()));
        }
        for arch in [Arch::X86_64, Arch::Arm64, Arch::X86] {
            let json = serde_json::to_string(&arch).unwrap();
            assert_eq!(serde_json::from_str::<Arch>(&json).unwrap(), arch);
            assert_eq!(json, format!("\"{}\"", arch.as_str()));
        }
    }

    #[test]
    fn this_build_runs_on_a_supported_system() {
        assert_ne!(Os::current(), Os::Unknown);
        assert_ne!(Arch::current(), Arch::Unknown);
    }
}
