// SPDX-License-Identifier: GPL-3.0-only

//! Addresses the user types in, for a server that is on no list: one of a
//! friend, or one in the same house. What is typed is read strictly here,
//! before anything is asked there or a game is sent to it.

use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::sync::mpsc;
use std::time::Duration;

use super::query::Protocol;

/// Where all of these games are played if nobody says otherwise.
pub const USUAL_PORT: u16 = 7777;
/// Where servers of the third engine answer questions, the first of them on
/// a machine. The next one there takes the next port, as it does for playing.
const UNREAL3_QUESTIONS: u16 = 6500;
/// Longer than this is no address.
const MAX_LENGTH: usize = 300;
/// How long the name of a machine may take to be looked up.
const LOOK_UP: Duration = Duration::from_secs(4);

/// Where to go, as typed: a number such as `82.39.133.159` or the name of a
/// machine, in small letters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    pub host: String,
    pub port: u16,
}

impl Typed {
    /// How it is written down.
    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

/// Reads what was typed: `host`, `host:port`, or a link of the games such as
/// `unreal://host:port/`. `None` for everything else; options behind a
/// question mark belong to a game and are not taken from here.
pub fn read(typed: &str) -> Option<Typed> {
    if typed.len() > MAX_LENGTH {
        return None;
    }
    let typed = typed.trim();
    let rest = match typed.split_once("://") {
        Some((kind, rest)) => {
            let word = !kind.is_empty() && kind.bytes().all(|b| b.is_ascii_alphanumeric());
            word.then(|| rest.strip_suffix('/').unwrap_or(rest))?
        }
        None => typed,
    };
    let (host, port) = match rest.split_once(':') {
        Some((host, port)) => {
            let digits = (1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit());
            let port: u16 = digits.then(|| port.parse().ok())??;
            (host, port)
        }
        None => (rest, USUAL_PORT),
    };
    let host = host.to_ascii_lowercase();
    (port != 0 && is_host(&host)).then_some(Typed { host, port })
}

/// An address of four numbers, or a name whose last part does not begin with
/// a digit: systems read things like `127.1` or `0x7f.1` as numbers.
fn is_host(host: &str) -> bool {
    if let Ok(ip) = host.parse() {
        return reachable(ip);
    }
    let part = |part: &str| {
        (1..=63).contains(&part.len())
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !part.starts_with('-')
            && !part.ends_with('-')
    };
    host.len() <= 253
        && host.split('.').all(part)
        && host
            .rsplit('.')
            .next()
            .is_some_and(|last| !last.starts_with(|c: char| c.is_ascii_digit()))
}

/// Where one machine can be: on the internet, in the same house, or this
/// one. Not everybody at once, and nothing that is no address.
pub fn reachable(ip: Ipv4Addr) -> bool {
    let first = ip.octets()[0];
    first != 0 && first < 240 && !ip.is_multicast()
}

/// Looks up where a machine is right now. The games only know the numbers of
/// four parts.
pub fn look_up(host: &str) -> Option<Ipv4Addr> {
    if let Ok(ip) = host.parse() {
        return Some(ip).filter(|ip| reachable(*ip));
    }
    let (tell, told) = mpsc::channel();
    let host = host.to_owned();
    // The system may take half a minute to give up on a name.
    std::thread::spawn(move || {
        let found = (host.as_str(), 0).to_socket_addrs().ok();
        let ip = found.into_iter().flatten().find_map(|at| match at {
            SocketAddr::V4(at) if reachable(*at.ip()) => Some(*at.ip()),
            _ => None,
        });
        let _ = tell.send(ip);
    });
    told.recv_timeout(LOOK_UP).ok().flatten()
}

/// The ports where a server that is played on `port` may answer questions,
/// the most likely first.
pub fn query_ports(protocol: Protocol, port: u16) -> Vec<u16> {
    match protocol {
        Protocol::Gamespy | Protocol::Ut2004 => vec![port.checked_add(1).unwrap_or(port)],
        Protocol::Unreal3 => {
            let next = port.checked_sub(USUAL_PORT).filter(|&next| next < 100);
            let mut ports = vec![UNREAL3_QUESTIONS + next.unwrap_or(0), UNREAL3_QUESTIONS];
            ports.dedup();
            ports
        }
        Protocol::Unreal4 => vec![port],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_as_people_write_them() {
        for (typed, host, port) in [
            ("82.39.133.159", "82.39.133.159", 7777),
            (" 82.39.133.159:7800 ", "82.39.133.159", 7800),
            ("192.168.178.20", "192.168.178.20", 7777),
            ("127.0.0.1:7777", "127.0.0.1", 7777),
            ("UT.Example.org:9000", "ut.example.org", 9000),
            ("localhost", "localhost", 7777),
            ("gaming-pc.local", "gaming-pc.local", 7777),
            ("unreal://82.39.133.159:7777/", "82.39.133.159", 7777),
            ("ut2004://1.2.3.4", "1.2.3.4", 7777),
        ] {
            let host = host.to_owned();
            assert_eq!(read(typed), Some(Typed { host, port }), "{typed}");
        }
    }

    #[test]
    fn what_is_no_address_is_refused() {
        for typed in [
            "",
            " ",
            ":7777",
            "1.2.3.4:",
            "1.2.3.4:0",
            "1.2.3.4:65536",
            "1.2.3.4:+80",
            "1.2.3.4:7777:1",
            "1.2.3",
            "127.1",
            "1.2.3.256",
            "0x7f.0x1",
            "2130706433",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "::1",
            "[::1]:7777",
            "1.2.3.4?password=x",
            "1.2.3.4:7777?listen",
            "1.2.3.4/DM-Deck16",
            "1.2.3.4 -log",
            "-log",
            "-host.org",
            "host-.org",
            "a..b",
            ".org",
            "host.",
            "a_b.org",
            "höst.de",
            "host.org\n",
            "host.org#x",
            "\"host\"",
            "://1.2.3.4",
            "a b://1.2.3.4",
            "unreal://unreal://1.2.3.4",
            "1.2.3.4//",
        ] {
            // A line end around it comes with copying and does no harm.
            if typed.trim() == "host.org" {
                assert!(read(typed).is_some());
                continue;
            }
            assert_eq!(read(typed), None, "{typed:?}");
        }
        assert_eq!(read(&"a".repeat(64)), None);
        assert_eq!(read(&format!("{}org", "abc.".repeat(80))), None);
    }

    #[test]
    fn questions_go_where_the_games_answer() {
        assert_eq!(query_ports(Protocol::Gamespy, 7777), [7778]);
        assert_eq!(query_ports(Protocol::Ut2004, 65535), [65535]);
        assert_eq!(query_ports(Protocol::Unreal3, 7777), [6500]);
        assert_eq!(query_ports(Protocol::Unreal3, 7779), [6502, 6500]);
        assert_eq!(query_ports(Protocol::Unreal3, 80), [6500]);
        assert_eq!(query_ports(Protocol::Unreal4, 7877), [7877]);
    }

    #[test]
    fn this_machine_is_found_by_its_name() {
        assert_eq!(look_up("localhost"), Some(Ipv4Addr::LOCALHOST));
        assert_eq!(look_up("10.0.0.7"), Some(Ipv4Addr::new(10, 0, 0, 7)));
        assert_eq!(look_up("224.0.0.1"), None);
    }
}
