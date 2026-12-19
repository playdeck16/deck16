// SPDX-License-Identifier: GPL-3.0-only

//! UT Custom Content (utcustomcontent.com), where the community keeps maps,
//! mutators and game modes for the Unreal Tournament of 2014. The Unreal
//! Archive has none for it.
//!
//! The site gives its whole list and what it knows about one thing as JSON,
//! and the package itself under the number of its version. A package counts
//! only with the MD5 the site names, the one the game itself goes by.

use serde::Deserialize;

use super::archive::{Details, Download, Entry, Found, Kind, Wish};
use super::ModError;
use crate::web;

const SITE: &str = "https://utcustomcontent.com/";
/// How the pages of its things begin here: `cc/1840`.
const PAGE: &str = "cc/";
/// Where it keeps pictures; the rest are on sites of somebody else.
const PICTURES: &str = "/ct-image/";

const MAX_LIST: u64 = 8 * 1024 * 1024;
const MAX_PAGE: u64 = 4 * 1024 * 1024;
const FRESH: usize = 24;

/// What the site calls a kind, and what it is here.
const KINDS: [(&str, Kind); 3] = [
    ("MAP", Kind::Map),
    ("MUTATOR", Kind::Mutator),
    ("GAMEMODE", Kind::Gametype),
];

pub fn knows(game: &str) -> bool {
    game == super::later::UT4
}

/// The number in the page of one of its things.
pub fn number(page: &str) -> Option<u64> {
    let number = page.strip_prefix(PAGE)?;
    (number.len() < 10 && number.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| number.parse().ok())
        .flatten()
}

/// The address of a page, for opening it in a browser. The site shows the
/// right thing under any of its kinds.
pub fn address(page: &str) -> Option<String> {
    number(page).map(|number| format!("{SITE}map/{number}"))
}

/// The name Deck16 can fetch a picture by, see
/// [`picture_address`](super::archive::picture_address). The small one a
/// list names has a larger one beside it.
fn picture(address: &str) -> Option<String> {
    let name = address.strip_prefix(PICTURES)?;
    let name = format!("c/{}", name.replace(".thumb.", ".media."));
    super::archive::picture_address(&name).map(|_| name)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Thing {
    id: u64,
    name: String,
    content_type: String,
    #[serde(default)]
    creator: Option<String>,
    #[serde(default)]
    image: Option<String>,
    /// Milliseconds since 1970.
    #[serde(default)]
    add_date: i64,
    #[serde(default)]
    last_update: i64,
    /// It came with the game.
    #[serde(default)]
    stock: bool,
    #[serde(default)]
    gametypes: Vec<Mode>,
}

#[derive(Deserialize)]
struct Mode {
    #[serde(default)]
    name: String,
}

impl Thing {
    fn entry(self) -> Option<Entry> {
        let kind = KINDS.iter().find(|(name, _)| *name == self.content_type)?.1;
        let modes: Vec<String> = self.gametypes.into_iter().map(|mode| mode.name).collect();
        let page = format!("{PAGE}{}", self.id);
        Some(Entry {
            link: address(&page),
            page,
            name: self.name.trim().to_owned(),
            kind,
            author: self.creator.unwrap_or_default().trim().to_owned(),
            date: month(self.add_date),
            description: modes.join(", "),
            picture: self.image.as_deref().and_then(picture),
            game: Some(super::later::UT4.to_owned()),
            source: Some("utcc".to_owned()),
            adult: false,
        })
    }
}

/// `2017-01` from milliseconds since 1970.
fn month(milliseconds: i64) -> String {
    if milliseconds <= 0 {
        return String::new();
    }
    // Days since 1970-01-01 as a date, in the calendar of today.
    let days = milliseconds / 86_400_000 + 719_468;
    let era = days / 146_097;
    let day = days - era * 146_097;
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let in_year = day - (365 * year + year / 4 - year / 100);
    let month = (5 * in_year + 2) / 153;
    let (year, month) = match month {
        0..=9 => (year + era * 400, month + 3),
        _ => (year + era * 400 + 1, month - 9),
    };
    format!("{year:04}-{month:02}")
}

fn list(kind: &str) -> Result<Vec<Thing>, ModError> {
    let bytes = web::fetch(&format!("{SITE}content/all?type={kind}"), MAX_LIST)?;
    in_list(&bytes)
}

fn in_list(bytes: &[u8]) -> Result<Vec<Thing>, ModError> {
    #[derive(Deserialize)]
    struct Answer {
        content: Vec<serde_json::Value>,
    }
    let answer: Answer =
        serde_json::from_slice(bytes).map_err(|_| ModError::Unreadable("utcc list"))?;
    let things = answer.content.into_iter();
    Ok(things
        .filter_map(|thing| serde_json::from_value::<Thing>(thing).ok())
        .filter(|thing| !thing.stock)
        .collect())
}

/// Searches the site, for a Deck16 without the index of mods.
pub fn search(wish: &Wish) -> Result<Found, ModError> {
    let mut things = Vec::new();
    for (name, kind) in KINDS {
        if wish.kind.is_none_or(|wanted| wanted == kind) {
            things.extend(list(name)?);
        }
    }
    Ok(among(things, wish))
}

fn among(mut things: Vec<Thing>, wish: &Wish) -> Found {
    let words: Vec<String> = wish
        .words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    things.retain(|thing| {
        let said = format!(
            "{} {}",
            thing.name,
            thing.creator.as_deref().unwrap_or_default()
        );
        let said = said.to_lowercase();
        words.iter().all(|word| said.contains(word))
    });
    // What shows itself first, then the newest.
    things.sort_by_key(|thing| {
        let seen = thing.image.as_deref().and_then(picture).is_some();
        (!seen, -thing.last_update)
    });
    let entries: Vec<Entry> = things.into_iter().filter_map(Thing::entry).collect();
    Found {
        total: entries.len() as u32,
        entries: entries
            .into_iter()
            .skip(wish.offset as usize)
            .take(wish.limit.clamp(1, 60) as usize)
            .collect(),
    }
}

/// What came last.
pub fn news() -> Result<Vec<Entry>, ModError> {
    let mut things = list("MAP")?;
    things.sort_by_key(|thing| -thing.add_date);
    let entries = things.into_iter().filter_map(Thing::entry);
    // Shown as a shelf of pictures, and every third has none.
    let entries = entries.filter(|entry| entry.picture.is_some());
    Ok(entries.take(FRESH).collect())
}

pub fn details(page: &str) -> Result<Details, ModError> {
    let number = number(page).ok_or_else(|| ModError::Unknown(page.to_owned()))?;
    let bytes = web::fetch(&format!("{SITE}content/{number}/data"), MAX_PAGE)?;
    in_details(page, &bytes)
}

fn in_details(page: &str, bytes: &[u8]) -> Result<Details, ModError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Answer {
        content: Content,
        #[serde(default)]
        versions: Vec<Version>,
        #[serde(default)]
        media: Vec<Media>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Content {
        #[serde(default)]
        latest_version: Option<Latest>,
    }
    #[derive(Deserialize)]
    struct Latest {
        id: u64,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Version {
        id: u64,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        release_date: i64,
        #[serde(default)]
        broken: bool,
        /// Only there if the site keeps the package itself.
        #[serde(default)]
        pak_file: Option<Pak>,
        #[serde(default)]
        ini_config: Option<Config>,
    }
    #[derive(Deserialize)]
    struct Pak {
        #[serde(default)]
        size: u64,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Config {
        #[serde(default)]
        package_name: Option<String>,
        #[serde(default)]
        check_sum: Option<String>,
    }
    #[derive(Deserialize)]
    struct Media {
        #[serde(default)]
        data: Option<String>,
    }
    let Answer {
        content,
        mut versions,
        media,
    } = serde_json::from_slice(bytes).map_err(|_| ModError::Unreadable("utcc page"))?;
    let latest = content.latest_version.map(|latest| latest.id);
    versions.sort_by_key(|one| (one.broken, Some(one.id) != latest, -one.release_date));
    let downloads = versions.into_iter().filter_map(|one| {
        let pak = one.pak_file?;
        let config = one.ini_config?;
        let md5 = config.check_sum?.to_ascii_lowercase();
        if md5.len() != 32 || !md5.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        // It becomes the name of a file, and the game asks for an ending.
        let name = config.package_name?;
        let name = name.strip_suffix(".pak").unwrap_or(&name);
        let plain = !name.is_empty()
            && name.len() < 120
            && !name.starts_with('.')
            && !name
                .chars()
                .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c));
        plain.then(|| Download {
            title: one.name.unwrap_or_default(),
            file: format!("{name}.pak"),
            size: pak.size,
            // Names it in the library like a SHA-1 does the others.
            sha1: format!("00000000{md5}"),
            md5: Some(md5),
            addresses: vec![format!("{SITE}version/{}/file", one.id)],
            ..Download::default()
        })
    });
    let mut pictures: Vec<String> = Vec::new();
    for one in media {
        let name = one.data.as_deref().and_then(picture);
        pictures.extend(name.filter(|name| !pictures.contains(name)));
    }
    pictures.truncate(16);
    Ok(Details {
        page: page.to_owned(),
        downloads: downloads.collect(),
        pictures,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"{"content":[
        {"id":41,"name":"DM-Old","contentType":"MAP","stock":false,"creator":"Ann","addDate":1479999298000,
         "lastUpdate":1506094980000,"image":"https://elsewhere.example/a.png","gametypes":[{"id":8,"name":"Duel","code":"DUEL"}]},
        {"id":1840,"name":"DM-New ","contentType":"MAP","stock":false,"creator":"Bob","addDate":1731455665000,
         "lastUpdate":5,"image":"/ct-image/1840/media/ab.thumb.png","gametypes":[]},
        {"id":2,"name":"DM-Outpost23","contentType":"MAP","stock":true},
        {"id":"no","name":3},
        {"id":9,"name":"Config","contentType":"TOOL"}],
        "recentAdded":[]}"#;

    #[test]
    fn the_list_becomes_entries() {
        let all = |words: &str| {
            let wish = Wish {
                game: "ut4".to_owned(),
                words: words.to_owned(),
                limit: 10,
                ..Wish::default()
            };
            among(in_list(LIST.as_bytes()).unwrap(), &wish).entries
        };
        let entries = all("");
        // The one with a picture comes first, what is of the game not at all.
        let names: Vec<&str> = entries.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["DM-New", "DM-Old"]);
        assert_eq!(
            entries[0].picture.as_deref(),
            Some("c/1840/media/ab.media.png")
        );
        assert_eq!(entries[0].page, "cc/1840");
        assert_eq!(entries[0].date, "2024-11");
        assert_eq!(
            (&*entries[1].date, &*entries[1].description),
            ("2016-11", "Duel")
        );
        assert_eq!(entries[1].picture, None);
        assert_eq!(all("ann old").len(), 1);
        assert_eq!(all("ann new").len(), 0);
    }

    #[test]
    fn a_page_gives_the_packages_with_their_sums() {
        let md5 = "a19bc395e074b0748b2117bbe4b89d0b";
        let version = |id: u32, name: &str, sum: &str, more: &str| {
            format!(
                r#"{{"id":{id},"name":"v{id}","releaseDate":{id},"broken":false,
                "iniConfig":{{"packageName":"{name}","checkSum":"{sum}"}}{more}}}"#
            )
        };
        let pak = r#","pakFile":{"id":1,"size":376015209}"#;
        let page = format!(
            r#"{{"content":{{"latestVersion":{{"id":3}}}},"versions":[{},{},{},{},{}],
            "media":[{{"data":"/ct-image/1/media/x.media.jpg"}},{{"data":"https://youtu.be/x"}}]}}"#,
            version(3, "DM-New-WindowsNoEditor", md5, pak),
            version(4, "DM-Beta.pak", md5, pak),
            version(5, "DM-Gone", md5, ""),
            version(6, "../DM-Bad", md5, pak),
            version(7, "DM-NoSum", "", pak),
        );
        let details = in_details("cc/1", page.as_bytes()).unwrap();
        let files: Vec<&str> = details.downloads.iter().map(|one| &*one.file).collect();
        assert_eq!(files, ["DM-New-WindowsNoEditor.pak", "DM-Beta.pak"]);
        let first = &details.downloads[0];
        assert_eq!(first.sha1.len(), 40);
        assert_eq!(first.md5.as_deref(), Some(md5));
        assert_eq!(
            first.addresses,
            ["https://utcustomcontent.com/version/3/file"]
        );
        assert_eq!(details.pictures, ["c/1/media/x.media.jpg"]);
    }

    #[test]
    fn only_a_number_names_a_page() {
        assert_eq!(
            address("cc/1840").as_deref(),
            Some("https://utcustomcontent.com/map/1840")
        );
        for page in ["cc/", "cc/1/2", "cc/..", "1840", "cc/12345678901"] {
            assert_eq!(address(page), None, "{page}");
        }
    }
}
