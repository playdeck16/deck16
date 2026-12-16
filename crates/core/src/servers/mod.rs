// SPDX-License-Identifier: GPL-3.0-only

//! Who is playing right now: the list of running servers, how far away each
//! of them is, who is on it, and the ones the user wants to find again.
//!
//! The list comes from 333networks, whose terms ask for three things: name
//! them as the source, do not ask for the same list more often than every
//! 7.5 minutes, and do not make money with it. [`ServerBook`] keeps the
//! second one by itself: the time of the last attempt is stored on disk, so
//! not even a restart or a failed attempt leads to more questions.
//!
//! The list of the Unreal Tournament of 2014 comes from the master server
//! the community runs in place of Epic's, and is asked for just as rarely.
//!
//! Everything else is asked from the game servers directly (see [`query`]),
//! and only from servers on the list or saved by the user. A front end
//! cannot make Deck16 send anything to an address of its own choice.

pub mod query;
pub mod text;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::api::ErrorInfo;
use crate::web::{self, WebError};
use query::{Details, Facts, Protocol};

/// Seconds between two requests for the same list.
pub const LIST_INTERVAL: u64 = 8 * 60;
/// Directory of the lists inside the Deck16 data directory.
pub const SERVERS_DIR_NAME: &str = "servers";

const MAX_LIST_BYTES: u64 = 8 * 1024 * 1024;
const PAGE_SIZE: usize = 1000;
const MAX_PAGES: usize = 4;
const MAX_FAVOURITES: usize = 200;
const MAX_RECENT: usize = 8;
const SAVED_FILE_NAME: &str = "saved.json";

/// A game whose servers can be listed.
struct Listed {
    game: &'static str,
    address: &'static str,
    protocol: Protocol,
}

const LISTED: [Listed; 4] = [
    Listed {
        game: "unreal",
        address: "https://master.333networks.com/json/unreal",
        protocol: Protocol::Gamespy,
    },
    Listed {
        game: "ut99",
        address: "https://master.333networks.com/json/ut",
        protocol: Protocol::Gamespy,
    },
    Listed {
        game: "ut2004",
        address: "https://ut2004master.333networks.com/json/ut2004",
        protocol: Protocol::Ut2004,
    },
    Listed {
        game: "ut4",
        address: "https://master-ut4.timiimit.com/ut/api/matchmaking/session/matchMakingRequest",
        protocol: Protocol::Unreal4,
    },
];

/// The games whose servers can be listed.
pub fn listed_games() -> Vec<&'static str> {
    LISTED.iter().map(|listed| listed.game).collect()
}

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("there is no server list for \"{0}\"")]
    UnknownGame(String),
    #[error("{0} is not a server from the list")]
    UnknownServer(String),
    #[error("{0} does not answer")]
    Silent(String),
    #[error("no suitable server answers right now")]
    NoneSuitable,
    #[error("the server list cannot be read: {0}")]
    BadList(String),
    #[error("the network cannot be used: {0}")]
    Network(io::Error),
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("more than {MAX_FAVOURITES} favourites")]
    TooManyFavourites,
    #[error(transparent)]
    Web(#[from] WebError),
}

impl ServerError {
    /// Every code this type can report by itself; the ones of [`WebError`]
    /// come on top.
    pub const CODES: &'static [&'static str] = &[
        "no-server-list",
        "unknown-server",
        "server-silent",
        "no-suitable-server",
        "server-list-damaged",
        "network-unusable",
        "servers-not-saved",
        "too-many-favourites",
    ];

    /// Stable identifier of the failure.
    pub fn code(&self) -> &'static str {
        match self {
            ServerError::UnknownGame(_) => "no-server-list",
            ServerError::UnknownServer(_) => "unknown-server",
            ServerError::Silent(_) => "server-silent",
            ServerError::NoneSuitable => "no-suitable-server",
            ServerError::BadList(_) => "server-list-damaged",
            ServerError::Network(_) => "network-unusable",
            ServerError::Write { .. } => "servers-not-saved",
            ServerError::TooManyFavourites => "too-many-favourites",
            ServerError::Web(error) => error.code(),
        }
    }
}

/// A running server, as the list describes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    /// `ip:port`, the address to join. Identifies the server.
    pub address: String,
    /// The port for questions.
    pub query_port: u16,
    pub name: String,
    pub map: String,
    /// The map's own title, if it says more than the file name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub map_title: String,
    pub mode: String,
    /// Two letters, upper case, or empty.
    pub country: String,
    pub players: u32,
    pub max_players: u32,
}

impl Server {
    fn query_address(&self) -> Option<SocketAddrV4> {
        let address: SocketAddrV4 = self.address.parse().ok()?;
        Some(SocketAddrV4::new(*address.ip(), self.query_port))
    }
}

/// The list of a game, as a front end gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerList {
    pub game: &'static str,
    pub servers: Vec<Server>,
    /// When the list was fetched, in seconds since 1970. `None`: never.
    pub fetched: Option<u64>,
    /// From when on a new list can be asked for.
    pub next: u64,
    /// Why there is no newer list, if the last attempt failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<ErrorInfo>,
}

/// What a server answered when asked how it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Answer {
    pub address: String,
    /// Round trip in milliseconds, `None` if the server did not answer.
    pub ping: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facts: Option<Facts>,
}

/// One server in full.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Visit {
    pub address: String,
    pub ping: u32,
    #[serde(flatten)]
    pub details: Details,
}

/// A server the user wants to find again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedServer {
    pub address: String,
    pub query_port: u16,
    /// Its name when it was saved.
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedServers {
    #[serde(default)]
    pub favourites: Vec<SavedServer>,
    /// The last servers joined, newest first.
    #[serde(default)]
    pub recent: Vec<SavedServer>,
}

/// The stored list, with the time of the last attempt.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Stored {
    attempted: u64,
    fetched: Option<u64>,
    servers: Vec<Server>,
}

type Fetch = dyn Fn(&str) -> Result<Vec<u8>, WebError> + Send + Sync;

/// All of the above for one data directory.
pub struct ServerBook {
    directory: PathBuf,
    fetch: Box<Fetch>,
    /// Addresses on this machine are only for tests.
    allow_local: bool,
    /// The stored lists, read once. Also keeps two fetches from overlapping.
    lists: Mutex<HashMap<&'static str, Stored>>,
    /// Only one round of questions at a time.
    asking: Mutex<()>,
    saving: Mutex<()>,
}

impl ServerBook {
    pub fn new(data_directory: &Path) -> Self {
        Self::with(data_directory, false, |address| {
            web::fetch(address, MAX_LIST_BYTES)
        })
    }

    fn with(
        data_directory: &Path,
        allow_local: bool,
        fetch: impl Fn(&str) -> Result<Vec<u8>, WebError> + Send + Sync + 'static,
    ) -> Self {
        ServerBook {
            directory: data_directory.join(SERVERS_DIR_NAME),
            fetch: Box::new(fetch),
            allow_local,
            lists: Mutex::default(),
            asking: Mutex::default(),
            saving: Mutex::default(),
        }
    }

    // ------------------------------------------------------------- the list

    /// The current list. Fetches a new one if the last attempt is long
    /// enough ago, otherwise returns the stored one.
    pub fn list(&self, game: &str) -> Result<ServerList, ServerError> {
        self.list_at(game, now())
    }

    /// The stored list, without any connection.
    pub fn stored_list(&self, game: &str) -> Result<ServerList, ServerError> {
        let listed = listed(game)?;
        let mut lists = lock(&self.lists);
        let stored = self.stored(&mut lists, listed.game);
        Ok(public(listed.game, stored, None))
    }

    fn list_at(&self, game: &str, now: u64) -> Result<ServerList, ServerError> {
        let listed = listed(game)?;
        let mut lists = lock(&self.lists);
        let stored = self.stored(&mut lists, listed.game);
        // An attempt in the future means the clock was changed.
        let ago = now.abs_diff(stored.attempted);
        if ago < LIST_INTERVAL {
            return Ok(public(listed.game, stored, None));
        }
        // Written down first: whatever happens now, the next attempt waits.
        stored.attempted = now;
        self.store(listed.game, stored)?;
        let problem = match self.fetch_all(listed) {
            Ok(servers) => {
                stored.fetched = Some(now);
                stored.servers = servers;
                self.store(listed.game, stored)?;
                None
            }
            Err(error) => Some(ErrorInfo::from(&error)),
        };
        Ok(public(listed.game, stored, problem))
    }

    fn fetch_all(&self, listed: &Listed) -> Result<Vec<Server>, ServerError> {
        let mut servers = Vec::new();
        let mut seen = HashSet::new();
        let pages = if listed.protocol == Protocol::Unreal4 {
            servers = read_unreal4_list(&(self.fetch)(listed.address)?, self.allow_local)?;
            0
        } else {
            MAX_PAGES
        };
        for page in 1..=pages {
            let bytes = (self.fetch)(&format!("{}?r={PAGE_SIZE}&p={page}", listed.address))?;
            let (entries, total) = read_list(&bytes, self.allow_local)?;
            for server in entries {
                // The list sometimes names a server twice.
                if seen.insert(server.address.clone()) {
                    servers.push(server);
                }
            }
            if total <= page * PAGE_SIZE {
                break;
            }
        }
        servers.sort_by(|a, b| b.players.cmp(&a.players).then_with(|| a.name.cmp(&b.name)));
        Ok(servers)
    }

    fn file(&self, game: &str) -> PathBuf {
        self.directory.join(format!("{game}.json"))
    }

    /// The list in memory, read from disk the first time. A damaged file
    /// counts as missing, except that its age still limits the next fetch.
    fn stored<'a>(
        &self,
        lists: &'a mut HashMap<&'static str, Stored>,
        game: &'static str,
    ) -> &'a mut Stored {
        lists.entry(game).or_insert_with(|| {
            let file = self.file(game);
            let Ok(bytes) = fs::read(&file) else {
                return Stored::default();
            };
            serde_json::from_slice(&bytes).unwrap_or_else(|_| Stored {
                attempted: fs::metadata(&file)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |time| time.as_secs()),
                ..Stored::default()
            })
        })
    }

    fn store(&self, game: &str, stored: &Stored) -> Result<(), ServerError> {
        self.write(&self.file(game), stored)
    }

    fn write(&self, file: &Path, value: &impl Serialize) -> Result<(), ServerError> {
        let bytes = serde_json::to_vec(value).expect("lists can be written as JSON");
        let fresh = file.with_extension("new");
        fs::create_dir_all(&self.directory)
            .and_then(|()| fs::write(&fresh, bytes))
            .and_then(|()| fs::rename(&fresh, file))
            .map_err(|source| ServerError::Write {
                path: file.to_owned(),
                source,
            })
    }

    // ----------------------------------------------------------- one server

    fn on_the_list(&self, game: &'static str, address: &str) -> Option<Server> {
        let mut lists = lock(&self.lists);
        let servers = &self.stored(&mut lists, game).servers;
        servers
            .iter()
            .find(|server| server.address == address)
            .cloned()
    }

    /// What the list says where a server does not say it itself.
    fn with_the_list(&self, listed: &Listed, address: &str, facts: Facts) -> Option<Facts> {
        if listed.protocol != Protocol::Unreal4 {
            return Some(facts);
        }
        let server = self.on_the_list(listed.game, address)?;
        Some(Facts {
            name: server.name,
            map: server.map,
            mode: server.mode,
            players: Some(server.players),
            max_players: Some(server.max_players),
            ..facts
        })
    }

    /// Where to send questions about a server, if it is a known one.
    fn known(&self, game: &'static str, address: &str) -> Option<(String, SocketAddrV4)> {
        if let Some(server) = self.on_the_list(game, address) {
            return Some((server.name.clone(), server.query_address()?));
        }
        let saved = self.saved(game).ok()?;
        let server = saved
            .favourites
            .iter()
            .chain(&saved.recent)
            .find(|server| server.address == address)?;
        let address: SocketAddrV4 = server.address.parse().ok()?;
        acceptable(*address.ip(), self.allow_local).then(|| {
            (
                server.name.clone(),
                SocketAddrV4::new(*address.ip(), server.query_port),
            )
        })
    }

    /// Asks servers how they are. Only the first [`query::MAX_AT_ONCE`] are
    /// asked, one call after the other, however many calls come in.
    pub fn ping(&self, game: &str, addresses: &[String]) -> Result<Vec<Answer>, ServerError> {
        let listed = listed(game)?;
        let mut targets: Vec<(&String, SocketAddrV4)> = Vec::new();
        for address in addresses.iter().take(query::MAX_AT_ONCE) {
            let (_, target) = self
                .known(listed.game, address)
                .ok_or_else(|| ServerError::UnknownServer(address.clone()))?;
            targets.push((address, target));
        }
        let asked: Vec<SocketAddrV4> = targets.iter().map(|(_, target)| *target).collect();
        let mut answers = {
            let _one_at_a_time = lock(&self.asking);
            query::ask(listed.protocol, &asked).map_err(ServerError::Network)?
        };
        Ok(targets
            .into_iter()
            .map(|(address, target)| {
                let (ping, facts) = match answers.remove(&target) {
                    Some((took, facts)) => (
                        Some(milliseconds(took)),
                        self.with_the_list(listed, address, facts),
                    ),
                    None => (None, None),
                };
                Answer {
                    address: address.clone(),
                    ping,
                    facts,
                }
            })
            .collect())
    }

    /// Everything about one server, players included.
    pub fn visit(&self, game: &str, address: &str) -> Result<Visit, ServerError> {
        let listed = listed(game)?;
        let (_, target) = self
            .known(listed.game, address)
            .ok_or_else(|| ServerError::UnknownServer(address.to_owned()))?;
        let answer = query::ask_details(listed.protocol, target).map_err(ServerError::Network)?;
        let (took, mut details) = answer.ok_or_else(|| ServerError::Silent(address.to_owned()))?;
        if let Some(facts) = self.with_the_list(listed, address, details.facts.clone()) {
            details.facts = facts;
        }
        Ok(Visit {
            address: address.to_owned(),
            ping: milliseconds(took),
            details,
        })
    }

    /// Finds a good server to play on right now: people on it, a free place,
    /// no password and a short way.
    pub fn quick(&self, game: &str) -> Result<Visit, ServerError> {
        let listed = listed(game)?;
        let list = self.list(listed.game)?;
        let candidates: Vec<String> = list
            .servers
            .iter()
            .filter(|server| server.players > 0 && server.players < server.max_players)
            .take(query::MAX_AT_ONCE)
            .map(|server| server.address.clone())
            .collect();
        let mut answers: Vec<(i64, String)> = self
            .ping(listed.game, &candidates)?
            .into_iter()
            .filter_map(|answer| {
                let facts = answer.facts?;
                let score = suitability(facts.players?, facts.max_players?, answer.ping?)?;
                Some((score, answer.address))
            })
            .collect();
        answers.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        // Looked at closely, some busy servers turn out to be full of bots.
        answers
            .into_iter()
            .take(8)
            .filter_map(|(_, address)| self.visit(listed.game, &address).ok())
            .filter(|visit| visit.details.facts.password != Some(true))
            .filter_map(|visit| {
                let facts = &visit.details.facts;
                let players = facts.players?;
                let bots = visit.details.players.iter().filter(|player| player.bot);
                let people = players.saturating_sub(u32::try_from(bots.count()).ok()?);
                suitability(players, facts.max_players?, visit.ping)?;
                let score = suitability(people, facts.max_players?, visit.ping)?;
                Some((score, visit))
            })
            .max_by_key(|(score, _)| *score)
            .map(|(_, visit)| visit)
            .ok_or(ServerError::NoneSuitable)
    }

    // --------------------------------------------------------- saved servers

    fn saved_file(&self) -> PathBuf {
        self.directory.join(SAVED_FILE_NAME)
    }

    fn all_saved(&self) -> BTreeMap<String, SavedServers> {
        fs::read(self.saved_file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Favourites and the last servers joined.
    pub fn saved(&self, game: &str) -> Result<SavedServers, ServerError> {
        let listed = listed(game)?;
        Ok(self.all_saved().remove(listed.game).unwrap_or_default())
    }

    fn change_saved(
        &self,
        game: &'static str,
        change: impl FnOnce(&mut SavedServers) -> Result<(), ServerError>,
    ) -> Result<SavedServers, ServerError> {
        let _one_at_a_time = lock(&self.saving);
        let mut all = self.all_saved();
        let saved = all.entry(game.to_owned()).or_default();
        change(saved)?;
        let result = saved.clone();
        self.write(&self.saved_file(), &all)?;
        Ok(result)
    }

    fn to_save(&self, game: &'static str, address: &str) -> Result<SavedServer, ServerError> {
        let (name, target) = self
            .known(game, address)
            .ok_or_else(|| ServerError::UnknownServer(address.to_owned()))?;
        Ok(SavedServer {
            address: address.to_owned(),
            query_port: target.port(),
            name,
        })
    }

    /// Adds a server to the favourites or takes it out.
    pub fn set_favourite(
        &self,
        game: &str,
        address: &str,
        favourite: bool,
    ) -> Result<SavedServers, ServerError> {
        let listed = listed(game)?;
        let server = favourite
            .then(|| self.to_save(listed.game, address))
            .transpose()?;
        self.change_saved(listed.game, |saved| {
            saved.favourites.retain(|known| known.address != address);
            if let Some(server) = server {
                if saved.favourites.len() >= MAX_FAVOURITES {
                    return Err(ServerError::TooManyFavourites);
                }
                saved.favourites.push(server);
            }
            Ok(())
        })
    }

    /// Remembers that the user joined a server.
    pub fn joined(&self, game: &str, address: &str) -> Result<SavedServers, ServerError> {
        let listed = listed(game)?;
        let server = self.to_save(listed.game, address)?;
        self.change_saved(listed.game, |saved| {
            saved.recent.retain(|known| known.address != address);
            saved.recent.insert(0, server);
            saved.recent.truncate(MAX_RECENT);
            Ok(())
        })
    }

    /// Checks that a server is one of ours before a game is sent there.
    pub fn check(&self, game: &str, address: &str) -> Result<SocketAddrV4, ServerError> {
        let listed = listed(game)?;
        self.known(listed.game, address)
            .and_then(|_| address.parse().ok())
            .ok_or_else(|| ServerError::UnknownServer(address.to_owned()))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // Nothing in here leaves half-done work behind when it panics.
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

fn milliseconds(time: std::time::Duration) -> u32 {
    u32::try_from(time.as_millis()).unwrap_or(u32::MAX).max(1)
}

fn listed(game: &str) -> Result<&'static Listed, ServerError> {
    LISTED
        .iter()
        .find(|listed| listed.game == game)
        .ok_or_else(|| ServerError::UnknownGame(game.to_owned()))
}

fn public(game: &'static str, stored: &Stored, problem: Option<ErrorInfo>) -> ServerList {
    ServerList {
        game,
        servers: stored.servers.clone(),
        fetched: stored.fetched,
        next: stored.attempted + LIST_INTERVAL,
        problem,
    }
}

/// How good a server is for playing right now. `None`: not at all.
fn suitability(players: u32, places: u32, ping: u32) -> Option<i64> {
    if players == 0 || players >= places || ping > 250 {
        return None;
    }
    // Company counts up to a full round, then only the distance matters.
    Some(i64::from(players.min(12)) * 12 - i64::from(ping))
}

/// Only addresses that can belong to a server on the internet.
fn acceptable(ip: Ipv4Addr, allow_local: bool) -> bool {
    if ip.is_loopback() {
        return allow_local;
    }
    !(ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_documentation()
        || ip.octets()[0] == 0
        || ip.octets()[0] >= 240
        || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1])))
}

/// Reads an answer of 333networks: `[[server, ...], {"total": n}]`. Entries
/// that make no sense are left out; an answer of another shape is an error.
fn read_list(bytes: &[u8], allow_local: bool) -> Result<(Vec<Server>, usize), ServerError> {
    use serde_json::Value;
    let (entries, summary): (Vec<Value>, Value) =
        serde_json::from_slice(bytes).map_err(|e| ServerError::BadList(e.to_string()))?;
    let total = summary["total"].as_u64().unwrap_or(0) as usize;

    let servers = entries
        .iter()
        .filter_map(|entry| {
            let word = |key: &str| text::from_web(entry[key].as_str().unwrap_or_default());
            // Numbers sometimes come as text.
            let number = |key: &str| {
                let value = &entry[key];
                value
                    .as_u64()
                    .or_else(|| value.as_str()?.trim().parse().ok())
            };
            let port = |key: &str| {
                number(key)
                    .and_then(|n| u16::try_from(n).ok())
                    .filter(|&n| n != 0)
            };
            let count = |key: &str| {
                u32::try_from(number(key).unwrap_or(0))
                    .unwrap_or(0)
                    .min(999)
            };

            let ip = entry["ip"].as_str()?.trim_start_matches("::ffff:");
            let ip: Ipv4Addr = ip.parse().ok()?;
            let host_port = port("hostport")?;
            if !acceptable(ip, allow_local) {
                return None;
            }
            let address = format!("{ip}:{host_port}");
            let name = word("hostname");
            let map = word("mapname");
            let map_title = word("maptitle");
            let country = word("country").to_ascii_uppercase();
            Some(Server {
                name: if name.is_empty() {
                    address.clone()
                } else {
                    name
                },
                address,
                query_port: port("queryport").or(host_port.checked_add(1))?,
                map_title: if map_title == map {
                    String::new()
                } else {
                    map_title
                },
                map,
                mode: word("gametype"),
                country: if country.len() == 2 && country.bytes().all(|b| b.is_ascii_uppercase()) {
                    country
                } else {
                    String::new()
                },
                players: count("numplayers"),
                max_players: count("maxplayers"),
            })
        })
        .collect();
    Ok((servers, total))
}

/// The map on which a hub waits. People there are choosing a match.
const HUB_MAP: &str = "UT-Entry";

/// Reads the answer of the master server of the Unreal Tournament of 2014:
/// a list of sessions as Epic's service used to describe them.
fn read_unreal4_list(bytes: &[u8], allow_local: bool) -> Result<Vec<Server>, ServerError> {
    use serde_json::Value;
    let entries: Vec<Value> =
        serde_json::from_slice(bytes).map_err(|e| ServerError::BadList(e.to_string()))?;
    let mut seen = HashSet::new();
    let mut servers: Vec<Server> = entries
        .iter()
        .filter_map(|entry| {
            let about = &entry["attributes"];
            let word = |value: &Value| text::from_web(value.as_str().unwrap_or_default().trim());
            let count = |value: &Value| u32::try_from(value.as_u64()?).ok().map(|n| n.min(999));
            let ip: Ipv4Addr = entry["serverAddress"].as_str()?.trim().parse().ok()?;
            let port = u16::try_from(entry["serverPort"].as_u64()?).ok()?;
            if port == 0 || !acceptable(ip, allow_local) {
                return None;
            }
            let address = format!("{ip}:{port}");
            if !seen.insert(address.clone()) {
                return None;
            }
            let name = [&about["UT_SERVERNAME_s"], &entry["serverName"]]
                .into_iter()
                .map(word)
                .find(|name| !name.is_empty())
                .unwrap_or_else(|| address.clone());
            let map = word(&about["MAPNAME_s"]);
            let hub = map == HUB_MAP;
            Some(Server {
                address,
                // The servers answer where the game is played.
                query_port: port,
                name,
                map: if hub { String::new() } else { map },
                map_title: String::new(),
                mode: if hub {
                    "Hub".to_owned()
                } else {
                    word(&about["GAMENAME_s"])
                },
                country: String::new(),
                players: count(&about["UT_PLAYERONLINE_i"])
                    .or_else(|| count(&entry["totalPlayers"]))
                    .unwrap_or(0),
                max_players: count(&about["UT_MAXPLAYERS_i"]).unwrap_or(0),
            })
        })
        .collect();
    servers.sort_by(|a, b| b.players.cmp(&a.players).then_with(|| a.name.cmp(&b.name)));
    Ok(servers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn the_list_of_the_pre_alpha_is_read() {
        let list = br#"[
            {"serverName":"[DS]x","serverAddress":"85.215.170.86","serverPort":7777,"totalPlayers":0,
             "attributes":{"MAPNAME_s":"DM-Chill","GAMENAME_s":"Deathmatch","UT_SERVERNAME_s":"A server ",
                           "UT_PLAYERONLINE_i":3,"UT_MAXPLAYERS_i":15}},
            {"serverName":"hub","serverAddress":"109.230.239.30","serverPort":7877,"totalPlayers":4,
             "attributes":{"MAPNAME_s":"UT-Entry","UT_MAXPLAYERS_i":60}},
            {"serverName":"again","serverAddress":"109.230.239.30","serverPort":7877,"attributes":{}},
            {"serverName":"at home","serverAddress":"192.168.1.2","serverPort":7777,"attributes":{}},
            {"serverName":"no port","serverAddress":"85.215.170.86","attributes":{}},
            {}
        ]"#;
        let servers = read_unreal4_list(list, false).unwrap();
        assert_eq!(servers.len(), 2);
        let (hub, server) = (&servers[0], &servers[1]);
        assert_eq!(
            (hub.name.as_str(), hub.mode.as_str(), hub.map.as_str()),
            ("hub", "Hub", "")
        );
        assert_eq!((hub.players, hub.max_players), (4, 60));
        assert_eq!(server.address, "85.215.170.86:7777");
        assert_eq!(server.query_port, 7777);
        assert_eq!(
            (server.name.as_str(), server.map.as_str()),
            ("A server", "DM-Chill")
        );
        assert_eq!((server.players, server.max_players), (3, 15));
        assert!(read_unreal4_list(b"{}", false).is_err());
    }

    const LIST: &str = r#"[[
        {"ip":"82.39.133.159","hostport":7777,"queryport":7778,"hostname":"A &gt; <b>B</b>","mapname":"CTF-Face","maptitle":"Facing Worlds","gametype":"CTFGame","country":"GB","numplayers":3,"maxplayers":32},
        {"ip":"82.39.133.159","hostport":7777,"queryport":7778,"hostname":"again","mapname":"x","gametype":"y","country":null,"numplayers":3,"maxplayers":32},
        {"ip":"::ffff:84.83.176.234","hostport":"9000","hostname":"","mapname":"DM-Deck16][","maptitle":null,"gametype":"","country":"x<","numplayers":"7","maxplayers":8},
        {"ip":"192.168.0.1","hostport":7777,"hostname":"at home"},
        {"ip":"not an address","hostport":7777},
        {"ip":"82.39.133.159","hostport":0},
        {}
    ],{"players":10,"total":7}]"#;

    fn book(dir: &tempfile::TempDir, answer: &'static str) -> (ServerBook, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let counter = asked.clone();
        let book = ServerBook::with(dir.path(), true, move |address| {
            counter.fetch_add(1, Ordering::SeqCst);
            assert!(address.starts_with("https://"), "{address}");
            if answer.is_empty() {
                return Err(WebError::Status {
                    host: web::host(address),
                    status: 503,
                });
            }
            Ok(answer.as_bytes().to_vec())
        });
        (book, asked)
    }

    #[test]
    fn the_list_is_read_and_nonsense_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let (book, _) = book(&dir, LIST);
        let list = book.list_at("ut99", 1_000_000).unwrap();
        assert_eq!(list.servers.len(), 2);
        // Most players first.
        let first = &list.servers[0];
        assert_eq!(first.address, "84.83.176.234:9000");
        assert_eq!(first.query_port, 9001);
        assert_eq!(first.name, "84.83.176.234:9000");
        assert_eq!((first.players, first.country.as_str()), (7, ""));
        let second = &list.servers[1];
        assert_eq!(second.name, "A > <b>B</b>");
        assert_eq!(second.map_title, "Facing Worlds");
        assert_eq!(second.country, "GB");
    }

    #[test]
    fn nobody_is_asked_more_often_than_every_eight_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let (first, asked) = book(&dir, LIST);
        let start = 1_000_000;
        first.list_at("ut99", start).unwrap();
        first.list_at("ut99", start + LIST_INTERVAL - 1).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // Another game is another list.
        first.list_at("unreal", start).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 2);

        // A restart changes nothing.
        let (second, asked) = book(&dir, LIST);
        let list = second.list_at("ut99", start + 10).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        assert_eq!(
            (list.fetched, list.next),
            (Some(start), start + LIST_INTERVAL)
        );
        assert_eq!(list.servers.len(), 2);
        second.list_at("ut99", start + LIST_INTERVAL).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // Nor does a clock that was set back a little.
        second.list_at("ut99", start + LIST_INTERVAL - 60).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_failed_attempt_keeps_the_old_list_and_also_waits() {
        let dir = tempfile::tempdir().unwrap();
        let start = 1_000_000;
        book(&dir, LIST).0.list_at("ut99", start).unwrap();
        for answer in ["", "{}", "<html>"] {
            let (book, asked) = book(&dir, answer);
            let later = start + 10 * LIST_INTERVAL * (1 + answer.len() as u64);
            let list = book.list_at("ut99", later).unwrap();
            let code = list.problem.unwrap().code;
            assert_eq!(
                code,
                if answer.is_empty() {
                    "web-refused"
                } else {
                    "server-list-damaged"
                }
            );
            assert_eq!(list.servers.len(), 2);
            assert_eq!(list.fetched, Some(start));
            let list = book.list_at("ut99", later + 5).unwrap();
            assert!(list.problem.is_none());
            assert_eq!(asked.load(Ordering::SeqCst), 1);
        }
    }

    #[test]
    fn a_damaged_file_does_not_lead_to_a_new_request() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("servers")).unwrap();
        fs::write(dir.path().join("servers/ut99.json"), b"{").unwrap();
        let (book, asked) = book(&dir, LIST);
        assert!(book.list("ut99").unwrap().servers.is_empty());
        assert_eq!(asked.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn only_known_servers_are_asked_or_joined() {
        let dir = tempfile::tempdir().unwrap();
        let (book, _) = book(&dir, LIST);
        book.list_at("ut99", 1_000_000).unwrap();
        for address in [
            "8.8.8.8:53",
            "127.0.0.1:22",
            "example.org:80",
            "",
            "1.2.3.4:5?x",
        ] {
            let error = book.ping("ut99", &[address.to_owned()]).unwrap_err();
            assert_eq!(error.code(), "unknown-server", "{address}");
            assert_eq!(
                book.visit("ut99", address).unwrap_err().code(),
                "unknown-server"
            );
            assert_eq!(
                book.check("ut99", address).unwrap_err().code(),
                "unknown-server"
            );
            assert_eq!(
                book.set_favourite("ut99", address, true)
                    .unwrap_err()
                    .code(),
                "unknown-server"
            );
        }
        // A server of one game is unknown to the others.
        assert!(book.check("ut99", "84.83.176.234:9000").is_ok());
        assert!(book.check("ut2004", "84.83.176.234:9000").is_err());
        assert_eq!(book.list("doom").unwrap_err().code(), "no-server-list");
    }

    #[test]
    fn favourites_stay_even_if_the_server_leaves_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let address = "84.83.176.234:9000";
        {
            let (book, _) = book(&dir, LIST);
            book.list_at("ut99", 1_000_000).unwrap();
            book.set_favourite("ut99", address, true).unwrap();
            book.set_favourite("ut99", address, true).unwrap();
            for other in [address, "82.39.133.159:7777", address] {
                book.joined("ut99", other).unwrap();
            }
        }
        let (book, _) = book(&dir, r#"[[],{"total":0}]"#);
        book.list_at("ut99", 2_000_000).unwrap();
        let saved = book.saved("ut99").unwrap();
        assert_eq!(saved.favourites.len(), 1);
        assert_eq!(saved.recent.len(), 2);
        assert_eq!(saved.recent[0].address, address);
        assert!(book.check("ut99", address).is_ok());
        assert!(book.saved("ut2004").unwrap().favourites.is_empty());
        let saved = book.set_favourite("ut99", address, false).unwrap();
        assert!(saved.favourites.is_empty());
    }

    #[test]
    fn a_good_server_has_company_room_and_a_short_way() {
        assert!(suitability(0, 16, 20).is_none());
        assert!(suitability(16, 16, 20).is_none());
        assert!(suitability(8, 16, 900).is_none());
        assert!(suitability(8, 16, 40) > suitability(2, 16, 40));
        assert!(suitability(8, 16, 40) > suitability(8, 16, 120));
        assert!(suitability(6, 16, 40) > suitability(12, 16, 200));
    }

    #[test]
    fn addresses_inside_networks_are_not_accepted() {
        for ip in [
            "10.0.0.1",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.1.1",
            "224.0.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "100.64.0.1",
            "127.0.0.1",
        ] {
            assert!(!acceptable(ip.parse().unwrap(), false), "{ip}");
        }
        assert!(acceptable("82.39.133.159".parse().unwrap(), false));
    }
}
