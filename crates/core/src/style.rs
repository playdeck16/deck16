// SPDX-License-Identifier: GPL-3.0-only

//! The two ways to play a game: as it came, or with everything that has
//! become possible since.
//!
//! "Original" starts the game with its own settings files. "Remastered" has
//! a second pair beside them, made from the first when it is needed for the
//! first time, and tells the game to use that one. So neither can spoil the
//! other, and a game without Deck16 is the same as ever.
//!
//! What the user chose in Deck16 is written into the second pair before each
//! start. Everything else in there belongs to the game: keys, volume and
//! whatever is changed in its own menus.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::platform::Os;
use crate::play::Place;
use crate::screen::{self, value_of, with_value, Screen};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    #[default]
    Original,
    Remastered,
}

impl std::str::FromStr for Style {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        match text {
            "original" => Ok(Self::Original),
            "remastered" => Ok(Self::Remastered),
            _ => Err(()),
        }
    }
}

/// What draws the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    Metal,
    Direct3d11,
    Direct3d9,
    Vulkan,
    Opengl,
}

/// How much of what a game can show it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effects {
    /// As in the game's own settings.
    #[default]
    Standard,
    /// Every detail and every effect the game has.
    Full,
    /// As those play who play to win: nothing that hides an opponent or
    /// moves the view by itself, and net and mouse as the servers of today
    /// expect them.
    Clear,
}

impl Effects {
    fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Full => "full",
            Self::Clear => "clear",
        }
    }
}

/// The choices for "Remastered", for one game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    /// See more at the sides on a wide screen, not a stretched picture.
    pub widescreen: bool,
    pub hd_textures: bool,
    /// `None`: the best one for this system.
    pub renderer: Option<Renderer>,
    /// Pictures per second at most. `None`: as many as possible.
    pub frame_limit: Option<u16>,
    pub vsync: bool,
    /// The mouse as it is, without the system's acceleration.
    pub raw_mouse: bool,
    /// Ask servers for as much data as today's connections carry.
    pub fast_net: bool,
    /// Sound made for headphones. `None`: the game finds out.
    pub headphones: Option<bool>,
    pub music: bool,
    /// Enlarge menus, HUD and crosshair on fine screens.
    pub large_hud: bool,
    pub effects: Effects,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            widescreen: true,
            hd_textures: false,
            renderer: None,
            frame_limit: Some(240),
            vsync: false,
            raw_mouse: true,
            fast_net: true,
            headphones: None,
            music: true,
            large_hud: true,
            effects: Effects::Standard,
        }
    }
}

/// Who the user is, the same in every game.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: Option<String>,
    /// 0 red, 1 blue, 2 green, 3 gold.
    pub team: Option<u8>,
}

impl Profile {
    /// The games cut names at 20 characters and split lines at these signs.
    fn safe_name(&self) -> Option<String> {
        let name: String = self
            .name
            .as_deref()?
            .chars()
            .filter(|c| c.is_ascii_graphic() && !"\"\\?,=;[]#".contains(*c) || *c == ' ')
            .take(20)
            .collect();
        // The games have no spaces in names.
        let name = name.trim().replace(' ', "_");
        (!name.is_empty()).then_some(name)
    }
}

/// Everything remembered about the styles, in `styles.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Styles {
    pub profile: Profile,
    /// How each game was started last.
    pub last: BTreeMap<String, Style>,
    pub games: BTreeMap<String, Tuning>,
}

const FILE: &str = "styles.json";

impl Styles {
    /// What is remembered. A file that cannot be read counts as none.
    pub fn load(data_dir: &Path) -> Self {
        fs::read(data_dir.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        // Two that save at the same moment must not share the file they
        // write first: the second found it gone and said the disk was full.
        static NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let number = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        fs::create_dir_all(data_dir)?;
        let name = format!("styles.json.{}-{number}.tmp", std::process::id());
        let temporary = data_dir.join(name);
        let written = fs::write(&temporary, serde_json::to_vec_pretty(self)?)
            .and_then(|()| crate::patient::rename(&temporary, data_dir.join(FILE)));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written
    }

    /// Whether a game is held to the pictures the screen shows without a word
    /// about it: always, but for those who want every picture there is.
    pub fn holds(&self, game: &str, remastered: bool) -> bool {
        !remastered || self.tuning(game).frame_limit.is_some()
    }

    pub fn tuning(&self, game: &str) -> Tuning {
        self.games.get(game).cloned().unwrap_or_default()
    }
}

/// What can be chosen for a game on a system. The interface shows only this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Choices {
    /// Best first.
    pub renderers: &'static [Renderer],
    pub hd_textures: bool,
    pub frame_limit: bool,
    pub headphones: bool,
    pub raw_mouse: bool,
    pub large_hud: bool,
}

/// What "Remastered" can do for a game. `None`: there is only one style.
pub fn choices(game: &str, os: Os) -> Option<Choices> {
    use Renderer::{Direct3d11, Direct3d9, Metal, Opengl, Vulkan};
    let renderers: &[Renderer] = match (game, os) {
        ("ut99" | "unreal", Os::Macos) => &[Metal, Opengl],
        ("ut2004", Os::Macos) => &[Metal, Opengl],
        ("ut99", Os::Windows) => &[Direct3d11, Vulkan, Direct3d9, Opengl],
        ("unreal", Os::Windows) => &[Direct3d9, Opengl],
        ("ut2004", Os::Windows) => &[Direct3d11, Direct3d9, Opengl],
        ("ut99" | "unreal" | "ut2004", Os::Linux) => &[Opengl],
        ("unreal2" | "ut2003", _) => &[],
        _ => return None,
    };
    let patched = matches!(game, "ut99" | "unreal" | "ut2004");
    Some(Choices {
        renderers,
        hd_textures: matches!(game, "ut99" | "unreal"),
        frame_limit: patched,
        headphones: patched,
        // On macOS it needs a permission that has to be given by hand.
        // Nobody has tried it on Linux yet.
        raw_mouse: patched && os == Os::Windows,
        large_hud: patched,
    })
}

/// What draws the picture after `now` did not work: the next one in the list
/// of this system. `None`: there is no other.
fn after(game: &str, os: Os, now: Option<Renderer>) -> Option<Renderer> {
    let all = choices(game, os)?.renderers;
    let now = now.filter(|now| all.contains(now));
    let at = now.map_or(Some(0), |now| all.iter().position(|one| *one == now))?;
    all.get(at + 1).copied()
}

/// After a game fell over right at its start: lets another renderer draw it
/// next time, which is what helps with most cards and drivers. Answers with
/// the one it will be.
pub fn try_another_renderer(
    data_dir: &Path,
    place: &Place,
    game: &str,
    remastered: bool,
) -> Option<Renderer> {
    let os = Os::current();
    if remastered {
        let mut styles = Styles::load(data_dir);
        let mut tuning = styles.tuning(game);
        let next = after(game, os, tuning.renderer)?;
        tuning.renderer = Some(next);
        styles.games.insert(game.to_owned(), tuning);
        return styles.save(data_dir).is_ok().then_some(next);
    }
    let file = place.settings.as_deref()?;
    let (text, encoding) = screen::read(file).ok()?;
    let (text, next) = with_another_renderer(&text, game, os)?;
    screen::write(file, &text, encoding).ok()?;
    Some(next)
}

/// Whether the game wrote down that it fell over while it began, by the log
/// beside its settings: the last thing in there is then what it was doing.
pub fn never_opened(place: &Place) -> bool {
    let log = place
        .settings
        .as_ref()
        .map(|file| file.with_extension("log"));
    log.and_then(|log| screen::read(&log).ok())
        .is_some_and(|(text, _)| fell_at_its_start(&text))
}

fn fell_at_its_start(log: &str) -> bool {
    let last = log.lines().rev().take(12).map(str::trim);
    last.into_iter()
        .any(|line| line == "Critical: InitEngine" || line == "Critical: UGameEngine::Init")
}

/// The same for the settings of the game itself.
fn with_another_renderer(text: &str, game: &str, os: Os) -> Option<(String, Renderer)> {
    let key = match game {
        "ut2004" => "RenderDevice",
        _ => "GameRenderDevice",
    };
    let said = value_of(text, "Engine.Engine", key)?;
    let mut all = choices(game, os)?.renderers.iter().copied();
    let first = all.clone().next();
    let now = all.find(|one| class(game, *one).eq_ignore_ascii_case(said.trim()));
    let next = match now {
        // The patch of Unreal sets the last of the two itself.
        Some(now) => after(game, os, Some(now)).or_else(|| {
            first.filter(|first| os == Os::Windows && game == "unreal" && *first != now)
        })?,
        // One from the days of the game.
        None => first?,
    };
    Some((
        with_added(text, "Engine.Engine", key, class(game, next)),
        next,
    ))
}

/// The class names of the renderers in the settings files.
fn class(game: &str, renderer: Renderer) -> &'static str {
    match (renderer, game) {
        (Renderer::Metal, "ut2004") => "MetalDrv.MetalRenderDevice",
        (Renderer::Metal, _) => "FruCoRe.FruCoReRenderDevice",
        (Renderer::Direct3d11, _) => "D3D11Drv.D3D11RenderDevice",
        (Renderer::Direct3d9, _) => "D3D9Drv.D3D9RenderDevice",
        (Renderer::Vulkan, _) => "VulkanDrv.VulkanRenderDevice",
        (Renderer::Opengl, "ut2004") => "OpenGLDrv.OpenGLRenderDevice",
        (Renderer::Opengl, _) => "XOpenGLDrv.XOpenGLRenderDevice",
    }
}

/// The folder for better textures. The game looks there first and takes its
/// own for all that is missing, so nothing of the game is replaced.
const HD_FOLDER: &str = "TexturesHD";

pub fn hd_folder(place: &Place) -> PathBuf {
    place.data_dir.join(HD_FOLDER)
}

/// Whether better textures are there to be switched on.
pub fn has_hd_textures(place: &Place) -> bool {
    fs::read_dir(hd_folder(place)).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            Path::new(&entry.file_name())
                .extension()
                .is_some_and(|ending| ending.eq_ignore_ascii_case("utx"))
        })
    })
}

/// Which better textures Deck16 has laid, by game. Only these it takes away.
const HD_NOTE: &str = "hd-textures.json";

fn hd_notes(data_dir: &Path) -> BTreeMap<String, BTreeSet<String>> {
    fs::read(data_dir.join(HD_NOTE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn keep_hd_notes(data_dir: &Path, notes: &BTreeMap<String, BTreeSet<String>>) -> io::Result<()> {
    let half = data_dir.join(HD_NOTE).with_extension("half");
    fs::write(&half, serde_json::to_vec_pretty(notes)?)?;
    crate::patient::rename(half, data_dir.join(HD_NOTE))
}

/// Remembers what was laid into the folder for better textures.
pub fn note_hd_textures(data_dir: &Path, game: &str, names: Vec<String>) -> io::Result<()> {
    let mut notes = hd_notes(data_dir);
    notes.entry(game.to_owned()).or_default().extend(names);
    keep_hd_notes(data_dir, &notes)
}

/// The better textures Deck16 has laid and that are still there.
fn own_hd_textures(data_dir: &Path, game: &str, place: &Place) -> Vec<PathBuf> {
    let folder = hd_folder(place);
    let names = hd_notes(data_dir).remove(game).unwrap_or_default();
    // A name only, never a way out of the folder.
    let plain = |name: &String| Path::new(name).file_name() == Some(name.as_ref());
    let files = names.iter().filter(|name| plain(name));
    files
        .map(|name| folder.join(name))
        .filter(|file| file.is_file())
        .collect()
}

/// Whether there are better textures that Deck16 can take away again.
pub fn can_remove_hd_textures(data_dir: &Path, game: &str, place: &Place) -> bool {
    !own_hd_textures(data_dir, game, place).is_empty()
}

/// Takes the better textures away that Deck16 has laid, and leaves what the
/// user put beside them. Answers with the bytes that became free.
pub fn remove_hd_textures(data_dir: &Path, game: &str, place: &Place) -> io::Result<u64> {
    let mut freed = 0;
    for file in own_hd_textures(data_dir, game, place) {
        let size = file.metadata().map_or(0, |about| about.len());
        fs::remove_file(&file)?;
        freed += size;
    }
    // Fails while something of the user is in it, which is the point.
    let _ = fs::remove_dir(hd_folder(place));
    let mut notes = hd_notes(data_dir);
    notes.remove(game);
    keep_hd_notes(data_dir, &notes)?;
    Ok(freed)
}

/// What the interface needs to offer the styles of one game.
#[derive(Debug, Clone, Serialize)]
pub struct Offer {
    #[serde(flatten)]
    pub choices: Choices,
    pub tuning: Tuning,
    /// Better textures are there and can be switched on.
    pub hd_ready: bool,
    /// How large the better textures are that Deck16 can fetch by itself.
    pub hd_fetched: Option<u64>,
    /// The larger packs the user has to load with the browser.
    pub hd_packs: Vec<crate::install::packs::Pack>,
    /// Deck16 has laid them and can take them away again.
    pub hd_removable: bool,
}

/// How a game is to be opened.
pub struct Wish<'a> {
    pub game: &'a str,
    pub os: Os,
    pub tuning: &'a Tuning,
    pub profile: &'a Profile,
    pub screen: Option<Screen>,
    /// The screen it opens on, in its own pixels.
    pub size: Option<(u32, u32)>,
}

pub const MARK: &str = "-Remastered";

/// Gets the second pair of settings files ready and returns the arguments
/// that make the game use them. Not to be called while the game is running.
pub fn prepare(place: &Place, wish: &Wish) -> io::Result<Vec<String>> {
    let missing = |what: &str| io::Error::new(io::ErrorKind::NotFound, what.to_owned());
    let own = place
        .settings
        .as_deref()
        .ok_or_else(|| missing("it is not known where the game keeps its settings"))?;
    let own_user = own.with_file_name("User.ini");
    let (game, user) = (marked(own), marked(&own_user));
    let defaults = screen::defaults(place, own);
    let user_defaults = defaults
        .as_deref()
        .map(|path| path.with_file_name("DefUser.ini"));
    let game_values = game_values(wish);
    let user_values = user_values(wish);
    let hd = wish.tuning.hd_textures && has_hd_textures(place);
    let read = |target: &Path, own: &Path, defaults: Option<&Path>| {
        [Some(target), Some(own), defaults]
            .into_iter()
            .flatten()
            .find(|path| path.is_file())
            .map(screen::read)
            .unwrap_or_else(|| Err(missing("the game's defaults are missing")))
    };
    let (mut text, encoding) = read(&game, own, defaults.as_deref())?;
    if screen::goes_by_first_run(&place.executable) {
        text = screen::already_set_up(&place.executable, &text);
    }
    text = with_hd_folder(&text, hd);
    for (section, key, value) in &game_values {
        text = with_value(&text, section, key, value);
    }
    let own_text = screen::read(own).map_or_else(|_| String::new(), |(text, _)| text);
    text = with_music(&text, &own_text, wish.tuning.music);
    let (mut user_text, user_encoding) = read(&user, &own_user, user_defaults.as_deref())?;
    for (section, key, value) in &user_values {
        user_text = with_added(&user_text, section, key, value);
    }
    let own_user_text = screen::read(&own_user).map_or_else(|_| String::new(), |(text, _)| text);
    let before = value_of(&user_text, NOTE.0, NOTE.1).map(str::to_owned);
    for look in looks(wish) {
        let (now, own) = match look.file {
            File::Game => (&mut text, &own_text),
            File::User => (&mut user_text, &own_user_text),
        };
        let Some(value) = look.value(wish.tuning.effects, before.as_deref(), own) else {
            continue;
        };
        *now = match look.file {
            File::Game => with_value(now, look.section, look.key, &value),
            File::User => with_added(now, look.section, look.key, &value),
        };
    }
    user_text = with_added(&user_text, NOTE.0, NOTE.1, wish.tuning.effects.name());
    screen::write(&game, &text, encoding)?;
    screen::write(&user, &user_text, user_encoding)?;
    let name = |path: &Path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    // Without the dash the games take the first one for an address.
    Ok(vec![
        format!("-INI={}", name(&game)),
        format!("-USERINI={}", name(&user)),
    ])
}

/// Where the second pair notes which effects it was made with last. The
/// games keep sections they do not know.
const NOTE: (&str, &str) = ("Deck16.Style", "Effects");

#[derive(PartialEq, Eq)]
enum File {
    Game,
    User,
}

/// One thing a game shows or does, and what it is set to.
struct Look {
    file: File,
    section: &'static str,
    key: &'static str,
    /// What the game itself starts with, where its files do not say.
    usual: Option<&'static str>,
    full: Option<&'static str>,
    clear: Option<&'static str>,
}

impl Look {
    /// What to write, or nothing: then the value stays as it is.
    fn value(&self, effects: Effects, before: Option<&str>, own: &str) -> Option<String> {
        let wanted = match effects {
            Effects::Full => self.full,
            Effects::Clear => self.clear,
            Effects::Standard => None,
        };
        if let Some(value) = wanted {
            return Some(value.to_owned());
        }
        // Not ours at this level. What another level set goes back to what
        // the game's own file says; what the user changed in the game since
        // the level is in use is left alone.
        let ours = match before {
            Some("full") => self.full.is_some(),
            Some("clear") => self.clear.is_some(),
            _ => false,
        };
        let same = before == Some(effects.name());
        (ours && !same)
            .then(|| value_of(own, self.section, self.key).or(self.usual))
            .flatten()
            .map(str::to_owned)
    }
}

/// Everything "Full" and "Clear" set, for one game.
///
/// "Clear" follows what is written down by those who play these games in
/// matches today; `docs/architecture.md` names the sources. Nothing in it
/// is forbidden on a server: all of it can be set in the games' own menus
/// or files, and the servers' own rules still apply on top.
fn looks(wish: &Wish) -> Vec<Look> {
    looks_of(wish.game, wish.os, wish.tuning)
}

/// What a level sets that shows, for a game without a second pair of
/// settings: whether it stands beside the user's keys, and where in the file.
pub(crate) fn drawn(
    game: &str,
    os: Os,
    effects: Effects,
) -> impl Iterator<Item = (bool, &'static str, &'static str, &'static str)> {
    looks_of(game, os, &Tuning::default())
        .into_iter()
        .filter_map(move |look| {
            let value = match effects {
                Effects::Full => look.full,
                Effects::Clear => look.clear,
                Effects::Standard => None,
            }?;
            Some((look.file == File::User, look.section, look.key, value))
        })
}

fn looks_of(game: &str, os: Os, tuning: &Tuning) -> Vec<Look> {
    use File::{Game, User};
    let mut looks = Vec::new();
    let mut add = |file, section, key, usual, full, clear| {
        looks.push(Look {
            file,
            section,
            key,
            usual,
            full,
            clear,
        });
    };
    let device = choices(game, os).map(|choices| {
        tuning
            .renderer
            .filter(|chosen| choices.renderers.contains(chosen))
            .or_else(|| choices.renderers.first().copied())
            .map_or("D3DDrv.D3DRenderDevice", |renderer| class(game, renderer))
    });
    let on = Some("True");
    let off = Some("False");
    match game {
        "ut2004" | "ut2003" | "unreal2" => {
            for client in CLIENTS {
                // What lies on the floor, glares, grows or falls: it is
                // pretty and it hides who stands behind it.
                for key in ["Decals", "Coronas", "DecoLayers", "Projectors"] {
                    add(Game, client, key, on, on, off);
                }
                add(Game, client, "WeatherEffects", on, on, off);
                add(Game, client, "ScreenFlashes", on, on, off);
                add(Game, client, "NoDynamicLights", off, off, on);
                for key in [
                    "TextureDetailInterface",
                    "TextureDetailTerrain",
                    "TextureDetailWeaponSkin",
                    "TextureDetailPlayerSkin",
                    "TextureDetailWorld",
                    "TextureDetailRenderMap",
                    "TextureDetailLightmap",
                ] {
                    add(Game, client, key, None, Some("UltraHigh"), None);
                }
                // Below this many pictures a second the games leave things
                // out by themselves.
                add(
                    Game,
                    client,
                    "MinDesiredFrameRate",
                    Some("35"),
                    Some("0"),
                    None,
                );
                add(
                    Game,
                    client,
                    "DrawDistanceLOD",
                    Some("1.0"),
                    Some("1.0"),
                    None,
                );
            }
            let level = "Engine.LevelInfo";
            add(
                Game,
                level,
                "PhysicsDetailLevel",
                None,
                Some("PDL_High"),
                None,
            );
            add(
                Game,
                level,
                "MeshLODDetailLevel",
                None,
                Some("MDL_Ultra"),
                None,
            );
            add(Game, level, "DecalStayScale", None, Some("2.0"), None);
            add(Game, level, "bLowSoundDetail", off, off, None);
            if let Some(device) = device {
                for key in [
                    "DetailTextures",
                    "HighDetailActors",
                    "SuperHighDetailActors",
                ] {
                    add(Game, device, key, on, on, None);
                }
                add(Game, device, "UseTrilinear", on, on, None);
                add(Game, device, "LevelOfAnisotropy", None, Some("16"), None);
                if game == "ut2004" {
                    // Keeps lights of vehicles and the like when the game
                    // gets slow for a moment.
                    add(Game, device, "ForceHighestWorldDetail", off, on, None);
                }
                // Despite its name it makes the mouse slower on machines
                // of today.
                add(Game, device, "ReduceMouseLag", off, off, off);
            }
            let player = "Engine.PlayerController";
            // Else the game asks for less data when it thinks the line bad,
            // and the pictures per second fall with it.
            add(User, player, "bDynamicNetSpeed", on, None, off);
            add(User, player, "bLandingShake", on, None, off);
            add(User, "Engine.Pawn", "bWeaponBob", on, None, off);
            add(
                User,
                "UnrealGame.UnrealPawn",
                "bPlayerShadows",
                None,
                on,
                None,
            );
            let input = "Engine.PlayerInput";
            add(
                User,
                input,
                "MouseSmoothingMode",
                Some("1"),
                None,
                Some("0"),
            );
            // Slow movements are made slower below this; at 0 none is.
            add(
                User,
                input,
                "MouseAccelThreshold",
                Some("100.000000"),
                None,
                Some("0.000000"),
            );
        }
        "ut99" | "unreal" => {
            for client in CLIENTS {
                add(Game, client, "Decals", on, on, None);
                add(Game, client, "NoDynamicLights", off, off, None);
                add(Game, client, "LowDetailTextures", off, off, None);
                add(
                    Game,
                    client,
                    "MinDesiredFrameRate",
                    Some("30.0"),
                    Some("0.0"),
                    None,
                );
            }
            if let Some(device) = device {
                for key in [
                    "DetailTextures",
                    "HighDetailActors",
                    "Coronas",
                    "ShinySurfaces",
                    "VolumetricLighting",
                    "UseTrilinear",
                ] {
                    add(Game, device, key, on, on, None);
                }
                add(Game, device, "MaxAnisotropy", None, Some("16"), None);
                add(Game, device, "UseAA", None, on, None);
                add(Game, device, "NumAASamples", None, Some("4"), None);
            }
            if game == "ut99" {
                // Servers for matches ask for 25000, and the game allows
                // no more than this number says.
                let net = "IpDrv.TcpNetDriver";
                add(
                    Game,
                    net,
                    "MaxClientRate",
                    Some("20000"),
                    None,
                    Some("25000"),
                );
                let pawn = "Engine.PlayerPawn";
                add(User, pawn, "bNoMouseSmoothing", on, None, on);
                add(User, pawn, "bMaxMouseSmoothing", off, None, off);
            }
        }
        _ => {}
    }
    looks
}

/// `UT2004.ini` becomes `UT2004-Remastered.ini`.
/// The second pair of a settings file.
pub fn marked(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}{MARK}.ini"))
}

/// The sections with the volume of the music, whatever plays it.
const SOUND: [&str; 4] = [
    "ALAudio.ALAudioSubsystem",
    "Cluster.ClusterAudioSubsystem",
    "Galaxy.GalaxyAudioSubsystem",
    "FMODAudioDrv.FMODAudioDevice",
];

/// Turns the music off, or on again as loud as in the game's own file.
fn with_music(text: &str, own: &str, on: bool) -> String {
    let key = "MusicVolume";
    let silent = |value: &str| value.parse::<f64>().is_ok_and(|volume| volume == 0.0);
    let mut text = text.to_owned();
    for section in SOUND {
        let Some(now) = value_of(&text, section, key) else {
            continue;
        };
        if !on {
            text = with_value(&text, section, key, "0");
        } else if silent(now) {
            if let Some(before) = value_of(own, section, key) {
                text = with_value(&text, section, key, before);
            }
        }
    }
    text
}

type Values = Vec<(&'static str, &'static str, String)>;

const CLIENTS: [&str; 2] = ["SDLDrv.SDLClient", "WinDrv.WindowsClient"];

fn yes(value: bool) -> String {
    if value { "True" } else { "False" }.to_owned()
}

/// The values for the game's own settings file.
fn game_values(wish: &Wish) -> Values {
    let Wish { game, tuning, .. } = *wish;
    let mut values: Values = Vec::new();
    let Some(choices) = choices(game, wish.os) else {
        return values;
    };
    let renderer = tuning
        .renderer
        .filter(|chosen| choices.renderers.contains(chosen))
        .or_else(|| choices.renderers.first().copied());
    let newer = matches!(game, "ut2004" | "ut2003" | "unreal2");
    if let Some(renderer) = renderer {
        let key = if newer {
            "RenderDevice"
        } else {
            "GameRenderDevice"
        };
        let class = class(game, renderer);
        values.push(("Engine.Engine", key, class.to_owned()));
        if !newer {
            values.push(("Engine.Engine", "WindowedRenderDevice", class.to_owned()));
        }
        let sync = match (renderer, newer) {
            (Renderer::Opengl, false) => if tuning.vsync { "On" } else { "Off" }.to_owned(),
            _ => yes(tuning.vsync),
        };
        values.push((class, "UseVSync", sync));
    }
    if tuning.fast_net && matches!(game, "ut2003" | "unreal2") {
        values.push(("Engine.Player", "ConfiguredInternetSpeed", "20000".into()));
    }
    for client in CLIENTS {
        if let Some(screen) = wish.screen {
            values.push((
                client,
                "StartupFullscreen",
                yes(screen == Screen::Fullscreen),
            ));
        }
        // macOS counts in other pixels; there the games know best, except for
        // those that run with Wine.
        let own = wish.os != Os::Macos || matches!(game, "unreal2" | "ut2003");
        if let Some((width, height)) = wish.size.filter(|_| own) {
            values.push((client, "FullscreenViewportX", width.to_string()));
            values.push((client, "FullscreenViewportY", height.to_string()));
            if wish.os == Os::Macos {
                let window = width / 4 * 3;
                values.push((client, "WindowedViewportX", window.to_string()));
                values.push((client, "WindowedViewportY", (window / 16 * 9).to_string()));
            }
        }
        if game == "ut2004" {
            let limit = tuning.frame_limit.unwrap_or(1000).to_string();
            values.push((client, "MaxOfflineFrameRate", limit.clone()));
            // Servers of this game allow no more than 250.
            let online = tuning.frame_limit.unwrap_or(250).min(250);
            values.push((client, "MaxOnlineFrameRate", online.to_string()));
        } else if choices.frame_limit {
            let limit = tuning.frame_limit.unwrap_or(0).to_string();
            values.push((client, "FrameRateLimit", limit));
        }
    }
    if choices.raw_mouse {
        let mode = if tuning.raw_mouse {
            "SDL3_INPUT_RawInput"
        } else {
            "SDL3_INPUT_Standard"
        };
        values.push((CLIENTS[0], "MouseInputMode", mode.to_owned()));
        values.push((CLIENTS[1], "UseRawHIDInput", yes(tuning.raw_mouse)));
    }
    let sound = "ALAudio.ALAudioSubsystem";
    if let Some(on) = tuning.headphones.filter(|_| choices.headphones) {
        if game == "ut2004" {
            values.push((sound, "HRTFMode", if on { "On" } else { "Off" }.to_owned()));
        } else {
            let mode = if on { "Enabled" } else { "Disabled" };
            values.push((sound, "UseHRTF", mode.to_owned()));
        }
    }
    values
}

/// The values for the file with the user's own settings.
fn user_values(wish: &Wish) -> Values {
    let Wish { game, tuning, .. } = *wish;
    let mut values: Values = Vec::new();
    if let Some(name) = wish.profile.safe_name() {
        values.push(("DefaultPlayer", "Name", name));
    }
    if let Some(team) = wish.profile.team.filter(|team| *team < 4) {
        values.push(("DefaultPlayer", "team", team.to_string()));
    }
    if matches!(game, "ut2003" | "unreal2") {
        // These keep it in the other file, see `game_values`.
    } else if game == "ut99" && tuning.effects == Effects::Clear {
        // What the servers for matches set for everybody.
        values.push(("Engine.Player", "ConfiguredInternetSpeed", "25000".into()));
    } else if tuning.fast_net {
        // What the games themselves take for a fast line today; most
        // servers send no more, and those for matches of UT2004 want
        // between 15000 and 25000.
        values.push(("Engine.Player", "ConfiguredInternetSpeed", "20000".into()));
    }
    let wide = wish
        .size
        .filter(|_| tuning.widescreen)
        .map_or(90.0, |(width, height)| wide_angle(width, height));
    let angle = |degrees: f64| format!("{degrees:.6}");
    match game {
        // The game does the sum itself, also when the window changes.
        "ut99" => {
            let pawn = "Engine.PlayerPawn";
            values.push((
                pawn,
                "FOVFix",
                if tuning.widescreen { "2" } else { "0" }.into(),
            ));
            values.push((pawn, "WeaponFOVScale", "0.67".into()));
            values.push((pawn, "DesiredNarrowFOV", angle(90.0)));
            values.push((pawn, "DesiredFOV", angle(wide)));
            values.push((pawn, "DefaultFOV", angle(wide)));
        }
        "unreal" => {
            for key in ["MainFOV", "DesiredFOV", "DefaultFOV"] {
                values.push(("Engine.PlayerPawn", key, angle(wide)));
            }
        }
        "ut2004" => {
            let on = if tuning.widescreen { 1.0 } else { 0.0 };
            values.push(("Engine.PlayerController", "HorizPlusFOVScale", angle(on)));
        }
        "ut2003" | "unreal2" => {
            // UT2003 goes back to 100 by itself if there is more.
            let wide = if game == "ut2003" {
                wide.min(100.0)
            } else {
                wide
            };
            for key in ["DesiredFOV", "DefaultFOV"] {
                values.push(("Engine.PlayerController", key, angle(wide)));
            }
        }
        _ => {}
    }
    let large = wish.size.filter(|_| tuning.large_hud);
    match game {
        "unreal" => {
            // The HUD has the size of 1998: made for 480 lines.
            let hud = large.map_or(1, crate::classic::hud_of_unreal);
            let cross = large.map_or(1, |(_, height)| (height / 540).clamp(1, 4));
            values.push(("Engine.HUD", "HudScaler", angle(hud.into())));
            values.push(("Engine.HUD", "CrosshairScale", angle(cross.into())));
        }
        "ut99" => {
            let on = yes(tuning.large_hud);
            values.push(("Botpack.ChallengeHUD", "bAutoCrosshairScale", on));
        }
        _ => {}
    }
    values
}

/// The angle that shows as much from top to bottom as 90 degrees do on the
/// screens the games were made for, and more at the sides.
pub(crate) fn wide_angle(width: u32, height: u32) -> f64 {
    let wider = f64::from(width) / f64::from(height.max(1)) * 0.75;
    (2.0 * wider.max(1.0).atan().to_degrees()).min(150.0)
}

/// Puts the folder with better textures before all others, or takes it out.
fn with_hd_folder(text: &str, on: bool) -> String {
    let is_path = |line: &str| line.trim_start().to_ascii_lowercase().starts_with("paths=");
    let mut done = !on;
    let mut result = String::with_capacity(text.len() + 40);
    for line in text.split_inclusive('\n') {
        if is_path(line) {
            if line.contains(HD_FOLDER) {
                continue;
            }
            if !done {
                let slash = if line.contains('\\') { '\\' } else { '/' };
                let ending = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
                result += &format!("Paths=..{slash}{HD_FOLDER}{slash}*.utx{ending}");
                done = true;
            }
        }
        result += line;
    }
    result
}

/// Like `with_value`, and adds the section if it is not there.
pub(crate) fn with_added(text: &str, section: &str, key: &str, value: &str) -> String {
    let header = format!("[{section}]");
    if text
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case(&header))
    {
        return with_value(text, section, key, value);
    }
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut text = text.to_owned();
    if !text.is_empty() && !text.ends_with('\n') {
        text += ending;
    }
    text + ending + &header + ending + key + "=" + value + ending
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn place(directory: &Path) -> Place {
        Place {
            install_dir: directory.into(),
            data_dir: directory.into(),
            executable: directory.join("System/UnrealTournament.exe"),
            settings: Some(directory.join("System/UnrealTournament.ini")),
        }
    }

    const OWN: &str = "[Engine.Engine]\r\nGameRenderDevice=SoftDrv.SoftwareRenderDevice\r\n[Core.System]\r\nPaths=../System/*.u\r\nPaths=../Textures/*.utx\r\n[WinDrv.WindowsClient]\r\nFullscreenViewportX=640\r\nMine=1\r\n";

    #[test]
    fn remastered_has_files_of_its_own() {
        let directory = tempfile::tempdir().unwrap();
        let place = place(directory.path());
        let system = directory.path().join("System");
        put(&system.join("UnrealTournament.ini"), OWN);
        put(
            &system.join("User.ini"),
            "[DefaultPlayer]\r\nName=Player\r\n",
        );
        put(&directory.path().join("TexturesHD/Ancient.UTX"), "");
        let tuning = Tuning {
            hd_textures: true,
            frame_limit: Some(144),
            ..Tuning::default()
        };
        let profile = Profile {
            name: Some(" Xan \"K\" ".into()),
            team: Some(1),
        };
        let wish = Wish {
            game: "ut99",
            os: Os::Windows,
            tuning: &tuning,
            profile: &profile,
            screen: Some(Screen::Fullscreen),
            size: Some((2560, 1440)),
        };
        let arguments = prepare(&place, &wish).unwrap();
        assert_eq!(
            arguments,
            [
                "-INI=UnrealTournament-Remastered.ini",
                "-USERINI=User-Remastered.ini"
            ]
        );
        // The game's own files are as they were.
        let read = |name: &str| fs::read_to_string(system.join(name)).unwrap();
        assert_eq!(read("UnrealTournament.ini"), OWN);
        assert_eq!(read("User.ini"), "[DefaultPlayer]\r\nName=Player\r\n");
        let game = read("UnrealTournament-Remastered.ini");
        for line in [
            "GameRenderDevice=D3D11Drv.D3D11RenderDevice\r\n",
            "Paths=../TexturesHD/*.utx\r\nPaths=../System/*.u\r\n",
            "FullscreenViewportX=2560\r\n",
            "FrameRateLimit=144\r\n",
            "Mine=1\r\n",
        ] {
            assert!(game.contains(line), "{line} is missing in {game}");
        }
        let user = read("User-Remastered.ini");
        for line in [
            "Name=Xan_K\r\n",
            "FOVFix=2\r\n",
            "DesiredFOV=106.260205\r\n",
        ] {
            assert!(user.contains(line), "{line} is missing in {user}");
        }
        // What the game changed in its second pair stays there.
        put(
            &system.join("UnrealTournament-Remastered.ini"),
            &game.replace("Mine=1", "Mine=2"),
        );
        let plain = Tuning::default();
        prepare(
            &place,
            &Wish {
                tuning: &plain,
                ..wish
            },
        )
        .unwrap();
        let game = read("UnrealTournament-Remastered.ini");
        assert!(game.contains("Mine=2") && !game.contains(HD_FOLDER));
        assert!(game.contains("FrameRateLimit=240"));
    }

    #[test]
    fn a_level_sets_its_effects_and_takes_them_back() {
        let directory = tempfile::tempdir().unwrap();
        let mut place = place(directory.path());
        let system = directory.path().join("System");
        place.settings = Some(system.join("UT2004.ini"));
        let own = "[Engine.Engine]\nRenderDevice=D3D9Drv.D3D9RenderDevice\n[WinDrv.WindowsClient]\nDecals=True\nCoronas=True\nTextureDetailWorld=Normal\n[D3D11Drv.D3D11RenderDevice]\nLevelOfAnisotropy=4\n[Engine.LevelInfo]\nMeshLODDetailLevel=MDL_Medium\n";
        put(&system.join("UT2004.ini"), own);
        put(
            &system.join("User.ini"),
            "[Engine.Pawn]\nbWeaponBob=True\n[Engine.PlayerController]\nbLandingShake=True\n",
        );
        let profile = Profile::default();
        let start = |effects: Effects| {
            let tuning = Tuning {
                effects,
                ..Tuning::default()
            };
            let wish = Wish {
                game: "ut2004",
                os: Os::Windows,
                tuning: &tuning,
                profile: &profile,
                screen: None,
                size: None,
            };
            prepare(&place, &wish).unwrap();
            let read = |name: &str| fs::read_to_string(system.join(name)).unwrap();
            (read("UT2004-Remastered.ini"), read("User-Remastered.ini"))
        };
        let has = |text: &str, lines: &[&str]| {
            for line in lines {
                assert!(text.contains(line), "{line} is missing in {text}");
            }
        };

        let (game, user) = start(Effects::Clear);
        has(
            &game,
            &[
                "Decals=False\n",
                "Coronas=False\n",
                "NoDynamicLights=True\n",
            ],
        );
        has(
            &game,
            &["TextureDetailWorld=Normal\n", "LevelOfAnisotropy=4\n"],
        );
        has(
            &user,
            &[
                "bWeaponBob=False\n",
                "bLandingShake=False\n",
                "bDynamicNetSpeed=False\n",
                "MouseSmoothingMode=0\n",
                "MouseAccelThreshold=0.000000\n",
                "ConfiguredInternetSpeed=20000\n",
                "Effects=clear\n",
            ],
        );

        // From one level straight to the other: nothing of the first stays.
        let (game, user) = start(Effects::Full);
        has(
            &game,
            &[
                "Decals=True\n",
                "Coronas=True\n",
                "NoDynamicLights=False\n",
                "TextureDetailWorld=UltraHigh\n",
                "LevelOfAnisotropy=16\n",
                "MeshLODDetailLevel=MDL_Ultra\n",
                "ForceHighestWorldDetail=True\n",
            ],
        );
        has(
            &user,
            &[
                "bWeaponBob=True\n",
                "bLandingShake=True\n",
                "bDynamicNetSpeed=True\n",
                "MouseSmoothingMode=1\n",
                "Effects=full\n",
            ],
        );

        // And back to what the game's own files say.
        let (game, user) = start(Effects::Standard);
        has(
            &game,
            &[
                "TextureDetailWorld=Normal\n",
                "LevelOfAnisotropy=4\n",
                "MeshLODDetailLevel=MDL_Medium\n",
                "ForceHighestWorldDetail=False\n",
            ],
        );
        has(&user, &["Effects=standard\n"]);

        // What is changed in the game at that level stays.
        put(
            &system.join("UT2004-Remastered.ini"),
            &game.replace("Decals=True", "Decals=False"),
        );
        let (game, _) = start(Effects::Standard);
        has(&game, &["Decals=False\n"]);
        // The game's own files are as they were.
        assert_eq!(fs::read_to_string(system.join("UT2004.ini")).unwrap(), own);
    }

    #[test]
    fn matches_of_the_first_tournament_get_the_speed_their_servers_set() {
        let directory = tempfile::tempdir().unwrap();
        let place = place(directory.path());
        let system = directory.path().join("System");
        put(
            &system.join("UnrealTournament.ini"),
            "[IpDrv.TcpNetDriver]\nMaxClientRate=20000\n",
        );
        put(
            &system.join("User.ini"),
            "[Engine.PlayerPawn]\nbNoMouseSmoothing=False\n",
        );
        let tuning = Tuning {
            effects: Effects::Clear,
            ..Tuning::default()
        };
        let wish = Wish {
            game: "ut99",
            os: Os::Macos,
            tuning: &tuning,
            profile: &Profile::default(),
            screen: None,
            size: None,
        };
        prepare(&place, &wish).unwrap();
        let read = |name: &str| fs::read_to_string(system.join(name)).unwrap();
        assert!(read("UnrealTournament-Remastered.ini").contains("MaxClientRate=25000\n"));
        let user = read("User-Remastered.ini");
        assert!(user.contains("ConfiguredInternetSpeed=25000\n"), "{user}");
        assert!(user.contains("bNoMouseSmoothing=True\n"), "{user}");
    }

    #[test]
    fn music_comes_back_as_loud_as_it_was() {
        let own = "[ALAudio.ALAudioSubsystem]\nMusicVolume=64\n";
        let off = with_music(own, own, false);
        assert_eq!(off, "[ALAudio.ALAudioSubsystem]\nMusicVolume=0\n");
        assert_eq!(with_music(&off, own, true), own);
        // A volume set in the game itself stays.
        let quiet = own.replace("64", "20");
        assert_eq!(with_music(&quiet, own, true), quiet);
    }

    #[test]
    fn the_angle_grows_with_the_width() {
        assert!((wide_angle(640, 480) - 90.0).abs() < 0.001);
        assert!((wide_angle(1280, 1024) - 90.0).abs() < 0.001);
        assert!((wide_angle(1920, 1080) - 106.2602).abs() < 0.001);
    }

    #[test]
    fn what_is_remembered_survives_and_damage_does_no_harm() {
        let directory = tempfile::tempdir().unwrap();
        let mut styles = Styles::load(directory.path());
        assert_eq!(styles, Styles::default());
        styles.last.insert("ut99".into(), Style::Remastered);
        styles.games.insert(
            "ut99".into(),
            Tuning {
                vsync: true,
                ..Tuning::default()
            },
        );
        styles.save(directory.path()).unwrap();
        assert_eq!(Styles::load(directory.path()), styles);
        put(&directory.path().join(FILE), "{\"games\": 3}");
        assert_eq!(Styles::load(directory.path()), Styles::default());
    }

    #[test]
    fn better_textures_go_again_and_what_is_the_users_stays() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("deck16");
        let folder = home.path().join("game").join(HD_FOLDER);
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&folder).unwrap();
        let place = Place {
            data_dir: home.path().join("game"),
            install_dir: home.path().join("game"),
            executable: home.path().join("game/System/game"),
            settings: None,
        };
        for name in ["Ancient.utx", "Mine.utx"] {
            fs::write(folder.join(name), b"sharp").unwrap();
        }
        fs::write(home.path().join("game/out.utx"), b"own").unwrap();
        assert!(!can_remove_hd_textures(&data, "ut99", &place));
        let laid = ["Ancient.utx", "../out.utx"].map(str::to_owned).to_vec();
        note_hd_textures(&data, "ut99", laid).unwrap();
        assert!(can_remove_hd_textures(&data, "ut99", &place));
        assert!(!can_remove_hd_textures(&data, "unreal", &place));
        assert_eq!(remove_hd_textures(&data, "ut99", &place).unwrap(), 5);
        assert!(!folder.join("Ancient.utx").exists());
        assert!(folder.join("Mine.utx").exists());
        assert!(home.path().join("game/out.utx").exists());
        assert!(!can_remove_hd_textures(&data, "ut99", &place));
    }

    #[test]
    fn a_game_that_never_opened_says_so() {
        let fell = "Critical: wglGetProcAddress() for wglChoosePixelFormatARB failed.\r\nCritical: UXOpenGLRenderDevice::Init\r\nCritical: UGameEngine::Init\r\nCritical: InitEngine\r\nExit: Exiting.\r\n";
        assert!(fell_at_its_start(fell));
        assert!(!fell_at_its_start(
            "Critical: UGameEngine::Tick\r\nCritical: MainLoop\r\nExit: Exiting.\r\n"
        ));
        assert!(!fell_at_its_start(""));
    }

    #[test]
    fn another_renderer_is_tried_once_each() {
        let text = "[Engine.Engine]\nGameRenderDevice=D3DDrv.D3DRenderDevice\n";
        let (text, next) = with_another_renderer(text, "ut99", Os::Windows).unwrap();
        assert_eq!(next, Renderer::Direct3d11);
        let mut now = text;
        let mut seen = Vec::new();
        while let Some((text, next)) = with_another_renderer(&now, "ut99", Os::Windows) {
            now = text;
            seen.push(next);
        }
        assert_eq!(
            seen,
            [Renderer::Vulkan, Renderer::Direct3d9, Renderer::Opengl]
        );
        // The one that the patch of Unreal takes is the last of its two.
        let text = "[Engine.Engine]\nGameRenderDevice=XOpenGLDrv.XOpenGLRenderDevice\n";
        let (_, next) = with_another_renderer(text, "unreal", Os::Windows).unwrap();
        assert_eq!(next, Renderer::Direct3d9);
        assert!(with_another_renderer(text, "unreal", Os::Linux).is_none());
        // "Automatic" is the first of them.
        assert_eq!(
            after("ut2004", Os::Windows, None),
            Some(Renderer::Direct3d9)
        );
        assert_eq!(after("ut2003", Os::Windows, None), None);
        assert_eq!(after("ut99", Os::Linux, None), None);
    }
}
