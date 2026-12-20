// SPDX-License-Identifier: GPL-3.0-only

//! Plugins for the Unreal Tournament of 2014. They are programs, which a mod
//! may never bring, so there are only the ones named here, each from the
//! page of its makers and held to a checksum written down or signed by them.
//! They go beside the game, not among the packages of the user.
//!
//! NetcodePlus changes often, and a server lets nobody in with an older one.
//! Its makers sign a list of what is current for their own launcher, the UT4
//! Community Launcher (<https://github.com/jmortley/netcodeplus-launcher>,
//! Apache-2.0); where the list is and how it is signed is known from there.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use base64::prelude::{Engine, BASE64_STANDARD};
use blake2::{Blake2b512, Digest};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;

use super::archive::{Details, Download};
use super::later::UT4;
use super::sort::{self, Sorted};
use crate::play::Place;
use crate::web;

pub const NETCODE_PLUS: &str = "gh/netcodeplus";
const ULTI_CROSS: &str = "gh/ulticross";

/// The folder of the game these files are laid from.
const PROJECT: &str = "UnrealTournament";
/// The folders in it where they go. No other mod has pieces there.
const FOLDERS: [&str; 2] = ["Plugins", "Content"];

struct Plugin {
    page: &'static str,
    site: &'static str,
    name: &'static str,
    /// Where in the folder of the game its archive belongs.
    within: &'static str,
    address: &'static str,
    size: u64,
    sha256: &'static str,
}

/// The versions that are known without asking anybody.
const PLUGINS: [Plugin; 2] = [
    Plugin {
        page: NETCODE_PLUS,
        site: "https://github.com/jmortley/NetcodePlusUT4",
        name: "NetcodePlus 329",
        within: "UnrealTournament/Plugins/NetcodePlus",
        address: "https://github.com/jmortley/NetcodePlusUT4/releases/download/plugin-latest/NetcodePlus-329.zip",
        size: 37_283_013,
        sha256: "5bc3e71aa56889ce7528334ef2b6673422ea11284530b62c95d7614cbeb2bff8",
    },
    Plugin {
        page: ULTI_CROSS,
        site: "https://github.com/aldehir/UT4-UltiCross",
        name: "UltiCross 1.0",
        within: "",
        address: "https://github.com/aldehir/UT4-UltiCross/releases/download/v1.0/UT4-UltiCross-1.0.zip",
        size: 1_423_166,
        sha256: "56d3e28ac868b358d226d0416f463823c357a6beefd922335c29da335271a51b",
    },
];

const LIST: &str = "https://github.com/jmortley/netcodeplus-launcher/releases/download/updates-latest/manifest.json";
/// The public key of the makers of NetcodePlus, as minisign writes it.
const KEY: &str = "RWSBsJd2OGt1NABcQTevaMe6jyptpP+DaGtAVVJwXSG2rkw7UIruxj/y";
/// Only what is kept there is fetched, whatever the list says.
const STORE: &str = "https://github.com/jmortley/NetcodePlusUT4/releases/download/";

fn find(page: &str) -> Option<&'static Plugin> {
    PLUGINS.iter().find(|plugin| plugin.page == page)
}

pub(super) fn address(page: &str) -> Option<String> {
    find(page).map(|plugin| plugin.site.to_owned())
}

pub(super) fn is(game: &str, page: &str) -> bool {
    game == UT4 && find(page).is_some()
}

/// The library knows things by forty letters.
fn id(sha256: &str) -> String {
    sha256.chars().take(40).collect()
}

pub(super) fn details(page: &str) -> Option<Details> {
    let plugin = find(page)?;
    let known = Download {
        title: plugin.name.to_owned(),
        file: plugin.address.rsplit('/').next()?.to_owned(),
        size: plugin.size,
        sha1: id(plugin.sha256),
        addresses: vec![plugin.address.to_owned()],
        sha256: Some(plugin.sha256.to_owned()),
        ..Download::default()
    };
    let newer = (page == NETCODE_PLUS).then(current).flatten();
    Some(Details {
        page: page.to_owned(),
        downloads: vec![newer.unwrap_or(known)],
        pictures: Vec::new(),
    })
}

/// The NetcodePlus of today, if its makers can be asked.
pub(super) fn current() -> Option<Download> {
    let list = web::fetch(LIST, 4 * 1024 * 1024).ok()?;
    let signature = web::fetch(&format!("{LIST}.minisig"), 4096).ok()?;
    if !is_signed(&list, std::str::from_utf8(&signature).ok()?, KEY) {
        return None;
    }
    read(&list)
}

/// Whether a file has a signature in the form of minisign: two letters for
/// the kind, eight bytes to tell keys apart, and then the thing itself.
fn is_signed(bytes: &[u8], signature: &str, key: &str) -> bool {
    let check = || {
        let key = BASE64_STANDARD.decode(key).ok()?;
        let line = signature.lines().nth(1)?;
        let signature = BASE64_STANDARD.decode(line.trim()).ok()?;
        let key_id = key.strip_prefix(b"Ed")?;
        // Of the sum of the file, not of the file.
        let signed = signature.strip_prefix(b"ED")?;
        if key_id.get(..8)? != signed.get(..8)? {
            return None;
        }
        let key = VerifyingKey::from_bytes(key_id[8..].try_into().ok()?).ok()?;
        let signature = Signature::from_slice(&signed[8..]).ok()?;
        key.verify_strict(&Blake2b512::digest(bytes), &signature)
            .ok()
    };
    check().is_some()
}

fn read(list: &[u8]) -> Option<Download> {
    #[derive(Deserialize)]
    struct List {
        channels: Channels,
    }
    #[derive(Deserialize)]
    struct Channels {
        stable: Channel,
    }
    #[derive(Deserialize)]
    struct Channel {
        plugin: Current,
    }
    #[derive(Deserialize)]
    struct Current {
        version: u32,
        url: String,
        sha256: String,
        size_bytes: u64,
    }
    let Current {
        version,
        url,
        sha256,
        size_bytes,
    } = serde_json::from_slice::<List>(list)
        .ok()?
        .channels
        .stable
        .plugin;
    let is_sum = sha256.len() == 64
        && sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    // An old list, played back to us, is signed as well.
    if !url.starts_with(STORE) || !is_sum || version < version_of(PLUGINS[0].name)? {
        return None;
    }
    Some(Download {
        title: format!("NetcodePlus {version}"),
        file: format!("NetcodePlus-{version}.zip"),
        size: size_bytes,
        sha1: id(&sha256),
        addresses: vec![url],
        sha256: Some(sha256),
        ..Download::default()
    })
}

/// The number behind the name of a version of NetcodePlus.
pub(super) fn version_of(name: &str) -> Option<u32> {
    name.rsplit(['-', ' '])
        .next()?
        .trim_end_matches(".zip")
        .parse()
        .ok()
}

/// What a player needs out of the archive of a plugin: not what servers on
/// other systems and the editor use.
pub(super) fn sort(page: &str, unpacked: &Path) -> io::Result<sort::Result> {
    let mut result = sort::Result::default();
    let Some(plugin) = find(page) else {
        return Ok(result);
    };
    sort::walk(unpacked, &mut |path| {
        let Ok(within) = path.strip_prefix(unpacked) else {
            return;
        };
        let whole = Path::new(plugin.within).join(within);
        let Ok(inside) = whole.strip_prefix(PROJECT) else {
            return;
        };
        let names: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
        let Some((name, folders)) = names.split_last() else {
            return;
        };
        let small = name.to_lowercase();
        let wanted = small.ends_with(".uplugin")
            || small.ends_with(".pak")
            || small.starts_with("ue4-") && small.ends_with("-win64-shipping.dll")
            || folders.iter().any(|folder| folder == "Resources");
        if wanted && folders.first().is_some_and(|one| FOLDERS.contains(&&**one)) {
            result.files.push(Sorted {
                from: path.to_owned(),
                folder: folders.join("/"),
                name: name.to_string(),
            });
        }
    });
    Ok(result)
}

/// The folder a piece is laid from, if it is one of a plugin.
pub(super) fn root(game: &str, place: &Place, folder: &str) -> Option<PathBuf> {
    let first = folder.split('/').next()?;
    (game == UT4 && FOLDERS.contains(&first)).then(|| place.install_dir.join(PROJECT))
}

/// Takes away what is left empty of the folders of a plugin.
pub(super) fn clear<'a>(root: &Path, folders: impl Iterator<Item = &'a str>) {
    for folder in folders {
        let mut parts: Vec<&str> = folder.split('/').collect();
        // Never the folder of the game they are all in.
        while parts.len() > 1 && !parts.ends_with(&["Paks"]) {
            if fs::remove_dir(root.join(parts.join("/"))).is_err() {
                break;
            }
            parts.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Of the makers' own list, 2026-12-16; the file itself is not kept here.
    const KEY_OF_A_TEST: [u8; 32] = [7; 32];

    fn signed(bytes: &[u8]) -> (String, String) {
        use ed25519_dalek::{Signer, SigningKey};
        let key = SigningKey::from_bytes(&KEY_OF_A_TEST);
        let id = [1, 2, 3, 4, 5, 6, 7, 8];
        let signature = key.sign(&Blake2b512::digest(bytes)).to_bytes();
        let line = BASE64_STANDARD.encode([b"ED".as_slice(), &id, &signature].concat());
        let public = key.verifying_key().to_bytes();
        (
            format!("untrusted comment: x\n{line}\ntrusted comment: y\nz\n"),
            BASE64_STANDARD.encode([b"Ed".as_slice(), &id, &public].concat()),
        )
    }

    #[test]
    fn only_a_signed_list_counts() {
        let (signature, key) = signed(b"list");
        assert!(is_signed(b"list", &signature, &key));
        assert!(!is_signed(b"lisT", &signature, &key));
        assert!(!is_signed(b"list", &signature, KEY));
        assert!(!is_signed(b"list", "", &key));
        assert!(!is_signed(b"list", "x\nRUQ=\n", &key));
    }

    #[test]
    fn the_list_names_the_current_version() {
        let list = |version: u32, url: &str| {
            format!(
                r#"{{"channels":{{"stable":{{"paks":{{}},"plugin":{{"version":{version},"url":"{url}",
                "sha256":"{}","size_bytes":5}}}}}}}}"#,
                "ab".repeat(32)
            )
        };
        let good = format!("{STORE}plugin-latest/NetcodePlus-330.zip");
        let found = read(list(330, &good).as_bytes()).unwrap();
        assert_eq!(found.title, "NetcodePlus 330");
        assert_eq!(found.sha1.len(), 40);
        assert_eq!(read(list(328, &good).as_bytes()), None);
        assert_eq!(
            read(list(330, "https://example.org/x.zip").as_bytes()),
            None
        );
        assert_eq!(read(b"{}"), None);
        assert_eq!(version_of("NetcodePlus-329.zip"), Some(329));
        assert_eq!(version_of("UltiCross 1.0"), None);
    }

    #[test]
    fn a_player_gets_the_parts_for_players() {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "NetcodePlus.uplugin",
            "Binaries/Win64/UE4-NetcodePlus-Win64-Shipping.dll",
            "Binaries/Win64/UE4-NetcodePlus-Win64-Shipping.pdb",
            "Binaries/Win64/UE4Server-NetcodePlus-Win64-Shipping.dll",
            "Resources/Hud/a.png",
            "tools/update-hub.sh",
        ] {
            let file = dir.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "x").unwrap();
        }
        let names = |page| {
            let mut all: Vec<_> = sort(page, dir.path())
                .unwrap()
                .files
                .into_iter()
                .map(|one| format!("{}/{}", one.folder, one.name))
                .collect();
            all.sort();
            all
        };
        assert_eq!(
            names(NETCODE_PLUS),
            [
                "Plugins/NetcodePlus/Binaries/Win64/UE4-NetcodePlus-Win64-Shipping.dll",
                "Plugins/NetcodePlus/NetcodePlus.uplugin",
                "Plugins/NetcodePlus/Resources/Hud/a.png",
            ]
        );
        // Its archive would have to name the folder of the game.
        assert!(names(ULTI_CROSS).is_empty());
    }
}
