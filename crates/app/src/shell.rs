// SPDX-License-Identifier: GPL-3.0-only

//! What the app window can ask for, without any window in sight.
//!
//! Everything here is a direct call into the core. The Tauri commands in
//! `lib.rs` only pass arguments and results through, so the tests of this
//! module cover what the interface gets.

use deck16_core::api::{build_info, BuildInfo, ErrorInfo};
use deck16_core::art::{Art, ArtLibrary};
use deck16_core::catalog::{overview_for_this_machine, Catalog, CatalogStore, MachineOverview};
use deck16_core::cdkey;
use deck16_core::classic;
use deck16_core::demos;
use deck16_core::diagnostics::{diagnostics, CatalogStatus, Diagnostics};
use deck16_core::disc;
use deck16_core::drive::{self, Inserted, Missing, Mounted, Way};
use deck16_core::dropped::{self, Find};
use deck16_core::early_pads;
use deck16_core::emulator::picture::Picture;
use deck16_core::emulator::{self, Consoles, Emulator, TitleState};
use deck16_core::fine::{self, Fine};
use deck16_core::install::own::{self, Brought};
use deck16_core::install::packs;
use deck16_core::install::{self, Cancel, InstallError, Plan, Progress, Step};
use deck16_core::known;
use deck16_core::listed;
use deck16_core::log::{Level, Log};
use deck16_core::measure;
use deck16_core::mods::{self, Mods};
use deck16_core::needs;
use deck16_core::online;
use deck16_core::patch_trial;
use deck16_core::platform::Os;
use deck16_core::play::{self, Extra, Installed, Password, PlayError, Visitor};
use deck16_core::quick::{self, Beginning, QuickStart};
use deck16_core::ratings::{ratings, Rated};
use deck16_core::remove;
use deck16_core::screen::{self, Screen, Screens};
use deck16_core::servers::{
    ahead, listed_games, Answer, Entered, SavedServers, ServerBook, ServerError, ServerList, Visit,
};
use deck16_core::settings::{self, Settings};
use deck16_core::style::{self, Effects, Offer, Profile, Style, Styles, Tuning, Wish};
use deck16_core::vault::{pick_picture, Vault, VaultError};
use deck16_core::versions;
use deck16_core::wine;
use serde::Serialize;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use crate::graphics;
use crate::session::{GameEnd, Session};

/// Every page outside the app the interface can have opened, by name. The
/// interface sends the name and never an address.
const LINKS: &str = include_str!("../links.json");

/// Codes of the errors that come from this shell and not from the core.
pub const ERROR_CODES: [&str; 11] = [
    "version-not-changed",
    "demo-gone",
    "demo-name",
    "demo-not-changed",
    "disc-not-read",
    "own-files-missing",
    "install-running",
    "link-not-opened",
    "storage-in-use",
    "style-not-ready",
    "unknown-link",
];

/// An error about a recorded match.
fn demo_error(code: &'static str, message: String) -> ErrorInfo {
    ErrorInfo {
        code,
        message,
        details: Vec::new(),
    }
}

/// Problems the interface may write into the log per run. A loop in the
/// interface must not flush everything else out of the log.
const MAX_REPORTED_PROBLEMS: u32 = 50;

/// A game that falls over within so many seconds did not get to its menu.
const AT_ITS_START: u64 = 20;

/// How long a game may take to end by itself.
const PATIENCE: Duration = Duration::from_secs(10);
/// For Unreal Tournament 4: on a slow computer 10 seconds were too short for
/// it in several starts. After one that was cut off hard, its sign-in was
/// refused at the next start, so it may be that it writes that as it ends.
const PATIENCE_UT4: Duration = Duration::from_secs(40);
/// The same for an emulator, which may have to write the saves of a console.
const PATIENCE_EMULATOR: Duration = Duration::from_secs(20);

/// The screen a window is to open on, as the helper of Wine counts: left,
/// top, width and height. `None` where the game cannot be sent anywhere.
fn window_screen(display: screen::Display) -> Option<(i32, i32, u32, u32)> {
    let (left, top) = display.origin?;
    Some((left, top, display.size.0, display.size.1))
}

/// What the interface needs to draw its first screen, in one answer.
#[derive(Debug, Serialize)]
pub struct Start {
    pub build: BuildInfo,
    pub catalog: CatalogStatus,
    pub machine: MachineOverview,
    pub settings: Settings,
    /// Why the stored settings are not in use, if they are not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings_problem: Option<ErrorInfo>,
    /// The names of all pictures that can be loaded.
    pub art: Vec<String>,
    /// The games whose servers can be listed.
    pub server_games: Vec<&'static str>,
    /// The titles for consoles that can be played here.
    pub consoles: Vec<TitleState>,
    /// A Deck16 newer than this one, if the list of versions that came with
    /// the daily look knows of one: its version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub newer_version: Option<String>,
    /// Whether Deck16 can install games on this system.
    pub installs: bool,
    /// The pictures are drawn by what is built into the processor.
    pub modest_graphics: bool,
    /// The interface is drawn without the graphics card, and then knows no
    /// space: the back of a box would shine through its front.
    pub flat: bool,
    /// How well the versions run on this system.
    pub ratings: Vec<&'static Rated>,
}

/// What became of the dropped things the user chose.
#[derive(Debug, Default, Serialize)]
pub struct BroughtView {
    /// Games that are now to be installed from them.
    pub games: Vec<String>,
    /// Titles for consoles that got something.
    pub titles: Vec<String>,
    /// How many maps and the like went into which game.
    pub added: Vec<(String, u32)>,
    /// How many of them were there already and stayed as they were.
    pub kept: u32,
    /// What turned out to be nothing after all.
    pub nothing: Vec<String>,
    /// Files Deck16 will use from where they are and not fetch.
    pub remembered: u32,
    /// Games with a newer patch now, and which.
    pub patches: Vec<(String, String)>,
    /// What went into the library of mods.
    pub mods: Vec<BroughtMod>,
    /// How many recorded matches went to which game.
    pub recordings: Vec<(String, u32)>,
}

/// The disc in the drive, if it has a game that can be brought here.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct InsertedView {
    pub game: String,
    /// Which one of several, if it says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    pub way: Way,
    /// Discs of this game that are read already.
    pub read: usize,
}

/// What reading a disc came to.
#[derive(Debug, Default, Serialize)]
pub struct ReadView {
    /// All that is needed is there, and this is to be set up now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brought: Option<BroughtView>,
    /// The disc that is wanted next, where that is known. Without it and
    /// without `brought`, only the user knows whether there is another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<u32>,
}

/// A mod of the user's own that is in the library now.
#[derive(Debug, Serialize)]
pub struct BroughtMod {
    pub game: String,
    pub id: String,
    pub name: String,
    /// It was not there before, so undoing means removing it.
    pub fresh: bool,
    /// It is in the game. Otherwise another mod is in its way, or the game
    /// is running.
    pub on: bool,
    /// The packages it was made with that are nowhere to be seen.
    pub needs: Vec<String>,
}

/// The fine choices, what can be chosen and what the screen shows.
#[derive(Debug, Serialize)]
pub struct FineView {
    #[serde(flatten)]
    pub fine: Fine,
    pub can: BTreeMap<&'static str, fine::Can>,
    pub hertz: Option<u32>,
    /// Whether the game that was asked for keeps to the screen by itself.
    pub held: bool,
    /// The size of the picture without a choice, for the game asked for.
    pub screen: Option<(u32, u32)>,
    /// What the game that was asked for is set to by itself.
    pub now: fine::Now,
}

/// Everything about "Original" and "Remastered", in one answer.
#[derive(Debug, Serialize)]
pub struct StylesView {
    pub profile: Profile,
    /// How each game was started last.
    pub last: BTreeMap<String, Style>,
    pub games: BTreeMap<&'static str, Offer>,
}

/// What to do with a set of mods.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SetWork {
    /// Remember what is on under this name.
    Keep,
    /// Switch on what is in it and off what is not.
    Use,
    Drop,
}

/// The ways in which a game can be started.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct How {
    /// Only look on at a server.
    pub watch: bool,
    /// For a server that asks for one. Goes to the game and nowhere else.
    #[serde(default)]
    pub password: Option<Password>,
    pub screen: Option<Screen>,
    pub style: Option<Style>,
    pub extra: Option<Extra>,
    /// A map to begin with.
    #[serde(default)]
    pub map: Option<Beginning>,
    /// A mod from the library that is started as a game of its own.
    #[serde(default)]
    pub own: Option<String>,
    /// A recorded match to watch.
    #[serde(default)]
    pub demo: Option<String>,
    /// Count its pictures in a scene that is always the same.
    #[serde(default)]
    pub measure: bool,
    /// The game may read mouse and keyboard past the system, where it can.
    /// macOS asks for "Input Monitoring" once before it allows that.
    #[serde(default)]
    pub raw_input: bool,
    /// The game may open the microphone, for its voice chat.
    #[serde(default)]
    pub voice_chat: bool,
}

pub struct Shell {
    data_dir: PathBuf,
    built_in_catalog: Cow<'static, [u8]>,
    art: ArtLibrary,
    vault: Vault,
    mods: Mods,
    log: Log,
    reported: AtomicU32,
    /// Deck16 is being closed.
    closing: AtomicBool,
    /// The catalog in use since the start.
    catalog: OnceLock<Catalog>,
    servers: ServerBook,
    session: Arc<Session>,
    /// The games that fell over right at their start with a graphics level:
    /// `true` until one start without it, `false` during that one.
    plain: Arc<Mutex<BTreeMap<String, bool>>>,
    /// Stops the installations that are running, by game.
    installing: Mutex<BTreeMap<String, Cancel>>,
    /// Stops the mods that are on their way, by their page, and the files of
    /// servers, by address.
    fetching: Mutex<BTreeMap<String, Cancel>>,
    /// The images of original discs the user chose, by game. Only their
    /// names go to the interface.
    discs: Mutex<BTreeMap<String, PathBuf>>,
    /// What the user dropped onto the window last.
    dropped: Mutex<Vec<PathBuf>>,
    /// What was found in it, until the user has chosen.
    found: Mutex<(dropped::Context, Vec<Find>)>,
    /// Stops the look at dropped files or the work with them.
    looking: Mutex<Option<Cancel>>,
    /// The games on the discs in the drives.
    inserted: Mutex<Vec<Inserted>>,
    /// Stops the reading of a disc.
    reading: Mutex<Option<Cancel>>,
    /// What the user has of a game nobody may offer, until it is installed.
    own: Mutex<BTreeMap<String, Vec<PathBuf>>>,
    /// The same for a second try, until the game is there. Also on the disk:
    /// Deck16 may be closed in between.
    again: Mutex<BTreeMap<String, Vec<PathBuf>>>,
    /// One change to the styles at a time: each reads the file, changes one
    /// thing and writes it again, and the interface sends two at once.
    styles: Mutex<()>,
    /// Held while this Deck16 runs, if it is the only one with this folder.
    alone: Option<std::fs::File>,
    /// Another Deck16 runs with this folder.
    elsewhere: bool,
    /// One fetch of the start screen's title at a time, and one try a run:
    /// true once it was tried.
    theme_tried: Mutex<bool>,
    /// Where the games are whose music is in the player. Finding a game
    /// anew for every track would let the player wait.
    music_places: Mutex<HashMap<String, play::Place>>,
    /// Keys typed while their games are still being installed. Only in
    /// memory, until the game is there; never on the disk or in the log.
    keys: Mutex<HashMap<String, String>>,
    /// Files of the user that were gone and have been looked for.
    moved: Mutex<BTreeSet<PathBuf>>,
}

/// Which files a game is still to be installed from.
const AGAIN: &str = "to-install.json";

/// The file every Deck16 with the same folder tries to hold for itself.
const IN_USE: &str = "in-use.lock";

impl Shell {
    /// Another Deck16 runs with the same folder: its process, if it said.
    /// `None` if this is the only one.
    pub fn other_deck16(&self) -> Option<Option<u32>> {
        self.elsewhere.then(|| {
            std::fs::read_to_string(self.data_dir.join(IN_USE))
                .ok()
                .and_then(|text| text.trim().parse().ok())
        })
    }

    pub fn new(
        data_dir: PathBuf,
        built_in_catalog: Cow<'static, [u8]>,
        art_folders: Vec<PathBuf>,
    ) -> Self {
        let _ = std::fs::create_dir_all(&data_dir);
        let mut elsewhere = false;
        let alone = std::fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(data_dir.join(IN_USE))
            .ok()
            .filter(|file| match file.try_lock() {
                Ok(()) => true,
                Err(std::fs::TryLockError::WouldBlock) => {
                    elsewhere = true;
                    false
                }
                Err(_) => false,
            });
        // Which process holds it, for another Deck16 that would start.
        if let Some(mut file) = alone.as_ref() {
            use std::io::Write;
            let _ = file.set_len(0);
            let _ = write!(file, "{}", std::process::id());
        }
        if !elsewhere {
            wine::mend_all(&data_dir);
        }
        Shell {
            alone,
            elsewhere,
            theme_tried: Mutex::default(),
            music_places: Mutex::default(),
            keys: Mutex::default(),
            moved: Mutex::default(),
            log: Log::in_data_dir(&data_dir),
            art: ArtLibrary::new(art_folders),
            vault: Vault::new(&data_dir),
            mods: Mods::new(&data_dir),
            fetching: Mutex::default(),
            servers: ServerBook::new(&data_dir),
            session: Arc::default(),
            plain: Arc::default(),
            installing: Mutex::default(),
            discs: Mutex::default(),
            dropped: Mutex::default(),
            styles: Mutex::default(),
            found: Mutex::default(),
            looking: Mutex::default(),
            inserted: Mutex::default(),
            reading: Mutex::default(),
            own: Mutex::default(),
            again: Mutex::new(
                std::fs::read(data_dir.join(AGAIN))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_default(),
            ),
            catalog: OnceLock::new(),
            data_dir,
            built_in_catalog,
            reported: AtomicU32::new(0),
            closing: AtomicBool::new(false),
        }
    }

    pub fn start(&self) -> Result<Start, ErrorInfo> {
        let catalog = CatalogStore::new(&self.data_dir)
            .load_at_start(&self.built_in_catalog)
            .map_err(|error| self.logged("no-catalog", ErrorInfo::from(&error)))?;
        for note in &catalog.notes {
            self.write(Level::Warning, "catalog-note", &note.message);
        }
        let _ = self.catalog.set(catalog.verified.catalog.clone());
        let stored = settings::load_at_start(&self.data_dir);
        let settings_problem = stored
            .problem
            .map(|error| self.logged("settings-not-used", ErrorInfo::from(&error)));

        let start = Start {
            build: build_info(),
            machine: overview_for_this_machine(&catalog.verified.catalog),
            catalog: catalog.into(),
            settings: stored.settings,
            settings_problem,
            art: self.art.names(),
            server_games: listed_games(),
            consoles: self.consoles(),
            newer_version: listed::newer_app(),
            installs: install::POSSIBLE,
            modest_graphics: deck16_core::card::is_modest(),
            flat: graphics::is_flat(),
            ratings: ratings(Os::current()),
        };
        self.write(Level::Info, graphics::READY, deck16_core::APP_VERSION);
        Ok(start)
    }

    pub fn set_setting(&self, key: &str, value: Option<&str>) -> Result<Settings, ErrorInfo> {
        settings::set(&self.data_dir, key, value)
            .map_err(|error| self.logged("setting-not-saved", ErrorInfo::from(&error)))
    }

    // ---------------------------------------------------------------- styles

    /// The two ways to play, for every game that has them here.
    pub fn styles(&self) -> Result<StylesView, ErrorInfo> {
        let styles = Styles::load(&self.data_dir);
        let found = play::find_all(self.catalog()?);
        let games = ["unreal", "ut99", "ut2003", "unreal2", "ut2004"]
            .into_iter()
            .filter_map(|game| {
                let choices = style::choices(game, Os::current())?;
                let place = found.iter().find(|installed| installed.game == game);
                let offer = Offer {
                    choices,
                    tuning: styles.tuning(game),
                    hd_ready: place.is_some_and(|game| style::has_hd_textures(&game.place)),
                    hd_fetched: own::fetched_textures(game),
                    hd_packs: packs::packs(game),
                    hd_removable: place.is_some_and(|found| {
                        style::can_remove_hd_textures(&self.data_dir, game, &found.place)
                    }),
                };
                Some((game, offer))
            })
            .collect();
        Ok(StylesView {
            profile: styles.profile,
            last: styles.last,
            games,
        })
    }

    fn keep_styles(&self, styles: &Styles) {
        if let Err(error) = styles.save(&self.data_dir) {
            self.write(Level::Warning, "styles-not-saved", &error.to_string());
        }
    }

    fn change_styles(&self, change: impl FnOnce(&mut Styles)) -> Result<(), ErrorInfo> {
        // A change that broke off left the file whole, so the lock is good.
        let _one = self
            .styles
            .lock()
            .unwrap_or_else(|broken| broken.into_inner());
        let mut styles = Styles::load(&self.data_dir);
        change(&mut styles);
        styles.save(&self.data_dir).map_err(|error| {
            let error = ErrorInfo {
                code: "settings-not-writable",
                message: format!("the styles cannot be written: {error}"),
                details: Vec::new(),
            };
            self.logged("styles-not-saved", error)
        })
    }

    /// Takes the better textures away again that Deck16 has laid. Answers
    /// with the bytes that became free.
    pub fn remove_hd_textures(&self, game: &str) -> Result<u64, ErrorInfo> {
        let found = play::find(self.catalog()?, game).ok_or_else(|| ErrorInfo {
            code: "game-not-installed",
            message: format!("{game} is not installed"),
            details: Vec::new(),
        })?;
        let freed = style::remove_hd_textures(&self.data_dir, game, &found.place)
            .map_err(|error| self.expert_error(error))?;
        self.change_styles(|styles| {
            let mut tuning = styles.tuning(game);
            tuning.hd_textures = false;
            styles.games.insert(game.to_owned(), tuning);
        })?;
        self.write(Level::Info, "textures-removed", game);
        Ok(freed)
    }

    /// The settings files of a game, for changing them by hand.
    pub fn expert_files(
        &self,
        game: &str,
    ) -> Result<Vec<deck16_core::expert::ExpertFile>, ErrorInfo> {
        Ok(deck16_core::expert::files(
            self.catalog()?,
            &self.data_dir,
            game,
        ))
    }

    fn expert_error(&self, error: std::io::Error) -> ErrorInfo {
        let error = ErrorInfo {
            code: if error.kind() == std::io::ErrorKind::PermissionDenied {
                "not-allowed"
            } else {
                "settings-not-writable"
            },
            message: error.to_string(),
            details: Vec::new(),
        };
        self.logged("expert-file", error)
    }

    fn swap_error(&self, error: std::io::Error) -> ErrorInfo {
        let error = ErrorInfo {
            code: match error.kind() {
                std::io::ErrorKind::ResourceBusy => "remove-while-running",
                _ => "version-not-changed",
            },
            message: error.to_string(),
            details: Vec::new(),
        };
        self.logged("version-not-changed", error)
    }

    pub fn expert_read(&self, game: &str, path: &Path) -> Result<String, ErrorInfo> {
        deck16_core::expert::read(self.catalog()?, &self.data_dir, game, path)
            .map_err(|error| self.expert_error(error))
    }

    pub fn expert_usual(&self, game: &str, path: &Path) -> Result<Option<String>, ErrorInfo> {
        deck16_core::expert::usual(self.catalog()?, &self.data_dir, game, path)
            .map_err(|error| self.expert_error(error))
    }

    pub fn expert_save(&self, game: &str, path: &Path, text: &str) -> Result<(), ErrorInfo> {
        deck16_core::expert::save(self.catalog()?, &self.data_dir, game, path, text)
            .map_err(|error| self.expert_error(error))?;
        self.write(
            Level::Info,
            "expert-saved",
            &format!("{game}: {}", path.display()),
        );
        Ok(())
    }

    pub fn expert_restore(&self, game: &str, path: &Path) -> Result<(), ErrorInfo> {
        deck16_core::expert::restore(self.catalog()?, &self.data_dir, game, path)
            .map_err(|error| self.expert_error(error))
    }

    /// Whether a file is one of the settings files of a game.
    pub fn is_expert_file(&self, game: &str, path: &Path) -> bool {
        self.expert_files(game)
            .is_ok_and(|files| files.iter().any(|file| file.path == path))
    }

    /// The controller profiles: the one for everything and those of games.
    pub fn controls(&self) -> deck16_core::controls::Controls {
        deck16_core::controls::Controls::load(&self.data_dir)
    }

    /// Sets the profile for everything or for one game; `None` puts it back.
    pub fn set_controls(
        &self,
        game: Option<String>,
        profile: Option<deck16_core::controls::Profile>,
    ) -> Result<deck16_core::controls::Controls, ErrorInfo> {
        let _one = self
            .styles
            .lock()
            .unwrap_or_else(|broken| broken.into_inner());
        let mut controls = self.controls();
        controls.set(game.as_deref(), profile);
        controls.save(&self.data_dir).map_err(|error| {
            let error = ErrorInfo {
                code: "settings-not-writable",
                message: format!("the controller profiles cannot be written: {error}"),
                details: Vec::new(),
            };
            self.logged("controls-not-saved", error)
        })?;
        Ok(controls)
    }

    pub fn set_style(&self, game: String, style: Style) -> Result<(), ErrorInfo> {
        self.change_styles(|styles| {
            styles.last.insert(game, style);
        })
    }

    pub fn set_tuning(&self, game: String, tuning: Tuning) -> Result<(), ErrorInfo> {
        self.change_styles(|styles| {
            styles.games.insert(game, tuning);
        })
    }

    pub fn set_profile(&self, profile: Profile) -> Result<(), ErrorInfo> {
        self.change_styles(|styles| styles.profile = profile)
    }

    // --------------------------------------------------------------- servers

    fn server_result<T>(&self, result: Result<T, ServerError>) -> Result<T, ErrorInfo> {
        result.map_err(|error| {
            let info = ErrorInfo::from(&error);
            match error {
                // Happens all the time and says nothing about the app.
                ServerError::Silent(_) | ServerError::NoneSuitable | ServerError::NoSuchHost(_) => {
                    info
                }
                _ => self.logged("servers", info),
            }
        })
    }

    /// The server list of a game, a new one if it is time for that.
    pub fn server_list(&self, game: &str) -> Result<ServerList, ErrorInfo> {
        let list = self.server_result(self.servers.list(game))?;
        if let Some(problem) = &list.problem {
            let message = format!("[{}] {}", problem.code, problem.message);
            self.write(Level::Warning, "server-list", &message);
        }
        Ok(list)
    }

    /// The server list as it was last, without any connection.
    pub fn stored_servers(&self, game: &str) -> Result<ServerList, ErrorInfo> {
        self.server_result(self.servers.stored_list(game))
    }

    pub fn ping_servers(&self, game: &str, addresses: &[String]) -> Result<Vec<Answer>, ErrorInfo> {
        self.server_result(self.servers.ping(game, addresses))
    }

    pub fn visit_server(&self, game: &str, address: &str) -> Result<Visit, ErrorInfo> {
        self.server_result(self.servers.visit(game, address))
    }

    pub fn quick_server(&self, game: &str) -> Result<Visit, ErrorInfo> {
        self.server_result(self.servers.quick(game))
    }

    pub fn saved_servers(&self, game: &str) -> Result<SavedServers, ErrorInfo> {
        self.server_result(self.servers.saved(game))
    }

    pub fn set_favourite(
        &self,
        game: &str,
        address: &str,
        favourite: bool,
    ) -> Result<SavedServers, ErrorInfo> {
        self.server_result(self.servers.set_favourite(game, address, favourite))
    }

    /// Takes the address of a server the user typed in.
    pub fn enter_server(&self, game: &str, typed: &str) -> Result<Entered, ErrorInfo> {
        self.servers.enter(game, typed).map_err(|error| {
            let info = ErrorInfo::from(&error);
            match error {
                // A slip of the hand says nothing about the app.
                ServerError::BadAddress | ServerError::NoSuchHost(_) => info,
                _ => self.logged("servers", info),
            }
        })
    }

    /// A server as the log calls it.
    fn told<'a>(&self, game: &str, address: &'a str) -> &'a str {
        if self.servers.is_private(game, address) {
            "an address typed in"
        } else {
            address
        }
    }

    pub fn forget_server(&self, game: &str, address: &str) -> Result<SavedServers, ErrorInfo> {
        self.server_result(self.servers.forget(game, address))
    }

    // ------------------------------------------------------- installed games

    fn catalog(&self) -> Result<&Catalog, ErrorInfo> {
        if let Some(catalog) = self.catalog.get() {
            return Ok(catalog);
        }
        let start = CatalogStore::new(&self.data_dir)
            .load_at_start(&self.built_in_catalog)
            .map_err(|error| ErrorInfo::from(&error))?;
        Ok(self.catalog.get_or_init(|| start.verified.catalog))
    }

    /// The room that is free on the disk where Deck16 keeps its things.
    pub fn free_space(&self) -> Option<u64> {
        deck16_core::tidy::free(&self.data_dir)
    }

    /// How much room Deck16's own folder takes and how much of it can go.
    pub fn storage(&self) -> deck16_core::tidy::Storage {
        deck16_core::tidy::storage(&self.data_dir)
    }

    /// Removes what was fetched and is not in use, and says how things are
    /// then. Not while a game is being installed: it may be using it.
    pub fn clear_storage(&self) -> Result<deck16_core::tidy::Storage, ErrorInfo> {
        let installing = self.installing.lock().unwrap_or_else(|e| e.into_inner());
        let reading = self.reading.lock().unwrap_or_else(|e| e.into_inner());
        if !installing.is_empty() || reading.is_some() {
            return Err(ErrorInfo {
                code: "storage-in-use",
                message: "something is being installed and may use these files".to_owned(),
                details: Vec::new(),
            });
        }
        let megabytes = deck16_core::tidy::clear(&self.data_dir) / (1024 * 1024);
        self.write(Level::Info, "storage-cleared", &format!("{megabytes} MB"));
        Ok(self.storage())
    }

    /// What a run that was killed left behind, folders Deck16 was unpacking
    /// into and the like, put aside under names no new work uses. To be
    /// called before this Deck16 starts any work; [`Shell::take_away`] then
    /// removes it. Nothing while another Deck16 works with the same folder.
    pub fn set_aside_what_was_left(&self) -> Vec<PathBuf> {
        self.set_aside_in(&play::environment)
    }

    fn set_aside_in(&self, env: play::Env) -> Vec<PathBuf> {
        match (&self.alone, self.catalog()) {
            (Some(_), Ok(catalog)) => {
                let mut left = deck16_core::tidy::set_aside(&self.data_dir, catalog, env);
                let again = self.again.lock().unwrap_or_else(|e| e.into_inner());
                let keep: Vec<String> = again.keys().cloned().collect();
                drop(again);
                let keep: Vec<String> = keep
                    .into_iter()
                    .filter(|game| play::find(catalog, game).is_none())
                    .collect();
                left.extend(deck16_core::tidy::set_aside_discs(&self.data_dir, &keep));
                left
            }
            _ => Vec::new(),
        }
    }

    /// Removes what was put aside. Takes a while with large folders.
    pub fn take_away(&self, left: Vec<PathBuf>) {
        let swept = deck16_core::tidy::take_away(left);
        if swept.things > 0 {
            let megabytes = swept.bytes / (1024 * 1024);
            let found = format!(
                "{} left by a run that was ended, {megabytes} MB",
                swept.things
            );
            self.write(Level::Info, "swept", &found);
        }
    }

    /// The games found on this machine, however they got there.
    pub fn installed_games(&self) -> Result<Vec<Installed>, ErrorInfo> {
        for error in patch_trial::settle_all(self.catalog()?) {
            self.write(Level::Warning, "patch-not-settled", &error.to_string());
        }
        let mut installed = play::find_all(self.catalog()?);
        for one in &mut installed {
            one.tried = patch_trial::state(&one.place);
            // What a brought patch says of itself is not always up to date.
            if let Some(patch) = one.tried.as_ref().filter(|patch| patch.used) {
                one.version = Some(patch.version.clone());
            }
        }
        Ok(installed)
    }

    /// What removing a game would take away, if Deck16 installed it.
    pub fn removal_plan(&self, game: &str) -> Result<remove::Plan, ErrorInfo> {
        if Emulator::for_title(game).is_some() {
            return emulator::remove::plan(game, &self.data_dir)
                .map_err(|error| ErrorInfo::from(&error));
        }
        let installed = self.removable(game)?;
        remove::plan(&installed, &self.data_dir).map_err(|error| ErrorInfo::from(&error))
    }

    /// Takes a game off this machine, with or without its settings. Answers
    /// with the bytes that became free.
    pub fn remove_game(&self, game: &str, keep_settings: bool) -> Result<u64, ErrorInfo> {
        let installing = self.installing.lock().unwrap_or_else(|e| e.into_inner());
        let busy = installing.contains_key(game);
        drop(installing);
        if busy {
            return Err(ErrorInfo {
                code: "install-running",
                message: format!("{game} is being installed"),
                details: Vec::new(),
            });
        }
        let freed = if Emulator::for_title(game).is_some() {
            emulator::remove::remove(game, &self.data_dir, keep_settings)
        } else {
            let installed = self.removable(game)?;
            // What came into the game from the library goes with it. The
            // mods themselves stay there for the next time.
            self.mods
                .all_off(&installed)
                .map_err(|error| self.logged("mods-not-off", ErrorInfo::from(&error)))?;
            // So that the files go which the installation is known to have.
            // Also one on its way back, which may not have got there yet, and
            // one whose note cannot be read right now: that ends it here.
            let newer = patch_trial::state(&installed.place).is_some_and(|patch| patch.used);
            patch_trial::choose(&installed.place, false).map_err(|error| self.swap_error(error))?;
            let removed = remove::remove(&installed, &self.data_dir, keep_settings);
            if removed.is_ok() {
                patch_trial::forget_at(&installed.place);
            } else if newer {
                let _ = patch_trial::choose(&installed.place, true);
            }
            removed
        };
        let freed =
            freed.map_err(|error| self.logged("game-not-removed", ErrorInfo::from(&error)))?;
        let how = if keep_settings {
            "settings kept"
        } else {
            "all of it"
        };
        self.write(
            Level::Info,
            "game-removed",
            &format!("{game}, {how}, {freed} bytes"),
        );
        Ok(freed)
    }

    /// The game as it is found, with what the log of an older Deck16 knows
    /// about its installation written down for [`remove`].
    fn removable(&self, game: &str) -> Result<Installed, ErrorInfo> {
        let installed = play::find(self.catalog()?, game)
            .ok_or_else(|| ErrorInfo::from(&PlayError::NotInstalled(game.to_owned())))?;
        if remove::record(&self.data_dir, game).is_none() {
            let entries = self.log.read_last(20_000).unwrap_or_default();
            let at = |event: &str| {
                entries
                    .iter()
                    .rev()
                    .find(|entry| entry.event == event && entry.message == game)
                    .and_then(|entry| deck16_core::log::seconds_of(&entry.time))
            };
            if let (Some(started), Some(done)) = (at("install-started"), at("install-done")) {
                if started <= done {
                    let program = remove::program_of(&installed.place);
                    remove::keep(
                        &self.data_dir,
                        &remove::Record {
                            game: game.to_owned(),
                            program,
                            started,
                            done,
                        },
                    );
                }
            }
        }
        Ok(installed)
    }

    /// What installing a game would fetch and need.
    pub fn install_plan(&self, game: &str) -> Result<Plan, ErrorInfo> {
        install::plan(self.catalog()?, game, &self.data_dir).map_err(|error| match error {
            // The page asked just as the installation was done.
            InstallError::AlreadyThere(_) => ErrorInfo::from(&error),
            error => self.logged("install-not-planned", ErrorInfo::from(&error)),
        })
    }

    /// Lets the user choose the image of an original disc with `choose` and
    /// keeps it for the installation. Returns its name, or nothing if the
    /// user chose none. Whether it is the right one is checked for certain
    /// when it is installed; its size tells most wrong ones right away.
    pub fn choose_disc(
        &self,
        game: &str,
        choose: impl FnOnce() -> Result<Option<PathBuf>, std::io::Error>,
    ) -> Result<Option<String>, ErrorInfo> {
        let refused =
            |error: InstallError| self.logged("disc-not-accepted", ErrorInfo::from(&error));
        let wanted = self
            .install_plan(game)?
            .own_disc
            .ok_or_else(|| refused(InstallError::NotPossible(game.to_owned())))?;
        let chosen = choose().map_err(|source| {
            let path = PathBuf::new();
            refused(InstallError::Write { path, source })
        })?;
        let Some(disc) = chosen else {
            return Ok(None);
        };
        if !std::fs::metadata(&disc).is_ok_and(|f| f.is_file() && f.len() == wanted.size) {
            return Err(refused(InstallError::WrongDisc(disc)));
        }
        let name = disc
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.discs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(game.to_owned(), disc);
        Ok(Some(name))
    }

    /// The files for a second try. `None` forgets them.
    fn keep_again(&self, game: &str, files: Option<Vec<PathBuf>>) {
        let mut again = self.again.lock().unwrap_or_else(|e| e.into_inner());
        let before = match files {
            Some(files) => again.insert(game.to_owned(), files.clone()) == Some(files),
            None => {
                // What was read from discs was only for this.
                let _ = std::fs::remove_dir_all(drive::folder_for(&self.data_dir, game));
                again.remove(game).is_none()
            }
        };
        if before {
            return;
        }
        let file = self.data_dir.join(AGAIN);
        // Without it only a second try after a new start is not possible.
        let _ = if again.is_empty() {
            std::fs::remove_file(file)
        } else {
            serde_json::to_vec_pretty(&*again)
                .map_err(std::io::Error::from)
                .and_then(|bytes| std::fs::write(file, bytes))
        };
    }

    fn keep_own(&self, game: &str, files: Vec<PathBuf>) {
        if !self.is_there(game) {
            self.keep_again(game, Some(files.clone()));
        }
        self.own
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(game.to_owned(), files);
    }

    /// Looks at what was last dropped onto the window and answers with all
    /// that was found in it, usable or not. Nothing is changed by that.
    pub fn look_dropped(
        &self,
        in_view: Option<String>,
        on_page: bool,
        tell: &mut dyn FnMut(&dropped::Looking),
    ) -> Vec<Find> {
        let files = std::mem::take(&mut *self.dropped.lock().unwrap_or_else(|e| e.into_inner()));
        let context = self.drop_context(in_view, on_page);
        let cancel = Cancel::default();
        *self.looking.lock().unwrap_or_else(|e| e.into_inner()) = Some(cancel.clone());
        let finds = dropped::look_and_tell(&files, &context, &mut |now| {
            tell(now);
            !cancel.is_set()
        });
        *self.found.lock().unwrap_or_else(|e| e.into_inner()) = (context, finds.clone());
        finds
    }

    fn drop_context(&self, in_view: Option<String>, on_page: bool) -> dropped::Context {
        let installed = self.installed_games().unwrap_or_default();
        let hd_textures = installed
            .iter()
            .filter(|game| {
                style::choices(&game.game, Os::current()).is_some_and(|choices| choices.hd_textures)
            })
            .map(|game| game.game.clone())
            .collect();
        dropped::Context {
            in_view,
            on_page,
            installed,
            hd_textures,
            data_dir: self.data_dir.clone(),
            known: self.catalog().map(known::all).unwrap_or_default(),
            discs: self
                .catalog()
                .map(|catalog| install::discs(catalog, &self.data_dir))
                .unwrap_or_default(),
            library: true,
        }
    }

    /// Puts the chosen ones of what `look_dropped` found where they belong.
    /// `games`: for which game some of them are, where the user was asked.
    /// Games for Windows are kept for `install`, like chosen files.
    pub fn bring_dropped(
        &self,
        chosen: &[u32],
        games: Vec<(u32, String)>,
        copy: bool,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<BroughtView, ErrorInfo> {
        self.bring_until(&Cancel::default(), chosen, games, copy, tell)
    }

    fn bring_until(
        &self,
        cancel: &Cancel,
        chosen: &[u32],
        games: Vec<(u32, String)>,
        copy: bool,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<BroughtView, ErrorInfo> {
        let (context, mut finds) =
            std::mem::take(&mut *self.found.lock().unwrap_or_else(|e| e.into_inner()));
        dropped::choose(&mut finds, &games.into_iter().collect());
        *self.looking.lock().unwrap_or_else(|e| e.into_inner()) = Some(cancel.clone());
        let _time = deck16_core::patient::has_time(cancel);
        let brought =
            dropped::bring(&finds, chosen, copy, &context, cancel, tell).map_err(|error| {
                match error {
                    InstallError::Cancelled => ErrorInfo::from(&error),
                    error => self.logged("drop-not-taken", ErrorInfo::from(&error)),
                }
            })?;
        let mut nothing = brought.nothing;
        let mut mods = Vec::new();
        for own in &brought.mods {
            match self.bring_mod(own, cancel, tell) {
                Ok(brought) => mods.push(brought),
                Err(mods::ModError::Cancelled) => {
                    return Err(ErrorInfo::from(&mods::ModError::Cancelled))
                }
                Err(mods::ModError::Nothing(_)) => nothing.push(own.name.clone()),
                Err(error) => return Err(self.mod_error(&error)),
            }
        }
        let games = brought.games.iter().map(|(game, _)| game.clone());
        let games: Vec<String> = games.chain(brought.from_discs).collect();
        for (game, files) in brought.games {
            self.keep_own(&game, files);
        }
        self.write(
            Level::Info,
            "drop-taken",
            &format!("{games:?} {:?} {:?}", brought.titles, brought.patches),
        );
        Ok(BroughtView {
            games,
            titles: brought.titles,
            added: brought.added.into_iter().collect(),
            kept: brought.kept,
            nothing,
            patches: brought.patches,
            remembered: brought.remembered,
            mods,
            recordings: brought.recordings.into_iter().collect(),
        })
    }

    /// Takes a mod of the user's own into the library and switches it on,
    /// if nothing stands against it.
    fn bring_mod(
        &self,
        own: &mods::Own,
        cancel: &Cancel,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<BroughtMod, mods::ModError> {
        let installed = self.installed_games().unwrap_or_default();
        let games: Vec<&str> = installed.iter().map(|game| game.game.as_str()).collect();
        let taken = self.mods.bring(own, &games, cancel, &mut |now| {
            tell(Progress {
                step: Step::Unpack,
                done: now.done,
                total: now.total,
                overall: (now.done as f64 / now.total.max(1) as f64 * 1000.0) as u32,
            });
        })?;
        let mods::Taken { id, game, fresh } = taken;
        self.write(Level::Info, "mod-brought", &format!("{game}: {}", own.name));
        // It waits in the library while the game is open.
        let there = installed.iter().find(|one| one.game == game);
        let on = match there.filter(|one| !one.running) {
            Some(installed) => {
                let outcome = self.mods.switch(installed, &id, true, false)?;
                outcome.conflicts.is_empty()
            }
            None => false,
        };
        let view = self.mods.view(there.map_or(&[][..], std::slice::from_ref));
        let known = view.mods.into_iter().find(|one| one.id == id);
        let (name, needs) = known.map_or_else(
            || (own.name.clone(), Vec::new()),
            |one| (one.entry.name, one.needs),
        );
        Ok(BroughtMod {
            game,
            id,
            name,
            fresh,
            on,
            needs,
        })
    }

    /// Ends the look at dropped files, or the work of bringing them.
    pub fn cancel_dropped(&self) {
        if let Some(cancel) = &*self.looking.lock().unwrap_or_else(|e| e.into_inner()) {
            cancel.now();
        }
    }

    /// The titles for consoles that can be played here, and what they need.
    pub fn consoles(&self) -> Vec<TitleState> {
        self.find_moved();
        Consoles::load(&self.data_dir).titles(&self.data_dir)
    }

    /// Discs the user put somewhere else are found again, instead of the game
    /// not starting any more. Looked for once per run and per lost file.
    fn find_moved(&self) {
        let mut looked = self.moved.lock().unwrap_or_else(|e| e.into_inner());
        let before = Consoles::load(&self.data_dir);
        let lost: BTreeSet<PathBuf> = before
            .places()
            .filter(|place| !place.exists())
            .map(Path::to_owned)
            .collect();
        if lost.is_subset(&looked) {
            return;
        }
        looked.extend(lost);
        let mut found = before.clone();
        if found.find_moved() {
            // Somebody may have changed the list during the search.
            let kept = Consoles::change(&self.data_dir, |now| now.follow(&found, &before));
            self.write(
                Level::Info,
                "discs-found-again",
                if kept.is_ok() { "kept" } else { "not kept" },
            );
        }
    }

    /// Plays a title that has a port with the port, or with its emulator.
    pub fn choose_console_way(&self, title: &str, port: bool) -> Result<(), ErrorInfo> {
        self.change_consoles(|consoles| consoles.choose_port(title, port))
    }

    /// An installed game that is not open: its files can be changed.
    fn closed_game(&self, game: &str) -> Result<Installed, ErrorInfo> {
        let installed = play::find(self.catalog()?, game)
            .ok_or_else(|| ErrorInfo::from(&PlayError::NotInstalled(game.to_owned())))?;
        if installed.running {
            return Err(ErrorInfo::from(&PlayError::AlreadyRunning(game.to_owned())));
        }
        Ok(installed)
    }

    /// Plays a title with the release of its port or its patch that the user
    /// brought, or with the one Deck16 knows.
    pub fn choose_tried(&self, title: &str, tried: bool) -> Result<(), ErrorInfo> {
        if Emulator::for_title(title).is_some() {
            return emulator::trial::choose(title, &self.data_dir, tried).map_err(not_kept);
        }
        let installed = self.closed_game(title)?;
        self.write(
            Level::Info,
            "patch-chosen",
            &format!("{title}: newer {tried}"),
        );
        patch_trial::choose(&installed.place, tried).map_err(|error| self.swap_error(error))
    }

    /// Plays a title with the older build of its port that stayed beside a
    /// newer release, or with that release again.
    pub fn choose_former(&self, title: &str, former: bool) -> Result<(), ErrorInfo> {
        let port = Consoles::load(&self.data_dir).port_of(title);
        let port =
            port.ok_or_else(|| ErrorInfo::from(&PlayError::NotInstalled(title.to_owned())))?;
        if port.process().is_some() {
            return Err(ErrorInfo::from(&PlayError::AlreadyRunning(
                title.to_owned(),
            )));
        }
        self.write(
            Level::Info,
            "port-chosen",
            &format!("{title}: older {former}"),
        );
        port.choose_former(&self.data_dir, former).map_err(not_kept)
    }

    /// Takes the release away that the user brought.
    pub fn remove_tried(&self, title: &str) -> Result<(), ErrorInfo> {
        let removed = if Emulator::for_title(title).is_some() {
            emulator::trial::remove(title, &self.data_dir)
        } else {
            patch_trial::remove(&self.closed_game(title)?.place)
        };
        removed.map_err(|error| self.swap_error(error))
    }

    /// How finely a title is drawn from its next start on.
    pub fn choose_console_picture(&self, title: &str, picture: Picture) -> Result<(), ErrorInfo> {
        match Consoles::load(&self.data_dir).port_of(title) {
            Some(port) => port
                .choose_picture(&self.data_dir, picture)
                .map_err(not_kept),
            None => self.change_consoles(|consoles| consoles.choose_picture(title, picture)),
        }
    }

    fn change_consoles(&self, change: impl FnOnce(&mut Consoles)) -> Result<(), ErrorInfo> {
        Consoles::change(&self.data_dir, change).map_err(not_kept)
    }

    /// Notes which discs are in the drives. Answers with whether that is news
    /// for the interface: discs without a game Deck16 knows are not.
    pub fn note_discs(&self, discs: &[Mounted]) -> bool {
        let now: Vec<Inserted> = discs.iter().filter_map(drive::recognise).collect();
        for found in &now {
            let number = found.number.map(|n| format!(", disc {n}"));
            let text = format!("{}{}", found.game, number.unwrap_or_default());
            self.write(Level::Info, "disc-inserted", &text);
        }
        let mut before = self.inserted.lock().unwrap_or_else(|e| e.into_inner());
        let news = *before != now;
        *before = now;
        news
    }

    /// The disc in the drive the user can do something with now: with a game
    /// that is not here yet and can be brought here, and that was not read
    /// already.
    pub fn inserted_disc(&self) -> Option<InsertedView> {
        let found = self.next_disc(None)?;
        Some(InsertedView {
            game: found.game.to_owned(),
            number: found.number,
            way: found.way,
            read: drive::already_read(&self.data_dir, found.game).len(),
        })
    }

    fn next_disc(&self, game: Option<&str>) -> Option<Inserted> {
        let all = self.inserted.lock().unwrap_or_else(|e| e.into_inner());
        let all = all.clone();
        all.into_iter().find(|found| {
            game.is_none_or(|game| game == found.game)
                && !(found.way == Way::Files && drive::place_for(&self.data_dir, found).is_dir())
                && self.can_bring(found)
        })
    }

    fn can_bring(&self, found: &Inserted) -> bool {
        let installing = self.installing.lock().unwrap_or_else(|e| e.into_inner());
        if installing.contains_key(found.game) {
            return false;
        }
        drop(installing);
        match found.way {
            Way::Files => (cfg!(windows) || wine::runs(found.game)) && !self.is_there(found.game),
            Way::Image => Consoles::load(&self.data_dir)
                .titles(&self.data_dir)
                .iter()
                .any(|title| title.title == found.game && title.game.is_none()),
            Way::Catalog => self
                .catalog()
                .is_ok_and(|catalog| install::plan(catalog, found.game, &self.data_dir).is_ok()),
        }
    }

    /// Reads the disc of this game that is in the drive, and says what comes
    /// next: another disc, or the game is to be set up.
    pub fn read_disc(
        &self,
        game: &str,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<ReadView, ErrorInfo> {
        let Some(found) = self.next_disc(Some(game)) else {
            return Err(self.logged(
                "disc-gone",
                ErrorInfo {
                    code: "disc-not-read",
                    message: format!("no disc of {game} is in the drive"),
                    details: Vec::new(),
                },
            ));
        };
        let cancel = Cancel::default();
        {
            let mut reading = self.reading.lock().unwrap_or_else(|e| e.into_inner());
            if reading.is_some() {
                return Err(ErrorInfo {
                    code: "install-running",
                    message: "a disc is being read already".to_owned(),
                    details: Vec::new(),
                });
            }
            *reading = Some(cancel.clone());
        }
        let _time = deck16_core::patient::has_time(&cancel);
        let read = match found.way {
            Way::Files => self.read_disc_files(&found, &cancel, tell),
            Way::Image => self.read_disc_image(&found, &cancel, tell),
            Way::Catalog => self.read_known_disc(&found, &cancel, tell),
        };
        *self.reading.lock().unwrap_or_else(|e| e.into_inner()) = None;
        read
    }

    fn disc_error(&self, error: &InstallError) -> ErrorInfo {
        let mut info = ErrorInfo::from(error);
        match error {
            InstallError::Cancelled => return info,
            // Scratched, taken out, or the system does not let Deck16 at it.
            InstallError::Read { .. } => info.code = "disc-not-read",
            _ => {}
        }
        self.logged("disc-not-read", info)
    }

    fn read_disc_files(
        &self,
        found: &Inserted,
        cancel: &Cancel,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<ReadView, ErrorInfo> {
        drive::read_files(found, &self.data_dir, cancel, tell)
            .map_err(|error| self.disc_error(&error))?;
        if cancel.is_set() {
            let _ = std::fs::remove_dir_all(drive::folder_for(&self.data_dir, found.game));
            return Err(ErrorInfo::from(&InstallError::Cancelled));
        }
        self.write(Level::Info, "disc-read", found.game);
        let read = drive::already_read(&self.data_dir, found.game);
        let next = match drive::missing(found.game, &read) {
            Missing::Nothing => {
                return Ok(ReadView {
                    brought: Some(self.finish_discs(found.game)),
                    next: None,
                })
            }
            Missing::Disc(number) => Some(number),
            Missing::Perhaps => None,
        };
        // The drive is needed for the next one.
        drive::eject(&found.disc);
        Ok(ReadView {
            brought: None,
            next,
        })
    }

    /// All discs of a game are read, as far as anyone knows: they are kept
    /// for `install`.
    pub fn finish_discs(&self, game: &str) -> BroughtView {
        self.keep_own(game, drive::already_read(&self.data_dir, game));
        BroughtView {
            games: vec![game.to_owned()],
            ..BroughtView::default()
        }
    }

    /// Reads a disc for a console, and takes the image like a dropped one.
    fn read_disc_image(
        &self,
        found: &Inserted,
        cancel: &Cancel,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<ReadView, ErrorInfo> {
        let image = self
            .data_dir
            .join(dropped::OPENED_DIR_NAME)
            .join(format!("{}-disc", found.game))
            .join(format!("{}.iso", found.game));
        drive::read_image(&found.disc, &image, None, cancel, tell)
            .map_err(|error| self.disc_error(&error))?;
        self.write(Level::Info, "disc-read", found.game);
        self.note_dropped(vec![image]);
        let finds = self.look_dropped(None, false, &mut |_| ());
        let all: Vec<u32> = finds.iter().map(|find| find.id).collect();
        Ok(ReadView {
            brought: Some(self.bring_until(cancel, &all, Vec::new(), false, &mut |_| ())?),
            next: None,
        })
    }

    /// The disc of a game Deck16 may fetch: if it is the very one, it is read
    /// and nothing of it is fetched. Any other edition only says which game
    /// is wanted.
    fn read_known_disc(
        &self,
        found: &Inserted,
        cancel: &Cancel,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<ReadView, ErrorInfo> {
        let wanted = self.catalog()?.game(found.game).and_then(|game| {
            game.data
                .iter()
                .map(|data| &data.file)
                .find(|file| drive::can_be(&found.disc, file.size))
        });
        if let Some(file) = wanted {
            let downloads = self.data_dir.join(install::DOWNLOADS_DIR_NAME);
            let half = downloads.join(format!("{}.disc", file.sha256));
            match drive::read_image(&found.disc, &half, Some(file.size), cancel, tell) {
                Ok(sum) if sum == file.sha256 => {
                    // Where the installation looks for it first. It checks
                    // the file once more and removes it afterwards.
                    let _ = deck16_core::patient::rename(&half, downloads.join(&file.sha256));
                    self.write(Level::Info, "disc-read", found.game);
                }
                Ok(_) => self.write(Level::Info, "disc-other-edition", found.game),
                Err(InstallError::Cancelled) => {
                    return Err(ErrorInfo::from(&InstallError::Cancelled))
                }
                // It can be fetched as well.
                Err(error) => drop(self.disc_error(&error)),
            }
            let _ = std::fs::remove_file(&half);
        }
        Ok(ReadView {
            brought: Some(BroughtView {
                games: vec![found.game.to_owned()],
                ..BroughtView::default()
            }),
            next: None,
        })
    }

    /// Stops the reading of discs of a game and takes away what was read.
    pub fn drop_discs(&self, game: &str) {
        if let Some(cancel) = &*self.reading.lock().unwrap_or_else(|e| e.into_inner()) {
            cancel.now();
        }
        let _ = std::fs::remove_dir_all(drive::folder_for(&self.data_dir, game));
    }

    pub(crate) fn note_dropped(&self, files: Vec<PathBuf>) {
        *self.dropped.lock().unwrap_or_else(|e| e.into_inner()) = files;
    }

    /// Looks for a pack of better textures the user loads with the browser.
    /// Once it is there it counts as brought, ready to be installed.
    pub fn find_pack(&self, game: &str, link: &str, downloads: &Path) -> &'static str {
        match packs::search(link, downloads) {
            packs::Search::Nothing => "nothing",
            packs::Search::Coming => "coming",
            packs::Search::Damaged => "damaged",
            packs::Search::Found(file) => {
                let mut own = self.own.lock().unwrap_or_else(|e| e.into_inner());
                own.insert(game.to_owned(), vec![file]);
                "found"
            }
        }
    }

    /// Installs a game and reports on the way. Others may be running, but
    /// not of the same game; how many at once is up to the interface.
    pub fn install(
        &self,
        game: &str,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<Option<Installed>, ErrorInfo> {
        let catalog = self.catalog()?;
        let cancel = Cancel::default();
        {
            let mut running = self.installing.lock().unwrap_or_else(|e| e.into_inner());
            if running.contains_key(game) {
                return Err(ErrorInfo {
                    code: "install-running",
                    message: "this game is being installed already".to_owned(),
                    details: Vec::new(),
                });
            }
            running.insert(game.to_owned(), cancel.clone());
        }
        self.write(Level::Info, "install-started", game);
        // A setup that waits for the user goes on; a second one would only
        // be in its way.
        if !self.is_there(game) && disc::setup_process(game).is_some() && disc::setup_is_open(game)
        {
            self.installing
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(game);
            self.write(Level::Info, "setup-still-open", game);
            return Ok(None);
        }
        let disc = self
            .discs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(game)
            .cloned();
        let own_files = self
            .own
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(game)
            .or_else(|| self.files_again(game));
        let given = own_files.clone();
        let without = given.is_none() && disc.is_none();
        let patched = play::find(catalog, game).filter(|_| {
            style::choices(game, Os::current()).is_some_and(|choices| choices.hd_textures)
        });
        let started = std::time::SystemTime::now();
        let _time = deck16_core::patient::has_time(&cancel);
        let result = match own_files {
            _ if Emulator::for_title(game).is_some() => {
                emulator::set_up(game, &self.data_dir, &cancel, tell).map(|()| None)
            }
            // The game is there already, so this can only be textures for it.
            Some(files) if patched.is_some() => {
                let folder = patched.as_ref().map(|game| style::hd_folder(&game.place));
                own::bring_textures(&folder.unwrap_or_default(), &files, &cancel, tell).map(
                    |laid| {
                        self.laid_textures(game, laid);
                        patched
                    },
                )
            }
            None if disc.is_none()
                && own::fetched_textures(game).is_some()
                && patched
                    .as_ref()
                    .is_some_and(|game| !style::has_hd_textures(&game.place)) =>
            {
                let folder = patched.as_ref().map(|game| style::hd_folder(&game.place));
                let folder = folder.unwrap_or_default();
                own::fetch_textures(game, &folder, &self.data_dir, &cancel, tell).map(|laid| {
                    self.laid_textures(game, laid);
                    patched
                })
            }
            Some(files) => own::bring(game, &files, &cancel, tell)
                .and_then(|brought| self.brought(game, brought, started, &cancel)),
            None if own::fetched(game).is_some() => {
                own::fetch_and_bring(game, &self.data_dir, &cancel, tell)
                    .and_then(|brought| self.brought(game, brought, started, &cancel))
            }
            None => install::install(
                catalog,
                game,
                disc.as_deref(),
                &self.data_dir,
                &cancel,
                tell,
            )
            .map(Some),
        };
        // It may have been waiting for a file then.
        let result = result.map_err(|error| match cancel.is_set() {
            true => InstallError::Cancelled,
            false => error,
        });
        self.installing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(game);
        match result {
            Ok(installed) => {
                let console = Emulator::for_title(game).is_some();
                let what = if installed.is_some() || console {
                    "install-done"
                } else {
                    "setup-started"
                };
                let installed = installed.map(|mut installed| {
                    self.keep_again(game, None);
                    self.set_waiting_key(game);
                    installed.needs_key = cdkey::missing(game, &installed.place);
                    installed
                });
                self.write(Level::Info, what, game);
                Ok(installed)
            }
            Err(error @ InstallError::Cancelled) => {
                // Whoever closes Deck16 has not given up on it.
                if !self.closing.load(Ordering::Relaxed) {
                    self.keep_again(game, None);
                }
                self.write(Level::Info, "install-cancelled", game);
                Err(ErrorInfo::from(&error))
            }
            Err(error) => {
                // For another try.
                if let Some(files) = given {
                    let mut own = self.own.lock().unwrap_or_else(|e| e.into_inner());
                    own.entry(game.to_owned()).or_insert(files);
                }
                // It can only come from files of the user, and they are gone.
                let gone = matches!(error, InstallError::NotPossible(_))
                    && without
                    && catalog.game(game).is_none();
                let mut info = ErrorInfo::from(&error);
                if gone {
                    info.code = "own-files-missing";
                }
                Err(self.logged("install-failed", info))
            }
        }
    }

    /// Whether a game is installed here.
    fn is_there(&self, game: &str) -> bool {
        self.catalog()
            .is_ok_and(|catalog| play::find(catalog, game).is_some())
    }

    /// The files of an earlier try, if all are still where they were and the
    /// game is still not there.
    fn files_again(&self, game: &str) -> Option<Vec<PathBuf>> {
        let files = self
            .again
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(game)
            .cloned()?;
        (files.iter().all(|file| file.exists()) && !self.is_there(game)).then_some(files)
    }

    /// Writes the key of a game down where the game looks for it. The key
    /// itself goes into no log. False: it cannot be one.
    pub fn set_key(&self, game: &str, key: &str) -> Result<bool, ErrorInfo> {
        // On its way: the key goes in as soon as the game is there.
        let installing = self.installing.lock().unwrap_or_else(|e| e.into_inner());
        let coming = installing.contains_key(game) || !self.is_there(game);
        if coming && cdkey::takes(game) {
            if !cdkey::looks_right(game, key) {
                return Ok(false);
            }
            self.keys
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(game.to_owned(), key.to_owned());
            return Ok(true);
        }
        drop(installing);
        let installed = play::find(self.catalog()?, game)
            .ok_or_else(|| ErrorInfo::from(&PlayError::NotInstalled(game.to_owned())))?;
        if installed.running {
            return Err(ErrorInfo::from(&PlayError::AlreadyRunning(game.to_owned())));
        }
        let set = cdkey::set(game, &installed.place, key)
            .map_err(|error| self.logged("key-not-set", ErrorInfo::from(&error)))?;
        self.write(
            Level::Info,
            if set { "key-set" } else { "key-refused" },
            game,
        );
        Ok(set)
    }

    /// Whether Deck16 can ask for the key of a game before it is there.
    pub fn takes_key(&self, game: &str) -> bool {
        cdkey::takes(game)
            && self
                .catalog()
                .is_ok_and(|catalog| play::find(catalog, game).is_none_or(|there| there.needs_key))
    }

    /// Writes down the key that was typed while the game was on its way.
    fn set_waiting_key(&self, game: &str) {
        let key = self
            .keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(game);
        // What goes wrong is in the log; the first start asks again.
        if let Some(key) = key {
            let _ = self.set_key(game, &key);
        }
    }

    /// Notes the better textures that came, and switches them on.
    fn laid_textures(&self, game: &str, laid: Vec<String>) {
        if let Err(error) = style::note_hd_textures(&self.data_dir, game, laid) {
            self.write(Level::Warning, "textures-not-noted", &error.to_string());
        }
        let mut styles = Styles::load(&self.data_dir);
        let mut tuning = styles.tuning(game);
        tuning.hd_textures = true;
        styles.games.insert(game.to_owned(), tuning);
        styles.last.insert(game.to_owned(), Style::Remastered);
        self.keep_styles(&styles);
    }

    /// What is left to do when a game of the user's own is in its place:
    /// write down that Deck16 put it there, and get it online.
    fn brought(
        &self,
        game: &str,
        brought: Brought,
        started: std::time::SystemTime,
        cancel: &Cancel,
    ) -> Result<Option<Installed>, InstallError> {
        // A setup goes on by itself; the game is found later.
        let installed = (brought == Brought::Game)
            .then(|| play::find(self.catalog().ok()?, game))
            .flatten();
        if let Some(installed) = &installed {
            remove::note(&self.data_dir, installed, started);
            self.go_online(installed, cancel);
            self.bring_libraries(installed, cancel);
        }
        Ok(installed)
    }

    /// Points a game at the master server of today, if it needs that and is
    /// in a place of Deck16's own. A game that cannot be changed still plays.
    fn go_online(&self, installed: &Installed, cancel: &Cancel) {
        let game = &installed.game;
        if !online::needed(game) || !remove::is_ours(installed, &self.data_dir) {
            return;
        }
        match online::set_up(game, &installed.place, &self.data_dir, cancel) {
            Ok(true) => self.write(Level::Info, "online-set-up", game),
            Ok(false) => {}
            Err(error) => self.write(
                Level::Warning,
                "online-not-set-up",
                &format!("{game}: {error}"),
            ),
        }
    }

    /// Puts the libraries of Windows a game asks for beside it, if this
    /// machine has none and Deck16 installed the game.
    fn bring_libraries(&self, installed: &Installed, cancel: &Cancel) {
        let Some(folder) = installed.place.executable.parent() else {
            return;
        };
        if !remove::is_ours(installed, &self.data_dir) {
            return;
        }
        let game = &installed.game;
        match needs::complete(folder, &self.data_dir, cancel) {
            Ok(true) => self.write(Level::Info, "libraries-added", game),
            Ok(false) => {}
            Err(error) => self.write(
                Level::Warning,
                "libraries-missing",
                &format!("{game}: {error}"),
            ),
        }
    }

    /// Stops the installation of a game. Its call then ends with an error.
    pub fn cancel_install(&self, game: &str) {
        let running = self.installing.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cancel) = running.get(game) {
            cancel.now();
        }
    }

    /// Ends what would go on alone when Deck16 is closed. An installation
    /// ends with Deck16 by itself, and is there to go on with next time.
    pub fn close(&self) {
        self.closing.store(true, Ordering::Relaxed);
        deck16_core::emulator::port::Port::end_builds();
    }

    /// Moves a game to the Wine this Deck16 has for it, where that is another
    /// than the one it was installed with. Nothing to do for most games and
    /// most starts. If it does not work, the game runs as before.
    pub fn make_ready(&self, game: &str, tell: &mut dyn FnMut(Progress)) -> Result<(), ErrorInfo> {
        let open = || {
            let catalog = self.catalog().ok()?;
            Some(play::find(catalog, game)?.running)
        };
        // A port is none of the installed programs, and nobody else starts it.
        let port = emulator::port::Port::for_title(game).is_some();
        let is_open = open().unwrap_or(!port || self.session.process().is_some());
        if !wine::has_to_move(game) || is_open {
            return Ok(());
        }
        let cancel = Cancel::default();
        {
            let mut running = self.installing.lock().unwrap_or_else(|e| e.into_inner());
            if running.contains_key(game) {
                return Ok(());
            }
            running.insert(game.to_owned(), cancel.clone());
        }
        let moved = wine::set_up(game, &cancel, tell);
        self.installing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(game);
        match moved {
            Ok(()) => {
                self.write(Level::Info, "wine-moved", game);
                Ok(())
            }
            Err(error @ InstallError::Cancelled) => Err(ErrorInfo::from(&error)),
            Err(error) => Err(self.logged("wine-not-moved", ErrorInfo::from(&error))),
        }
    }

    /// Starts a game, and takes it to one of the listed servers. `screen` is
    /// for this start only; without it the remembered choice applies, and
    /// without that the game opens as it did last time. `screens` are those
    /// of the machine; the game opens on the one Deck16 is on where it can
    /// be sent there. Answers with the mutators that were left out this time
    /// because something they need is missing.
    pub fn play(
        &self,
        game: &str,
        server: Option<&str>,
        how: How,
        screens: Option<Screens>,
    ) -> Result<Vec<String>, ErrorInfo> {
        let How {
            watch,
            password,
            screen,
            style,
            extra,
            map,
            own,
            demo,
            measure: measured,
            raw_input,
            voice_chat,
        } = how;
        let screens = screens.map(|screens| screens.for_game(game));
        let refused = |error: PlayError| self.logged("game-not-started", ErrorInfo::from(&error));
        // Before anything is laid for the start.
        if password.as_ref().is_some_and(|password| !password.fits()) {
            return Err(refused(PlayError::BadPassword));
        }
        if let Some(emulator) = Emulator::for_title(game) {
            let screen = screen
                .or_else(|| settings::load_at_start(&self.data_dir).settings.screen)
                .unwrap_or(Screen::Window);
            // The disc may have moved since the page was drawn.
            self.find_moved();
            let consoles = Consoles::load(&self.data_dir);
            // On the screen Deck16 is on.
            let on = screens.and_then(|screens| {
                Some(screen::OnScreen {
                    area: screens.here.area()?,
                    index: screens.here_index.unwrap_or(0),
                })
            });
            let port = consoles.port_of(game);
            let display = screens.map(|screens| screen::display_for(game, Some(screen), &screens));
            // The finished port does all its light and shadow for each pixel:
            // with both of every point 34 to 43 pictures a second on an M1 Pro
            // in a match, and 120 with one.
            let coarse = cfg!(target_os = "macos")
                && port.is_some_and(|port| port.plays_finished(&self.data_dir));
            let display = display.map(|display| match coarse {
                true => display.coarse(),
                false => display,
            });
            if let Some(display) = display.filter(|_| port.is_some()) {
                wine::screen_is_sharp(display.sharp);
                // A port of a console game shows as many as the screen.
                wine::show_at_most(display.hertz, false);
            }
            let child = consoles
                .play(
                    game,
                    &self.data_dir,
                    screen,
                    on,
                    crate::pad::connected().first().map(|pad| pad.name.as_str()),
                )
                .map_err(refused)?;
            let away = screens.is_some_and(|screens| {
                screens.here.origin != screens.main.origin || screens.here.camera > 0
            });
            let frame =
                screen::frame(screen, display).filter(|_| away && cfg!(target_os = "macos"));
            #[cfg(target_os = "macos")]
            {
                let laid = port.is_some() && frame.is_some();
                let here = screens
                    .filter(|_| laid)
                    .and_then(|screens| screens.here.area());
                crate::window_mode::laid_at(here);
            }
            if let (Some(port), Some(frame)) = (port, frame) {
                port.lay_over(&self.data_dir, frame);
            }
            // A window of it opens on the main screen as well.
            let on = display
                .filter(|_| screen == screen::Screen::Window && away && cfg!(target_os = "macos"))
                .and_then(window_screen);
            if let (Some(port), Some(on)) = (port, on) {
                port.move_to(&self.data_dir, on);
            }
            let message = match port {
                // The build that is there, which may be one from before.
                Some(port) => {
                    let built = port.built(&self.data_dir);
                    let built = built.as_deref().unwrap_or(port.version);
                    format!("{game} with {} {built}", port.name)
                }
                // Not always the newest: the user can go back to the one before.
                None => {
                    let newest = emulator.version_here();
                    let versions = versions::Versions::load(&self.data_dir);
                    let used = versions.in_use(&emulator.id, newest, &self.data_dir);
                    let used = used.map_or(newest, |kept| kept.version.as_str());
                    format!("{game} with {} {used}", emulator.name)
                }
            };
            self.write(Level::Info, "game-started", &message);
            if let Some(told) = emulator::xbox::told(game, &self.data_dir) {
                self.write(Level::Info, "saves-kept", &told);
            }
            let patience = match emulator.id.as_str() {
                // A port is a game like those of the PC.
                _ if port.is_some() => PATIENCE,
                "rpcs3" => crate::session::DEAF,
                _ => PATIENCE_EMULATOR,
            };
            self.follow(game, child, patience, None, None);
            self.session.may_pause();
            let anew = |port: &&emulator::port::Port| {
                !cfg!(windows) && port.starts_itself_again(&self.data_dir)
            };
            if let Some(port) = consoles.port_of(game).filter(anew) {
                self.session.goes_on_anew(|| port.process());
            }
            let again = |port: &&emulator::port::Port| {
                cfg!(windows) && port.starts_itself_again(&self.data_dir)
            };
            if let Some(port) = consoles.port_of(game).filter(again) {
                self.session.comes_back(|| port.process());
            }
            return Ok(Vec::new());
        }
        // A game whose program was on its way when Deck16 ended is not found
        // before. What fails here is told below.
        let _ = patch_trial::settle_all(self.catalog()?);
        let mut installed = play::find(self.catalog()?, game)
            .ok_or_else(|| refused(PlayError::NotInstalled(game.to_owned())))?;
        // Still open where Deck16 was closed before the game was.
        if !installed.running {
            self.put_mutators_back(game);
            patch_trial::settle(&installed.place).map_err(|error| self.swap_error(error))?;
        }
        // A start in the menu of the game, where a match can begin with
        // everything that was chosen there.
        let in_menu = server.is_none()
            && map.is_none()
            && own.is_none()
            && demo.is_none()
            && extra.is_none()
            && !measured;
        let mut first = Vec::new();
        // What is on the servers of a game, or what shows its recordings,
        // if that is not the game itself.
        let shows = demo.as_ref().and_then(|_| demos::made_with(game));
        let extra = server
            .and_then(|_| play::visits_with(game))
            .or(shows)
            .or(extra);
        let is_xmp = extra == Some(Extra::Xmp);
        let xmp_is_ours = is_xmp && remove::is_ours(&installed, &self.data_dir);
        if let Some(extra) = extra {
            (installed, first) = installed.with_extra(extra).map_err(refused)?;
        }
        let as_own_game = own;
        let start_mod = || {
            let id = as_own_game.as_deref();
            let own = id.map(|id| self.mods.start(id, &installed.place));
            own.transpose().map(Option::flatten).map_err(|error| {
                self.logged(
                    "game-not-started",
                    ErrorInfo {
                        code: "io-error",
                        message: format!("the settings of the mod cannot be written: {error}"),
                        details: Vec::new(),
                    },
                )
            })
        };
        let own = start_mod()?;
        first.extend(own.iter().flat_map(|own| own.arguments.clone()));
        first.extend(self.mods.begin_on(&installed, map.as_ref()));
        let visitor = server
            .map(|address| self.server_result(self.servers.check(game, address)))
            .transpose()?
            .map(|server| Visitor {
                server,
                watch,
                password,
            });
        let screen = screen.or_else(|| settings::load_at_start(&self.data_dir).settings.screen);
        let display = screens.map(|screens| match is_xmp {
            true => screen::laid_display(game, screen, &screens),
            false => screen::display_for(game, screen, &screens),
        });
        let size = display.map(|display| display.size);
        let smaller = (screen == Some(Screen::Fullscreen))
            .then(|| fine::size_of(&Fine::load(&self.data_dir), game, size))
            .flatten();
        let ready = installed.complete && !installed.running;
        let mut styles = Styles::load(&self.data_dir);
        // With settings that are not those of the main game.
        let follows = own.as_ref().is_some_and(|own| own.follows);
        let own = own.filter(|own| !own.follows);
        let apart = is_xmp || own.is_some();
        let style = if apart || follows {
            Style::Original
        } else {
            style.unwrap_or_else(|| styles.last.get(game).copied().unwrap_or_default())
        };
        let remastered =
            style == Style::Remastered && ready && style::choices(game, Os::current()).is_some();
        // A measurement is to show what there is.
        let held = !measured && styles.holds(game, remastered);
        let mut more = Vec::new();
        if remastered {
            let wish = Wish {
                game,
                os: Os::current(),
                tuning: &styles.tuning(game),
                profile: &styles.profile,
                screen,
                size,
            };
            more = style::prepare(&installed.place, &wish).map_err(|error| {
                self.logged(
                    "game-not-started",
                    ErrorInfo {
                        code: "style-not-ready",
                        message: format!("the settings for Remastered cannot be written: {error}"),
                        details: Vec::new(),
                    },
                )
            })?;
        } else if let Some(arguments) =
            screen.and_then(|screen| screen::arguments(game, screen, display))
        {
            if let Some(Err(error)) =
                screen.map(|screen| screen::lay_picture(game, &installed.place, screen, display))
            {
                self.write(
                    Level::Warning,
                    "screen-not-set",
                    &format!("{game}: {error}"),
                );
            }
            more = arguments;
        } else if let (Some(own), Some(screen)) = (&own, screen) {
            if let Err(error) = screen::prepare_mod(&installed.place, &own.settings, screen, size) {
                let message = format!("{}: {error}", own.arguments.join(" "));
                self.write(Level::Warning, "screen-not-set", &message);
            }
        } else if let Some(screen) = screen.filter(|_| ready) {
            // Better the wrong size than no game.
            if let Err(error) = screen::prepare(&installed.place, screen, size) {
                self.write(
                    Level::Warning,
                    "screen-not-set",
                    &format!("{game}: {error}"),
                );
            }
        }
        let told = more.join(" ");
        first.extend(more);
        // A mod with settings of its own needs this as much as the game.
        let place = match &own {
            Some(own) => play::Place {
                settings: Some(own.settings.clone()),
                ..installed.place.clone()
            },
            // "Remastered" has a file of its own, made by now.
            None if remastered => play::Place {
                settings: installed.place.settings.as_deref().map(style::marked),
                ..installed.place.clone()
            },
            None => installed.place.clone(),
        };
        if ready && !is_xmp {
            let index = screens.and_then(|screens| screens.here_index);
            let choice = style::choices(game, Os::current()).filter(|_| remastered);
            let raw_input = match choice {
                Some(choices) if choices.raw_mouse => styles.tuning(game).raw_mouse,
                _ => raw_input,
            };
            if let Err(error) = screen::prepare_sdl(game, &place, index, size, raw_input) {
                self.write(
                    Level::Warning,
                    "screen-not-set",
                    &format!("{game}: {error}"),
                );
            }
        }
        // XMP takes the wide view from there and nothing else.
        if ready && (!apart || is_xmp) {
            let pad = crate::pad::buttons();
            let controls = self.controls();
            let wish = classic::Wish {
                game,
                os: Os::current(),
                remastered,
                large: !remastered || styles.tuning(game).large_hud,
                screen,
                // The games that draw the texts in the smaller picture too.
                display: display.map(|display| screen::Display {
                    size: smaller.unwrap_or(display.size),
                    ..display
                }),
                profile: controls.for_game(game),
                pad: pad.as_deref(),
            };
            match classic::prepare(&installed.place, &wish) {
                Ok(arguments) => first.extend(arguments),
                // Better without them than no game.
                Err(error) => self.write(
                    Level::Warning,
                    "controls-not-set",
                    &format!("{game}: {error}"),
                ),
            }
        }
        if ready {
            self.go_online(&installed, &Cancel::default());
            self.bring_libraries(&installed, &Cancel::default());
        }
        if ready && game == "ut4" && remove::is_ours(&installed, &self.data_dir) {
            if let Err(error) = deck16_core::ut4_menu::lay(&installed.place.install_dir) {
                self.write(Level::Warning, "menu-not-laid", &error.to_string());
            }
        }
        if ready
            && game == "ut3"
            && Os::current() == Os::Macos
            && remove::is_ours(&installed, &self.data_dir)
        {
            online::voice_chat(&installed.place, voice_chat);
        }
        // What a game is asked for once its picture stands: to show a
        // recording, or to make one.
        let mut later = None;
        // The recording it is to show, and when it is told of it.
        let mut shown = None;
        if let Some(demo) = &demo {
            let told = demos::prepare(game, &installed.place, demo, &mut first);
            let told = told.map_err(|error| {
                self.logged(
                    "game-not-started",
                    ErrorInfo {
                        code: "io-error",
                        message: format!("the recording {demo}: {error}"),
                        details: Vec::new(),
                    },
                )
            })?;
            later = (told == demos::Told::Later).then(|| demos::asked_for(demo));
            shown = Some((told, demo.clone()));
        }
        if ready && is_xmp {
            // It is played as sharp or as plain as the game it belongs to.
            let effects = match styles.last.get(game) {
                Some(Style::Remastered) => styles.tuning(game).effects,
                _ => Effects::Standard,
            };
            if let Err(error) = fine::prepare_xmp(&self.data_dir, &installed.place, effects) {
                self.write(Level::Warning, "fine-not-set", &format!("xmp: {error}"));
            }
        }
        if ready && !apart {
            let wish = fine::Wish {
                game,
                os: Os::current(),
                remastered,
                size,
                chosen: smaller,
                hertz: display.and_then(|display| display.hertz),
                held,
                sharp: display.is_some_and(|display| display.sharp),
            };
            let mut fine = Fine::load(&self.data_dir);
            if let Some(kept) = fine::after_game(&self.data_dir, &installed.place, &fine, &wish) {
                // Kept or not, the last word said in the game counts.
                let _ = kept.save(&self.data_dir);
                fine = kept;
            }
            {
                let mut plain = self.plain.lock().unwrap_or_else(PoisonError::into_inner);
                if plain.get(game) == Some(&true) {
                    plain.insert(game.to_owned(), false);
                    if let Some(choice) = fine.games.get_mut(game) {
                        choice.level = None;
                    }
                } else {
                    plain.remove(game);
                }
            }
            match fine::prepare(&self.data_dir, &installed.place, &fine, &wish) {
                Ok(_) => {}
                // Better without them than no game.
                Err(error) => {
                    self.write(Level::Warning, "fine-not-set", &format!("{game}: {error}"))
                }
            }
            let records = fine.games.get(game).is_some_and(|choice| choice.record);
            if records && demo.is_none() {
                let map = map.as_ref().map(|first| first.map.as_str());
                match demos::record(game, &installed.place, map, &mut first) {
                    Ok(asked) => later = asked,
                    Err(error) => {
                        self.write(Level::Warning, "recorder-asleep", &error.to_string());
                    }
                }
            }
        }
        let counts = fine::shows_fps(&self.data_dir, game);
        if ready && counts && !measured {
            if let Err(error) = demos::count_pictures(game, &place, &mut first) {
                self.write(Level::Warning, "pictures-not-counted", &error.to_string());
            }
        }
        let frame = screen.and_then(|screen| screen::frame(screen, display));
        if ready && xmp_is_ours {
            online::xmp_list(&installed.place);
        }
        // XMP is laid over the screen as the main game is.
        if let (Some((_, _, width, height)), true) = (frame, ready && (!apart || is_xmp)) {
            if let Err(error) = screen::lay_window(game, &place, (width, height)) {
                self.write(
                    Level::Warning,
                    "screen-not-set",
                    &format!("{game}: {error}"),
                );
            }
        }
        // The same for a game that takes a full screen of its own in a size
        // of Deck16's choice.
        let alone = frame.is_none()
            && !apart
            && screen == Some(Screen::Fullscreen)
            && size.is_some_and(|size| screen::takes_full_screen(game, size));
        if let (Some(size), true) = (size, ready && alone) {
            let beat = display.and_then(|display| display.hertz);
            if let Err(error) = screen::lay_full_screen(game, &place, size, beat) {
                self.write(
                    Level::Warning,
                    "screen-not-set",
                    &format!("{game}: {error}"),
                );
            }
        }
        // After everything else that writes there: the game of 2014 has to
        // find in its own settings the window it is started in.
        let window = screen.and_then(|screen| screen::window_of(game, screen, display));
        if let (Some(size), true) = (window, ready && game == "ut4") {
            if cfg!(target_os = "macos") {
                if let Err(error) = online::ut4_in_a_window(&installed.place, size) {
                    self.write(
                        Level::Warning,
                        "screen-not-set",
                        &format!("{game}: {error}"),
                    );
                }
            }
        }
        // After everything that writes the settings of XMP: what keeps the
        // camera on the player of a recording rests on a copy of them.
        if demo.is_some() && ready {
            match demos::camera(game, &place) {
                Ok(argument) => first.extend(argument),
                // Better a recording with the camera where it stood.
                Err(error) => self.write(
                    Level::Warning,
                    "camera-not-laid",
                    &format!("{game}: {error}"),
                ),
            }
        }
        if let Some(display) = display {
            wine::screen_is_sharp(display.sharp);
        }
        let counted = Fine::load(&self.data_dir);
        wine::show_pictures(fine::shows_fps(&self.data_dir, game));
        let hertz = display
            .filter(|_| !measured)
            .and_then(|display| display.hertz);
        let most = match measured {
            true => None,
            false => fine::at_most(&counted, game, hertz, held),
        };
        let each_beat = fine::each_beat(&counted, game, hertz, most, alone);
        wine::show_at_most(most, each_beat);
        let mut started = installed.clone();
        if measured && !installed.running {
            let program = &installed.place.executable;
            let ready = measure::prepare(game, program, &self.data_dir, remastered);
            let ready = ready.and_then(|scene| {
                first.insert(0, scene);
                match cfg!(target_os = "macos") {
                    true => early_pads::plain_copy(game, &installed.place, &self.data_dir),
                    false => Ok(program.clone()),
                }
            });
            started.place.executable = ready.map_err(|error| {
                self.logged(
                    "game-not-started",
                    ErrorInfo {
                        code: "io-error",
                        message: format!("{game} cannot be measured: {error}"),
                        details: Vec::new(),
                    },
                )
            })?;
        } else if !installed.running {
            let controls = self.controls();
            let pad = crate::pad::buttons();
            let pad = pad.as_deref().map(|pad| (controls.for_game(game), pad));
            let away = screens.filter(|screens| screens.here.origin != screens.main.origin);
            let area = away.and_then(|screens| screens.here.area());
            #[cfg(target_os = "macos")]
            let beside = crate::fence::beside();
            #[cfg(not(target_os = "macos"))]
            let beside = false;
            let place = &installed.place;
            let later = later.as_deref();
            match early_pads::program(game, place, &self.data_dir, pad, area, beside, later) {
                Ok(Some(program)) => started.place.executable = program,
                // The game was to show a recording, and only the copy is
                // asked for it: better no game than one that shows nothing.
                not_ready if shown.is_some() && later.is_some() => {
                    let why = not_ready
                        .err()
                        .map_or_else(String::new, |error| format!(": {error}"));
                    return Err(self.logged(
                        "game-not-started",
                        ErrorInfo {
                            code: "io-error",
                            message: format!("{game} cannot be asked for the recording{why}"),
                            details: Vec::new(),
                        },
                    ));
                }
                Ok(None) => {}
                // Better without the controller than no game.
                Err(error) => self.write(
                    Level::Warning,
                    "controller-not-ready",
                    &format!("{game}: {error}"),
                ),
            }
        }
        if let Some(folder) = started.place.executable.parent() {
            needs::lend_sound(folder, &self.data_dir);
        }
        wine::mend_noted(game);
        if follows {
            // The settings of the game are ready now, down to its window.
            start_mod()?;
        }
        let mut left_out = Vec::new();
        if in_menu && !installed.running {
            match self.mods.set_broken_aside(&installed) {
                Ok(names) => left_out = names,
                // Better with them than no game.
                Err(error) => self.write(
                    Level::Warning,
                    "mutators-not-aside",
                    &format!("{game}: {error}"),
                ),
            }
        }
        let child = play::start(&started, visitor, &first);
        measure::forget();
        let child = child.map_err(|error| {
            if !installed.running {
                self.put_mutators_back(game);
            }
            refused(error)
        })?;
        if !left_out.is_empty() {
            let message = format!("{game}: {}", left_out.join(", "));
            self.write(Level::Info, "mutators-aside", &message);
        }
        // A window opens on the main screen whatever Wine is told, and that
        // of some games in its corner: it is put into the middle of the
        // screen Deck16 is on.
        let on = display
            .filter(|_| screen == Some(screen::Screen::Window) && cfg!(target_os = "macos"))
            .and_then(window_screen);
        let turning = cfg!(windows)
            .then(|| classic::turning(&installed.place, game, self.controls().for_game(game)))
            .flatten();
        wine::look_after(&installed.place.executable, frame, on, turning);
        #[cfg(target_os = "macos")]
        {
            // In the points of the system; some games count pixels.
            let here = screens.filter(|_| frame.is_some());
            crate::window_mode::laid_at(here.and_then(|screens| screens.here.area()));
        }
        if !apart && !follows && styles.last.insert(game.to_owned(), style) != Some(style) {
            self.keep_styles(&styles);
        }
        let patch = patch_trial::state(&installed.place).filter(|patch| patch.used);
        let version = patch.map(|patch| patch.version).or(installed.version);
        self.write(
            Level::Info,
            "game-started",
            &format!(
                "{game} {}{}{}",
                version.as_deref().unwrap_or("?"),
                if remastered { " remastered" } else { "" },
                server.map_or(String::new(), |address| format!(
                    " at {}",
                    self.told(game, address)
                ))
            ),
        );
        // How the game was told to open, for whoever looks for a fault: a
        // game on the wrong screen or in the wrong size began here.
        self.write(
            Level::Info,
            "screen-chosen",
            &format!(
                "{game}: {screen:?} on {display:?}, laid at {frame:?}, told \"{told}\", helpers: {}",
                wine::helpers()
            ),
        );
        if let Some(address) = server {
            // Only a note for next time; the game is on its way already.
            let _ = self.servers.joined(game, address);
        }
        let rescue = (!apart && !follows).then(|| (installed.place.clone(), remastered));
        let patience = if game == "ut4" && cfg!(windows) {
            PATIENCE_UT4
        } else {
            PATIENCE
        };
        self.follow(game, child, patience, rescue, shown);
        Ok(left_out)
    }

    /// Puts back what was left out of a start, see [`quick::put_back`].
    fn put_mutators_back(&self, game: &str) {
        if let Err(error) = quick::put_back(&self.data_dir, game) {
            let message = format!("{game}: {error}");
            self.write(Level::Warning, "mutators-not-back", &message);
        }
    }

    /// What a match with bots can be started with, `None` for a game without.
    pub fn quick_start(&self, game: &str) -> Result<Option<QuickStart>, ErrorInfo> {
        let installed = play::find(self.catalog()?, game);
        Ok(installed.and_then(|installed| self.mods.quick_start(&installed)))
    }

    /// A game as it is asked for its recorded matches, see [`demos::at`].
    fn recorder(&self, game: &str) -> Result<Option<play::Installed>, ErrorInfo> {
        let installed = play::find(self.catalog()?, game);
        Ok(installed.as_ref().and_then(demos::at))
    }

    /// The recorded matches of a game, `None` for a game without.
    pub fn demos(&self, game: &str) -> Result<Option<Vec<demos::Demo>>, ErrorInfo> {
        let installed = self.recorder(game)?;
        Ok(installed.and_then(|installed| demos::list(game, &installed.place)))
    }

    /// The key a game records a match with, where a key is the way to it;
    /// `None` for a game without, and where no key is left for it.
    pub fn demo_key(&self, game: &str) -> Result<Option<String>, ErrorInfo> {
        let installed = self.recorder(game)?;
        Ok(installed.and_then(|installed| demos::record_key(game, &installed.place)))
    }

    /// The files a recorded match was made with that the game does not
    /// have; without them the game cannot show it. `None` for a recording
    /// that is not there.
    pub fn demo_lacks(&self, game: &str, name: &str) -> Result<Option<Vec<String>>, ErrorInfo> {
        let installed = self.recorder(game)?;
        Ok(installed.and_then(|installed| demos::lacks(game, &installed.place, name)))
    }

    /// Looks for the files a recorded match lacks, fetches those that are
    /// found and answers with what it lacks after that, see
    /// [`demos::fetch_lacking`]. Stopped by its `key`, like a mod.
    pub fn demo_fetch(
        &self,
        game: &str,
        name: &str,
        key: &str,
        tell: &mut dyn FnMut(ahead::Progress),
    ) -> Result<demos::Lacking, ErrorInfo> {
        let gone = || demo_error("demo-gone", format!("{game}: no recording {name}"));
        let installed = self.recorder(game)?.ok_or_else(gone)?;
        if installed.running {
            // The game writes the list of what it keeps when it ends.
            return Err(ErrorInfo::from(&PlayError::AlreadyRunning(game.to_owned())));
        }
        let cancel = Cancel::default();
        {
            let mut fetching = self.fetching.lock().unwrap_or_else(|e| e.into_inner());
            if fetching.contains_key(key) {
                return Err(ErrorInfo {
                    code: "install-running",
                    message: "these files are being fetched already".to_owned(),
                    details: Vec::new(),
                });
            }
            fetching.insert(key.to_owned(), cancel.clone());
        }
        let fetched = demos::fetch_lacking(game, &installed.place, name, &cancel, tell);
        self.fetching
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key);
        let lacking = fetched.map_err(|error| {
            let code = match error.kind() {
                std::io::ErrorKind::NotFound => return gone(),
                std::io::ErrorKind::StorageFull => "not-enough-space",
                // The place the files lie at could not be found.
                std::io::ErrorKind::PermissionDenied => "web-unreachable",
                _ => "io-error",
            };
            self.logged(
                "demo-files-failed",
                demo_error(code, format!("{game}: {name}: {error}")),
            )
        })?;
        let message = format!("{game}: {name}, still lacks {}", lacking.names.len());
        self.write(Level::Info, "demo-files-fetched", &message);
        Ok(lacking)
    }

    /// Gives a recorded match another name, and answers with it.
    pub fn rename_demo(&self, game: &str, name: &str, to: &str) -> Result<String, ErrorInfo> {
        let gone = || demo_error("demo-gone", format!("{game}: no recording {name}"));
        let installed = self.recorder(game)?.ok_or_else(gone)?;
        demos::rename(game, &installed.place, name, to).map_err(|error| {
            let code = match &error {
                demos::DemoError::Gone => "demo-gone",
                demos::DemoError::Name => "demo-name",
                demos::DemoError::Taken => "already-exists",
                demos::DemoError::Io(_) => "demo-not-changed",
            };
            let told = demo_error(code, format!("{game}: {name}: {error}"));
            match error {
                demos::DemoError::Io(_) => self.logged("demo-not-changed", told),
                _ => told,
            }
        })
    }

    /// Hands a recorded match to `put`, which lays it into the wastebasket
    /// of the system. Deck16 itself deletes no recording.
    pub fn trash_demo(
        &self,
        game: &str,
        name: &str,
        put: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<(), ErrorInfo> {
        let gone = || demo_error("demo-gone", format!("{game}: no recording {name}"));
        let installed = self.recorder(game)?.ok_or_else(gone)?;
        let demo = demos::find(game, &installed.place, name).ok_or_else(gone)?;
        put(&demo.path).map_err(|error| {
            let told = demo_error("demo-not-changed", format!("{game}: {name}: {error}"));
            self.logged("demo-not-changed", told)
        })
    }

    /// What was measured of a game, `None` where that is not possible.
    pub fn measured(&self, game: &str) -> Result<Option<Vec<measure::Measured>>, ErrorInfo> {
        if !measure::possible(game) {
            return Ok(None);
        }
        let all = measure::list(game, &self.data_dir).map_err(|error| ErrorInfo {
            code: "io-error",
            message: format!("what was measured cannot be read: {error}"),
            details: Vec::new(),
        })?;
        Ok(Some(all))
    }

    /// The file through which a started game is played with the mouse, if its
    /// emulator takes none itself.
    #[cfg(target_os = "macos")]
    pub fn mouse_script(&self, game: &str) -> Option<PathBuf> {
        deck16_core::emulator::mouse_script(game, &self.data_dir)
    }

    pub fn fine(&self, game: Option<&str>, screens: Option<Screens>) -> FineView {
        let screens = screens.map(|screens| screens.for_game(game.unwrap_or_default()));
        // Outside the Mac a game opens on the main screen.
        let hertz = screens.and_then(|screens| match cfg!(target_os = "macos") {
            true => screens.here.hertz,
            false => screens.main.hertz,
        });
        let held = game.is_some_and(|game| {
            let styles = Styles::load(&self.data_dir);
            let remastered = styles.last.get(game) == Some(&Style::Remastered);
            styles.holds(game, remastered) || fine::can(game).steady.is_some()
        });
        let full = Some(Screen::Fullscreen);
        let display = game
            .zip(screens)
            .map(|(game, screens)| screen::display_for(game, full, &screens));
        let installed = game.and_then(|game| play::find(self.catalog().ok()?, game));
        let mut fine = Fine::load(&self.data_dir);
        let now = installed.map(|installed| {
            let game = installed.game.as_str();
            let wish = fine::Wish {
                game,
                os: Os::current(),
                remastered: Styles::load(&self.data_dir).last.get(game) == Some(&Style::Remastered),
                size: None,
                chosen: None,
                hertz,
                held: false,
                sharp: false,
            };
            let place = &installed.place;
            let kept = fine::after_game(&self.data_dir, place, &fine, &wish);
            if let Some(kept) = kept.filter(|_| !installed.running) {
                let _ = kept.save(&self.data_dir);
                fine = kept;
            }
            fine::now(&self.data_dir, place, &wish)
        });
        let can = fine::GAMES
            .into_iter()
            .chain(fine::CONSOLES)
            .map(|game| (game, fine::can(game)));
        FineView {
            fine,
            can: can.collect(),
            hertz,
            held: held && hertz.is_some(),
            screen: display.map(|display| display.size),
            now: now.unwrap_or_default(),
        }
    }

    /// Keeps the fine choices, held to what makes sense.
    pub fn set_fine(&self, fine: Fine) -> Result<Fine, ErrorInfo> {
        let fine = fine.checked();
        fine.save(&self.data_dir).map_err(|error| ErrorInfo {
            code: "io-error",
            message: format!("the choice cannot be kept: {error}"),
            details: Vec::new(),
        })?;
        Ok(fine)
    }

    /// `rescue`: where the game is and whether it is "Remastered", if another
    /// renderer may help it up. `shown`: the recording it is to show, and when
    /// it is told of it.
    fn follow(
        &self,
        game: &str,
        child: Child,
        patience: Duration,
        rescue: Option<(play::Place, bool)>,
        shown: Option<(demos::Told, String)>,
    ) {
        let log = Log::in_data_dir(&self.data_dir);
        let data_dir = self.data_dir.clone();
        let plain = self.plain.clone();
        #[cfg(windows)]
        if let Some(asked) = deck16_core::card_asked_for(child.id()) {
            self.write(Level::Info, "card-asked-for", &format!("{game}: {asked}"));
        }
        emulator::port::at_play(true);
        #[cfg(windows)]
        let light = matches!(game, "unreal2" | "ut2003")
            .then(crate::game_window::light)
            .flatten();
        Session::begin(&self.session, game, child, patience, move |end| {
            #[cfg(windows)]
            if let Some(light) = &light {
                light.put_back();
            }
            emulator::port::at_play(false);
            wine::end_all(&end.game);
            needs::take_sound_back(&data_dir);
            if let Err(error) = quick::put_back(&data_dir, &end.game) {
                let message = format!("{}: {error}", end.game);
                let _ = log.write(Level::Warning, "mutators-not-back", &message);
            }
            let settings = rescue
                .as_ref()
                .and_then(|(place, _)| place.settings.as_deref());
            if let Some(Err(error)) = settings.map(classic::play_again) {
                let _ = log.write(Level::Warning, "still-watching", &error.to_string());
            }
            let how = if end.clean { "ended" } else { "failed" };
            let message = format!("{} {how} after {} s ({})", end.game, end.seconds, end.left);
            let _ = log.write(Level::Info, "game-ended", &message);
            end.back = versions::after_game(&data_dir, &end.game, end.clean, end.seconds);
            if let Some((place, remastered)) = rescue.filter(|(place, _)| {
                // A version that was just exchanged is the likelier reason.
                // Its message can stand there for as long as somebody reads.
                end.back.is_none()
                    && !end.clean
                    && (end.seconds < AT_ITS_START || style::never_opened(place))
            }) {
                end.drawn_by =
                    style::try_another_renderer(&data_dir, &place, &end.game, remastered);
                if let Some(next) = end.drawn_by {
                    let message = format!("{} is drawn by {next:?} from now on", end.game);
                    let _ = log.write(Level::Warning, "renderer-changed", &message);
                }
            }
            // These two have no other renderer. What a level sets is the
            // likeliest reason left, and one start without it shows that.
            let fell = end.back.is_none() && !end.clean && end.seconds < AT_ITS_START;
            if fell && matches!(&*end.game, "ut3" | "ut4") {
                let level = Fine::load(&data_dir)
                    .games
                    .get(&end.game)
                    .and_then(|choice| choice.level);
                let mut plain = plain.lock().unwrap_or_else(PoisonError::into_inner);
                if level.is_some() && !plain.contains_key(&end.game) {
                    plain.insert(end.game.clone(), true);
                    end.plain = true;
                    let message = format!("{} goes without its level next time", end.game);
                    let _ = log.write(Level::Warning, "level-left-out", &message);
                }
            }
            if end.clean {
                emulator::xbox::ended_well(&end.game, &data_dir);
            }
            end.saves = !end.clean
                && end.back.is_none()
                && emulator::xbox::has_former_saves(&end.game, &data_dir);
            // Left that soon, its picture may have stayed black.
            end.again = shown
                .filter(|(told, _)| demos::worth_again(&end.game, *told, end.seconds, end.clean))
                .map(|(_, recording)| recording);
            if end.again.is_some() {
                let message = format!("{} was to show a recording", end.game);
                let _ = log.write(Level::Info, "left-soon", &message);
            }
        });
    }

    /// Asks the Unreal Archive for maps, mutators and mods.
    pub fn mods_search(&self, wish: &mods::Wish) -> Result<mods::Found, ErrorInfo> {
        mods::search(wish).map_err(|error| self.mod_error(&error))
    }

    pub fn mods_news(&self, game: &str) -> Result<Vec<mods::Entry>, ErrorInfo> {
        mods::news(game).map_err(|error| self.mod_error(&error))
    }

    /// What the page of a mod says; what the game here has already is no
    /// longer among what the mod needs.
    pub fn mod_details(&self, game: &str, page: &str) -> Result<mods::Details, ErrorInfo> {
        let mut details = mods::details(page).map_err(|error| self.mod_error(&error))?;
        if let Some(installed) = self.catalog().ok().and_then(|all| play::find(all, game)) {
            self.mods.leave_out_what_is_there(&installed, &mut details);
        }
        Ok(details)
    }

    pub fn server_needs(
        &self,
        game: &str,
        map: &str,
        mutators: &[String],
    ) -> Result<Vec<mods::ForServer>, ErrorInfo> {
        let Some(installed) = play::find(self.catalog()?, game) else {
            return Ok(Vec::new());
        };
        Ok(self.mods.for_server(&installed, map, mutators))
    }

    /// What the game lacks of the files a server names itself. `None` if the
    /// server cannot be asked or does not say.
    pub fn server_files(
        &self,
        game: &str,
        address: &str,
        map: &str,
    ) -> Result<Option<ahead::Ahead>, ErrorInfo> {
        let Some(installed) = play::find(self.catalog()?, game) else {
            return Ok(None);
        };
        let needs = self.servers.needs(game, address, map);
        Ok(needs.map(|needs| ahead::look(&installed.place, &needs)))
    }

    /// Fetches these files, and answers how many did not come.
    pub fn server_files_fetch(
        &self,
        game: &str,
        address: &str,
        map: &str,
        tell: &mut dyn FnMut(ahead::Progress),
    ) -> Result<usize, ErrorInfo> {
        let installed = self.installed_for_mods(game)?;
        if installed.running {
            // The game writes the list of what it keeps when it ends.
            return Err(ErrorInfo::from(&PlayError::AlreadyRunning(game.to_owned())));
        }
        let Some(needs) = self.servers.needs(game, address, map) else {
            return Ok(0);
        };
        let cancel = Cancel::default();
        {
            let mut fetching = self.fetching.lock().unwrap_or_else(|e| e.into_inner());
            if fetching.contains_key(address) {
                return Err(ErrorInfo {
                    code: "install-running",
                    message: "these files are being fetched already".to_owned(),
                    details: Vec::new(),
                });
            }
            fetching.insert(address.to_owned(), cancel.clone());
        }
        let fetched = ahead::fetch(&installed.place, &needs, &cancel, tell);
        self.fetching
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(address);
        let failed = fetched.map_err(|error| {
            let code = match error.kind() {
                std::io::ErrorKind::StorageFull => "not-enough-space",
                _ => "io-error",
            };
            self.logged(
                "server-files-failed",
                ErrorInfo {
                    code,
                    message: error.to_string(),
                    details: Vec::new(),
                },
            )
        })?;
        let message = format!(
            "{game}: {}, {failed} did not come",
            self.told(game, address)
        );
        self.write(Level::Info, "server-files-fetched", &message);
        Ok(failed)
    }

    pub fn mods_library(&self) -> Result<mods::View, ErrorInfo> {
        Ok(self.mods.view(&play::find_all(self.catalog()?)))
    }

    /// Fetches a mod and switches it on, if its game is here and nothing
    /// stands against it.
    pub fn mod_fetch(
        &self,
        game: &str,
        order: &mods::Order,
        tell: &mut dyn FnMut(mods::Progress),
    ) -> Result<mods::Outcome, ErrorInfo> {
        let cancel = Cancel::default();
        let page = order.entry.page.clone();
        {
            let mut fetching = self.fetching.lock().unwrap_or_else(|e| e.into_inner());
            if fetching.contains_key(&page) {
                return Err(ErrorInfo {
                    code: "install-running",
                    message: "this mod is being fetched already".to_owned(),
                    details: Vec::new(),
                });
            }
            fetching.insert(page.clone(), cancel.clone());
        }
        let _time = deck16_core::patient::has_time(&cancel);
        let fetched = self.mods.fetch(game, order, &cancel, tell);
        self.fetching
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&page);
        let id = fetched.map_err(|error| self.mod_error(&error))?;
        self.write(Level::Info, "mod-fetched", &format!("{game}: {page}"));
        match play::find(self.catalog()?, game) {
            // It waits in the library while the game is open.
            Some(installed) if !installed.running => self.mod_switch(game, &id, true, false),
            _ => Ok(mods::Outcome::of(&id)),
        }
    }

    /// Keeps NetcodePlus at the version servers ask for. Not being able to is
    /// no reason to bother anybody: the next start tries again.
    pub fn mods_refresh(&self) -> Option<String> {
        let installed = play::find(self.catalog().ok()?, "ut4")?;
        match self.mods.refresh(&installed, &Cancel::default()) {
            Ok(name) => {
                if let Some(name) = &name {
                    self.write(Level::Info, "mod-renewed", name);
                }
                name
            }
            Err(error) => {
                self.write(Level::Warning, "mod-not-renewed", &error.to_string());
                None
            }
        }
    }

    pub fn cancel_mod(&self, page: &str) {
        let fetching = self.fetching.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cancel) = fetching.get(page) {
            cancel.now();
        }
    }

    pub fn mod_switch(
        &self,
        game: &str,
        id: &str,
        on: bool,
        replace: bool,
    ) -> Result<mods::Outcome, ErrorInfo> {
        let installed = self.installed_for_mods(game)?;
        self.mods
            .switch(&installed, id, on, replace)
            .map_err(|error| self.mod_error(&error))
    }

    /// The packages a start would miss, see [`Mods::lacks`]. `id` is the
    /// mod that is started as a game of its own, `map` what the game begins
    /// with; without both it opens in its menu.
    pub fn mod_lacks(
        &self,
        game: &str,
        id: Option<&str>,
        map: Option<&Beginning>,
    ) -> Result<Vec<String>, ErrorInfo> {
        let installed = play::find(self.catalog()?, game);
        let lacks = installed.map(|installed| self.mods.lacks(&installed, id, map));
        Ok(lacks.unwrap_or_default())
    }

    pub fn mod_remove(&self, game: &str, id: &str) -> Result<(), ErrorInfo> {
        let installed = play::find(self.catalog()?, game);
        self.mods
            .remove(installed.as_ref(), id)
            .map_err(|error| self.mod_error(&error))
    }

    pub fn mod_readme(&self, id: &str) -> Option<String> {
        self.mods.readme(id)
    }

    /// Keeps, uses or drops a set of mods.
    pub fn mods_set(&self, game: &str, name: Option<&str>, what: SetWork) -> Result<(), ErrorInfo> {
        let done = match (what, name) {
            (SetWork::Use, name) => self.mods.use_set(&self.installed_for_mods(game)?, name),
            (SetWork::Keep, Some(name)) => self.mods.keep_set(game, name),
            (SetWork::Drop, Some(name)) => self.mods.drop_set(game, name),
            (_, None) => Ok(()),
        };
        done.map_err(|error| self.mod_error(&error))
    }

    fn installed_for_mods(&self, game: &str) -> Result<Installed, ErrorInfo> {
        play::find(self.catalog()?, game)
            .ok_or_else(|| ErrorInfo::from(&PlayError::NotInstalled(game.to_owned())))
    }

    fn mod_error(&self, error: &mods::ModError) -> ErrorInfo {
        let info = ErrorInfo::from(error);
        match error {
            mods::ModError::Cancelled => info,
            _ => self.logged("mod-failed", info),
        }
    }

    /// The programs Deck16 keeps up to date that are on this machine.
    pub fn components(&self) -> Vec<versions::State> {
        versions::states(&self.data_dir)
    }

    /// Uses the version before the newest one of a program, or the newest
    /// one again. Answers with how things are then.
    pub fn choose_version(&self, id: &str, back: bool) -> Result<Vec<versions::State>, ErrorInfo> {
        let done = if back {
            versions::go_back(&self.data_dir, id).map(drop)
        } else {
            versions::go_forward(&self.data_dir, id)
        };
        done.map_err(|error| self.logged("version-not-chosen", ErrorInfo::from(&error)))?;
        let way = if back { "back" } else { "forward" };
        self.write(Level::Info, "version-chosen", &format!("{id}: {way}"));
        Ok(self.components())
    }

    /// Takes the saves of a console game from before its last start.
    pub fn take_former_saves(&self, game: &str) -> Result<(), ErrorInfo> {
        if self.session.process().is_some() {
            return Err(ErrorInfo::from(&PlayError::AlreadyRunning(game.to_owned())));
        }
        emulator::xbox::take_former_saves(game, &self.data_dir).map_err(|error| {
            let info = ErrorInfo {
                code: "io-error",
                message: format!("the former saves cannot be taken: {error}"),
                details: Vec::new(),
            };
            self.logged("saves-not-back", info)
        })?;
        self.write(Level::Info, "saves-back", game);
        Ok(())
    }

    /// Fetches newer versions of what is on this machine in an older one.
    /// Meant for a thread of its own: it takes as long as the downloads.
    pub fn update_components(&self) {
        // Not while a game runs on what would be replaced under it.
        if self.session.process().is_some() {
            return;
        }
        let cancel = Cancel::default();
        let _time = deck16_core::patient::has_time(&cancel);
        for (name, result) in versions::update(&self.data_dir, &cancel) {
            match result {
                Ok(()) => self.write(Level::Info, "component-updated", &name),
                Err(error) => {
                    let message = format!("{name}: {error}");
                    self.write(Level::Warning, "component-not-updated", &message);
                }
            }
        }
    }

    /// Writes down how asking Deck16's page for newer versions went. Nothing
    /// of it is shown: what came counts from the next start, and what did
    /// not come is asked for again another day.
    pub fn note_list(&self, list: &listed::Checked, catalog: Option<&listed::CatalogChecked>) {
        use listed::{CatalogChecked, Checked};
        match list {
            Checked::NotDue => {}
            Checked::Same => self.write(Level::Info, "versions-list-same", ""),
            Checked::Taken(number) => {
                self.write(Level::Info, "versions-list-taken", &number.to_string());
            }
            Checked::Refused(why) => self.write(Level::Warning, "versions-list-refused", why),
            Checked::Unreachable(why) => self.write(Level::Info, "versions-list-not-there", why),
        }
        match catalog {
            None => {}
            Some(CatalogChecked::Taken(number)) => {
                self.write(Level::Info, "catalog-taken", &number.to_string());
            }
            Some(CatalogChecked::Refused(why)) => {
                self.write(Level::Warning, "catalog-not-taken", why);
            }
        }
    }

    /// What tells when the game Deck16 started has ended.
    pub(crate) fn session(&self) -> Arc<Session> {
        self.session.clone()
    }

    /// The keys for leaving a game are taken by another program.
    pub(crate) fn note_missing_keys(&self) {
        self.write(Level::Warning, "keys-not-free", crate::game_window::KEYS);
    }

    /// Waits for the end of the game Deck16 started. `None`: there is none.
    pub fn wait_for_game(&self) -> Option<GameEnd> {
        self.session.wait()
    }

    pub fn diagnostics(&self) -> Diagnostics {
        diagnostics(&self.data_dir, &self.built_in_catalog)
    }

    /// The report as a file, for attaching it to a message. One is enough:
    /// the next takes its place.
    pub fn save_report(
        &self,
        show: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<(), ErrorInfo> {
        let report = self.diagnostics();
        serde_json::to_vec_pretty(&report)
            .map_err(std::io::Error::from)
            .and_then(|text| self.lay_report(&text))
            .and_then(|file| show(&file))
            .map_err(|error| ErrorInfo {
                code: "io-error",
                message: format!("the report cannot be written: {error}"),
                details: Vec::new(),
            })
    }

    #[cfg(not(windows))]
    fn lay_report(&self, report: &[u8]) -> std::io::Result<PathBuf> {
        let file = self.data_dir.join("Deck16-Report.json");
        std::fs::write(&file, report).map(|()| file)
    }

    /// On Windows a folder on the desktop, with the notes of the games and
    /// the emulators too.
    #[cfg(windows)]
    fn lay_report(&self, report: &[u8]) -> std::io::Result<PathBuf> {
        let desktop = deck16_core::play::desktop()
            .ok_or_else(|| std::io::Error::other("Windows names no desktop"))?;
        let mut places = Vec::new();
        for game in deck16_core::reports::GAMES {
            let Some(found) = self.catalog().ok().and_then(|all| play::find(all, game)) else {
                continue;
            };
            let place = found.place;
            // The newer games write among the documents.
            let mut folders =
                deck16_core::remove::in_documents(game, deck16_core::online::documents(&place));
            folders.extend([place.install_dir, place.data_dir]);
            places.push(((*game).to_owned(), folders));
        }
        let own = std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("Deck16"));
        for port in ["uc", "uc2"] {
            let folder = self.data_dir.join("ports").join(port);
            places.push((port.to_owned(), vec![folder]));
        }
        let emulators = [
            Some(self.data_dir.join("emulators")),
            own.map(|own| own.join("emulators")),
        ];
        places.push((
            "emulator".to_owned(),
            emulators.into_iter().flatten().collect(),
        ));
        let log = deck16_core::log::Log::in_data_dir(&self.data_dir);
        let own = [log.file(), log.previous_file()];
        deck16_core::reports::lay(&desktop, report, &own, &places)
    }

    pub fn art(&self, name: &str) -> Option<Art> {
        self.art.read(name)
    }

    /// The music of a game, with what of it the user's own installation has.
    pub fn soundtrack(&self, game: &str) -> Option<deck16_core::music::Soundtrack> {
        let place = self.music_place(game, true);
        let mut places = self
            .music_places
            .lock()
            .unwrap_or_else(|broken| broken.into_inner());
        match &place {
            Some(place) => places.insert(game.to_owned(), place.clone()),
            None => places.remove(game),
        };
        drop(places);
        deck16_core::music::soundtrack(game, place.as_ref())
    }

    /// Where the game is that the music comes from: installed, or built from
    /// the user's disc.
    fn music_place(&self, game: &str, complete: bool) -> Option<play::Place> {
        if let Some(port) = deck16_core::emulator::port::Port::for_title(game) {
            return port.place(&self.data_dir);
        }
        play::find(self.catalog().ok()?, game)
            .filter(|installed| installed.complete || !complete)
            .map(|installed| installed.place)
    }

    /// A piece of music from the user's own installation, to be played: part
    /// `part` of track `number`. Only from the game's music, never any other
    /// file.
    pub fn music(&self, game: &str, number: usize, part: usize) -> Option<Art> {
        let known = self
            .music_places
            .lock()
            .unwrap_or_else(|broken| broken.into_inner())
            .get(game)
            .cloned();
        let place = known.or_else(|| self.music_place(game, false))?;
        let found = deck16_core::music::recording(game, &place, number, part)
            .inspect_err(|error| self.write(Level::Warning, "music-missing", &error.to_string()))
            .ok()?;
        Some(Art {
            bytes: found.bytes,
            media_type: found.media_type,
        })
    }

    /// The title for the start screen: from the user's own game, or the
    /// copy fetched before.
    fn theme_file(&self) -> Option<PathBuf> {
        let game = deck16_core::music::THEME_GAME;
        let own = self
            .catalog()
            .ok()
            .and_then(|catalog| play::find(catalog, game))
            .filter(|installed| installed.complete);
        deck16_core::music::theme(own.as_ref().map(|found| &found.place), &self.data_dir)
    }

    /// Whether the start screen's title can be played. Without the game it
    /// is fetched first, once: a failed try waits for the next start.
    pub fn start_theme(&self) -> bool {
        let mut tried = self
            .theme_tried
            .lock()
            .unwrap_or_else(|broken| broken.into_inner());
        if self.theme_file().is_some() {
            return true;
        }
        if std::mem::replace(&mut *tried, true) {
            return false;
        }
        deck16_core::music::fetch_theme(&self.data_dir)
            .inspect_err(|error| self.write(Level::Warning, "theme-missing", &error.to_string()))
            .is_ok()
    }

    /// The start screen's title, to be played.
    pub fn theme_music(&self) -> Option<Art> {
        let bytes = std::fs::read(self.theme_file()?).ok()?;
        Some(Art {
            bytes,
            media_type: "application/octet-stream",
        })
    }

    /// A picture of The Vault, which may have to come from far away first.
    ///
    /// `name/show` is one in the size of the showcase. Where it comes with
    /// the app it is there at once, like the small ones and the pages of the
    /// books; else it is the scan itself.
    ///
    /// Pictures that only come with the app are also asked for by the name of
    /// their file, `case-x_show.webp`.
    ///
    /// What came with the app is never asked of the archive, in no size: a
    /// scan wanted whole is the one of the showcase then, and a small page
    /// the page itself.
    pub fn vault_picture(&self, name: &str) -> Result<Art, VaultError> {
        let name = name.strip_suffix(".webp").unwrap_or(name);
        if let Some(art) = self.came_along(name) {
            return Ok(art);
        }
        let name = name.strip_suffix("/show").unwrap_or(name);
        self.vault.picture(name).or_else(|error| {
            self.write(Level::Warning, "vault-picture-missing", &error.to_string());
            // Without the archive the one for a card has to do.
            self.of_a_pick(name).ok_or(error)
        })
    }

    /// The picture of a mod Deck16 recommends, `mods/s/<page>/<file>`, in the
    /// size for a card. These come with the app, so that they are there at
    /// the first start and without the archive too.
    fn of_a_pick(&self, name: &str) -> Option<Art> {
        let name = name.strip_prefix("mods/")?;
        let name = name.strip_suffix("/small").unwrap_or(name);
        self.art.read(&pick_picture(name))
    }

    /// The picture of The Vault with this name, if the app brought it along,
    /// in the size asked for or else in the one it has.
    fn came_along(&self, name: &str) -> Option<Art> {
        if name.starts_with("mods/") {
            // Whole ones stay with the archive.
            return self.of_a_pick(name.strip_suffix("/small")?);
        }
        let own = |name: &str| {
            self.art
                .read(&format!("vault/{}.webp", name.replace('/', "_")))
        };
        let whole = name
            .strip_suffix("/small")
            .or_else(|| name.strip_suffix("/show"))
            .unwrap_or(name);
        own(name)
            .or_else(|| own(whole))
            .or_else(|| own(&format!("{whole}/show")))
    }

    /// Fetches pictures ahead, in the background, so that they are there
    /// when looked at. Those the app brought along are there already.
    pub fn warm_pictures(&self, more: &[String]) {
        self.vault
            .warm(more, |name| self.came_along(name).is_some());
    }

    pub fn report_problem(&self, message: &str) {
        if self.reported.fetch_add(1, Ordering::Relaxed) < MAX_REPORTED_PROBLEMS {
            self.write(Level::Error, "interface-problem", message);
        }
    }

    /// Shows the user where their game for a console lies, with `show`,
    /// which gets the file or folder. Nothing else can be shown this way.
    pub fn show_game(
        &self,
        game: &str,
        show: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
    ) -> Result<(), ErrorInfo> {
        let not_shown = |message: String| {
            self.logged(
                "game-not-shown",
                ErrorInfo {
                    code: "io-error",
                    message,
                    details: Vec::new(),
                },
            )
        };
        self.find_moved();
        let place = Consoles::load(&self.data_dir)
            .place_of(game)
            .ok_or_else(|| not_shown(format!("there is no game of the user's for {game}")))?;
        show(&place).map_err(|error| not_shown(format!("cannot show the game: {error}")))
    }

    /// Opens a page from the fixed list with `open`, which gets the address.
    pub fn open_link(
        &self,
        name: &str,
        open: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Result<(), ErrorInfo> {
        let links = links();
        let address = links.get(name).ok_or_else(|| {
            self.logged(
                "link-refused",
                ErrorInfo {
                    code: "unknown-link",
                    message: format!("there is no link \"{name}\""),
                    details: Vec::new(),
                },
            )
        })?;
        self.opened(address, open(address))
    }

    /// Opens the page of a mod at the Unreal Archive. Only those: the page
    /// is the part of the address behind the name of the site.
    pub fn open_mod_page(
        &self,
        page: &str,
        open: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Result<(), ErrorInfo> {
        let address = mods::archive::address(page)
            .ok_or_else(|| self.mod_error(&mods::ModError::Unknown(page.to_owned())))?;
        self.opened(&address, open(&address))
    }

    fn opened(&self, address: &str, result: std::io::Result<()>) -> Result<(), ErrorInfo> {
        result.map_err(|error| {
            self.logged(
                "link-not-opened",
                ErrorInfo {
                    code: "link-not-opened",
                    message: format!("cannot open {address} in the browser: {error}"),
                    details: Vec::new(),
                },
            )
        })
    }

    /// Writes to the log. The app goes on if that fails: a full disk is no
    /// reason not to start.
    pub fn write(&self, level: Level, event: &str, message: &str) {
        let _ = self.log.write(level, event, message);
    }

    fn logged(&self, event: &str, error: ErrorInfo) -> ErrorInfo {
        let message = format!("[{}] {}", error.code, error.message);
        self.write(Level::Error, event, &message);
        error
    }
}

pub fn links() -> BTreeMap<String, String> {
    serde_json::from_str(LINKS).expect("links.json is a list of names and addresses")
}

fn not_kept(error: std::io::Error) -> ErrorInfo {
    ErrorInfo {
        code: "io-error",
        message: format!("the choice cannot be kept: {error}"),
        details: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck16_core::catalog::bundled_catalog;
    use std::fs;

    #[test]
    fn only_the_one_deck16_with_a_folder_clears_what_was_left_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let left = dir.path().join("data/windows/.deck16-wine");
        std::fs::create_dir_all(left.join("half")).unwrap();
        let nowhere = |_: &str| None;
        let first = shell(&dir);
        let second = shell(&dir);
        // The first may be working in it.
        assert!(second.set_aside_in(&nowhere).is_empty());
        assert!(left.is_dir());
        let aside = first.set_aside_in(&nowhere);
        assert_eq!(aside.len(), 1);
        assert!(!left.exists());
        first.take_away(aside);
        let there: Vec<_> = std::fs::read_dir(dir.path().join("data/windows"))
            .unwrap()
            .flatten()
            .collect();
        assert!(there.is_empty(), "{there:?}");
        // When the first is gone, the folder is the next one's.
        std::fs::create_dir_all(&left).unwrap();
        drop(first);
        drop(second);
        // A program that another test starts at this very moment holds what
        // the first one held until it has become that program.
        let next = (0..150)
            .find_map(|_| {
                let next = shell(&dir);
                if next.other_deck16().is_some() {
                    std::thread::sleep(Duration::from_millis(20));
                    return None;
                }
                Some(next)
            })
            .unwrap();
        assert_eq!(next.set_aside_in(&nowhere).len(), 1);
    }

    fn shell(dir: &tempfile::TempDir) -> Shell {
        Shell::new(
            dir.path().join("data"),
            Cow::Borrowed(bundled_catalog()),
            vec![dir.path().join("art")],
        )
    }

    #[test]
    fn changes_to_the_styles_at_the_same_time_all_arrive() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell(&dir);
        let games: Vec<String> = (0..24).map(|number| format!("game{number}")).collect();
        std::thread::scope(|threads| {
            for game in &games {
                let shell = &shell;
                threads.spawn(move || {
                    shell.set_tuning(game.clone(), Tuning::default()).unwrap();
                });
                threads.spawn(move || {
                    shell.set_style(game.clone(), Style::Remastered).unwrap();
                });
            }
        });
        let styles = Styles::load(&dir.path().join("data"));
        for game in &games {
            assert_eq!(styles.last.get(game), Some(&Style::Remastered), "{game}");
            assert!(styles.games.contains_key(game), "{game}");
        }
    }

    #[test]
    fn a_picture_of_the_vault_is_found_by_its_name_and_by_its_file() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("art/vault")).unwrap();
        fs::write(dir.path().join("art/vault/case-x_show.webp"), b"x").unwrap();
        let shell = shell(&dir);
        for name in ["case-x/show", "case-x_show.webp"] {
            assert_eq!(shell.vault_picture(name).unwrap().bytes, b"x", "{name}");
        }
        assert!(shell.vault_picture("case-y_show.webp").is_err());
        assert!(shell.vault_picture("../case-x_show.webp").is_err());
    }

    #[test]
    fn what_came_with_the_app_is_not_asked_of_the_archive_in_another_size() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("art/vault")).unwrap();
        fs::write(dir.path().join("art/vault/disc-te_show.webp"), b"show").unwrap();
        fs::write(dir.path().join("art/vault/disc-te_small.webp"), b"small").unwrap();
        fs::write(dir.path().join("art/vault/unreal-en_3.webp"), b"page").unwrap();
        let shell = shell(&dir);
        // The scan itself would be megabytes from the archive.
        assert_eq!(shell.vault_picture("disc-te").unwrap().bytes, b"show");
        assert_eq!(
            shell.vault_picture("disc-te/small").unwrap().bytes,
            b"small"
        );
        assert_eq!(shell.vault_picture("unreal-en/3").unwrap().bytes, b"page");
        assert_eq!(
            shell.vault_picture("unreal-en/3/small").unwrap().bytes,
            b"page"
        );
        assert!(shell.came_along("mods/disc-te").is_none());
        // And nothing was kept as if it had been fetched.
        assert!(!dir.path().join("data/vault").exists());
    }

    #[test]
    fn the_picture_of_a_pick_comes_with_the_app() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("art/mods/picks")).unwrap();
        let name = "mods/s/ut/T/tactical/gallery/dragon1.jpg";
        let file = pick_picture("s/ut/T/tactical/gallery/dragon1.jpg");
        fs::write(dir.path().join("art").join(file), b"card").unwrap();
        let shell = shell(&dir);
        let small = shell.vault_picture(&format!("{name}/small")).unwrap();
        assert_eq!(small.bytes, b"card");
        // The whole one is the archive's; this one does if it does not answer.
        assert!(shell.came_along(name).is_none());
        assert_eq!(shell.of_a_pick(name).unwrap().bytes, b"card");
        assert!(shell.of_a_pick("mods/s/other.jpg").is_none());
    }

    #[test]
    fn the_first_answer_has_everything_for_the_first_screen() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("art/box")).unwrap();
        fs::write(dir.path().join("art/box/x.jpg"), b"x").unwrap();
        let start = shell(&dir).start().unwrap();
        assert!(start.machine.games.iter().any(|game| game.id == "ut99"));
        assert_eq!(start.art, ["box/x.jpg"]);
        assert!(start.settings_problem.is_none());

        let json = serde_json::to_value(&start).unwrap();
        for part in [
            "build",
            "catalog",
            "machine",
            "settings",
            "art",
            "server_games",
            "installs",
            "ratings",
        ] {
            assert!(json.get(part).is_some(), "{part}");
        }
    }

    #[test]
    fn a_damaged_settings_file_does_not_stop_the_start() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("data")).unwrap();
        fs::write(dir.path().join("data/settings.json"), b"{").unwrap();
        let shell = shell(&dir);
        let start = shell.start().unwrap();
        assert_eq!(start.settings_problem.unwrap().code, "settings-damaged");
        // Changing a setting repairs the file.
        shell.set_setting("language", Some("de")).unwrap();
        let start = shell.start().unwrap();
        assert!(start.settings_problem.is_none());
        assert_eq!(start.settings.language.as_deref(), Some("de"));
    }

    #[test]
    fn a_catalog_that_fails_the_checks_is_an_error_with_a_code() {
        let dir = tempfile::tempdir().unwrap();
        let shell = Shell::new(dir.path().into(), Cow::Borrowed(b"{}"), Vec::new());
        assert_eq!(shell.start().unwrap_err().code, "no-usable-catalog");
    }

    #[test]
    fn settings_errors_reach_the_interface_as_codes() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell(&dir);
        assert_eq!(
            shell.set_setting("nonsense", Some("1")).unwrap_err().code,
            "unknown-setting"
        );
        assert_eq!(
            shell.set_setting("language", Some("<b>")).unwrap_err().code,
            "invalid-setting-value"
        );
    }

    #[test]
    fn only_listed_links_are_opened() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell(&dir);
        let mut opened = None;
        shell
            .open_link("oldunreal", |address| {
                opened = Some(address.to_owned());
                Ok(())
            })
            .unwrap();
        assert!(opened.unwrap().starts_with("https://www.oldunreal.com/"));

        for name in ["", "https://example.org", "file:///etc/hosts", "Oldunreal"] {
            let error = shell
                .open_link(name, |_| panic!("must not be opened"))
                .unwrap_err();
            assert_eq!(error.code, "unknown-link");
        }
        let error = shell
            .open_link("epic", |_| Err(std::io::Error::other("no browser")))
            .unwrap_err();
        assert_eq!(error.code, "link-not-opened");
        for code in ["unknown-link", "link-not-opened"] {
            assert!(ERROR_CODES.contains(&code));
        }
    }

    #[test]
    fn every_link_is_an_encrypted_web_address() {
        for (name, address) in links() {
            assert!(address.starts_with("https://"), "{name}: {address}");
            assert!(!address.contains(char::is_whitespace), "{name}");
        }
    }

    #[test]
    fn unknown_servers_and_games_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell(&dir);
        let code = |result: Result<(), ErrorInfo>| result.unwrap_err().code;
        let address = "82.39.133.159:7777";
        assert_eq!(code(shell.server_list("doom").map(drop)), "no-server-list");
        assert!(shell.stored_servers("ut99").unwrap().servers.is_empty());
        assert_eq!(
            code(shell.ping_servers("ut99", &[address.into()]).map(drop)),
            "unknown-server"
        );
        assert_eq!(
            code(shell.visit_server("ut99", address).map(drop)),
            "unknown-server"
        );
        assert_eq!(
            code(shell.set_favourite("ut99", address, true).map(drop)),
            "unknown-server"
        );
        assert!(shell.saved_servers("ut2004").unwrap().favourites.is_empty());
        assert_eq!(
            code(shell.play("doom", None, How::default(), None).map(drop)),
            "game-not-installed"
        );
        assert!(shell.wait_for_game().is_none());
    }

    #[test]
    fn a_setup_starts_only_for_games_that_need_it() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell(&dir);
        assert!(shell
            .look_dropped(Some("ut2003".into()), true, &mut |_| ())
            .is_empty());
        // What is not there is nothing, whatever it is called.
        shell.note_dropped(vec!["a.rar".into()]);
        assert!(shell.look_dropped(None, false, &mut |_| ()).is_empty());
        // The name of the file counts more than the page.
        let disc = dir.path().join("Unreal 2.iso");
        std::fs::write(&disc, [0; 64]).unwrap();
        shell.note_dropped(vec![disc]);
        let finds = shell.look_dropped(Some("ut2003".into()), true, &mut |_| ());
        let what = dropped::What::Game {
            game: "unreal2".into(),
            sure: true,
        };
        assert_eq!(finds[0].what, what);
        // Only Windows and macOS can take such a game, and only where it is
        // not there already.
        let there = shell.is_there("unreal2");
        let takes = cfg!(any(windows, target_os = "macos")) && !there;
        assert_eq!(finds[0].usable, takes);
        let brought = shell
            .bring_dropped(&[0], Vec::new(), false, &mut |_| ())
            .unwrap();
        if finds[0].usable {
            assert_eq!(brought.games, ["unreal2"]);
        } else {
            assert!(brought.games.is_empty());
            if there {
                return;
            }
            let error = shell.install("unreal2", &mut |_| ()).unwrap_err();
            assert_eq!(error.code, "catalog-has-no-game");
        }
    }

    #[test]
    fn a_disc_is_offered_only_with_a_game_and_read_until_all_are_there() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell(&dir);
        let disc = |label: &str, files: &[(&str, &str)]| {
            let place = dir.path().join(label);
            for (name, text) in files {
                let file = place.join(name);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, text).unwrap();
            }
            Mounted {
                label: label.to_owned(),
                device: "no-such-drive".to_owned(),
                place,
            }
        };
        // No disc, and one that is none of Deck16's business.
        assert!(!shell.note_discs(&[]));
        let photos = disc("HOLIDAYS", &[("beach.jpg", "")]);
        assert!(!shell.note_discs(std::slice::from_ref(&photos)));
        assert_eq!(shell.inserted_disc(), None);

        let list = "Product=UT2003\n[GameGroup]\n\
            File=(Src=System\\UT2003.exe,Size=1,CD=1)\n\
            File=(Src=Maps\\A.ut2,Size=1,CD=2)\n";
        let first = disc(
            "UT2003_CD1",
            &[("System/Manifest.ini", list), ("System/UT2003.exe", "1")],
        );
        let second = disc("UT2003_CD2", &[("autorun.inf", ""), ("Maps/A.ut2", "2")]);
        assert!(shell.note_discs(&[photos, first]));
        let wrong = shell.read_disc("ut3", &mut |_| ()).unwrap_err();
        assert_eq!(wrong.code, "disc-not-read");
        if shell.is_there("ut2003") || cfg!(target_os = "linux") {
            // Nothing is offered for a game that is here already.
            assert_eq!(shell.inserted_disc(), None);
            return;
        }
        let offered = shell.inserted_disc().unwrap();
        assert_eq!((offered.game.as_str(), offered.number), ("ut2003", Some(1)));
        let read = shell.read_disc("ut2003", &mut |_| ()).unwrap();
        assert!(read.brought.is_none());
        assert_eq!(read.next, Some(2));
        // It is still in the drive, but there is nothing more to do with it.
        assert_eq!(shell.inserted_disc(), None);
        assert!(shell.note_discs(&[second]));
        assert_eq!(shell.inserted_disc().unwrap().read, 1);
        let read = shell.read_disc("ut2003", &mut |_| ()).unwrap();
        assert_eq!(read.brought.unwrap().games, ["ut2003"]);
        let kept = shell.own.lock().unwrap().get("ut2003").cloned().unwrap();
        assert_eq!(kept.len(), 2);

        // They stay for another try, and go when nothing needs them.
        assert!(shell.set_aside_in(&|_: &str| None).is_empty());
        shell.drop_discs("ut2003");
        assert!(kept.iter().all(|disc| !disc.exists()));
    }

    #[test]
    fn the_interface_cannot_flood_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let shell = shell(&dir);
        for _ in 0..500 {
            shell.report_problem("again");
        }
        let entries = shell.log.read_last(1000).unwrap();
        assert_eq!(entries.len(), MAX_REPORTED_PROBLEMS as usize);
    }
}
