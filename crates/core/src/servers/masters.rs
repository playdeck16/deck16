// SPDX-License-Identifier: GPL-3.0-only

//! Master servers that speak the languages of GameSpy, over TCP.
//!
//! The one of 1998 answers a riddle with a list of addresses. The one of
//! 2005, which Unreal Tournament 3 speaks, sends whole servers in a cipher
//! whose key depends on the question. Both were taken apart and described by
//! Luigi Auriemma (`gsmsalg`, `enctypex_decoder`, GPL 2 or later); this is
//! written anew after his description.
//!
//! What such a server says is not encrypted on the way and only ever used as
//! a hint: addresses are checked before anybody is asked anything.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use super::query::{read_unreal3_settings, Facts};
use super::text;

const PORT: u16 = 28900;
const PORT_2005: u16 = 28910;
/// A master server that is slower than this is left out.
const PATIENCE: Duration = Duration::from_secs(3);
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_SERVERS: usize = 3000;

/// The name of a game at GameSpy and the word its riddle is solved with.
/// Both are in the settings of every copy of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Name(pub &'static str, pub &'static str);

fn connect(host: &str, port: u16, end: Instant) -> io::Result<TcpStream> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "the name leads nowhere");
    for address in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, left(end)?) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = error,
        }
    }
    Err(last)
}

fn left(end: Instant) -> io::Result<Duration> {
    let left = end.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(left)
}

/// Reads until `done` is content, the other side ends or time is up.
fn read_until(
    stream: &mut TcpStream,
    end: Instant,
    mut done: impl FnMut(&[u8]) -> bool,
) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 16 * 1024];
    while !done(&bytes) && bytes.len() < MAX_BYTES {
        stream.set_read_timeout(Some(left(end)?))?;
        match stream.read(&mut buffer)? {
            0 => break,
            count => bytes.extend_from_slice(&buffer[..count]),
        }
    }
    Ok(bytes)
}

// -------------------------------------------------------------------- 1998

/// Where the servers of a game answer questions, as a master server says.
pub fn addresses(host: &str, name: Name) -> io::Result<Vec<SocketAddrV4>> {
    let end = Instant::now() + PATIENCE;
    let mut stream = connect(host, PORT, end)?;
    let greeting = read_until(&mut stream, end, |bytes| riddle(bytes).is_some())?;
    let riddle = riddle(&greeting).ok_or(io::ErrorKind::InvalidData)?;
    let Name(game, word) = name;
    let solved = solve(riddle, word.as_bytes());
    let question = format!(
        "\\gamename\\{game}\\location\\0\\validate\\{solved}\\final\\\\list\\\\gamename\\{game}\\final\\"
    );
    stream.set_write_timeout(Some(left(end)?))?;
    stream.write_all(question.as_bytes())?;
    let answer = read_until(&mut stream, end, |bytes| bytes.ends_with(b"\\final\\"))?;
    Ok(read_addresses(&answer))
}

/// The six characters a master server greets with.
fn riddle(greeting: &[u8]) -> Option<&[u8]> {
    const BEFORE: &[u8] = b"\\secure\\";
    let start = greeting.windows(BEFORE.len()).position(|at| at == BEFORE)? + BEFORE.len();
    let riddle = greeting.get(start..start + 6)?;
    (!riddle.contains(&b'\\')).then_some(riddle)
}

fn solve(riddle: &[u8], word: &[u8]) -> String {
    let mut table: [u8; 256] = std::array::from_fn(|at| at as u8);
    let mut a = 0u8;
    for at in 0..256 {
        a = a
            .wrapping_add(table[at])
            .wrapping_add(word[at % word.len()]);
        table.swap(usize::from(a), at);
    }
    let (mut a, mut b) = (0u8, 0u8);
    let mut solved: Vec<u8> = riddle
        .iter()
        .map(|&one| {
            a = a.wrapping_add(one).wrapping_add(1);
            let x = table[usize::from(a)];
            b = b.wrapping_add(x);
            let y = table[usize::from(b)];
            table[usize::from(b)] = x;
            table[usize::from(a)] = y;
            one ^ table[usize::from(x.wrapping_add(y))]
        })
        .collect();
    while solved.len() % 3 != 0 {
        solved.push(0);
    }
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    solved
        .chunks_exact(3)
        .flat_map(|three| {
            let all = u32::from_be_bytes([0, three[0], three[1], three[2]]);
            [18, 12, 6, 0].map(|by| char::from(LETTERS[(all >> by & 63) as usize]))
        })
        .collect()
}

fn read_addresses(answer: &[u8]) -> Vec<SocketAddrV4> {
    let mut parts = answer.split(|&byte| byte == b'\\');
    let mut found = Vec::new();
    while let Some(part) = parts.next() {
        if part != b"ip" {
            continue;
        }
        let address = parts.next().and_then(|it| std::str::from_utf8(it).ok());
        if let Some(address) = address.and_then(|it| it.trim().parse().ok()) {
            found.push(address);
            if found.len() == MAX_SERVERS {
                break;
            }
        }
    }
    found
}

// -------------------------------------------------------------------- 2005

/// A server as a master server of 2005 describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    pub ip: Ipv4Addr,
    /// Where it is joined.
    pub port: u16,
    /// Where it answers questions.
    pub query_port: u16,
    pub facts: Facts,
}

const FIELDS: &str = "\\hostname\\mapname\\hostport\\numplayers\\maxplayers";
const FIELD_COUNT: usize = 5;
/// The asking side may choose this freely.
const CHOSEN: [u8; 8] = *b"Deck16..";
const USUAL_QUERY_PORT: u16 = 6500;

pub fn described(host: &str, name: Name) -> io::Result<Vec<Described>> {
    let end = Instant::now() + PATIENCE;
    let mut stream = connect(host, PORT_2005, end)?;
    let Name(game, word) = name;
    let mut question = vec![0, 0, 0, 1, 3, 0, 0, 0, 0];
    question.extend_from_slice(game.as_bytes());
    question.push(0);
    question.extend_from_slice(game.as_bytes());
    question.push(0);
    question.extend_from_slice(&CHOSEN);
    question.push(0); // no filter
    question.extend_from_slice(FIELDS.as_bytes());
    question.extend_from_slice(&[0, 0, 0, 0, 0]);
    let length = question.len() as u16;
    question[..2].copy_from_slice(&length.to_be_bytes());
    stream.set_write_timeout(Some(left(end)?))?;
    stream.write_all(&question)?;

    // The connection stays open after the list, so its end is looked for.
    let mut servers = None;
    read_until(&mut stream, end, |bytes| {
        servers = decipher(bytes, word.as_bytes()).and_then(|plain| read_described(&plain));
        servers.is_some()
    })?;
    servers.ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn decipher(bytes: &[u8], word: &[u8]) -> Option<Vec<u8>> {
    let before = usize::from(bytes.first()? ^ 0xec) + 2;
    let length = usize::from(bytes.get(before - 1)? ^ 0xea);
    let salt = bytes.get(before..before + length)?;
    let mut key = CHOSEN;
    for (at, byte) in salt.iter().enumerate() {
        let to = (usize::from(word[at % word.len()]) * at) & 7;
        key[to] ^= key[at & 7] ^ byte;
    }
    let mut cipher = Cipher::new(&key);
    let rest = &bytes[before + length..];
    Some(rest.iter().map(|&byte| cipher.next(byte)).collect())
}

struct Cipher {
    table: [u8; 256],
    /// Five hands that wander over the table.
    hands: [u8; 5],
}

impl Cipher {
    fn new(key: &[u8]) -> Self {
        let mut table: [u8; 256] = std::array::from_fn(|at| at as u8);
        let (mut sum, mut at) = (0usize, 0usize);
        for end in (1..256usize).rev() {
            let mut mask = 1;
            while mask < end {
                mask = (mask << 1) | 1;
            }
            let mut tries = 0;
            let other = loop {
                sum = usize::from(table[sum & 255]) + usize::from(key[at]);
                at += 1;
                if at == key.len() {
                    at = 0;
                    sum += key.len();
                }
                tries += 1;
                let mut other = sum & mask;
                if tries > 11 {
                    other %= end;
                }
                if other <= end {
                    break other;
                }
            };
            table.swap(end, other);
        }
        let hands = [table[1], table[3], table[5], table[7], table[sum & 255]];
        Cipher { table, hands }
    }

    fn next(&mut self, byte: u8) -> u8 {
        let Cipher { table, hands } = self;
        let see = |table: &[u8; 256], at: u8| table[usize::from(at)];
        let held = see(table, hands[0]);
        hands[0] = hands[0].wrapping_add(1);
        hands[1] = hands[1].wrapping_add(held);
        let held = see(table, hands[4]);
        table[usize::from(hands[4])] = see(table, hands[1]);
        table[usize::from(hands[1])] = see(table, hands[3]);
        table[usize::from(hands[3])] = see(table, hands[0]);
        table[usize::from(hands[0])] = held;
        hands[2] = hands[2].wrapping_add(see(table, held));
        let one = see(table, hands[2]).wrapping_add(see(table, hands[0]));
        let two = see(table, hands[3])
            .wrapping_add(see(table, hands[1]))
            .wrapping_add(see(table, hands[4]));
        // `two` leads to a place, and that one to another.
        let two = see(table, see(table, two));
        let plain = byte ^ two ^ see(table, one);
        hands[4] = byte;
        hands[3] = plain;
        plain
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn word(&mut self) -> Option<&'a [u8]> {
        let end = self.0.iter().position(|&byte| byte == 0)?;
        let word = &self.0[..end];
        self.0 = &self.0[end + 1..];
        Some(word)
    }
}

/// `None` while the list is not complete.
fn read_described(plain: &[u8]) -> Option<Vec<Described>> {
    let mut reader = Reader(plain);
    reader.bytes::<4>()?; // our own address
    let usual = match u16::from_be_bytes(reader.bytes()?) {
        0 => USUAL_QUERY_PORT,
        port => port,
    };
    let [fields] = reader.bytes()?;
    for _ in 0..fields {
        reader.bytes::<1>()?;
        reader.word()?;
    }
    let [common] = reader.bytes()?;
    let mut words = Vec::new();
    for _ in 0..common {
        words.push(reader.word()?);
    }
    let mut found = Vec::new();
    loop {
        let [flags] = reader.bytes()?;
        let ip = reader.bytes::<4>()?;
        if flags == 0 && ip == [255; 4] {
            return Some(found);
        }
        let mut query_port = usual;
        if flags & 0x10 != 0 {
            query_port = u16::from_be_bytes(reader.bytes()?);
        }
        if flags & 0x02 != 0 {
            reader.bytes::<4>()?; // its address at home
        }
        if flags & 0x20 != 0 {
            reader.bytes::<2>()?;
        }
        if flags & 0x08 != 0 {
            reader.bytes::<4>()?;
        }
        let mut values: Vec<&[u8]> = Vec::new();
        if flags & 0x40 != 0 {
            for _ in 0..fields {
                values.push(match reader.bytes()? {
                    [255] => reader.word()?,
                    [at] => words.get(usize::from(at)).copied().unwrap_or_default(),
                });
            }
        }
        if flags & 0x80 != 0 {
            while !reader.word()?.is_empty() {
                reader.word()?;
            }
        }
        if values.len() != FIELD_COUNT || found.len() >= MAX_SERVERS {
            continue;
        }
        let number = |at: usize| text::decode(values[at]).trim().parse::<u32>().ok();
        let port = number(2).and_then(|port| u16::try_from(port).ok());
        let Some(port) = port.filter(|&port| port != 0 && query_port != 0) else {
            continue;
        };
        let mut facts = read_unreal3_settings(values[1]);
        facts.name_pieces = text::pieces(values[0]);
        facts.name = text::plain(&facts.name_pieces);
        facts.players = number(3);
        facts.max_players = number(4);
        found.push(Described {
            ip: ip.into(),
            port,
            query_port,
            facts,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_riddle_of_1998_is_solved() {
        assert_eq!(riddle(b"\\basic\\\\secure\\ABCDEF"), Some(&b"ABCDEF"[..]));
        assert_eq!(riddle(b"\\basic\\\\secure\\ABC"), None);
        assert_eq!(riddle(b""), None);
        // Worked out with another program that the master servers accept.
        assert_eq!(solve(b"ABCDEF", b"Z5Nfb0"), "5OOIQ5Ha");
    }

    #[test]
    fn addresses_are_read_and_nonsense_is_not() {
        let answer = b"\\ip\\82.39.133.159:7778\\ip\\nowhere\\ip\\1.2.3.4:99999\\ip\\84.83.176.234:9001\\final\\";
        assert_eq!(
            read_addresses(answer),
            [
                "82.39.133.159:7778".parse().unwrap(),
                "84.83.176.234:9001".parse().unwrap()
            ]
        );
        assert!(read_addresses(b"\\ip").is_empty());
    }

    const LIST: &[u8] = b"\x01\x02\x03\x04\x19\x64\x05\x00hostname\x00\x00mapname\x00\x00hostport\x00\x00numplayers\x00\x00maxplayers\x00\x01one word\x00\
        \x51\xc3\xc9\x38\xcd\x19\x64\xffUT3 here\x00\xffOwningPlayerId=2,p1073741825=DM-Babylon,p1073741826=UTGame.UTDeathmatch,p268435703=3\x00\xff7777\x00\xff1\x00\xff16\x00\
        \x40\x01\x02\x03\x04\x00\xff\x00\xff0\x00\xff0\x00\xff0\x00\
        \x00\xff\xff\xff\xff";

    #[test]
    fn a_list_of_2005_is_read_once_it_is_complete() {
        let servers = read_described(LIST).unwrap();
        // The second has no port to join.
        assert_eq!(servers.len(), 1);
        let server = &servers[0];
        assert_eq!(server.ip, Ipv4Addr::new(195, 201, 56, 205));
        assert_eq!((server.port, server.query_port), (7777, 6500));
        assert_eq!(server.facts.name, "UT3 here");
        assert_eq!(server.facts.map, "DM-Babylon");
        assert_eq!(server.facts.mode, "UTDeathmatch");
        assert_eq!(
            (server.facts.players, server.facts.max_players),
            (Some(1), Some(16))
        );
        for end in 0..LIST.len() {
            assert!(read_described(&LIST[..end]).is_none(), "{end}");
        }
    }

    #[test]
    fn the_cipher_of_2005_is_undone() {
        // An answer made with another program: 2 + 6 bytes of salt in front.
        let answer: &[u8] = &[
            236, 236, 7, 200, 33, 91, 18, 250, 235, 28, 66, 96, 130, 86, 139, 153, 58, 96, 182, 77,
            222, 162, 138, 48, 230, 145, 229, 186, 169, 210, 215, 30, 148, 14, 95, 188, 8, 253,
            172, 241,
        ];
        let plain = decipher(answer, b"nT2Mtz").unwrap();
        assert_eq!(plain, b"Unreal Tournament 3, deciphered.");
        for end in 0..10 {
            let _ = decipher(&answer[..end], b"nT2Mtz");
        }
    }

    #[test]
    #[ignore = "asks the real master servers"]
    fn the_real_master_servers_answer() {
        let ut = addresses("master.oldunreal.com", Name("ut", "Z5Nfb0")).unwrap();
        assert!(ut.len() > 100, "{}", ut.len());
        let ut3 = described("ut3.sk", Name("ut3pc", "nT2Mtz")).unwrap();
        println!("{} of UT, {} of UT3: {ut3:#?}", ut.len(), ut3.len());
        assert!(ut3.iter().all(|one| !one.facts.map.is_empty()));
    }
}
