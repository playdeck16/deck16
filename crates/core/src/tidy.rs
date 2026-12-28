// SPDX-License-Identifier: GPL-3.0-only

//! What a run of Deck16 that was ended by force leaves behind, and taking
//! it away.
//!
//! Whatever Deck16 unpacks or copies, it does in a folder of its own beside
//! the place it is for, and moves it there in one step when it is whole.
//! Such a folder is gone when the work ends, however it ends, unless the
//! program itself is killed: then nothing of Deck16 runs any more to remove
//! it, and gigabytes can lie where nobody looks. So Deck16 looks at every
//! start.
//!
//! The copies Deck16 starts some games from go the same way, once the user
//! has deleted the game itself.
//!
//! Only what is Deck16's own by its name is touched, never something the
//! user made or a game: the folders named `.deck16-…`, what was being
//! unpacked for a look, and files that are only written to be renamed.
//! Downloads that are not finished stay; they go on where they stopped.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use crate::catalog::Catalog;
use crate::install::DOWNLOADS_DIR_NAME;
use crate::platform::{Arch, Os};
use crate::play::{self, Env};
use crate::vault;

/// How the folders Deck16 works in begin.
pub const WORK: &str = ".deck16-";
/// How the file begins that lies beside a folder while it is being filled,
/// where the folder itself has to have its final name from the start. The
/// rest of its name is the name of the folder.
const UNFINISHED: &str = ".deck16-unfinished-";
/// How something is called that is about to be taken away.
const SWEPT: &str = ".deck16-swept-";
/// How the folders for a look begin, in the folder for passing things.
pub const LOOK: &str = "deck16-look-";
/// A Deck16 with another folder of its own (a test beside the real one)
/// may be at work in the folders they share. What is younger than this is
/// left to it.
const YOUNG: Duration = Duration::from_secs(60 * 60);
/// How deep below Deck16's own folder its working folders can lie.
const DEPTH: usize = 4;

/// Says that a folder is being filled, until [`Filling::done`]. If Deck16
/// is killed before that, the next start takes the folder away.
pub struct Filling(PathBuf);

impl Filling {
    pub fn begin(folder: &Path) -> std::io::Result<Filling> {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        let mark = folder.with_file_name(format!("{UNFINISHED}{name}"));
        if let Some(parent) = mark.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&mark, b"")?;
        Ok(Filling(mark))
    }

    /// The folder is whole, or gone again.
    pub fn done(self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// How much room Deck16's own folder takes, and how much of it is free to
/// go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Storage {
    /// Everything in Deck16's own folder, in bytes.
    pub all: u64,
    /// What was fetched and is not in use: files that were not needed in
    /// the end because an installation failed or was closed, and ones that
    /// are not whole yet. And the pictures of The Vault, which come again
    /// when somebody looks at them.
    pub spare: u64,
}

/// The folders in Deck16's own that are free to go.
const SPARE: [&str; 4] = [
    DOWNLOADS_DIR_NAME,
    vault::DIR_NAME,
    crate::dropped::OPENED_DIR_NAME,
    crate::drive::READ_DIR_NAME,
];

/// Looks how much there is. Takes a moment with many files.
pub fn storage(data_dir: &Path) -> Storage {
    Storage {
        // The copies of games share most of theirs with the originals.
        all: size(data_dir).saturating_sub(crate::early_pads::shared_room(data_dir)),
        spare: SPARE.iter().map(|name| size(&data_dir.join(name))).sum(),
    }
}

/// The room that is free on the disk where Deck16 keeps its things, in
/// bytes. Nothing if the system does not say.
pub fn free(data_dir: &Path) -> Option<u64> {
    crate::install::free_space(data_dir)
}

/// Removes what was fetched and is not in use. Not while something is being
/// installed: that is for the caller to see to. Gives back the bytes that
/// went.
pub fn clear(data_dir: &Path) -> u64 {
    let clear = |name: &&str| {
        let folder = data_dir.join(name);
        let before = size(&folder);
        remove(&folder);
        before.saturating_sub(size(&folder))
    };
    SPARE.iter().map(clear).sum()
}

/// What a sweep took away.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Swept {
    pub things: u32,
    pub bytes: u64,
}

/// Takes away what a killed run left: in Deck16's own folder, beside the
/// places of the games, and in the folder for passing things.
///
/// Only for the one Deck16 that has `data_dir` for itself: a second one
/// running with the same folder would lose what it is working on. The
/// caller makes sure of that.
pub fn sweep(data_dir: &Path, catalog: &Catalog, env: Env) -> Swept {
    take_away(set_aside(data_dir, catalog, env))
}

/// The quick half of a sweep, to be done before Deck16 starts any work:
/// gives everything that was left a name no new work will ever use. What
/// comes back can then be removed while Deck16 is already in use, which
/// takes a while with gigabytes, without the two ever meeting.
pub fn set_aside(data_dir: &Path, catalog: &Catalog, env: Env) -> Vec<PathBuf> {
    // A setup that is still open reads from what was unpacked for it.
    if crate::disc::any_setup_is_open() {
        return Vec::new();
    }
    let mut left = Vec::new();
    working_folders(data_dir, DEPTH, true, &mut left);
    for game in &catalog.games {
        for place in play::places(game, Os::current(), Arch::current(), env) {
            let beside = [
                Some(place.install_dir.as_path()),
                place.install_dir.parent(),
                place.data_dir.parent(),
            ];
            for folder in beside.into_iter().flatten() {
                // Not below Deck16's own folder again, and with care: these
                // folders are not Deck16's alone.
                if !folder.starts_with(data_dir) {
                    working_folders(folder, 0, false, &mut left);
                }
            }
        }
    }
    // The discs of a setup stay until the next start in case another one
    // follows; `install::own::tidy` removes them when their time has come.
    left.retain(|folder| !folder.join("disc").is_dir());
    left.push(data_dir.join("dropped"));
    // Copies of games that somebody deleted by hand.
    left.extend(crate::early_pads::orphans(data_dir));
    // What was unpacked to look into archives; a game still to be set up
    // from it was set up before Deck16 ended.
    left.push(data_dir.join(crate::dropped::OPENED_DIR_NAME));
    left.extend(written_to_be_renamed(data_dir));
    left.extend(old_looks(&std::env::temp_dir()));
    left.sort();
    left.dedup();
    left.iter().filter_map(|path| aside(path)).collect()
}

/// Like [`set_aside`], for what was read from discs in the drive. `keep`
/// names the games that are still to be set up from them.
pub fn set_aside_discs(data_dir: &Path, keep: &[String]) -> Vec<PathBuf> {
    fs::read_dir(data_dir.join(crate::drive::READ_DIR_NAME))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| !keep.iter().any(|game| entry.file_name() == game.as_str()))
        .filter_map(|entry| aside(&entry.path()))
        .collect()
}

/// The slow half of a sweep: removes what [`set_aside`] gave back.
pub fn take_away(left: Vec<PathBuf>) -> Swept {
    let mut swept = Swept::default();
    for path in left {
        let bytes = size(&path);
        if remove(&path) {
            swept.things += 1;
            swept.bytes += bytes;
        }
    }
    swept
}

/// Renames something that was left, in its folder. Nothing if that is not
/// possible, as with a disk image still inserted in it: then next time.
fn aside(path: &Path) -> Option<PathBuf> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    path.symlink_metadata().ok()?;
    let name = path.file_name()?.to_string_lossy();
    if name.starts_with(SWEPT) {
        return Some(path.to_owned());
    }
    let number = COUNT.fetch_add(1, Ordering::Relaxed);
    let to = path.with_file_name(format!("{SWEPT}{}-{number}", std::process::id()));
    // No window opens before that is done.
    let renamed = crate::patient::rename_briefly(path, &to).or_else(|error| {
        // A run that was killed may have left an image inserted in it.
        if !cfg!(target_os = "macos") || !old(path) {
            return Err(error);
        }
        eject_in(path);
        crate::patient::rename_briefly(path, &to)
    });
    renamed.ok()?;
    // The note that it was being filled has done its work.
    let _ = fs::remove_file(path.with_file_name(format!("{UNFINISHED}{name}")));
    Some(to)
}

/// The folders below `folder` that are Deck16's to work in, `depth` folders
/// down. `own` says that the folder is Deck16's alone: only there, folders
/// that were being filled count too, and what was made a moment ago.
fn working_folders(folder: &Path, depth: usize, own: bool, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if let Some(half) = name.strip_prefix(UNFINISHED) {
            // The folder it speaks of. Without one, only the note is left.
            if own && !half.is_empty() {
                let filled = folder.join(half);
                found.push(if filled.is_dir() { filled } else { path });
            }
        } else if name.starts_with(WORK) {
            if own || old(&path) {
                found.push(path);
            }
        } else if kind.is_dir() && depth > 0 {
            working_folders(&path, depth - 1, own, found);
        }
    }
}

/// `settings.json.tmp` and the like, directly in Deck16's folder.
fn written_to_be_renamed(data_dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(data_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ending| ending == "tmp"))
        .filter(|path| path.is_file())
        .collect()
}

/// What was unpacked to look into archives, by any Deck16 on this machine.
fn old_looks(room: &Path) -> Vec<PathBuf> {
    fs::read_dir(room)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(LOOK))
        .map(|entry| entry.path())
        .filter(|path| old(path))
        .collect()
}

fn old(path: &Path) -> bool {
    let changed = path.symlink_metadata().and_then(|file| file.modified());
    changed.is_ok_and(|at| {
        SystemTime::now()
            .duration_since(at)
            .is_ok_and(|age| age > YOUNG)
    })
}

fn size(path: &Path) -> u64 {
    let Ok(file) = path.symlink_metadata() else {
        return 0;
    };
    if !file.is_dir() {
        return file.len();
    }
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| size(&entry.path()))
        .sum()
}

/// Removes a file or a folder with everything in it, but never follows a
/// link and never goes onto another volume: a disk image may still be
/// inserted in a working folder, and what is on it is not ours to delete.
/// True if nothing of it is left.
fn remove(path: &Path) -> bool {
    let Ok(file) = path.symlink_metadata() else {
        return false;
    };
    if !file.is_dir() {
        return fs::remove_file(path).is_ok();
    }
    if is_other_volume(path) {
        eject(path);
        if is_other_volume(path) {
            return false;
        }
    }
    let mut whole = true;
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        whole &= remove(&entry.path());
    }
    whole && fs::remove_dir(path).is_ok()
}

/// Takes out the disk images left inserted at a folder of ours or right in it.
pub(crate) fn eject_in(folder: &Path) {
    if !cfg!(target_os = "macos") {
        return;
    }
    if is_other_volume(folder) {
        eject(folder);
    }
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) && is_other_volume(&path) {
            eject(&path);
        }
    }
}

/// Whether a folder is the start of another volume than the one it lies on.
#[cfg(unix)]
fn is_other_volume(folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let device = |path: &Path| path.symlink_metadata().map(|file| file.dev());
    match (device(folder), folder.parent().map(device)) {
        (Ok(here), Some(Ok(above))) => here != above,
        _ => true,
    }
}

/// On Windows nothing is inserted into a folder of ours.
#[cfg(not(unix))]
fn is_other_volume(_: &Path) -> bool {
    false
}

/// Takes out the disk image that was left inserted at a folder.
#[cfg(target_os = "macos")]
fn eject(at: &Path) {
    let _ = std::process::Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(at)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(not(target_os = "macos"))]
fn eject(_: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// Makes a file or folder look as if it had lain there for hours.
    fn age(path: &Path) {
        let long_ago = SystemTime::now() - Duration::from_secs(3 * 60 * 60);
        let mut how = fs::OpenOptions::new();
        how.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_WRITE_ATTRIBUTES, and FILE_FLAG_BACKUP_SEMANTICS for folders.
            how.access_mode(0x100).custom_flags(0x0200_0000);
        }
        let file = how.open(path).unwrap();
        file.set_modified(long_ago).unwrap();
    }

    fn empty() -> Catalog {
        Catalog {
            schema_version: 1,
            sequence: 1,
            published: String::new(),
            min_app_version: String::new(),
            games: Vec::new(),
        }
    }

    #[test]
    fn what_a_killed_run_left_is_taken_away_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Deck16");
        let nothing = |_: &str| None;
        // Left by a run that was killed.
        let work = data.join("emulators/.deck16-pcsx2");
        put(&work.join("content/big.bin"), &[0; 5000]);
        put(&data.join("downloads/.deck16-image/readme"), b"x");
        put(&data.join("dropped/1-0/DM-Half.ut2"), b"half");
        put(&data.join("styles.json.123-4.tmp"), b"{");
        let half = data.join("emulators/games/Half Game");
        let filling = Filling::begin(&half).unwrap();
        put(&half.join("disc.iso"), &[0; 3000]);
        let whole = Filling::begin(&data.join("emulators/games/Whole Game")).unwrap();
        whole.done();
        std::mem::forget(filling);
        // The user's, and Deck16's that is meant to stay.
        put(&data.join("settings.json"), b"{}");
        put(&data.join("downloads/abc.part"), b"half a download");
        put(&data.join("emulators/games/Whole Game/disc.iso"), b"whole");
        put(&data.join("emulators/games/my.deck16-notes.txt"), b"mine");
        // Beside the place of a game: an old one, and one that another
        // Deck16 made a moment ago and is still working in.
        let places = dir.path().join("Applications");
        put(&places.join(".deck16-ut2004-program/half.app/x"), b"x");
        age(&places.join(".deck16-ut2004-program"));
        put(&places.join(".deck16-unreal-program/half.app/x"), b"x");
        put(&places.join("Other.app/x"), b"x");
        // Discs for a setup that may go on.
        let discs = data.join("windows/ut2003/.deck16-UT2003");
        put(&discs.join("disc/CD1.iso"), b"disc");
        age(&discs);

        let mut found = Vec::new();
        working_folders(&places, 0, false, &mut found);
        assert_eq!(found, [places.join(".deck16-ut2004-program")]);
        // A note that something is being filled counts in Deck16's own
        // folder only: elsewhere it could name anything.
        put(&places.join(".deck16-unfinished-Other.app"), b"");
        age(&places.join(".deck16-unfinished-Other.app"));
        found.clear();
        working_folders(&places, 0, false, &mut found);
        assert_eq!(found, [places.join(".deck16-ut2004-program")]);

        let swept = sweep(&data, &empty(), &nothing);

        assert_eq!(swept.things, 5);
        assert!(swept.bytes >= 8000);
        assert!(!work.exists());
        assert!(!data.join("downloads/.deck16-image").exists());
        assert!(!data.join("dropped").exists());
        assert!(!data.join("styles.json.123-4.tmp").exists());
        assert!(!half.exists());
        let games: Vec<_> = fs::read_dir(data.join("emulators/games"))
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(games.len(), 2, "{games:?}");
        assert!(data.join("settings.json").is_file());
        assert!(data.join("downloads/abc.part").is_file());
        assert!(data.join("emulators/games/Whole Game/disc.iso").is_file());
        assert!(data.join("emulators/games/my.deck16-notes.txt").is_file());
        assert!(discs.join("disc/CD1.iso").is_file());

        // Nothing left: nothing to do.
        assert_eq!(sweep(&data, &empty(), &nothing), Swept::default());
    }

    #[test]
    fn what_was_fetched_and_is_not_in_use_can_go() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Deck16");
        put(&data.join("settings.json"), b"{}");
        put(&data.join("emulators/xemu/xemu"), &[0; 1000]);
        assert_eq!(
            storage(&data),
            Storage {
                all: 1002,
                spare: 0
            }
        );
        assert_eq!(clear(&data), 0);
        put(&data.join("downloads/abc"), &[0; 300]);
        put(&data.join("downloads/def.part"), &[0; 200]);
        assert_eq!(
            storage(&data),
            Storage {
                all: 1502,
                spare: 500
            }
        );
        assert_eq!(clear(&data), 500);
        assert_eq!(
            storage(&data),
            Storage {
                all: 1002,
                spare: 0
            }
        );
        assert!(data.join("emulators/xemu/xemu").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_a_working_folder_is_removed_and_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Deck16");
        let mine = dir.path().join("mine");
        put(&mine.join("keep.txt"), b"the user's");
        let work = data.join(".deck16-wine");
        put(&work.join("file"), b"x");
        std::os::unix::fs::symlink(&mine, work.join("link")).unwrap();
        let swept = sweep(&data, &empty(), &|_| None);
        assert_eq!(swept.things, 1);
        assert!(!work.exists());
        assert_eq!(fs::read(mine.join("keep.txt")).unwrap(), b"the user's");
    }
}
