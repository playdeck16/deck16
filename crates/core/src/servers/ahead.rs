// SPDX-License-Identifier: GPL-3.0-only

//! Fetches what a server needs before the game goes there. The game would
//! fetch the same files from the same place, but one after the other, and
//! says little about how long that takes. They go where the game itself
//! keeps what servers send, under the names it gives them there, so it finds
//! them as if it had fetched them.

use serde::Serialize;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::join::{Needs, Piece};
use crate::install::download::{read_aside, PATIENCE};
use crate::install::{epic, free_space, uz, Cancel};
use crate::play::Place;
use crate::{screen, web};

/// The last two are of Unreal II XMP: of the 121 packages one of its
/// recordings named, 50 lay in the first and 2 in the second.
const FOLDERS: [&str; 11] = [
    "System",
    "Maps",
    "Textures",
    "Sounds",
    "Music",
    "SystemLocalized",
    "StaticMeshes",
    "Animations",
    "Speech",
    "Particles",
    "Fonts",
];
const CACHE: &str = "Cache";
const AT_ONCE: usize = 4;
/// No file of a server is larger than this.
const MAX_FILE: u64 = 512 * 1024 * 1024;
/// What a packed file may be longer than the plain one, and a little more.
const SLACK: u64 = 1024 * 1024;

/// What a server needs and the game does not have.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Ahead {
    /// How many files the server names, those of the game included.
    pub all: usize,
    pub missing: Vec<Missing>,
    /// Whether the server names a place to fetch them from. Without one it
    /// sends them itself, and only to the game.
    pub can_fetch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Missing {
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

pub fn look(place: &Place, needs: &Needs) -> Ahead {
    Ahead {
        all: needs.pieces.len(),
        missing: missing(place, needs)
            .into_iter()
            .map(|piece| Missing {
                name: piece.shown().to_owned(),
                size: piece.size,
            })
            .collect(),
        can_fetch: needs.shelf.is_some(),
    }
}

/// The files that neither the game nor what it kept of other servers has.
fn missing<'a>(place: &Place, needs: &'a Needs) -> Vec<&'a Piece> {
    let mut there: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let roots = [
        Some(place.data_dir.clone()),
        Some(place.install_dir.clone()),
        place.executable.parent().map(Path::to_owned),
        place
            .executable
            .parent()
            .and_then(Path::parent)
            .map(Path::to_owned),
        // On a Mac, most of Unreal Tournament 2004 lies here.
        place
            .executable
            .parent()
            .and_then(Path::parent)
            .map(|contents| contents.join("Resources")),
    ];
    for root in roots.into_iter().flatten() {
        for folder in FOLDERS {
            for entry in fs::read_dir(root.join(folder))
                .into_iter()
                .flatten()
                .flatten()
            {
                let path = entry.path();
                if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                    there.entry(stem.to_lowercase()).or_default().push(path);
                }
            }
        }
    }
    let cache = place.data_dir.join(CACHE);
    needs
        .pieces
        .iter()
        .filter(|piece| {
            let kept = cache.join(format!("{}.uxx", piece.kept_as));
            let own = there.get(&piece.package.to_lowercase());
            !kept.is_file()
                && !own
                    .into_iter()
                    .flatten()
                    .any(|file| guid_in(file).is_some_and(|guid| guid == piece.guid))
        })
        .collect()
}

/// The number that tells versions of a package apart.
fn guid_in(file: &Path) -> Option<String> {
    let mut file = File::open(file).ok()?;
    guid(&mut file).ok().flatten()
}

fn guid(file: &mut (impl Read + Seek)) -> io::Result<Option<String>> {
    let mut head = [0; 52];
    file.read_exact(&mut head)?;
    let number =
        |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    if number(0) != 0x9e2a_83c1 {
        return Ok(None);
    }
    let mut own = [0; 16];
    if number(4) & 0xffff >= 68 {
        own.copy_from_slice(&head[36..]);
    } else {
        // The oldest packages list all their versions, the present one last.
        let (count, at) = (u64::from(number(36)), u64::from(number(40)));
        if count == 0 {
            return Ok(None);
        }
        file.seek(SeekFrom::Start(at + (count - 1) * 16))?;
        file.read_exact(&mut own)?;
    }
    Ok(Some(
        own.chunks_exact(4)
            .map(|four| {
                format!(
                    "{:08X}",
                    u32::from_le_bytes([four[0], four[1], four[2], four[3]])
                )
            })
            .collect(),
    ))
}

/// Fetches what is missing and returns how many files did not come. The game
/// gets those from the server itself.
pub fn fetch(
    place: &Place,
    needs: &Needs,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> io::Result<usize> {
    let missing = missing(place, needs);
    let Some((shelf, ending)) = &needs.shelf else {
        return Ok(missing.len());
    };
    if missing.is_empty() {
        return Ok(0);
    }
    if !is_out_there(shelf) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the server names no place on the web",
        ));
    }
    let cache = place.data_dir.join(CACHE);
    fs::create_dir_all(&cache)?;
    // The sizes are only what somebody said.
    let total = missing
        .iter()
        .fold(0u64, |sum, piece| sum.saturating_add(piece.size));
    let room = total.saturating_add(total / 4 + 256 * 1024 * 1024);
    if free_space(&cache).is_some_and(|free| free < room) {
        return Err(io::ErrorKind::StorageFull.into());
    }
    // How far each file is, in bytes of the plain one.
    let done: Vec<AtomicU64> = missing.iter().map(|_| AtomicU64::new(0)).collect();
    let (next, over) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let failed = AtomicUsize::new(0);
    let list = Mutex::new(());
    let mut far = 0;
    std::thread::scope(|scope| {
        let work = || {
            while !cancel.is_set() {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(piece) = missing.get(at) else { break };
                // Such places are often small; a second try mostly helps.
                // Not where the place said that it has no such file.
                let again = |error: io::Error| match error.kind() {
                    io::ErrorKind::NotFound => Err(error),
                    _ if cancel.is_set() => Err(error),
                    _ => one(shelf, ending, piece, cancel, &done[at]),
                };
                let bytes = one(shelf, ending, piece, cancel, &done[at]).or_else(again);
                let came = bytes.and_then(|(bytes, name)| {
                    let _alone = list.lock().unwrap_or_else(|e| e.into_inner());
                    keep(&cache, piece, &name, &bytes)
                });
                if came.is_err() {
                    failed.fetch_add(1, Ordering::Relaxed);
                }
                // What does not come is no longer waited for either.
                done[at].store(piece.size, Ordering::Relaxed);
            }
            over.fetch_add(1, Ordering::Release);
        };
        for _ in 0..AT_ONCE {
            scope.spawn(work);
        }
        while over.load(Ordering::Acquire) < AT_ONCE {
            // A second try begins at nothing; the bar does not go back for it.
            far = far.max(done.iter().map(|one| one.load(Ordering::Relaxed)).sum());
            tell(Progress { done: far, total });
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    Ok(failed.into_inner())
}

/// Whether an address leads out into the web and not to a machine at home.
fn is_out_there(address: &str) -> bool {
    let host = web::host(address);
    // Whoever puts a name before the host means no good.
    if host.contains('@') {
        return false;
    }
    let port = if host.contains(':') { "" } else { ":80" };
    let Ok(found) = format!("{host}{port}").to_socket_addrs() else {
        return false;
    };
    let mut found = found.peekable();
    found.peek().is_some()
        && found.all(|address| match address.ip() {
            IpAddr::V4(ip) => super::acceptable(ip, false),
            // Only the part of the addresses that is given out for the web.
            IpAddr::V6(ip) => ip.segments()[0] & 0xe000 == 0x2000,
        })
}

/// Fetches one file, under the first of its names the place has it by, and
/// answers with that name as well. If the place has it under none of them,
/// or only in another version, the failure says so by its kind.
fn one(
    shelf: &str,
    ending: &str,
    piece: &Piece,
    cancel: &Cancel,
    done: &AtomicU64,
) -> io::Result<(Vec<u8>, String)> {
    let mut nowhere = None;
    for name in piece.names() {
        match one_named(shelf, ending, piece, &name, cancel, done) {
            Ok(bytes) => return Ok((bytes, name)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => nowhere = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(nowhere.unwrap_or_else(|| io::ErrorKind::NotFound.into()))
}

fn one_named(
    shelf: &str,
    ending: &str,
    piece: &Piece,
    name: &str,
    cancel: &Cancel,
    done: &AtomicU64,
) -> io::Result<Vec<u8>> {
    let refused = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why.to_owned());
    if piece.size == 0 || piece.size > MAX_FILE {
        return Err(refused("no size to believe"));
    }
    let address = format!("{shelf}{}{ending}", in_address(name));
    let (from, length) = web::open_from_server(&address).map_err(|error| match error {
        web::WebError::Status { status: 404, .. } => io::Error::new(io::ErrorKind::NotFound, error),
        error => io::Error::other(error),
    })?;
    let limit = piece.size + piece.size / 4 + SLACK;
    let mut bytes = Vec::new();
    let chunks = read_aside(from);
    let mut last = Instant::now();
    loop {
        if cancel.is_set() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        match chunks.recv_timeout(Duration::from_millis(250)) {
            Ok(chunk) => bytes.extend_from_slice(&chunk?),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) if last.elapsed() < PATIENCE => continue,
            Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
        }
        last = Instant::now();
        if bytes.len() as u64 > limit {
            return Err(refused("larger than announced"));
        }
        let of = if length > 0 { length } else { piece.size };
        let so_far = (bytes.len() as u64).min(of);
        done.store(piece.size * so_far / of, Ordering::Relaxed);
    }
    bytes = match ending {
        ".uz" => uz::unpack(&bytes).map_err(refused)?,
        ".uz2" => epic::unpack(&bytes, piece.size).ok_or_else(|| refused("damaged"))?,
        _ => bytes,
    };
    let own = guid(&mut io::Cursor::new(&bytes)).ok().flatten();
    if bytes.len() as u64 != piece.size || own.as_ref() != Some(&piece.guid) {
        // Another version under the same name: the one asked for is not there.
        let other = "another file than the server has";
        return Err(io::Error::new(io::ErrorKind::NotFound, other));
    }
    Ok(bytes)
}

/// Lays a file where the game looks for it, and writes down its name.
fn keep(cache: &Path, piece: &Piece, name: &str, bytes: &[u8]) -> io::Result<()> {
    screen::replace(&cache.join(format!("{}.uxx", piece.kept_as)), bytes)?;
    let list = cache.join("cache.ini");
    let (text, encoding) = if list.is_file() {
        screen::read(&list)?
    } else {
        (String::new(), screen::Encoding::Bytes)
    };
    let text = crate::style::with_added(&text, CACHE, &piece.kept_as, name);
    screen::write_as_is(&list, &text, encoding)
}

/// A file name as a part of an address.
fn in_address(name: &str) -> String {
    name.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID: &str = "46A54E61447D24626E236AAF3C7A7287";

    fn package(version: u32) -> Vec<u8> {
        let mut bytes = 0x9e2a_83c1_u32.to_le_bytes().to_vec();
        bytes.extend(version.to_le_bytes());
        bytes.extend([0; 28]);
        let own = [0x46A5_4E61_u32, 0x447D_2462, 0x6E23_6AAF, 0x3C7A_7287];
        let own = own.iter().flat_map(|four| four.to_le_bytes());
        if version < 68 {
            bytes.extend(2_u32.to_le_bytes());
            bytes.extend(60_u32.to_le_bytes());
            bytes.extend([7; 32]);
        }
        bytes.extend(own);
        bytes
    }

    fn piece(package: &str) -> Piece {
        Piece {
            guid: GUID.to_owned(),
            kept_as: GUID.to_owned(),
            package: package.to_owned(),
            file: format!("{package}.u"),
            size: 52,
        }
    }

    fn place(root: &Path) -> Place {
        fs::create_dir_all(root.join("System")).unwrap();
        Place {
            install_dir: root.to_owned(),
            data_dir: root.to_owned(),
            executable: root.join("System/UnrealTournament"),
            settings: None,
        }
    }

    #[test]
    fn versions_are_told_apart() {
        for version in [61, 69] {
            let read = guid(&mut io::Cursor::new(package(version))).unwrap();
            assert_eq!(read.as_deref(), Some(GUID), "{version}");
        }
        assert_eq!(guid(&mut io::Cursor::new([1; 60])).unwrap(), None);
    }

    #[test]
    fn what_is_there_is_not_missing() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let needs = Needs {
            pieces: vec![piece("BP1H262")],
            shelf: None,
        };
        assert_eq!(look(&place, &needs).missing.len(), 1);
        // Another version under the same name does not count.
        let file = dir.path().join("System/bp1h262.u");
        fs::write(&file, [&package(69)[..36], &[1; 16]].concat()).unwrap();
        assert_eq!(look(&place, &needs).missing.len(), 1);
        fs::write(&file, package(69)).unwrap();
        assert_eq!(look(&place, &needs).missing.len(), 0);
        fs::remove_file(&file).unwrap();
        let cache = dir.path().join(CACHE);
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("cache.ini"), "[Cache]\nABC=Other.u\n").unwrap();
        keep(&cache, &needs.pieces[0], "BP1H262.u", &package(69)).unwrap();
        assert_eq!(look(&place, &needs).missing.len(), 0);
        let list = fs::read_to_string(cache.join("cache.ini")).unwrap();
        assert!(
            list.contains("ABC=Other.u") && list.contains(&format!("{GUID}=BP1H262.u")),
            "{list}"
        );
    }

    /// A place on this machine that answers one question after the other:
    /// with a file, or that it has none. Gives back what it was asked for.
    fn shelf(answers: Vec<Option<Vec<u8>>>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        let heard = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                asked.push(first.split(' ').nth(1).unwrap_or_default().to_owned());
                while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
                let (status, body) = match answer {
                    Some(body) => ("200 OK", body),
                    None => ("404 Not Found", Vec::new()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&body).unwrap();
            }
            asked
        });
        (address, heard)
    }

    #[test]
    fn a_file_is_asked_for_under_each_name_it_may_have() {
        let (cancel, done) = (Cancel::default(), AtomicU64::new(0));
        // One a recording names as the game kept it: the place has no map
        // of that name, but the package.
        let kept = Piece {
            file: format!("{GUID}.uxx"),
            ..piece("BP1H262")
        };
        let (address, heard) = shelf(vec![None, Some(package(69))]);
        let (bytes, name) = one(&address, "", &kept, &cancel, &done).unwrap();
        assert_eq!((bytes, name.as_str()), (package(69), "BP1H262.u"));
        assert_eq!(heard.join().unwrap(), ["/BP1H262.unr", "/BP1H262.u"]);
        // It is written down under the name it was found by.
        let dir = tempfile::tempdir().unwrap();
        keep(dir.path(), &kept, &name, &package(69)).unwrap();
        let list = fs::read_to_string(dir.path().join("cache.ini")).unwrap();
        assert!(list.contains(&format!("{GUID}=BP1H262.u")), "{list}");

        // Another version under the name is not the file: that is said the
        // way a place says that it has none, and asked only once.
        let other = [&package(69)[..36], &[1; 16]].concat();
        let (address, heard) = shelf(vec![Some(other)]);
        let failed = one(&address, "", &piece("BP1H262"), &cancel, &done).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::NotFound);
        assert_eq!(heard.join().unwrap(), ["/BP1H262.u"]);
        let (address, heard) = shelf(vec![None]);
        let failed = one(&address, "", &piece("BP1H262"), &cancel, &done).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::NotFound);
        assert_eq!(heard.join().unwrap(), ["/BP1H262.u"]);
    }

    #[test]
    fn nothing_leads_into_the_network_at_home() {
        for bad in [
            "http://127.0.0.1/",
            "http://192.168.1.1/a/",
            "http://10.0.0.1:8080/",
            "http://localhost/",
            "http://[::1]/",
            "http://1.1.1.1@192.168.1.1/",
        ] {
            assert!(!is_out_there(bad), "{bad}");
        }
        assert!(is_out_there("http://1.1.1.1/"));
        assert_eq!(in_address("DM-Deck16][ a.unr"), "DM-Deck16%5D%5B%20a.unr");
    }

    /// Fetches everything of a real server into a folder of its own:
    /// DECK16_ID=ut2004 DECK16_SERVER=ip:port DECK16_GAME=folder cargo test fetches_for_real -- --ignored --nocapture
    #[test]
    #[ignore = "needs a real server"]
    fn fetches_for_real() {
        let address = std::env::var("DECK16_SERVER").unwrap().parse().unwrap();
        let game = std::env::var("DECK16_GAME").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let into = std::env::var("DECK16_INTO").map_or(dir.path().to_owned(), PathBuf::from);
        let place = Place {
            install_dir: PathBuf::from(&game),
            executable: Path::new(&game).join("program"),
            ..place(&into)
        };
        let needs = super::super::join::ask(&std::env::var("DECK16_ID").unwrap(), address).unwrap();
        let most: u64 = std::env::var("DECK16_MOST").map_or(u64::MAX, |most| most.parse().unwrap());
        let needs = Needs {
            pieces: needs
                .pieces
                .into_iter()
                .filter(|piece| piece.size < most)
                .collect(),
            ..needs
        };
        let before = look(&place, &needs);
        let size: u64 = before.missing.iter().map(|one| one.size).sum();
        println!(
            "{} of {} missing, {size} bytes, {:?}",
            before.missing.len(),
            before.all,
            needs.shelf
        );
        let began = std::time::Instant::now();
        let mut last = Progress::default();
        let failed = fetch(&place, &needs, &Cancel::default(), &mut |now| {
            assert!(now.done >= last.done && now.done <= now.total);
            last = now;
        });
        println!("{failed:?} failed, {:?}, last {last:?}", began.elapsed());
        println!("left: {:?}", look(&place, &needs).missing);
    }
}
