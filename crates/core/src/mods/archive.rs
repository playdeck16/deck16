// SPDX-License-Identifier: GPL-3.0-only

//! Looking things up in the Unreal Archive (unrealarchive.org), the place
//! where the community keeps maps, mutators, skins and whole mods.
//!
//! The archive has a search of its own and a page for each thing. Deck16
//! asks the search with words of the user and reads the page for what is
//! needed to fetch it. Both are somebody else's: whatever comes from there
//! is taken apart carefully, addresses lead only to the archive's own
//! stores, and a file counts only with the checksum the page names.

use serde::{Deserialize, Serialize, Serializer};

use super::ModError;
use crate::web;

const SITE: &str = "https://unrealarchive.org/";
const SEARCH: &str = "https://unrealarchive.org/search/api/ua/search";
const NEWS: &str = "https://unrealarchive.org/latest/feed.xml";
/// Where the archive keeps its pictures.
const PICTURES: &str = "https://unreal-archive-img.s3.sgp.io.cloud.ovh.net/";
/// The stores of the archive, best first. The other mirrors a page names
/// belong to somebody else, and several of them are without encryption.
const STORES: [&str; 4] = [
    "https://unreal-archive-files-eu.s3.de.io.cloud.ovh.net/",
    "https://unreal-archive-files-na.s3.ca-east-tor.io.cloud.ovh.net/",
    "https://unrealarchiveusa.blob.core.windows.net/",
    "https://unrealarchivesgp.blob.core.windows.net/",
];

const MAX_ANSWER: u64 = 2 * 1024 * 1024;
const MAX_PAGE: u64 = 8 * 1024 * 1024;
/// How many results are asked for at most in one go.
const MOST: u32 = 60;

/// A game as the archive knows it.
pub(crate) struct Shelf {
    /// The name it has there.
    name: &'static str,
    /// What its addresses begin with.
    slug: &'static str,
    /// How the search is told to look only there. "Unreal Tournament" alone
    /// would find the later ones as well.
    query: &'static str,
}

pub(super) fn shelf(game: &str) -> Option<Shelf> {
    let (name, slug, query) = match game {
        "unreal" => (
            "Unreal",
            "unreal",
            "@game:Unreal -@game:Tournament -@game:2",
        ),
        "ut99" => (
            "Unreal Tournament",
            "unreal-tournament",
            "@game:\"Unreal Tournament\" -@game:(2004|2003|3)",
        ),
        "ut2003" => (
            "Unreal Tournament 2003",
            "unreal-tournament-2003",
            "@game:\"Unreal Tournament 2003\"",
        ),
        "ut2004" => (
            "Unreal Tournament 2004",
            "unreal-tournament-2004",
            "@game:\"Unreal Tournament 2004\"",
        ),
        "ut3" => (
            "Unreal Tournament 3",
            "unreal-tournament-3",
            "@game:\"Unreal Tournament 3\"",
        ),
        _ => return None,
    };
    Some(Shelf { name, slug, query })
}

/// What kind of thing it is. The names are the archive's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Gametype,
    Mutator,
    Map,
    Pack,
    Skin,
    Model,
    Voice,
}

impl Kind {
    const ALL: [Kind; 7] = [
        Kind::Gametype,
        Kind::Mutator,
        Kind::Map,
        Kind::Pack,
        Kind::Skin,
        Kind::Model,
        Kind::Voice,
    ];

    fn name(self) -> &'static str {
        match self {
            Kind::Gametype => "Game Type",
            Kind::Mutator => "Mutator",
            Kind::Map => "Map",
            Kind::Pack => "Map Pack",
            Kind::Skin => "Skin",
            Kind::Model => "Model",
            Kind::Voice => "Voice",
        }
    }

    fn query(self) -> String {
        match self {
            Kind::Map => "@type:Map -@type:Pack".to_owned(),
            other => format!("@type:\"{}\"", other.name()),
        }
    }

    fn named(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The kind from an address, where the folder says it.
    pub fn in_page(page: &str) -> Option<Kind> {
        Some(match page.split('/').nth(1)? {
            "gametypes" => Kind::Gametype,
            "mutators" => Kind::Mutator,
            "maps" => Kind::Map,
            "mappacks" => Kind::Pack,
            "skins" => Kind::Skin,
            "models" => Kind::Model,
            "voices" => Kind::Voice,
            _ => return None,
        })
    }
}

/// One thing in the archive, as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Its page: the address without the name of the site. Names it here.
    pub page: String,
    pub name: String,
    pub kind: Kind,
    #[serde(serialize_with = "shown")]
    pub author: String,
    /// `2002-09`, or only a year, or nothing.
    pub date: String,
    #[serde(serialize_with = "shown")]
    pub description: String,
    /// The name of its picture for [`picture_address`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// The game it is for, where a search went over all games.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    /// Its page on the site it comes from, for opening in a browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// That site: unrealarchive, utcc, gamebanana or moddb.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// Words of an author as Deck16 hands them on: without mail addresses.
fn shown<S: Serializer>(words: &str, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&without_addresses(words))
}

/// Takes mail addresses out. Many wrote theirs into a map twenty years ago
/// and never thought of a list that everybody carries around. An @ that only
/// decorates a name stays.
fn without_addresses(words: &str) -> String {
    let mut left = String::from(words);
    let mut from = 0;
    while let Some(at) = left[from..].find('@').map(|at| at + from) {
        let part = |c: char| c.is_ascii_alphanumeric() || "._%+-".contains(c);
        let start = left[..at].trim_end_matches(part).len();
        let host = &left[at + 1..];
        let end = host.len() - host.trim_start_matches(part).len();
        let end = at
            + 1
            + host[..end]
                .trim_end_matches(['.', '-', '_', '%', '+'])
                .len();
        let ending = left[at + 1..end].rsplit_once('.').map(|(_, ending)| ending);
        let real = start < at
            && ending.is_some_and(|e| e.len() >= 2 && e.bytes().all(|b| b.is_ascii_alphabetic()));
        if !real {
            from = at + 1;
            continue;
        }
        let (mut a, mut b) = (start, end);
        let around = (left[..a].chars().next_back(), left[b..].chars().next());
        if matches!(
            around,
            (Some('('), Some(')')) | (Some('<'), Some('>')) | (Some('['), Some(']'))
        ) {
            (a, b) = (a - 1, b + 1);
        }
        if left[..a].ends_with(' ')
            && (left[b..].is_empty() || left[b..].starts_with([' ', '.', ',']))
        {
            a -= 1;
        }
        left.replace_range(a..b, "");
        from = a;
    }
    if left == words {
        return left;
    }
    left.trim_matches([' ', ',', ':', '/', '-']).to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    /// How many there are altogether.
    pub total: u32,
    pub entries: Vec<Entry>,
}

/// What the user looks for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Wish {
    pub game: String,
    #[serde(default)]
    pub kind: Option<Kind>,
    /// Another kind that belongs to it. Only the index knows two at once.
    #[serde(default)]
    pub also: Option<Kind>,
    #[serde(default)]
    pub words: String,
    #[serde(default)]
    pub offset: u32,
    #[serde(default)]
    pub limit: u32,
}

/// The question for the archive's search. Of what the user typed only
/// letters and digits go in, so that nothing in it means anything there.
fn question(wish: &Wish, shelf: &Shelf) -> String {
    let mut parts = vec![shelf.query.to_owned()];
    parts.extend(wish.kind.map(Kind::query));
    let words: Vec<String> = wish
        .words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() > 1)
        .take(6)
        .map(|word| format!("*{}*", word.to_lowercase()))
        .collect();
    if !words.is_empty() {
        let words = words.join(" ");
        parts.push(format!(
            "((@name:({words}))|(@author:({words}))|(@keywords:({words})))"
        ));
    }
    parts.join(" ")
}

pub(super) fn search(wish: &Wish) -> Result<Found, ModError> {
    let shelf = shelf(&wish.game).ok_or_else(|| ModError::NoShelf(wish.game.clone()))?;
    let address = format!(
        "{SEARCH}?q={}&offset={}&limit={}",
        encoded(&question(wish, &shelf)),
        wish.offset,
        wish.limit.clamp(1, MOST)
    );
    found(&web::fetch(&address, MAX_ANSWER)?, &shelf)
}

fn found(answer: &[u8], shelf: &Shelf) -> Result<Found, ModError> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(rename = "totalResults", default)]
        total: u32,
        #[serde(default)]
        docs: Vec<Doc>,
    }
    #[derive(Deserialize)]
    struct Doc {
        fields: Fields,
    }
    #[derive(Deserialize)]
    #[serde(default)]
    #[derive(Default)]
    struct Fields {
        name: String,
        author: String,
        date: String,
        description: String,
        game: String,
        image: String,
        #[serde(rename = "type")]
        kind: String,
        url: String,
    }
    let answer: Answer =
        serde_json::from_slice(answer).map_err(|_| ModError::Unreadable("search"))?;
    let entries = answer
        .docs
        .into_iter()
        .filter_map(|Doc { fields }| {
            let plain = |text: &str| text.replace('\\', "").trim().to_owned();
            Some(Entry {
                page: page(&fields.url).filter(|_| fields.game == shelf.name)?,
                name: plain(&fields.name),
                kind: Kind::named(&fields.kind)?,
                author: plain(&fields.author),
                date: plain(&fields.date),
                description: plain(&fields.description),
                picture: picture(&fields.image),
                game: None,
                link: None,
                source: None,
            })
        })
        .collect();
    Ok(Found {
        total: answer.total,
        entries,
    })
}

/// What came to the archive last, for one game.
pub(super) fn news(game: &str) -> Result<Vec<Entry>, ModError> {
    let shelf = shelf(game).ok_or_else(|| ModError::NoShelf(game.to_owned()))?;
    let feed = web::fetch(NEWS, MAX_ANSWER)?;
    Ok(in_feed(&String::from_utf8_lossy(&feed), &shelf))
}

fn in_feed(feed: &str, shelf: &Shelf) -> Vec<Entry> {
    feed.split("<item>")
        .skip(1)
        .filter_map(|item| {
            let page = page(between(item, "<link>", "</link>")?)?;
            if !page.starts_with(&format!("{}/", shelf.slug)) {
                return None;
            }
            let title = text(between(item, "<title>", "</title>")?);
            let description = between(item, "<p>", "</p>").map(text).unwrap_or_default();
            let author = description
                .rsplit_once(", created by ")
                .map(|(_, author)| author.to_owned())
                .unwrap_or_default();
            Some(Entry {
                kind: Kind::in_page(&page)?,
                name: title.split_once(" - ")?.1.to_owned(),
                author,
                date: between(item, "<pubDate>", "</pubDate>")
                    .and_then(|date| date.get(..10))
                    .unwrap_or_default()
                    .to_owned(),
                description,
                picture: between(item, "<enclosure url=\"", "\"").and_then(picture),
                page,
                game: None,
                link: None,
                source: None,
            })
        })
        .collect()
}

/// A file inside something, as its page lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Packed {
    pub name: String,
    /// As the page writes it, `1.1 MB`.
    pub size: String,
}

/// One of the files something can be had as.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Download {
    pub title: String,
    pub file: String,
    /// About as many bytes; the page gives it rounded.
    pub size: u64,
    pub sha1: String,
    pub files: Vec<Packed>,
    /// Further packages it needs and does not bring along.
    pub needs: Vec<String>,
    #[serde(skip)]
    pub(super) addresses: Vec<String>,
    /// Where a site goes by this sum instead; the other one then only names
    /// the file.
    #[serde(skip)]
    pub(super) md5: Option<String>,
    /// Where the makers give this better one, the first is its beginning.
    #[serde(skip)]
    pub(super) sha256: Option<String>,
}

/// What the page of something says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Details {
    pub page: String,
    /// The best one for this machine comes first.
    pub downloads: Vec<Download>,
    pub pictures: Vec<String>,
}

/// Reads the page of something, and for a mod the page of its releases.
pub(super) fn details(page: &str) -> Result<Details, ModError> {
    details_with(page, &|page| {
        let bytes = web::fetch(&format!("{SITE}{page}"), MAX_PAGE)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
}

fn details_with(
    page_name: &str,
    read: &dyn Fn(&str) -> Result<String, ModError>,
) -> Result<Details, ModError> {
    let page_name =
        page(&format!("{SITE}{page_name}")).ok_or_else(|| ModError::Unknown(page_name.into()))?;
    let html = read(&page_name)?;
    let article = between(&html, "<article", "</article>").unwrap_or(&html);
    let mut pictures: Vec<String> = Vec::new();
    let folder = page_name.rsplit_once('/').map_or("", |(folder, _)| folder);
    for tag in article.split("<img ").skip(1) {
        let tag = tag.split('>').next().unwrap_or_default();
        let source = between(tag, "src=\"", "\"").and_then(|source| {
            // Beside the page, as its title picture and its gallery are.
            let plain = !source.contains("://") && !source.starts_with(['/', '.']);
            let source = if plain && !folder.is_empty() {
                format!("{folder}/{}", full_size(source))
            } else {
                source.to_owned()
            };
            picture(&source)
        });
        if let Some(picture) = source.filter(|picture| !pictures.contains(picture)) {
            pictures.push(picture);
        }
    }
    pictures.truncate(16);
    let mut downloads = Vec::new();
    if Kind::in_page(&page_name) == Some(Kind::Gametype) {
        let folder = page_name.trim_end_matches("index.html");
        let releases = article.split("class=\"release\"").skip(1);
        for release in releases.take(6) {
            let Some(link) = between(release, "class=\"links\">", "</div>")
                .and_then(|links| between(links, "href=\"", "\""))
                .and_then(|link| page(&format!("{SITE}{folder}{link}")))
            else {
                continue;
            };
            let name = between(release, "class=\"title\">", "</div>")
                .map(text)
                .unwrap_or_default();
            for part in read(&link)?.split("<h2 id=").skip(1) {
                if let Some(mut download) = download(part) {
                    if !download.title.contains(&name) {
                        download.title = format!("{name}: {}", download.title);
                    }
                    downloads.push(download);
                }
            }
        }
        // For every system, and as plain files rather than for a setup.
        // Within that the order of the archive, where the newest is first.
        downloads.sort_by_key(suitability);
    } else {
        downloads.extend(download(article));
    }
    Ok(Details {
        page: page_name,
        downloads,
        pictures,
    })
}

/// The smaller the better.
fn suitability(download: &Download) -> u32 {
    let said = format!("{} {}", download.title, download.file).to_lowercase();
    // Said of the plain files beside an installer.
    let said = ["non-umod", "nonumod", "non_umod", "noumod", "non umod"]
        .iter()
        .fold(said, |said, no| said.replace(no, ""));
    let has = |words: &[&str]| words.iter().any(|word| said.contains(word));
    let part = has(&["patch", "update", "upgrade", "bonus", "source", "fix"]);
    // The archive lists no files for a setup, not even for one in a zip.
    let setup = download.file.to_lowercase().ends_with(".exe") || download.files.is_empty();
    // Some of these cannot be unpacked here.
    let rar = download.file.to_lowercase().ends_with(".rar");
    u32::from(has(&["server", "linux", "dedicated"])) * 8
        + u32::from(setup) * 4
        + u32::from(part) * 2
        + u32::from(has(&["umod", "ut2mod", "ut4mod"]) || rar)
        // What was made for servers that had more than that on them, and for
        // the Unreal of before OldUnreal.
        + u32::from(!download.needs.is_empty() || has(&["unreal 226"]))
}

fn download(html: &str) -> Option<Download> {
    let value = |label: &str| {
        between(html, &format!("<label>{label}</label><span>"), "</span>")
            .map(text)
            .unwrap_or_default()
    };
    let sha1 = value("SHA1 Hash");
    if sha1.len() != 40 || !sha1.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let links: Vec<String> = between(html, "class=\"downloads\"", "</section>")?
        .split("href=\"")
        .skip(1)
        .filter_map(|link| Some(unescaped(link.split('"').next()?)))
        .collect();
    let addresses = STORES
        .iter()
        .flat_map(|store| links.iter().filter(move |link| link.starts_with(store)))
        .cloned()
        .collect();
    let rows = |section: &str, row: &str| -> Vec<Vec<String>> {
        between(html, &format!("class=\"{section}\""), "</section>")
            .unwrap_or_default()
            .split(row)
            .skip(1)
            .map(|row| {
                row.split("</tr>")
                    .next()
                    .unwrap_or_default()
                    .split("<td")
                    .skip(1)
                    .filter_map(|cell| Some(text(cell.split_once('>')?.1)))
                    .collect()
            })
            .collect()
    };
    let files = rows("files", "<tr>")
        .into_iter()
        .filter(|cells| cells.len() == 4)
        .map(|cells| Packed {
            name: cells[0].clone(),
            size: cells[1].clone(),
        })
        .collect();
    let mut needs: Vec<String> = Vec::new();
    for cells in rows("dependencies", "<tr>") {
        if let [_, name, state, ..] = cells.as_slice() {
            if state == "MISSING" && !is_piece(name) && !needs.contains(name) {
                needs.push(name.clone());
            }
        }
    }
    Some(Download {
        title: value("Title"),
        file: value("File Name"),
        size: bytes_in(&value("File Size")),
        sha1: sha1.to_ascii_lowercase(),
        files,
        needs,
        addresses,
        md5: None,
        sha256: None,
    })
}

/// `Brush269`: a piece of a map itself, which the archive at times takes for
/// a file that is missing.
fn is_piece(name: &str) -> bool {
    ["Brush", "Light", "Model", "Polys"].iter().any(|kind| {
        name.strip_prefix(kind)
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
    })
}

/// `33.9 MB` as a number.
fn bytes_in(size: &str) -> u64 {
    let (number, unit) = size.split_once(' ').unwrap_or((size, "B"));
    let number: f64 = number.replace(',', "").parse().unwrap_or(0.0);
    let factor = match unit.trim() {
        "KB" => 1024.0,
        "MB" => 1024.0 * 1024.0,
        "GB" => 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (number * factor) as u64
}

/// The page from its whole address, if it is one of the archive's and a
/// plain one.
fn page(address: &str) -> Option<String> {
    let page = address.strip_prefix(SITE)?;
    let plain = page
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"/-_.".contains(&byte));
    (plain
        && page.ends_with(".html")
        && page.len() < 300
        && !page
            .split('/')
            .any(|part| part.starts_with('.') || part.is_empty()))
    .then(|| page.to_owned())
}

/// The address of a page, for opening it in a browser.
pub fn address(page_name: &str) -> Option<String> {
    if page_name.starts_with("gh/") {
        return super::plugin::address(page_name);
    }
    if page_name.starts_with("cc/") {
        return super::utcc::address(page_name);
    }
    // A mod at GameBanana, from the index: only its number.
    if let Some(number) = page_name.strip_prefix("gb/") {
        let plain =
            !number.is_empty() && number.len() < 12 && number.bytes().all(|b| b.is_ascii_digit());
        return plain.then(|| format!("https://gamebanana.com/mods/{number}"));
    }
    // A mod at ModDB, from the list kept by hand: its name in the address.
    if let Some(slug) = page_name.strip_prefix("md/") {
        let plain = !slug.is_empty()
            && slug.len() < 120
            && slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        return plain.then(|| format!("https://www.moddb.com/mods/{slug}"));
    }
    let address = format!("{SITE}{page_name}");
    page(&address).map(|_| address)
}

/// A picture gets a name Deck16 can fetch it by: `i/…` for the archive's
/// store of pictures, `s/…` for its site.
fn picture(address: &str) -> Option<String> {
    let name = if let Some(rest) = address.strip_prefix(PICTURES) {
        format!("i/{rest}")
    } else if let Some(rest) = address.strip_prefix("/file/img/") {
        format!("i/{rest}")
    } else if address.contains("://") || address.starts_with('.') || address.is_empty() {
        return None;
    } else {
        format!("s/{address}")
    };
    picture_address(&name).map(|_| name)
}

/// A gallery shows `t_name.jpg` and leads to `name.jpg`: the large one.
fn full_size(source: &str) -> String {
    let (folder, file) = source.rsplit_once('/').unwrap_or(("", source));
    match file.strip_prefix("t_") {
        Some(large) if folder.is_empty() => large.to_owned(),
        Some(large) => format!("{folder}/{large}"),
        None => source.to_owned(),
    }
}

/// The whole address of a picture, or nothing if the name is not one the
/// archive's pictures can have.
pub(crate) fn picture_address(name: &str) -> Option<String> {
    let (store, path) = name.split_once('/')?;
    let store = match store {
        "i" => PICTURES,
        "s" => SITE,
        // GameBanana's pictures, in the index of mods.
        "g" => "https://images.gamebanana.com/img/ss/mods/",
        // UT Custom Content's.
        "c" => "https://utcustomcontent.com/ct-image/",
        _ => return None,
    };
    let plain = path
        .bytes()
        .all(|byte| byte.is_ascii_graphic() && !b"\"<>\\^`{}|?#".contains(&byte));
    let ending = path.rsplit('.').next()?.to_ascii_lowercase();
    let fits = plain
        && path.len() < 400
        && matches!(ending.as_str(), "png" | "jpg" | "jpeg")
        && !path
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.') || part.starts_with("%2e"));
    fits.then(|| format!("{store}{path}"))
}

/// What stands between two marks, the first time they come.
fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(from)?;
    Some(rest.split_once(to)?.0)
}

/// What a reader sees of a piece of a page.
fn text(html: &str) -> String {
    let mut plain = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            c if !inside => plain.push(c),
            _ => {}
        }
    }
    let words = unescaped(&plain);
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unescaped(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let known = after.split_once(';').and_then(|(name, after)| {
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let number = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(number)?
                }
            };
            Some((c, after))
        });
        match known {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out + rest
}

/// For a value in an address.
fn encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_addresses_of_authors_are_not_handed_on() {
        for (words, left) in [
            ("Cliff", "Cliff"),
            ("Cliff (cliff@example.com)", "Cliff"),
            ("Cliff <c.b-1@mail.example.co.uk>, Dave", "Cliff, Dave"),
            ("cliff@example.com", ""),
            ("Mail: cliff@example.com", "Mail"),
            ("Write to cliff@example.com.", "Write to."),
            ("a@example.com b@example.org", ""),
            ("sniper@UT", "sniper@UT"),
            ("DM-(_@_)_Map", "DM-(_@_)_Map"),
            (
                "we play @ www.example.com !!",
                "we play @ www.example.com !!",
            ),
        ] {
            assert_eq!(without_addresses(words), left, "{words}");
        }
        let entry: Entry = serde_json::from_str(
            r#"{"page":"","name":"Map","kind":"map","author":"C, c@example.com","date":"","description":""}"#,
        )
        .unwrap();
        assert!(!serde_json::to_string(&entry).unwrap().contains('@'));
    }

    fn wish(words: &str) -> Wish {
        Wish {
            game: "ut99".into(),
            kind: Some(Kind::Map),
            words: words.into(),
            ..Wish::default()
        }
    }

    #[test]
    fn pages_of_other_sites_are_only_numbers_or_plain_names() {
        assert_eq!(
            address("gb/556014").as_deref(),
            Some("https://gamebanana.com/mods/556014")
        );
        assert_eq!(
            address("md/killing-floor").as_deref(),
            Some("https://www.moddb.com/mods/killing-floor")
        );
        for wrong in ["gb/", "gb/12a", "md/", "md/../x", "md/a?b", "md/A"] {
            assert_eq!(address(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn only_letters_and_digits_reach_the_search() {
        let shelf = shelf("ut99").unwrap();
        let start = "@game:\"Unreal Tournament\" -@game:(2004|2003|3) @type:Map -@type:Pack";
        assert_eq!(question(&wish(" ) | - a"), &shelf), start);
        assert_eq!(
            question(&wish("DM-Deck16][ @type:{x}"), &shelf),
            format!(
                "{start} ((@name:(*dm* *deck16* *type*))\
                 |(@author:(*dm* *deck16* *type*))|(@keywords:(*dm* *deck16* *type*)))"
            )
        );
        assert_eq!(encoded("a b&c=\"ü\""), "a%20b%26c%3D%22%C3%BC%22");
    }

    #[test]
    fn an_answer_is_taken_apart_and_strange_addresses_are_dropped() {
        let answer = br#"{"docs":[
          {"fields":{"author":"Cliff","date":"2002-09","description":"","game":"Unreal Tournament",
            "image":"unreal-tournament/gametypes/C/chaosut/title.png","name":"DM\\-Deck16\\-x","type":"Map",
            "url":"https://unrealarchive.org/unreal-tournament/maps/deathmatch/X/dm-x_2172df2c.html"},"id":"x"},
          {"fields":{"game":"Unreal Tournament","name":"a","type":"Map","url":"https://example.org/x.html"}},
          {"fields":{"game":"Unreal Tournament 3","name":"b","type":"Map",
            "url":"https://unrealarchive.org/unreal-tournament-3/maps/x.html"}},
          {"fields":{"game":"Unreal Tournament","name":"c","type":"Map",
            "url":"https://unrealarchive.org/../x.html"}}
        ],"limit":2,"offset":0,"totalResults":84}"#;
        let found = found(answer, &shelf("ut99").unwrap()).unwrap();
        assert_eq!(found.total, 84);
        let [entry] = found.entries.as_slice() else {
            panic!("{:?}", found.entries);
        };
        assert_eq!(entry.name, "DM-Deck16-x");
        assert_eq!(
            entry.page,
            "unreal-tournament/maps/deathmatch/X/dm-x_2172df2c.html"
        );
        assert_eq!(
            picture_address(entry.picture.as_deref().unwrap()).unwrap(),
            "https://unrealarchive.org/unreal-tournament/gametypes/C/chaosut/title.png"
        );
    }

    #[test]
    fn pictures_lead_nowhere_else() {
        assert_eq!(
            picture("/file/img/Unreal%20Tournament/Maps/a_1.png").as_deref(),
            Some("i/Unreal%20Tournament/Maps/a_1.png")
        );
        for address in [
            "",
            "https://example.org/x.png",
            "../../../static/images/none.png",
            "//example.org/x.png",
            "x.svg",
        ] {
            assert_eq!(picture(address), None, "{address}");
        }
        for name in [
            "x/a.png",
            "i/../a.png",
            "i/a//b.png",
            "i/%2e%2e/a.png",
            "i/a.png?x",
            "a.png",
        ] {
            assert_eq!(picture_address(name), None, "{name}");
        }
    }

    const FILE: &str = r#"
      <section class="meta"><label>File Name</label><span>a&amp;b.zip</span>
        <label>Title</label><span>ZIP Package</span>
        <label>File Size</label><span>1.5 KB</span>
        <label>SHA1 Hash</label><span>BA109234dc581b85fdee4a4b783b8ee0223b8575</span></section>
      <section class="downloads">
        <a href="http://medor.no-ip.org/index.php?dir=&amp;x">medor</a>
        <a href="https://unrealarchiveusa.blob.core.windows.net/files/a.zip">Azure</a>
        <a href="https://unreal-archive-files-eu.s3.de.io.cloud.ovh.net/a%26b.zip">EU</a>
      </section>
      <section class="files"><table><tr><th>Name</th></tr>
        <tr><td>DM-A.unr</td><td>1.1 MB</td><td class="x">bb</td><td> - </td></tr></table></section>
      <section class="dependencies"><table><tr><td colspan="4"><b>DM-A.unr</b></td></tr>
        <tr><td>&nbsp;</td><td><a href="x">ChaosUT</a></td><td>MISSING</td><td>File is not included</td></tr>
        <tr><td>&nbsp;</td><td><a href="x">Brush269</a></td><td>MISSING</td><td>File is not included</td></tr>
        <tr><td>&nbsp;</td><td><a href="x">SnowDog</a></td><td>OK</td><td>File is included</td></tr>
      </table></section>"#;

    #[test]
    fn a_page_says_where_the_file_is_and_what_it_needs() {
        let page = "unreal-tournament/maps/a/B/dm-a_1.html";
        let html = format!(
            "<article><img src=\"/file/img/a/b.png\" class=\"x\"/>\
             <img src=\"../none.png\"/>{FILE}</article><img src=\"/file/img/c.png\">"
        );
        let details = details_with(page, &|_| Ok(html.clone())).unwrap();
        assert_eq!(details.pictures, ["i/a/b.png"]);
        // Beside the page, and the large one rather than the stamp.
        let beside = "<article><img src=\"title.png\"/><img src=\"gallery/t_shot.jpg\"/></article>";
        let pictures = details_with(page, &|_| Ok(beside.to_owned()))
            .unwrap()
            .pictures;
        assert_eq!(
            pictures,
            [
                "s/unreal-tournament/maps/a/B/title.png",
                "s/unreal-tournament/maps/a/B/gallery/shot.jpg"
            ]
        );
        let [download] = details.downloads.as_slice() else {
            panic!("{details:?}");
        };
        assert_eq!(download.file, "a&b.zip");
        assert_eq!(download.size, 1536);
        assert_eq!(download.sha1, "ba109234dc581b85fdee4a4b783b8ee0223b8575");
        assert_eq!(download.needs, ["ChaosUT"]);
        assert_eq!(download.files[0].name, "DM-A.unr");
        assert_eq!(download.files.len(), 1);
        assert_eq!(
            download.addresses,
            [
                "https://unreal-archive-files-eu.s3.de.io.cloud.ovh.net/a%26b.zip",
                "https://unrealarchiveusa.blob.core.windows.net/files/a.zip"
            ]
        );
        assert!(details_with("../x.html", &|_| panic!("not asked")).is_err());
    }

    #[test]
    fn the_whole_mod_comes_before_its_pieces() {
        let one = |title: &str, file: &str, needs: &[&str]| Download {
            title: title.into(),
            file: file.into(),
            size: 1,
            sha1: String::new(),
            files: vec![Packed {
                name: "Mod.u".into(),
                size: String::new(),
            }],
            needs: needs.iter().map(|name| (*name).into()).collect(),
            addresses: Vec::new(),
            md5: None,
            sha256: None,
        };
        let best = |mut all: Vec<Download>| {
            all.sort_by_key(suitability);
            all.remove(0).file
        };
        let real = best(vec![
            one("Full Release - Non-UMOD", "RealCTF_NOUMOD_full.zip", &[]),
            one("UMOD - Code", "RealCTF-Code.zip", &["RealMedia"]),
            one("ZIP Package", "AssaultCTF.zip", &["SPStuff"]),
        ]);
        assert_eq!(real, "RealCTF_NOUMOD_full.zip");
        let infiltration = best(vec![
            one("Release for Unreal 226", "infiltration280.7z", &[]),
            one("Release for Unreal 227i", "infiltration282.7z", &[]),
        ]);
        assert_eq!(infiltration, "infiltration282.7z");
    }

    #[test]
    fn a_mod_has_its_files_on_the_page_of_a_release() {
        let page = "unreal-tournament/gametypes/C/chaosut/index.html";
        let main = r#"<article><section class="releases"><div class="release">
            <div class="title"> ChaosUT 1.1 </div>
            <div class="links"> <a href="chaosut-release/index.html">2 Downloads</a> </div></div>
            </section></article>"#;
        let umod = FILE.replace("a&amp;b.zip", "a.umod").replace("ZIP", "UMOD");
        let release = format!("<h2 id=\"u\">{umod}<h2 id=\"z\">{FILE}");
        let details = details_with(page, &|asked| {
            Ok(match asked {
                "unreal-tournament/gametypes/C/chaosut/index.html" => main.to_owned(),
                "unreal-tournament/gametypes/C/chaosut/chaosut-release/index.html" => {
                    release.clone()
                }
                other => panic!("{other}"),
            })
        })
        .unwrap();
        let files: Vec<&str> = details.downloads.iter().map(|d| d.file.as_str()).collect();
        assert_eq!(files, ["a&b.zip", "a.umod"]);
        assert_eq!(details.downloads[0].title, "ChaosUT 1.1: ZIP Package");
    }

    #[test]
    fn the_news_are_those_of_the_game() {
        let item = |game: &str, slug: &str| {
            format!(
                "<item><title>{game} Map - DM-Iron &amp; Steel</title>\
                 <enclosure url=\"/file/img/x_1.png\" type=\"image/png\" />\
                 <description><![CDATA[<p>Iron, a map, created by Bryan</p>]]></description>\
                 <pubDate>2026-12-15T04:00</pubDate>\
                 <link>https://unrealarchive.org/{slug}/maps/deathmatch/I/a.html</link></item>"
            )
        };
        let feed = item("Unreal Tournament", "unreal-tournament")
            + &item("Unreal Tournament 2004", "unreal-tournament-2004");
        let news = in_feed(&feed, &shelf("ut2004").unwrap());
        assert_eq!(news.len(), 1);
        assert_eq!(news[0].name, "DM-Iron & Steel");
        assert_eq!(news[0].author, "Bryan");
        assert_eq!(news[0].date, "2026-12-15");
        assert_eq!(news[0].kind, Kind::Map);
        assert_eq!(news[0].picture.as_deref(), Some("i/x_1.png"));
    }
}
