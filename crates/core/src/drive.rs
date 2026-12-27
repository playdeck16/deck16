// SPDX-License-Identifier: GPL-3.0-only

//! The real disc in the drive: seeing that one went in, telling which game is
//! on it, and reading it into Deck16's own folder.
//!
//! Only what the system itself calls a CD, DVD or Blu-ray counts, not a stick
//! and not an image somebody opened. A disc that does not even sound like one
//! of the games by its name is never opened: on a Mac the system would ask
//! the user for that, about a disc that is none of Deck16's business.
//!
//! The disc is only read. A game for Windows is read file by file: copy
//! protection of old puts damaged places on a disc, and those lie outside the
//! files. A disc for a console is read as one image, as its emulator wants it.

use serde::Serialize;
#[cfg(target_os = "macos")]
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::emulator::recognise;
use crate::install::common::write_error;
use crate::install::own::{is_crack, recognize};
use crate::install::{epic, free_space, Cancel, InstallError, Progress, Step};
use crate::patch::{read_text, within};

/// Deck16's folder for what was read from discs, a folder for each game.
/// It stays until the game is installed.
pub const READ_DIR_NAME: &str = "from-discs";
/// Added to the name of a disc that is not read to its end.
const HALF: &str = ".part";
/// A sector. The system hands out a disc only in whole ones.
const SECTOR: u64 = 2048;
/// A burnt or pressed disc has some empty sectors behind its image.
const RUN_OUT: u64 = 1024 * 1024;
const PIECE: usize = 1024 * 1024;

/// A disc in a drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mounted {
    /// Where its files are.
    pub place: PathBuf,
    /// What the system calls the drive.
    pub device: String,
    /// What the disc calls itself.
    pub label: String,
}

/// How a game gets from its disc onto the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Way {
    /// Its files are read, and the game is set up from them.
    Files,
    /// The disc is read as an image for an emulator.
    Image,
    /// Deck16 may fetch this game, and does so unless the disc is the very
    /// one it would fetch.
    Catalog,
}

/// A disc with a game Deck16 knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inserted {
    pub disc: Mounted,
    pub game: &'static str,
    /// Which one of several, if it says so.
    pub number: Option<u32>,
    pub way: Way,
}

/// Looks for discs, again and again, at next to no cost.
#[derive(Debug, Default)]
pub struct Watcher {
    /// Opened images count as well. For trying things out only.
    images: bool,
    #[cfg(target_os = "macos")]
    volumes: BTreeSet<std::ffi::OsString>,
    /// So many looks more, because a disc appears before it can be read.
    #[cfg(target_os = "macos")]
    again: u8,
    known: Vec<Mounted>,
}

impl Watcher {
    pub fn new(images: bool) -> Self {
        Self {
            images,
            ..Self::default()
        }
    }

    /// The discs that are in now, if that has changed since the last look.
    pub fn look(&mut self) -> Option<Vec<Mounted>> {
        #[cfg(target_os = "macos")]
        {
            let volumes: BTreeSet<_> = fs::read_dir("/Volumes")
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.file_name())
                .collect();
            if volumes != self.volumes {
                self.volumes = volumes;
                self.again = 4;
            }
            if self.again == 0 {
                return None;
            }
            self.again -= 1;
        }
        let now = mounted(self.images);
        (now != self.known).then(|| {
            self.known.clone_from(&now);
            now
        })
    }
}

/// The discs that are in a drive now.
#[cfg(target_os = "macos")]
fn mounted(images: bool) -> Vec<Mounted> {
    let run = |program: &str, arguments: &[&str]| {
        let output = std::process::Command::new(program)
            .args(arguments)
            .stdin(std::process::Stdio::null())
            .output();
        output.map_or_else(
            |_| String::new(),
            |output| String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    };
    let mut discs = mounts_of_mac(&run("/sbin/mount", &[]));
    if images || discs.is_empty() {
        return discs;
    }
    // Only a disc in a drive is of one of these kinds. An image is not.
    let real: String = ["IOCDMedia", "IODVDMedia", "IOBDMedia"]
        .iter()
        .map(|kind| run("/usr/sbin/ioreg", &["-r", "-d", "1", "-c", kind]))
        .collect();
    discs.retain(|disc| real.contains(&format!("\"{}\"", whole_disk(&disc.device))));
    discs
}

/// What `mount` lists that can be a disc:
/// `/dev/disk4 on /Volumes/UT2003_CD1 (cd9660, local, …)`.
#[cfg(any(target_os = "macos", test))]
fn mounts_of_mac(list: &str) -> Vec<Mounted> {
    let disc = |line: &str| {
        let (rest, kind) = line.rsplit_once(" (")?;
        let kind = kind.split([',', ')']).next()?;
        let (device, place) = rest.split_once(" on ")?;
        let device = device.strip_prefix("/dev/")?;
        ["cd9660", "udf"].contains(&kind).then(|| Mounted {
            place: PathBuf::from(place),
            device: device.to_owned(),
            label: label_of(Path::new(place)),
        })
    };
    list.lines().filter_map(disc).collect()
}

/// `disk4` for `disk4s1`, a session of it.
#[cfg(any(target_os = "macos", test))]
fn whole_disk(device: &str) -> &str {
    let number = device.strip_prefix("disk").unwrap_or(device);
    let digits = number.bytes().take_while(u8::is_ascii_digit).count();
    &device[..device.len() - number.len() + digits]
}

#[cfg(any(not(windows), test))]
fn label_of(place: &Path) -> String {
    place
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(windows)]
fn mounted(_: bool) -> Vec<Mounted> {
    // An image opened by Windows is a drive like any other there.
    crate::windows::discs()
        .into_iter()
        .map(|(letter, label)| Mounted {
            place: PathBuf::from(format!("{letter}:\\")),
            device: format!("{letter}:"),
            label,
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn mounted(images: bool) -> Vec<Mounted> {
    mounts_of_linux(
        &fs::read_to_string("/proc/mounts").unwrap_or_default(),
        images,
    )
}

/// `/dev/sr0 /run/media/me/UT2003_CD1 iso9660 ro,… 0 0`, with `\040` for a
/// space.
#[cfg(any(target_os = "linux", test))]
fn mounts_of_linux(list: &str, images: bool) -> Vec<Mounted> {
    let disc = |line: &str| {
        let mut parts = line.split(' ');
        let device = parts.next()?.strip_prefix("/dev/")?;
        let place = PathBuf::from(parts.next()?.replace("\\040", " "));
        let kind = parts.next()?;
        let real = device.starts_with("sr") || (images && device.starts_with("loop"));
        (real && ["iso9660", "udf"].contains(&kind)).then(|| Mounted {
            device: device.to_owned(),
            label: label_of(&place),
            place,
        })
    };
    list.lines().filter_map(disc).collect()
}

/// Whether a disc of this name is worth a look at its files.
fn sounds_right(label: &str) -> bool {
    let name: String = label
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    // "UT", "UT_CD1" and "U2", but not "UTILITIES".
    let short = ["ut", "u2"].iter().any(|start| {
        name.strip_prefix(start).is_some_and(|rest| {
            !rest.starts_with(|c: char| c.is_ascii_lowercase())
                || ["cd", "dvd", "disc", "disk", "goty"]
                    .iter()
                    .any(|word| rest.starts_with(word))
        })
    });
    short
        || ["unreal", "tournament", "slus20034", "sles50074"]
            .iter()
            .any(|word| name.contains(word))
}

/// The game on a disc. `None`: none that Deck16 knows, or a later disc that
/// does not say what it belongs to.
pub fn recognise(disc: &Mounted) -> Option<Inserted> {
    if !sounds_right(&disc.label) {
        return None;
    }
    let has = |name: &str| within(&disc.place, name).is_file();
    let found = |game, way, number| {
        Some(Inserted {
            disc: disc.clone(),
            game,
            number,
            way,
        })
    };
    if let Some(start) = read_text(&within(&disc.place, "SYSTEM.CNF")) {
        let title = recognise::playstation2_title(&start, &disc.label)?;
        return found(title, Way::Image, None);
    }
    let name = PathBuf::from(format!("{}.x", disc.label));
    let number = crate::dropped::disc_number(&name);
    let manifest = read_text(&within(&disc.place, "System/Manifest.ini")).unwrap_or_default();
    let product = manifest
        .lines()
        .find_map(|line| line.trim().strip_prefix("Product="))
        .map(str::to_ascii_uppercase);
    match product.as_deref() {
        // The list is on the first disc only.
        Some("UT2003") => return found("ut2003", Way::Files, number.or(Some(1))),
        Some("UT2004") => return found("ut2004", Way::Catalog, None),
        _ => {}
    }
    // Every disc of a game for Windows starts something by itself.
    if has("autorun.inf") || has("setup.exe") {
        match recognize(std::slice::from_ref(&name)) {
            Some(game @ ("ut2003" | "unreal2" | "ut3")) => {
                return found(game, Way::Files, number);
            }
            _ if disc.label.contains("2004") => return found("ut2004", Way::Catalog, None),
            _ => {}
        }
    }
    if has("System/UnrealTournament.exe") {
        return found("ut99", Way::Catalog, None);
    }
    if has("System/Unreal.exe") {
        return found("unreal", Way::Catalog, None);
    }
    None
}

/// What is still to be read before a game can be set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    Nothing,
    /// This disc.
    Disc(u32),
    /// Perhaps another one: only the user knows how many there are.
    Perhaps,
}

/// What is missing after these discs were read.
pub fn missing(game: &str, read: &[PathBuf]) -> Missing {
    match game {
        "ut2003" => match epic::missing(read, cfg!(windows)) {
            None => Missing::Disc(1),
            Some(discs) => {
                let have: Vec<u32> = read.iter().filter_map(|disc| number_of(disc)).collect();
                // A disc that is read and lacks something anyway is another
                // edition. Its own setup has to see to that.
                discs
                    .into_iter()
                    .find(|disc| !have.contains(disc))
                    .map_or(Missing::Nothing, Missing::Disc)
            }
        },
        // It only ever came on one DVD.
        "ut3" => Missing::Nothing,
        // As large as a DVD, it is all there is.
        _ if read.iter().map(|disc| size_below(disc)).sum::<u64>() > 1_000_000_000 => {
            Missing::Nothing
        }
        _ => Missing::Perhaps,
    }
}

fn number_of(folder: &Path) -> Option<u32> {
    let name = folder.file_name()?.to_string_lossy();
    crate::dropped::disc_number(Path::new(&format!("{name}.x")))
}

/// Where the discs of a game are read to. The name of the game comes from
/// the interface in places, and this folder is taken away as a whole: so
/// only a plain name is one in there, and nothing else leads anywhere.
pub fn folder_for(data_dir: &Path, game: &str) -> PathBuf {
    let plain = !game.is_empty()
        && game
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    data_dir
        .join(READ_DIR_NAME)
        .join(if plain { game } else { "_" })
}

/// The discs of a game that were read to their end.
pub fn already_read(data_dir: &Path, game: &str) -> Vec<PathBuf> {
    let mut discs: Vec<PathBuf> = fs::read_dir(folder_for(data_dir, game))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && !path.to_string_lossy().ends_with(HALF))
        .collect();
    discs.sort();
    discs
}

/// The folder a disc is read to, or was.
pub fn place_for(data_dir: &Path, inserted: &Inserted) -> PathBuf {
    let name = match inserted.number {
        Some(number) => format!("CD{number}"),
        None => {
            let plain = |c: char| if c.is_ascii_alphanumeric() { c } else { '_' };
            inserted.disc.label.chars().map(plain).take(40).collect()
        }
    };
    folder_for(data_dir, inserted.game).join(name)
}

/// Reads the files of a disc into Deck16's folder. What a disc carries to get
/// round its copy protection stays out. Half a disc never stays behind.
pub fn read_files(
    inserted: &Inserted,
    data_dir: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<PathBuf, InstallError> {
    let target = place_for(data_dir, inserted);
    let mut half = target.clone().into_os_string();
    half.push(HALF);
    let half = PathBuf::from(half);
    let _ = fs::remove_dir_all(&half);
    fs::create_dir_all(&half).map_err(write_error(&half))?;
    let mut read = || {
        let from = &inserted.disc.place;
        let files = files_of(from)?;
        let total: u64 = files.iter().map(|(_, size)| size).sum();
        enough_space(&half, total)?;
        let mut done = 0;
        for (path, _) in &files {
            let inner = path.strip_prefix(from).unwrap_or(path);
            let to = half.join(inner);
            if let Some(folder) = to.parent() {
                fs::create_dir_all(folder).map_err(write_error(folder))?;
            }
            let mut source = File::open(path).map_err(read_error(path))?;
            let mut file = File::create(&to).map_err(write_error(&to))?;
            let mut piece = vec![0; PIECE];
            loop {
                cancel.check()?;
                let length = read_some(&mut source, &mut piece).map_err(read_error(path))?;
                if length == 0 {
                    break;
                }
                file.write_all(&piece[..length]).map_err(write_error(&to))?;
                done += length as u64;
                tell(progress(done, total));
            }
        }
        if files.is_empty() {
            let nothing = io::Error::from(io::ErrorKind::NotFound);
            return Err(read_error(from)(nothing));
        }
        let _ = fs::remove_dir_all(&target);
        crate::patient::rename(&half, &target).map_err(write_error(&target))
    };
    let done = read();
    if done.is_err() {
        let _ = fs::remove_dir_all(&half);
    }
    done.map(|()| target)
}

/// Reads a disc as an image. With `size` so much of it, else as much as the
/// disc says it has. Answers with the SHA-256 of the image.
pub fn read_image(
    disc: &Mounted,
    to: &Path,
    size: Option<u64>,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<String, InstallError> {
    let device = device_file(&disc.device);
    read_image_from(&device, to, size, cancel, tell)
}

#[cfg(target_os = "macos")]
fn device_file(device: &str) -> PathBuf {
    // The one without a cache in between, which is many times faster.
    Path::new("/dev").join(format!("r{device}"))
}

#[cfg(target_os = "linux")]
fn device_file(device: &str) -> PathBuf {
    Path::new("/dev").join(device)
}

#[cfg(windows)]
fn device_file(device: &str) -> PathBuf {
    PathBuf::from(format!(r"\\.\{device}"))
}

fn read_image_from(
    device: &Path,
    to: &Path,
    size: Option<u64>,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<String, InstallError> {
    let mut source = File::open(device).map_err(read_error(device))?;
    let total = match size {
        Some(size) => size,
        None => image_size(&mut source).map_err(read_error(device))?,
    };
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(write_error(folder))?;
        enough_space(folder, total)?;
    }
    let mut read = || {
        source
            .seek(SeekFrom::Start(0))
            .map_err(read_error(device))?;
        let mut file = File::create(to).map_err(write_error(to))?;
        let mut sum = Sha256::new();
        let mut piece = vec![0; PIECE];
        let mut done = 0;
        while done < total {
            cancel.check()?;
            let length = usize::try_from(total - done).map_or(PIECE, |left| left.min(PIECE));
            source
                .read_exact(&mut piece[..length])
                .map_err(read_error(device))?;
            sum.update(&piece[..length]);
            file.write_all(&piece[..length]).map_err(write_error(to))?;
            done += length as u64;
            tell(progress(done, total));
        }
        Ok(crate::extract::hex(&sum.finalize()))
    };
    let done = read();
    if done.is_err() {
        let _ = fs::remove_file(to);
    }
    done
}

/// How long the image on a disc is, as the disc describes itself.
fn image_size(source: &mut File) -> io::Result<u64> {
    let mut volume = [0; SECTOR as usize];
    source.seek(SeekFrom::Start(16 * SECTOR))?;
    source.read_exact(&mut volume)?;
    if !volume.starts_with(b"\x01CD001") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let sectors = u32::from_le_bytes([volume[80], volume[81], volume[82], volume[83]]);
    Ok(u64::from(sectors) * SECTOR)
}

/// Whether the disc can be the one with an image of this size. Reads one
/// sector; whether it is that one, only its checksum says.
pub fn can_be(disc: &Mounted, size: u64) -> bool {
    File::open(device_file(&disc.device))
        .and_then(|mut source| image_size(&mut source))
        .is_ok_and(|there| there.abs_diff(size) <= RUN_OUT)
}

/// Opens the drive, so that the next disc can go in.
pub fn eject(disc: &Mounted) {
    #[cfg(target_os = "macos")]
    let command = ("/usr/sbin/diskutil", whole_disk(&disc.device).to_owned());
    #[cfg(target_os = "linux")]
    let command = ("eject", format!("/dev/{}", disc.device));
    #[cfg(not(windows))]
    {
        let (program, device) = command;
        let mut command = std::process::Command::new(program);
        if cfg!(target_os = "macos") {
            command.arg("eject");
        }
        let _ = command
            .arg(device)
            .stdin(std::process::Stdio::null())
            .output();
    }
    #[cfg(windows)]
    crate::windows::eject(&disc.device);
}

/// The files of a disc with their sizes, without what is there to get round
/// a copy protection.
fn files_of(folder: &Path) -> Result<Vec<(PathBuf, u64)>, InstallError> {
    let mut files = Vec::new();
    let mut entries = fs::read_dir(folder)
        .and_then(Iterator::collect::<io::Result<Vec<_>>>)
        .map_err(read_error(folder))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        if is_crack(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let kind = entry.file_type().map_err(read_error(&path))?;
        // Links are neither: a disc shows nothing outside itself.
        if kind.is_dir() {
            files.extend(files_of(&path)?);
        } else if kind.is_file() {
            let size = entry.metadata().map_err(read_error(&path))?.len();
            files.push((path, size));
        }
    }
    Ok(files)
}

fn size_below(folder: &Path) -> u64 {
    files_of(folder).map_or(0, |files| files.iter().map(|(_, size)| size).sum())
}

fn enough_space(folder: &Path, needed: u64) -> Result<(), InstallError> {
    match free_space(folder) {
        Some(free) if free < needed => Err(InstallError::NoSpace { needed, free }),
        _ => Ok(()),
    }
}

fn read_some(source: &mut File, piece: &mut [u8]) -> io::Result<usize> {
    loop {
        match source.read(piece) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            other => return other,
        }
    }
}

fn read_error(path: &Path) -> impl Fn(io::Error) -> InstallError + '_ {
    |source| InstallError::Read {
        path: path.to_owned(),
        source,
    }
}

fn progress(done: u64, total: u64) -> Progress {
    Progress {
        step: Step::Unpack,
        done,
        total,
        overall: (done.min(total) as f64 / total.max(1) as f64 * 1000.0) as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc(root: &Path, label: &str, files: &[(&str, &str)]) -> Mounted {
        let place = root.join(label);
        fs::create_dir_all(&place).unwrap();
        for (name, text) in files {
            let file = place.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        Mounted {
            place,
            device: "disk99".into(),
            label: label.into(),
        }
    }

    #[test]
    fn only_discs_are_taken_from_the_lists_of_the_systems() {
        let mac = "/dev/disk3s5 on /System/Volumes/Data (apfs, local, journaled)\n\
            /dev/disk4 on /Volumes/UT2003 (CD 1) (cd9660, local, nodev, read-only)\n\
            /dev/disk5s1 on /Volumes/STICK (msdos, local)\n\
            map auto_home on /System/Volumes/Data/home (autofs, automounted)\n";
        let found = mounts_of_mac(mac);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].device, "disk4");
        assert_eq!(found[0].label, "UT2003 (CD 1)");
        assert_eq!(whole_disk("disk4"), "disk4");
        assert_eq!(whole_disk("disk14s1"), "disk14");

        let linux = "/dev/sr0 /run/media/me/UNREAL\\040II iso9660 ro,nosuid 0 0\n\
            /dev/loop3 /mnt/UT3 udf ro 0 0\n/dev/sda1 / ext4 rw 0 0\n";
        let found = mounts_of_linux(linux, false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].label, "UNREAL II");
        assert_eq!(mounts_of_linux(linux, true).len(), 2);
    }

    #[test]
    fn other_discs_are_never_opened() {
        for label in [
            "UT",
            "UT_GOTY_CD1",
            "UNREAL_GOLD",
            "UT3_RC7",
            "Unreal II",
            "U2_CD2",
        ] {
            assert!(sounds_right(label), "{label}");
        }
        for label in [
            "UTILITIES",
            "Utah 2004",
            "HOLIDAYS",
            "Audio CD",
            "U2 Achtung Baby",
            "",
        ] {
            assert!(!sounds_right(label), "{label}");
        }
        let root = tempfile::tempdir().unwrap();
        let foreign = [("System/UnrealTournament.exe", "")];
        assert_eq!(recognise(&disc(root.path(), "HOLIDAYS", &foreign)), None);
    }

    #[test]
    fn games_are_told_by_what_is_on_the_disc() {
        let root = tempfile::tempdir().unwrap();
        let told = |label: &str, files: &[(&str, &str)]| {
            recognise(&disc(root.path(), label, files))
                .map(|found| (found.game, found.way, found.number))
        };
        let autorun = ("AutoRun.inf", "[autorun]");
        assert_eq!(
            told(
                "UT2003_CD1",
                &[("SYSTEM/MANIFEST.INI", "[Setup]\r\nProduct=UT2003\r\n")]
            ),
            Some(("ut2003", Way::Files, Some(1)))
        );
        assert_eq!(
            told("UT2003_CD3", &[autorun]),
            Some(("ut2003", Way::Files, Some(3)))
        );
        assert_eq!(told("UT3_RC7", &[autorun]), Some(("ut3", Way::Files, None)));
        assert_eq!(
            told("UT2004", &[autorun]),
            Some(("ut2004", Way::Catalog, None))
        );
        assert_eq!(
            told(
                "UT_GOTY_CD1",
                &[autorun, ("System/UnrealTournament.exe", "")]
            ),
            Some(("ut99", Way::Catalog, None))
        );
        assert_eq!(
            told("UNREAL_GOLD", &[autorun, ("SYSTEM/UNREAL.EXE", "")]),
            Some(("unreal", Way::Catalog, None))
        );
        assert_eq!(
            told(
                "UT",
                &[("SYSTEM.CNF", "BOOT2 = cdrom0:\\SLUS_200.34;1\r\n")]
            ),
            Some(("ps2", Way::Image, None))
        );
        // Sounds right and is nothing: pictures of a holiday in 2003.
        assert_eq!(told("Unreal 2003", &[("beach.jpg", "")]), None);
        assert_eq!(
            told(
                "UT_OTHER",
                &[("SYSTEM.CNF", "BOOT2 = cdrom0:\\SLES_123.45;1")]
            ),
            None
        );
    }

    #[test]
    fn the_next_disc_is_asked_for_until_all_are_there() {
        let data = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let manifest = "[Setup]\nProduct=UT2003\n[GameGroup]\n\
            File=(Src=System\\UT2003.exe,Size=1,CD=1)\n\
            File=(Src=Maps\\A.ut2,Size=1,CD=2)\n\
            File=(Src=Sounds\\B.uax,Size=1,CD=3)\n";
        let first = [
            ("System/Manifest.ini", manifest),
            ("System/UT2003.exe", "1"),
            ("Crack/UT2003.exe", "no"),
        ];
        let autorun = ("autorun.inf", "");
        let discs = [
            recognise(&disc(
                root.path(),
                "UT2003_CD2",
                &[autorun, ("Maps/A.ut2", "2")],
            )),
            recognise(&disc(root.path(), "UT2003_CD1", &first)),
            recognise(&disc(
                root.path(),
                "UT2003_CD3",
                &[autorun, ("Sounds/B.uax", "3")],
            )),
        ];
        let mut asked = Vec::new();
        for inserted in discs {
            let mut last = 0;
            let to = read_files(
                &inserted.unwrap(),
                data.path(),
                &Cancel::default(),
                &mut |now| last = now.overall,
            )
            .unwrap();
            assert_eq!(last, 1000);
            assert!(!to.join("Crack").exists());
            asked.push(missing("ut2003", &already_read(data.path(), "ut2003")));
        }
        assert_eq!(
            asked,
            [Missing::Disc(1), Missing::Disc(3), Missing::Nothing]
        );
    }

    #[test]
    fn a_stopped_disc_leaves_nothing() {
        let data = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let inserted = recognise(&disc(root.path(), "UT3", &[("autorun.inf", "x")])).unwrap();
        let cancel = Cancel::default();
        cancel.now();
        let stopped = read_files(&inserted, data.path(), &cancel, &mut |_| ());
        assert!(matches!(stopped, Err(InstallError::Cancelled)));
        let folder = folder_for(data.path(), "ut3");
        assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
    }

    #[test]
    fn the_folder_of_a_game_is_always_below_the_one_for_discs() {
        let data = Path::new("/data");
        let all = data.join(READ_DIR_NAME);
        assert_eq!(folder_for(data, "ut3"), all.join("ut3"));
        for name in ["", ".", "..", "../..", "/", "/tmp", "a/b", "a\\b", "ut3/.."] {
            let folder = folder_for(data, name);
            assert_eq!(folder.parent(), Some(all.as_path()), "{name:?}");
            assert_eq!(folder, all.join("_"), "{name:?}");
        }
    }

    #[test]
    fn an_image_is_as_long_as_the_disc_says() {
        let root = tempfile::tempdir().unwrap();
        let device = root.path().join("device");
        let mut bytes = vec![7; 20 * SECTOR as usize];
        let volume = 16 * SECTOR as usize;
        bytes[volume..volume + 6].copy_from_slice(b"\x01CD001");
        bytes[volume + 80..volume + 84].copy_from_slice(&18u32.to_le_bytes());
        fs::write(&device, &bytes).unwrap();
        let to = root.path().join("new/disc.iso");
        let cancel = Cancel::default();
        read_image_from(&device, &to, None, &cancel, &mut |_| ()).unwrap();
        assert_eq!(fs::read(&to).unwrap(), bytes[..18 * SECTOR as usize]);
        // More than there is: damaged, and nothing stays.
        let size = Some(30 * SECTOR);
        assert!(read_image_from(&device, &to, size, &cancel, &mut |_| ()).is_err());
        assert!(!to.exists());
    }
}
