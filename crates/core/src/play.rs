// SPDX-License-Identifier: GPL-3.0-only

//! Finding games that are already on this machine, and starting them.
//!
//! A copy the user installed some other way is as good as one from Deck16.
//! It is found where the game's own installer puts it and started as it is.
//! The one thing that is ever changed is in [`crate::screen`], and only if
//! the user has made that choice.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs;
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::catalog::{Catalog, Game, InstallLayout};
use crate::platform::{Arch, Os};
use crate::wine;

#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    #[error("{0} is not installed")]
    NotInstalled(String),
    #[error("the data of {0} is missing")]
    NoData(String),
    #[error("the key of {0} is missing")]
    NoKey(String),
    #[error("the games cannot be told a password with these signs")]
    BadPassword,
    #[error("{0} is already running")]
    AlreadyRunning(String),
    #[error("{0} is being built")]
    BeingBuilt(String),
    #[error("{path} cannot be started: {source}")]
    CannotStart {
        path: PathBuf,
        source: std::io::Error,
    },
}

stable_codes! {
    /// Stable identifier of the failure.
    PlayError {
        PlayError::NotInstalled(_) => "game-not-installed",
        PlayError::NoData(_) => "game-data-missing",
        PlayError::NoKey(_) => "key-missing",
        PlayError::BadPassword => "server-password-wrong",
        PlayError::AlreadyRunning(_) => "game-already-running",
        PlayError::BeingBuilt(_) => "game-being-built",
        PlayError::CannotStart { .. } => "game-not-started",
    }
}

/// Reads an environment variable. A parameter, so that tests need no real one.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// The environment of this process.
pub fn environment(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

/// What lets Unreal on Linux read its commands, see `packaging/linux/line.c`.
static LINE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Tells where that is. Left out, the game starts as it is, without them.
pub fn set_line(library: PathBuf) {
    if can_be_preloaded(&library) {
        let _ = LINE.set(library);
    }
}

/// What two of the games on Linux need for a controller, see
/// `packaging/linux/pads.c`.
static PADS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Tells where that is. Left out, those games are for mouse and keyboard.
pub fn set_pads(library: PathBuf) {
    if can_be_preloaded(&library) {
        let _ = PADS.set(library);
    }
}

pub(crate) fn can_be_preloaded(library: &Path) -> bool {
    // The list it goes into is parted by spaces and colons.
    !library.to_string_lossy().contains([' ', ':']) && library.is_file()
}

/// The library a game on Linux is started with, if it needs one.
#[cfg(target_os = "linux")]
fn library_for(game: &str) -> Option<&'static PathBuf> {
    match game {
        "unreal" => LINE.get(),
        "ut99" | "ut2004" => PADS.get(),
        _ => None,
    }
}

/// One more library to load first, before those the user has there.
#[cfg(target_os = "linux")]
fn with_preloaded(library: &Path, others: Option<std::ffi::OsString>) -> std::ffi::OsString {
    let mut all = library.as_os_str().to_owned();
    if let Some(others) = others.filter(|others| !others.is_empty()) {
        all.push(":");
        all.push(others);
    }
    all
}

/// Where a game would be or is, worked out for this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// Holds the program (`/Applications`, the game's directory).
    pub install_dir: PathBuf,
    /// Holds maps, music, sounds and the user's own files.
    pub data_dir: PathBuf,
    pub executable: PathBuf,
    /// The file with the game's own settings, if it is known.
    pub settings: Option<PathBuf>,
}

/// Fills in the placeholders of a path from the catalog. `None` if this
/// machine does not say what one of them is.
fn fill(
    path: &str,
    install_dir: Option<&Path>,
    data_dir: Option<&Path>,
    env: Env,
) -> Option<PathBuf> {
    let absolute = |name: &str| {
        env(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let (start, rest) = match path.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
        Some((name, rest)) => {
            let start = match name {
                "home" => absolute("HOME").or_else(|| absolute("USERPROFILE"))?,
                "xdg_data_home" => absolute("XDG_DATA_HOME")
                    .or_else(|| Some(absolute("HOME")?.join(".local/share")))?,
                "local_app_data" => absolute("LOCALAPPDATA")?,
                "install_dir" => install_dir?.to_owned(),
                "data_dir" => data_dir?.to_owned(),
                _ => return None,
            };
            (start, rest)
        }
        None => (PathBuf::from("/"), path),
    };
    let rest = rest.trim_start_matches('/');
    Some(if rest.is_empty() {
        start
    } else {
        // One kind of slash in a path: it is shown to the user.
        rest.split('/').fold(start, |path, part| path.join(part))
    })
}

/// The desktop of the user, for what they are to find at once.
#[cfg(windows)]
pub fn desktop() -> Option<PathBuf> {
    crate::windows::desktop()
}

/// Every place the catalog allows for a game on this system, best first.
pub fn places(game: &Game, os: Os, arch: Arch, env: Env) -> Vec<Place> {
    let mut places = all_places(game, os, arch, env);
    // For a test as if freshly installed: with a throwaway home, the copies
    // of the machine outside of it stay out of sight and out of reach. It
    // can only take places away, so every build may listen to it.
    if env("DECK16_ONLY_HOME").is_some() {
        if let Some(home) = env("HOME") {
            places.retain(|place| place.install_dir.starts_with(&home));
        }
    }
    places
}

fn all_places(game: &Game, os: Os, arch: Arch, env: Env) -> Vec<Place> {
    let Some(layout) = game.install.get(os).and_then(Option::as_ref) else {
        return Vec::new();
    };
    let Some(found) = game.recommended().and_then(|v| v.build_for(os, arch)) else {
        return Vec::new();
    };
    places_in(layout, &found.build.executable, env)
}

fn places_in(layout: &InstallLayout, executable: &str, env: Env) -> Vec<Place> {
    layout
        .install_dirs
        .iter()
        .filter_map(|directory| {
            let install_dir = fill(directory, None, None, env)?;
            let data_dir = fill(&layout.data_dir, Some(&install_dir), None, env)?;
            let ini_dir = fill(&layout.ini_dir, Some(&install_dir), Some(&data_dir), env);
            Some(Place {
                executable: install_dir.join(executable),
                settings: ini_dir.map(|directory| directory.join(&layout.ini_files.game)),
                data_dir,
                install_dir,
            })
        })
        .collect()
}

/// Games that can be found and started although the catalog does not have
/// them yet. Nothing is ever downloaded or written on the basis of this.
fn places_beyond_the_catalog(game: &str, os: Os, env: Env) -> Vec<Place> {
    match (game, os) {
        ("ut2004", Os::Macos) => ["/Applications", "{home}/Applications"]
            .iter()
            .filter_map(|directory| {
                let install_dir = fill(directory, None, None, env)?;
                let data_dir = fill("{home}/Library/Application Support/UT2004", None, None, env)?;
                Some(Place {
                    executable: install_dir.join("UT2004.app/Contents/MacOS/UT2004"),
                    settings: Some(data_dir.join("System/UT2004.ini")),
                    data_dir,
                    install_dir,
                })
            })
            .collect(),
        (_, Os::Windows | Os::Macos | Os::Linux) => {
            own_program(game).map_or_else(Vec::new, |name| {
                let mut copies = own_copies(name, os, env);
                // The one Deck16 set up itself comes before any other.
                let own = own_place(game, env);
                copies.sort_by_key(|place| Some(&place.install_dir) != own.as_ref());
                copies
            })
        }
        _ => Vec::new(),
    }
}

/// The program of a game that nobody may offer for download.
pub(crate) fn own_program(game: &str) -> Option<&'static str> {
    match game {
        "unreal2" => Some("Unreal2"),
        "ut2003" => Some("UT2003"),
        "ut3" => Some(UT3),
        "ut4" => Some(UT4),
        _ => None,
    }
}

const UT3: &str = "UT3";
const UT4: &str = "UT4";
/// The Pre-Alpha has no program of its own: the engine's is told its name.
const UT4_PROJECT: &str = "UnrealTournament";

/// Where the program of such a game is in its folder. The games of the
/// third and fourth engine keep it elsewhere than the older ones.
pub(crate) fn program_path(program: &str) -> String {
    match program {
        UT3 => "Binaries/UT3.exe".to_owned(),
        UT4 => "Engine/Binaries/Win64/UE4-Win64-Shipping.exe".to_owned(),
        _ => format!("System/{program}.exe"),
    }
}

/// Whether a folder is a copy of the game with this program.
pub(crate) fn is_copy(folder: &Path, program: &str) -> bool {
    // Every game of the fourth engine has a program of that name.
    folder.join(program_path(program)).is_file()
        && (program != UT4 || folder.join(UT4_PROJECT).is_dir())
}

/// Whether such a copy has what it needs besides the program.
pub(crate) fn copy_is_complete(folder: &Path, program: &str) -> bool {
    let some = |folder: PathBuf, ending: &str, least: usize| {
        fs::read_dir(folder).is_ok_and(|files| {
            files
                .flatten()
                .filter(|file| {
                    Path::new(&file.file_name())
                        .extension()
                        .is_some_and(|found| found.eq_ignore_ascii_case(ending))
                })
                .nth(least - 1)
                .is_some()
        })
    };
    match program {
        UT3 => some(folder.join("UTGame/CookedPC/Maps"), "ut3", 5),
        UT4 => some(folder.join(UT4_PROJECT).join("Content/Paks"), "pak", 1),
        _ => maps_in(&folder.join("Maps")),
    }
}

/// What the program of a game has to be told before everything else.
fn first_arguments(game: &str) -> &'static [&'static str] {
    match game {
        "ut4" => &[UT4_PROJECT],
        _ => &[],
    }
}

/// What it has to be told after that. For the Pre-Alpha: that it was not
/// started by Epic's launcher, which is no longer there for it.
fn last_arguments(game: &str) -> &'static [&'static str] {
    match game {
        "ut4" => &[
            "-epicapp=UnrealTournamentDev",
            "-epicenv=Prod",
            "-EpicPortal",
            "-nosplash",
        ],
        "ut3" => &["-nosplash"],
        _ => &[],
    }
}

/// Deck16's own folder for games on Windows.
pub(crate) fn own_games_folder(env: Env) -> Option<PathBuf> {
    fill("{local_app_data}/Deck16/Games", None, None, env)
}

/// Where Deck16 itself puts such a game, beside all others.
pub(crate) fn own_place(game: &str, env: Env) -> Option<PathBuf> {
    let games = if wine::runs(game) {
        wine::drive(game, env)?.join("Games")
    } else {
        fill("{local_app_data}/Deck16/Games", None, None, env)?
    };
    Some(games.join(own_program(game)?))
}

/// Where a game is that nobody may offer for download: on Windows, or on one
/// of the drives Deck16 keeps for such games elsewhere, see [`wine`].
/// Every copy is the user's own, from a disc, GOG or Steam, and each of them
/// names its folder differently. The program tells them apart.
fn own_copies(program: &str, os: Os, env: Env) -> Vec<Place> {
    let executable = |folder: &Path| folder.join(program_path(program));
    // The newer games keep their settings in the user's documents, and are
    // told on the command line how to open.
    let settings = |folder: &Path| {
        (![UT3, UT4].contains(&program))
            .then(|| folder.join("System").join(format!("{program}.ini")))
    };
    #[cfg(windows)]
    let noted = crate::windows::noted_folder(program);
    #[cfg(not(windows))]
    let noted = None;
    let folders = if os == Os::Macos || os == Os::Linux && wine::HERE {
        wine::folders(env)
    } else {
        folders_in_usual_places(env).collect()
    };
    noted
        .into_iter()
        .chain(folders)
        .filter(|folder| is_copy(folder, program))
        .map(|install_dir| Place {
            executable: executable(&install_dir),
            settings: settings(&install_dir),
            data_dir: install_dir.clone(),
            install_dir,
        })
        .collect()
}

/// Every folder in the places where games are usually installed.
fn folders_in_usual_places(env: Env) -> impl Iterator<Item = PathBuf> {
    const STEAM: &str = "steamapps/common";
    let mut parents: Vec<PathBuf> = Vec::new();
    for name in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(programs) = env(name).map(PathBuf::from) {
            parents.push(programs.join("Steam").join(STEAM));
            parents.push(programs.join("GOG Galaxy/Games"));
            parents.push(programs.join("GOG.com"));
            parents.push(programs);
        }
    }
    let system = env("SystemDrive").map_or_else(|| "C:".into(), PathBuf::from);
    let drives = ('D'..='H').map(|letter| PathBuf::from(format!("{letter}:")));
    for drive in std::iter::once(system).chain(drives) {
        let mut root = drive.into_os_string();
        root.push("/");
        let root = PathBuf::from(root);
        parents.push(root.join("SteamLibrary").join(STEAM));
        for folder in ["Steam/steamapps/common", "GOG Games", "Games", "Spiele"] {
            parents.push(root.join(folder));
        }
        parents.push(root);
    }
    parents.extend(fill("{local_app_data}/Deck16/Games", None, None, env));
    parents
        .into_iter()
        .filter_map(|parent| fs::read_dir(parent).ok())
        .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
        // GOG gives each half of Unreal II a folder of its own in there.
        .flat_map(|folder| {
            let halves = ["singleplayer", "multiplayer"].map(|half| folder.join(half));
            std::iter::once(folder).chain(halves)
        })
}

/// Something that belongs to a game and can be started by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Extra {
    /// Unreal's second campaign, "Return to Na Pali".
    NaPali,
    /// The multiplayer part of Unreal II, a program of its own.
    Xmp,
}

/// What goes to the servers on the list of a game, if that is not the game
/// itself: Unreal II is played alone, and all its servers are of XMP.
pub fn visits_with(game: &str) -> Option<Extra> {
    (game == "unreal2").then_some(Extra::Xmp)
}

const XMP_PROGRAM: &str = "U2XMP";
/// The map the second campaign begins with. It only comes with Unreal Gold.
const NA_PALI: &str = "Intro1";

/// Unreal II XMP: in a folder of its own, or in the one of the main game.
fn xmp(unreal2: &Place, os: Os, env: Env) -> Option<Place> {
    let within = |folder: &Path| {
        let executable = folder.join("System").join(format!("{XMP_PROGRAM}.exe"));
        executable.is_file().then(|| Place {
            settings: Some(folder.join("System").join(format!("{XMP_PROGRAM}.ini"))),
            data_dir: folder.to_owned(),
            install_dir: folder.to_owned(),
            executable,
        })
    };
    let main = &unreal2.install_dir;
    let below = fs::read_dir(main).into_iter().flatten().flatten();
    std::iter::once(main.clone())
        .chain(below.map(|entry| entry.path()))
        .find_map(|folder| within(&folder))
        .or_else(|| own_copies(XMP_PROGRAM, os, env).into_iter().next())
}

fn has_na_pali(place: &Place) -> bool {
    [&place.data_dir, &place.install_dir].iter().any(|folder| {
        ["Maps/UPak", "Maps"]
            .iter()
            .any(|maps| folder.join(maps).join(format!("{NA_PALI}.unr")).is_file())
    })
}

impl Installed {
    /// The same game, set up to start something that belongs to it, and the
    /// arguments for that.
    pub fn with_extra(mut self, extra: Extra) -> Result<(Self, Vec<String>), PlayError> {
        if !self.extras.contains(&extra) {
            return Err(PlayError::NotInstalled(self.game));
        }
        match extra {
            Extra::NaPali => Ok((self, vec![format!("{NA_PALI}?Difficulty=1")])),
            Extra::Xmp => {
                let Some(place) = xmp(&self.place, Os::current(), &environment) else {
                    return Err(PlayError::NotInstalled(self.game));
                };
                self.version = None;
                self.complete = true;
                self.running = is_running(&place.executable);
                self.place = place;
                Ok((self, Vec::new()))
            }
        }
    }
}

/// A game on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Installed {
    pub game: String,
    /// The version the program gives itself, where that can be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// False if the program is there but not the maps.
    pub complete: bool,
    /// The game is open right now, whoever started it.
    pub running: bool,
    /// The game asks for a key at its start and has none yet.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub needs_key: bool,
    /// Its key can be typed in Deck16, also another one than before.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub takes_key: bool,
    /// What else can be started here that belongs to the game.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extras: Vec<Extra>,
    /// A newer patch that the user brought.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tried: Option<crate::patch_trial::TriedPatch>,
    #[serde(skip)]
    pub place: Place,
}

/// Looks for a game on this machine. Changes nothing.
pub fn find(catalog: &Catalog, game: &str) -> Option<Installed> {
    let mut installed = find_on(catalog, game, Os::current(), Arch::current(), &environment)?;
    installed.needs_key = crate::cdkey::missing(game, &installed.place);
    installed.takes_key = crate::cdkey::takes(game);
    Some(installed)
}

/// Every known game found on this machine.
pub fn find_all(catalog: &Catalog) -> Vec<Installed> {
    let mut games: Vec<&str> = catalog.games.iter().map(|game| game.id.as_str()).collect();
    for game in ["ut2004", "unreal2", "ut2003", "ut3", "ut4"] {
        if !games.contains(&game) {
            games.push(game);
        }
    }
    games
        .into_iter()
        .filter_map(|game| find(catalog, game))
        .collect()
}

/// Where a game can be on this machine, whether it is there or not.
pub(crate) fn every_place(catalog: &Catalog, game: &str) -> Vec<Place> {
    candidates(catalog, game, Os::current(), Arch::current(), &environment)
}

fn candidates(catalog: &Catalog, game: &str, os: Os, arch: Arch, env: Env) -> Vec<Place> {
    let known = catalog
        .game(game)
        .map(|game| places(game, os, arch, env))
        .unwrap_or_default();
    match known.is_empty() {
        true => places_beyond_the_catalog(game, os, env),
        false => known,
    }
}

fn find_on(catalog: &Catalog, game: &str, os: Os, arch: Arch, env: Env) -> Option<Installed> {
    let mut there: Vec<Place> = candidates(catalog, game, os, arch, env)
        .into_iter()
        .filter(|place| place.executable.is_file())
        .collect();
    if shared_with_other_accounts(game, os) {
        // Without the data of this account it is another account's game, or
        // a program somebody put there alone. Neither is installed here.
        there.retain(has_maps);
        there = own_first(there, |place| is_this_accounts(&place.executable, env));
    }
    let mut place = there.into_iter().next()?;
    if let Some(program) = crate::patch_trial::program(game, &place) {
        place.executable = program;
    }
    let mut extras = Vec::new();
    let mut running = is_running(&place.executable);
    if game == "unreal" && has_na_pali(&place) {
        extras.push(Extra::NaPali);
    }
    if game == "unreal2" {
        if let Some(xmp) = xmp(&place, os, env) {
            extras.push(Extra::Xmp);
            running |= is_running(&xmp.executable);
        }
    }
    Some(Installed {
        game: game.to_owned(),
        version: app_version(&place.executable),
        complete: match own_program(game) {
            Some(program @ (UT3 | UT4)) => copy_is_complete(&place.install_dir, program),
            _ => has_maps(&place),
        },
        running,
        needs_key: false,
        takes_key: false,
        tried: None,
        extras,
        place,
    })
}

/// Whether the program of a game lies where every account of the machine
/// sees it, and its data in the account's own folders. So it is with the
/// programs for the Mac, which go to `/Applications`.
pub(crate) fn shared_with_other_accounts(game: &str, os: Os) -> bool {
    os == Os::Macos && own_program(game).is_none()
}

/// The places with the account's own program before those with another
/// account's, otherwise in the order they came in.
fn own_first(mut places: Vec<Place>, own: impl Fn(&Place) -> bool) -> Vec<Place> {
    places.sort_by_key(|place| !own(place));
    places
}

/// Whether a file belongs to the account whose home directory this is.
#[cfg(unix)]
fn is_this_accounts(file: &Path, env: Env) -> bool {
    use std::os::unix::fs::MetadataExt;
    let owner = |path: &Path| fs::metadata(path).ok().map(|there| there.uid());
    let home = env("HOME").map(PathBuf::from);
    match (owner(file), home.as_deref().and_then(owner)) {
        (Some(files), Some(homes)) => files == homes,
        // Nothing to tell them apart by: the order stays as it is.
        _ => true,
    }
}

#[cfg(not(unix))]
fn is_this_accounts(_file: &Path, _env: Env) -> bool {
    true
}

/// Whether the place has the maps, which only come with the game's data.
pub(crate) fn has_maps(place: &Place) -> bool {
    let beside = place.executable.parent().map(Path::to_owned);
    [
        Some(place.data_dir.clone()),
        Some(place.install_dir.clone()),
        beside,
    ]
    .into_iter()
    .flatten()
    .any(|directory| maps_in(&directory.join("Maps")))
}

/// Whether a folder has more than a few maps.
pub(crate) fn maps_in(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|maps| {
        maps.flatten()
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                [".unr", ".ut2", ".un2"]
                    .iter()
                    .any(|ending| name.ends_with(ending))
            })
            .nth(4)
            .is_some()
    })
}

/// The version from a macOS app's `Info.plist`.
fn app_version(executable: &Path) -> Option<String> {
    let contents = executable.parent()?.parent()?;
    let text = fs::read_to_string(contents.join("Info.plist")).ok()?;
    let after = text.split("<key>CFBundleShortVersionString</key>").nth(1)?;
    let value = after.split("<string>").nth(1)?.split("</string>").next()?;
    (!value.is_empty() && value.len() <= 20).then(|| value.to_owned())
}

/// How to go to a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visitor {
    pub server: SocketAddrV4,
    /// Only watch. Takes no place from the players.
    pub watch: bool,
    /// For a server that asks for one.
    pub password: Option<Password>,
}

/// The password of a server, as the user typed it. It is written down
/// nowhere, also not in the log.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Password(String);

impl Password {
    pub fn new(password: impl Into<String>) -> Self {
        Password(password.into())
    }

    /// Whether the games can be told it. They end an option at some signs,
    /// and take the whole address for wrong if one of others is in it. They
    /// also look for switches of their own, `-word` and `word=`, anywhere in
    /// what they are started with, so neither may be in here.
    pub fn fits(&self) -> bool {
        self.0.len() <= 60
            && self
                .0
                .bytes()
                .all(|b| b.is_ascii_graphic() && !br#"?#/:\"=-"#.contains(&b))
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, to: &mut std::fmt::Formatter) -> std::fmt::Result {
        to.write_str("Password")
    }
}

/// The address as the games read it from the command line.
fn address(game: &str, visitor: &Visitor) -> String {
    let Visitor {
        server,
        watch,
        password,
    } = visitor;
    let mut address = match (watch, game) {
        (false, _) => server.to_string(),
        (true, "ut99") => format!("{server}?OverrideClass=Botpack.CHSpectator"),
        (true, "unreal") => format!("{server}?OverrideClass=UnrealShare.UnrealSpectator"),
        // This one compares with the word and takes a "1" for a player.
        (true, "ut2003") => format!("{server}?SpectatorOnly=true"),
        (true, _) => format!("{server}?SpectatorOnly=1"),
    };
    if let Some(Password(word)) = password.as_ref().filter(|password| !password.0.is_empty()) {
        address += &format!("?Password={word}");
    }
    address
}

/// Whether a program with this name is running. Where that cannot be found
/// out, the answer is no.
#[cfg(not(windows))]
pub(crate) fn is_running(executable: &Path) -> bool {
    let Some(name) = executable.file_name() else {
        return false;
    };
    // Some builds of Wine call every program `wine`.
    if wine::needed(executable) {
        return wine::running(&name.to_string_lossy());
    }
    // Linux keeps only the first letters of a name, and finds nothing by more.
    let name = match (cfg!(target_os = "linux"), name.to_str()) {
        (true, Some(name)) => std::ffi::OsStr::new(name.get(..15).unwrap_or(name)),
        _ => name,
    };
    Command::new("/usr/bin/pgrep")
        // Windows does not care how a name is written, and so does Wine.
        .args(["-i", "-x"])
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(windows)]
pub(crate) fn is_running(executable: &Path) -> bool {
    executable
        .file_name()
        .is_some_and(crate::windows::is_running)
}

/// Starts a game, and takes it to a server if there is one. The game goes on
/// when Deck16 is closed; waiting for its end is up to the caller. `more` are
/// further arguments, such as those of [`crate::style::prepare`].
pub fn start(
    installed: &Installed,
    visitor: Option<Visitor>,
    more: &[String],
) -> Result<Child, PlayError> {
    let Installed { game, place, .. } = installed;
    if !installed.complete {
        return Err(PlayError::NoData(game.clone()));
    }
    if is_running(&place.executable) {
        return Err(PlayError::AlreadyRunning(game.clone()));
    }
    if installed.needs_key {
        return Err(PlayError::NoKey(game.clone()));
    }
    let password = visitor
        .as_ref()
        .and_then(|visitor| visitor.password.as_ref());
    if password.is_some_and(|password| !password.fits()) {
        return Err(PlayError::BadPassword);
    }
    forget_a_bad_end(place);
    wine::lay_beside(&place.executable);
    let mut command = wine::needed(&place.executable)
        .then(|| wine::command(&place.executable))
        .flatten()
        .unwrap_or_else(|| {
            let mut command = Command::new(&place.executable);
            wine::count_pictures(&mut command);
            command
        });
    if cfg!(windows) && !crate::card::is_modest() {
        // Read by our library beside Unreal II (packaging/wine/cover.c): its
        // world is drawn in every point of the screen, its words stay large.
        command.env("DECK16_SHARP", "1");
    }
    if let Some(directory) = place.executable.parent() {
        command.current_dir(directory);
    }
    #[cfg(target_os = "linux")]
    by_way_of_x11(&mut command);
    command.envs(crate::classic::environment(game));
    // A measurement brings a library of its own, and is played by nobody.
    #[cfg(target_os = "linux")]
    let measured = crate::measure::environment();
    command.envs(crate::early_pads::environment(&place.executable));
    #[cfg(target_os = "linux")]
    {
        let first = match &measured {
            Some([(_, library), wish]) => {
                command.env(wish.0, &wish.1);
                Some(Path::new(library))
            }
            None => library_for(game).map(PathBuf::as_path),
        };
        if let Some(library) = first {
            let all = with_preloaded(library, environment("LD_PRELOAD"));
            command.env("LD_PRELOAD", all);
        }
    }
    command.args(first_arguments(game));
    let to_server = visitor.is_some();
    if let Some(visitor) = visitor {
        let mut address = address(game, &visitor);
        let folders = crate::online::settings_folders(game, place);
        if let Some(name) = crate::profile::last_player(&folders).filter(|_| game == "ut3") {
            address += &format!("?Name={name}");
        }
        command.arg(address);
    }
    command.args(more).args(last_arguments(game));
    if game == "ut3" && (to_server || more.iter().any(|one| !one.starts_with('-'))) {
        // Straight onto the map or the server, past the films of those who made the game.
        command.arg("-nomoviestartup");
    }
    if game == "ut3" && cfg!(target_os = "macos") {
        command.args(without_questions(&place.executable, more));
    }
    if game == "ut4" && !to_server {
        // Straight to the menu instead of the window that asks for a
        // password. That window came also for somebody who had asked it to
        // keep them signed in. Its "Sign In" in the menu goes online.
        // Whoever asked for that is signed in at once without this, and
        // never with it. On a Mac what was refused once is not tried again.
        // A map of one's own needs nobody.
        let to_map = more.iter().any(|one| !one.starts_with('-'));
        let signs_in = if cfg!(target_os = "macos") {
            crate::ut4_sign_in::tries(place, to_map)
        } else {
            !to_map && crate::ut4_sign_in::is_remembered(place)
        };
        if !signs_in {
            command.arg("-playoffline");
        }
    }
    if game == "ut4" {
        // A mod that asks for a file this last version of the game does not
        // have, as NetcodePlus does, opens a window of warnings in front of
        // it, and the game waits until somebody has read them. Told that
        // nobody is there to answer, it writes them into its log alone.
        command.arg("-unattended");
    }
    if game == "ut4" && !cfg!(windows) {
        // Asked for its own address, the game looks up the name of the
        // machine, once for every server it pings. Under Wine on a Mac that
        // name is not found, five seconds each time, and the game stands
        // still meanwhile. Told the address, it does not look.
        command.arg("-multihome=0.0.0.0");
    }
    if game == "unreal" && !cfg!(windows) {
        // The first game does the same in its list of servers: for every
        // server it asks, it first looks up the name of its own machine. On
        // a Mac whose name no server knows that fails after five seconds
        // each time, and with some hundred servers the game stands still
        // until it is closed. Without the name it listens on every address
        // anyway, so it is told that address and does not look.
        command.arg("-multihome=0.0.0.0");
    }
    launch(command)
}

/// The older games lay a file beside their settings while they run, empty or,
/// since patch 469f, with the number of their process in it. If one ended
/// badly, or was closed from outside, the file is still there, and the next
/// start opens a window "Recovery Mode" instead of the game. Only for a game
/// that does not run.
fn forget_a_bad_end(place: &Place) {
    const FILE: &str = "Running.ini";
    if let Some(file) = place
        .settings
        .as_ref()
        .map(|file| file.with_file_name(FILE))
    {
        // Two bytes for a letter, or one, with a mark before them or without.
        let of_the_game = |text: Vec<u8>| {
            let mark = [0xFF, 0xFE, 0];
            let mut text = text.iter().filter(|byte| !mark.contains(byte));
            text.all(|byte| byte.is_ascii_digit() || byte.is_ascii_whitespace())
        };
        let short = fs::metadata(&file).is_ok_and(|file| file.is_file() && file.len() <= 32);
        if short && fs::read(&file).is_ok_and(of_the_game) {
            let _ = fs::remove_file(file);
        }
    }
}

/// UT3 asks the graphics card for hundreds of things in each picture whether
/// they can be seen at all, and leaves out what cannot. Through Wine on a
/// Mac the asking costs more than drawing them would. There is no setting
/// for it, only a command, which a file beside the program gives at the
/// start. Only in a Windows folder of Deck16's own.
///
/// The game runs one such file, the first it is given. Where it is given
/// one already, for a recording, the command goes into that one, in front.
fn without_questions(program: &Path, more: &[String]) -> Option<String> {
    const FILE: &str = "deck16-start.txt";
    const COMMAND: &str = "toggleocclusion\r\n";
    wine::prefix(program)?;
    if let Some(given) = more.iter().find_map(|one| one.strip_prefix("-exec=")) {
        let file = program.with_file_name(given);
        let others = fs::read_to_string(&file).ok()?;
        fs::write(file, format!("{COMMAND}{others}")).ok()?;
        return None;
    }
    fs::write(program.with_file_name(FILE), COMMAND).ok()?;
    Some(format!("-exec={FILE}"))
}

/// Whether this can be the name of a map. The games read options out of what
/// follows a question mark, and switches out of what begins with a dash.
pub(crate) fn is_map_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with(['-', '/', '.'])
        && !name
            .chars()
            .any(|c| c.is_control() || "?#=/\\\":,".contains(c))
}

/// Lets a program open by way of X11 also on a Wayland desktop: there a game
/// counts in the pixels of the screen, and Deck16 hears the keys that leave it
/// and finds its window for the way back into it.
#[cfg(target_os = "linux")]
pub(crate) fn by_way_of_x11(command: &mut Command) {
    if environment("DISPLAY").is_none_or(|display| display.is_empty()) {
        return;
    }
    // Both names, for the second and the third version of the library.
    for name in ["SDL_VIDEODRIVER", "SDL_VIDEO_DRIVER"] {
        command.env(name, "x11");
    }
    command.env("QT_QPA_PLATFORM", "xcb");
}

/// Starts a program that goes on when Deck16 is closed.
pub(crate) fn launch(mut command: Command) -> Result<Child, PlayError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    crate::windows::draw_with_the_stronger_card(Path::new(command.get_program()));
    #[cfg(target_os = "linux")]
    for (name, value) in crate::card::the_stronger() {
        // What the user has chosen for all programs counts.
        if environment(name).is_none() {
            command.env(name, value);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group: closing a terminal or Deck16 does not end the game.
        command.process_group(0);
    }
    command.spawn().map_err(|source| PlayError::CannotStart {
        path: command.get_program().into(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::CatalogStore;

    fn catalog() -> Catalog {
        let dir = tempfile::tempdir().unwrap();
        CatalogStore::new(dir.path())
            .look(crate::catalog::bundled_catalog())
            .unwrap()
            .verified
            .catalog
    }

    fn env_with(home: &Path) -> impl Fn(&str) -> Option<OsString> {
        let home = home.to_owned();
        move |name| (name == "HOME").then(|| home.clone().into_os_string())
    }

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    const MAC: (Os, Arch) = (Os::Macos, Arch::Arm64);

    // With paths as they are on a Mac and on Linux.
    #[cfg(unix)]
    #[test]
    fn a_game_that_ended_badly_starts_like_any_other() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place {
            install_dir: dir.path().to_owned(),
            data_dir: dir.path().to_owned(),
            executable: dir.path().join("Unreal.exe"),
            settings: Some(dir.path().join("Unreal.ini")),
        };
        let left = dir.path().join("Running.ini");
        forget_a_bad_end(&place);
        fs::write(&left, "").unwrap();
        forget_a_bad_end(&place);
        assert!(!left.exists());
        for number in [&b"23185"[..], b"\xFF\xFE2\x003\x00\r\x00\n\x00"] {
            fs::write(&left, number).unwrap();
            forget_a_bad_end(&place);
            assert!(!left.exists());
        }
        // Not what the game left there.
        fs::write(&left, "[Mine]").unwrap();
        forget_a_bad_end(&place);
        assert!(left.exists());
    }

    // Its folders are those of a Mac or of Linux.
    #[cfg(unix)]
    #[test]
    fn placeholders_are_filled_or_refused() {
        let env = env_with(Path::new("/home/xan"));
        let fill = |path: &str| {
            fill(
                path,
                Some(Path::new("/games/ut")),
                Some(Path::new("/d")),
                &env,
            )
        };
        assert_eq!(fill("{home}/x/y"), Some("/home/xan/x/y".into()));
        assert_eq!(
            fill("{xdg_data_home}/x"),
            Some("/home/xan/.local/share/x".into())
        );
        assert_eq!(fill("{install_dir}"), Some("/games/ut".into()));
        assert_eq!(fill("{data_dir}/System"), Some("/d/System".into()));
        assert_eq!(fill("/Applications"), Some("/Applications".into()));
        assert_eq!(fill("{local_app_data}/x"), None);
        assert_eq!(fill("{something}/x"), None);
    }

    #[test]
    fn a_program_without_this_accounts_data_is_not_installed_here() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().to_owned();
        // The programs of the machine running this test stay out of it.
        let env = move |name: &str| match name {
            "HOME" | "DECK16_ONLY_HOME" => Some(folder.clone().into_os_string()),
            _ => None,
        };
        let catalog = catalog();
        let find = || find_on(&catalog, "ut99", MAC.0, MAC.1, &env);
        let place = places(catalog.game("ut99").unwrap(), MAC.0, MAC.1, &env).remove(0);
        assert!(place.executable.starts_with(home.path()));
        assert_eq!(find(), None);
        // As another account of the Mac leaves it for this one: the program
        // for all, and none of its data here.
        put(&place.executable, "program");
        assert_eq!(find(), None);
        for map in ["a.unr", "b.unr", "c.unr", "d.unr", "e.unr"] {
            put(&place.data_dir.join("Maps").join(map), "");
        }
        let found = find().unwrap();
        assert!(found.complete);
        assert_eq!(found.place, place);
        // The games Deck16 keeps in folders of its own are told as before.
        assert!(!shared_with_other_accounts("ut2003", MAC.0));
        assert!(!shared_with_other_accounts("ut99", Os::Windows));
    }

    #[test]
    fn the_accounts_own_program_comes_before_another_accounts() {
        let place = |folder: &str| Place {
            install_dir: PathBuf::from(folder),
            data_dir: PathBuf::from("/data"),
            executable: Path::new(folder).join("Game.app/Contents/MacOS/Game"),
            settings: None,
        };
        let both = || vec![place("/Applications"), place("/Users/xan/Applications")];
        let folders = |places: Vec<Place>| -> Vec<PathBuf> {
            places.into_iter().map(|place| place.install_dir).collect()
        };
        let mine = |place: &Place| place.install_dir.starts_with("/Users/xan");
        assert_eq!(
            folders(own_first(both(), mine)),
            [
                Path::new("/Users/xan/Applications"),
                Path::new("/Applications")
            ]
        );
        // Both this account's, or nothing to tell by: the order stays.
        assert_eq!(folders(own_first(both(), |_| true)), folders(both()));
        assert_eq!(folders(own_first(both(), |_| false)), folders(both()));
    }

    #[test]
    fn a_copy_in_the_home_directory_is_found_with_its_version() {
        let home = tempfile::tempdir().unwrap();
        let env = env_with(home.path());
        let catalog = catalog();
        // /Applications of the machine running this test may have a copy.
        let places: Vec<Place> = places(catalog.game("ut99").unwrap(), MAC.0, MAC.1, &env);
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].install_dir, Path::new("/Applications"));
        let place = &places[1];
        assert!(place.executable.starts_with(home.path()));
        assert_eq!(app_version(&place.executable), None);
        put(&place.executable, "program");
        put(
            &place
                .install_dir
                .join("UnrealTournament.app/Contents/Info.plist"),
            "<dict><key>CFBundleShortVersionString</key>\n\t<string>469e</string></dict>",
        );
        assert_eq!(app_version(&place.executable).as_deref(), Some("469e"));
        assert!(!has_maps(place));
        for map in ["a.unr", "b.unr", "c.unr", "d.UNR", "e.unr"] {
            put(&place.data_dir.join("Maps").join(map), "");
        }
        assert!(has_maps(place));
    }

    #[test]
    fn only_the_name_of_a_map_passes_as_one() {
        for name in [
            "DM-Deck16][",
            "CTF-Face",
            "DM-(XiS)Deck16Remix",
            "dm_x'2 final",
        ] {
            assert!(is_map_name(name), "{name}");
        }
        for name in [
            "",
            "-log",
            "a?Game=x",
            "a/b",
            "..\\x",
            "127.0.0.1:7777",
            "a=b",
        ] {
            assert!(!is_map_name(name), "{name}");
        }
    }

    #[test]
    fn own_copies_are_found_under_any_name() {
        let disk = tempfile::tempdir().unwrap();
        let root = disk.path().to_owned();
        let env = move |name: &str| match name {
            "ProgramFiles(x86)" => Some(root.join("Programs").into_os_string()),
            "SystemDrive" => Some(root.clone().into_os_string()),
            _ => None,
        };
        let look = |game| find_on(&catalog(), game, Os::Windows, Arch::X86_64, &env);
        let find = || look("unreal2");
        assert_eq!(find(), None);
        let folder = disk
            .path()
            .join("Programs/Steam/steamapps/common/Unreal 2 The Awakening");
        put(&folder.join("System/Unreal2.exe"), "program");
        assert!(!find().unwrap().complete);
        for map in ["a.un2", "b.un2", "c.un2", "d.un2", "e.UN2"] {
            put(&folder.join("Maps").join(map), "");
        }
        let found = find().unwrap();
        assert!(found.complete);
        assert_eq!(found.place.install_dir, folder);

        // The multiplayer part in the folder of the game.
        assert_eq!(found.extras, []);
        assert!(found.with_extra(Extra::Xmp).is_err());
        put(&folder.join("XMP/System/U2XMP.exe"), "program");
        assert_eq!(find().unwrap().extras, [Extra::Xmp]);
        let place = xmp(&find().unwrap().place, Os::Windows, &env).unwrap();
        assert_eq!(place.install_dir, folder.join("XMP"));

        // GOG puts both halves of the game beside each other.
        fs::remove_dir_all(&folder).unwrap();
        let folder = disk.path().join("GOG Games/Unreal 2 - The Awakening");
        put(&folder.join("singleplayer/System/Unreal2.exe"), "program");
        put(&folder.join("multiplayer/System/U2XMP.exe"), "program");
        let found = find().unwrap();
        assert_eq!(found.place.install_dir, folder.join("singleplayer"));
        assert_eq!(found.extras, [Extra::Xmp]);

        // The one is not taken for the other.
        assert_eq!(look("ut2003"), None);
        let folder = disk.path().join("UT2003");
        put(&folder.join("System/UT2003.exe"), "program");
        assert_eq!(look("ut2003").unwrap().place.install_dir, folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_copy_deck16_set_up_comes_first() {
        let home = tempfile::tempdir().unwrap();
        let env = env_with(home.path());
        let own = own_place("ut3", &env).unwrap();
        let drives = own.ancestors().nth(4).unwrap().to_owned();
        for other in ["a-copy", "ut3-old", "zz"] {
            let folder = drives.join(other).join("drive_c/Games/UT3");
            put(&folder.join(program_path("UT3")), "program");
        }
        put(&own.join(program_path("UT3")), "program");
        let found = find_on(&catalog(), "ut3", Os::Macos, Arch::Arm64, &env).unwrap();
        assert_eq!(found.place.install_dir, own);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_third_game_is_given_one_file_with_all_it_is_to_run() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir
            .path()
            .join("windows/ut3/drive_c/Games/UT3/Binaries/UT3.exe");
        put(&program, "program");
        // Alone, the command has a file of its own.
        assert_eq!(
            without_questions(&program, &[]),
            Some("-exec=deck16-start.txt".to_owned())
        );
        let own = program.with_file_name("deck16-start.txt");
        assert_eq!(fs::read_to_string(own).unwrap(), "toggleocclusion\r\n");
        // Given a file for a recording, the game would not read a second:
        // the command goes into that one.
        let given = program.with_file_name("deck16-demo.txt");
        fs::write(&given, "demoplay cup\r\n").unwrap();
        let more = ["-exec=deck16-demo.txt", "-nomoviestartup"].map(str::to_owned);
        assert_eq!(without_questions(&program, &more), None);
        assert_eq!(
            fs::read_to_string(given).unwrap(),
            "toggleocclusion\r\ndemoplay cup\r\n"
        );
        // Not outside a Windows folder of Deck16's own.
        let elsewhere = dir.path().join("UT3/Binaries/UT3.exe");
        put(&elsewhere, "program");
        assert_eq!(without_questions(&elsewhere, &[]), None);
    }

    #[test]
    fn nothing_is_found_where_nothing_is() {
        let home = tempfile::tempdir().unwrap();
        let env = env_with(home.path());
        for game in ["ut99", "ut2004", "unreal", "nonsense"] {
            assert_eq!(
                find_on(&catalog(), game, Os::Linux, Arch::X86_64, &env),
                None
            );
        }
    }

    #[test]
    fn a_server_becomes_the_first_argument() {
        let server = "82.39.133.159:7777".parse().unwrap();
        let play = Visitor {
            server,
            watch: false,
            password: None,
        };
        let watch = Visitor {
            server,
            watch: true,
            password: None,
        };
        assert_eq!(address("ut99", &play), "82.39.133.159:7777");
        assert_eq!(
            address("ut2004", &watch),
            "82.39.133.159:7777?SpectatorOnly=1"
        );
        assert_eq!(
            address("ut2003", &watch),
            "82.39.133.159:7777?SpectatorOnly=true"
        );
        assert!(address("ut99", &watch).contains("CHSpectator"));
        let with = |word: &str| Visitor {
            password: Some(Password::new(word)),
            ..watch.clone()
        };
        assert_eq!(
            address("ut2004", &with("fun.4_U!")),
            "82.39.133.159:7777?SpectatorOnly=1?Password=fun.4_U!"
        );
        assert_eq!(address("ut2004", &with("")), address("ut2004", &watch));
    }

    #[test]
    fn a_password_brings_nothing_else_along() {
        for word in ["", "geheim", "100%", "A1!$&'()*+,.;<>@[]^_`{|}~"] {
            assert!(Password::new(word).fits(), "{word}");
        }
        for word in [
            "a b",
            "a?listen",
            "a#b",
            "a/b",
            "a:b",
            "a\\b",
            "a\"b",
            "a\tb",
            "a\nb",
            "ä",
            "x,LOG=Engine.u",
            "x-nohomedir",
        ] {
            assert!(!Password::new(word).fits(), "{word}");
        }
        assert!(!Password::new("a".repeat(61)).fits());
        assert_eq!(format!("{:?}", Password::new("geheim")), "Password");
    }

    #[cfg(unix)]
    #[test]
    fn a_game_is_started_in_its_own_directory() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("System/deck16-test-game");
        put(
            &executable,
            "#!/bin/sh\necho \"$1 $(basename \"$PWD\")\" > ../said\n",
        );
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        let mut installed = Installed {
            game: "ut2004".into(),
            version: None,
            complete: false,
            running: false,
            needs_key: false,
            takes_key: false,
            tried: None,
            extras: Vec::new(),
            place: Place {
                install_dir: dir.path().into(),
                data_dir: dir.path().into(),
                executable,
                settings: None,
            },
        };
        assert_eq!(
            start(&installed, None, &[]).unwrap_err().code(),
            "game-data-missing"
        );
        installed.complete = true;
        let visitor = Visitor {
            server: "1.2.3.4:5".parse().unwrap(),
            watch: false,
            password: None,
        };
        start(&installed, Some(visitor), &[])
            .unwrap()
            .wait()
            .unwrap();
        let said = fs::read_to_string(dir.path().join("said")).unwrap();
        assert_eq!(said, "1.2.3.4:5 System\n");
        installed.place.executable = dir.path().join("missing");
        assert_eq!(
            start(&installed, None, &[]).unwrap_err().code(),
            "game-not-started"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_first_game_does_not_look_up_its_own_name() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("System/deck16-test-game");
        put(&executable, "#!/bin/sh\necho \"$@\" > ../said\n");
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        let mut installed = Installed {
            game: "unreal".into(),
            version: None,
            complete: true,
            running: false,
            needs_key: false,
            takes_key: false,
            tried: None,
            extras: Vec::new(),
            place: Place {
                install_dir: dir.path().into(),
                data_dir: dir.path().into(),
                executable,
                settings: None,
            },
        };
        let said = dir.path().join("said");
        start(&installed, None, &["-log".into()])
            .unwrap()
            .wait()
            .unwrap();
        assert_eq!(
            fs::read_to_string(&said).unwrap(),
            "-log -multihome=0.0.0.0\n"
        );
        installed.game = "ut2004".into();
        start(&installed, None, &["-log".into()])
            .unwrap()
            .wait()
            .unwrap();
        assert_eq!(fs::read_to_string(&said).unwrap(), "-log\n");
    }
}
