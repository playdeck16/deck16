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
//! If it does not answer, others who keep the same list are asked. A few
//! further master servers know servers that are missing there; those are
//! added once they have answered themselves (see [`masters`]). Unreal
//! Tournament 3 has a list of its own at UT3.sk. No master server had a list
//! for Unreal Tournament 2003 when this was written, so Deck16 knows the
//! servers that are left by itself.
//!
//! Everything else is asked from the game servers directly (see [`query`]),
//! and only from servers on the list or saved by the user. An address of
//! the user's own choice comes in through one door, [`ServerBook::enter`],
//! which reads it strictly (see [`typed`]) before anything is asked there.

pub mod ahead;
pub mod join;
pub mod masters;
pub mod query;
pub mod text;
pub mod typed;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::api::ErrorInfo;
use crate::web::{self, WebError};
use masters::Name;
use query::{Details, Facts, Protocol};

/// Seconds between two requests for the same list.
pub const LIST_INTERVAL: u64 = 8 * 60;
/// How long the list of files of a server holds while it stays on its map.
const SAID_HOLDS: Duration = Duration::from_secs(15 * 60);
/// How long a server that did not answer is left in peace.
const SILENCE_HOLDS: Duration = Duration::from_secs(3 * 60);
/// Directory of the lists inside the Deck16 data directory.
pub const SERVERS_DIR_NAME: &str = "servers";

const MAX_LIST_BYTES: u64 = 8 * 1024 * 1024;
const PAGE_SIZE: usize = 1000;
const MAX_PAGES: usize = 4;
const MAX_FAVOURITES: usize = 200;
const MAX_RECENT: usize = 8;
/// How many addresses typed in are kept.
const MAX_TYPED: usize = 8;
/// How long it holds where the name of a machine leads.
const LOOKED_UP_HOLDS: Duration = Duration::from_secs(5 * 60);
/// How long it holds that a name leads nowhere.
const NOWHERE_HOLDS: Duration = Duration::from_secs(60);
const SAVED_FILE_NAME: &str = "saved.json";

/// A game whose servers can be listed.
struct Listed {
    game: &'static str,
    /// Who has the list, with the name to show. The first that answers with
    /// servers counts; the others are there if it does not.
    lists: &'static [(&'static str, &'static str)],
    /// Master servers that know some more, each with its name to show.
    masters: &'static [(&'static str, &'static str)],
    /// What the game is called there.
    name: Option<Name>,
    protocol: Protocol,
}

/// Between two questions to servers of which only an address is known.
const PAUSE: Duration = Duration::from_millis(12);
/// How many of those are asked in one go.
const MAX_UNKNOWN: usize = 400;
/// After this many seconds a server that was silent gets another chance.
const SILENCE: u64 = 24 * 60 * 60;
/// What stands for the servers Deck16 knows by itself.
const OURSELVES: &str = "Deck16";

/// Five who keep the list of 1998 and know servers the others do not.
const MORE_1998: &[(&str, &str)] = &[
    ("master.oldunreal.com", "OldUnreal"),
    ("gsm.qtracker.com", "Qtracker"),
    ("master.hypercoop.tk", "HyperCoop"),
    ("master.opnheat.net", "OpnHeat"),
    ("master-au.unrealarchive.org", "Unreal Archive"),
];

/// The servers of Unreal Tournament 2003 that answered in December 2026.
pub(crate) const UT2003_SERVERS: [(&str, &str); 3] = [
    ("93.107.154.27:7899", "SCaRYeiRe Classic"),
    ("93.107.154.27:7777", "SCaRYeiRe Mutant"),
    ("91.98.228.35:7777", "Masters Of Blood"),
];

/// The servers of Unreal II XMP that answered in December 2026. The list of
/// its community wants a key of the game before it says anything. Unreal II
/// itself has no servers: whoever goes to one of these plays XMP.
const XMP_SERVERS: [(&str, &str); 4] = [
    ("5.101.141.169:7777", "XMP Bots Server"),
    ("5.101.141.163:7777", "EQ's UK U2XMP Server #1"),
    ("5.101.141.163:8888", "EQ's Conquest/Aircraft Server"),
    ("74.133.100.165:7737", "Chaptor 1 ~ XMP"),
];

/// The games whose servers Deck16 knows by itself.
fn known_of(game: &str) -> &'static [(&'static str, &'static str)] {
    match game {
        "ut2003" => &UT2003_SERVERS,
        "unreal2" => &XMP_SERVERS,
        _ => &[],
    }
}

const LISTED: [Listed; 7] = [
    Listed {
        game: "unreal",
        lists: &[
            ("https://master.333networks.com/json/unreal", "333networks"),
            ("https://master.errorist.eu/json/unreal", "Errorist"),
            (
                "https://master.newbiesplayground.net/json/unreal",
                "Newbies Playground",
            ),
        ],
        masters: MORE_1998,
        name: Some(Name("unreal", "DAncRK")),
        protocol: Protocol::Gamespy,
    },
    Listed {
        game: "ut99",
        lists: &[
            ("https://master.333networks.com/json/ut", "333networks"),
            ("https://master.errorist.eu/json/ut", "Errorist"),
            (
                "https://master.newbiesplayground.net/json/ut",
                "Newbies Playground",
            ),
            ("https://master.gonespy.com/json/ut", "GoneSpy"),
        ],
        masters: MORE_1998,
        name: Some(Name("ut", "Z5Nfb0")),
        protocol: Protocol::Gamespy,
    },
    Listed {
        game: "ut2003",
        lists: &[("https://master.333networks.com/json/ut2003", "333networks")],
        masters: &[],
        name: None,
        protocol: Protocol::Ut2004,
    },
    Listed {
        game: "unreal2",
        lists: &[],
        masters: &[],
        name: None,
        protocol: Protocol::Ut2004,
    },
    Listed {
        game: "ut2004",
        lists: &[
            (
                "https://ut2004master.333networks.com/json/ut2004",
                "333networks",
            ),
            ("https://ut2004master.errorist.eu/json/ut2004", "Errorist"),
            ("https://ut2004master.gonespy.com/json/ut2004", "GoneSpy"),
        ],
        masters: &[],
        name: None,
        protocol: Protocol::Ut2004,
    },
    Listed {
        game: "ut3",
        lists: &[],
        masters: &[
            ("ut3.sk", "UT3.sk"),
            ("renwspy.com", "renwspy"),
            ("u3.opnheat.net", "OpnHeat"),
        ],
        name: Some(Name("ut3pc", "nT2Mtz")),
        protocol: Protocol::Unreal3,
    },
    Listed {
        game: "ut4",
        lists: &[(
            "https://master-ut4.timiimit.com/ut/api/matchmaking/session/matchMakingRequest",
            "UT4 Master Server",
        )],
        masters: &[],
        name: None,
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
    #[error("this server is neither on the list nor saved")]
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
    #[error("this is not the address of a server")]
    BadAddress,
    #[error("no machine is known by the name {0}")]
    NoSuchHost(String),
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
        "server-address-wrong",
        "server-not-found",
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
            ServerError::BadAddress => "server-address-wrong",
            ServerError::NoSuchHost(_) => "server-not-found",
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
    /// A match inside a hub of the pre-alpha.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosted: Option<Hosted>,
}

/// A match somebody opened in a hub: a server of its own for as long as it
/// lasts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hosted {
    /// The address of the hub.
    pub hub: String,
    pub state: MatchState,
    /// The points of the teams, such as `3:2`.
    pub score: String,
    /// Only those who have the add-on NetcodePlus can join.
    pub netcode_plus: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MatchState {
    Waiting,
    Running,
    Over,
}

impl MatchState {
    fn read(state: &str) -> Self {
        match state {
            "WaitingToStart" | "EnteringMap" | "PlayerIntro" | "CountdownToBegin" => Self::Waiting,
            "WaitingPostMatch" | "MapVoteHappening" | "LeavingMap" | "Aborted" => Self::Over,
            _ => Self::Running,
        }
    }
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
    /// Who the servers are from, with the names to show.
    pub sources: Vec<String>,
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
    /// `ip:port`, or `name:port` if the user typed the name of a machine.
    pub address: String,
    pub query_port: u16,
    /// Its name when it was saved.
    pub name: String,
    /// The user typed the address in. Only such a server may be in the same
    /// house, or have a name that is looked up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
}

/// What came of an address the user typed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entered {
    /// How the server is called from now on.
    pub address: String,
    pub saved: SavedServers,
}

/// A server Deck16 may ask and send a game to.
struct Known {
    name: String,
    host: String,
    port: u16,
    query_port: u16,
    by_hand: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedServers {
    #[serde(default)]
    pub favourites: Vec<SavedServer>,
    /// The last servers joined, newest first.
    #[serde(default)]
    pub recent: Vec<SavedServer>,
    /// The last addresses typed in, newest first.
    #[serde(default)]
    pub typed: Vec<SavedServer>,
}

/// The stored list, with the time of the last attempt.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Stored {
    attempted: u64,
    fetched: Option<u64>,
    servers: Vec<Server>,
    #[serde(default)]
    sources: Vec<String>,
    /// Addresses that did not answer, and when they were asked.
    #[serde(default)]
    silent: BTreeMap<SocketAddrV4, u64>,
}

type Fetch = dyn Fn(&str) -> Result<Vec<u8>, WebError> + Send + Sync;

/// What a round of questions for a list brought.
#[derive(Default)]
struct Found {
    servers: Vec<Server>,
    sources: Vec<String>,
}

impl Found {
    /// Takes servers over that are not there yet. Whoever had one that was
    /// missing is named.
    fn add(&mut self, servers: Vec<Server>, source: &str) {
        let mut seen: HashSet<String> = self.servers.iter().map(|s| s.address.clone()).collect();
        let before = self.servers.len();
        self.servers.extend(
            servers
                .into_iter()
                .filter(|s| seen.insert(s.address.clone())),
        );
        if self.servers.len() > before {
            self.sources.push(source.to_owned());
        }
    }
}

/// When a server was asked, on which map it was, and what it said.
type Said = (Instant, String, Option<Arc<join::Needs>>);

/// All of the above for one data directory.
pub struct ServerBook {
    directory: PathBuf,
    fetch: Box<Fetch>,
    /// Addresses on this machine are only for tests.
    allow_local: bool,
    /// The stored lists, read once.
    lists: Mutex<HashMap<&'static str, Stored>>,
    /// Keeps two fetches from overlapping. Whoever only wants to know a
    /// server does not wait for them.
    fetching: Mutex<()>,
    /// Only one round of questions at a time.
    asking: Mutex<()>,
    saving: Mutex<()>,
    /// What servers said they need, by address. `None`: they said nothing.
    needs: Mutex<HashMap<String, Said>>,
    /// Where the names of machines lead, and since when that is known.
    looked_up: Mutex<HashMap<String, (Instant, Option<Ipv4Addr>)>>,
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
            fetching: Mutex::default(),
            asking: Mutex::default(),
            saving: Mutex::default(),
            needs: Mutex::default(),
            looked_up: Mutex::default(),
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
        let _one_at_a_time = lock(&self.fetching);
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
        stored
            .silent
            .retain(|_, asked| now.abs_diff(*asked) < SILENCE);
        let mut silent = stored.silent.clone();
        drop(lists);
        let fetched = self.fetch_all(listed, &mut silent, now);
        let mut lists = lock(&self.lists);
        let stored = self.stored(&mut lists, listed.game);
        stored.silent = silent;
        let problem = match fetched {
            Ok(found) => {
                stored.fetched = Some(now);
                stored.servers = found.servers;
                stored.sources = found.sources;
                self.store(listed.game, stored)?;
                None
            }
            Err(error) => Some(ErrorInfo::from(&error)),
        };
        Ok(public(listed.game, stored, problem))
    }

    /// Everybody who knows servers of a game at the same time, so that a slow
    /// one does not hold up the others. Only fails if nobody has an answer.
    fn fetch_all(
        &self,
        listed: &Listed,
        silent: &mut BTreeMap<SocketAddrV4, u64>,
        now: u64,
    ) -> Result<Found, ServerError> {
        let (list, masters) = std::thread::scope(|scope| {
            let masters: Vec<_> = if self.allow_local {
                Vec::new()
            } else {
                let ask = |&(host, source): &(&'static str, &'static str)| {
                    scope.spawn(move || (source, ask_master(listed, host)))
                };
                listed.masters.iter().map(ask).collect()
            };
            let list = self.fetch_lists(listed);
            let masters: Vec<_> = masters
                .into_iter()
                .filter_map(|one| one.join().ok())
                .collect();
            (list, masters)
        });
        let mut found = Found::default();
        let mut problem = None;
        match list {
            Ok(list) => found = list,
            Err(error) => problem = Some(error),
        }
        if !known_of(listed.game).is_empty() {
            found.add(self.ask_known(listed)?, OURSELVES);
            problem = None;
        }
        let mut unknown: Vec<(SocketAddrV4, &str)> = Vec::new();
        for (source, answer) in masters {
            match answer {
                Ok(Told::Servers(servers)) => {
                    found.add(servers, source);
                    problem = None;
                }
                Ok(Told::Addresses(addresses)) => {
                    unknown.extend(addresses.into_iter().map(|address| (address, source)));
                }
                Err(error) => {
                    if listed.lists.is_empty() && found.servers.is_empty() {
                        problem.get_or_insert(ServerError::Network(error));
                    }
                }
            }
        }
        self.add_unknown(listed, &mut found, unknown, silent, now)?;
        if let (Some(problem), true) = (problem, found.servers.is_empty()) {
            return Err(problem);
        }
        found
            .servers
            .sort_by(|a, b| b.players.cmp(&a.players).then_with(|| a.name.cmp(&b.name)));
        Ok(found)
    }

    /// Asks servers of which only an address is known how they are, and adds
    /// those that answer.
    fn add_unknown(
        &self,
        listed: &Listed,
        found: &mut Found,
        unknown: Vec<(SocketAddrV4, &str)>,
        silent: &mut BTreeMap<SocketAddrV4, u64>,
        now: u64,
    ) -> Result<(), ServerError> {
        let mut seen: HashSet<SocketAddrV4> = found
            .servers
            .iter()
            .filter_map(Server::query_address)
            .collect();
        let unknown: Vec<_> = unknown
            .into_iter()
            .filter(|(at, _)| at.port() >= 1024 && acceptable(*at.ip(), self.allow_local))
            .filter(|(at, _)| !silent.contains_key(at) && seen.insert(*at))
            .take(MAX_UNKNOWN)
            .collect();
        if unknown.is_empty() {
            return Ok(());
        }
        let targets: Vec<_> = unknown.iter().map(|(at, _)| *at).collect();
        let mut answers = {
            let _one_at_a_time = lock(&self.asking);
            query::ask_in_turn(listed.protocol, &targets, PAUSE).map_err(ServerError::Network)?
        };
        if answers.is_empty() {
            // More likely our own line than all of them.
            return Ok(());
        }
        for (at, source) in unknown {
            match answers.remove(&at) {
                Some((_, facts)) => {
                    let port = facts.port.unwrap_or(at.port() - 1);
                    let server = server_from(*at.ip(), port, at.port(), facts);
                    found.add(vec![server], source);
                }
                None => {
                    silent.insert(at, now);
                }
            }
        }
        found.sources.dedup();
        let mut named = HashSet::new();
        found.sources.retain(|source| named.insert(source.clone()));
        Ok(())
    }

    /// The list of the first who has one.
    fn fetch_lists(&self, listed: &Listed) -> Result<Found, ServerError> {
        let mut problem = None;
        for (address, source) in listed.lists {
            match self.fetch_pages(listed.protocol, address) {
                Ok(servers) if !servers.is_empty() => {
                    let mut found = Found::default();
                    found.add(servers, source);
                    return Ok(found);
                }
                // An empty list is an answer, but somebody else may know more.
                Ok(_) => {}
                Err(error) => problem = problem.or(Some(error)),
            }
        }
        problem.map_or_else(|| Ok(Found::default()), Err)
    }

    /// The servers Deck16 knows by itself, as they are right now. Those that
    /// are silent are left out, unless all are: then it is the network.
    fn ask_known(&self, listed: &Listed) -> Result<Vec<Server>, ServerError> {
        let mut servers = known_servers(listed.game);
        let targets: Vec<_> = servers.iter().filter_map(Server::query_address).collect();
        let answers = {
            let _one_at_a_time = lock(&self.asking);
            query::ask(listed.protocol, &targets).map_err(ServerError::Network)?
        };
        if answers.is_empty() {
            return Ok(servers);
        }
        servers.retain_mut(|server| {
            let target = server.query_address();
            let Some((_, facts)) = target.and_then(|target| answers.get(&target)) else {
                return false;
            };
            if !facts.name.is_empty() {
                server.name = facts.name.clone();
            }
            server.map = facts.map.clone();
            server.mode = facts.mode.clone();
            server.players = facts.players.unwrap_or(0);
            server.max_players = facts.max_players.unwrap_or(0);
            true
        });
        Ok(servers)
    }

    fn fetch_pages(&self, protocol: Protocol, list: &str) -> Result<Vec<Server>, ServerError> {
        if protocol == Protocol::Unreal4 {
            return read_unreal4_list(&(self.fetch)(list)?, self.allow_local);
        }
        let mut servers = Vec::new();
        for page in 1..=MAX_PAGES {
            let bytes = (self.fetch)(&format!("{list}?r={PAGE_SIZE}&p={page}"))?;
            let (entries, total) = read_list(&bytes, self.allow_local)?;
            servers.extend(entries);
            if total <= page * PAGE_SIZE {
                break;
            }
        }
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
            .and_then(|()| crate::patient::rename(&fresh, file))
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

    /// The files a server needs while it plays `map`. Asking is a visit at
    /// the door of the server, and many let nobody in who comes too often. So
    /// an answer holds for a while, and no answer does too. `None` for games
    /// whose servers cannot be asked, and for servers that do not say.
    pub fn needs(&self, game: &str, address: &str, map: &str) -> Option<Arc<join::Needs>> {
        let listed = listed(game)
            .ok()
            .filter(|listed| join::can_ask(listed.game))?;
        let door = self.door(&self.known(listed.game, address)?)?;
        {
            let mut needs = lock(&self.needs);
            needs.retain(|_, (when, _, said)| {
                let holds = if said.is_some() {
                    SAID_HOLDS
                } else {
                    SILENCE_HOLDS
                };
                when.elapsed() < holds
            });
            if let Some((_, of, said)) = needs.get(address) {
                if of == map || said.is_none() {
                    return said.clone();
                }
            }
        }
        let said = join::ask(listed.game, door).ok().map(Arc::new);
        let answer = (Instant::now(), map.to_owned(), said.clone());
        lock(&self.needs).insert(address.to_owned(), answer);
        said
    }

    /// A server from the list or saved by the user.
    fn known(&self, game: &'static str, address: &str) -> Option<Known> {
        let known = |name: String, query_port, by_hand| {
            let (host, port) = address.rsplit_once(':')?;
            Some(Known {
                name,
                host: host.to_owned(),
                port: port.parse().ok()?,
                query_port,
                by_hand,
            })
        };
        // Those on the list have a number, never a name.
        let on_the_list = self.on_the_list(game, address);
        if let Some(server) = on_the_list.filter(|server| server.query_address().is_some()) {
            return known(server.name, server.query_port, false);
        }
        let saved = self.saved(game).ok()?;
        // Typed in once, it stays that wherever it is saved.
        let mut all: Vec<SavedServer> = saved
            .typed
            .into_iter()
            .chain(saved.favourites)
            .chain(saved.recent)
            .filter(|server| server.address == address)
            .collect();
        let by_hand = all.iter().any(|server| server.by_hand);
        // One without a name of its own was silent, and its port is a guess.
        let told = all.iter().position(|server| server.name != address);
        if all.is_empty() {
            return None;
        }
        let server = all.swap_remove(told.unwrap_or(0));
        let found = known(server.name, server.query_port, by_hand)?;
        let ours = if found.by_hand {
            // The file may have been changed since.
            typed::read(address).is_some_and(|typed| typed.address() == address)
        } else {
            let ip = found.host.parse();
            ip.is_ok_and(|ip| acceptable(ip, self.allow_local))
        };
        ours.then_some(found)
    }

    /// Where the machine of a server is, if its name leads anywhere.
    fn machine(&self, known: &Known) -> Option<Ipv4Addr> {
        if let Ok(ip) = known.host.parse() {
            return Some(ip);
        }
        if !known.by_hand {
            return None;
        }
        if let Some((when, ip)) = lock(&self.looked_up).get(&known.host) {
            // Without a line no name leads anywhere; that is soon over.
            let holds = if ip.is_some() {
                LOOKED_UP_HOLDS
            } else {
                NOWHERE_HOLDS
            };
            if when.elapsed() < holds {
                return *ip;
            }
        }
        self.look_up(&known.host)
    }

    fn look_up(&self, host: &str) -> Option<Ipv4Addr> {
        let ip = typed::look_up(host);
        lock(&self.looked_up).insert(host.to_owned(), (Instant::now(), ip));
        ip
    }

    /// Whoever asks for one server does not hear of an old failure, which
    /// may only have been a line that was down.
    fn look_again(&self, known: &Known) {
        let mut looked_up = lock(&self.looked_up);
        if looked_up
            .get(&known.host)
            .is_some_and(|(_, ip)| ip.is_none())
        {
            looked_up.remove(&known.host);
        }
    }

    /// Where a server is joined.
    fn door(&self, known: &Known) -> Option<SocketAddrV4> {
        Some(SocketAddrV4::new(self.machine(known)?, known.port))
    }

    /// Where to send questions about a server.
    fn target(&self, known: &Known) -> Option<SocketAddrV4> {
        Some(SocketAddrV4::new(self.machine(known)?, known.query_port))
    }

    /// Asks servers how they are. Only the first [`query::MAX_AT_ONCE`] are
    /// asked, one call after the other, however many calls come in.
    pub fn ping(&self, game: &str, addresses: &[String]) -> Result<Vec<Answer>, ServerError> {
        let listed = listed(game)?;
        let mut wanted = Vec::new();
        for address in addresses.iter().take(query::MAX_AT_ONCE) {
            let known = self
                .known(listed.game, address)
                .ok_or_else(|| ServerError::UnknownServer(address.clone()))?;
            wanted.push((address, known));
        }
        // Side by side: a name that is slow to look up holds up no other.
        let targets: Vec<(&String, Option<SocketAddrV4>)> = std::thread::scope(|scope| {
            let looks: Vec<_> = wanted
                .iter()
                .map(|(address, known)| {
                    let is_name = known.host.parse::<Ipv4Addr>().is_err();
                    let look = is_name.then(|| scope.spawn(move || self.target(known)));
                    (*address, known, look)
                })
                .collect();
            looks
                .into_iter()
                .map(|(address, known, look)| match look {
                    Some(look) => (address, look.join().ok().flatten()),
                    None => (address, self.target(known)),
                })
                .collect()
        });
        let mut asked: Vec<SocketAddrV4> =
            targets.iter().filter_map(|(_, target)| *target).collect();
        // A name and a number can lead to the same server.
        asked.sort_unstable();
        asked.dedup();
        let answers = {
            let _one_at_a_time = lock(&self.asking);
            query::ask(listed.protocol, &asked).map_err(ServerError::Network)?
        };
        Ok(targets
            .into_iter()
            .map(|(address, target)| {
                let (ping, facts) = match target.and_then(|target| answers.get(&target)) {
                    Some((took, facts)) => (
                        Some(milliseconds(*took)),
                        self.with_the_list(listed, address, facts.clone()),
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
        let known = self
            .known(listed.game, address)
            .ok_or_else(|| ServerError::UnknownServer(address.to_owned()))?;
        self.look_again(&known);
        let target = self
            .target(&known)
            .ok_or_else(|| ServerError::NoSuchHost(known.host.clone()))?;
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
        let known = self
            .known(game, address)
            .ok_or_else(|| ServerError::UnknownServer(address.to_owned()))?;
        Ok(SavedServer {
            address: address.to_owned(),
            query_port: known.query_port,
            name: known.name,
            by_hand: known.by_hand,
        })
    }

    /// Takes an address the user typed in, such as `192.168.0.5` or
    /// `ut.example.org:7800`, asks the server there once for its name, and
    /// writes it down. A server that says nothing is taken all the same:
    /// the game can still get in where questions are not answered.
    pub fn enter(&self, game: &str, typed: &str) -> Result<Entered, ServerError> {
        let listed = listed(game)?;
        let typed = typed::read(typed).ok_or(ServerError::BadAddress)?;
        let address = typed.address();
        let server = if let Some(server) = self.on_the_list(listed.game, &address) {
            SavedServer {
                address: address.clone(),
                query_port: server.query_port,
                name: server.name,
                by_hand: true,
            }
        } else {
            let ip = self
                .look_up(&typed.host)
                .ok_or(ServerError::NoSuchHost(typed.host))?;
            let ports = typed::query_ports(listed.protocol, typed.port);
            let at = |port: &u16| SocketAddrV4::new(ip, *port);
            let targets: Vec<_> = ports.iter().map(at).collect();
            let answers = {
                let _one_at_a_time = lock(&self.asking);
                // Without a line nothing is said either; it is kept anyway.
                query::ask(listed.protocol, &targets).unwrap_or_default()
            };
            let answer = ports.iter().find_map(|port| {
                let (_, facts) = answers.get(&at(port))?;
                // The next server on the same machine is another one.
                let same = facts.port.is_none_or(|its| its == typed.port);
                same.then(|| (*port, facts.name.clone()))
            });
            // What is known of one that is silent now is not forgotten.
            let before = || {
                let known = self.known(listed.game, &address)?;
                Some((known.query_port, known.name))
            };
            let (query_port, name) = answer.or_else(before).unwrap_or((ports[0], String::new()));
            SavedServer {
                name: if name.is_empty() {
                    address.clone()
                } else {
                    name
                },
                address: address.clone(),
                query_port,
                by_hand: true,
            }
        };
        let saved = self.change_saved(listed.game, |saved| {
            // What is known of it now holds wherever it is saved.
            let others = saved.favourites.iter_mut().chain(&mut saved.recent);
            for known in others.filter(|known| known.address == address) {
                *known = server.clone();
            }
            saved.typed.retain(|known| known.address != address);
            saved.typed.insert(0, server);
            saved.typed.truncate(MAX_TYPED);
            Ok(())
        })?;
        Ok(Entered { address, saved })
    }

    /// Whether the user typed the address in: it may be somebody's home, and
    /// is no matter for a log.
    pub fn is_private(&self, game: &str, address: &str) -> bool {
        let listed = listed(game).ok();
        listed
            .and_then(|listed| self.known(listed.game, address))
            .is_none_or(|known| known.by_hand)
    }

    /// Forgets an address the user typed in. A favourite stays one.
    pub fn forget(&self, game: &str, address: &str) -> Result<SavedServers, ServerError> {
        let listed = listed(game)?;
        self.change_saved(listed.game, |saved| {
            saved.typed.retain(|known| known.address != address);
            let typed = |known: &SavedServer| known.by_hand && known.address == address;
            saved.recent.retain(|known| !typed(known));
            Ok(())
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
        let known = self
            .known(listed.game, address)
            .ok_or_else(|| ServerError::UnknownServer(address.to_owned()))?;
        self.look_again(&known);
        self.door(&known).ok_or(ServerError::NoSuchHost(known.host))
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
        sources: stored.sources.clone(),
        fetched: stored.fetched,
        next: stored.attempted + LIST_INTERVAL,
        problem,
    }
}

/// What a master server of old has to say.
enum Told {
    Addresses(Vec<SocketAddrV4>),
    Servers(Vec<Server>),
}

fn ask_master(listed: &Listed, host: &str) -> io::Result<Told> {
    let name = listed.name.ok_or(io::ErrorKind::Unsupported)?;
    if listed.protocol != Protocol::Unreal3 {
        return masters::addresses(host, name).map(Told::Addresses);
    }
    let servers = masters::described(host, name)?
        .into_iter()
        .filter(|one| acceptable(one.ip, false))
        .map(|one| server_from(one.ip, one.port, one.query_port, one.facts))
        .collect();
    Ok(Told::Servers(servers))
}

fn server_from(ip: Ipv4Addr, port: u16, query_port: u16, facts: Facts) -> Server {
    let address = format!("{ip}:{port}");
    Server {
        name: if facts.name.is_empty() {
            address.clone()
        } else {
            facts.name
        },
        address,
        query_port,
        map_title: if facts.map_title == facts.map {
            String::new()
        } else {
            facts.map_title
        },
        map: facts.map,
        mode: facts.mode,
        country: String::new(),
        players: facts.players.unwrap_or(0).min(999),
        max_players: facts.max_players.unwrap_or(0).min(999),
        hosted: None,
    }
}

fn known_servers(game: &str) -> Vec<Server> {
    known_of(game)
        .iter()
        .filter_map(|(address, name)| {
            let at: SocketAddrV4 = address.parse().ok()?;
            Some(Server {
                address: (*address).to_owned(),
                query_port: at.port().checked_add(1)?,
                name: (*name).to_owned(),
                map: String::new(),
                map_title: String::new(),
                mode: String::new(),
                country: String::new(),
                players: 0,
                max_players: 0,
                hosted: None,
            })
        })
        .collect()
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
                hosted: None,
            })
        })
        .collect();
    Ok((servers, total))
}

/// The map on which a hub waits. People there are choosing a match.
const HUB_MAP: &str = "UT-Entry";

/// What a server of the pre-alpha is told apart by.
const SERVER_ID: &str = "UT_SERVERINSTANCEGUID_s";

/// The hubs in a list, and what people called the matches in them.
#[derive(Default)]
struct Hubs<'a> {
    addresses: HashMap<&'a str, String>,
    names: HashMap<&'a str, &'a str>,
}

/// What belongs to NetcodePlus, as servers write it down: its own modes and
/// the packages that count on it.
const NETCODE_PLUS: [&str; 8] = [
    "elimplus",
    "ncplus",
    "netcodeplus",
    "ncstockweapons",
    "ncwepmut",
    "mutinstagibncp",
    "wipeoutmutator",
    "utplus",
];

/// What the list says of a match inside a hub.
fn hosted(about: &serde_json::Value, hubs: &Hubs) -> Option<Hosted> {
    let word = |key: &str| about[key].as_str().unwrap_or_default();
    let id = word("UT_HUBGUID_s");
    // A server that is no hub names itself there.
    let hub = hubs.addresses.get(id).filter(|_| id != word(SERVER_ID))?;
    let asks = ["GAMEMODE_s", "UU_FORCEDMUTATORS_s", "UU_GAMEOPTIONS_s"]
        .map(|key| word(key).to_lowercase())
        .join(" ");
    let teams: Vec<&str> = word("UU_TEAMSCORES_s").split(',').collect();
    let points = teams.len() == 2
        && teams
            .iter()
            .all(|one| (1..=3).contains(&one.len()) && one.bytes().all(|b| b.is_ascii_digit()));
    Some(Hosted {
        hub: hub.clone(),
        state: MatchState::read(word("UT_MATCHSTATE_s")),
        score: if points {
            teams.join(":")
        } else {
            String::new()
        },
        netcode_plus: NETCODE_PLUS.iter().any(|one| asks.contains(one)),
    })
}

/// Reads the answer of the master server of the Unreal Tournament of 2014:
/// a list of sessions as Epic's service used to describe them.
fn read_unreal4_list(bytes: &[u8], allow_local: bool) -> Result<Vec<Server>, ServerError> {
    use serde_json::Value;
    let entries: Vec<Value> =
        serde_json::from_slice(bytes).map_err(|e| ServerError::BadList(e.to_string()))?;
    let address_of = |entry: &Value| {
        let ip: Ipv4Addr = entry["serverAddress"].as_str()?.trim().parse().ok()?;
        let port = u16::try_from(entry["serverPort"].as_u64()?).ok()?;
        (port != 0 && acceptable(ip, allow_local)).then(|| format!("{ip}:{port}"))
    };
    let mut hubs = Hubs::default();
    for entry in &entries {
        let about = &entry["attributes"];
        if about["MAPNAME_s"] != HUB_MAP {
            continue;
        }
        if let (Some(address), Some(id)) = (address_of(entry), about[SERVER_ID].as_str()) {
            hubs.addresses.insert(id, address);
        }
        let names = about["UU_CUSTOMMATCHNAMES_s"].as_str().unwrap_or_default();
        let names = names.lines().filter_map(|line| line.split_once(':'));
        hubs.names.extend(names);
    }
    let mut seen = HashSet::new();
    let mut servers: Vec<Server> = entries
        .iter()
        .filter_map(|entry| {
            let about = &entry["attributes"];
            let word = |value: &Value| text::from_web(value.as_str().unwrap_or_default().trim());
            let count = |value: &Value| u32::try_from(value.as_u64()?).ok().map(|n| n.min(999));
            let address = address_of(entry)?;
            let port = address.rsplit_once(':')?.1.parse().ok()?;
            if !seen.insert(address.clone()) {
                return None;
            }
            let given = about[SERVER_ID]
                .as_str()
                .and_then(|id| hubs.names.get(id))
                .map(|name| text::from_web(name.trim()))
                // Some are drawn out of blocks, and one is the same for all.
                .filter(|name| name.chars().filter(|c| c.is_alphanumeric()).count() > 2)
                .filter(|name| name != "Game Over");
            let name = given
                .into_iter()
                .chain([&about["UT_SERVERNAME_s"], &entry["serverName"]].map(word))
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
                hosted: hosted(about, &hubs),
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

    #[test]
    fn matches_belong_to_their_hub() {
        let list = br#"[
            {"serverAddress":"109.230.239.30","serverPort":7877,"attributes":{"MAPNAME_s":"UT-Entry",
             "UT_SERVERNAME_s":"Hub","UT_SERVERINSTANCEGUID_s":"H","UU_CUSTOMMATCHNAMES_s":"A:Friday cup\nB:\u2588 \u2588"}},
            {"serverAddress":"109.230.239.30","serverPort":8001,"attributes":{"MAPNAME_s":"DM-Chill",
             "GAMEMODE_s":"/Game/ElimPlus.ElimPlus_C","UT_SERVERNAME_s":"Elim on DM-Chill","UT_HUBGUID_s":"H",
             "UT_SERVERINSTANCEGUID_s":"A","UT_MATCHSTATE_s":"InProgress","UU_TEAMSCORES_s":"3,2"}},
            {"serverAddress":"109.230.239.30","serverPort":8002,"attributes":{"MAPNAME_s":"DM-Chill",
             "UT_SERVERNAME_s":"DM on DM-Chill","UT_HUBGUID_s":"H","UT_SERVERINSTANCEGUID_s":"B",
             "UT_MATCHSTATE_s":"WaitingToStart","UU_TEAMSCORES_s":"x,2"}},
            {"serverAddress":"85.215.170.86","serverPort":7777,"attributes":{"MAPNAME_s":"DM-Chill",
             "UT_HUBGUID_s":"C","UT_SERVERINSTANCEGUID_s":"C"}}
        ]"#;
        let servers = read_unreal4_list(list, false).unwrap();
        let find = |port: u16| servers.iter().find(|one| one.query_port == port).unwrap();
        assert_eq!(find(7877).hosted, None);
        assert_eq!(find(7777).hosted, None);
        assert_eq!(find(8001).name, "Friday cup");
        let hosted = |state, score: &str, netcode_plus| {
            Some(Hosted {
                hub: "109.230.239.30:7877".into(),
                state,
                score: score.into(),
                netcode_plus,
            })
        };
        assert_eq!(find(8001).hosted, hosted(MatchState::Running, "3:2", true));
        assert_eq!(find(8002).name, "DM on DM-Chill");
        assert_eq!(find(8002).hosted, hosted(MatchState::Waiting, "", false));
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

    #[test]
    fn the_known_servers_have_addresses_that_can_be_asked() {
        for game in ["ut2003", "unreal2"] {
            let servers = known_servers(game);
            assert_eq!(servers.len(), known_of(game).len());
            assert!(servers.iter().all(|server| {
                let target = server.query_address().unwrap();
                acceptable(*target.ip(), false) && server.address != target.to_string()
            }));
        }
    }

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
            // Everybody who has the list, once each.
            let lists = listed("ut99").unwrap().lists.len();
            assert_eq!(asked.load(Ordering::SeqCst), lists);
        }
    }

    #[test]
    fn another_one_is_asked_if_the_first_has_no_list() {
        for first in ["", "[[],{\"total\":0}]", "<html>"] {
            let dir = tempfile::tempdir().unwrap();
            let book = ServerBook::with(dir.path(), true, move |address| {
                Ok(match web::host(address).as_str() {
                    "ut2004master.333networks.com" => first.into(),
                    _ => LIST.into(),
                })
            });
            let list = book.list_at("ut2004", 1_000_000).unwrap();
            assert_eq!(list.servers.len(), 2);
            assert_eq!(list.sources, ["Errorist"]);
            assert!(list.problem.is_none());
        }
    }

    #[test]
    fn a_server_two_know_is_shown_once_and_names_the_first() {
        let (mut found, server) = (Found::default(), known_servers("ut2003").remove(0));
        let mut other = server.clone();
        other.address = "82.39.133.159:7777".into();
        found.add(vec![server.clone()], "one");
        found.add(vec![server.clone()], "two");
        found.add(vec![server, other], "three");
        assert_eq!(found.servers.len(), 2);
        assert_eq!(found.sources, ["one", "three"]);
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
    fn an_address_typed_in_is_kept_and_may_be_in_the_house() {
        let dir = tempfile::tempdir().unwrap();
        // As in the app: addresses in the house are not taken from a list.
        let book = || ServerBook::with(dir.path(), false, |_| Ok(LIST.into()));
        let code = |result: Result<Entered, ServerError>| result.unwrap_err().code();
        let first = book();
        assert_eq!(
            code(first.enter("ut99", "1.2.3.4?listen")),
            "server-address-wrong"
        );
        assert_eq!(code(first.enter("doom", "1.2.3.4")), "no-server-list");
        assert!(first.check("ut99", "127.0.0.1:9").is_err());
        // Nobody answers there; it is taken all the same.
        let entered = first.enter("ut99", "127.0.0.1:9").unwrap();
        assert_eq!(entered.address, "127.0.0.1:9");
        assert_eq!(entered.saved.typed[0].name, "127.0.0.1:9");
        assert_eq!(entered.saved.typed[0].query_port, 10);
        first.set_favourite("ut99", "127.0.0.1:9", true).unwrap();
        first.joined("ut99", "127.0.0.1:9").unwrap();
        let saved = first.forget("ut99", "127.0.0.1:9").unwrap();
        assert!(saved.typed.is_empty() && saved.recent.is_empty());
        assert!(first.is_private("ut99", "127.0.0.1:9"));

        // Also after a restart, and only for this game.
        let second = book();
        let at = "127.0.0.1:9".parse().unwrap();
        assert_eq!(second.check("ut99", "127.0.0.1:9").unwrap(), at);
        assert!(second.check("ut2004", "127.0.0.1:9").is_err());
        assert_eq!(
            second.ping("ut99", &["127.0.0.1:9".into()]).unwrap()[0].ping,
            None
        );

        // Only the last ones are kept.
        for port in 1..=MAX_TYPED + 1 {
            second.enter("ut4", &format!("127.0.0.1:{port}")).unwrap();
        }
        let saved = second.saved("ut4").unwrap();
        assert_eq!(saved.typed.len(), MAX_TYPED);
        assert_eq!(saved.typed[0].address, "127.0.0.1:9");
    }

    #[test]
    fn a_name_typed_in_is_looked_up() {
        let dir = tempfile::tempdir().unwrap();
        let book = ServerBook::with(dir.path(), false, |_| Ok(LIST.into()));
        let entered = book.enter("ut2004", "LocalHost:9").unwrap();
        assert_eq!(entered.address, "localhost:9");
        let at = "127.0.0.1:9".parse().unwrap();
        assert_eq!(book.check("ut2004", "localhost:9").unwrap(), at);
        // That a name leads nowhere holds for a while, but not for whoever
        // asks for this one.
        let gone = Known {
            name: String::new(),
            host: "gone.invalid".into(),
            port: 1,
            query_port: 2,
            by_hand: true,
        };
        lock(&book.looked_up).insert(gone.host.clone(), (Instant::now(), None));
        assert_eq!(book.target(&gone), None);
        assert!(lock(&book.looked_up).contains_key(&gone.host));
        book.look_again(&gone);
        assert!(!lock(&book.looked_up).contains_key(&gone.host));
    }

    #[test]
    fn a_file_changed_by_hand_leads_nowhere_else() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("servers")).unwrap();
        let file = r#"{"ut99":{"favourites":[
            {"address":"192.168.0.1:80","query_port":81,"name":"x"},
            {"address":"1.2.3.4 -log:80","query_port":81,"name":"x","by_hand":true},
            {"address":"unreal://localhost:80","query_port":81,"name":"x","by_hand":true},
            {"address":"224.0.0.1:80","query_port":81,"name":"x","by_hand":true}]}}"#;
        fs::write(dir.path().join("servers/saved.json"), file).unwrap();
        // A list has numbers, never names.
        let list = r#"{"attempted":1,"fetched":1,"servers":[{"address":"localhost:80","query_port":81,
            "name":"x","map":"","mode":"","country":"","players":0,"max_players":0}]}"#;
        fs::write(dir.path().join("servers/ut99.json"), list).unwrap();
        let book = ServerBook::with(dir.path(), false, |_| Ok(LIST.into()));
        assert_eq!(book.saved("ut99").unwrap().favourites.len(), 4);
        assert_eq!(book.stored_list("ut99").unwrap().servers.len(), 1);
        for address in [
            "192.168.0.1:80",
            "1.2.3.4 -log:80",
            "224.0.0.1:80",
            "unreal://localhost:80",
            "localhost:80",
        ] {
            assert_eq!(
                book.check("ut99", address).unwrap_err().code(),
                "unknown-server"
            );
        }
    }

    #[test]
    fn a_favourite_that_is_silent_keeps_its_name_when_typed_in() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("servers")).unwrap();
        let file = r#"{"ut99":{"favourites":[
            {"address":"127.0.0.1:9","query_port":19,"name":"Our clan","by_hand":true}]}}"#;
        fs::write(dir.path().join("servers/saved.json"), file).unwrap();
        let book = ServerBook::with(dir.path(), false, |_| Ok(LIST.into()));
        let saved = book.enter("ut99", "127.0.0.1:9").unwrap().saved;
        for server in [&saved.typed[0], &saved.favourites[0]] {
            assert_eq!((server.name.as_str(), server.query_port), ("Our clan", 19));
        }

        // Also one that got its name only after it was typed in.
        let file = r#"{"ut99":{"favourites":[
            {"address":"127.0.0.1:9","query_port":19,"name":"Our clan"}],"typed":[
            {"address":"127.0.0.1:9","query_port":10,"name":"127.0.0.1:9","by_hand":true}]}}"#;
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("servers")).unwrap();
        fs::write(dir.path().join("servers/saved.json"), file).unwrap();
        let book = ServerBook::with(dir.path(), false, |_| Ok(LIST.into()));
        let known = book.known("ut99", "127.0.0.1:9").unwrap();
        assert_eq!((known.query_port, known.by_hand), (19, true));
    }

    #[test]
    fn a_server_that_answers_tells_its_name() {
        let server = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port() - 1;
        std::thread::spawn(move || {
            let mut buffer = [0; 100];
            while let Ok((_, from)) = server.recv_from(&mut buffer) {
                let said = format!(
                    "\\hostname\\In the house\\mapname\\DM-Deck16][\\hostport\\{port}\\numplayers\\1\\maxplayers\\8\\password\\True\\final\\"
                );
                let _ = server.send_to(said.as_bytes(), from);
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let book = ServerBook::with(dir.path(), false, |_| Ok(LIST.into()));
        let entered = book.enter("ut99", &format!("localhost:{port}")).unwrap();
        assert_eq!(entered.saved.typed[0].name, "In the house");
        let visit = book.visit("ut99", &entered.address).unwrap();
        assert_eq!(visit.details.facts.password, Some(true));
        // By its name and by its number, both at once.
        let number = book.enter("ut99", &format!("127.0.0.1:{port}")).unwrap();
        let both = [entered.address, number.address];
        let answers = book.ping("ut99", &both).unwrap();
        assert!(answers.iter().all(|answer| answer.ping.is_some()));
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
