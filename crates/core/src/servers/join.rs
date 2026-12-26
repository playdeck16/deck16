// SPDX-License-Identifier: GPL-3.0-only

//! What a server of Unreal Tournament, the first or the one of 2004, needs
//! of those who join. It answers
//! no question about that; it says so only in the first words of a visit. So
//! Deck16 begins one as the game does, listens to the list, and leaves
//! before it would come in: nobody on the server sees anything of it.
//!
//! The words are texts on the first channel of a connection over UDP. What
//! is sent is numbered, and is sent again until the other side has it.

use std::collections::BTreeMap;
use std::io;
use std::net::{SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

/// Packets are at most this long, in bytes.
const PACKET: usize = 512;
const PACKET_NUMBERS: u32 = 16_384;
const CHANNELS: u32 = 1_023;
const NUMBERS: u32 = 1_024;
const KINDS: u32 = 8;
const CONTROL: u32 = 1;
/// The whole talk takes no longer than this.
const PATIENCE: Duration = Duration::from_secs(8);
const AGAIN: Duration = Duration::from_millis(600);
/// More than any server names.
const MAX_PIECES: usize = 1_000;
const MAX_WORDS: usize = 4_096;

/// A file of a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// 32 digits, which tell two versions of a file apart.
    pub guid: String,
    /// Under this name the game keeps it, without the ending.
    pub kept_as: String,
    pub package: String,
    pub file: String,
    pub size: u64,
}

/// What a package of the games ends in: of the two that keep such files
/// with their generation in the name, and of those before them. A map
/// comes first.
const ENDINGS_LATER: [&str; 6] = ["ut2", "u", "utx", "uax", "usx", "ukx"];
const ENDINGS: [&str; 5] = ["unr", "u", "utx", "uax", "umx"];

impl Piece {
    /// Whether the file is named the way the game keeps what a server sent:
    /// by its number. A recording may name a file so that its player had
    /// from a server; the name the file was made with is not in it then,
    /// only that of its package.
    fn is_named_as_kept(&self) -> bool {
        let (stem, ending) = self.file.rsplit_once('.').unwrap_or((&self.file, ""));
        ending.eq_ignore_ascii_case("uxx")
            && (stem.eq_ignore_ascii_case(&self.kept_as) || stem.eq_ignore_ascii_case(&self.guid))
    }

    /// What the file is called for the user.
    pub fn shown(&self) -> &str {
        match self.is_named_as_kept() {
            true => &self.package,
            false => &self.file,
        }
    }

    /// The names the file may have where it is fetched from: its own, or
    /// that of its package with each of the endings of its game.
    pub(crate) fn names(&self) -> Vec<String> {
        if !self.is_named_as_kept() {
            return vec![self.file.clone()];
        }
        let endings: &[&str] = match self.kept_as == self.guid {
            true => &ENDINGS,
            false => &ENDINGS_LATER,
        };
        let named = |ending: &&str| format!("{}.{ending}", self.package);
        endings.iter().map(named).collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Needs {
    pub pieces: Vec<Piece>,
    /// Where on the web the files lie, if the server names a place, and
    /// what their names end in there as well, if they are packed.
    pub shelf: Option<(String, &'static str)>,
}

/// How the visitors of a game introduce themselves.
struct Manners {
    hello: &'static str,
    /// Where a visitor who only watches says so.
    login: fn(&str) -> String,
    watch: &'static str,
    packed: &'static str,
    /// Whether the game keeps files with their generation in the name.
    generations: bool,
}

/// The games whose servers can be asked. Neither wants a key: the servers of
/// Unreal Tournament 2004 no longer ask for one. Those that keep statistics
/// want an account there, though, and Deck16 has none to give.
fn manners(game: &str) -> Option<Manners> {
    match game {
        "ut99" => Some(Manners {
            hello: "HELLO REV=101 MINVER=432 VER=469",
            login: |manner| {
                format!("Index.unr?Name=Player?Class=Botpack.TMale2?team=255{manner}?Checksum=NoChecksum")
            },
            watch: "?OverrideClass=Botpack.CHSpectator",
            packed: ".uz",
            generations: false,
        }),
        "ut2004" => Some(Manners {
            hello: "HELLO REVISION=0 MINVER=3180 VER=3374",
            login: |manner| format!("Index.ut2?Name=Player{manner}"),
            watch: "?SpectatorOnly=1",
            packed: ".uz2",
            generations: true,
        }),
        _ => None,
    }
}

/// Whether the servers of a game say what they need.
pub fn can_ask(game: &str) -> bool {
    manners(game).is_some()
}

#[derive(Debug, thiserror::Error)]
pub enum JoinError {
    #[error(transparent)]
    Network(#[from] io::Error),
    #[error("the server does not answer")]
    Silent,
    #[error("the server turned the visit down: {0}")]
    Refused(String),
}

/// Asks a server for its list. `address` is the one to join.
pub fn ask(game: &str, address: SocketAddrV4) -> Result<Needs, JoinError> {
    let manners = manners(game).ok_or(JoinError::Silent)?;
    // Watching takes no place from the players, but some allow it to nobody.
    // A code stands for a reason that has nothing to do with that.
    match talk(address, &manners, manners.watch) {
        Err(JoinError::Refused(why)) if !why.starts_with("FAILCODE") => talk(address, &manners, ""),
        answer => answer,
    }
}

fn talk(address: SocketAddrV4, manners: &Manners, manner: &str) -> Result<Needs, JoinError> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.connect(address)?;
    socket.set_read_timeout(Some(Duration::from_millis(100)))?;
    let mut line = Line::default();
    line.say(&[manners.hello]);
    let mut needs = Needs::default();
    let began = Instant::now();
    let mut heard = false;
    let answer = 'talk: loop {
        if began.elapsed() > PATIENCE {
            break Err(if heard {
                JoinError::Refused("no list".to_owned())
            } else {
                JoinError::Silent
            });
        }
        for packet in line.due(Instant::now()) {
            socket.send(&packet)?;
        }
        let mut buffer = [0; 2_048];
        let count = match socket.recv(&mut buffer) {
            Ok(count) => count,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue
            }
            Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                break Err(JoinError::Silent)
            }
            Err(error) => return Err(error.into()),
        };
        // Damaged packets are left out; the server sends them again.
        for text in line.hear(&buffer[..count]).unwrap_or_default() {
            heard = true;
            let (word, rest) = text.split_once(' ').unwrap_or((&text, ""));
            match word {
                "CHALLENGE" => {
                    let challenge = value(rest, "CHALLENGE").and_then(|value| value.parse().ok());
                    let Some(challenge) = challenge else {
                        break 'talk Err(JoinError::Refused("no challenge".to_owned()));
                    };
                    line.say(&[
                        "NETSPEED 20000",
                        &format!(
                            "LOGIN RESPONSE={} URL={}",
                            response(challenge),
                            (manners.login)(manner)
                        ),
                    ]);
                }
                "USES" if needs.pieces.len() < MAX_PIECES => {
                    needs.pieces.extend(piece(rest, manners.generations))
                }
                "DLMGR" if needs.shelf.is_none() => needs.shelf = shelf(rest, manners.packed),
                "WELCOME" => break 'talk Ok(()),
                "FAILURE" | "FAILCODE" | "UPGRADE" => {
                    break 'talk Err(JoinError::Refused(text.chars().take(200).collect()));
                }
                _ => {}
            }
        }
    };
    // Said twice, as nobody waits here for an answer.
    let bye = line.bye();
    for packet in [&bye, &bye] {
        let _ = socket.send(packet);
    }
    answer.map(|()| needs)
}

/// What the game answers to the number of a server.
fn response(challenge: i32) -> i32 {
    challenge.wrapping_mul(237)
        ^ 0x93fe_92ce_u32 as i32
        ^ (challenge >> 16)
        ^ challenge.wrapping_shl(16)
}

/// The value of `KEY=value` among words with spaces between them.
pub(crate) fn value<'a>(words: &'a str, key: &str) -> Option<&'a str> {
    words
        .split(' ')
        .find_map(|word| word.strip_prefix(key)?.strip_prefix('='))
}

/// One file of the list, as a server names it and as a recording does.
/// `generations`: the game keeps such files with their generation in the
/// name.
pub(crate) fn piece(words: &str, generations: bool) -> Option<Piece> {
    let guid = value(words, "GUID")?;
    if guid.len() != 32 || !guid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    // The name of the file comes last and may have spaces in it.
    // Newer servers put it in quotes, and leave it empty for what is part of
    // every game.
    let file = words.split_once("FNAME=").map(|(_, file)| file)?;
    let file = file
        .strip_prefix('"')
        .and_then(|file| file.strip_suffix('"'))
        .unwrap_or(file);
    let sound = |name: &str| {
        !name.is_empty()
            && name.len() < 128
            && !name.starts_with('.')
            && !name.contains(|c: char| c.is_control() || "/\\:*?\"<>|".contains(c))
    };
    let package = value(words, "PKG")?;
    let guid = guid.to_ascii_uppercase();
    let kept_as = if generations {
        let generation: u32 = value(words, "GEN")?.parse().ok()?;
        format!("{guid}-{generation}")
    } else {
        guid.clone()
    };
    (sound(file) && sound(package)).then(|| Piece {
        guid,
        kept_as,
        package: package.to_owned(),
        file: file.to_owned(),
        size: value(words, "SIZE")
            .and_then(|size| size.parse().ok())
            .unwrap_or(0),
    })
}

fn shelf(words: &str, packed: &'static str) -> Option<(String, &'static str)> {
    if value(words, "CLASS")? != "IpDrv.HTTPDownload" {
        return None;
    }
    let place = value(words, "PARAMS")?;
    let web = place.starts_with("http://") || place.starts_with("https://");
    let is_packed = value(words, "COMPRESSION") == Some("1");
    web.then(|| (place.to_owned(), if is_packed { packed } else { "" }))
}

// ---------------------------------------------------------------- the line

struct Said {
    number: u32,
    words: Vec<u8>,
    /// The packets it went out with. One of them arriving is enough.
    packets: Vec<u32>,
    sent: Option<Instant>,
}

/// One end of the connection.
#[derive(Default)]
struct Line {
    packet: u32,
    number: u32,
    said: Vec<Said>,
    /// Packets that came and have not been confirmed.
    came: Vec<u32>,
    /// How many of the other side's words have been read.
    read: u32,
    early: BTreeMap<u32, Vec<u8>>,
}

impl Line {
    fn say(&mut self, texts: &[&str]) {
        let mut words = Vec::new();
        for text in texts {
            compact(&mut words, text.len() + 1);
            words.extend_from_slice(text.as_bytes());
            words.push(0);
        }
        self.number += 1;
        self.said.push(Said {
            number: self.number,
            words,
            packets: Vec::new(),
            sent: None,
        });
    }

    fn start(&mut self) -> (u32, Writer) {
        let id = self.packet;
        self.packet = (self.packet + 1) % PACKET_NUMBERS;
        let mut out = Writer::default();
        out.number(id, PACKET_NUMBERS);
        for came in self.came.drain(..) {
            out.bit(true);
            out.number(came, PACKET_NUMBERS);
        }
        (id, out)
    }

    /// The packets to send now.
    fn due(&mut self, now: Instant) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        for at in 0..self.said.len() {
            let waits = self.said[at]
                .sent
                .is_some_and(|sent| now.duration_since(sent) < AGAIN);
            if waits {
                continue;
            }
            let (id, mut out) = self.start();
            let said = &mut self.said[at];
            said.packets.push(id);
            said.sent = Some(now);
            out.head(said.number == 1, false, said.number);
            out.number(said.words.len() as u32 * 8, PACKET as u32 * 8);
            said.words.iter().for_each(|byte| out.bits(*byte, 8));
            packets.push(out.done());
        }
        if !self.came.is_empty() {
            packets.push(self.start().1.done());
        }
        packets
    }

    fn bye(&mut self) -> Vec<u8> {
        self.number += 1;
        let (_, mut out) = self.start();
        out.head(false, true, self.number);
        out.number(0, PACKET as u32 * 8);
        out.done()
    }

    /// Reads a packet and returns the texts whose turn it is.
    fn hear(&mut self, packet: &[u8]) -> Option<Vec<String>> {
        let mut bits = Reader::new(packet)?;
        let id = bits.number(PACKET_NUMBERS)?;
        let mut confirmed = Vec::new();
        let mut new = Vec::new();
        while !bits.is_over() {
            if bits.bit()? {
                confirmed.push(bits.number(PACKET_NUMBERS)?);
                continue;
            }
            let control = bits.bit()?;
            let opens = control && bits.bit()?;
            let _closes = control && bits.bit()?;
            let sure = bits.bit()?;
            let channel = bits.number(CHANNELS)?;
            let number = if sure { bits.number(NUMBERS)? } else { 0 };
            if sure || opens {
                bits.number(KINDS)?;
            }
            let length = bits.number(PACKET as u32 * 8)?;
            let words = bits.bytes(length)?;
            if channel == 0 && sure {
                new.push((number, words));
            }
        }
        // Only a packet that is whole counts as arrived.
        self.came.push(id);
        self.said
            .retain(|said| !said.packets.iter().any(|id| confirmed.contains(id)));
        for (number, words) in new {
            if number > self.read && self.early.len() < MAX_PIECES {
                self.early.insert(number, words);
            }
        }
        let mut heard = Vec::new();
        while let Some(words) = self.early.remove(&(self.read + 1)) {
            self.read += 1;
            texts(&words, &mut heard);
        }
        Some(heard)
    }
}

/// Unreal's compact numbers.
fn compact(out: &mut Vec<u8>, number: usize) {
    let mut rest = number >> 6;
    out.push((number & 0x3f) as u8 | if rest > 0 { 0x40 } else { 0 });
    while rest > 0 {
        let more = rest >> 7;
        out.push((rest & 0x7f) as u8 | if more > 0 { 0x80 } else { 0 });
        rest = more;
    }
}

/// Takes the texts out of a message, as far as it makes sense.
fn texts(mut bytes: &[u8], out: &mut Vec<String>) {
    while let Some((&first, mut rest)) = bytes.split_first() {
        let mut length = usize::from(first & 0x3f);
        let (mut more, mut shift) = (first & 0x40 != 0, 6);
        while more && shift < 27 {
            let Some((&next, after)) = rest.split_first() else {
                return;
            };
            length |= usize::from(next & 0x7f) << shift;
            (more, shift, rest) = (next & 0x80 != 0, shift + 7, after);
        }
        let wide = first & 0x80 != 0;
        let count = if wide { length * 2 } else { length };
        if length > MAX_WORDS || count > rest.len() {
            return;
        }
        let (text, after) = rest.split_at(count);
        let text: String = if wide {
            let units = text
                .chunks_exact(2)
                .map(|two| u16::from_le_bytes([two[0], two[1]]));
            char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect()
        } else {
            text.iter().map(|&byte| char::from(byte)).collect()
        };
        out.push(text.trim_end_matches('\0').to_owned());
        bytes = after;
    }
}

/// Bits are written from the lowest of each byte up.
#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
    count: usize,
}

impl Writer {
    fn bit(&mut self, bit: bool) {
        if self.count % 8 == 0 {
            self.bytes.push(0);
        }
        if bit {
            self.bytes[self.count / 8] |= 1 << (self.count % 8);
        }
        self.count += 1;
    }

    fn bits(&mut self, value: u8, count: u32) {
        (0..count).for_each(|at| self.bit(value >> at & 1 != 0));
    }

    /// A number below `limit`, with no more bits than that takes.
    fn number(&mut self, value: u32, limit: u32) {
        let (mut written, mut mask) = (0, 1);
        while written + mask < limit {
            let bit = value & mask != 0;
            self.bit(bit);
            written |= if bit { mask } else { 0 };
            mask <<= 1;
        }
    }

    /// What comes before a message on the first channel.
    fn head(&mut self, opens: bool, closes: bool, number: u32) {
        self.bit(false);
        self.bit(opens || closes);
        if opens || closes {
            self.bit(opens);
            self.bit(closes);
        }
        self.bit(true);
        self.number(0, CHANNELS);
        self.number(number, NUMBERS);
        self.number(CONTROL, KINDS);
    }

    /// The last bit set shows where the packet ends.
    fn done(mut self) -> Vec<u8> {
        self.bit(true);
        self.bytes
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    end: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Option<Self> {
        let last = *bytes.last().filter(|last| **last != 0)?;
        let end = bytes.len() * 8 - 1 - last.leading_zeros() as usize;
        Some(Self { bytes, at: 0, end })
    }

    fn is_over(&self) -> bool {
        self.at >= self.end
    }

    fn bit(&mut self) -> Option<bool> {
        if self.is_over() {
            return None;
        }
        let bit = self.bytes[self.at / 8] >> (self.at % 8) & 1 != 0;
        self.at += 1;
        Some(bit)
    }

    fn number(&mut self, limit: u32) -> Option<u32> {
        let (mut value, mut mask) = (0, 1);
        while value + mask < limit {
            value |= if self.bit()? { mask } else { 0 };
            mask <<= 1;
        }
        Some(value)
    }

    /// So many bits, as whole bytes.
    fn bytes(&mut self, count: u32) -> Option<Vec<u8>> {
        let mut out = vec![0; (count as usize).div_ceil(8)];
        for at in 0..count as usize {
            if self.bit()? {
                out[at / 8] |= 1 << (at % 8);
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn the_first_word_is_that_of_the_game() {
        let mut line = Line::default();
        line.say(&["HELLO REV=101 MINVER=432 VER=469"]);
        let now = Instant::now();
        let packets = line.due(now);
        // As Unreal Tournament 469e sent it.
        assert_eq!(
            packets,
            [bytes("0080052080404408521113d313885491554f0c4c0c485392935591540fcd8c0c885591540f8d4d0e40")]
        );
        assert!(line.due(now).is_empty());
        assert_eq!(line.due(now + AGAIN).len(), 1);
    }

    #[test]
    fn a_server_is_understood() {
        let mut line = Line::default();
        line.say(&["HELLO"]);
        line.due(Instant::now());
        // As a server sent it.
        let packet = bytes("00400080000410c07819420a62622a723a2a02b12a92eaa1b1c90119420a62622a723a2aea89b1b189c9918991b1a10199a20aa29aea890108");
        let heard = line.hear(&packet).unwrap();
        assert_eq!(heard, ["CHALLENGE VER=469 CHALLENGE=1661921264 STATS=1"]);
        assert!(line.said.is_empty(), "it has what was said");
        assert!(line.hear(&packet).unwrap().is_empty(), "heard before");
        for end in 0..packet.len() {
            let _ = Line::default().hear(&packet[..end]);
        }
        assert_eq!(response(1_661_921_264), -1_061_009_168);
    }

    #[test]
    fn files_are_read_and_strange_names_left_out() {
        let guid = "GUID=46A54E61447D24626E236AAF3C7A7287";
        let uses = |file: &str| {
            let words = format!("{guid} PKG=BP1 FLAGS=1 SIZE=22806 GEN=2 FNAME={file}");
            piece(&words, true)
        };
        let found = uses("BP 1.u").unwrap();
        assert_eq!((found.file.as_str(), found.size), ("BP 1.u", 22_806));
        assert_eq!(uses("\"BP 1.u\""), uses("BP 1.u"));
        assert_eq!(found.kept_as, "46A54E61447D24626E236AAF3C7A7287-2");
        for bad in ["\"\"", "../a.u", "a/b.u", "a\\b.u", "", ".u", "C:a.u"] {
            assert_eq!(uses(bad), None, "{bad}");
        }
        assert_eq!(
            piece(
                "GUID=../../../../../../../../../../abc PKG=a FNAME=a.u",
                false
            ),
            None
        );
        assert_eq!(
            shelf(
                "CLASS=IpDrv.HTTPDownload PARAMS=http://files.example.org/ COMPRESSION=1",
                ".uz2"
            ),
            Some(("http://files.example.org/".to_owned(), ".uz2"))
        );
        assert_eq!(
            shelf(
                "CLASS=IpDrv.HTTPDownload PARAMS=file:///etc/ COMPRESSION=0",
                ""
            ),
            None
        );
        assert_eq!(
            shelf(
                "CLASS=Engine.ChannelDownload PARAMS=Enabled COMPRESSION=0",
                ""
            ),
            None
        );
    }

    #[test]
    fn a_file_named_as_the_game_keeps_it_goes_by_its_package() {
        let guid = "46A54E61447D24626E236AAF3C7A7287";
        let uses = |file: &str, generations: bool| {
            let words = format!("GUID={guid} PKG=CTF-Far FLAGS=1 SIZE=22806 GEN=3 FNAME={file}");
            piece(&words, generations).unwrap()
        };
        // As the two games before the generations keep it.
        let kept = uses(&format!("{guid}.uxx"), false);
        assert_eq!(kept.shown(), "CTF-Far");
        assert_eq!(
            kept.names(),
            [
                "CTF-Far.unr",
                "CTF-Far.u",
                "CTF-Far.utx",
                "CTF-Far.uax",
                "CTF-Far.umx"
            ]
        );
        // And as the later ones do, whatever the capitals.
        let kept = uses(&format!("\"{}-3.UXX\"", guid.to_lowercase()), true);
        assert_eq!(kept.shown(), "CTF-Far");
        assert_eq!(kept.names().len(), 6);
        assert_eq!(kept.names()[0], "CTF-Far.ut2");
        // A file with a name of its own is asked for by that alone, also
        // one that only ends like a kept one.
        for own in ["CTF-Far.unr", "Other.uxx"] {
            let plain = uses(own, false);
            assert_eq!((plain.shown(), plain.names()), (own, vec![own.to_owned()]));
        }
    }

    /// Asks a real server: DECK16_ID=ut2004 DECK16_SERVER=ip:port cargo test asks_for_real -- --ignored --nocapture
    #[test]
    #[ignore = "needs a real server"]
    fn asks_for_real() {
        let address = std::env::var("DECK16_SERVER").unwrap().parse().unwrap();
        let began = Instant::now();
        let needs = ask(&std::env::var("DECK16_ID").unwrap(), address).unwrap();
        println!(
            "{:?} {} files in {:?}",
            needs.shelf,
            needs.pieces.len(),
            began.elapsed()
        );
        for piece in needs.pieces.iter().rev().take(5) {
            println!("{piece:?}");
        }
    }
}
