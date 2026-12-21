// SPDX-License-Identifier: GPL-3.0-only

//! The local index of mods: everything from the Unreal Archive and
//! GameBanana in one file (scripts/build-mod-index.py makes it), searched
//! on this computer. One search finds all games and all sources at once,
//! without asking any site while the user types.
//!
//! Without the file Deck16 asks the Unreal Archive's own search instead.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use rusqlite::{params, Connection, OpenFlags};
use serde::Serialize;

use super::archive::{Entry, Found, Kind, Wish};
use super::ModError;

/// Its name in a folder of pictures, where it comes with the app.
pub const FILE: &str = "mods/index.sqlite";
const MOST: u32 = 60;

static INDEX: OnceLock<Mutex<Connection>> = OnceLock::new();

/// Opens the first index there is among `folders`. Once.
pub fn open_in(folders: &[PathBuf]) {
    let Some(file) = folders
        .iter()
        .map(|folder| folder.join(FILE))
        .find(|file| file.is_file())
    else {
        return;
    };
    if let Ok(connection) = open(&file) {
        let _ = INDEX.set(Mutex::new(connection));
    }
}

fn open(file: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
}

/// Whether there is an index.
pub fn here() -> bool {
    INDEX.get().is_some()
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Gametype => "gametype",
        Kind::Mutator => "mutator",
        Kind::Map => "map",
        Kind::Pack => "pack",
        Kind::Skin => "skin",
        Kind::Model => "model",
        Kind::Voice => "voice",
    }
}

fn kind_of(name: &str) -> Option<Kind> {
    Some(match name {
        "gametype" => Kind::Gametype,
        "mutator" => Kind::Mutator,
        "map" => Kind::Map,
        "pack" => Kind::Pack,
        "skin" => Kind::Skin,
        "model" => Kind::Model,
        "voice" => Kind::Voice,
        _ => return None,
    })
}

/// The words of the user as a question for the full-text search: each word
/// must be there, as the start of a word. Only letters and digits go in.
fn question(words: &str) -> String {
    words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(8)
        .map(|word| format!("\"{}\"*", word.to_lowercase()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Searches the index. An empty `game` means all games.
pub fn search(wish: &Wish) -> Result<Found, ModError> {
    let index = INDEX.get().ok_or(ModError::Unreadable("index"))?;
    let connection = index.lock().unwrap_or_else(|broken| broken.into_inner());
    search_in(&connection, wish).map_err(|_| ModError::Unreadable("index"))
}

/// What the index has under the SHA-1 of a file, if anything.
pub fn by_sum(sha1: &str) -> Option<Entry> {
    let connection = INDEX.get()?.lock().unwrap_or_else(|e| e.into_inner());
    by_sum_in(&connection, sha1).ok().flatten()
}

/// A mod that brings packages others lack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bringer {
    pub entry: Entry,
    /// Which of its downloads.
    pub sha1: String,
    /// Bytes to load.
    pub size: u64,
    /// The packages asked for that are in it.
    pub packages: Vec<String>,
}

/// The mods that bring these packages. What none is known for is left out,
/// as everything is without an index.
pub fn bringing(game: &str, packages: &[String]) -> Vec<Bringer> {
    let Some(index) = INDEX.get() else {
        return Vec::new();
    };
    let connection = index.lock().unwrap_or_else(|broken| broken.into_inner());
    // An index from before this has no such table.
    bringing_in(&connection, game, packages).unwrap_or_default()
}

/// The map of this name that most people like, with its download.
pub fn map_named(game: &str, name: &str) -> Option<Bringer> {
    let connection = INDEX.get()?.lock().unwrap_or_else(|e| e.into_inner());
    map_in(&connection, game, name).ok().flatten()
}

fn map_in(connection: &Connection, game: &str, name: &str) -> rusqlite::Result<Option<Bringer>> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS}, e.sha1, e.size FROM entries e \
         WHERE e.game = ?1 AND e.kind = 'map' AND e.name = ?2 COLLATE NOCASE AND e.sha1 <> '' \
         ORDER BY e.score DESC LIMIT 1"
    ))?;
    let found = statement
        .query_map(params![game, name], |row| {
            Ok((
                entry(row)?,
                row.get::<_, String>(10)?,
                row.get::<_, i64>(11)?.unsigned_abs(),
            ))
        })?
        .next()
        .transpose()?;
    Ok(found.and_then(|(entry, sha1, size)| {
        Some(Bringer {
            entry: entry?,
            sha1,
            size,
            packages: vec![name.to_owned()],
        })
    }))
}

fn bringing_in(
    connection: &Connection,
    game: &str,
    packages: &[String],
) -> rusqlite::Result<Vec<Bringer>> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS}, p.sha1, p.size FROM pieces p JOIN entries e ON e.id = p.entry \
         WHERE p.game = ?1 AND p.package = ?2"
    ))?;
    let mut all: Vec<Bringer> = Vec::new();
    for package in packages.iter().take(MOST as usize) {
        let found = statement
            .query_map(params![game, package.to_lowercase()], |row| {
                Ok((
                    entry(row)?,
                    row.get::<_, String>(10)?,
                    row.get::<_, i64>(11)?.unsigned_abs(),
                ))
            })?
            .next()
            .transpose()?;
        let Some((Some(entry), sha1, size)) = found else {
            continue;
        };
        match all.iter_mut().find(|bringer| bringer.sha1 == sha1) {
            Some(bringer) => bringer.packages.push(package.clone()),
            None => all.push(Bringer {
                entry,
                sha1,
                size,
                packages: vec![package.clone()],
            }),
        }
    }
    Ok(all)
}

fn by_sum_in(connection: &Connection, sha1: &str) -> rusqlite::Result<Option<Entry>> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM entries e WHERE e.sha1 = ?1 AND e.page <> '' LIMIT 1"
    ))?;
    let found = statement.query_map([sha1], entry)?.next().transpose()?;
    Ok(found.flatten())
}

const COLUMNS: &str =
    "e.game, e.kind, e.name, e.author, e.date, e.description, e.page, e.link, e.picture, e.source";

/// A row with these columns.
fn entry(row: &rusqlite::Row) -> rusqlite::Result<Option<Entry>> {
    let kind: String = row.get(1)?;
    let page: Option<String> = row.get(6)?;
    let Some(kind) = kind_of(&kind) else {
        return Ok(None);
    };
    Ok(Some(Entry {
        game: Some(row.get(0)?),
        kind,
        name: row.get(2)?,
        author: row.get(3)?,
        date: row.get(4)?,
        description: row.get(5)?,
        page: page.unwrap_or_default(),
        link: Some(row.get(7)?),
        picture: row.get(8)?,
        source: Some(row.get(9)?),
    }))
}

pub(super) fn search_in(connection: &Connection, wish: &Wish) -> rusqlite::Result<Found> {
    let kind = wish.kind.map(kind_name).unwrap_or("");
    let limit = wish.limit.clamp(1, MOST);
    let question = question(&wish.words);
    let also = wish.also.map(kind_name).unwrap_or(kind);
    let (total, entries) = if question.is_empty() {
        let total: u32 = connection.query_row(
            "SELECT COUNT(*) FROM entries e WHERE (?1 = '' OR e.game = ?1) AND (?2 = '' OR e.kind IN (?2, ?3))",
            params![wish.game, kind, also],
            |row| row.get(0),
        )?;
        let mut statement = connection.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM entries e WHERE (?1 = '' OR e.game = ?1) AND (?2 = '' OR e.kind IN (?2, ?5)) \
             ORDER BY e.score DESC LIMIT ?3 OFFSET ?4"
        ))?;
        let entries = statement
            .query_map(params![wish.game, kind, limit, wish.offset, also], entry)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        (total, entries)
    } else {
        let total: u32 = connection.query_row(
            "SELECT COUNT(*) FROM search JOIN entries e ON e.id = search.rowid \
             WHERE search MATCH ?3 AND (?1 = '' OR e.game = ?1) AND (?2 = '' OR e.kind IN (?2, ?4))",
            params![wish.game, kind, question, also],
            |row| row.get(0),
        )?;
        // What fits best comes first; among about as good, what more people like.
        let mut statement = connection.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM search JOIN entries e ON e.id = search.rowid \
             WHERE search MATCH ?3 AND (?1 = '' OR e.game = ?1) AND (?2 = '' OR e.kind IN (?2, ?6)) \
             ORDER BY bm25(search, 10.0, 3.0, 4.0, 1.0) - min(e.score, 40.0) * 0.08 \
             LIMIT ?4 OFFSET ?5"
        ))?;
        let entries = statement
            .query_map(
                params![wish.game, kind, question, limit, wish.offset, also],
                entry,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        (total, entries)
    };
    Ok(Found {
        total,
        entries: entries.into_iter().flatten().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE entries (id INTEGER PRIMARY KEY, game TEXT, kind TEXT, name TEXT, author TEXT,
                   date TEXT, description TEXT, page TEXT, link TEXT, picture TEXT, source TEXT,
                   score REAL, size INTEGER, sha1 TEXT, words TEXT, adult INTEGER);
                 CREATE VIRTUAL TABLE search USING fts5(name, author, words, description,
                   content='entries', content_rowid='id', tokenize='unicode61 remove_diacritics 2', prefix='2 3');
                 INSERT INTO entries VALUES
                   (1, 'ut99', 'map', 'DM-Deck16][', 'Cliff', '1999', 'The deck', 'unreal-tournament/maps/deathmatch/D/dm-deck16_1.html', 'https://unrealarchive.org/x', 'i/a.png', 'unrealarchive', 5, 1, '', '', 0),
                   (2, 'ut2004', 'skin', 'Décker Skin', 'Someone', '2004', '', NULL, 'https://gamebanana.com/mods/1', 'g/b.jpg', 'gamebanana', 30, 0, '', '', 1),
                   (3, 'ut2004', 'mutator', 'Kaboom', 'Bob', '2004', 'boom', 'x.html', 'https://unrealarchive.org/y', NULL, 'unrealarchive', 1, 1, '', '', 0);
                 INSERT INTO search (rowid, name, author, words, description) SELECT id, name, author, words, description FROM entries;
                 CREATE TABLE pieces (game TEXT, package TEXT, entry INTEGER, sha1 TEXT, size INTEGER, PRIMARY KEY (game, package)) WITHOUT ROWID;
                 INSERT INTO pieces VALUES ('ut2004', 'boomfx', 3, 'abc', 7), ('ut2004', 'boomsounds', 3, 'abc', 7);",
            )
            .unwrap();
        connection
    }

    fn wish(game: &str, words: &str) -> Wish {
        Wish {
            game: game.to_owned(),
            kind: None,
            words: words.to_owned(),
            offset: 0,
            limit: 60,
            also: None,
        }
    }

    #[test]
    fn what_a_mod_lacks_is_found_in_another() {
        let connection = small();
        let packages = ["BoomFX", "Nowhere", "BoomSounds"].map(str::to_owned);
        let found = bringing_in(&connection, "ut2004", &packages).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].entry.name.as_str(), found[0].sha1.as_str()),
            ("Kaboom", "abc")
        );
        assert_eq!(found[0].packages, ["BoomFX", "BoomSounds"]);
        assert!(bringing_in(&connection, "ut99", &packages)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_map_is_found_by_the_name_a_server_gives() {
        let connection = small();
        connection
            .execute("UPDATE entries SET sha1 = 'def', size = 9 WHERE id = 1", [])
            .unwrap();
        let map = map_in(&connection, "ut99", "dm-deck16][").unwrap().unwrap();
        assert_eq!((map.sha1.as_str(), map.size), ("def", 9));
        assert!(map_in(&connection, "ut2004", "dm-deck16][")
            .unwrap()
            .is_none());
        assert!(map_in(&connection, "ut99", "Kaboom").unwrap().is_none());
    }

    #[test]
    fn one_search_finds_all_games_and_sources() {
        let connection = small();
        let found = search_in(&connection, &wish("", "deck")).unwrap();
        assert_eq!(found.total, 2);
        // Without accents and from the start of a word.
        assert!(found
            .entries
            .iter()
            .any(|entry| entry.source.as_deref() == Some("gamebanana")));
        let found = search_in(&connection, &wish("ut99", "deck")).unwrap();
        assert_eq!(found.entries.len(), 1);
        assert_eq!(
            found.entries[0].page,
            "unreal-tournament/maps/deathmatch/D/dm-deck16_1.html"
        );
        // Nothing typed: the most liked first.
        let found = search_in(&connection, &wish("ut2004", "")).unwrap();
        assert_eq!(found.entries[0].name, "Décker Skin");
        // Two kinds at once.
        let both = Wish {
            kind: Some(Kind::Mutator),
            also: Some(Kind::Skin),
            ..wish("ut2004", "")
        };
        assert_eq!(search_in(&connection, &both).unwrap().total, 2);
        let one = Wish { also: None, ..both };
        assert_eq!(search_in(&connection, &one).unwrap().total, 1);
        // Signs mean nothing to the search.
        assert_eq!(
            search_in(&connection, &wish("", "\"*)( -")).unwrap().total,
            3
        );
    }
}
