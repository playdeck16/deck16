// SPDX-License-Identifier: GPL-3.0-only

//! Turning a path stored in an archive into a path below the destination.

use std::fmt;
use std::path::PathBuf;

/// Why an archive path was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsafePath {
    Empty,
    Absolute,
    ParentDirectory,
    ForbiddenCharacter,
}

impl fmt::Display for UnsafePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            UnsafePath::Empty => "the path is empty",
            UnsafePath::Absolute => "the path is absolute",
            UnsafePath::ParentDirectory => "the path contains \"..\"",
            UnsafePath::ForbiddenCharacter => {
                "the path contains a colon, a NUL or a control character"
            }
        })
    }
}

/// Converts a path from an archive into a relative path that cannot leave the
/// directory it is joined to.
///
/// Both `/` and `\` separate components, because archives made on Windows use
/// either. Leading `./` and repeated separators are dropped. Refused are empty
/// paths, absolute paths (including drive letters and UNC paths), any `..`
/// component, and components with a colon, NUL or control character.
///
/// Returns the path as a list of components joined with the system separator,
/// and the same path with forward slashes for reports.
pub fn safe_relative_path(archive_path: &str) -> Result<(PathBuf, String), UnsafePath> {
    if archive_path.starts_with('/') || archive_path.starts_with('\\') {
        return Err(UnsafePath::Absolute);
    }
    let mut components: Vec<&str> = Vec::new();
    for part in archive_path.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return Err(UnsafePath::ParentDirectory),
            _ => {}
        }
        if part.contains(':') {
            // "C:" as the first component is a drive letter; anywhere else a
            // colon would name an alternate data stream on Windows.
            return Err(if components.is_empty() && part.len() == 2 {
                UnsafePath::Absolute
            } else {
                UnsafePath::ForbiddenCharacter
            });
        }
        if part.chars().any(|c| c == '\0' || c.is_control()) {
            return Err(UnsafePath::ForbiddenCharacter);
        }
        components.push(part);
    }
    if components.is_empty() {
        return Err(UnsafePath::Empty);
    }
    let path: PathBuf = components.iter().collect();
    Ok((path, components.join("/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(input: &str) -> String {
        safe_relative_path(input).unwrap().1
    }

    #[test]
    fn ordinary_paths_pass() {
        assert_eq!(ok("System/Core.u"), "System/Core.u");
        assert_eq!(ok("Maps\\DM-Deck16][.unr"), "Maps/DM-Deck16][.unr");
        assert_eq!(ok("./Help//ReadMe.txt"), "Help/ReadMe.txt");
        assert_eq!(ok("Textures/"), "Textures");
        assert_eq!(ok("..hidden/file..txt"), "..hidden/file..txt");
    }

    #[test]
    fn the_result_is_relative() {
        let (path, _) = safe_relative_path("a/b/c.txt").unwrap();
        assert!(path.is_relative());
        assert_eq!(path.components().count(), 3);
    }

    #[test]
    fn escapes_are_refused() {
        assert_eq!(
            safe_relative_path("../evil"),
            Err(UnsafePath::ParentDirectory)
        );
        assert_eq!(
            safe_relative_path("System/../../evil"),
            Err(UnsafePath::ParentDirectory)
        );
        assert_eq!(
            safe_relative_path("System\\..\\..\\evil"),
            Err(UnsafePath::ParentDirectory)
        );
        assert_eq!(safe_relative_path("/etc/passwd"), Err(UnsafePath::Absolute));
        assert_eq!(
            safe_relative_path("\\\\server\\share"),
            Err(UnsafePath::Absolute)
        );
        assert_eq!(
            safe_relative_path("C:\\Windows\\x"),
            Err(UnsafePath::Absolute)
        );
        assert_eq!(
            safe_relative_path("C:/Windows/x"),
            Err(UnsafePath::Absolute)
        );
    }

    #[test]
    fn odd_names_are_refused() {
        assert_eq!(safe_relative_path(""), Err(UnsafePath::Empty));
        assert_eq!(safe_relative_path("./"), Err(UnsafePath::Empty));
        assert_eq!(
            safe_relative_path("file.txt:stream"),
            Err(UnsafePath::ForbiddenCharacter)
        );
        assert_eq!(
            safe_relative_path("a/b\u{0}c"),
            Err(UnsafePath::ForbiddenCharacter)
        );
        assert_eq!(
            safe_relative_path("a/line\nbreak"),
            Err(UnsafePath::ForbiddenCharacter)
        );
    }
}
