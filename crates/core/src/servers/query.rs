// SPDX-License-Identifier: GPL-3.0-only

//! Asking game servers directly, over UDP. Three languages are spoken: the
//! one of Unreal and Unreal Tournament (`\info\`, answers as `\key\value\`),
//! the one of Unreal Tournament 2003 and 2004 (binary), and the one of
//! Unreal Tournament 3 (a number to bring back first).
//!
//! Servers are asked gently: at most [`MAX_AT_ONCE`] at a time, each once,
//! and nobody waits longer than [`PATIENCE`].

use serde::Serialize;
use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use super::text::{self, Piece};

/// How many servers are asked in one go. More at the same moment would look
/// like a scan to routers and firewalls.
pub const MAX_AT_ONCE: usize = 20;
/// How long an answer may take.
pub const PATIENCE: Duration = Duration::from_millis(1000);

const MAX_PLAYERS: usize = 128;
const MAX_RULES: usize = 200;
const MAX_PACKETS: usize = 32;
/// How often a server of the third engine is asked again for its answer.
const MAX_QUESTIONS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// Unreal and Unreal Tournament.
    Gamespy,
    /// Unreal Tournament 2003 and 2004.
    Ut2004,
    /// Unreal Tournament 3.
    Unreal3,
    /// The Unreal Tournament of 2014. Its servers only say that they are
    /// there; everything else is known to the master server.
    Unreal4,
}

/// What a game of the fourth engine sends first when it wants to connect: a
/// packet that says so, padded to the size of the answer, and a closing bit.
/// A server answers with a number for the next step and keeps nothing.
const UNREAL4_HELLO: [u8; 25] = {
    let mut packet = [0; 25];
    packet[0] = 1;
    packet[24] = 4;
    packet
};

/// What a server says about itself. Missing values were not sent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Facts {
    pub name: String,
    /// The name with its colours.
    pub name_pieces: Vec<Piece>,
    pub map: String,
    pub map_title: String,
    pub mode: String,
    pub players: Option<u32>,
    pub max_players: Option<u32>,
    pub version: Option<String>,
    /// Whether the server asks for a password.
    pub password: Option<bool>,
    /// Where it is joined, if it says so.
    #[serde(skip)]
    pub port: Option<u16>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Player {
    pub name: String,
    pub score: i32,
    pub ping: Option<u32>,
    /// 0 is red and 1 is blue, as in the games. `None` without teams.
    pub team: Option<u8>,
    /// Played by the computer.
    pub bot: bool,
}

impl Player {
    /// The answers do not say who is a bot. But nobody on the internet has
    /// a ping of zero, and some servers put it into the name.
    fn recognised(mut self) -> Self {
        self.bot = self.ping == Some(0) || self.name.starts_with("[BOT]");
        self
    }
}

/// Everything a server says when asked for details.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Details {
    pub facts: Facts,
    pub players: Vec<Player>,
    pub mutators: Vec<String>,
    pub time_limit: Option<u32>,
    pub score_limit: Option<u32>,
}

// ----------------------------------------------------------------- GameSpy

/// `\key\value\key\value`, in the order sent.
fn pairs(packet: &[u8]) -> Vec<(String, &[u8])> {
    let mut parts = packet.split(|&b| b == b'\\').skip(1);
    let mut found = Vec::new();
    while let (Some(key), Some(value)) = (parts.next(), parts.next()) {
        found.push((text::decode(key).to_ascii_lowercase(), value));
    }
    found
}

fn number<T: std::str::FromStr>(value: &[u8]) -> Option<T> {
    std::str::from_utf8(value).ok()?.trim().parse().ok()
}

fn plain(value: &[u8]) -> String {
    text::plain(&text::pieces(value))
}

fn yes(value: &[u8]) -> bool {
    value.eq_ignore_ascii_case(b"true") || value == b"1"
}

fn read_gamespy(packets: &[Vec<u8>]) -> Option<Details> {
    let mut details = Details::default();
    let mut players: Vec<(u32, Player)> = Vec::new();
    let mut revision = String::new();
    let facts = &mut details.facts;
    let mut seen_name = false;
    for (key, value) in packets.iter().flat_map(|packet| pairs(packet)) {
        match key.as_str() {
            "hostname" => {
                facts.name_pieces = text::pieces(value);
                facts.name = text::plain(&facts.name_pieces);
                seen_name = true;
            }
            "mapname" => facts.map = plain(value),
            "maptitle" => facts.map_title = plain(value),
            "gametype" => facts.mode = plain(value),
            "numplayers" => facts.players = number(value),
            "maxplayers" => facts.max_players = number(value),
            "gamever" => facts.version = Some(plain(value)),
            // "e - Release" belongs to 469.
            "gamerevision" => {
                revision = plain(value)
                    .split(' ')
                    .next()
                    .unwrap_or_default()
                    .to_owned();
            }
            "password" => facts.password = Some(yes(value)),
            "hostport" => facts.port = number(value),
            "timelimit" => details.time_limit = number(value).filter(|&n| n > 0),
            "goalteamscore" | "fraglimit" => {
                details.score_limit = number(value).filter(|&n| n > 0).or(details.score_limit);
            }
            "mutators" | "mutator" => details.mutators.extend(
                plain(value)
                    .split(',')
                    .map(|name| name.trim().to_owned())
                    .filter(|name| !name.is_empty())
                    .take(MAX_RULES),
            ),
            _ => {
                let Some((what, index)) = key.rsplit_once('_') else {
                    continue;
                };
                let Ok(index) = index.parse::<u32>() else {
                    continue;
                };
                if what == "player" {
                    if players.len() < MAX_PLAYERS {
                        let name = plain(value);
                        players.push((
                            index,
                            Player {
                                name,
                                ..Player::default()
                            },
                        ));
                    }
                } else if let Some((_, player)) = players.iter_mut().find(|(i, _)| *i == index) {
                    match what {
                        // Some modes send scores with a fraction.
                        "frags" => player.score = number::<f64>(value).unwrap_or(0.0) as i32,
                        "ping" => player.ping = number(value),
                        "team" => player.team = number(value).filter(|&team: &u8| team < 4),
                        _ => {}
                    }
                }
            }
        }
    }
    if let (Some(version), false) = (&mut facts.version, revision.is_empty()) {
        if !version.ends_with(&revision) {
            version.push_str(&revision);
        }
    }
    details.players = players
        .into_iter()
        .map(|(_, player)| player.recognised())
        .collect();
    seen_name.then_some(details)
}

fn is_last_gamespy(packet: &[u8]) -> bool {
    packet.windows(7).any(|window| window == b"\\final\\")
}

// ------------------------------------------------------------------ UT2004

const UT2004_HEADER: [u8; 4] = [0x78, 0, 0, 0];

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        if self.0.len() < count {
            return None;
        }
        let (head, rest) = self.0.split_at(count);
        self.0 = rest;
        Some(head)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }

    /// The engine's variable length number: sign, "more follows", 6 bits;
    /// then 7 bits per byte.
    fn index(&mut self) -> Option<i64> {
        let first = self.bytes(1)?[0];
        let mut value = i64::from(first & 0x3f);
        let mut more = first & 0x40 != 0;
        let mut shift = 6;
        while more {
            if shift > 27 {
                return None;
            }
            let byte = self.bytes(1)?[0];
            value |= i64::from(byte & 0x7f) << shift;
            shift += 7;
            more = byte & 0x80 != 0;
        }
        Some(if first & 0x80 != 0 { -value } else { value })
    }

    /// A string with its length in front. Negative lengths mean UTF-16.
    fn string(&mut self) -> Option<Vec<u8>> {
        let length = self.index()?;
        let count = usize::try_from(length.unsigned_abs()).ok()?;
        if length >= 0 {
            let bytes = self.bytes(count)?;
            Some(bytes.strip_suffix(&[0]).unwrap_or(bytes).to_vec())
        } else {
            let units: Vec<u16> = self
                .bytes(count.checked_mul(2)?)?
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .take_while(|&unit| unit != 0)
                .collect();
            Some(String::from_utf16_lossy(&units).into_bytes())
        }
    }
}

/// The first byte of an answer of Unreal II XMP.
const XMP: u8 = 0x7e;

/// The kind of an answer and what follows, if it is one of UT2004.
fn ut2004_answer(packet: &[u8]) -> Option<(u8, &[u8])> {
    // The first byte differs between versions of the game.
    (packet.len() > 5 && packet[1..4] == [0, 0, 0]).then(|| (packet[4], &packet[5..]))
}

fn read_ut2004_facts(body: &[u8]) -> Option<Facts> {
    let mut reader = Reader(body);
    reader.u32()?; // number of the server
    reader.string()?; // its address, usually empty
    reader.u32()?; // port
    reader.u32()?; // port for questions
    let name_pieces = text::pieces(&reader.string()?);
    let map = plain(&reader.string()?);
    let mode = plain(&reader.string()?);
    let players = reader.u32()?;
    let max_players = reader.u32()?;
    Some(Facts {
        name: text::plain(&name_pieces),
        name_pieces,
        map,
        mode,
        players: Some(players),
        max_players: Some(max_players),
        ..Facts::default()
    })
}

fn read_ut2004_player(reader: &mut Reader) -> Option<Player> {
    reader.u32()?;
    Some(Player {
        name: plain(&reader.string()?),
        ping: Some(reader.u32()?),
        score: reader.u32()? as i32,
        // The upper bits of the last number are the team.
        team: match reader.u32()? >> 29 {
            1 => Some(0),
            2 => Some(1),
            _ => None,
        },
        bot: false,
    })
}

/// XMP has one number more in front, and behind each player what they are,
/// as pairs: the team, the class and whether they carry an artifact. The
/// team is a word with a colour before it; the number UT2004 has it in is empty.
fn read_xmp_player(reader: &mut Reader) -> Option<Player> {
    reader.u32()?;
    let mut player = read_ut2004_player(reader)?;
    for _ in 0..reader.bytes(1)?[0] {
        let (key, value) = (reader.string()?, reader.string()?);
        if key.eq_ignore_ascii_case(b"team") {
            let team = plain(&value).to_ascii_lowercase();
            player.team = match () {
                () if team.ends_with("red") => Some(0),
                () if team.ends_with("blue") => Some(1),
                () => None,
            };
        }
    }
    Some(player)
}

fn read_ut2004(packets: &[Vec<u8>]) -> Option<Details> {
    let mut details = Details::default();
    let mut password = None;
    let mut version = None;
    let answers = packets.iter().filter_map(|packet| {
        let (kind, body) = ut2004_answer(packet)?;
        Some((kind, body, packet[0] == XMP))
    });
    for (kind, body, xmp) in answers {
        match kind {
            0 => details.facts = read_ut2004_facts(body)?,
            1 => {
                let mut reader = Reader(body);
                let mut count = 0;
                while let (Some(key), Some(value)) = (reader.string(), reader.string()) {
                    count += 1;
                    if count > MAX_RULES {
                        break;
                    }
                    match key.to_ascii_lowercase().as_slice() {
                        b"serverversion" => version = Some(plain(&value)),
                        b"gamepassword" | b"password" => password = Some(yes(&value)),
                        b"timelimit" => details.time_limit = number(&value).filter(|&n| n > 0),
                        b"goalscore" => details.score_limit = number(&value).filter(|&n| n > 0),
                        b"mutator" => details.mutators.push(plain(&value)),
                        _ => {}
                    }
                }
            }
            2 => {
                let mut reader = Reader(body);
                while details.players.len() < MAX_PLAYERS {
                    let player = if xmp {
                        read_xmp_player(&mut reader)
                    } else {
                        read_ut2004_player(&mut reader)
                    };
                    match player {
                        Some(player) => details.players.push(player.recognised()),
                        None => break,
                    }
                }
            }
            _ => {}
        }
    }
    details.facts.password = password;
    details.facts.version = version;
    (!details.facts.map.is_empty()).then_some(details)
}

// --------------------------------------------------------------------- UT3

/// The number Deck16 puts on its questions; answers carry it as well.
const UNREAL3_OURS: [u8; 4] = *b"D16.";
const UNREAL3_MAP: &str = "p1073741825";
const UNREAL3_MODE: &str = "p1073741826";
const UNREAL3_MUTATORS: &str = "p1073741828";
const UNREAL3_SCORE: &str = "p268435704";
const UNREAL3_TIME: &str = "p268435705";

/// Asks for the number that has to come with every further question.
fn unreal3_hello() -> Vec<u8> {
    [&[0xfe, 0xfd, 9], &UNREAL3_OURS[..]].concat()
}

/// The question for everything, if this is the answer to the first one.
fn unreal3_question(packet: &[u8]) -> Option<Vec<u8>> {
    let number = packet.strip_prefix(&[9])?.strip_prefix(&UNREAL3_OURS)?;
    let number = number.split(|&byte| byte == 0).next()?;
    let number: i32 = std::str::from_utf8(number).ok()?.parse().ok()?;
    Some(
        [
            &[0xfe, 0xfd, 0],
            &UNREAL3_OURS[..],
            &number.to_be_bytes(),
            &[0xff, 0xff, 0xff, 1],
        ]
        .concat(),
    )
}

/// The number of a part of an answer, whether it is the last, and the rest.
fn unreal3_part(packet: &[u8]) -> Option<(u8, bool, &[u8])> {
    let rest = packet.strip_prefix(&[0])?.strip_prefix(&UNREAL3_OURS)?;
    let rest = rest.strip_prefix(b"splitnum\0")?;
    let (&number, rest) = rest.split_first()?;
    Some((number & 0x7f, number & 0x80 != 0, rest))
}

fn word<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let end = rest.iter().position(|&byte| byte == 0)?;
    let word = &rest[..end];
    *rest = &rest[end + 1..];
    Some(word)
}

/// `UTGame.UTDeathmatch`: what stands before the point says nothing.
fn class_name(value: &[u8]) -> String {
    let name = plain(value);
    name.rsplit('.').next().unwrap_or_default().to_owned()
}

/// The settings in one piece, as the master server has them:
/// `name=value,name=value`.
pub(super) fn read_unreal3_settings(settings: &[u8]) -> Facts {
    let mut facts = Facts::default();
    for setting in settings.split(|&byte| byte == b',') {
        let Some(at) = setting.iter().position(|&byte| byte == b'=') else {
            continue;
        };
        let value = &setting[at + 1..];
        match std::str::from_utf8(&setting[..at]) {
            Ok(UNREAL3_MAP) => facts.map = plain(value),
            Ok(UNREAL3_MODE) => facts.mode = class_name(value),
            _ => {}
        }
    }
    facts
}

fn read_unreal3(packets: &[Vec<u8>]) -> Option<Details> {
    let mut parts: Vec<_> = packets.iter().filter_map(|it| unreal3_part(it)).collect();
    parts.sort_by_key(|(number, _, _)| *number);
    let mut details = Details::default();
    let mut players: Vec<Player> = Vec::new();
    for (_, _, mut rest) in parts {
        // A part that ends in the middle of something ends for us as well.
        while let Some((&kind, after)) = rest.split_first() {
            rest = after;
            let read = match kind {
                0 => read_unreal3_rules(&mut rest, &mut details),
                1 => read_unreal3_players(&mut rest, &mut players),
                _ => None,
            };
            if read.is_none() {
                break;
            }
        }
    }
    players.retain(|player| !player.name.is_empty());
    details.players = players.into_iter().map(Player::recognised).collect();
    (!details.facts.name.is_empty()).then_some(details)
}

fn read_unreal3_rules(rest: &mut &[u8], details: &mut Details) -> Option<()> {
    loop {
        let key = word(rest)?;
        if key.is_empty() {
            return Some(());
        }
        let value = word(rest)?;
        let facts = &mut details.facts;
        match std::str::from_utf8(key).unwrap_or_default() {
            "hostname" => {
                facts.name_pieces = text::pieces(value);
                facts.name = text::plain(&facts.name_pieces);
            }
            "hostport" => facts.port = number(value),
            "numplayers" => facts.players = number(value),
            "maxplayers" => facts.max_players = number(value),
            "EngineVersion" => facts.version = Some(plain(value)),
            UNREAL3_MAP => facts.map = plain(value),
            UNREAL3_MODE => facts.mode = class_name(value),
            UNREAL3_SCORE => details.score_limit = number(value).filter(|&n| n > 0),
            UNREAL3_TIME => details.time_limit = number(value).filter(|&n| n > 0),
            UNREAL3_MUTATORS => details.mutators.extend(
                value
                    .split(|&byte| byte == 0x1c)
                    .map(plain)
                    .filter(|name| !name.is_empty())
                    .take(MAX_RULES),
            ),
            _ => {}
        }
    }
}

/// One column after the other: first all names, then all scores.
fn read_unreal3_players(rest: &mut &[u8], players: &mut Vec<Player>) -> Option<()> {
    loop {
        let column = word(rest)?;
        if column.is_empty() {
            return Some(());
        }
        let (&from, after) = rest.split_first()?;
        *rest = after;
        for at in usize::from(from).. {
            let value = word(rest)?;
            if value.is_empty() {
                break;
            }
            if at >= MAX_PLAYERS {
                continue;
            }
            if players.len() <= at {
                players.resize(at + 1, Player::default());
            }
            let player = &mut players[at];
            match column {
                b"player_" => player.name = plain(value),
                b"score_" => player.score = number::<f64>(value).unwrap_or(0.0) as i32,
                b"ping_" => player.ping = number(value),
                b"team_" => player.team = number(value).filter(|&team: &u8| team < 2),
                _ => {}
            }
        }
    }
}

// ------------------------------------------------------------------- asking

fn socket() -> io::Result<UdpSocket> {
    UdpSocket::bind(("0.0.0.0", 0))
}

/// Some systems report a closed port of one server as an error of the
/// socket. The other servers can still answer.
fn may_go_on(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock
            | io::ErrorKind::TimedOut
            | io::ErrorKind::Interrupted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::HostUnreachable
    )
}

/// Asks up to [`MAX_AT_ONCE`] servers for the basics and measures how long
/// each takes. Servers that do not answer are missing in the result.
pub fn ask(
    protocol: Protocol,
    servers: &[SocketAddrV4],
) -> io::Result<HashMap<SocketAddrV4, (Duration, Facts)>> {
    let servers = &servers[..servers.len().min(MAX_AT_ONCE)];
    ask_in_turn(protocol, servers, Duration::ZERO)
}

/// Asks any number of servers, one after the other with a pause between two.
pub fn ask_in_turn(
    protocol: Protocol,
    servers: &[SocketAddrV4],
    pause: Duration,
) -> io::Result<HashMap<SocketAddrV4, (Duration, Facts)>> {
    let question: Vec<u8> = match protocol {
        Protocol::Gamespy => b"\\info\\".to_vec(),
        Protocol::Ut2004 => [&UT2004_HEADER[..], &[0]].concat(),
        Protocol::Unreal3 => unreal3_hello(),
        Protocol::Unreal4 => UNREAL4_HELLO.to_vec(),
    };
    let socket = socket()?;
    let mut waiting: HashMap<SocketAddrV4, Instant> = HashMap::new();
    // How long the first answer took, where a second one is needed.
    let mut first: HashMap<SocketAddrV4, Duration> = HashMap::new();
    let mut to_ask = servers.iter();
    let mut next = Instant::now();
    let mut end = next + PATIENCE;
    let mut asking = true;
    let mut answers = HashMap::new();
    let mut buffer = [0; 65536];
    loop {
        while asking && Instant::now() >= next {
            let Some(server) = to_ask.next() else {
                asking = false;
                break;
            };
            if socket.send_to(&question, server).is_ok() {
                waiting.insert(*server, Instant::now());
            }
            next += pause;
            end = Instant::now() + PATIENCE;
        }
        if !asking && waiting.is_empty() {
            break;
        }
        let until = if asking { next } else { end };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            if asking {
                continue;
            }
            break;
        }
        socket.set_read_timeout(Some(left))?;
        let (length, from) = match socket.recv_from(&mut buffer) {
            Ok((length, SocketAddr::V4(from))) => (length, from),
            Ok(_) => continue,
            Err(error) if may_go_on(&error) => continue,
            Err(error) => return Err(error),
        };
        let Some(asked) = waiting.get(&from) else {
            continue;
        };
        let packet = &buffer[..length];
        let mut took = asked.elapsed();
        if protocol == Protocol::Unreal3 {
            if let Some(question) = unreal3_question(packet) {
                first.entry(from).or_insert(took);
                let _ = socket.send_to(&question, from);
                continue;
            }
            took = first.get(&from).copied().unwrap_or(took);
        }
        let facts = match protocol {
            Protocol::Gamespy => read_gamespy(&[packet.to_vec()]).map(|details| details.facts),
            Protocol::Ut2004 => ut2004_answer(packet)
                .filter(|(kind, _)| *kind == 0)
                .and_then(|(_, body)| read_ut2004_facts(body)),
            Protocol::Unreal3 => read_unreal3(&[packet.to_vec()]).map(|details| details.facts),
            Protocol::Unreal4 => (!packet.is_empty()).then(Facts::default),
        };
        // Unreal sends its answer in parts; the first may come without a name.
        if let Some(facts) = facts {
            waiting.remove(&from);
            answers.insert(from, (took, facts));
        }
    }
    Ok(answers)
}

/// Asks one server for everything. `None` if it does not answer, also
/// where the system knows at once that no machine is there.
pub fn ask_details(
    protocol: Protocol,
    server: SocketAddrV4,
) -> io::Result<Option<(Duration, Details)>> {
    match details_of(protocol, server) {
        Err(error) if error.kind() == io::ErrorKind::HostUnreachable => Ok(None),
        answer => answer,
    }
}

fn details_of(protocol: Protocol, server: SocketAddrV4) -> io::Result<Option<(Duration, Details)>> {
    let socket = socket()?;
    let started = Instant::now();
    match protocol {
        Protocol::Gamespy => {
            socket.send_to(b"\\status\\", server)?;
        }
        Protocol::Ut2004 => {
            for kind in 0..=2 {
                socket.send_to(&[&UT2004_HEADER[..], &[kind]].concat(), server)?;
            }
        }
        Protocol::Unreal3 => {
            socket.send_to(&unreal3_hello(), server)?;
        }
        Protocol::Unreal4 => {
            socket.send_to(&UNREAL4_HELLO, server)?;
        }
    }
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut first = None;
    let mut asked = 0;
    let mut end = started + PATIENCE;
    let mut buffer = [0; 65536];
    while packets.len() < MAX_PACKETS {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        socket.set_read_timeout(Some(left))?;
        match socket.recv_from(&mut buffer) {
            Ok((length, from)) if from == SocketAddr::V4(server) => {
                first.get_or_insert_with(|| started.elapsed());
                // A server answers the first question once. One that goes on
                // answering it is not asked again and again without an end.
                if protocol == Protocol::Unreal3 && asked < MAX_QUESTIONS {
                    if let Some(question) = unreal3_question(&buffer[..length]) {
                        socket.send_to(&question, server)?;
                        asked += 1;
                        end = Instant::now() + PATIENCE;
                        continue;
                    }
                }
                packets.push(buffer[..length].to_vec());
                if protocol == Protocol::Unreal4 {
                    break;
                }
                // Further parts follow closely behind the first.
                end = end.min(Instant::now() + Duration::from_millis(300));
                if protocol == Protocol::Gamespy && is_last_gamespy(&buffer[..length]) {
                    // Parts that overtook each other are rare but possible.
                    end = end.min(Instant::now() + Duration::from_millis(30));
                }
            }
            Ok(_) => {}
            Err(error) if may_go_on(&error) => {}
            Err(error) => return Err(error),
        }
    }
    let details = match protocol {
        Protocol::Gamespy => read_gamespy(&packets),
        Protocol::Ut2004 => read_ut2004(&packets),
        Protocol::Unreal3 => read_unreal3(&packets),
        Protocol::Unreal4 => (!packets.is_empty()).then(Details::default),
    };
    Ok(details.zip(first).map(|(details, took)| (took, details)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn bots_are_told_from_people() {
        let player = |name: &str, ping| {
            let name = name.to_owned();
            let player = super::Player {
                name,
                ping,
                ..Default::default()
            };
            player.recognised().bot
        };
        assert!(player("Loque", Some(0)));
        assert!(player("[BOT] Xan", Some(40)));
        assert!(!player("Malcolm", Some(40)));
        assert!(!player("Malcolm", None));
    }

    use super::*;

    const UT: &[u8] = b"\\gamename\\ut\\gamever\\469\\gamerevision\\e - Release\\minnetver\\432\\location\\0\\hostname\\zp| ComboGib Classic ~~~> Grapple \\hostport\\7777\\maptitle\\CTF-1on1-Midle\\mapname\\CTF-1on1-Midle-v2\\gametype\\CTFGame\\numplayers\\16\\maxplayers\\32\\gamemode\\openplaying\\password\\False\\timelimit\\20\\goalteamscore\\0\\mutators\\NDdj4, Revenge 2\\player_0\\One\\frags_0\\0\\ping_0\\60\\team_0\\0\\mesh_0\\Male Soldier";
    const UT_2: &[u8] = b"\\player_1\\Two\\frags_1\\74\\ping_1\\ 217\\team_1\\1\\mesh_1\\Male Soldier\\queryid\\26.3\\final\\";
    const UT2004: &[u8] = b"\x80\x00\x00\x00\x00\x00\x00\x00\x00\x00a\x1e\x00\x00\x00\x00\x00\x00\x18\x1b\xff)EAnonymous Onslaught\x00\x1f\x1b\xff)EONS-Tek-)o(-Randomizer-V13\x00\x11ONSOnslaughtGame\x00\x14\x00\x00\x00E\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x020\x00\x00\x00\x00\x00";
    const UT2004_RULES: &[u8] = b"\x80\x00\x00\x00\x01\x0bServerMode\x00\ndedicated\x00\x0eServerVersion\x00\x053374\x00\nGoalScore\x00\x022\x00\nTimeLimit\x00\x0220\x08Mutator\x00\x0fMutPostalBabes\x00";
    const UT2004_PLAYERS: &[u8] = b"\x80\x00\x00\x00\x02,\x00\x00\x00\x0cCrank_Shaft\x000\x00\x00\x00\x05\x00\x00\x00\x00\x00\x00 (\x00\x00\x00\tpatience\x00L\x00\x00\x00O\x00\x00\x00\x00\x00\x00@'\x00\x00";

    #[test]
    fn answers_of_unreal_tournament_are_understood() {
        let details = read_gamespy(&[UT.to_vec(), UT_2.to_vec()]).unwrap();
        let facts = &details.facts;
        assert_eq!(facts.name, "zp| ComboGib Classic ~~~> Grapple");
        assert_eq!(facts.map, "CTF-1on1-Midle-v2");
        assert_eq!(facts.version.as_deref(), Some("469e"));
        assert_eq!((facts.players, facts.max_players), (Some(16), Some(32)));
        assert_eq!(facts.password, Some(false));
        assert_eq!(details.time_limit, Some(20));
        assert_eq!(details.score_limit, None);
        assert_eq!(details.mutators, ["NDdj4", "Revenge 2"]);
        assert_eq!(details.players.len(), 2);
        assert_eq!(details.players[1].name, "Two");
        assert_eq!(details.players[1].score, 74);
        assert_eq!(details.players[1].ping, Some(217));
        assert!(!details.players[0].bot);
        assert_eq!(details.players[1].team, Some(1));
    }

    #[test]
    fn answers_of_ut3_are_understood() {
        let question = unreal3_question(b"\x09D16.-123\0").unwrap();
        assert_eq!(question, b"\xfe\xfd\0D16.\xff\xff\xff\x85\xff\xff\xff\x01");
        assert!(unreal3_question(b"\x09D17.12\0").is_none());

        let first = b"\0D16.splitnum\0\0\0hostname\0Ultimate EU\0hostport\x007777\0numplayers\x002\0maxplayers\x0032\0EngineVersion\x003808\0p1073741825\0VCTF-Necropolis\0p1073741826\0UTGameContent.UTVehicleCTFGame_Content\0p268435704\x007\0p268435705\x0020\0p1073741828\0DodgeJump\x1cUT3X\0\0\x01player_\0\0JPS\0JO";
        let second = b"\0D16.splitnum\0\x81\x01player_\0\x01JOY\0\0score_\0\x00132\x0055\0\0ping_\0\x0032\x000\0\0team_\0\x001\x000\0\0\0\x02team_t\0\0\0";
        // However they come in.
        let details = read_unreal3(&[second.to_vec(), first.to_vec()]).unwrap();
        let facts = &details.facts;
        assert_eq!(
            (facts.name.as_str(), facts.port),
            ("Ultimate EU", Some(7777))
        );
        assert_eq!(facts.map, "VCTF-Necropolis");
        assert_eq!(facts.mode, "UTVehicleCTFGame_Content");
        assert_eq!((facts.players, facts.max_players), (Some(2), Some(32)));
        assert_eq!(
            (details.score_limit, details.time_limit),
            (Some(7), Some(20))
        );
        assert_eq!(details.mutators, ["DodgeJump", "UT3X"]);
        let players: Vec<_> = details
            .players
            .iter()
            .map(|one| (one.name.as_str(), one.score, one.team, one.bot))
            .collect();
        assert_eq!(
            players,
            [("JPS", 132, Some(1), false), ("JOY", 55, Some(0), true)]
        );
        for end in 0..first.len() {
            let _ = read_unreal3(&[first[..end].to_vec()]);
        }
    }

    #[test]
    fn players_of_xmp_are_understood() {
        // As a server of XMP sent it with one player on it, given twice and
        // the second time for the other team and with a score.
        let player = |team: &[u8], score: u8| {
            [
                &[0; 8][..],
                b"\x0aXMPPlayer\0\x62\0\0\0",
                &[score, 0, 0, 0, 0, 0, 0, 0, 3],
                b"\x05team\0",
                team,
                b"\x06class\0\x05tech\0\x09artifact\0\x06false\0",
            ]
            .concat()
        };
        let red = player(b"\x87^\0#\0\x72\x01r\0e\0d\0\0\0", 0);
        assert_eq!(red.len(), 88 - 5);
        let blue = player(b"\x88^\0#\0\x72\x01b\0l\0u\0e\0\0\0", 7);
        let facts = b"\x7e\0\0\0\0\0\0\0\0\0\x61\x1e\0\0\0\0\0\0\x07A name\0\x0cXMP-Rampant\0\
            \x08XMPGame\0\x02\0\0\0\x18\0\0\0\0\0\0\0\0"
            .to_vec();
        let players = [&b"\x7e\0\0\0\x02"[..], &red, &blue].concat();
        let details = read_ut2004(&[facts, players]).unwrap();
        let expected = |score, team| Player {
            name: "XMPPlayer".into(),
            score,
            ping: Some(98),
            team: Some(team),
            bot: false,
        };
        assert_eq!(details.facts.map, "XMP-Rampant");
        assert_eq!(details.players, [expected(0, 0), expected(7, 1)]);
    }

    #[test]
    fn answers_of_ut2004_are_understood() {
        let facts = read_ut2004_facts(ut2004_answer(UT2004).unwrap().1).unwrap();
        assert_eq!(facts.name, "Anonymous Onslaught");
        assert_eq!(facts.name_pieces[0].colour.as_deref(), Some("#ff2945"));
        assert_eq!(facts.map, "ONS-Tek-)o(-Randomizer-V13");
        assert_eq!(facts.mode, "ONSOnslaughtGame");
        assert_eq!((facts.players, facts.max_players), (Some(20), Some(69)));

        let all = [
            UT2004.to_vec(),
            UT2004_RULES.to_vec(),
            UT2004_PLAYERS.to_vec(),
        ];
        let details = read_ut2004(&all).unwrap();
        assert_eq!(details.facts.version.as_deref(), Some("3374"));
        assert_eq!(details.score_limit, Some(2));
        assert_eq!(details.players.len(), 2);
        assert_eq!(details.players[0].name, "Crank_Shaft");
        assert_eq!(details.players[0].team, Some(0));
        assert_eq!(details.players[1].score, 79);
        assert_eq!(details.players[1].team, Some(1));
    }

    #[test]
    fn long_names_have_a_length_of_two_bytes() {
        let mut body = vec![0x5a, 0x01];
        body.extend([b'a'; 89]);
        body.push(0);
        assert_eq!(Reader(&body).string().unwrap().len(), 89);
    }

    #[test]
    fn nonsense_and_cut_off_answers_do_no_harm() {
        for whole in [UT, UT_2, UT2004, UT2004_RULES, UT2004_PLAYERS] {
            for end in 0..whole.len() {
                let _ = read_gamespy(&[whole[..end].to_vec()]);
                let _ = read_ut2004(&[whole[..end].to_vec()]);
                if let Some((_, body)) = ut2004_answer(&whole[..end]) {
                    let _ = read_ut2004_facts(body);
                }
            }
        }
        assert!(Reader(&[0x7f, 0xff, 0xff, 0xff, 0xff, 0xff])
            .string()
            .is_none());
        assert!(Reader(&[0xff, 0xff, 0xff, 0x7f]).string().is_none());
    }

    #[test]
    fn a_server_on_this_machine_is_asked_and_timed() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(address) = server.local_addr().unwrap() else {
            unreachable!()
        };
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(mute) = silent.local_addr().unwrap() else {
            unreachable!()
        };
        let thread = std::thread::spawn(move || {
            let mut buffer = [0; 100];
            let (n, from) = server.recv_from(&mut buffer).unwrap();
            assert_eq!(&buffer[..n], b"\\info\\");
            server.send_to(UT, from).unwrap();
            let (n, from) = server.recv_from(&mut buffer).unwrap();
            assert_eq!(&buffer[..n], b"\\status\\");
            server.send_to(UT, from).unwrap();
            server.send_to(UT_2, from).unwrap();
        });
        let answers = ask(Protocol::Gamespy, &[address, mute]).unwrap();
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[&address].1.players, Some(16));
        let (_, details) = ask_details(Protocol::Gamespy, address).unwrap().unwrap();
        assert_eq!(details.players.len(), 2);
        thread.join().unwrap();
    }
}
