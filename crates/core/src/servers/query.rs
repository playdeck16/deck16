// SPDX-License-Identifier: GPL-3.0-only

//! Asking game servers directly, over UDP. Two languages are spoken: the one
//! of Unreal and Unreal Tournament (`\info\`, answers as `\key\value\`), and
//! the one of Unreal Tournament 2004 (binary).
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// Unreal and Unreal Tournament.
    Gamespy,
    /// Unreal Tournament 2004.
    Ut2004,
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

fn read_ut2004(packets: &[Vec<u8>]) -> Option<Details> {
    let mut details = Details::default();
    let mut password = None;
    let mut version = None;
    for (kind, body) in packets.iter().filter_map(|packet| ut2004_answer(packet)) {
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
                    let mut next = || {
                        reader.u32()?;
                        let name = plain(&reader.string()?);
                        let ping = reader.u32()?;
                        let score = reader.u32()? as i32;
                        // The upper bits of the last number are the team.
                        let team = match reader.u32()? >> 29 {
                            1 => Some(0),
                            2 => Some(1),
                            _ => None,
                        };
                        Some(
                            Player {
                                name,
                                score,
                                ping: Some(ping),
                                team,
                                bot: false,
                            }
                            .recognised(),
                        )
                    };
                    match next() {
                        Some(player) => details.players.push(player),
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
    )
}

/// Asks up to [`MAX_AT_ONCE`] servers for the basics and measures how long
/// each takes. Servers that do not answer are missing in the result.
pub fn ask(
    protocol: Protocol,
    servers: &[SocketAddrV4],
) -> io::Result<HashMap<SocketAddrV4, (Duration, Facts)>> {
    let question: Vec<u8> = match protocol {
        Protocol::Gamespy => b"\\info\\".to_vec(),
        Protocol::Ut2004 => [&UT2004_HEADER[..], &[0]].concat(),
        Protocol::Unreal4 => UNREAL4_HELLO.to_vec(),
    };
    let socket = socket()?;
    let mut waiting: HashMap<SocketAddrV4, Instant> = HashMap::new();
    for server in servers.iter().take(MAX_AT_ONCE) {
        if socket.send_to(&question, server).is_ok() {
            waiting.insert(*server, Instant::now());
        }
    }
    let end = Instant::now() + PATIENCE;
    let mut answers = HashMap::new();
    let mut buffer = [0; 65536];
    while !waiting.is_empty() {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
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
        let took = asked.elapsed();
        let packet = &buffer[..length];
        let facts = match protocol {
            Protocol::Gamespy => read_gamespy(&[packet.to_vec()]).map(|details| details.facts),
            Protocol::Ut2004 => ut2004_answer(packet)
                .filter(|(kind, _)| *kind == 0)
                .and_then(|(_, body)| read_ut2004_facts(body)),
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

/// Asks one server for everything. `None` if it does not answer.
pub fn ask_details(
    protocol: Protocol,
    server: SocketAddrV4,
) -> io::Result<Option<(Duration, Details)>> {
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
        Protocol::Unreal4 => {
            socket.send_to(&UNREAL4_HELLO, server)?;
        }
    }
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut first = None;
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
