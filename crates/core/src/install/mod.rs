// SPDX-License-Identifier: GPL-3.0-only

//! Installing a game: fetch the patch and the original disc, check both,
//! unpack them and put everything in its place.
//!
//! Every file comes from an address in the signed catalog and counts only
//! with the right checksum. Until the last step everything happens next to
//! the final places, under names of our own; the last step only renames.
//! Nothing that is already there is ever changed or replaced, so a failed
//! or cancelled installation leaves the machine as it was, except for the
//! downloads, which are used again next time.
//!
//! So far this works on macOS. The other systems get their own last steps.

pub mod download;
#[cfg(target_os = "macos")]
mod macos;
pub mod uz;

use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::catalog::{Catalog, DataRole, Game};
use crate::extract::ExtractError;
use crate::play::{self, Installed, Place};
use crate::web::{self, WebError};
use download::{Stage, Wanted};

/// Whether Deck16 can install games on this system.
pub const POSSIBLE: bool = cfg!(target_os = "macos");

/// Directory of the downloads inside the Deck16 data directory.
pub const DOWNLOADS_DIR_NAME: &str = "downloads";

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("{0} cannot be installed on this system yet")]
    NotPossible(String),
    #[error("{0} is already on this machine")]
    AlreadyThere(String),
    #[error("{0} is in the way; nothing is overwritten")]
    InTheWay(PathBuf),
    #[error("{needed} bytes are needed on the disk, {free} are free")]
    NoSpace { needed: u64, free: u64 },
    #[error("none of the places for the game can be written to")]
    NoPlace,
    #[error("the installation was cancelled")]
    Cancelled,
    #[error("there is no address to get the file from")]
    NoSource,
    #[error("{0} sent something else than the expected file")]
    WrongFile(String),
    #[error("the disk image cannot be used: {0}")]
    BadImage(String),
    #[error("the signature of the program is not the expected one: {0}")]
    WrongSignature(String),
    #[error("the map {0} cannot be unpacked: {1}")]
    BadMap(String, &'static str),
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Extract(#[from] ExtractError),
    #[error(transparent)]
    Web(#[from] WebError),
}

impl InstallError {
    /// Every code this type can report by itself; the ones of
    /// [`ExtractError`] and [`WebError`] come on top.
    pub const CODES: &'static [&'static str] = &[
        "install-not-possible",
        "already-installed",
        "install-in-the-way",
        "not-enough-space",
        "no-install-place",
        "install-cancelled",
        "no-download-source",
        "download-damaged",
        "disk-image-unusable",
        "wrong-program-signature",
        "map-damaged",
        "install-not-written",
    ];

    /// Stable identifier of the failure.
    pub fn code(&self) -> &'static str {
        match self {
            InstallError::NotPossible(_) => "install-not-possible",
            InstallError::AlreadyThere(_) => "already-installed",
            InstallError::InTheWay(_) => "install-in-the-way",
            InstallError::NoSpace { .. } => "not-enough-space",
            InstallError::NoPlace => "no-install-place",
            InstallError::Cancelled => "install-cancelled",
            InstallError::NoSource => "no-download-source",
            InstallError::WrongFile(_) => "download-damaged",
            InstallError::BadImage(_) => "disk-image-unusable",
            InstallError::WrongSignature(_) => "wrong-program-signature",
            InstallError::BadMap(..) => "map-damaged",
            InstallError::Write { .. } => "install-not-written",
            InstallError::Extract(error) => error.code(),
            InstallError::Web(error) => error.code(),
        }
    }
}

/// Stops an installation from another thread.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn now(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub(crate) fn check(&self) -> Result<(), InstallError> {
        if self.0.load(Ordering::Relaxed) {
            Err(InstallError::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Step {
    /// The patch, which on macOS is the whole program.
    LoadPatch,
    /// The original disc with maps, music, sounds and textures.
    LoadData,
    Check,
    Unpack,
    /// The maps are compressed on the disc.
    Maps,
    Finish,
}

/// How far an installation is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub step: Step,
    pub done: u64,
    /// 0 if it cannot be told.
    pub total: u64,
    /// Out of 1000, over all steps.
    pub overall: u32,
}

/// What an installation would fetch, for the question before it starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
    pub game: String,
    pub files: Vec<PlannedFile>,
    /// Bytes still to be fetched.
    pub download: u64,
    /// Bytes that have to be free on the disk.
    pub space: u64,
    pub terms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlannedFile {
    pub name: String,
    /// The host it comes from.
    pub from: String,
    pub size: u64,
}

/// Everything from the catalog one installation needs.
struct Job<'a> {
    game: &'a Game,
    place: Place,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    signature: &'a crate::catalog::CodeSignature,
    patch: Wanted<'a>,
    patch_name: &'a str,
    /// Missing if the maps are there already.
    data: Option<(&'a str, Wanted<'a>)>,
}

/// Unpacked, the files of the disc and the program take about this much
/// more than they do packed.
const GROWTH: f64 = 1.6;

fn job<'a>(catalog: &'a Catalog, id: &str) -> Result<Job<'a>, InstallError> {
    let not_possible = || InstallError::NotPossible(id.to_owned());
    if !POSSIBLE {
        return Err(not_possible());
    }
    if play::find(catalog, id).is_some() {
        return Err(InstallError::AlreadyThere(id.to_owned()));
    }
    let game = catalog.game(id).ok_or_else(not_possible)?;
    let build = game
        .recommended()
        .and_then(|version| {
            version.build_for(
                crate::platform::Os::current(),
                crate::platform::Arch::current(),
            )
        })
        .ok_or_else(not_possible)?
        .build;
    let signature = build.code_signature.as_ref().ok_or_else(not_possible)?;
    let place = play::places(
        game,
        crate::platform::Os::current(),
        crate::platform::Arch::current(),
        &play::environment,
    )
    .into_iter()
    .find(|place| can_write_in(&place.install_dir))
    .ok_or(InstallError::NoPlace)?;
    let data = game
        .data
        .iter()
        .find(|data| data.role == DataRole::Base)
        .ok_or_else(not_possible)?;
    if data.sources.is_empty() {
        return Err(InstallError::NoSource);
    }
    Ok(Job {
        game,
        signature,
        patch: Wanted {
            size: build.file.size,
            sha256: &build.file.sha256,
            urls: vec![&build.file.url],
        },
        patch_name: &build.file.name,
        data: (!play::has_maps(&place)).then(|| {
            (
                data.name.as_str(),
                Wanted {
                    size: data.file.size,
                    sha256: &data.file.sha256,
                    urls: data.sources.iter().map(|s| s.url.as_str()).collect(),
                },
            )
        }),
        place,
    })
}

/// Whether something can be put into a directory, which may still have to
/// be made. Tried out, because rights have many sources.
fn can_write_in(directory: &Path) -> bool {
    let test = directory.join(format!(".deck16-test-{}", std::process::id()));
    let possible = fs::create_dir_all(directory).is_ok() && fs::create_dir(&test).is_ok();
    let _ = fs::remove_dir(&test);
    possible
}

/// How much of a download is there already.
fn already_there(downloads: &Path, wanted: &Wanted) -> u64 {
    let length = |name: String| fs::metadata(downloads.join(name)).map_or(0, |file| file.len());
    length(wanted.sha256.to_owned())
        .max(length(format!("{}.part", wanted.sha256)))
        .min(wanted.size)
}

fn plan_for(job: &Job, downloads: &Path) -> Plan {
    let mut plan = Plan {
        game: job.game.id.clone(),
        files: Vec::new(),
        download: 0,
        space: 0,
        terms: job.game.terms.name.clone(),
    };
    for (name, wanted) in
        std::iter::once((job.patch_name, &job.patch)).chain(job.data.iter().map(|(n, w)| (*n, w)))
    {
        let left = wanted.size - already_there(downloads, wanted);
        plan.download += left;
        plan.space += left + (wanted.size as f64 * GROWTH) as u64;
        plan.files.push(PlannedFile {
            name: name.to_owned(),
            from: web::host(wanted.urls[0]),
            size: wanted.size,
        });
    }
    plan
}

/// What installing a game would mean. Nothing is fetched yet.
pub fn plan(catalog: &Catalog, game: &str, data_directory: &Path) -> Result<Plan, InstallError> {
    let job = job(catalog, game)?;
    Ok(plan_for(&job, &data_directory.join(DOWNLOADS_DIR_NAME)))
}

/// Keeps the parts of the progress in one line from 0 to 1000.
struct Reporter<'a> {
    tell: &'a mut dyn FnMut(Progress),
    /// Where the current step starts and how much of the whole it is.
    start: f64,
    share: f64,
    last: u32,
}

impl Reporter<'_> {
    /// Begins a step that makes up `share` of the whole.
    fn next(&mut self, share: f64) {
        self.start += self.share;
        self.share = share;
    }

    fn at(&mut self, step: Step, done: u64, total: u64) {
        let part = if total == 0 {
            0.0
        } else {
            done as f64 / total as f64
        };
        let overall = ((self.start + self.share * part.min(1.0)) * 1000.0).round() as u32;
        // Never backwards, also when a connection has to start afresh.
        self.last = self.last.max(overall.min(1000));
        (self.tell)(Progress {
            step,
            done,
            total,
            overall: self.last,
        });
    }
}

/// Installs a game. Runs until it is done, fails or is cancelled.
pub fn install(
    catalog: &Catalog,
    game: &str,
    data_directory: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<Installed, InstallError> {
    let downloads = data_directory.join(DOWNLOADS_DIR_NAME);
    let job = job(catalog, game)?;
    let plan = plan_for(&job, &downloads);
    if let Some(free) = free_space(&job.place.data_dir) {
        if free < plan.space {
            return Err(InstallError::NoSpace {
                needed: plan.space,
                free,
            });
        }
    }
    let mut reporter = Reporter {
        tell,
        start: 0.0,
        share: 0.0,
        last: 0,
    };
    let all: u64 = plan.files.iter().map(|file| file.size).sum();
    let fetch = |step: Step, wanted: &Wanted, reporter: &mut Reporter| {
        reporter.next(0.8 * wanted.size as f64 / all as f64);
        download::download(
            wanted,
            &downloads,
            cancel,
            &web::open,
            &mut |stage, done| {
                let step = match stage {
                    Stage::Loading => step,
                    Stage::Checking => Step::Check,
                };
                reporter.at(step, done, wanted.size);
            },
        )
    };
    let patch = fetch(Step::LoadPatch, &job.patch, &mut reporter)?;
    let data = job
        .data
        .as_ref()
        .map(|(_, wanted)| fetch(Step::LoadData, wanted, &mut reporter))
        .transpose()?;

    put_in_place(&job, &patch, data.as_deref(), cancel, &mut reporter)?;

    // Only now: until here, trying again must not cost another download.
    for file in std::iter::once(patch).chain(data) {
        let _ = fs::remove_file(file);
    }
    let _ = fs::remove_dir(&downloads);
    play::find(catalog, game).ok_or_else(|| InstallError::InTheWay(job.place.executable.clone()))
}

#[cfg(target_os = "macos")]
use macos::put_in_place;

#[cfg(not(target_os = "macos"))]
fn put_in_place(
    job: &Job,
    _patch: &Path,
    _data: Option<&Path>,
    _cancel: &Cancel,
    _reporter: &mut Reporter,
) -> Result<(), InstallError> {
    Err(InstallError::NotPossible(job.game.id.clone()))
}

/// Free bytes on the disk of a path, which need not exist yet. `None` if
/// that cannot be found out; a full disk is then noticed while writing.
fn free_space(path: &Path) -> Option<u64> {
    let there = path.ancestors().find(|path| path.exists())?;
    if !cfg!(unix) {
        return None;
    }
    let output = std::process::Command::new("/bin/df")
        .args(["-Pk"])
        .arg(there)
        .env_clear()
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let blocks: u64 = text
        .lines()
        .nth(1)?
        .split_whitespace()
        .nth(3)?
        .parse()
        .ok()?;
    blocks.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_never_goes_back() {
        let mut seen = Vec::new();
        let mut tell = |progress: Progress| seen.push(progress.overall);
        let mut reporter = Reporter {
            tell: &mut tell,
            start: 0.0,
            share: 0.0,
            last: 0,
        };
        reporter.next(0.5);
        reporter.at(Step::LoadPatch, 50, 100);
        reporter.at(Step::LoadPatch, 10, 100);
        reporter.next(0.5);
        reporter.at(Step::Unpack, 0, 0);
        reporter.at(Step::Unpack, 300, 100);
        assert_eq!(seen, [250, 250, 500, 1000]);
    }

    #[test]
    fn a_place_is_tried_out_and_left_clean() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("Applications");
        assert!(can_write_in(&inside));
        assert_eq!(fs::read_dir(&inside).unwrap().count(), 0);
        fs::write(dir.path().join("file"), b"").unwrap();
        assert!(!can_write_in(&dir.path().join("file/below")));
    }

    #[cfg(unix)]
    #[test]
    fn the_free_space_is_known_even_for_a_new_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert!(free_space(&dir.path().join("a/b/c")).unwrap() > 0);
    }
}
