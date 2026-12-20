// SPDX-License-Identifier: GPL-3.0-only

//! The free packs the makers of the games gave out themselves and the
//! installers of today do not bring. Many mods and maps count on them. The
//! Unreal Archive keeps them among the patches, on pages without a checksum,
//! so what its stores hold is written down here.

use super::archive::{Details, Download, Entry, Kind};
use super::index::Bringer;

/// Only these two have what is kept there for a game.
const STORES: [&str; 2] = [
    "https://unreal-archive-files-eu.s3.de.io.cloud.ovh.net/",
    "https://unreal-archive-files-na.s3.ca-east-tor.io.cloud.ovh.net/",
];

struct Pack {
    game: &'static str,
    page: &'static str,
    name: &'static str,
    kind: Kind,
    author: &'static str,
    date: &'static str,
    /// As it lies in the stores.
    address: &'static str,
    size: u64,
    sha1: &'static str,
    /// What others ask for out of it, in small letters.
    packages: &'static [&'static str],
}

const PACKS: [Pack; 5] = [
    Pack {
        game: "ut99",
        page: "unreal-tournament/patches-updates/bonus-packs/bonus-pack-4/index.html",
        name: "Bonus Pack 4",
        kind: Kind::Pack,
        author: "Epic Games",
        date: "2000-12-22",
        address: "Unreal%20Tournament/patches-updates/bonus-packs/utbonuspack4-zip.zip",
        size: 14_017_081,
        sha1: "54ed1aa1344cdf614f6bb700cde5a47e03352baf",
        packages: &["factory", "sgtech1"],
    },
    Pack {
        game: "ut2003",
        page: "unreal-tournament-2003/patches-updates/bonus-packs/epic-bonus-pack/index.html",
        name: "Epic Bonus Pack",
        kind: Kind::Gametype,
        author: "Epic Games",
        date: "2003-03-11",
        address: "Unreal%20Tournament%202003/patches-updates/bonus-packs/Unreal%20Tournament%202003%20Epic%20Bonus%20Pack.zip",
        size: 156_119_550,
        sha1: "9adfe0325f58360bf22c7ce31938b675a93ac250",
        packages: &[
            "bonuspack",
            "cp_mechstaticpack1",
            "mechstandard",
            "oggplayer",
            "skaarjpack",
            "skaarjpack_rc",
        ],
    },
    Pack {
        game: "ut2003",
        page: "unreal-tournament-2003/patches-updates/bonus-packs/digital-extremes-bonus-pack/index.html",
        name: "Digital Extremes Bonus Pack",
        kind: Kind::Pack,
        author: "Digital Extremes",
        date: "2003-01-31",
        address: "Unreal%20Tournament%202003/patches-updates/bonus-packs/Unreal%20Tournament%202003%20DE%20Bonus%20Pack%20(NO%20UT2MOD).zip",
        size: 76_915_910,
        sha1: "73b9e2fcfa358db82df0d0f7e811360080f04f78",
        packages: &[
            "bp_arch1",
            "debonusmeshes",
            "debonustextures",
            "debpchecker",
            "elecfeildsshine",
            "lavaskyx",
            "xceptthree",
        ],
    },
    Pack {
        game: "ut2004",
        page: "unreal-tournament-2004/patches-updates/bonus-packs/xp-bonus-maps/index.html",
        name: "Onslaught Bonus Maps",
        kind: Kind::Pack,
        author: "Epic Games",
        date: "2004-04-03",
        address: "Unreal%20Tournament%202004/patches-updates/bonus-packs/UT2004-ONSBonusMapPack.zip",
        size: 11_018_471,
        sha1: "8289029501eca2764e75ea49a2423de2fbc13794",
        packages: &[],
    },
    Pack {
        game: "ut3",
        page: "unreal-tournament-3/patches-updates/bonus-packs/titan-pack/index.html",
        name: "Titan Pack",
        kind: Kind::Pack,
        author: "Epic Games",
        date: "2009-03-19",
        address: "Unreal%20Tournament%203/patches-updates/bonus-packs/UT3TitanPack.exe",
        size: 960_600_988,
        sha1: "28d1d2251cc7bacd223f5f6355fcaabbb3c3be6a",
        packages: &[],
    },
];

/// The setup inside the pack of Epic is a zip behind a small program, which
/// is not started.
pub(super) fn is_setup(name: &str) -> bool {
    name.eq_ignore_ascii_case("ut2003-epicbonuspack1.exe")
}

/// Where the archive begins in a setup that has more program before it than
/// is looked through.
pub(super) fn archive_in(name: &str) -> Option<u64> {
    (name == "UT3TitanPack.exe").then_some(182_784)
}

pub(super) fn details(page: &str) -> Option<Details> {
    let pack = PACKS.iter().find(|pack| pack.page == page)?;
    let addresses = STORES
        .iter()
        .map(|store| format!("{store}managed/{}", pack.address));
    Some(Details {
        page: page.to_owned(),
        downloads: vec![Download {
            title: pack.name.to_owned(),
            file: pack.file(),
            size: pack.size,
            sha1: pack.sha1.to_owned(),
            addresses: addresses.collect(),
            ..Download::default()
        }],
        pictures: Vec::new(),
    })
}

impl Pack {
    fn file(&self) -> String {
        let name = self.address.rsplit('/').next().unwrap_or_default();
        name.replace("%20", " ")
    }
}

/// The packs that bring one of these packages.
pub(super) fn bringing(game: &str, packages: &[String]) -> Vec<Bringer> {
    let brought = |pack: &Pack| -> Vec<String> {
        let has = |name: &&String| pack.packages.contains(&name.to_lowercase().as_str());
        packages.iter().filter(has).cloned().collect()
    };
    PACKS
        .iter()
        .filter(|pack| pack.game == game)
        .map(|pack| (pack, brought(pack)))
        .filter(|(_, packages)| !packages.is_empty())
        .map(|(pack, packages)| Bringer {
            entry: Entry {
                page: pack.page.to_owned(),
                name: pack.name.to_owned(),
                kind: pack.kind,
                author: pack.author.to_owned(),
                date: pack.date.to_owned(),
                description: String::new(),
                picture: None,
                game: None,
                link: None,
                source: None,
                adult: false,
            },
            sha1: pack.sha1.to_owned(),
            size: pack.size,
            packages,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_mod_lacks_is_found_in_the_packs() {
        let lacks = ["SkaarjPack", "MechStandard", "Nothing"].map(str::to_owned);
        let found = bringing("ut2003", &lacks);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].packages, ["SkaarjPack", "MechStandard"]);
        let details = details(&found[0].entry.page).unwrap();
        assert_eq!(details.downloads[0].sha1, found[0].sha1);
        assert!(bringing("ut2004", &lacks).is_empty());
    }

    #[test]
    fn a_pack_is_found_by_its_page() {
        for pack in &PACKS {
            let details = details(pack.page).unwrap();
            assert!(!details.downloads[0].file.contains(['%', '/']));
        }
        let titan = details(PACKS[4].page).unwrap();
        assert!(archive_in(&titan.downloads[0].file).is_some());
    }
}
