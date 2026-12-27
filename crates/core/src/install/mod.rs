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
//! So far this works on macOS and Windows. Linux gets its own last steps.

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) mod common;
pub mod download;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) mod epic;
// Compiled on every system, so that its tests run everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod folder;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) mod gog;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod own;
pub mod packs;
#[cfg_attr(not(windows), allow(dead_code))]
mod take;
pub mod uz;

use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::catalog::{Catalog, DataPackage, DataRole, DiscInstaller, Game};
use crate::disc::DiscError;
use crate::extract::ExtractError;
use crate::play::{self, Installed, Place};
use crate::web::{self, WebError};
use download::{Stage, Wanted};

/// Whether Deck16 can install games on this system.
pub const POSSIBLE: bool = cfg!(any(target_os = "macos", windows));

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
    #[error("the game is still running")]
    Running,
    #[error("none of the places for the game can be written to")]
    NoPlace,
    #[error("the installation was cancelled")]
    Cancelled,
    #[error("there is no address to get the file from")]
    NoSource,
    #[error("{0} sent something else than the expected file")]
    WrongFile(String),
    #[error("{0} is not the expected original disc")]
    WrongDisc(PathBuf),
    #[error("the disk image cannot be used: {0}")]
    BadImage(String),
    #[error("the signature of the program is not the expected one: {0}")]
    WrongSignature(String),
    #[error("the map {0} cannot be unpacked: {1}")]
    BadMap(String, &'static str),
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Extract(#[from] ExtractError),
    #[error(transparent)]
    Web(#[from] WebError),
    #[error(transparent)]
    Disc(#[from] DiscError),
    #[error("there are no textures in {0}")]
    NoTextures(PathBuf),
    #[error("{0} is made for Intel Macs, and Rosetta is not installed")]
    NoRosetta(String),
    #[error("{0} could not put the system software of the console in place")]
    NotSetUp(PathBuf),
    #[error("{0} needs Microsoft Visual C++ in Windows, and it was not put there")]
    NoRuntime(String),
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
        "wrong-disc",
        "disk-image-unusable",
        "wrong-program-signature",
        "map-damaged",
        "install-not-written",
        "source-not-read",
        "archive-without-textures",
        "rosetta-missing",
        "console-not-set-up",
        "microsoft-runtime-missing",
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
            InstallError::WrongDisc(_) => "wrong-disc",
            InstallError::BadImage(_) => "disk-image-unusable",
            InstallError::WrongSignature(_) => "wrong-program-signature",
            InstallError::BadMap(..) => "map-damaged",
            InstallError::Running => "remove-while-running",
            InstallError::Write { .. } => "install-not-written",
            InstallError::Read { .. } => "source-not-read",
            InstallError::Extract(error) => error.code(),
            InstallError::Web(error) => error.code(),
            InstallError::Disc(error) => error.code(),
            InstallError::NoTextures(_) => "archive-without-textures",
            InstallError::NoRosetta(_) => "rosetta-missing",
            InstallError::NotSetUp(_) => "console-not-set-up",
            InstallError::NoRuntime(_) => "microsoft-runtime-missing",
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

    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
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
    /// The program that runs the games of a console.
    LoadEmulator,
    /// The program that runs Windows games on a Mac.
    LoadWine,
    /// Its first start, which takes a while.
    SetUpWine,
    /// A port of a game for a console to Windows, from its makers.
    LoadPort,
    /// That port builds the game from the user's own disc.
    BuildPort,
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
    /// Bytes the game takes once it is installed and the downloads are
    /// cleared away again.
    pub installed: u64,
    pub terms: String,
    /// The original disc the user has to bring along, because there is no
    /// place Deck16 may fetch it from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_disc: Option<OwnDisc>,
}

/// A disc image only the user can supply. Recognized by its content, not by
/// its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OwnDisc {
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlannedFile {
    pub name: String,
    /// What it is to the game: `patch` or `data`.
    pub part: &'static str,
    /// The host it comes from.
    pub from: String,
    pub size: u64,
}

/// Everything from the catalog one installation needs.
struct Job<'a> {
    game: &'a Game,
    place: Place,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    signature: Option<&'a crate::catalog::CodeSignature>,
    patch: Wanted<'a>,
    patch_name: &'a str,
    /// Missing if the maps are there already.
    data: Option<Data<'a>>,
}

/// The original disc.
struct Data<'a> {
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    package: &'a DataPackage,
    /// Without addresses if the user has to bring it along.
    wanted: Wanted<'a>,
}

/// Unpacked, the files of the disc and the program take about this much
/// more than they do packed.
const GROWTH: f64 = 1.6;
/// The same for a disc whose archives are unpacked in a second step.
const GROWTH_INSTALLER: f64 = 3.0;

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
    let signature = build.code_signature.as_ref();
    if cfg!(target_os = "macos") && signature.is_none() {
        return Err(not_possible());
    }
    let place = play::places(
        game,
        crate::platform::Os::current(),
        crate::platform::Arch::current(),
        &play::environment,
    )
    .into_iter()
    .find(free)
    .ok_or(InstallError::NoPlace)?;
    let data = game
        .data
        .iter()
        .find(|data| data.role == DataRole::Base)
        .ok_or_else(not_possible)?;
    Ok(Job {
        game,
        signature,
        patch: Wanted {
            size: build.file.size,
            sha256: &build.file.sha256,
            urls: vec![&build.file.url],
        },
        patch_name: &build.file.name,
        data: (!play::has_maps(&place)).then(|| Data {
            package: data,
            wanted: Wanted {
                size: data.file.size,
                sha256: &data.file.sha256,
                urls: data.sources.iter().map(|s| s.url.as_str()).collect(),
            },
        }),
        place,
    })
}

/// Whether a game can be put in this place. A program that is there already
/// and did not count as installed is another account's, or somebody put it
/// there alone: it stays as it is, and the game goes to the next place.
fn free(place: &Place) -> bool {
    !place.executable.exists() && can_write_in(around(place))
}

/// The directory a game is put into. On Windows `install_dir` is the game's
/// own folder, which must not be there before.
fn around(place: &Place) -> &Path {
    match place.install_dir.parent() {
        Some(parent) if cfg!(windows) => parent,
        _ => &place.install_dir,
    }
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
    // A copy the user has and showed to Deck16 need not be fetched either.
    if crate::known::own_copy(downloads, wanted.sha256, wanted.size).is_some() {
        return wanted.size;
    }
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
        installed: 0,
        terms: job.game.terms.name.clone(),
        own_disc: None,
    };
    let mut add = |name: &str, part: &'static str, wanted: &Wanted, growth: f64| {
        plan.space += (wanted.size as f64 * growth) as u64;
        plan.installed += (wanted.size as f64 * growth) as u64;
        let Some(url) = wanted.urls.first() else {
            plan.own_disc = Some(OwnDisc {
                name: name.to_owned(),
                size: wanted.size,
            });
            return;
        };
        let left = wanted.size - already_there(downloads, wanted);
        plan.download += left;
        plan.space += left;
        plan.files.push(PlannedFile {
            name: name.to_owned(),
            part,
            from: web::host(url),
            size: wanted.size,
        });
    };
    add(job.patch_name, "patch", &job.patch, GROWTH);
    if let Some(Data { package, wanted }) = &job.data {
        let growth = match package.installer {
            Some(DiscInstaller::Installshield) => GROWTH_INSTALLER,
            _ => GROWTH,
        };
        add(&package.name, "data", wanted, growth);
    }
    plan
}

/// What installing a game would mean. Nothing is fetched yet.
pub fn plan(catalog: &Catalog, game: &str, data_directory: &Path) -> Result<Plan, InstallError> {
    let job = job(catalog, game)?;
    Ok(plan_for(&job, &data_directory.join(DOWNLOADS_DIR_NAME)))
}

/// A disc that is all a game needs to be installed here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub game: String,
    pub sha256: String,
    /// The room it takes, with the disc staying where it is.
    pub space: u64,
}

/// The discs of the games that can be installed here and are not yet.
pub fn discs(catalog: &Catalog, data_directory: &Path) -> Vec<Ready> {
    let downloads = data_directory.join(DOWNLOADS_DIR_NAME);
    let ready = |game: &Game| {
        let job = job(catalog, &game.id).ok()?;
        let disc = &job.data.as_ref()?.wanted;
        let fetched = match disc.urls.is_empty() {
            true => 0,
            false => disc.size - already_there(&downloads, disc),
        };
        Some(Ready {
            game: game.id.clone(),
            sha256: disc.sha256.to_owned(),
            space: plan_for(&job, &downloads).space - fetched,
        })
    };
    catalog.games.iter().filter_map(ready).collect()
}

/// Keeps the parts of the progress in one line from 0 to 1000.
struct Reporter<'a> {
    tell: &'a mut dyn FnMut(Progress),
    /// Where the current step starts and how much of the whole it is.
    start: f64,
    share: f64,
    last: u32,
    /// How much of the whole putting everything in place is. Most of it, if
    /// the disc is there already.
    placing: f64,
}

impl Reporter<'_> {
    /// Begins a step that makes up `share` of the whole.
    fn next(&mut self, share: f64) {
        self.start += self.share;
        self.share = share;
    }

    /// The same for a part of putting everything in place.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    fn next_placing(&mut self, share: f64) {
        self.next(share * self.placing);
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
///
/// `own_disc` is an image of the original disc the user has. It is used
/// instead of a download, must be exactly the disc the catalog describes,
/// and is only read.
pub fn install(
    catalog: &Catalog,
    game: &str,
    own_disc: Option<&Path>,
    data_directory: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<Installed, InstallError> {
    let started = std::time::SystemTime::now();
    let downloads = data_directory.join(DOWNLOADS_DIR_NAME);
    let job = job(catalog, game)?;
    let plan = plan_for(&job, &downloads);
    if plan.own_disc.is_some() && own_disc.is_none() {
        return Err(InstallError::NoSource);
    }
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
        placing: if own_disc.is_some() { 0.7 } else { 0.2 },
    };
    let loading = 1.0 - reporter.placing;
    let all = job.patch.size + job.data.as_ref().map_or(0, |data| data.wanted.size);
    let fetch = |step: Step, wanted: &Wanted, reporter: &mut Reporter| {
        reporter.next(loading * wanted.size as f64 / all as f64);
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
    // The user's own disc first: if it is the wrong one, that should be said
    // before anything is fetched.
    let own_disc = match (own_disc, &job.data) {
        (Some(disc), Some(Data { wanted, .. })) => {
            reporter.next(loading * wanted.size as f64 / all as f64);
            let right = fs::metadata(disc).is_ok_and(|file| file.len() == wanted.size)
                && download::is_right(disc, wanted, cancel, &mut |_, done| {
                    reporter.at(Step::Check, done, wanted.size);
                })?;
            if !right {
                return Err(InstallError::WrongDisc(disc.to_owned()));
            }
            Some(disc)
        }
        _ => None,
    };
    let patch = fetch(Step::LoadPatch, &job.patch, &mut reporter)?;
    let loaded = match &job.data {
        Some(Data { wanted, .. }) if own_disc.is_none() => {
            Some(fetch(Step::LoadData, wanted, &mut reporter)?)
        }
        _ => None,
    };
    let data = own_disc.or(loaded.as_deref());

    put_in_place(&job, &patch, data, cancel, &mut reporter)?;

    // Only now: until here, trying again must not cost another download.
    for file in std::iter::once(patch).chain(loaded) {
        let _ = fs::remove_file(file);
    }
    let _ = fs::remove_dir(&downloads);
    let installed = play::find(catalog, game)
        .ok_or_else(|| InstallError::InTheWay(job.place.executable.clone()))?;
    if let Some(folder) = installed.place.executable.parent() {
        // Tried again at every start, so this is no reason to fail.
        let _ = crate::needs::complete(folder, data_directory, cancel);
    }
    // So that Deck16 may take it away again, and nothing that is not its own.
    crate::remove::note(data_directory, &installed, started);
    Ok(installed)
}

#[cfg(target_os = "macos")]
use macos::put_in_place;

#[cfg(windows)]
use folder::put_in_place;

#[cfg(not(any(target_os = "macos", windows)))]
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
#[cfg(not(windows))]
pub(crate) fn free_space(path: &Path) -> Option<u64> {
    let there = path.ancestors().find(|path| path.exists())?;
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

/// Whether two places are on the same drive. What cannot be told counts as
/// the same.
#[cfg(unix)]
pub(crate) fn same_drive(one: &Path, other: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let drive = |path: &Path| {
        let there = path.ancestors().find(|path| path.exists())?;
        Some(std::fs::metadata(there).ok()?.dev())
    };
    match (drive(one), drive(other)) {
        (Some(one), Some(other)) => one == other,
        _ => true,
    }
}

#[cfg(windows)]
pub(crate) fn same_drive(one: &Path, other: &Path) -> bool {
    use std::path::{Component, Prefix};
    // A drive has one letter, however the path is written.
    let drive = |path: &Path| match path.components().next()? {
        Component::Prefix(prefix) => Some(match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                char::from(letter).to_ascii_uppercase().to_string()
            }
            _ => prefix.as_os_str().to_string_lossy().to_ascii_lowercase(),
        }),
        _ => None,
    };
    match (drive(one), drive(other)) {
        (Some(one), Some(other)) => one == other,
        _ => true,
    }
}

#[cfg(windows)]
pub(crate) fn free_space(path: &Path) -> Option<u64> {
    let there = path.ancestors().find(|path| path.exists())?;
    crate::windows::free_space(there)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_is_there_already_is_left_and_the_next_place_taken() {
        let disk = tempfile::tempdir().unwrap();
        let place = |folder: &str| Place {
            install_dir: disk.path().join(folder),
            data_dir: disk.path().join("data"),
            executable: disk
                .path()
                .join(folder)
                .join("Game.app/Contents/MacOS/Game"),
            settings: None,
        };
        let (for_all, own) = (place("Applications"), place("home/Applications"));
        assert!(free(&for_all));
        // Another account of the Mac has installed the game.
        fs::create_dir_all(for_all.executable.parent().unwrap()).unwrap();
        fs::write(&for_all.executable, "theirs").unwrap();
        assert!(!free(&for_all));
        assert!(free(&own));
        let taken = [for_all.clone(), own.clone()].into_iter().find(free);
        assert_eq!(taken, Some(own));
        assert_eq!(fs::read_to_string(&for_all.executable).unwrap(), "theirs");
    }

    #[test]
    fn progress_never_goes_back() {
        let mut seen = Vec::new();
        let mut tell = |progress: Progress| seen.push(progress.overall);
        let mut reporter = Reporter {
            tell: &mut tell,
            start: 0.0,
            share: 0.0,
            last: 0,
            placing: 0.2,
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
