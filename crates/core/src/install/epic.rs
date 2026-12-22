// SPDX-License-Identifier: GPL-3.0-only

//! Puts Unreal Tournament 2003 in place from its discs, without the windows
//! of its setup.
//!
//! What that setup does is written in a list on the first disc,
//! `System/Manifest.ini`: which files go where, which of them are packed
//! (`.uz2`: pieces of 32 KB, each packed by itself), and which lines to put
//! into the settings and the registry. Deck16 does what the list says. The
//! key is asked for by Deck16 as well, see [`crate::cdkey`]; without one the
//! game does not start. DirectX stays out: Wine has its own.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::common::write_error;
use super::{Cancel, InstallError};
use crate::patch::{self, within};

/// What the list puts beside the game for old versions of Windows.
const NOT_WANTED: &str = "DirectXGroup";
/// The version the list names, for the registry.
const VERSION: &str = "Version=";

/// One file of the list.
#[derive(Debug, PartialEq, Eq)]
struct Item {
    to: String,
    /// Where it is on the disc, if not in the same place.
    from: Option<String>,
    size: Option<u64>,
    packed: bool,
    /// Which disc it is on.
    disc: Option<u32>,
}

/// Everything there is to do, and where each file was found.
pub struct Discs {
    folder: PathBuf,
    files: Vec<(Item, PathBuf)>,
    manifest: String,
}

/// Looks whether all discs are there. `None`: something is missing, or this
/// is another kind of disc; then its own setup has to see to it.
pub fn open(discs: &Path) -> Option<Discs> {
    let list = within(discs, "System/Manifest.ini");
    let manifest = patch::read_text(&list)?;
    if !manifest
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case("Product=UT2003"))
    {
        return None;
    }
    let files = items(&manifest)
        .into_iter()
        .map(|item| {
            let found = find(discs, &item)?;
            Some((item, found))
        })
        .collect::<Option<Vec<_>>>()?;
    (!files.is_empty()).then(|| Discs {
        folder: discs.to_owned(),
        files,
        manifest,
    })
}

/// The numbers of the discs something is still missing from, with these
/// folders holding one disc each. `None`: the first one, with the list, is
/// not among them. The last disc of three has nothing but other languages,
/// DirectX and extras: Deck16 does without it. The game's own setup, which
/// does the work on Windows, may ask for it; `every` counts all of them.
pub(crate) fn missing(discs: &[PathBuf], every: bool) -> Option<BTreeSet<u32>> {
    let manifest = discs
        .iter()
        .find_map(|disc| patch::read_text(&within(disc, "System/Manifest.ini")))?;
    if every {
        let number = |pair: &str| pair.trim().strip_prefix("CD=")?.parse().ok();
        let pairs = manifest
            .lines()
            .flat_map(|line| line.trim().trim_end_matches(')').split(','));
        return Some(pairs.filter_map(number).collect());
    }
    let there = |item: &Item| discs.iter().any(|disc| find(disc, item).is_some());
    let missing = items(&manifest).into_iter().filter(|item| !there(item));
    Some(missing.filter_map(|item| item.disc).collect())
}

fn find(discs: &Path, item: &Item) -> Option<PathBuf> {
    let ending = if item.packed { ".uz2" } else { "" };
    [item.from.as_ref(), Some(&item.to)]
        .into_iter()
        .flatten()
        .map(|name| within(discs, &format!("{name}{ending}")))
        .find(|path| path.is_file())
}

/// `File=(Src=Maps\A.ut2,Master=Maps\A.ut2,Size=1,CD=2,Compressed=True)`.
/// The other languages of the menus stay out, as with the setup.
fn items(manifest: &str) -> Vec<Item> {
    let mut group = "";
    let mut all = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[') {
            group = name.trim_end_matches(']');
        }
        let inside = line
            .strip_prefix("File=(")
            .and_then(|rest| rest.strip_suffix(')'));
        let Some(inside) = inside.filter(|_| !group.eq_ignore_ascii_case(NOT_WANTED)) else {
            continue;
        };
        let value = |wanted: &str| {
            inside.split(',').find_map(|pair| {
                let (name, value) = pair.split_once('=')?;
                name.eq_ignore_ascii_case(wanted).then_some(value)
            })
        };
        if value("Lang").is_some_and(|language| !language.eq_ignore_ascii_case("int")) {
            continue;
        }
        let Some(to) = value("Src") else { continue };
        all.push(Item {
            to: to.replace('\\', "/"),
            from: value("Master").map(|name| name.replace('\\', "/")),
            size: value("Size").and_then(|size| size.parse().ok()),
            disc: value("CD").and_then(|disc| disc.parse().ok()),
            packed: value("Compressed").is_some_and(|yes| yes.eq_ignore_ascii_case("true")),
        });
    }
    all
}

impl Discs {
    /// What the game takes when it is unpacked.
    pub fn size(&self) -> u64 {
        self.files.iter().filter_map(|(item, _)| item.size).sum()
    }

    /// The version that is on the discs.
    pub fn version(&self) -> Option<&str> {
        self.manifest
            .lines()
            .find_map(|line| line.trim().strip_prefix(VERSION))
    }

    /// Puts the game into `into`. `tell` hears how many bytes are there.
    pub fn lay(
        &self,
        into: &Path,
        cancel: &Cancel,
        tell: &mut dyn FnMut(u64),
    ) -> Result<(), InstallError> {
        let mut done = 0;
        for (item, from) in &self.files {
            cancel.check()?;
            let (path, _) = crate::extract::safe_relative_path(&item.to)
                .map_err(|_| InstallError::WrongFile(item.to.clone()))?;
            let target = into.join(path);
            if let Some(folder) = target.parent() {
                fs::create_dir_all(folder).map_err(write_error(folder))?;
            }
            if item.packed {
                let bytes = fs::read(from).map_err(write_error(from))?;
                let plain = unpack(&bytes, u64::MAX)
                    .filter(|plain| item.size.is_none_or(|size| size == plain.len() as u64))
                    .ok_or_else(|| {
                        InstallError::BadMap(item.to.clone(), "this file on the disc is damaged")
                    })?;
                fs::write(&target, plain).map_err(write_error(&target))?;
            } else {
                fs::copy(from, &target).map_err(write_error(&target))?;
                // Files of a disc may be there to be read only.
                writable(&target).map_err(write_error(&target))?;
            }
            done += item.size.unwrap_or(0);
            tell(done);
        }
        let discs = self.folder.to_string_lossy().into_owned();
        patch::lay_lines(&self.manifest, into, &|value| {
            value
                .replace("%Product%", "UT2003")
                .replace("%Language%", "int")
                .replace("%CdPath%", &discs)
        })?;
        Ok(())
    }
}

#[allow(clippy::permissions_set_readonly_false)]
fn writable(file: &Path) -> std::io::Result<()> {
    let mut rights = fs::metadata(file)?.permissions();
    if rights.readonly() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            rights.set_mode(rights.mode() | 0o200);
        }
        #[cfg(not(unix))]
        rights.set_readonly(false);
        fs::set_permissions(file, rights)?;
    }
    Ok(())
}

/// A `.uz2`: pieces one behind the other, each with its packed and its whole
/// size in front. `None` if it is damaged or comes out larger than `most`.
pub(crate) fn unpack(mut packed: &[u8], most: u64) -> Option<Vec<u8>> {
    /// No piece is larger, packed or not.
    const MOST: u32 = 64 * 1024;
    let mut plain = Vec::new();
    while !packed.is_empty() {
        let (head, rest) = packed.split_at_checked(8)?;
        let number = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().unwrap_or([0; 4]));
        let (length, size) = (number(0), number(4));
        if length > MOST || size > MOST {
            return None;
        }
        let (piece, rest) = rest.split_at_checked(length as usize)?;
        if plain.len() as u64 + u64::from(size) > most {
            return None;
        }
        plain.extend(super::gog::unpack_zlib(piece, size.into()).ok()?);
        packed = rest;
    }
    Some(plain)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn packed(plain: &[u8]) -> Vec<u8> {
        let mut all = Vec::new();
        for piece in plain.chunks(32 * 1024) {
            let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
            zlib.write_all(piece).unwrap();
            let zlib = zlib.finish().unwrap();
            all.extend((zlib.len() as u32).to_le_bytes());
            all.extend((piece.len() as u32).to_le_bytes());
            all.extend(zlib);
        }
        all
    }

    const LIST: &str = "[Setup]\r\nProduct=UT2003\r\nVersion=2107\r\n\r\n[EngineSystemGroup]\r\n\
        File=(Src=System\\Default.ini,Size=30,CD=1)\r\n\
        File=(Src=System\\Core.det,Master=System\\Core.det,Lang=det,Size=3,CD=1)\r\n\
        File=(Src=Maps\\DM-A.ut2,Master=Maps\\DM-A.ut2,Size=40000,CompSize=-1,CD=2,Compressed=True)\r\n\
        Ini=System\\Default.ini,Engine.Engine.Product=%Product%\r\n\
        [DirectXGroup]\r\nFile=(Src=DirectX8\\dxsetup.exe,Size=3,CD=3)\r\n";

    #[test]
    fn the_game_is_laid_as_the_list_says() {
        let all = tempfile::tempdir().unwrap();
        let (discs, game) = (all.path().join("disc"), all.path().join("game"));
        fs::create_dir_all(discs.join("system")).unwrap();
        fs::create_dir_all(discs.join("MAPS")).unwrap();
        fs::write(discs.join("system/manifest.ini"), LIST).unwrap();
        fs::write(
            discs.join("system/DEFAULT.ini"),
            "[Engine.Engine]\r\nLanguage=int\r\n",
        )
        .unwrap();
        // The second disc is missing.
        assert!(open(&discs).is_none());
        let map = vec![7u8; 40_000];
        fs::write(discs.join("MAPS/DM-A.ut2.uz2"), packed(&map)).unwrap();

        let found = open(&discs).unwrap();
        assert_eq!((found.size(), found.version()), (40_030, Some("2107")));
        let mut seen = 0;
        found
            .lay(&game, &Cancel::default(), &mut |done| seen = done)
            .unwrap();
        assert_eq!(seen, 40_030);
        assert_eq!(fs::read(game.join("Maps/DM-A.ut2")).unwrap(), map);
        let settings = fs::read_to_string(game.join("System/Default.ini")).unwrap();
        assert!(settings.contains("Product=UT2003"), "{settings}");
        assert!(!game.join("DirectX8").exists() && !game.join("System/Core.det").exists());
    }

    #[test]
    fn a_damaged_file_is_an_error() {
        assert_eq!(unpack(&packed(b"abc"), 3).unwrap(), b"abc");
        assert_eq!(unpack(&packed(b"abc"), 2), None);
        let mut broken = packed(&[1; 50_000]);
        broken.truncate(broken.len() - 3);
        assert_eq!(unpack(&broken, 99), None);
        assert_eq!(unpack(&[0xff; 20], 99), None);
        assert_eq!(unpack(&[1, 2, 3], 99), None);
    }
}
