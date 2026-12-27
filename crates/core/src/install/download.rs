// SPDX-License-Identifier: GPL-3.0-only

//! Large downloads: they go on where they stopped, can be cancelled at any
//! moment, and count only once the checksum of the whole file is right.

use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use super::{Cancel, InstallError};
use crate::web;

/// Without any data for this long, a connection counts as dead.
pub(crate) const PATIENCE: Duration = Duration::from_secs(40);
/// Attempts without any progress before giving up on an address.
const ATTEMPTS: u32 = 4;
/// Less than this within [`PATIENCE`] counts as a connection that hardly
/// moves. archive.org at times hands out a server like that, and asking again
/// leads to another one. What is already there is kept.
const ENOUGH: u64 = 512 * 1024;
const CHUNK: usize = 128 * 1024;

/// A file to fetch and what it must be.
pub struct Wanted<'a> {
    pub size: u64,
    pub sha256: &'a str,
    /// Where it can be had, best first.
    pub urls: Vec<&'a str>,
}

/// What a download is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Loading,
    Checking,
}

/// Opens an address from a byte on and returns what comes and whether it
/// starts there (and not at the beginning).
pub type Open<'a> = &'a dyn Fn(&str, u64) -> Result<(Box<dyn Read + Send>, bool), web::WebError>;

fn write_error(path: &Path) -> impl Fn(io::Error) -> InstallError + '_ {
    move |source| InstallError::Write {
        path: path.to_owned(),
        source,
    }
}

/// Returns the path of the finished, checked file in `directory`.
pub fn download(
    wanted: &Wanted,
    directory: &Path,
    cancel: &Cancel,
    open: Open,
    progress: &mut dyn FnMut(Stage, u64),
) -> Result<PathBuf, InstallError> {
    fs::create_dir_all(directory).map_err(write_error(directory))?;
    let done = directory.join(wanted.sha256);
    if fs::metadata(&done).is_ok_and(|file| file.len() == wanted.size) {
        // Checked again: anything can have happened to it since.
        if is_right(&done, wanted, cancel, progress)? {
            return Ok(done);
        }
        let _ = fs::remove_file(&done);
    }
    let part = directory.join(format!("{}.part", wanted.sha256));
    // The user has this file already and said where. It is checked like one
    // that was fetched, and theirs stays as it is.
    if let Some(own) = crate::known::own_copy(directory, wanted.sha256, wanted.size) {
        if fs::copy(&own, &part).is_ok() && is_right(&part, wanted, cancel, progress)? {
            crate::patient::rename(&part, &done).map_err(write_error(&done))?;
            return Ok(done);
        }
        let _ = fs::remove_file(&part);
    }
    let mut problem = None;
    for url in &wanted.urls {
        match load(url, &part, wanted.size, cancel, open, progress) {
            Ok(()) => {
                if is_right(&part, wanted, cancel, progress)? {
                    crate::patient::rename(&part, &done).map_err(write_error(&done))?;
                    return Ok(done);
                }
                // Something else than announced. Start afresh elsewhere.
                let _ = fs::remove_file(&part);
                problem = Some(InstallError::WrongFile(web::host(url)));
            }
            Err(InstallError::Web(error)) => problem = Some(InstallError::Web(error)),
            Err(other) => return Err(other),
        }
    }
    Err(problem.unwrap_or(InstallError::NoSource))
}

fn load(
    url: &str,
    part: &Path,
    size: u64,
    cancel: &Cancel,
    open: Open,
    progress: &mut dyn FnMut(Stage, u64),
) -> Result<(), InstallError> {
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(part)
        .map_err(write_error(part))?;
    let mut attempts = 0;
    loop {
        let mut have = file.seek(SeekFrom::End(0)).map_err(write_error(part))?;
        if have > size {
            file.set_len(0).map_err(write_error(part))?;
            have = file.seek(SeekFrom::Start(0)).map_err(write_error(part))?;
        }
        progress(Stage::Loading, have);
        if have == size {
            return Ok(());
        }
        let before = have;
        let error = match open(url, have) {
            Ok((source, from_there)) => {
                if !from_there {
                    file.set_len(0).map_err(write_error(part))?;
                    have = file.seek(SeekFrom::Start(0)).map_err(write_error(part))?;
                }
                let chunks = read_aside(source);
                match receive(&chunks, &mut file, part, &mut have, size, cancel, progress)? {
                    None if have == size => return Ok(()),
                    problem => web::WebError::Unreachable {
                        host: web::host(url),
                        message: problem.unwrap_or_else(|| "the connection ended early".into()),
                    },
                }
            }
            // A clear no does not change by asking again.
            Err(error @ web::WebError::Status { .. }) => return Err(error.into()),
            Err(error) => error,
        };
        attempts = if have > before { 1 } else { attempts + 1 };
        if attempts >= ATTEMPTS {
            return Err(error.into());
        }
        pause(Duration::from_secs(1 << attempts), cancel)?;
    }
}

fn pause(time: Duration, cancel: &Cancel) -> Result<(), InstallError> {
    let end = Instant::now() + time;
    while Instant::now() < end {
        cancel.check()?;
        std::thread::sleep(Duration::from_millis(100).min(time));
    }
    Ok(())
}

/// Reads in a thread of its own, so that a connection that hangs neither
/// blocks cancelling nor goes unnoticed. The thread ends with its receiver.
pub(crate) fn read_aside(mut source: Box<dyn Read + Send>) -> Receiver<io::Result<Vec<u8>>> {
    let (sender, receiver) = sync_channel(16);
    std::thread::spawn(move || loop {
        let mut chunk = vec![0; CHUNK];
        let result = match source.read(&mut chunk) {
            Ok(0) => return,
            Ok(length) => {
                chunk.truncate(length);
                Ok(chunk)
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => Err(error),
        };
        let failed = result.is_err();
        if sender.send(result).is_err() || failed {
            return;
        }
    });
    receiver
}

/// Writes down what comes. Returns why it stopped, if not at the end.
fn receive(
    chunks: &Receiver<io::Result<Vec<u8>>>,
    file: &mut File,
    part: &Path,
    have: &mut u64,
    size: u64,
    cancel: &Cancel,
    progress: &mut dyn FnMut(Stage, u64),
) -> Result<Option<String>, InstallError> {
    let mut last = Instant::now();
    let mut pace = Pace {
        since: last,
        from: *have,
    };
    loop {
        cancel.check()?;
        if pace.too_slow(Instant::now(), *have) {
            return Ok(Some("hardly anything arrives any more".to_owned()));
        }
        match chunks.recv_timeout(Duration::from_millis(250)) {
            Ok(Ok(chunk)) => {
                last = Instant::now();
                // More than announced: let the checksum sort it out.
                let room = usize::try_from(size - *have).unwrap_or(usize::MAX);
                let chunk = &chunk[..chunk.len().min(room)];
                file.write_all(chunk).map_err(write_error(part))?;
                *have += chunk.len() as u64;
                progress(Stage::Loading, *have);
                if *have == size {
                    return Ok(None);
                }
            }
            Ok(Err(error)) => return Ok(Some(error.to_string())),
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
            Err(RecvTimeoutError::Timeout) if last.elapsed() > PATIENCE => {
                return Ok(Some("nothing arrives any more".to_owned()));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// How much has arrived since when.
struct Pace {
    since: Instant,
    from: u64,
}

impl Pace {
    /// Judges each stretch of [`PATIENCE`] on its own, so that a good start
    /// does not excuse a connection that dries up.
    fn too_slow(&mut self, now: Instant, have: u64) -> bool {
        if now.duration_since(self.since) < PATIENCE {
            return false;
        }
        let slow = have - self.from < ENOUGH;
        *self = Self {
            since: now,
            from: have,
        };
        slow
    }
}

/// Whether a file is exactly the wanted one.
pub(super) fn is_right(
    path: &Path,
    wanted: &Wanted,
    cancel: &Cancel,
    progress: &mut dyn FnMut(Stage, u64),
) -> Result<bool, InstallError> {
    let mut file = File::open(path).map_err(write_error(path))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    let mut done = 0;
    loop {
        cancel.check()?;
        let length = file.read(&mut buffer).map_err(write_error(path))?;
        if length == 0 {
            break;
        }
        hasher.update(&buffer[..length]);
        done += length as u64;
        progress(Stage::Checking, done);
    }
    Ok(done == wanted.size && crate::extract::hex(&hasher.finalize()) == wanted.sha256)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::Cursor;

    const TEXT: &[u8] = b"Unreal Tournament, the whole disc";

    fn wanted(sha256: &str) -> Wanted<'_> {
        Wanted {
            size: TEXT.len() as u64,
            sha256,
            urls: vec!["https://one.example/x", "https://two.example/x"],
        }
    }

    fn sum() -> String {
        crate::extract::hex(&Sha256::digest(TEXT))
    }

    #[test]
    fn a_connection_that_dries_up_is_noticed() {
        let start = Instant::now();
        let mut pace = Pace {
            since: start,
            from: 100,
        };
        assert!(!pace.too_slow(start + PATIENCE / 2, 100));
        assert!(!pace.too_slow(start + PATIENCE, 100 + ENOUGH));
        assert!(!pace.too_slow(start + PATIENCE * 3 / 2, 100 + ENOUGH));
        assert!(pace.too_slow(start + PATIENCE * 2, 99 + 2 * ENOUGH));
    }

    #[test]
    fn a_broken_connection_goes_on_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let asked = RefCell::new(Vec::new());
        let open = |_: &str, from: u64| {
            asked.borrow_mut().push(from);
            let from = from as usize;
            // Ten bytes at a time, then the line is cut.
            let end = (from + 10).min(TEXT.len());
            let reader: Box<dyn Read + Send> = Box::new(Cursor::new(&TEXT[from..end]));
            Ok((reader, true))
        };
        let sum = sum();
        let path = download(
            &wanted(&sum),
            dir.path(),
            &Cancel::default(),
            &open,
            &mut |_, _| {},
        );
        assert_eq!(fs::read(path.unwrap()).unwrap(), TEXT);
        assert_eq!(asked.into_inner(), [0, 10, 20, 30]);
        // The finished file is used again without any connection.
        let never = |_: &str, _: u64| panic!("must not connect");
        download(
            &wanted(&sum),
            dir.path(),
            &Cancel::default(),
            &never,
            &mut |_, _| {},
        )
        .unwrap();
    }

    #[test]
    fn a_server_that_cannot_resume_starts_afresh() {
        let dir = tempfile::tempdir().unwrap();
        let sum = sum();
        fs::write(dir.path().join(format!("{sum}.part")), b"Unreal").unwrap();
        let open = |_: &str, _: u64| {
            let reader: Box<dyn Read + Send> = Box::new(Cursor::new(TEXT));
            Ok((reader, false))
        };
        let path = download(
            &wanted(&sum),
            dir.path(),
            &Cancel::default(),
            &open,
            &mut |_, _| {},
        );
        assert_eq!(fs::read(path.unwrap()).unwrap(), TEXT);
    }

    #[test]
    fn a_copy_the_user_has_is_used_and_checked_like_any_other() {
        let dir = tempfile::tempdir().unwrap();
        let downloads = dir.path().join("data").join("downloads");
        let own = dir.path().join("their disc.iso");
        fs::write(&own, TEXT).unwrap();
        let sum = sum();
        crate::known::remember(downloads.parent().unwrap(), &[(sum.clone(), own.clone())]).unwrap();
        let nothing = |_: &str, _: u64| -> Result<(Box<dyn Read + Send>, bool), web::WebError> {
            panic!("nothing has to be fetched")
        };
        let cancel = Cancel::default();
        let path = download(&wanted(&sum), &downloads, &cancel, &nothing, &mut |_, _| {});
        assert_eq!(fs::read(path.unwrap()).unwrap(), TEXT);
        assert_eq!(fs::read(&own).unwrap(), TEXT);

        // Changed since: the same size, but no longer that file.
        fs::remove_dir_all(&downloads).unwrap();
        let mut changed = TEXT.to_vec();
        changed[0] = b'X';
        fs::write(&own, &changed).unwrap();
        let asked = RefCell::new(0);
        let open = |_: &str, _: u64| {
            *asked.borrow_mut() += 1;
            let reader: Box<dyn Read + Send> = Box::new(Cursor::new(TEXT.to_vec()));
            Ok((reader, false))
        };
        let path = download(&wanted(&sum), &downloads, &cancel, &open, &mut |_, _| {});
        assert_eq!(fs::read(path.unwrap()).unwrap(), TEXT);
        assert_eq!(*asked.borrow(), 1);
        assert_eq!(fs::read(&own).unwrap(), changed);
    }

    #[test]
    fn a_wrong_file_is_never_kept() {
        let dir = tempfile::tempdir().unwrap();
        let open = |url: &str, _: u64| {
            let mut text = TEXT.to_vec();
            if url.contains("one") {
                text[3] = b'X';
            }
            let reader: Box<dyn Read + Send> = Box::new(Cursor::new(text));
            Ok((reader, true))
        };
        // The second address has the right one.
        let sum = sum();
        download(
            &wanted(&sum),
            dir.path(),
            &Cancel::default(),
            &open,
            &mut |_, _| {},
        )
        .unwrap();

        let dir = tempfile::tempdir().unwrap();
        let other = "0".repeat(64);
        let error = download(
            &wanted(&other),
            dir.path(),
            &Cancel::default(),
            &open,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(error.code(), "download-damaged");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn cancelling_keeps_what_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = Cancel::default();
        let open = |_: &str, _: u64| {
            let reader: Box<dyn Read + Send> = Box::new(Cursor::new(&TEXT[..10]));
            Ok((reader, true))
        };
        let sum = sum();
        let error = download(&wanted(&sum), dir.path(), &cancel, &open, &mut |_, done| {
            if done == 10 {
                cancel.now();
            }
        })
        .unwrap_err();
        assert_eq!(error.code(), "install-cancelled");
        let part = dir.path().join(format!("{sum}.part"));
        assert_eq!(fs::read(part).unwrap(), &TEXT[..10]);
    }

    #[test]
    fn a_refusal_is_not_repeated() {
        let dir = tempfile::tempdir().unwrap();
        let asked = RefCell::new(0);
        let open = |_: &str, _: u64| {
            *asked.borrow_mut() += 1;
            Err(web::WebError::Status {
                host: "x".into(),
                status: 404,
            })
        };
        let error = download(
            &wanted(&sum()),
            dir.path(),
            &Cancel::default(),
            &open,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(error.code(), "web-refused");
        assert_eq!(asked.into_inner(), 2);
    }
}
