// SPDX-License-Identifier: GPL-3.0-only

//! Setting up an emulator and starting a game with it.
//!
//! Everything of ours is in one folder: the emulators, their settings and the
//! saves. The user's games and system files stay where they are and are only
//! read; Deck16 remembers their places.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;

use super::picture::Picture;
use super::port::Port;
use super::recognise::{identify, playstation2_region, Found, SystemFile};
use super::{emulators, Build, Emulator};
use crate::controls::{flycast_mapping, Profile};
use crate::extract::{extract_archive_watched, ExtractLimits};
use crate::install::common::{can_translate, fetch_from, write_error, Scratch, Turn};
use crate::install::{Cancel, InstallError, Progress, Step, DOWNLOADS_DIR_NAME};
use crate::platform::{Arch, Os};
use crate::play::{launch, PlayError};
use crate::screen::{with_value, Area, OnScreen, Screen};
use crate::versions;

/// Where the places of the user's files are kept.
pub const FILE_NAME: &str = "consoles.json";
/// The folder with the emulators and everything that belongs to them.
pub const DIR_NAME: &str = "emulators";
/// In there, what was unpacked from archives the user brought.
pub(crate) const GAMES_DIR_NAME: &str = "games";
/// How deep folders in a folder are looked into.
const MOST_FOLDERS: u8 = 8;
/// Files looked at in one folder the user drops.
const MOST_FILES: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Game {
    path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    begins: Option<u64>,
}

/// Where the user's games and system files are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consoles {
    #[serde(default)]
    games: BTreeMap<String, Game>,
    #[serde(default)]
    files: BTreeMap<SystemFile, PathBuf>,
    /// Titles with a port that the user plays with the emulator instead.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    emulator_rather: BTreeSet<String>,
    /// Titles the user wants in the picture of the console, not a sharper one.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    plain: BTreeSet<String>,
    /// Titles the user wants sharper where that is too much for every chip, see
    /// [`COSTLY`].
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    sharper: BTreeSet<String>,
    /// Titles drawn as sharp as can be, among those drawn sharper.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    finest: BTreeSet<String>,
}

/// The endings of discs and system files that are looked for when they moved.
const MOVABLE: [&str; 12] = [
    "iso", "xiso", "chd", "cue", "gdi", "cdi", "img", "raw", "bin", "rom", "mdf", "sfo",
];
/// Folders in which programs are built. They are full of files, and none is
/// a disc.
const NO_DISCS: [&str; 2] = ["target", "node_modules"];
/// How long the search may take: somebody waits for the page meanwhile.
const LONGEST_SEARCH: std::time::Duration = std::time::Duration::from_secs(5);

/// Held while the list is read, changed and written, so that no change is
/// written over by another.
static CHANGING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The nearest folder above a file that is still there. `None`: that is the
/// home itself or something above it, too much to look through.
fn room_of(path: &Path) -> Option<PathBuf> {
    let room = path.ancestors().skip(1).find(|folder| folder.is_dir())?;
    let home = ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(std::env::var_os)
        .any(|home| Path::new(&home).starts_with(room));
    // `/Volumes` holds every disk there is.
    (!home && room.components().count() > 2).then(|| room.to_owned())
}

/// What the user wants of an emulator.
struct Wishes<'a> {
    profile: &'a Profile,
    player: &'a str,
    /// What the controller calls itself, if there is one.
    pad: Option<&'a str>,
    /// How finely it is drawn, see [`SHARPER`].
    picture: Picture,
    /// The pictures a second in a corner. `None`: that is not up to Deck16.
    fps: Option<bool>,
}

/// The emulators that can draw more than the console did, at the pace the
/// games have anyway.
const SHARPER: [&str; 3] = ["xemu", "pcsx2", "flycast"];

/// The emulators that can as well, but need a strong graphics chip for it: on
/// others the picture of the console until the user wants more.
const COSTLY: [&str; 2] = ["rpcs3", "xenia"];

/// The emulators whose games know a controller and nothing else, and that
/// lay no key onto its buttons, see [`keyboard_stands_in`].
const ONLY_PADS: [&str; 2] = ["xemu", "xenia"];

fn costly(title: &str) -> bool {
    Emulator::for_title(title).is_some_and(|emulator| COSTLY.contains(&emulator.id.as_str()))
}

/// How many times as fine such a one draws in the middle level. With what
/// Intel builds into its processors only as fine as the console: Unreal
/// Tournament 3 of the PS3 showed 31 pictures a second that way on a UHD
/// 620, and 17 drawn twice as fine.
fn costly_balanced(modest: bool) -> u32 {
    if modest {
        1
    } else {
        2
    }
}

/// Whether the graphics chip here has enough to spare for them. Measured
/// with an M1 Pro of 16 cores: Unreal Tournament 3 of both consoles, drawn
/// twice as fine, keeps its 60 in a fight and takes 6 to 11 of the 16
/// milliseconds it has for a picture. The plain chips have 7 to 10 cores.
/// Elsewhere the memory of the card says it, as nobody sells a weak one with
/// so much.
fn strong_graphics() -> bool {
    static IS: OnceLock<bool> = OnceLock::new();
    *IS.get_or_init(|| {
        #[cfg(not(target_os = "macos"))]
        const ENOUGH: u64 = 7 * 1024 * 1024 * 1024;
        #[cfg(target_os = "macos")]
        return {
            let mut ask = Command::new("/usr/sbin/ioreg");
            let answer = ask.args(["-rc", "AGXAccelerator", "-d", "1"]).output();
            answer
                .is_ok_and(|answer| graphics_cores(&String::from_utf8_lossy(&answer.stdout)) >= 14)
        };
        #[cfg(windows)]
        return crate::windows::graphics_memory().is_some_and(|bytes| bytes >= ENOUGH);
        #[cfg(not(any(windows, target_os = "macos")))]
        return (0..4).any(|card| {
            let file = format!("/sys/class/drm/card{card}/device/mem_info_vram_total");
            fs::read_to_string(file)
                .ok()
                .and_then(|bytes| bytes.trim().parse::<u64>().ok())
                .is_some_and(|bytes| bytes >= ENOUGH)
        });
    })
}

/// How many cores the graphics chip of a Mac has, out of what `ioreg` says.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn graphics_cores(answer: &str) -> u32 {
    let line = answer
        .lines()
        .find(|line| line.contains("\"gpu-core-count\""));
    line.and_then(|line| line.rsplit('=').next()?.trim().parse().ok())
        .unwrap_or_default()
}

/// What came of the files a user brought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// Something for this title.
    For(String),
    /// A game for a console, but none Deck16 has a page for.
    Other(String),
}

/// How far a title is from being played.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TitleState {
    pub title: &'static str,
    /// The emulator that runs it.
    pub emulator: &'static str,
    /// The name of the user's file with the game, if there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    /// The system files it needs, and whether they are there.
    pub files: Vec<(SystemFile, bool)>,
    /// The emulator is set up.
    pub ready: bool,
    /// Setting up also fetches the console's system software from its maker.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub system_software: bool,
    /// The key that opens the emulator's own menu while the game runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_key: Option<&'static str>,
    /// It runs as a port for Windows, built from the user's disc.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub port: bool,
    /// The port is built already, but before Deck16 improved it: it plays,
    /// and setting it up builds it once more.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
    /// The port in use is the build from before: the improved one could not
    /// be made on this machine.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    /// The port comes ready to run: setting it up takes a minute, and its
    /// settings are in the game's own menu.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub finished: bool,
    /// The other way to play it, which the user may try instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also: Option<&'static str>,
    /// Another release of its port that the user brought.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tried: Option<super::trial::TriedState>,
    /// The older build of its port that stayed beside a newer release.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub former: Option<super::port::Former>,
    /// How finely it is drawn can be chosen.
    pub levels: bool,
    /// What is chosen, unless the player set it in the game itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<Picture>,
    /// The way it is played here takes a controller and nothing else.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub needs_pad: bool,
}

impl TitleState {
    /// Nothing is left for the user to bring.
    pub fn complete(&self) -> bool {
        self.game.is_some() && self.files.iter().all(|(_, there)| *there)
    }
}

impl Consoles {
    /// What is remembered. Damage means that nothing is.
    pub fn load(data_dir: &Path) -> Self {
        fs::read(data_dir.join(FILE_NAME))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Changes what is remembered. The only way to do so: several may want
    /// to at the same time.
    pub fn change(data_dir: &Path, change: impl FnOnce(&mut Self)) -> io::Result<()> {
        let _alone = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
        let mut consoles = Self::load(data_dir);
        change(&mut consoles);
        consoles.save(data_dir)
    }

    /// Takes over the games and system files that `other` found since it
    /// was the same as `before`.
    pub fn take_over(&mut self, other: &Self, before: &Self) {
        for (title, game) in &other.games {
            if before.games.get(title) != Some(game) {
                self.games.insert(title.clone(), game.clone());
            }
        }
        for (file, place) in &other.files {
            if before.files.get(file) != Some(place) {
                self.files.insert(*file, place.clone());
            }
        }
    }

    /// The same for what was only somewhere else: what was changed or
    /// removed meanwhile stays as it is now.
    pub fn follow(&mut self, found: &Self, before: &Self) {
        for (title, game) in &mut self.games {
            if let (Some(new), true) = (
                found.games.get(title),
                before.games.get(title) == Some(game),
            ) {
                *game = new.clone();
            }
        }
        for (file, place) in &mut self.files {
            if let (Some(new), true) =
                (found.files.get(file), before.files.get(file) == Some(place))
            {
                *place = new.clone();
            }
        }
    }

    fn save(&self, data_dir: &Path) -> io::Result<()> {
        fs::create_dir_all(data_dir)?;
        let temporary = data_dir.join("consoles.json.tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        crate::patient::rename(&temporary, data_dir.join(FILE_NAME))
    }

    /// Looks through files, and the files in folders, and remembers what can
    /// be used. `None`: nothing for a console is among them. `in_view` is the
    /// title the user is looking at.
    pub fn take(&mut self, files: &[PathBuf], in_view: Option<&str>) -> Option<Taken> {
        let mut title = None;
        let mut other = None;
        let mut systems: BTreeMap<SystemFile, PathBuf> = BTreeMap::new();
        for file in with_folders(files) {
            // What cannot be read is nothing for us.
            let Ok(Some((found, path))) = identify(&file) else {
                continue;
            };
            match found {
                Found::Game {
                    title: found,
                    begins,
                    ..
                } => {
                    self.games.insert(found.to_owned(), Game { path, begins });
                    title.get_or_insert(found);
                }
                Found::OtherGame { name, .. } => {
                    other.get_or_insert(name);
                }
                Found::System { file } => {
                    // Of several, one that speaks a language of the West.
                    let better = systems.get(&file).is_none_or(|before| {
                        file == SystemFile::PlayStation2Bios
                            && playstation2_region(before) == Some('J')
                            && playstation2_region(&path) != Some('J')
                    });
                    if better {
                        systems.insert(file, path);
                    }
                }
            }
        }
        let first = systems.keys().next().copied();
        self.files.extend(systems);
        if let Some(title) = title {
            return Some(Taken::For(title.to_owned()));
        }
        if let Some(file) = first {
            return Some(Taken::For(self.title_for(file, in_view)?.to_owned()));
        }
        other.map(Taken::Other)
    }

    /// Looks for discs and system files that are no longer where they were:
    /// the user moved or renamed them, or a folder above them. Only below
    /// the nearest folder that is still there, and never through the whole
    /// home. What a file is counts, not its name. Answers whether one was
    /// found.
    pub fn find_moved(&mut self) -> bool {
        let gone = |path: &Path| !path.exists();
        let lost: Vec<PathBuf> = (self.games.values().map(|game| &game.path))
            .chain(self.files.values())
            .filter(|path| gone(path))
            .cloned()
            .collect();
        let mut rooms: Vec<PathBuf> = lost.iter().filter_map(|path| room_of(path)).collect();
        rooms.sort();
        rooms.dedup();
        // One inside another is looked through with it.
        let all = rooms.clone();
        rooms.retain(|room| {
            !all.iter()
                .any(|other| other != room && room.starts_with(other))
        });
        let mut again = false;
        let until = std::time::Instant::now() + LONGEST_SEARCH;
        for file in nearest_first(rooms, until) {
            if std::time::Instant::now() > until {
                break;
            }
            let ending = file.extension().map(|end| end.to_ascii_lowercase());
            if !ending.is_some_and(|end| MOVABLE.iter().any(|known| end == *known)) {
                continue;
            }
            match identify(&file) {
                Ok(Some((Found::Game { title, begins, .. }, path))) => {
                    if let Some(game) = self.games.get_mut(title).filter(|game| gone(&game.path)) {
                        *game = Game { path, begins };
                        again = true;
                    }
                }
                Ok(Some((Found::System { file }, path))) => {
                    if let Some(place) = self.files.get_mut(&file).filter(|place| gone(place)) {
                        *place = path;
                        again = true;
                    }
                }
                _ => {}
            }
        }
        again
    }

    /// The title a system file is most likely meant for.
    fn title_for<'a>(&self, file: SystemFile, in_view: Option<&'a str>) -> Option<&'a str>
    where
        'static: 'a,
    {
        let emulator = emulators().iter().find(|emulator| {
            emulator.needs.contains(&file)
                || (file == SystemFile::DreamcastBios && emulator.id == "flycast")
        })?;
        let titles = || emulator.titles.iter().map(String::as_str);
        in_view
            .filter(|title| titles().any(|known| known == *title))
            .or_else(|| titles().find(|title| self.games.contains_key(*title)))
            .or_else(|| titles().next())
    }

    /// The file of a title, whether it is still there or not.
    pub(crate) fn game_file(&self, title: &str) -> Option<&Path> {
        self.games.get(title).map(|game| game.path.as_path())
    }

    /// Every file that is remembered, whether it is still there or not.
    pub fn places(&self) -> impl Iterator<Item = &Path> {
        let games = self.games.values().map(|game| game.path.as_path());
        games.chain(self.files.values().map(PathBuf::as_path))
    }

    /// Everything else that is remembered.
    pub(super) fn all_files_but<'a>(&'a self, title: &'a str) -> impl Iterator<Item = &'a Path> {
        let others = self.games.iter().filter(move |(name, _)| *name != title);
        let games = others.map(|(_, game)| game.path.as_path());
        games.chain(self.files.values().map(PathBuf::as_path))
    }

    pub(super) fn forget(&mut self, title: &str) {
        self.games.remove(title);
    }

    /// The port a title is played with here, unless the user chose its
    /// emulator.
    pub fn port_of(&self, title: &str) -> Option<&'static Port> {
        Port::for_title(title).filter(|_| !self.emulator_rather.contains(title))
    }

    /// Plays a title that has a port with the port, or with its emulator.
    pub fn choose_port(&mut self, title: &str, port: bool) {
        if port {
            self.emulator_rather.remove(title);
        } else if Port::for_title(title).is_some() {
            self.emulator_rather.insert(title.to_owned());
        }
    }

    /// Whether a title is drawn sharper than on the console.
    fn sharp(&self, title: &str) -> bool {
        self.sharper.contains(title)
            || (!self.plain.contains(title) && (!costly(title) || strong_graphics()))
    }

    /// How finely the emulator draws a title.
    fn picture(&self, title: &str) -> Picture {
        match self.sharp(title) {
            false => Picture::Original,
            true if self.finest.contains(title) => Picture::Maximum,
            true => Picture::Balanced,
        }
    }

    pub fn choose_picture(&mut self, title: &str, picture: Picture) {
        self.choose_sharp(title, picture != Picture::Original);
        if picture == Picture::Maximum {
            self.finest.insert(title.to_owned());
            // Also where the graphics chip is not known as a strong one.
            self.sharper.insert(title.to_owned());
        } else {
            self.finest.remove(title);
        }
    }

    /// Draws a title sharper than the console did, or just like it.
    fn choose_sharp(&mut self, title: &str, sharp: bool) {
        self.plain.remove(title);
        self.sharper.remove(title);
        if self.sharp(title) != sharp {
            let titles = if sharp {
                &mut self.sharper
            } else {
                &mut self.plain
            };
            titles.insert(title.to_owned());
        }
    }

    /// The user's game for a title, as they know it: the file, or the
    /// folder if the game is one. To show it to them where it lies.
    pub fn place_of(&self, title: &str) -> Option<PathBuf> {
        let game = self.games.get(title).filter(|game| game.path.is_file())?;
        let folder = super::recognise::playstation3_folder(&game.path);
        Some(folder.unwrap_or(&game.path).to_owned())
    }

    /// Every title that can be played on this machine.
    pub fn titles(&self, data_dir: &Path) -> Vec<TitleState> {
        emulators()
            .iter()
            .filter_map(|emulator| {
                Some((emulator, emulator.build(Os::current(), Arch::current())?))
            })
            .flat_map(|(emulator, build)| {
                let ready = is_ready(emulator, build, data_dir);
                emulator.titles.iter().map(move |title| {
                    let port = Port::for_title(title);
                    let used = self.port_of(title);
                    let state = TitleState {
                        title,
                        emulator: &emulator.name,
                        game: self
                            .games
                            .get(title)
                            .filter(|game| game.path.is_file())
                            .and_then(|game| {
                                // A game that is a folder is called like it.
                                let folder = super::recognise::playstation3_folder(&game.path);
                                folder.unwrap_or(&game.path).file_name()
                            })
                            .map(|name| name.to_string_lossy().into_owned()),
                        files: emulator
                            .needs
                            .iter()
                            .map(|file| (*file, self.file(*file).is_some()))
                            .collect(),
                        ready,
                        system_software: emulator.firmware.is_some(),
                        menu_key: emulator.menu_key.as_deref(),
                        port: false,
                        again: false,
                        kept: false,
                        finished: false,
                        also: port.map(|port| port.name),
                        tried: None,
                        former: None,
                        levels: SHARPER.iter().chain(&COSTLY).any(|id| *id == emulator.id),
                        level: Some(self.picture(title)),
                        needs_pad: ONLY_PADS.contains(&emulator.id.as_str())
                            && !keyboard_stands_in(),
                    };
                    match used {
                        Some(port) => TitleState {
                            emulator: port.name,
                            files: Vec::new(),
                            // One from before Deck16 improved it plays too.
                            ready: port.is_playable(data_dir),
                            again: port.is_older(data_dir),
                            kept: port.is_kept(data_dir),
                            finished: port.comes_finished(data_dir),
                            system_software: false,
                            // Its own settings, in the game.
                            menu_key: (!port.plays_finished(data_dir)).then_some("F1"),
                            port: true,
                            also: Some(&emulator.name),
                            levels: true,
                            level: port.picture(data_dir),
                            tried: super::trial::state(title, data_dir),
                            former: port.former(data_dir),
                            // The ports take mouse and keyboard as well.
                            needs_pad: false,
                            ..state
                        },
                        None => state,
                    }
                })
            })
            .collect()
    }

    fn file(&self, file: SystemFile) -> Option<&Path> {
        self.files
            .get(&file)
            .map(PathBuf::as_path)
            .filter(|path| path.is_file())
    }

    /// Starts a title. Its emulator has to be set up.
    /// `on` is the screen its window goes on, and with it the full screen:
    /// the one Deck16 is on. `None`: where the emulator likes. `pad`: what
    /// the controller calls itself, if there is one.
    pub fn play(
        &self,
        title: &str,
        data_dir: &Path,
        screen: Screen,
        on: Option<OnScreen>,
        pad: Option<&str>,
    ) -> Result<Child, PlayError> {
        let missing = || PlayError::NotInstalled(title.to_owned());
        if let Some(port) = self.port_of(title) {
            let disc = self.games.get(title).filter(|game| game.path.is_file());
            let disc = disc.ok_or_else(|| PlayError::NoData(title.to_owned()))?;
            return port.play(data_dir, &disc.path, screen);
        }
        let emulator = Emulator::for_title(title).ok_or_else(missing)?;
        let build = emulator
            .build(Os::current(), Arch::current())
            .filter(|build| is_ready(emulator, build, data_dir))
            .ok_or_else(missing)?;
        let game = self
            .games
            .get(title)
            .filter(|game| game.path.is_file())
            .ok_or_else(|| PlayError::NoData(title.to_owned()))?;
        if emulator.needs.iter().any(|file| self.file(*file).is_none()) {
            return Err(PlayError::NoData(title.to_owned()));
        }
        let mut program = program_in_use(emulator, build, data_dir);
        let mut surroundings = Vec::new();
        // The main screen is where it goes by itself.
        let other = on.filter(|on| (on.area.left, on.area.top) != (0, 0));
        let elsewhere =
            |on: OnScreen| crate::early_pads::elsewhere(&emulator.id, &program, data_dir, on.area);
        let instead = other
            .and_then(elsewhere)
            .or_else(|| crate::early_pads::with_mouse(&emulator.id, &program, data_dir));
        if let Some((copy, with)) = instead {
            program = copy;
            surroundings = with;
        }
        let data = saves_dir(emulator, data_dir);
        let controls = crate::controls::Controls::load(data_dir);
        let player = Self::player_name(data_dir);
        let profile = controls.for_game(title);
        self.write_settings(
            emulator,
            &data,
            &program,
            Wishes {
                profile,
                player: &player,
                pad,
                picture: self.picture(title),
                fps: Some(crate::fine::shows_fps(data_dir, title)),
            },
        )
        .and_then(|()| place_window(emulator, &data, &program, on))
        .map_err(|source| PlayError::CannotStart {
            path: data.clone(),
            source,
        })?;
        if emulator.id == "xemu" {
            // It plays without either as well.
            let _ = super::xbox::mend(&program);
            let _ = super::xbox::keep(&data);
        }
        let mut command = Command::new(&program);
        let mut arguments = arguments(emulator, &data, game, screen);
        let later = cfg!(target_os = "macos") && build.game_later;
        if later {
            arguments.truncate(arguments.len() - emulator.start.game.len());
        }
        command.args(arguments);
        if let Some(folder) = program.parent() {
            command.current_dir(folder);
        }
        for (name, value) in environment(Os::current(), &data) {
            command.env(name, value);
        }
        if cfg!(target_os = "linux") && emulator.id == "flycast" {
            // Its files say the buttons as the system numbers them, see
            // `linux_pads`; SDL reading a controller itself has other numbers.
            command.env("SDL_JOYSTICK_HIDAPI", "0");
        }
        command.envs(crate::early_pads::catching(&emulator.id));
        command.envs(surroundings);
        // This one has no counter of its own; the Mac brings one.
        crate::wine::show_pictures(
            emulator.id == "xenia" && crate::fine::shows_fps(data_dir, title),
        );
        crate::wine::count_pictures(&mut command);
        #[cfg(target_os = "linux")]
        crate::play::by_way_of_x11(&mut command);
        let child = launch(command)?;
        if later {
            hand_over(child.id(), program, game.path.clone());
        }
        Ok(child)
    }

    /// Sets keys of parts of RPCS3's `config.yml`. A file that is not there
    /// yet gets only these; RPCS3 fills in the rest.
    fn rpcs3_config(file: &Path, values: &[(&str, &str, &str)]) -> io::Result<()> {
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        for (part, key, value) in values {
            let head = format!("{part}:");
            let start = match lines.iter().position(|line| *line == head) {
                Some(at) => at + 1,
                None => {
                    lines.push(head);
                    lines.len()
                }
            };
            let end = lines[start..]
                .iter()
                .position(|line| !line.starts_with(' '))
                .map_or(lines.len(), |offset| start + offset);
            let wanted = format!("  {key}: {value}");
            let prefix = format!("  {key}:");
            match lines[start..end]
                .iter()
                .position(|line| line.starts_with(&prefix))
            {
                Some(index) => lines[start + index] = wanted,
                None => lines.insert(start, wanted),
            }
        }
        let new = lines.join("\n") + "\n";
        if new != text {
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::write(file, new)?;
        }
        Ok(())
    }

    /// The name for a console profile: the user's player name in Deck16, as
    /// far as a console would take it, or Deck16's.
    fn player_name(data_dir: &Path) -> String {
        let chosen = crate::style::Styles::load(data_dir)
            .profile
            .name
            .unwrap_or_default();
        let name: String = chosen
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == ' ')
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .trim_start_matches(|c: char| !c.is_ascii_alphabetic())
            .chars()
            .take(15)
            .collect::<String>()
            .trim_end()
            .to_owned();
        if super::xenia_profile::valid(&name) {
            name
        } else {
            super::xenia_profile::NAME.to_owned()
        }
    }

    /// The few settings Deck16 decides. All others are left to the user, who
    /// can change them in the emulator.
    fn write_settings(
        &self,
        emulator: &Emulator,
        data: &Path,
        program: &Path,
        Wishes {
            profile,
            player,
            pad,
            picture,
            fps,
        }: Wishes,
    ) -> io::Result<()> {
        fs::create_dir_all(data)?;
        let of = |original, balanced, maximum| match picture {
            Picture::Original => original,
            Picture::Balanced => balanced,
            Picture::Maximum => maximum,
        };
        let twice = costly_balanced(crate::card::is_modest());
        // Of the console's 480 lines, or a few less.
        let times = of("1", "3", "5");
        match emulator.id.as_str() {
            "xemu" => {
                let path = |file: PathBuf| quoted(&file);
                let known = |file| self.file(file).map(Path::to_owned).unwrap_or_default();
                let mut values = vec![
                    ("general", "show_welcome", "false".to_owned()),
                    // The games are held up by its processor, so three times
                    // the console's picture costs them nothing. What Intel
                    // builds into its processors is not up to that: Unreal
                    // Championship showed 15 pictures a second with it on a
                    // UHD 620, and 39 in the size of the console.
                    (
                        "display.quality",
                        "surface_scale",
                        of("1", if crate::card::is_modest() { "1" } else { "3" }, "5").to_owned(),
                    ),
                    // No bar of menus over the game whenever the mouse
                    // moves. F1 still opens xemu's menu with everything.
                    ("display.ui", "show_menubar", "false".to_owned()),
                    ("general.updates", "check", "false".to_owned()),
                    (
                        "sys.files",
                        "bootrom_path",
                        path(known(SystemFile::XboxBootRom)),
                    ),
                    (
                        "sys.files",
                        "flashrom_path",
                        path(known(SystemFile::XboxBios)),
                    ),
                    ("sys.files", "hdd_path", path(data.join("xbox_hdd.qcow2"))),
                    ("sys.files", "eeprom_path", path(data.join("eeprom.bin"))),
                ];
                if cfg!(windows) {
                    // With this beside it, xemu keeps its cache there too and
                    // not among the files of a copy the user has.
                    let mark = program.with_file_name("xemu.toml");
                    if !mark.exists() {
                        fs::write(mark, "")?;
                    }
                }
                const KEYS: &str = "input.keyboard_controller_scancode_map";
                values.extend(XEMU_KEYS.map(|(key, code)| (KEYS, key, code.to_string())));
                let file = data.join("xemu.toml");
                change(&file, "", &values)?;
                xemu_port(&file, pad.is_some() || !keyboard_stands_in())
            }
            "pcsx2" => {
                let root = data.join("PCSX2");
                let own = root.join("bios");
                fs::create_dir_all(&own)?;
                let bios = self
                    .file(SystemFile::PlayStation2Bios)
                    .unwrap_or(Path::new(""));
                let name = bios.file_name().unwrap_or_default();
                // PCSX2 puts files of its own beside the BIOS. They belong
                // into our folder and not into the user's.
                let folder = match link(bios, &own.join(name)) {
                    Ok(()) => own,
                    Err(_) => bios.parent().unwrap_or(Path::new("")).to_owned(),
                };
                let mut values = vec![
                    ("UI", "SettingsVersion", "1".to_owned()),
                    ("UI", "SetupWizardIncomplete", "false".to_owned()),
                    ("UI", "ConfirmShutdown", "false".to_owned()),
                    ("AutoUpdater", "CheckAtStartup", "false".to_owned()),
                    ("EmuCore", "WarnAboutUnsafeSettings", "false".to_owned()),
                    ("EmuCore/GS", "upscale_multiplier", times.to_owned()),
                    // Unreal Tournament draws further up than PCSX2 shows
                    // otherwise, and lost the upper edge of its picture.
                    ("EmuCore/GS", "pcrtc_overscan", "true".to_owned()),
                    ("Folders", "Bios", folder.to_string_lossy().into_owned()),
                    ("Filenames", "BIOS", name.to_string_lossy().into_owned()),
                ];
                if let Some(fps) = fps {
                    values.push(("EmuCore/GS", "OsdShowFPS", fps.to_string()));
                    // Hardly to be read on the sharp screen of a Mac.
                    if cfg!(target_os = "macos") {
                        values.push(("EmuCore/GS", "OsdScale", "200".to_owned()));
                    }
                }
                // The controller as its profile lays it out.
                values.extend(
                    crate::controls::pcsx2_pad(profile)
                        .into_iter()
                        .map(|(key, value)| ("Pad1", key, value)),
                );
                // A USB keyboard and mouse beside the controller, as the
                // games of a PS2 that know them, Unreal Tournament among
                // them, take them. The mouse is caught while the game runs.
                values.extend([
                    ("USB1", "Type", "hidkbd".to_owned()),
                    ("USB2", "Type", "hidmouse".to_owned()),
                    ("USB2", "hidmouse_Pointer", "Pointer-0".to_owned()),
                    (
                        "USB2",
                        "hidmouse_LeftButton",
                        "Pointer-0/LeftButton".to_owned(),
                    ),
                    (
                        "USB2",
                        "hidmouse_RightButton",
                        "Pointer-0/RightButton".to_owned(),
                    ),
                    (
                        "USB2",
                        "hidmouse_MiddleButton",
                        "Pointer-0/MiddleButton".to_owned(),
                    ),
                ]);
                // Formatted memory cards, so that a game does not ask at its
                // first start whether to format one. A card PCSX2 made and
                // nobody formatted holds nothing and is replaced.
                for slot in ["Mcd001.ps2", "Mcd002.ps2"] {
                    let card = root.join("memcards").join(slot);
                    if super::ps2_card::is_erased(&card) {
                        fs::remove_file(&card)?;
                    }
                    super::ps2_card::ensure(&card)?;
                }
                // Unreal Tournament waits for the screen twice before it
                // shows a new picture: 25 a second on a disc from Europe,
                // 30 on one from America, on a machine that could do twice
                // as many. PCSX2 brings a patch for each disc that lets it
                // wait once; it is switched on here, for that disc alone.
                for (disc, patch) in PCSX2_EVERY_PICTURE {
                    let file = root.join("gamesettings").join(format!("{disc}.ini"));
                    // Where that cannot be written, the game runs as the
                    // disc has it.
                    let _ = pcsx2_patch(&file, patch);
                }
                let file = root.join("inis").join("PCSX2.ini");
                change(&file, PCSX2_CONTROLS, &values)?;
                pcsx2_second(&file, crate::controls::pcsx2_jump(profile))
            }
            "rpcs3" => {
                if cfg!(windows) {
                    lay_icons(program, &rpcs3_home(Os::current(), data))?;
                }
                // Asks nothing and looks for nothing new by itself. Without
                // its own windows around the game it has little to ask anyway.
                let home = rpcs3_home(Os::current(), data);
                let values = [
                    ("main_window", "infoBoxEnabledWelcome", "false".to_owned()),
                    ("main_window", "confirmationBoxExitGame", "false".to_owned()),
                    ("Meta", "checkUpdateStart", "false".to_owned()),
                    // Escape belongs to the game. With its keys on, RPCS3
                    // leaves the full screen at the same time.
                    ("GSFrame", "disableKbHotkeys", "true".to_owned()),
                ];
                change(
                    &home.join("GuiConfigs").join("CurrentSettings.ini"),
                    "",
                    &values,
                )?;
                // Full screen only when Deck16 asks for it, and gone with
                // the game.
                let settings = rpcs3_settings(Os::current(), &home);
                // What the controllers do lies beside the settings.
                rpcs3_controller(settings.parent().unwrap_or(&home), pad)?;
                // By itself it first makes thousands of general shaders for
                // this. Measured with the graphics of an Intel processor,
                // that takes hours before the first picture, and ten minutes
                // on an M1 Pro. Without them something may be seen a moment
                // later.
                let mode = "Async Recompiler (multi-threaded)";
                Self::rpcs3_config(&settings, &[("Video", "Shader Mode", mode)])?;
                Self::rpcs3_config(
                    &settings,
                    &[
                        ("Miscellaneous", "Start games in fullscreen mode", "false"),
                        ("Miscellaneous", "Exit RPCS3 when process finishes", "true"),
                        // The keyboard and the mouse of a PS3, which UT3
                        // knows, beside the controller.
                        ("Input/Output", "Keyboard", "Basic"),
                        ("Input/Output", "Mouse", "Basic"),
                        // UT3 shows a picture on every second beat of the
                        // screen: 60 of them then instead of 30. It goes by
                        // the clock, so it plays no faster.
                        ("Video", "Vblank Rate", "120"),
                        // In percent of the 720 lines of the console.
                        (
                            "Video",
                            "Resolution Scale",
                            of("100", &(twice * 100).to_string(), "300"),
                        ),
                    ],
                )?;
                // The game asks for every thing whether it can be seen, and
                // RPCS3 waits for each answer. With a UHD 620 that costs more
                // than drawing them all: 32 pictures a second in a match
                // without the questions, and 22 with them.
                if crate::card::is_modest() {
                    let key = "Disable ZCull Occlusion Queries";
                    Self::rpcs3_config(&settings, &[("Video", key, "true")])?;
                }
                // Last: the first time there is no file before that.
                if let Some(fps) = fps {
                    rpcs3_counter(&settings, fps)?;
                }
                Ok(())
            }
            "xenia" => {
                let home = xenia_home(Os::current(), data);
                // Tells nobody what is being played.
                let name = if cfg!(target_os = "macos") {
                    "xenia-edge.config.toml"
                } else {
                    "xenia-canary.config.toml"
                };
                // Someone signed in, so that no game asks for a profile.
                let profile = super::xenia_profile::ensure(&home, player)?;
                let mut values = vec![
                    ("General", "discord", "false".to_owned()),
                    (
                        "Profiles",
                        "logged_profile_slot_0_xuid",
                        format!("\"{profile}\""),
                    ),
                ];
                let twice = twice.to_string();
                let scale = of("1", &twice, "3");
                for key in ["draw_resolution_scale_x", "draw_resolution_scale_y"] {
                    values.push(("GPU", key, scale.to_owned()));
                }
                // The games of this console know a controller and nothing
                // else, so no key presses its buttons. On Windows the keys
                // have another place.
                let keys = keyboard_stands_in();
                let part = if cfg!(windows) {
                    let mode = if keys { "1" } else { "0" };
                    values.push(("HID", "keyboard_mode", mode.to_owned()));
                    "HID.WinKey"
                } else {
                    "HID.Key"
                };
                // The sticks as well: a start without the keyboard empties
                // them, and they have to come back with it.
                values.extend(XENIA_KEYS.iter().chain(&XENIA_WINKEYS).map(|(key, codes)| {
                    let codes = if keys { codes } else { "" };
                    (part, *key, format!("\"{codes}\""))
                }));
                // On a Mac Deck16 can play with the mouse through this file.
                if cfg!(target_os = "macos") {
                    let script = data.join(MOUSE_SCRIPT);
                    fs::write(&script, "")?;
                    values.push(("HID", "input_script", quoted(&script)));
                }
                // Unreal Tournament III at the pace of the computer, not of
                // the console. Beside the patches somebody keeps, not over them.
                let patches = home.join("patches");
                fs::create_dir_all(&patches)?;
                fs::write(patches.join(XENIA_UT3_PATCH.0), XENIA_UT3_PATCH.1)?;
                values.push(("General", "apply_patches", "true".to_owned()));
                change(&home.join(name), "", &values)
            }
            _ => {
                // Flycast does not make the folders above its own.
                let home = flycast_home(Os::current(), data, program);
                fs::create_dir_all(&home)?;
                flycast_controls(&home.join("mappings"), profile)?;
                // The keyboard and the mouse of a Dreamcast in the second
                // and third port, beside the controller: Unreal Tournament
                // takes them as on the PC.
                let mut values = vec![
                    ("input", "device2", "5".to_owned()),
                    ("input", "device3", "6".to_owned()),
                    ("input", "maple_sdl_keyboard", "1".to_owned()),
                    ("input", "maple_sdl_mouse", "2".to_owned()),
                    // The console's processor half again as fast: with its
                    // own pace, matches fall to 40 pictures a second, as
                    // they did back then.
                    ("config", "Sh4Clock", "300".to_owned()),
                    (
                        "config",
                        "rend.Resolution",
                        of("480", "1440", "2400").to_owned(),
                    ),
                ];
                if let Some(fps) = fps {
                    let shown = if fps { "yes" } else { "no" };
                    values.push(("config", "rend.ShowFPS", shown.to_owned()));
                }
                if cfg!(windows) {
                    // Its settings lie beside it there and come anew with
                    // every version. What the player saved does not.
                    let saves = data.join("flycast");
                    fs::create_dir_all(&saves)?;
                    let saves = saves.to_string_lossy().into_owned();
                    values.push(("config", "Dreamcast.VMUPath", saves.clone()));
                    values.push(("config", "Dreamcast.SavestatePath", saves));
                }
                change(&home.join("emu.cfg"), "", &values)
            }
        }
    }
}

/// Lays the window of the emulator where it belongs before it starts. A
/// full screen comes up on the screen of the window.
fn place_window(
    emulator: &Emulator,
    data: &Path,
    program: &Path,
    on: Option<OnScreen>,
) -> io::Result<()> {
    let Some(OnScreen { area, index }) = on else {
        return Ok(());
    };
    let window = crate::screen::console_window(area);
    match emulator.id.as_str() {
        "pcsx2" => {
            let file = data.join("PCSX2").join("inis").join("PCSX2.ini");
            // Its game window opens where its main window was, which is
            // never shown here.
            let place = qt_geometry(window, index);
            let values = [
                ("UI", "DisplayWindowGeometry", place.clone()),
                ("UI", "MainWindowGeometry", place),
            ];
            lay(&file, PCSX2_CONTROLS, &values)
        }
        "flycast" => {
            let values = [
                ("window", "left", window.left.to_string()),
                ("window", "top", window.top.to_string()),
                ("window", "width", window.width.to_string()),
                ("window", "height", window.height.to_string()),
                ("window", "maximized", "no".to_owned()),
            ];
            let home = flycast_home(Os::current(), data, program);
            lay(&home.join("emu.cfg"), "", &values)
        }
        "rpcs3" => {
            // Its game window goes on the screen of this number, in the
            // middle; a full screen as well.
            let home = rpcs3_home(Os::current(), data);
            let values = [("GSFrame", "screen", index.to_string())];
            lay(
                &home.join("GuiConfigs").join("CurrentSettings.ini"),
                "",
                &values,
            )
        }
        "xenia" if cfg!(target_os = "macos") => {
            // XeniOS keeps only where its window was, and opens it in the
            // size of the game's picture with its bar above. Left to
            // itself, it puts it into the upper left corner, partly off
            // the screen.
            let (width, height) = XENIOS_WINDOW;
            let aside =
                |room: u32, taken: u32| i32::try_from(room.saturating_sub(taken) / 2).unwrap_or(0);
            let values = [
                ("window", "maximized", "0".to_owned()),
                (
                    "window",
                    "x",
                    (area.left + aside(area.width, width)).to_string(),
                ),
                (
                    "window",
                    "y",
                    (area.top + aside(area.height, height)).to_string(),
                ),
            ];
            lay(
                &data.join("Library/Preferences/xenia_edge Preferences"),
                "",
                &values,
            )
        }
        _ => Ok(()),
    }
}

/// The size in points XeniOS opens its window in: 720p and its bar.
const XENIOS_WINDOW: (u32, u32) = (1280, 794);

/// A window's place as Qt keeps it (`QWidget::saveGeometry`, version 3),
/// written out as PCSX2 does: Base64. The frame has the title bar above.
fn qt_geometry(window: Area, index: u32) -> String {
    use base64::Engine;
    const TITLE: i32 = 32;
    let (left, top) = (window.left, window.top + TITLE);
    let right = left + window.width as i32 - 1;
    let bottom = top + window.height as i32 - 1;
    let mut bytes = Vec::with_capacity(66);
    bytes.extend(0x01D9_D0CB_u32.to_be_bytes());
    bytes.extend(3_u16.to_be_bytes());
    bytes.extend(0_u16.to_be_bytes());
    for value in [left, top - TITLE, right, bottom, left, top, right, bottom] {
        bytes.extend(value.to_be_bytes());
    }
    // The screen by Qt's count, and Qt moves the window onto that one. For
    // the main screen a number past the last, which Qt takes for it: PCSX2
    // was found to move a window with 0 onto the other screen.
    let screen = if index == 0 {
        99
    } else {
        i32::try_from(index).unwrap_or(99)
    };
    bytes.extend(screen.to_be_bytes());
    bytes.extend([0, 0]);
    bytes.extend(0_i32.to_be_bytes());
    for value in [left, top, right, bottom] {
        bytes.extend(value.to_be_bytes());
    }
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The patch that lets Unreal Tournament III on the Xbox 360 run at 60
/// frames a second, and the name it is kept under in Xenia's `patches`.
const XENIA_UT3_PATCH: (&str, &str) = (
    "4D5707DB - Unreal Tournament 3 (Deck16).patch.toml",
    include_str!("patches/xenia-ut3-60-fps.patch.toml"),
);

/// The keys for the buttons of an Xbox controller in xemu, by their SDL
/// scan codes, laid out like those of Xenia below. The pad with the four
/// arrows is on I J K L.
const XEMU_KEYS: [(&str, u32); 24] = [
    ("lstick_up", 26),
    ("lstick_left", 4),
    ("lstick_down", 22),
    ("lstick_right", 7),
    ("rstick_up", 82),
    ("rstick_left", 80),
    ("rstick_down", 81),
    ("rstick_right", 79),
    ("a", 44),
    ("b", 6),
    ("x", 21),
    ("y", 9),
    ("rtrigger", 228),
    ("ltrigger", 229),
    ("white", 30),
    ("black", 32),
    ("lstick_btn", 225),
    ("rstick_btn", 25),
    ("start", 40),
    ("back", 43),
    ("dpad_up", 12),
    ("dpad_left", 13),
    ("dpad_down", 14),
    ("dpad_right", 15),
];

/// Whether the keyboard may stand in for a controller on the consoles whose
/// games know none. Those games are played with what they were made for; this
/// is only for testing them where no controller is at hand.
fn keyboard_stands_in() -> bool {
    std::env::var_os("DECK16_KEYBOARD_AS_PAD").is_some_and(|value| value == "1")
}

/// xemu takes one device for each port, and the keyboard only if told. The
/// port is left free, and xemu takes the controller for it.
fn xemu_port(file: &Path, pad: bool) -> io::Result<()> {
    const SECTION: &str = "input.bindings";
    const KEYBOARD: &str = "'keyboard'";
    let text = fs::read_to_string(file)?;
    let now = crate::screen::value_of(&text, SECTION, "port1");
    let wanted = match pad {
        true if now == Some(KEYBOARD) => "''",
        false if now != Some(KEYBOARD) => KEYBOARD,
        _ => return Ok(()),
    };
    fs::write(
        file,
        crate::style::with_added(&text, SECTION, "port1", wanted),
    )
}

/// What XeniOS reads commands for the controller from, as lines are added.
const MOUSE_SCRIPT: &str = "deck16-mouse.txt";

/// The file through which Deck16 can play a title with the mouse, where its
/// emulator takes none. It is there once the title was started.
pub fn mouse_script(title: &str, data_dir: &Path) -> Option<PathBuf> {
    let emulator = Emulator::for_title(title)?;
    let takes = cfg!(target_os = "macos") && emulator.id == "xenia" && keyboard_stands_in();
    takes.then(|| saves_dir(emulator, data_dir).join(MOUSE_SCRIPT))
}

/// Xenia's keys for the buttons of the pad (Windows key codes, `_` only
/// without Shift), laid out for a shooter: the left hand on W A S D with the
/// jump on the space bar, the right hand on the arrows to look, right Ctrl
/// to fire and right Shift for the other fire.
const XENIA_KEYS: [(&str, &str); 10] = [
    ("keybind_a", "0x20"),
    ("keybind_b", "C"),
    ("keybind_x", "R"),
    ("keybind_y", "F"),
    ("keybind_left_thumb", "0xA0"),
    ("keybind_right_trigger", "0xA3 E"),
    ("keybind_left_trigger", "0xA1 Q"),
    ("keybind_start", "0x0D"),
    ("keybind_back", "0x09"),
    ("keybind_right_thumb", "V"),
];

/// What Xenia on Windows needs besides: there W A S D become the cross
/// whenever Shift is held, which is the other fire here.
const XENIA_WINKEYS: [(&str, &str); 8] = [
    ("keybind_left_thumb_up", "W"),
    ("keybind_left_thumb_down", "S"),
    ("keybind_left_thumb_left", "A"),
    ("keybind_left_thumb_right", "D"),
    ("keybind_dpad_up", "I"),
    ("keybind_dpad_down", "K"),
    ("keybind_dpad_left", "J"),
    ("keybind_dpad_right", "L"),
];

/// Unreal Tournament on the Dreamcast, played like a shooter of today: the
/// left stick moves and strafes, the right one turns and looks, the right
/// trigger fires and the left one fires the other way. The game itself
/// keeps its first set of controls; the sticks are laid onto the buttons it
/// uses for strafing and looking. The face buttons and the cross stay what
/// they are, for the menus. Flycast lets only one button press each of the
/// console's: a second one takes it from the first, and once the cross went
/// neither down nor could the right shoulder change the weapon. Only the
/// triggers may have a button beside their way. `{name}` is how the
/// controller calls itself.
const FLYCAST_UT: &str = "\
[analog]
bind0 = 1-:btn_analog_up
bind1 = 1+:btn_analog_down
bind2 = 2-:btn_analog_left
bind3 = 2+:btn_analog_right
bind4 = 0-:btn_x
bind5 = 0+:btn_b
bind6 = 3-:btn_y
bind7 = 3+:btn_a
bind8 = 5+:btn_trigger_right
bind9 = 4+:btn_dpad1_up

[digital]
bind0 = 0:btn_a
bind1 = 1:btn_b
bind2 = 2:btn_x
bind3 = 3:btn_y
bind4 = 6:btn_start
bind5 = 9:btn_trigger_left
bind6 = 10:btn_trigger_right
bind7 = 11:btn_dpad1_up
bind8 = 12:btn_dpad1_down
bind9 = 13:btn_dpad1_left
bind10 = 14:btn_dpad1_right

[emulator]
dead_zone = 15
mapping_name = Deck16: {name}
rumble_power = 100
saturation = 100
triggers = 4,5
version = 4
";

/// The games it is for, by the number on their disc.
const FLYCAST_UT_GAMES: [&str; 1] = ["T15125N"];

/// Controllers as SDL names them when it reads them itself, as it does on a
/// Mac and with all common ones elsewhere: in the same order of buttons.
const FLYCAST_PADS: [&str; 7] = [
    "PS4 Controller",
    "PS5 Controller",
    "Xbox Series X Controller",
    "Xbox One S Controller",
    "Xbox One Controller",
    "Xbox 360 Controller",
    "Nintendo Switch Pro Controller",
];

/// The controls Flycast gives every controller by itself, written out so
/// that a profile can lay them elsewhere.
const FLYCAST_PLAIN: &str = "\
[analog]
bind0 = 0-:btn_analog_left
bind1 = 0+:btn_analog_right
bind2 = 1-:btn_analog_up
bind3 = 1+:btn_analog_down
bind4 = 4+:btn_trigger_left
bind5 = 5+:btn_trigger_right

[digital]
bind0 = 0:btn_a
bind1 = 1:btn_b
bind2 = 2:btn_x
bind3 = 3:btn_y
bind4 = 6:btn_start
bind5 = 4:btn_menu
bind6 = 11:btn_dpad1_up
bind7 = 12:btn_dpad1_down
bind8 = 13:btn_dpad1_left
bind9 = 14:btn_dpad1_right

[emulator]
dead_zone = 10
mapping_name = Deck16: {name}
rumble_power = 100
saturation = 100
triggers = 4,5
version = 4
";

/// A file for Flycast with the numbers the buttons have on this system.
fn numbered(pad: &str, text: String) -> String {
    #[cfg(target_os = "linux")]
    return super::linux_pads::Numbers::for_pad(pad).laid_into(&text);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pad;
        text
    }
}

/// Lays down the controls of the game about to start, as its profile has
/// them, but never over what the user set up in Flycast: a file is only
/// written again while it is still the way Deck16 left it.
/// The first line of the file for the controller while it is Deck16's. RPCS3
/// leaves it out when somebody changes the buttons there.
const RPCS3_OURS: &str = "# Written by Deck16 at every start.";

/// The first controller of RPCS3. Without one of its own, RPCS3 lets the
/// keyboard press all its buttons, beside being the keyboard of the console:
/// a key then does two things at once. Unreal Tournament III knows a
/// keyboard and a mouse, but wants to see a controller, asks some questions
/// only of that one, and starts a match only with its Start button. And with
/// a single key on the controller RPCS3 takes the whole keyboard away from
/// the console (`emulated_mouse_only`), so walking and jumping have to come
/// from here too. The mouse stays the console's own.
/// `beside`: the folder with RPCS3's settings.
fn rpcs3_controller(beside: &Path, pad: Option<&str>) -> io::Result<()> {
    let file = beside
        .join("input_configs")
        .join("global")
        .join("Default.yml");
    match fs::read_to_string(&file) {
        // An empty one is nobody's choice, but was never written to its end.
        Ok(now) if !now.trim().is_empty() && !now.starts_with(RPCS3_OURS) => return Ok(()),
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let text = match pad {
        Some(name) => {
            let lower = name.to_ascii_lowercase();
            let plain = name.replace(['"', '\\'], "");
            // On Linux the name is the kernel's, and only RPCS3's own way
            // to the kernel knows a controller by it: SDL has other names,
            // and the ways for Sony's may not open them there.
            let (handler, device) = if cfg!(target_os = "linux") {
                ("Evdev", plain)
            } else if lower.contains("dualsense") {
                ("DualSense", "DualSense Pad #1".to_owned())
            } else if lower.contains("dualshock 4") {
                ("DualShock 4", "DS4 Pad #1".to_owned())
            } else {
                ("SDL", format!("{plain} 1"))
            };
            // The buttons are those RPCS3 gives such a controller.
            #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
            let mut text = format!(
                "{RPCS3_OURS}\nPlayer 1 Input:\n  Handler: {handler}\n  Device: \"{device}\"\n"
            );
            // It takes the upper button for the left one where a driver
            // names them by where they lie, as those of Sony and Nintendo.
            #[cfg(target_os = "linux")]
            if super::linux_pads::named_by_place(name) {
                text.push_str("  Config:\n    Square: Y\n    Triangle: X\n");
            }
            text
        }
        None => {
            // What the game does with the same keys on its own keyboard, by
            // the list of its buttons on the disc (COALESCED.INI): L2 holds
            // the weapons open, R2 takes the next one, R3 the best, L3 jumps
            // like Cross, down on the cross plays dead. No button crouches.
            // R1 fires and L1 does so the other way, as the mouse does by
            // itself; in the menus they turn the pages.
            const PRESSED: [(&str, &str); 19] = [
                ("Start", "Tab"),
                ("Cross", "Return,Space"),
                ("Circle", "Esc"),
                ("Square", "E"),
                ("Triangle", "M"),
                ("Select", "F1"),
                ("Left", "Left"),
                ("Down", "Down,F"),
                ("Right", "Right"),
                ("Up", "Up"),
                ("Left Stick Left", "A"),
                ("Left Stick Down", "S"),
                ("Left Stick Right", "D"),
                ("Left Stick Up", "W"),
                ("L1", "PgUp"),
                ("L2", "Q"),
                ("R1", "PgDown"),
                ("R2", "R"),
                ("R3", "G"),
            ];
            const LEFT_ALONE: [&str; 6] = [
                "Right Stick Left",
                "Right Stick Down",
                "Right Stick Right",
                "Right Stick Up",
                "PS Button",
                "L3",
            ];
            let mut text = format!(
                "{RPCS3_OURS}\nPlayer 1 Input:\n  Handler: Keyboard\n  Device: Keyboard\n  Config:\n"
            );
            for (button, key) in PRESSED {
                text.push_str(&format!("    {button}: {key}\n"));
            }
            for button in LEFT_ALONE {
                text.push_str(&format!("    {button}: \"\"\n"));
            }
            text
        }
    };
    crate::screen::replace(&file, text.as_bytes())
}

fn flycast_controls(folder: &Path, profile: &Profile) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let mut written = Written::load(&folder.join("mappings"));
    let mut lay = |file: PathBuf, text: Option<String>, first: Option<String>| -> io::Result<()> {
        let name = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let now = fs::read_to_string(&file).ok();
        // Before Deck16 noted what it wrote, its own was the first version.
        let ours = match (&now, written.values.get(&name)) {
            (None, _) => true,
            (Some(now), Some(last)) => now == last,
            (Some(now), None) => Some(now) == first.as_ref(),
        };
        if !ours {
            return Ok(());
        }
        match text {
            Some(text) => {
                if now.as_ref() != Some(&text) {
                    fs::write(&file, &text)?;
                }
                written.note(&name, &text);
            }
            None => {
                if now.is_some() {
                    fs::remove_file(&file)?;
                }
                written.forget(&name);
            }
        }
        Ok(())
    };
    for pad in FLYCAST_PADS {
        for game in FLYCAST_UT_GAMES {
            let plain = FLYCAST_UT.replace("{name}", pad);
            let text = numbered(pad, flycast_mapping(&plain, profile));
            lay(
                folder.join(format!("SDL_{pad}_{game}.cfg")),
                Some(text),
                Some(plain),
            )?;
        }
        // Flycast's own controls suit every other game, unless the profile
        // lays them elsewhere.
        let text = (!profile.is_plain()).then(|| {
            numbered(
                pad,
                flycast_mapping(&FLYCAST_PLAIN.replace("{name}", pad), profile),
            )
        });
        lay(folder.join(format!("SDL_{pad}.cfg")), text, None)?;
    }
    written.save()
}

/// What the pad of a PlayStation 2 has besides what its profile lays out.
const PCSX2_CONTROLS: &str = "\
[InputSources]
Keyboard = true
Mouse = true
SDL = true
SDLControllerEnhancedMode = true

[Hotkeys]
OpenPauseMenu = Keyboard/Escape
ToggleFullscreen = Keyboard/Alt & Keyboard/Return

[Pad1]
Type = DualShock2
LargeMotor = SDL-0/LargeMotor
SmallMotor = SDL-0/SmallMotor
";

/// The discs of Unreal Tournament as PCSX2 names their settings, by serial
/// and checksum of the program, and the patch among those PCSX2 brings for
/// each that shows a picture every time the screen is drawn.
const PCSX2_EVERY_PICTURE: [(&str, &str); 2] = [
    ("SLES-50074_4A805DF1", "50 FPS"),
    ("SLUS-20034_5751CAC1", "60 FPS"),
];

/// Switches a patch on in the settings PCSX2 keeps for one game. Each line
/// there names one patch that is on, so the others stay as they are.
///
/// With twice the pictures the game asks more of the console's processor
/// than that one has: on a wide map a fourth of the seconds fell below 50,
/// down to 14. PCSX2 says so with the patch ("Might need EE Overclock at
/// 180%"), and with that only one second in twenty did, none below 30. So
/// the processor of the console runs that much faster for this disc, unless
/// somebody has set its speed for it already.
///
/// Both are done once: whoever takes them out again in PCSX2 keeps them
/// out, for what Deck16 wrote is noted beside the file.
fn pcsx2_patch(file: &Path, patch: &str) -> io::Result<()> {
    const PATCH: &str = "Patches/Enable";
    const SPEED: (&str, &str, &str) = ("EmuCore/Speedhacks", "EECycleRate", "2");
    let speed_id = format!("{}/{}", SPEED.0, SPEED.1);
    let mut written = Written::load(file);
    let (patched, sped) = (
        written.last(PATCH) == Some(patch),
        written.last(&speed_id).is_some(),
    );
    if patched && sped {
        return Ok(());
    }
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let key_of = |line: &str| line.split_once('=').map(|(key, _)| key.trim().to_owned());
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if !patched {
        let line = format!("Enable = {patch}");
        let is_on = |line: &str| {
            line.split_once('=')
                .is_some_and(|(key, value)| key.trim() == "Enable" && value.trim() == patch)
        };
        with_line_in(&mut lines, "Patches", &line, &is_on);
        written.note(PATCH, patch);
    }
    if !sped {
        let (section, key, value) = SPEED;
        let is_set = |line: &str| key_of(line).is_some_and(|found| found == key);
        with_line_in(&mut lines, section, &format!("{key} = {value}"), &is_set);
        written.note(&speed_id, value);
    }
    let now = lines.join("\n") + "\n";
    if now != text {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(file, now)?;
    }
    written.save()
}

/// Adds a line to a section of settings, at its top, unless one of its
/// lines is `there` already. A section that is missing comes at the end.
fn with_line_in(lines: &mut Vec<String>, section: &str, line: &str, there: &dyn Fn(&str) -> bool) {
    let head = format!("[{section}]");
    let Some(at) = lines
        .iter()
        .position(|line| line.trim().eq_ignore_ascii_case(&head))
    else {
        if lines.last().is_some_and(|last| !last.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.extend([head, line.to_owned()]);
        return;
    };
    let rest = &lines[at + 1..];
    let end = rest.iter().position(|line| line.trim().starts_with('['));
    if !rest[..end.unwrap_or(rest.len())]
        .iter()
        .any(|line| there(line.as_str()))
    {
        lines.insert(at + 1, line.to_owned());
    }
}

/// Keys that press the pad, beside the USB keyboard that Unreal Tournament
/// knows as well. With that one it moves by the arrow keys, jumps with the
/// space bar, ducks with C and walks with Shift; here come the keys of today
/// for the same hand, see [`crate::controls::pcsx2_pad`].
const PCSX2_KEYS: [(&str, &str); 7] = [
    ("RUp", "W"),
    ("RDown", "S"),
    ("LLeft", "A"),
    ("LRight", "D"),
    ("Triangle", "E"),
    ("Circle", "Q"),
    ("Square", "Tab"),
];

/// Lays [`PCSX2_KEYS`] beside the controller, and the jump onto the button
/// everybody jumps with. The controller's own lines come first, and these
/// are the second ones of the same name. What the user lays there stays.
fn pcsx2_second(file: &Path, jump: String) -> io::Result<()> {
    const ID: &str = "Pad1/second";
    let text = fs::read_to_string(file)?;
    let mut written = Written::load(file);
    let mut wanted = PCSX2_KEYS
        .map(|(name, key)| format!("{name} = Keyboard/{key}"))
        .to_vec();
    wanted.push(format!("L2 = {jump}"));
    let (mut lines, mut second) = (Vec::new(), Vec::new());
    let (mut names, mut inside, mut end) = (BTreeSet::new(), false, 0);
    for line in text.lines() {
        if line.trim_start().starts_with('[') {
            inside = line.trim() == "[Pad1]";
        } else if let Some((name, _)) = line.split_once('=').filter(|_| inside) {
            if !names.insert(name.trim()) {
                second.push(line.trim());
                continue;
            }
        }
        lines.push(line);
        if inside && !line.trim().is_empty() {
            end = lines.len();
        }
    }
    // PCSX2 sorts them its own way when it writes the file.
    second.sort_unstable();
    wanted.sort_unstable();
    if !written.may_write(ID, Some(&second.join(", "))) {
        return Ok(());
    }
    lines.splice(end..end, wanted.iter().map(String::as_str));
    let now = lines.join("\n") + "\n";
    if now != text {
        fs::write(file, now)?;
    }
    written.note(ID, &wanted.join(", "));
    written.save()
}

/// Sets values in a settings file and leaves the rest of it alone. A new file
/// begins with `fresh`. A value the user changed by hand since Deck16 last
/// wrote it stays as the user wants it: what Deck16 wrote is noted beside
/// the file.
fn change(file: &Path, fresh: &str, values: &[(&str, &str, String)]) -> io::Result<()> {
    change_as(file, fresh, values, false)
}

/// The same for the place of a window, which is set whatever stands there:
/// an emulator writes down where its window was whenever it ends, so what
/// differs from Deck16's is no choice of anybody. A window that was dragged
/// to another screen would otherwise open there for ever.
fn lay(file: &Path, fresh: &str, values: &[(&str, &str, String)]) -> io::Result<()> {
    change_as(file, fresh, values, true)
}

/// A value without the remark an emulator writes behind it. XeniOS writes
/// its whole file anew with one behind every value; taken along, nothing
/// there would ever look like what Deck16 wrote, and Deck16 could set
/// nothing any more. Only in files that know such remarks.
fn without_remark<'a>(file: &Path, value: &'a str) -> &'a str {
    if file.extension().is_none_or(|kind| kind != "toml") {
        return value;
    }
    let value = value.trim();
    if let Some(inside) = value.strip_prefix('"') {
        // Up to the mark that closes the text; one after a backslash is part of it.
        let mut skip = false;
        for (at, letter) in inside.char_indices() {
            match letter {
                _ if skip => skip = false,
                '\\' => skip = true,
                '"' => return &value[..at + 2],
                _ => {}
            }
        }
        return value;
    }
    match value.find('#') {
        Some(at) => value[..at].trim_end(),
        None => value,
    }
}

fn change_as(
    file: &Path,
    fresh: &str,
    values: &[(&str, &str, String)],
    always: bool,
) -> io::Result<()> {
    let before = match fs::read_to_string(file) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let mut written = Written::load(file);
    let mut text = before.clone().unwrap_or_else(|| fresh.to_owned());
    for (section, key, value) in values {
        let header = format!("[{section}]");
        let id = format!("{section}/{key}");
        let now = crate::screen::value_of(&text, section, key)
            .map(|value| without_remark(file, value).to_owned());
        if !always && !written.may_write(&id, now.as_deref()) {
            continue;
        }
        if !text.lines().any(|line| line.trim() == header) {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&format!("\n{header}\n"));
        }
        text = with_value(&text, section, key, value);
        written.note(&id, value);
    }
    if before.as_ref() != Some(&text) {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(file, &text)?;
    }
    written.save()
}

/// What Deck16 last wrote into a file of an emulator, by section and key, or
/// as a whole: so that it can tell what the user changed since.
pub(crate) struct Written {
    file: PathBuf,
    values: BTreeMap<String, String>,
    changed: bool,
}

impl Written {
    pub(crate) fn load(of: &Path) -> Self {
        let name = of.file_name().unwrap_or_default().to_string_lossy();
        let file = of.with_file_name(format!(".{name}.deck16"));
        let values = fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            file,
            values,
            changed: false,
        }
    }

    /// What Deck16 wrote last.
    pub(crate) fn last(&self, id: &str) -> Option<&str> {
        self.values.get(id).map(String::as_str)
    }

    /// Whether Deck16 may set something that is `now` there: not if the
    /// user changed it after Deck16 wrote it.
    pub(crate) fn may_write(&self, id: &str, now: Option<&str>) -> bool {
        match (now, self.values.get(id)) {
            (Some(now), Some(last)) => now.trim().eq_ignore_ascii_case(last.trim()),
            _ => true,
        }
    }

    pub(crate) fn note(&mut self, id: &str, value: &str) {
        if self.values.get(id).map(String::as_str) != Some(value) {
            self.values.insert(id.to_owned(), value.to_owned());
            self.changed = true;
        }
    }

    pub(crate) fn forget(&mut self, id: &str) {
        self.changed |= self.values.remove(id).is_some();
    }

    pub(crate) fn save(&self) -> io::Result<()> {
        if !self.changed {
            return Ok(());
        }
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&self.file, serde_json::to_vec_pretty(&self.values)?)
    }
}

/// A path as a text in TOML. The rules for JSON fit there as well.
fn quoted(path: &Path) -> String {
    serde_json::Value::from(path.to_string_lossy()).to_string()
}

/// Lets `at` lead to `file` without a second copy of it.
fn link(file: &Path, at: &Path) -> io::Result<()> {
    if at.symlink_metadata().is_ok() {
        fs::remove_file(at)?;
    }
    #[cfg(unix)]
    return std::os::unix::fs::symlink(file, at);
    #[cfg(not(unix))]
    fs::hard_link(file, at)
}

fn arguments(emulator: &Emulator, data: &Path, game: &Game, screen: Screen) -> Vec<OsString> {
    let start = &emulator.start;
    let shown = match screen {
        Screen::Fullscreen => &start.fullscreen,
        Screen::Window => &start.window,
    };
    let game: OsString = match game.begins {
        // xemu hands this on to QEMU, which then reads the disc from there.
        Some(begins) => serde_json::json!({
            "driver": "raw",
            "offset": begins,
            "file": { "driver": "file", "filename": game.path.to_string_lossy() },
        })
        .to_string()
        .replacen('{', "json:{", 1)
        .into(),
        None => game.path.clone().into(),
    };
    let mut sent: Vec<OsString> = Vec::new();
    if cfg!(windows) && emulator.id == "xenia" {
        // It has no folder of the user's there that could be set for it.
        sent.push("--storage_root".into());
        sent.push(xenia_home(Os::Windows, data).into());
    }
    if cfg!(target_os = "macos") && emulator.id == "xenia" {
        // Left to itself it writes its log beside its program, into an
        // application. macOS refuses that and says so to the user.
        let mut log = OsString::from("--log_file=");
        log.push(xenia_home(Os::Macos, data).join("xenia.log"));
        sent.push(log);
    }
    let others = [&start.before, shown, &start.game]
        .into_iter()
        .flatten()
        .map(|argument| match argument.as_str() {
            "{game}" => game.clone(),
            "{data}" => data.into(),
            text => match text.strip_prefix("{data}/") {
                Some(name) => data.join(name).into(),
                None => text.into(),
            },
        });
    sent.extend(others);
    sent
}

/// Gives a game to a program that has just been started.
/// The hand-overs still on their way. A program that ends right after a
/// start, such as the command line tool, waits for them first.
static HANDING_OVER: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>> =
    std::sync::Mutex::new(Vec::new());

/// Waits until every game has reached the emulator it was started with.
pub fn wait_for_hand_overs() {
    let waiting = std::mem::take(&mut *HANDING_OVER.lock().unwrap_or_else(|e| e.into_inner()));
    for handle in waiting {
        let _ = handle.join();
    }
}

fn hand_over(process: u32, program: PathBuf, game: PathBuf) {
    use std::time::Duration;
    // "X.app" out of "X.app/Contents/MacOS/X".
    let Some(bundle) = program.ancestors().nth(3).map(Path::to_owned) else {
        return;
    };
    let is_there = move || {
        Command::new("/usr/bin/lsappinfo")
            .args(["find", &format!("pid={process}")])
            .output()
            .is_ok_and(|answer| !answer.stdout.trim_ascii().is_empty())
    };
    let handle = std::thread::spawn(move || {
        for _ in 0..100 {
            if is_there() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_secs(1));
        // Without it, the system would start a second one nobody follows.
        if is_there() {
            let _ = Command::new("/usr/bin/open")
                .arg("-a")
                .args([&bundle, &game])
                .status();
        }
    });
    HANDING_OVER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(handle);
}

/// Sends an emulator to our folder where it has no argument for that.
fn environment(os: Os, data: &Path) -> Vec<(&'static str, OsString)> {
    let mut all: Vec<(&str, OsString)> = match os {
        Os::Macos => vec![("HOME", data.into()), ("CFFIXED_USER_HOME", data.into())],
        Os::Linux => vec![
            ("XDG_CONFIG_HOME", data.into()),
            ("XDG_DATA_HOME", data.into()),
            ("XDG_CACHE_HOME", data.join("cache").into()),
        ],
        // For RPCS3, which cuts off whatever follows the last slash. The
        // others are told where to go as they start or in their settings.
        Os::Windows => {
            let mut home = rpcs3_home(os, data).into_os_string();
            home.push("/");
            vec![("RPCS3_CONFIG_DIR", home)]
        }
        _ => Vec::new(),
    };
    if os == Os::Linux && !can_mount() {
        // An AppImage that cannot mount itself unpacks itself instead.
        all.push(("APPIMAGE_EXTRACT_AND_RUN", "1".into()));
    }
    all
}

fn can_mount() -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    Path::new("/dev/fuse").exists()
        && std::env::split_paths(&path).any(|folder| {
            ["fusermount", "fusermount3"]
                .iter()
                .any(|name| folder.join(name).is_file())
        })
}

// ---------------------------------------------------------------- setting up

fn program_dir(emulator: &Emulator, data_dir: &Path) -> PathBuf {
    data_dir
        .join(DIR_NAME)
        .join(format!("{}-{}", emulator.id, emulator.version_here()))
}

/// Settings and saves. They stay when a new version of the emulator comes.
pub(super) fn saves_dir(emulator: &Emulator, data_dir: &Path) -> PathBuf {
    data_dir
        .join(DIR_NAME)
        .join(format!("{}-data", emulator.id))
}

/// The program games are started with: the version this Deck16 wants, the
/// one before it while that has not been fetched, or the one the user went
/// back to.
pub(super) fn program_in_use(emulator: &Emulator, build: &Build, data_dir: &Path) -> PathBuf {
    let wanted = program_dir(emulator, data_dir);
    if wanted.join(&build.program).is_file() {
        // Also the ones that were there before versions were kept.
        let version = emulator.version_here();
        versions::note(data_dir, &emulator.id, version, &wanted, &build.program);
    }
    match versions::place(data_dir, &emulator.id, emulator.version_here()) {
        Some((folder, program)) => folder.join(program),
        None => wanted.join(&build.program),
    }
}

/// The emulators for this machine, as the list wants them.
pub(crate) fn components(data_dir: &Path) -> Vec<versions::Component> {
    let here = |emulator: &'static Emulator| {
        let build = emulator.build(Os::current(), Arch::current())?;
        Some(versions::Component {
            id: emulator.id.clone(),
            name: emulator.name.clone(),
            newest: emulator.version_here().to_owned(),
            folder: program_dir(emulator, data_dir),
            program: build.program.clone(),
            reserve: None,
        })
    };
    super::emulators().iter().filter_map(here).collect()
}

/// Fetches the version of an emulator that the list wants.
pub(crate) fn update(id: &str, data_dir: &Path, cancel: &Cancel) -> Result<(), InstallError> {
    let not_possible = || InstallError::NotPossible(id.to_owned());
    let emulator = Emulator::by_id(id).ok_or_else(not_possible)?;
    fetch_emulator(emulator, data_dir, cancel, &mut |_| {})
}

/// The emulator a title still has to fetch before it runs here, by its
/// name, and the room that takes. Nothing where it is set up already.
pub(crate) fn to_fetch(title: &str, data_dir: &Path) -> Option<(String, u64)> {
    if let Some(port) = Consoles::load(data_dir).port_of(title) {
        return (!port.is_playable(data_dir)).then(|| (port.name.to_owned(), port.space()));
    }
    let emulator = Emulator::for_title(title)?;
    let build = emulator.build(Os::current(), Arch::current())?;
    if is_ready(emulator, build, data_dir) {
        return None;
    }
    let more = emulator.files.iter().chain(&emulator.firmware);
    let fetched = build.size + more.map(|file| file.size).sum::<u64>();
    // Each archive, and beside it for a moment what is in it, which is
    // two to three times as much.
    Some((emulator.name.clone(), fetched * 4))
}

fn is_ready(emulator: &Emulator, build: &Build, data_dir: &Path) -> bool {
    let saves = saves_dir(emulator, data_dir);
    let program = program_in_use(emulator, build, data_dir);
    let home = rpcs3_home(Os::current(), &saves);
    program.is_file()
        && emulator
            .files
            .iter()
            .all(|file| saves.join(&file.name).is_file())
        && (emulator.firmware.is_none() || firmware_mark(&home).is_file())
}

/// Where Xenia keeps its settings and saves: in the way of Linux on macOS
/// too, and where Deck16 sends it on Windows.
fn xenia_home(os: Os, data: &Path) -> PathBuf {
    match os {
        Os::Macos => data.join(".local/share/Xenia"),
        _ => data.join("Xenia"),
    }
}

/// Where Flycast keeps its settings: beside itself on Windows, elsewhere in
/// the home it is given.
fn flycast_home(os: Os, data: &Path, program: &Path) -> PathBuf {
    match os {
        Os::Macos => data.join("Library/Application Support/Flycast"),
        Os::Windows => program.parent().unwrap_or(data).to_owned(),
        _ => data.join("flycast"),
    }
}

/// Where RPCS3 keeps its settings, its saves and the system software: in
/// the home it is given, see `environment`.
fn rpcs3_home(os: Os, data: &Path) -> PathBuf {
    match os {
        Os::Macos => data.join("Library/Application Support/rpcs3"),
        _ => data.join("rpcs3"),
    }
}

/// Lays the icons RPCS3 comes with into its home. On Windows it looks for
/// them only there, not beside itself, and ends before its first picture if
/// they are missing. Seen on Windows on 2026-12-27.
fn lay_icons(program: &Path, home: &Path) -> io::Result<()> {
    let from = program.with_file_name("Icons");
    if !from.is_dir() {
        return Ok(());
    }
    let mut folders = vec![(from, home.join("Icons"))];
    while let Some((from, to)) = folders.pop() {
        fs::create_dir_all(&to)?;
        for entry in fs::read_dir(&from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                folders.push((entry.path(), target));
                continue;
            }
            // Those of a newer version take the place of the old ones.
            let there = fs::metadata(&target).ok().map(|file| file.len());
            if there != Some(entry.metadata()?.len()) {
                fs::copy(entry.path(), &target)?;
            }
        }
    }
    Ok(())
}

/// The pictures a second in a corner of RPCS3's window, and nothing else of
/// all it could show there. They stand in a part of a part of its settings,
/// which it writes with everything in it. What somebody chose for them there
/// stays.
fn rpcs3_counter(file: &Path, shown: bool) -> io::Result<()> {
    const HEAD: &str = "  Performance Overlay:";
    let text = fs::read_to_string(file)?;
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let start = match lines.iter().position(|line| line == HEAD) {
        Some(at) => at + 1,
        None if !shown => return Ok(()),
        None => {
            let Some(video) = lines.iter().position(|line| line == "Video:") else {
                return Ok(());
            };
            lines.insert(video + 1, HEAD.to_owned());
            video + 2
        }
    };
    // The key, what it is to be, and what it is before anybody chose.
    let enabled = shown.to_string();
    for (key, wanted, usual) in [
        ("Font size (px)", "16", Some("10")),
        ("Detail level", "Minimal", Some("Medium")),
        ("Enabled", enabled.as_str(), None),
    ] {
        let prefix = format!("    {key}: ");
        let line = format!("{prefix}{wanted}");
        let there = lines[start..]
            .iter()
            .take_while(|line| line.starts_with("    "))
            .position(|line| line.starts_with(&prefix));
        match there {
            None => lines.insert(start, line),
            Some(at) => {
                let now = &mut lines[start + at];
                if usual.is_none_or(|usual| now[prefix.len()..] == *usual) {
                    *now = line;
                }
            }
        }
    }
    let new = lines.join("\n") + "\n";
    if new != text {
        fs::write(file, new)?;
    }
    Ok(())
}

/// RPCS3's settings in its home. On Windows they have a folder of their own,
/// and a file where the others have it is passed over.
fn rpcs3_settings(os: Os, home: &Path) -> PathBuf {
    match os {
        Os::Windows => home.join("config").join("config.yml"),
        _ => home.join("config.yml"),
    }
}

/// The settings files of the emulator of a title, those there are, for
/// the user who wants to change them by hand.
pub fn settings_files(title: &str, data_dir: &Path) -> Vec<PathBuf> {
    if Consoles::load(data_dir).port_of(title).is_some() {
        return super::port::settings_files(title, data_dir);
    }
    let Some(emulator) = Emulator::for_title(title) else {
        return Vec::new();
    };
    let Some(build) = emulator.build(Os::current(), Arch::current()) else {
        return Vec::new();
    };
    let program = program_in_use(emulator, build, data_dir);
    let data = saves_dir(emulator, data_dir);
    let home = program_home(emulator, &data);
    let files: Vec<PathBuf> = match emulator.id.as_str() {
        "xemu" => vec![data.join("xemu.toml")],
        "pcsx2" => vec![data.join("PCSX2/inis/PCSX2.ini")],
        "rpcs3" => vec![
            rpcs3_settings(Os::current(), &home),
            home.join("GuiConfigs/CurrentSettings.ini"),
        ],
        "xenia" => vec![
            home.join("xenia-edge.config.toml"),
            home.join("xenia-canary.config.toml"),
        ],
        _ => {
            let folder = flycast_home(Os::current(), &data, &program);
            let mut files = vec![folder.join("emu.cfg")];
            let mut mappings: Vec<PathBuf> = fs::read_dir(folder.join("mappings"))
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "cfg"))
                .collect();
            mappings.sort();
            files.extend(mappings);
            files
        }
    };
    files.into_iter().filter(|file| file.is_file()).collect()
}

/// Where an emulator keeps its settings and saves.
fn program_home(emulator: &Emulator, data: &Path) -> PathBuf {
    match emulator.id.as_str() {
        "rpcs3" => rpcs3_home(Os::current(), data),
        "xenia" => xenia_home(Os::current(), data),
        _ => data.to_owned(),
    }
}

/// What RPCS3 logs once the system software is in place.
const FIRMWARE_DONE: &[u8] = b"Successfully installed PS3 firmware";

/// RPCS3's log of its last run.
fn rpcs3_log(os: Os, data: &Path) -> PathBuf {
    match os {
        Os::Macos => data.join("Library/Caches/rpcs3/RPCS3.log"),
        Os::Windows => rpcs3_home(os, data).join("log").join("RPCS3.log"),
        _ => data.join("cache/rpcs3/RPCS3.log"),
    }
}

/// The last file but one that RPCS3 writes of the system software.
fn firmware_mark(home: &Path) -> PathBuf {
    home.join("dev_flash/vsh/etc/version.txt")
}

/// Lets RPCS3 unpack the system software, which only it can do. Without its
/// windows it asks nothing, takes a few seconds and ends by itself.
fn install_firmware(
    program: &Path,
    data: &Path,
    file: &Path,
    cancel: &Cancel,
) -> Result<(), InstallError> {
    let home = rpcs3_home(Os::current(), data);
    let tool = if cfg!(target_os = "macos") {
        Some(outside_its_bundle(program).map_err(write_error(program))?)
    } else {
        None
    };
    let result = run_firmware_setup(
        tool.as_deref().unwrap_or(program),
        &home,
        data,
        file,
        cancel,
    );
    if let Some(tool) = tool.as_deref().and_then(|tool| tool.parent()?.parent()) {
        let _ = fs::remove_dir_all(tool);
    }
    match result {
        Ok(true) => Ok(()),
        Ok(false) => {
            // Half of it is worse than none: the next try starts afresh.
            let _ = fs::remove_dir_all(home.join("dev_flash"));
            cancel.check()?;
            Err(InstallError::NotSetUp(program.to_owned()))
        }
        Err(error) => Err(error),
    }
}

/// The program of a Mac app once more, beside the app and not inside it,
/// with the app's libraries in reach. macOS shows a crash report for an
/// app that falls over, not for a plain program, and RPCS3 falls over on
/// leaving after the system software is in place.
fn outside_its_bundle(program: &Path) -> io::Result<PathBuf> {
    let contents = program
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::other("not inside an app"))?;
    let app = contents
        .parent()
        .ok_or_else(|| io::Error::other("not inside an app"))?;
    let tool = app.with_file_name("rpcs3-firmware-setup");
    if tool.exists() {
        fs::remove_dir_all(&tool)?;
    }
    fs::create_dir_all(tool.join("MacOS"))?;
    for folder in ["Frameworks", "PlugIns", "Resources"] {
        if contents.join(folder).exists() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(contents.join(folder), tool.join(folder))?;
        }
    }
    let copy = tool
        .join("MacOS")
        .join(program.file_name().unwrap_or_default());
    // The same file under a second name: no space, no second copy.
    fs::hard_link(program, &copy)?;
    Ok(copy)
}

/// Runs the firmware setup; true if the system software is in place.
fn run_firmware_setup(
    program: &Path,
    home: &Path,
    data: &Path,
    file: &Path,
    cancel: &Cancel,
) -> Result<bool, InstallError> {
    use std::time::{Duration, Instant};
    const LONGEST: Duration = Duration::from_secs(300);
    let mut command = crate::wine::quiet(program);
    command.args(["--headless", "--installfw"]).arg(file);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
    }
    for (name, value) in environment(Os::current(), data) {
        command.env(name, value);
    }
    let log = rpcs3_log(Os::current(), data);
    // A log left from before would tell of an older run.
    let _ = fs::remove_file(&log);
    let mut child = command.spawn().map_err(write_error(program))?;
    let started = Instant::now();
    // How it ends says nothing: this build falls over while leaving, about
    // a second after all is written, and macOS then shows a crash report.
    // So it is ended as soon as its log says it is done. What counts is
    // what is there.
    let ended = loop {
        if !matches!(child.try_wait(), Ok(None)) {
            break true;
        }
        if fs::read(&log).is_ok_and(|text| {
            text.windows(FIRMWARE_DONE.len())
                .any(|part| part == FIRMWARE_DONE)
        }) {
            break true;
        }
        if cancel.check().is_err() || started.elapsed() > LONGEST {
            break false;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let _ = child.kill();
    let _ = child.wait();
    Ok(ended && firmware_mark(home).is_file())
}

/// Fetches and unpacks the emulator for a title, unless it is there already.
pub fn set_up(
    title: &str,
    data_dir: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    let not_possible = || InstallError::NotPossible(title.to_owned());
    let consoles = Consoles::load(data_dir);
    if let Some(port) = consoles.port_of(title) {
        let disc = consoles.games.get(title).filter(|game| game.path.is_file());
        let disc = disc.ok_or_else(not_possible)?;
        return port.set_up(&disc.path, data_dir, cancel, tell);
    }
    let emulator = Emulator::for_title(title).ok_or_else(not_possible)?;
    fetch_emulator(emulator, data_dir, cancel, tell)
}

fn fetch_emulator(
    emulator: &Emulator,
    data_dir: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    let not_possible = || InstallError::NotPossible(emulator.id.clone());
    let build = emulator
        .build(Os::current(), Arch::current())
        .ok_or_else(not_possible)?;
    if build.rosetta && !can_translate() {
        return Err(InstallError::NoRosetta(emulator.name.clone()));
    }
    // Two titles of one console at once would fetch the same emulator into
    // the same folder. The second one waits, and finds it there.
    let _turn = Turn::wait(&emulator.id, cancel)?;
    let downloads = data_dir.join(DOWNLOADS_DIR_NAME);
    // Where the project put it first, then the mirrors of the same file.
    let fetch =
        |size: u64, sha256: &str, url: &str, mirrors: &[String], tell: &mut dyn FnMut(Progress)| {
            let urls: Vec<&str> = std::iter::once(url)
                .chain(mirrors.iter().map(String::as_str))
                .collect();
            fetch_from(
                (size, sha256, &urls),
                &downloads,
                Step::LoadEmulator,
                cancel,
                tell,
            )
        };
    let saves = saves_dir(emulator, data_dir);
    fs::create_dir_all(&saves).map_err(write_error(&saves))?;
    for file in &emulator.files {
        let target = saves.join(&file.name);
        if target.is_file() {
            // May hold saves by now.
            continue;
        }
        let archive = fetch(file.size, &file.sha256, &file.url, &file.mirrors, tell)?;
        let scratch = Scratch::beside(&target, &file.name)?;
        unpack(&archive, &scratch.0.join("content"), cancel)?;
        let from = scratch.0.join("content").join(&file.name);
        crate::patient::rename_unpacked(&from, &target).map_err(write_error(&target))?;
        let _ = fs::remove_file(archive);
    }
    let target = program_dir(emulator, data_dir);
    if !target.join(&build.program).is_file() {
        let file = fetch(build.size, &build.sha256, &build.url, &build.mirrors, tell)?;
        tell(Progress {
            step: Step::Unpack,
            done: 0,
            total: 0,
            overall: 920,
        });
        let scratch = Scratch::beside(&target, &emulator.id)?;
        let content = scratch.0.join("content");
        let program = content.join(&build.program);
        if build.url.ends_with(".AppImage") {
            fs::create_dir_all(&content).map_err(write_error(&content))?;
            fs::copy(&file, &program).map_err(write_error(&program))?;
        } else if build.url.ends_with(".dmg") {
            // "X.app" out of "X.app/Contents/MacOS/X".
            let bundle = build.program.split('/').next().unwrap_or_default();
            #[cfg(target_os = "macos")]
            crate::install::macos::copy_from_image(&file, bundle, &content)?;
            #[cfg(not(target_os = "macos"))]
            return Err(InstallError::BadImage(bundle.to_owned()));
        } else {
            unpack(&file, &content, cancel)?;
        }
        make_executable(&program).map_err(write_error(&program))?;
        // Left over without the program in it.
        if target.symlink_metadata().is_ok() {
            fs::remove_dir_all(&target).map_err(write_error(&target))?;
        }
        crate::patient::rename_unpacked(&content, &target).map_err(write_error(&target))?;
        let _ = fs::remove_file(file);
    }
    if let Some(folder) = target.join(&build.program).parent() {
        if emulator.id == "rpcs3" {
            if !crate::needs::put_into_windows(folder, data_dir, cancel)? {
                return Err(InstallError::NoRuntime(emulator.name.clone()));
            }
        } else {
            // Without it Windows itself says what is missing.
            let _ = crate::needs::complete(folder, data_dir, cancel);
        }
        cancel.check()?;
    }
    // From here on it is the one that runs, and the one before it stays.
    let version = emulator.version_here();
    versions::note(data_dir, &emulator.id, version, &target, &build.program);
    if let Some(firmware) = &emulator.firmware {
        let program = target.join(&build.program);
        let home = rpcs3_home(Os::current(), &saves);
        if !firmware_mark(&home).is_file() {
            let file = fetch(
                firmware.size,
                &firmware.sha256,
                &firmware.url,
                &firmware.mirrors,
                tell,
            )?;
            tell(Progress {
                step: Step::Unpack,
                done: 0,
                total: 0,
                overall: 950,
            });
            // The questions it would ask are answered before it starts.
            Consoles::default()
                .write_settings(
                    emulator,
                    &saves,
                    &program,
                    Wishes {
                        profile: &Profile::default(),
                        player: "",
                        pad: Some("DualSense Wireless Controller"),
                        picture: Picture::Balanced,
                        fps: Some(true),
                    },
                )
                .map_err(write_error(&saves))?;
            install_firmware(&program, &saves, &file, cancel)?;
            let _ = fs::remove_file(file);
        }
    }
    tell(Progress {
        step: Step::Finish,
        done: 1,
        total: 1,
        overall: 1000,
    });
    Ok(())
}

fn unpack(archive: &Path, into: &Path, cancel: &Cancel) -> Result<(), InstallError> {
    let limits = ExtractLimits {
        max_total_bytes: 1024 * 1024 * 1024,
        max_entries: 20_000,
    };
    let done = extract_archive_watched(archive, into, &limits, &mut |_| cancel.check().is_ok());
    cancel.check()?;
    done?;
    Ok(())
}

fn make_executable(program: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(program, fs::Permissions::from_mode(0o755))?;
    }
    fs::metadata(program).map(drop)
}

/// The files in folders and those below, the nearest first: whoever renames
/// a folder rarely puts it far away.
fn nearest_first(rooms: Vec<PathBuf>, until: std::time::Instant) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut open = rooms;
    for _ in 0..=MOST_FOLDERS {
        let mut below = Vec::new();
        for folder in open {
            if files.len() >= MOST_FILES || std::time::Instant::now() > until {
                return files;
            }
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_file() {
                    files.push(entry.path());
                } else if kind.is_dir()
                    && !name.starts_with('.')
                    && !name.ends_with(".app")
                    && !NO_DISCS.contains(&name.as_str())
                {
                    below.push(entry.path());
                }
            }
        }
        below.sort_unstable();
        open = below;
    }
    files
}

/// The files, and instead of a folder the ones in it, some levels deep.
pub(crate) fn with_folders(files: &[PathBuf]) -> Vec<PathBuf> {
    with_folders_and_closed(files).0
}

/// The same, and the folders among them that this account may not look
/// into: of another account, or kept from Deck16 by the system.
pub(crate) fn with_folders_and_closed(files: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut all = Vec::new();
    let mut closed = Vec::new();
    let mut open: Vec<(PathBuf, u8)> = files.iter().rev().map(|file| (file.clone(), 0)).collect();
    while let Some((path, depth)) = open.pop() {
        if all.len() >= MOST_FILES {
            break;
        }
        // What the system hides is nothing the user brought.
        let hidden = |name: &std::ffi::OsStr| name.to_string_lossy().starts_with('.');
        if depth > 0 && path.file_name().is_some_and(hidden) {
            continue;
        }
        if path.is_file() {
            all.push(path);
        } else if depth < MOST_FOLDERS {
            let inside = match fs::read_dir(&path) {
                Ok(inside) => inside,
                Err(error) => {
                    if error.kind() == io::ErrorKind::PermissionDenied {
                        closed.push(path);
                    }
                    continue;
                }
            };
            let mut below: Vec<PathBuf> = inside.flatten().map(|entry| entry.path()).collect();
            below.sort_unstable_by(|a, b| b.cmp(a));
            open.extend(below.into_iter().map(|path| (path, depth + 1)));
        }
    }
    (all, closed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpcs3_gets_its_icons_where_it_looks_for_them() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("rpcs3").join("rpcs3.exe");
        let home = dir.path().join("home");
        // An emulator without any is left alone.
        lay_icons(&program, &home).unwrap();
        assert!(!home.exists());

        let icons = program.with_file_name("Icons").join("ui");
        fs::create_dir_all(&icons).unwrap();
        fs::write(icons.join("cross.png"), b"one").unwrap();
        lay_icons(&program, &home).unwrap();
        let laid = home.join("Icons").join("ui").join("cross.png");
        assert_eq!(fs::read(&laid).unwrap(), b"one");

        fs::write(icons.join("cross.png"), b"newer").unwrap();
        lay_icons(&program, &home).unwrap();
        assert_eq!(fs::read(&laid).unwrap(), b"newer");
    }

    #[test]
    fn pcsx2_keeps_one_line_of_each_and_our_keys_behind() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("PCSX2.ini");
        let jump = || "SDL-0/FaceSouth".to_owned();
        // As earlier versions left it.
        fs::write(
            &file,
            "[Pad1]\nUp = SDL-0/DPadUp\nUp = SDL-0/DPadUp\nRUp = SDL-0/-LeftY\nRUp = Keyboard/T\n\n[UI]\nA = 1\nA = 1\n",
        )
        .unwrap();
        pcsx2_second(&file, jump()).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("[Pad1]\nUp = SDL-0/DPadUp\nRUp = SDL-0/-LeftY\n"));
        assert!(text.contains("RUp = Keyboard/W") && !text.contains("Keyboard/T\n"));
        assert!(text.ends_with("\n\n[UI]\nA = 1\nA = 1\n"));
        pcsx2_second(&file, jump()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        // The user's own choice.
        let own = text.replace("RUp = Keyboard/W", "RUp = Keyboard/Z");
        fs::write(&file, &own).unwrap();
        pcsx2_second(&file, jump()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), own);
    }

    #[test]
    fn on_windows_every_emulator_finds_its_settings() {
        let (data, program) = (Path::new("/d"), Path::new("/p/flycast.exe"));
        // Flycast looks beside itself and can be told nothing else.
        assert_eq!(
            flycast_home(Os::Windows, data, program),
            Path::new("/p").to_owned()
        );
        // RPCS3 cuts the name of its home after the last slash.
        let home = rpcs3_home(Os::Windows, data);
        let told = &environment(Os::Windows, data)[0];
        assert_eq!(told.0, "RPCS3_CONFIG_DIR");
        assert!(told.1.to_string_lossy().ends_with("rpcs3/"));
        assert_eq!(Path::new(&told.1), home);
        assert_eq!(
            rpcs3_settings(Os::Windows, &home),
            home.join("config/config.yml")
        );
        assert_eq!(rpcs3_settings(Os::Linux, &home), home.join("config.yml"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn xenia_keeps_its_log_out_of_its_application() {
        let xenia = Emulator::for_title("ut3x360").unwrap();
        let game = Game {
            path: "/games/ut3.iso".into(),
            begins: None,
        };
        let sent = arguments(xenia, Path::new("/d"), &game, Screen::Window);
        assert_eq!(sent[0], "--log_file=/d/.local/share/Xenia/xenia.log");
        assert!(sent.contains(&"/games/ut3.iso".into()), "{sent:?}");
    }

    #[cfg(windows)]
    #[test]
    fn no_key_presses_a_button_in_xenia_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        let emulator = Emulator::for_title("ut3x360").unwrap();
        let program = dir.path().join("xenia_canary.exe");
        Consoles::default()
            .write_settings(
                emulator,
                dir.path(),
                &program,
                Wishes {
                    profile: &Profile::default(),
                    player: "Player",
                    pad: None,
                    picture: Picture::Balanced,
                    fps: Some(true),
                },
            )
            .unwrap();
        let home = xenia_home(Os::Windows, dir.path());
        let text = fs::read_to_string(home.join("xenia-canary.config.toml")).unwrap();
        assert!(text.contains("keyboard_mode=0"), "{text}");
        assert!(text.contains("[HID.WinKey]"), "{text}");
        assert!(text.contains("keybind_left_thumb_up=\"\""), "{text}");
    }

    #[test]
    fn the_keyboard_presses_only_what_the_ps3_needs() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("input_configs/global/Default.yml");
        let text = || fs::read_to_string(&file).unwrap();
        rpcs3_controller(dir.path(), None).unwrap();
        assert!(text().contains("    Cross: Return,Space\n"));
        assert!(text().contains("    Left Stick Up: W\n"));
        assert!(text().contains("    Right Stick Up: \"\"\n"));
        assert!(!text().contains(": X\n"));
        assert!(text().contains("    L3: \"\"\n") && text().contains("    R1: PgDown\n"));
        let with = |name: &str| {
            rpcs3_controller(dir.path(), Some(name)).unwrap();
            text()
        };
        let sony = with("DualSense Wireless Controller");
        let xbox = with("Xbox Wireless Controller");
        if cfg!(target_os = "linux") {
            assert!(sony.contains("Handler: Evdev\n  Device: \"DualSense Wireless Controller\"\n"));
            assert!(xbox.ends_with("Handler: Evdev\n  Device: \"Xbox Wireless Controller\"\n"));
        } else {
            assert!(sony.ends_with("Handler: DualSense\n  Device: \"DualSense Pad #1\"\n"));
            assert!(xbox.ends_with("Handler: SDL\n  Device: \"Xbox Wireless Controller 1\"\n"));
        }
        // What somebody set up in RPCS3 stays.
        fs::write(&file, "Player 1 Input:\n  Handler: Keyboard\n").unwrap();
        rpcs3_controller(dir.path(), None).unwrap();
        assert_eq!(text(), "Player 1 Input:\n  Handler: Keyboard\n");
    }

    #[test]
    fn rpcs3_starts_in_a_window_unless_asked() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.yml");
        let values = [
            ("Miscellaneous", "Start games in fullscreen mode", "false"),
            ("Miscellaneous", "Exit RPCS3 when process finishes", "true"),
        ];
        fs::write(
            &file,
            "Core:\n  A: 1\nMiscellaneous:\n  Start games in fullscreen mode: true\n  Other: 2\nLog: {}\n",
        )
        .unwrap();
        Consoles::rpcs3_config(&file, &values).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "Core:\n  A: 1\nMiscellaneous:\n  Exit RPCS3 when process finishes: true\n  Start games in fullscreen mode: false\n  Other: 2\nLog: {}\n"
        );
        let fresh = dir.path().join("new/config.yml");
        Consoles::rpcs3_config(&fresh, &values).unwrap();
        assert!(fs::read_to_string(&fresh)
            .unwrap()
            .starts_with("Miscellaneous:\n  Exit"));
    }

    #[test]
    fn unreal_tournament_iii_on_the_xbox_360_runs_past_30() {
        let (name, text) = XENIA_UT3_PATCH;
        assert!(name.starts_with("4D5707DB ") && name.ends_with(".patch.toml"));
        // The one release of the game there is, the only one it fits.
        assert!(text.contains("title_id = \"4D5707DB\""));
        assert!(text.contains("hash = \"5E6434A23E7BA4AE\""));
        assert!(text.contains("is_enabled = true"));
    }

    fn xbox() -> &'static Emulator {
        Emulator::for_title("uc").unwrap()
    }

    fn boot_rom() -> Vec<u8> {
        let mut rom = vec![0; 512];
        rom[..2].copy_from_slice(&[0x33, 0xc0]);
        rom[510..].copy_from_slice(&[0x02, 0xee]);
        rom
    }

    #[test]
    fn what_is_dropped_is_remembered_and_never_touched() {
        let dir = tempfile::tempdir().unwrap();
        let theirs = dir.path().join("theirs");
        let ours = dir.path().join("ours");
        fs::create_dir_all(theirs.join("Xbox")).unwrap();
        fs::write(theirs.join("Xbox/mcpx.bin"), boot_rom()).unwrap();
        fs::write(theirs.join("Xbox/Complex_4627.bin"), vec![0; 262_144]).unwrap();
        let mut consoles = Consoles::default();
        let taken = consoles.take(std::slice::from_ref(&theirs), Some("u2x"));
        assert_eq!(taken, Some(Taken::For("u2x".into())));
        consoles.save(&ours).unwrap();
        let consoles = Consoles::load(&ours);
        let titles = consoles.titles(&ours);
        let u2x = titles.iter().find(|state| state.title == "u2x").unwrap();
        assert!(u2x.files.iter().all(|(_, there)| *there));
        assert!(!u2x.complete() && !u2x.ready);
        assert_eq!(fs::read_dir(theirs.join("Xbox")).unwrap().count(), 2);
        // A file that has gone is asked for again.
        fs::remove_file(theirs.join("Xbox/mcpx.bin")).unwrap();
        let titles = consoles.titles(&ours);
        let u2x = titles.iter().find(|state| state.title == "u2x").unwrap();
        assert_eq!(u2x.files[0], (SystemFile::XboxBootRom, false));
    }

    #[test]
    fn a_file_that_moved_is_found_by_what_is_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let before = dir.path().join("discs/Xbox/mcpx.bin");
        fs::create_dir_all(before.parent().unwrap()).unwrap();
        fs::write(&before, boot_rom()).unwrap();
        let mut consoles = Consoles::default();
        consoles.take(std::slice::from_ref(&before), None).unwrap();
        // Everything is where it was: nothing to do.
        assert!(!consoles.find_moved());
        // The folder and the file have other names now.
        let folder = dir.path().join("discs/Consoles (clean)");
        crate::patient::rename(before.parent().unwrap(), &folder).unwrap();
        crate::patient::rename(folder.join("mcpx.bin"), folder.join("Boot ROM.bin")).unwrap();
        fs::write(folder.join("Another.bin"), [1; 512]).unwrap();
        assert!(consoles.find_moved());
        assert_eq!(
            consoles.places().collect::<Vec<_>>(),
            [folder.join("Boot ROM.bin")]
        );
        // Gone for good: the place stays, in case the disk comes back.
        fs::remove_file(folder.join("Boot ROM.bin")).unwrap();
        assert!(!consoles.find_moved());
        assert_eq!(consoles.places().count(), 1);
    }

    #[test]
    fn what_changed_during_a_search_or_a_copy_is_not_written_over() {
        let game = |path: &str| Game {
            path: path.into(),
            begins: None,
        };
        let mut before = Consoles::default();
        for title in ["uc", "uc2", "dc"] {
            before.games.insert(title.into(), game("old"));
        }
        let mut found = before.clone();
        for title in ["uc", "uc2", "dc"] {
            found.games.insert(title.into(), game("found"));
        }
        // Meanwhile one was removed, one brought anew and one drawn sharper.
        let mut now = before.clone();
        now.games.remove("uc");
        now.games.insert("uc2".into(), game("new"));
        now.plain.insert("dc".into());
        let mut followed = now.clone();
        followed.follow(&found, &before);
        assert_eq!(followed.games.get("uc"), None);
        assert_eq!(followed.games["uc2"], game("new"));
        assert_eq!(followed.games["dc"], game("found"));
        assert!(followed.plain.contains("dc"));
        // What was dropped counts in any case, and nothing else changes.
        let mut brought = before.clone();
        brought.games.insert("ps2".into(), game("brought"));
        now.take_over(&brought, &before);
        assert_eq!(now.games["ps2"], game("brought"));
        assert_eq!(now.games["uc2"], game("new"));
        assert_eq!(now.games.get("uc"), None);
    }

    #[test]
    fn the_search_takes_the_nearest_first_and_leaves_what_is_built() {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "a/b/c/far.iso",
            "z/near.iso",
            "target/no.bin",
            "X.app/no.bin",
            ".git/no.bin",
        ] {
            let file = dir.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        }
        let until = std::time::Instant::now() + LONGEST_SEARCH;
        let names: Vec<_> = nearest_first(vec![dir.path().to_owned()], until)
            .iter()
            .map(|file| file.file_name().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["near.iso", "far.iso"]);
    }

    #[test]
    fn a_controller_file_of_rpcs3_cut_short_is_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("input_configs/global/Default.yml");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "").unwrap();
        rpcs3_controller(dir.path(), None).unwrap();
        assert!(fs::read_to_string(&file).unwrap().starts_with(RPCS3_OURS));
        fs::write(&file, "Player 1 Input:\n  Handler: Keyboard\n").unwrap();
        rpcs3_controller(dir.path(), None).unwrap();
        assert!(!fs::read_to_string(&file).unwrap().starts_with(RPCS3_OURS));
    }

    #[test]
    fn files_that_are_for_no_console_are_left_to_others() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Unreal2.iso");
        fs::write(&file, b"a disc for the PC").unwrap();
        assert_eq!(Consoles::default().take(&[file], None), None);
    }

    #[test]
    fn a_complete_xbox_disc_is_read_from_where_the_game_begins() {
        let game = Game {
            path: "/games/a \"b\", c.iso".into(),
            begins: Some(0x1830_0000),
        };
        let arguments = arguments(xbox(), Path::new("/d"), &game, Screen::Fullscreen);
        let last = arguments.last().unwrap().to_str().unwrap();
        let described: serde_json::Value =
            serde_json::from_str(last.strip_prefix("json:").unwrap()).unwrap();
        assert_eq!(described["offset"], 0x1830_0000);
        assert_eq!(described["file"]["filename"], "/games/a \"b\", c.iso");
        assert_eq!(arguments[1], Path::new("/d").join("xemu.toml"));
        assert_eq!(arguments[2], "-full-screen");
    }

    #[test]
    fn the_version_before_runs_until_the_new_one_is_there_and_again_on_request() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let emulator = xbox();
        let Some(build) = emulator.build(Os::current(), Arch::current()) else {
            return;
        };
        let program = |folder: &Path| {
            build
                .program
                .split('/')
                .fold(folder.to_owned(), |at, part| at.join(part))
        };
        let put = |folder: &Path| {
            let program = program(folder);
            fs::create_dir_all(program.parent().unwrap()).unwrap();
            fs::write(program, "x").unwrap();
        };
        // An older Deck16 put its version there.
        let older = data.join(DIR_NAME).join("xemu-0.1");
        put(&older);
        versions::note(data, &emulator.id, "0.1", &older, &build.program);
        assert_eq!(program_in_use(emulator, build, data), program(&older));
        assert!(versions::states(data)[0].waiting);
        // Nothing newer has been here yet, so there is nothing to go back from.
        assert!(versions::go_back(data, "xemu").is_err());
        // This one fetches its own: that one runs, the older one stays.
        let newer = program_dir(emulator, data);
        put(&newer);
        assert_eq!(program_in_use(emulator, build, data), program(&newer));
        let state = versions::states(data).remove(0);
        assert_eq!(
            (state.id.as_str(), state.back, state.waiting),
            ("xemu", false, false)
        );
        assert_eq!(state.previous.as_deref(), Some("0.1"));
        assert_eq!(versions::go_back(data, "xemu").as_deref(), Ok("0.1"));
        assert_eq!(program_in_use(emulator, build, data), program(&older));
        let state = versions::states(data).remove(0);
        assert_eq!((state.version.as_str(), state.back), ("0.1", true));
        assert_eq!(state.previous.as_deref(), Some(emulator.version_here()));
        versions::go_forward(data, "xemu").unwrap();
        assert_eq!(program_in_use(emulator, build, data), program(&newer));
        // Without a version before there is no way back.
        fs::remove_dir_all(&older).unwrap();
        let no_way = versions::VersionError::NoPrevious("xemu".into());
        assert_eq!(versions::go_back(data, "xemu"), Err(no_way));
        assert_eq!(
            versions::go_back(data, "nothing").unwrap_err().code(),
            "component-unknown"
        );
    }

    #[test]
    fn no_button_of_the_dreamcast_is_laid_twice() {
        for text in [FLYCAST_UT, FLYCAST_PLAIN] {
            let (analog, digital) = text.split_once("[digital]").unwrap();
            for part in [analog, digital] {
                let targets = part.lines().filter_map(|line| line.split_once(":btn_"));
                let mut seen = std::collections::BTreeSet::new();
                assert!(targets.into_iter().all(|(_, to)| seen.insert(to)), "{part}");
            }
        }
    }

    #[test]
    fn unreal_tournament_on_the_dreamcast_gets_its_controls_once() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("mappings");
        flycast_controls(&folder, &Profile::default()).unwrap();
        let file = folder.join("SDL_PS4 Controller_T15125N.cfg");
        let written = fs::read_to_string(&file).unwrap();
        assert!(written.contains("mapping_name = Deck16: PS4 Controller"));
        assert!(written.contains("bind8 = 5+:btn_trigger_right"));
        // What the user changed in Flycast stays.
        assert!(!folder.join("SDL_PS4 Controller.cfg").exists());
        // A profile of the user's own lays the buttons elsewhere.
        let swapped = Profile {
            buttons: [(
                crate::controls::Control::South,
                crate::controls::Control::East,
            )]
            .into(),
            ..Profile::default()
        };
        flycast_controls(&folder, &swapped).unwrap();
        let plain = fs::read_to_string(folder.join("SDL_PS4 Controller.cfg")).unwrap();
        assert!(plain.contains("bind0 = 1:btn_a"), "{plain}");
        flycast_controls(&folder, &Profile::default()).unwrap();
        assert!(!folder.join("SDL_PS4 Controller.cfg").exists());
        // What the user changed in Flycast stays.
        fs::write(&file, "mine").unwrap();
        flycast_controls(&folder, &swapped).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine");
    }

    #[test]
    fn a_game_that_falls_over_with_a_new_version_gets_the_way_back_offered() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let emulator = xbox();
        let Some(build) = emulator.build(Os::current(), Arch::current()) else {
            return;
        };
        let put = |folder: &Path| {
            let program = build
                .program
                .split('/')
                .fold(folder.to_owned(), |at, part| at.join(part));
            fs::create_dir_all(program.parent().unwrap()).unwrap();
            fs::write(program, "x").unwrap();
        };
        let newer = program_dir(emulator, data);
        put(&newer);
        // Nothing to go back to: nothing to offer.
        assert_eq!(versions::after_game(data, "uc", false, 3), None);
        let older = data.join(DIR_NAME).join("xemu-0.1");
        put(&older);
        versions::note(data, &emulator.id, "0.1", &older, &build.program);
        versions::note(
            data,
            &emulator.id,
            emulator.version_here(),
            &newer,
            &build.program,
        );
        let offer = versions::after_game(data, "uc", false, 3).unwrap();
        assert_eq!((offer.id.as_str(), offer.to.as_str()), ("xemu", "0.1"));
        assert_eq!(offer.from, emulator.version_here());
        // A short game that ended well proves nothing and offers nothing.
        assert_eq!(versions::after_game(data, "uc", true, 3), None);
        assert!(versions::after_game(data, "uc", false, 3).is_some());
        // Once a game ran for a while the version has shown that it works.
        assert_eq!(
            versions::after_game(data, "uc", true, versions::PROVED_AFTER),
            None
        );
        assert_eq!(versions::after_game(data, "uc", false, 3), None);
        assert_eq!(versions::after_game(data, "ut99", false, 3), None);
    }

    #[test]
    fn settings_of_the_user_stay() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a/x.toml");
        let values = [("general.updates", "check", "false".to_owned())];
        change(&file, "", &values).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text.trim(), "[general.updates]\ncheck=false");
        fs::write(
            &file,
            "[display]\nscale = 3\n[general.updates]\ncheck = true\n",
        )
        .unwrap();
        change(&file, "", &values).unwrap();
        // What the user changed by hand after Deck16 stays.
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(
            text,
            "[display]\nscale = 3\n[general.updates]\ncheck = true\n"
        );
        // Once set back to what Deck16 wrote, Deck16 takes care of it again.
        fs::write(&file, "[general.updates]\ncheck = false\n").unwrap();
        let values = [("general.updates", "check", "true".to_owned())];
        change(&file, "", &values).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "[general.updates]\ncheck=true\n"
        );
    }

    #[test]
    fn a_remark_behind_a_value_is_not_a_choice() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("xenia.toml");
        change(&file, "", &[("HID.Key", "keybind_a", "\"\"".to_owned())]).unwrap();
        // The emulator writes its file anew, with what each value is for.
        fs::write(
            &file,
            "[HID.Key]\nkeybind_a = \"\"          \t# List of keys, \"quoted\" too\n",
        )
        .unwrap();
        change(
            &file,
            "",
            &[("HID.Key", "keybind_a", "\"0x20\"".to_owned())],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "[HID.Key]\nkeybind_a=\"0x20\"\n"
        );
        // What somebody set there stays, remark or not.
        fs::write(&file, "[HID.Key]\nkeybind_a = \"F # 1\"  # mine\n").unwrap();
        change(&file, "", &[("HID.Key", "keybind_a", "\"\"".to_owned())]).unwrap();
        assert!(fs::read_to_string(&file).unwrap().contains("\"F # 1\""));
        assert_eq!(without_remark(&file, "true \t# on"), "true");
        assert_eq!(without_remark(&file, "\"a\\\"b\" # c"), "\"a\\\"b\"");
        // Other kinds of files have no remarks behind a value.
        assert_eq!(without_remark(Path::new("a.ini"), "x # y"), "x # y");
    }

    #[test]
    fn a_window_is_laid_whatever_the_emulator_noted() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("emu.cfg");
        lay(&file, "", &[("window", "left", "100".to_owned())]).unwrap();
        // The emulator ends and writes down where its window was dragged to.
        fs::write(&file, "[window]\nleft = 2400\n").unwrap();
        change(&file, "", &[("window", "left", "100".to_owned())]).unwrap();
        assert!(fs::read_to_string(&file).unwrap().contains("2400"));
        lay(&file, "", &[("window", "left", "100".to_owned())]).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[window]\nleft=100\n");
    }

    #[cfg(unix)]
    #[test]
    fn the_keyboard_plays_on_an_xbox_without_a_controller() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("xemu.toml");
        fs::write(&file, "[general]\nshow_welcome = false\n").unwrap();
        let port = |pad| {
            xemu_port(&file, pad).unwrap();
            let text = fs::read_to_string(&file).unwrap();
            crate::screen::value_of(&text, "input.bindings", "port1").map(str::to_owned)
        };
        assert_eq!(port(true), None);
        assert_eq!(port(false).as_deref(), Some("'keyboard'"));
        assert_eq!(port(true).as_deref(), Some("''"));
        // The controller xemu has taken stays.
        fs::write(&file, "[input.bindings]\nport1 = '0300'\n").unwrap();
        assert_eq!(port(true).as_deref(), Some("'0300'"));
    }

    #[test]
    fn the_consoles_that_know_only_a_controller_say_so() {
        let dir = tempfile::tempdir().unwrap();
        let titles = Consoles::default().titles(dir.path());
        let needs = |title: &str| {
            let state = titles.iter().find(|state| state.title == title);
            state.map(|state| state.needs_pad)
        };
        // Where an emulator runs here at all. The ports take the keyboard.
        for (title, pad) in [
            ("u2x", true),
            ("ut3x360", true),
            ("dc", false),
            ("ps2", false),
            ("ut3ps3", false),
        ] {
            assert!(needs(title).is_none_or(|needs| needs == pad), "{title}");
        }
        for title in ["uc", "uc2"] {
            let played = titles.iter().find(|state| state.title == title);
            assert!(played.is_none_or(|state| state.needs_pad != state.port));
        }
        let mut consoles = Consoles::default();
        consoles.choose_port("uc2", false);
        let titles = consoles.titles(dir.path());
        let uc2 = titles.iter().find(|state| state.title == "uc2");
        assert!(uc2.is_none_or(|state| state.needs_pad && !state.port));
    }

    #[test]
    fn a_title_is_sharper_until_the_user_wants_it_plain() {
        let dir = tempfile::tempdir().unwrap();
        let emulator = Emulator::for_title("dc").unwrap();
        let mut consoles = Consoles::default();
        let mut resolution = |picture: Picture| {
            consoles.choose_picture("dc", picture);
            let wishes = Wishes {
                profile: &Profile::default(),
                player: "",
                pad: None,
                picture: consoles.picture("dc"),
                fps: None,
            };
            let program = dir.path().join("flycast");
            consoles
                .write_settings(emulator, dir.path(), &program, wishes)
                .unwrap();
            let home = flycast_home(Os::current(), dir.path(), &program);
            fs::read_to_string(home.join("emu.cfg")).unwrap()
        };
        assert!(resolution(Picture::Balanced).contains("rend.Resolution=1440"));
        assert!(resolution(Picture::Original).contains("rend.Resolution=480"));
        assert!(resolution(Picture::Maximum).contains("rend.Resolution=2400"));
        assert!(resolution(Picture::Balanced).contains("rend.Resolution=1440"));
    }

    #[test]
    fn every_emulator_is_set_up_with_its_counter_the_first_time() {
        for emulator in emulators() {
            let dir = tempfile::tempdir().unwrap();
            let program = dir.path().join("program");
            let wishes = Wishes {
                profile: &Profile::default(),
                player: "",
                pad: None,
                picture: Picture::Balanced,
                fps: Some(true),
            };
            let laid = Consoles::default().write_settings(emulator, dir.path(), &program, wishes);
            assert!(laid.is_ok(), "{}: {laid:?}", emulator.id);
        }
    }

    #[test]
    fn rpcs3_shows_its_pictures_a_second_and_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.yml");
        fs::write(&file, "Core:\n  A: 1\nVideo:\n  Vblank Rate: 120\nAudio:\n").unwrap();
        rpcs3_counter(&file, false).unwrap();
        assert!(!fs::read_to_string(&file).unwrap().contains("Overlay"));
        rpcs3_counter(&file, true).unwrap();
        let first = fs::read_to_string(&file).unwrap();
        assert_eq!(
            first,
            "Core:\n  A: 1\nVideo:\n  Performance Overlay:\n    Enabled: true\n    \
             Detail level: Minimal\n    Font size (px): 16\n  Vblank Rate: 120\nAudio:\n"
        );
        // As RPCS3 writes it, with something somebody chose there.
        let whole = first
            .replace("true", "false\n    Enable Framerate Graph: false")
            .replace("Minimal", "High")
            .replace("(px): 16", "(px): 10");
        fs::write(&file, &whole).unwrap();
        rpcs3_counter(&file, true).unwrap();
        let after = fs::read_to_string(&file).unwrap();
        let wanted = whole
            .replace("Enabled: false", "Enabled: true")
            .replace("(px): 10", "(px): 16");
        assert_eq!(after, wanted);
        rpcs3_counter(&file, false).unwrap();
        assert!(fs::read_to_string(&file)
            .unwrap()
            .contains("Enabled: false"));
    }

    #[test]
    fn a_weak_chip_draws_the_middle_level_as_the_console_did() {
        assert_eq!((costly_balanced(true), costly_balanced(false)), (1, 2));
    }

    #[test]
    fn a_title_that_needs_much_goes_by_the_chip_until_the_user_chooses() {
        let mut consoles = Consoles::default();
        for title in ["ut3ps3", "ut3x360"] {
            assert_eq!(consoles.sharp(title), strong_graphics(), "{title}");
            consoles.choose_sharp(title, true);
            assert!(consoles.sharp(title), "{title}");
            consoles.choose_sharp(title, false);
            assert!(!consoles.sharp(title), "{title}");
        }
        assert!(consoles.sharp("ps2"));
        assert_eq!(graphics_cores("  |   \"gpu-core-count\" = 16\n"), 16);
        assert_eq!(graphics_cores("nothing"), 0);
    }

    #[test]
    fn the_bios_is_linked_and_not_copied() {
        let dir = tempfile::tempdir().unwrap();
        let bios = dir.path().join("SCPH.bin");
        fs::write(&bios, b"bios").unwrap();
        let mut consoles = Consoles::default();
        consoles
            .files
            .insert(SystemFile::PlayStation2Bios, bios.clone());
        let data = dir.path().join("data");
        let emulator = Emulator::for_title("ps2").unwrap();
        for _ in 0..2 {
            consoles
                .write_settings(
                    emulator,
                    &data,
                    Path::new(""),
                    Wishes {
                        profile: &Profile::default(),
                        player: "",
                        pad: Some("DualSense Wireless Controller"),
                        picture: Picture::Balanced,
                        fps: Some(true),
                    },
                )
                .unwrap();
        }
        let laid = data.join("PCSX2/bios/SCPH.bin");
        assert_eq!(fs::read(&laid).unwrap(), b"bios");
        #[cfg(unix)]
        assert_eq!(fs::read_link(laid).unwrap(), bios);
        let text = fs::read_to_string(data.join("PCSX2/inis/PCSX2.ini")).unwrap();
        assert!(text.contains("BIOS=SCPH.bin"));
        assert_eq!(text.matches("[Pad1]").count(), 1);
        // The patch that shows every picture, for each disc its own, once.
        for (disc, patch) in [
            ("SLES-50074_4A805DF1", "Enable = 50 FPS"),
            ("SLUS-20034_5751CAC1", "Enable = 60 FPS"),
        ] {
            let file = data.join(format!("PCSX2/gamesettings/{disc}.ini"));
            assert_eq!(
                fs::read_to_string(file).unwrap(),
                format!("[Patches]\n{patch}\n\n[EmuCore/Speedhacks]\nEECycleRate = 2\n")
            );
        }
    }

    #[test]
    fn a_patch_of_pcsx2_goes_beside_the_others_and_stays_out_once_taken_out() {
        let dir = tempfile::tempdir().unwrap();
        const SPEED: &str = "\n[EmuCore/Speedhacks]\nEECycleRate = 2\n";
        // Somebody has switched on another patch and set something else.
        let file = dir.path().join("gamesettings/SLES-50074_4A805DF1.ini");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let theirs = "[EmuCore/GS]\nupscale_multiplier = 2\n\n[Patches]\nEnable = Widescreen 16:9\n\n[Pad1]\nType = DualShock2\n";
        fs::write(&file, theirs).unwrap();
        pcsx2_patch(&file, "50 FPS").unwrap();
        let both = theirs.replace("[Patches]\n", "[Patches]\nEnable = 50 FPS\n");
        assert_eq!(fs::read_to_string(&file).unwrap(), both.clone() + SPEED);
        // Taken out again in PCSX2, both stay out; so does a file PCSX2
        // threw away with them.
        fs::write(&file, theirs).unwrap();
        pcsx2_patch(&file, "50 FPS").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), theirs);
        fs::remove_file(&file).unwrap();
        pcsx2_patch(&file, "50 FPS").unwrap();
        assert!(!file.exists());
        // What is there already is not written a second time, and a speed
        // somebody chose for the console's processor stays.
        let other = dir.path().join("gamesettings/SLUS-20034_5751CAC1.ini");
        let chosen =
            "[Patches]\nEnable=60 FPS\n\n[EmuCore/Speedhacks]\nEECycleSkip = 1\nEECycleRate = 0\n";
        fs::write(&other, chosen).unwrap();
        pcsx2_patch(&other, "60 FPS").unwrap();
        assert_eq!(fs::read_to_string(&other).unwrap(), chosen);
        // A game that got the patch from an earlier Deck16 gets the speed
        // of the processor later, once.
        let earlier = dir.path().join("earlier/SLES-50074_4A805DF1.ini");
        fs::create_dir_all(earlier.parent().unwrap()).unwrap();
        fs::write(&earlier, "[Patches]\nEnable = 50 FPS\n").unwrap();
        let mut written = Written::load(&earlier);
        written.note("Patches/Enable", "50 FPS");
        written.save().unwrap();
        pcsx2_patch(&earlier, "50 FPS").unwrap();
        assert_eq!(
            fs::read_to_string(&earlier).unwrap(),
            format!("[Patches]\nEnable = 50 FPS\n{SPEED}")
        );
        // Where nothing can be written, that is said and nothing breaks.
        let nowhere = dir.path().join("earlier/SLES-50074_4A805DF1.ini/x.ini");
        assert!(pcsx2_patch(&nowhere, "50 FPS").is_err());
    }
}
