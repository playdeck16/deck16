// SPDX-License-Identifier: GPL-3.0-only

//! Fetching from the web. Encrypted connections only, with limits on time
//! and size; the two exceptions are [`PLAIN_HOSTS`] and [`open_from_server`].
//! Says "Deck16" and its version as its name and nothing else, and to
//! Deck16's own page, which is asked every day, the name alone
//! ([`fetch_again`]).

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum WebError {
    #[error("cannot reach {host}: {message}")]
    Unreachable { host: String, message: String },
    #[error("{host} answered with status {status}")]
    Status { host: String, status: u16 },
    #[error("the answer of {host} is larger than the allowed {limit} bytes")]
    TooLarge { host: String, limit: u64 },
}

stable_codes! {
    /// Stable identifier of the failure.
    WebError {
        WebError::Unreachable { .. } => "web-unreachable",
        WebError::Status { .. } => "web-refused",
        WebError::TooLarge { .. } => "web-too-large",
    }
}

/// The host in an address, for messages.
pub(crate) fn host(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// The only hosts a file is fetched from without encryption, because they
/// offer nothing else: Sony's server for the system software of the
/// PlayStation 3. What comes from there counts only with the right size and
/// SHA-256, and it is never sent on to another address.
pub(crate) const PLAIN_HOSTS: &[&str] = &["dus01.ps3.update.playstation.net"];

fn is_plain(address: &str) -> bool {
    address.starts_with("http://") && PLAIN_HOSTS.contains(&host(address).as_str())
}

/// What Deck16 calls itself where it fetches something.
const NAME: &str = concat!("Deck16/", env!("CARGO_PKG_VERSION"));

/// What it calls itself where it asks day after day: without its version,
/// so that the question says nothing about who asks.
const NAME_ALONE: &str = "Deck16";

fn agent(timeout: Option<Duration>) -> ureq::Agent {
    agent_for(timeout, false)
}

fn agent_for(timeout: Option<Duration>, plain: bool) -> ureq::Agent {
    agent_as(NAME, timeout, plain)
}

fn agent_as(name: &str, timeout: Option<Duration>, plain: bool) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(!plain)
        .max_redirects(if plain { 0 } else { 5 })
        .http_status_as_error(false)
        .timeout_global(timeout)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .user_agent(name)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .unversioned_rustls_crypto_provider(Arc::new(
                    rustls::crypto::aws_lc_rs::default_provider(),
                ))
                .build(),
        )
        .build()
        .new_agent()
}

/// Fetches a small document.
pub fn fetch(address: &str, limit: u64) -> Result<Vec<u8>, WebError> {
    let host = host(address);
    let unreachable = |message: String| WebError::Unreachable {
        host: host.clone(),
        message,
    };
    let mut response = agent(Some(Duration::from_secs(30)))
        .get(address)
        .call()
        .map_err(|error| unreachable(error.to_string()))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(WebError::Status { host, status });
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| unreachable(error.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(WebError::TooLarge { host, limit });
    }
    Ok(bytes)
}

/// What a place answered that was asked for a document again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Again {
    /// It is the one from last time, and was not sent.
    Same,
    /// The document, and the mark the place gives it, to ask with next time.
    New {
        bytes: Vec<u8>,
        mark: Option<String>,
    },
}

/// Fetches a small document unless it is still the one with `mark`, the
/// mark its place gave it last time (the ETag). Asks once.
///
/// This is how Deck16's own page is asked, day after day, so the question
/// carries as little as a question can: the address, the name "Deck16"
/// without a version, and that mark, which the page itself made up for the
/// file and gives to everybody alike.
pub fn fetch_again(address: &str, mark: Option<&str>, limit: u64) -> Result<Again, WebError> {
    ask_again(address, mark, limit, false)
}

fn ask_again(
    address: &str,
    mark: Option<&str>,
    limit: u64,
    plain: bool,
) -> Result<Again, WebError> {
    let host = host(address);
    let unreachable = |message: String| WebError::Unreachable {
        host: host.clone(),
        message,
    };
    let mut request = agent_as(NAME_ALONE, Some(Duration::from_secs(30)), plain).get(address);
    if let Some(mark) = mark {
        request = request.header("If-None-Match", mark);
    }
    let mut response = request
        .call()
        .map_err(|error| unreachable(error.to_string()))?;
    let status = response.status().as_u16();
    if status == 304 {
        return Ok(Again::Same);
    }
    if status != 200 {
        return Err(WebError::Status { host, status });
    }
    let mark = response
        .headers()
        .get("ETag")
        .and_then(|mark| mark.to_str().ok())
        .filter(|mark| !mark.is_empty() && mark.len() <= 256)
        .map(str::to_owned);
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| unreachable(error.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(WebError::TooLarge { host, limit });
    }
    Ok(Again::New { bytes, mark })
}

/// Opens a large file from byte `from` on. The second value is false if the
/// server sends it from the beginning instead.
pub fn open(address: &str, from: u64) -> Result<(Box<dyn Read + Send>, bool), WebError> {
    let host = host(address);
    let mut request = agent_for(None, is_plain(address)).get(address);
    if from > 0 {
        request = request.header("Range", format!("bytes={from}-"));
    }
    let response = request.call().map_err(|error| WebError::Unreachable {
        host: host.clone(),
        message: error.to_string(),
    })?;
    let status = response.status().as_u16();
    let resumed = match status {
        200 => false,
        // Only if it is exactly the rest that was asked for.
        206 => response
            .headers()
            .get("Content-Range")
            .and_then(|range| range.to_str().ok())
            .is_some_and(|range| range.starts_with(&format!("bytes {from}-"))),
        _ => return Err(WebError::Status { host, status }),
    };
    if status == 206 && !resumed {
        return Err(WebError::Unreachable {
            host,
            message: "the server sent another part than asked for".to_owned(),
        });
    }
    Ok((Box::new(response.into_body().into_reader()), resumed))
}

/// Opens a file from the place a game server names for its files, and says
/// how long it is. Those places are mostly not encrypted, and the games fetch
/// from them the same way. So nothing from there is ever started or laid
/// among the files of a game; it goes where the game itself keeps what
/// servers send. Never leads into the network at home, and is not sent on.
pub(crate) fn open_from_server(address: &str) -> Result<(Box<dyn Read + Send>, u64), WebError> {
    let host = host(address);
    let unreachable = |message: String| WebError::Unreachable {
        host: host.clone(),
        message,
    };
    let response = agent_for(None, true)
        .get(address)
        .call()
        .map_err(|error| unreachable(error.to_string()))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(WebError::Status { host, status });
    }
    let length = response
        .headers()
        .get("Content-Length")
        .and_then(|length| length.to_str().ok()?.parse().ok())
        .unwrap_or(0);
    Ok((Box::new(response.into_body().into_reader()), length))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Listens on this machine for one question, answers it with `answer`
    /// and gives back the question as it came, line by line.
    fn overheard(answer: &'static str) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!(
            "http://{}/versions.signed.json",
            listener.local_addr().unwrap()
        );
        let heard = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut lines = Vec::new();
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                lines.push(line);
            }
            stream.write_all(answer.as_bytes()).unwrap();
            lines
        });
        (address, heard)
    }

    /// The lines of a question, names in small letters, in the order of the
    /// alphabet: what the other side learns, whatever the order.
    fn said(mut lines: Vec<String>) -> Vec<String> {
        let mut said: Vec<String> = lines
            .drain(1..)
            .map(|line| match line.split_once(':') {
                Some((name, value)) => format!("{}:{value}", name.to_ascii_lowercase()),
                None => line,
            })
            .collect();
        said.sort();
        said.insert(0, lines.remove(0));
        said
    }

    #[test]
    fn the_daily_question_says_the_name_of_the_program_and_nothing_of_who_asks() {
        let (address, heard) = overheard(
            "HTTP/1.1 200 OK\r\nETag: \"a1\"\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
        );
        let host = host(&address);
        let first = ask_again(&address, None, 100, true).unwrap();
        assert_eq!(
            first,
            Again::New {
                bytes: b"ok".to_vec(),
                mark: Some("\"a1\"".to_owned())
            }
        );
        assert_eq!(
            said(heard.join().unwrap()),
            [
                "GET /versions.signed.json HTTP/1.1".to_owned(),
                "accept: */*".to_owned(),
                format!("host: {host}"),
                "user-agent: Deck16".to_owned(),
            ]
        );

        // With a list at hand, the mark the page gave it comes on top, and
        // nothing else.
        let (address, heard) = overheard("HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n");
        let host = super::host(&address);
        let again = ask_again(&address, Some("\"a1\""), 100, true).unwrap();
        assert_eq!(again, Again::Same);
        assert_eq!(
            said(heard.join().unwrap()),
            [
                "GET /versions.signed.json HTTP/1.1".to_owned(),
                "accept: */*".to_owned(),
                format!("host: {host}"),
                "if-none-match: \"a1\"".to_owned(),
                "user-agent: Deck16".to_owned(),
            ]
        );
    }

    #[test]
    fn the_host_is_named_in_messages() {
        assert_eq!(host("https://example.org/a?b"), "example.org");
        assert_eq!(host("https://example.org?b"), "example.org");
    }

    #[test]
    fn unencrypted_addresses_are_refused() {
        assert!(is_plain(
            "http://dus01.ps3.update.playstation.net/update/x.PUP"
        ));
        assert!(!is_plain(
            "http://dus01.ps3.update.playstation.net.example.org/x"
        ));
        assert!(!is_plain(
            "http://example.org/dus01.ps3.update.playstation.net"
        ));
        assert!(!is_plain("https://dus01.ps3.update.playstation.net/x"));
        assert!(open("http://example.org/", 0).is_err());
        let error = fetch("http://example.org/", 10).unwrap_err();
        assert_eq!(error.code(), "web-unreachable");
    }
}
