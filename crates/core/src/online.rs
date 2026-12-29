// SPDX-License-Identifier: GPL-3.0-only

//! Online play for the games whose own services are gone.
//!
//! Unreal Tournament 3 asked GameSpy for its servers, which closed in 2014.
//! The Unreal Tournament of 2014 asked Epic, who stopped answering in 2023.
//! Players run replacements for both, and each game needs one small change
//! to find them: a file beside the program, or a few lines in its settings.
//! Deck16 makes that change in the copies it installed itself, and takes
//! nothing away that was there before. Unreal Tournament 2003 gets Epic's
//! last patch on the same occasion, see [`crate::patch`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::install::common::{fetch, write_error};
use crate::install::{Cancel, InstallError, Step, DOWNLOADS_DIR_NAME};
use crate::play::Place;
use crate::screen::{self, value_of};
use crate::style::with_added;
use crate::wine;

/// The file of UT3.sk, whose master server took over when OpenSpy ended in
/// December 2026. The game loads it by its name and then asks UT3.sk.
pub(crate) const UT3_FILE: (u64, &str, &str) = (
    86_528,
    "d9378a7118012c2e5b165e788f87f8e54a08daa78d043986dc3ef36bd439bf9b",
    "https://ut3.sk/assets/dinput8.dll",
);
pub(crate) const UT3_FILE_NAME: &str = "dinput8.dll";
/// What was there under that name before.
const BEFORE: &str = "dinput8.dll.before-deck16";

/// The master server the community runs for the Unreal Tournament of 2014.
const UT4_MASTER: &str = "master-ut4.timiimit.com";
/// The services the game asks, as UT4ever's own settings file names them.
const UT4_SERVICES: [&str; 7] = [
    "OnlineContentControlsServiceMcp UnrealTournamentDev",
    "BaseServiceMcp",
    "GameServiceMcp",
    "AccountServiceMcp",
    "OnlineFriendsMcp",
    "PersonaServiceMcp",
    "OnlineImageServiceMcp",
];
const UT4_SETTINGS: &str = "UnrealTournament/Saved/Config/WindowsNoEditor/Engine.ini";

/// Whether a game needs such a change at all.
pub fn needed(game: &str) -> bool {
    matches!(game, "ut3" | "ut4") || crate::patch::needed(game)
}

/// Makes a game ask the servers of today. Answers whether anything had to
/// be changed. Not to be called while the game is running.
pub fn set_up(
    game: &str,
    place: &Place,
    data_directory: &Path,
    cancel: &Cancel,
) -> Result<bool, InstallError> {
    match game {
        // Epic's last patch first: the servers of today want 2.1.
        "ut3" => Ok(crate::patch::apply_ut3(place, data_directory, cancel)?
            | set_up_ut3(place, data_directory, cancel)?
            | unsmoothed(place)
            | begun(place, is_strong(), crate::card::is_modest())
            | fully_drawn(place, is_strong())
            | mixed_by_wine(place)
            | seen_when_hit(place)),
        // Its servers are still found. What it needs is Epic's last patch.
        "ut2003" => crate::patch::apply(place, data_directory, cancel),
        "ut4" => {
            let mut changed = false;
            let on_metal = cfg!(target_os = "macos") && wine::prefix(&place.executable).is_some();
            for file in ut4_settings(place) {
                changed |= with_master(&file).map_err(write_error(&file))?;
                changed |= fetched_fast(&file).map_err(write_error(&file))?;
                changed |= unheld(&file).map_err(write_error(&file))?;
                if on_metal {
                    let once = !wine::has_nearer();
                    changed |= drawn_once(&file, once).map_err(write_error(&file))?;
                }
            }
            Ok(changed)
        }
        _ => Ok(false),
    }
}

fn set_up_ut3(place: &Place, data_directory: &Path, cancel: &Cancel) -> Result<bool, InstallError> {
    let (_, sha256, _) = UT3_FILE;
    let target = place.executable.with_file_name(UT3_FILE_NAME);
    if fs::read(&target).is_ok_and(|bytes| hash(&bytes) == sha256) {
        return Ok(false);
    }
    let downloads = data_directory.join(DOWNLOADS_DIR_NAME);
    let file = fetch(UT3_FILE, &downloads, Step::LoadPatch, cancel, &mut |_| ())?;
    let before = target.with_file_name(BEFORE);
    if target.is_file() && !before.exists() {
        crate::patient::rename(&target, &before).map_err(write_error(&before))?;
    }
    fs::copy(&file, &target).map_err(write_error(&target))?;
    let _ = fs::remove_file(file);
    Ok(true)
}

/// UT3 holds back its frames to keep their pace even. Under Wine on a Mac
/// that holds it at 30 frames a second, where it can make 60 and more. The
/// game makes its own settings from `DefaultEngine.ini` at its first start;
/// a game that has started already has them in the documents.
fn unsmoothed(place: &Place) -> bool {
    let mut changed = false;
    for file in ut3_settings(place) {
        changed |= with_setting(&file, "Engine.GameEngine", "bSmoothFrameRate", "FALSE");
    }
    changed
}

/// Whether the graphics of this machine carry everything a game of 2007 can
/// show. Measured on a Mac with an M1 Pro: 115 pictures a second and more.
fn is_strong() -> bool {
    #[cfg(windows)]
    return crate::windows::graphics_memory().is_some_and(|bytes| bytes >= 1 << 30);
    // Nothing older than what draws there with Vulkan 1.4 gets this far.
    #[cfg(target_os = "linux")]
    return true;
    #[cfg(target_os = "macos")]
    return wine::is_quick_mac();
}

/// The best of the five levels the game sorts machines into.
const UT3_BEST: &str = "5";
/// What the levels say about the screen and the pace, which is said
/// elsewhere.
const UT3_NOT_PICTURE: [&str; 7] = [
    "ResX",
    "ResY",
    "Fullscreen",
    "UseVsync",
    "OneFrameThreadLag",
    "AllowD3D10",
    "UpscaleScreenPercentage",
];

/// At its first start UT3 sorts the machine into one of its levels by a list
/// of the graphics cards of 2007. What is not in it gets the lowest: coarse
/// textures, no shadows, half the pixels. Lifts such a game to its own best
/// level, once: what the user changes afterwards stays.
fn fully_drawn(place: &Place, strong: bool) -> bool {
    let files = ut3_settings(place);
    let Some((defaults, settings)) = files.split_first().filter(|_| strong) else {
        return false;
    };
    let levels = defaults.with_file_name("DefaultCompat.ini");
    let Ok((levels, _)) = screen::read(&levels) else {
        return false;
    };
    let mut changed = false;
    for file in settings {
        let Ok((text, encoding)) = screen::read(file) else {
            continue;
        };
        if let Some(after) = lifted(text, &levels, UT3_BEST) {
            changed |= screen::write(file, &after, encoding).is_ok();
        }
    }
    changed
}

/// Gives a game that has not been started yet the settings it would make at
/// its first start, sorted into the level the game itself puts a small Intel
/// of today in, and any other into its best.
fn begun(place: &Place, strong: bool, modest: bool) -> bool {
    let files = ut3_settings(place);
    let Some((defaults, settings)) = files.split_first().filter(|_| strong) else {
        return false;
    };
    let game = defaults.parent().and_then(Path::parent);
    let Some(game) = game.and_then(Path::parent) else {
        return false;
    };
    let mut changed = false;
    for file in settings {
        if file.exists() {
            continue;
        }
        let levels = screen::read(&defaults.with_file_name("DefaultCompat.ini"));
        let (Some(made), Ok((levels, _))) = (crate::ut3_first::settings(game, "Engine"), levels)
        else {
            return changed;
        };
        let level = if modest { "4" } else { UT3_BEST };
        let made = with_added(&made, "AppCompat", UT3_SAID[0], "0");
        // As all of its levels say; without it even one told to fill the
        // screen opens with a frame.
        let made = with_added(&made, "SystemSettings", "Fullscreen", "True");
        let Some(made) = lifted(made, &levels, level) else {
            return changed;
        };
        changed |= screen::write(file, &made, screen::Encoding::Bytes).is_ok();
    }
    changed
}

/// What one of its five levels says about the picture.
pub(crate) fn ut3_level(levels: &str, level: &str) -> Vec<(String, String)> {
    let header = format!("[AppCompatBucket{level}]");
    levels
        .lines()
        .skip_while(|line| line.trim() != header)
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .filter_map(|line| line.trim().split_once('='))
        .filter(|(key, _)| !UT3_NOT_PICTURE.contains(key))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

/// The settings of the player, each with the text of those levels.
pub(crate) fn ut3_steps(place: &Place) -> Vec<(PathBuf, String)> {
    let files = ut3_settings(place);
    let Some((defaults, settings)) = files.split_first() else {
        return Vec::new();
    };
    let Ok((levels, _)) = screen::read(&defaults.with_file_name("DefaultCompat.ini")) else {
        return Vec::new();
    };
    settings
        .iter()
        .map(|file| (file.clone(), levels.clone()))
        .collect()
}

/// How the game calls the level it has sorted a machine into.
const UT3_SAID: [&str; 3] = ["CompatLevelComposite", "CompatLevelCPU", "CompatLevelGPU"];

fn lifted(mut settings: String, levels: &str, to: &str) -> Option<String> {
    if value_of(&settings, "AppCompat", UT3_SAID[0]) != Some("0") {
        return None;
    }
    let best = ut3_level(levels, to);
    if best.is_empty() {
        return None;
    }
    for (key, value) in best {
        settings = with_added(&settings, "SystemSettings", &key, &value);
    }
    for level in UT3_SAID {
        settings = with_added(&settings, "AppCompat", level, to);
    }
    Some(settings)
}

/// On a Mac the game's motion blur draws nothing but black, and it draws
/// whenever a hit colours the picture, and for as long as the player is
/// dead. Without it the picture turns red, as it is meant to. So it stays
/// off there, at every start.
fn seen_when_hit(place: &Place) -> bool {
    if !cfg!(target_os = "macos") || wine::prefix(&place.executable).is_none() {
        return false;
    }
    let mut changed = false;
    for file in ut3_settings(place) {
        changed |= with_setting(&file, "SystemSettings", "MotionBlur", "False");
    }
    changed
}

/// Creative's `wrap_oal.dll` of 2007, as the discs and the patches bring it.
const WRAP_OAL: (u64, &str) = (
    418_480,
    "f09de0f22f66ad53c94ae9c94ef39d82a2116d882a4f14d92f06e63b18a40d71",
);
/// The same as an earlier Deck16 left it: it still opened every device.
const WRAP_OAL_BEFORE: &str = "0a5297f77ed14c8612d747923154ddafad9e9cca695ac66e3efd254a7c65913c";
/// The same, asking for buffers that Wine gives.
const WRAP_OAL_FOR_WINE: &str = "5991174ee8b9f93efee2ea05f9379da34e6bcc9efca13486c0db45f5e98a922c";
/// Where it asks for sound buffers on the sound card: flags 0x180B4, of
/// which 0x4 is DSBCAPS_LOCHARDWARE.
const WRAP_OAL_HARDWARE: [usize; 4] = [0x1B2D1, 0x303C5, 0x3054E, 0x340E4];
/// Where it takes down the devices for sound, one call for each: the system's
/// own choice, which has no name, is to be followed by the first with a name,
/// and after that one it says that it has seen enough. It would open all of
/// them, and among them may be one with a microphone too, such as that of
/// Teams or Zoom: macOS then holds the game to ask about the microphone.
const WRAP_OAL_DEVICES: [(usize, u8, u8); 2] = [(0x308C9, 0xA9, 0x98), (0x30977, 0x01, 0x00)];

/// UT3's sound goes through Creative's OpenAL for DirectSound. Its "Generic
/// Software" device mixes every sound itself, with the floating point
/// instructions of the 1980s, which Rosetta translates very slowly; and it
/// holds the game while it does, which costs about a tenth of the frames
/// in a full match. Its "Generic Hardware" device leaves the mixing to DirectSound,
/// here Wine's, but asks for buffers on the sound card, which Wine never
/// gives, and then falls back. So that one byte at four places goes, and
/// the game is told to use that device. Reverb is lost; where sounds come
/// from is kept. Only in a Windows folder of Deck16's own.
fn mixed_by_wine(place: &Place) -> bool {
    if !cfg!(target_os = "macos") || wine::prefix(&place.executable).is_none() {
        return false;
    }
    let Some(binaries) = place.executable.parent() else {
        return false;
    };
    let file = binaries.join("wrap_oal.dll");
    let Ok(mut bytes) = fs::read(&file) else {
        return false;
    };
    let mut changed = false;
    let now = hash(&bytes);
    if now != WRAP_OAL_FOR_WINE {
        let before = binaries.join("wrap_oal_backup.dll");
        // Any other one the user put there, and it stays.
        let known = if now == WRAP_OAL_BEFORE {
            fs::read(&before).unwrap_or_default()
        } else {
            bytes
        };
        let Some(for_wine) = without_hardware(&known) else {
            return false;
        };
        bytes = for_wine;
        if !before.exists() && fs::copy(&file, &before).is_err() {
            return false;
        }
        let new = binaries.join("wrap_oal.dll.deck16");
        if fs::write(&new, &bytes).is_err() || crate::patient::rename(&new, &file).is_err() {
            let _ = fs::remove_file(new);
            return false;
        }
        changed = true;
    }
    for file in ut3_settings(place) {
        changed |= with_setting(
            &file,
            "ALAudio.ALAudioDevice",
            "DeviceName",
            "Generic Hardware",
        );
    }
    changed
}

/// Where Unreal II XMP finds servers today: the list of its community. The
/// four its makers wrote into the settings are gone.
const XMP_MASTER: &str = "ms.aybab2u.com";
const XMP_GONE: [&str; 2] = ["u2xmp.com", "legendent.com"];

/// Tells XMP where its server list is. One the player entered stays.
///
/// Whoever is still called "Player" is asked for a name before the list
/// comes, in a dialog that does not open: nothing happens at all. So they
/// get another name, until they choose one.
pub fn xmp_list(place: &Place) -> bool {
    let Some(file) = place.settings.as_deref() else {
        return false;
    };
    let user = file.with_file_name("User.ini");
    let nameless = fs::read(&user).is_ok_and(|bytes| {
        let text = String::from_utf8_lossy(&bytes);
        crate::screen::value_of(&text, "DefaultPlayer", "Name")
            .is_some_and(|name| name.eq_ignore_ascii_case("Player"))
    });
    if nameless {
        with_setting(&user, "DefaultPlayer", "Name", "XMPPlayer");
    }
    let gone = fs::read(file).is_ok_and(|bytes| {
        String::from_utf8_lossy(&bytes).lines().any(|line| {
            line.strip_prefix("MasterServerAddress[0]=")
                .is_some_and(|host| XMP_GONE.iter().any(|gone| host.trim().ends_with(gone)))
        })
    });
    gone && with_setting(
        file,
        "IpDrv.MasterServerLink",
        "MasterServerAddress[0]",
        XMP_MASTER,
    )
}

/// UT3 with or without its voice chat. With it, the game opens the microphone
/// as soon as it starts, whether anybody talks or not. On a Mac wireless
/// headphones then change to the sound of a telephone for everything, the
/// music of Deck16 and the game's own sound included. So there it is off
/// until its player wants it. Answers whether anything had to be changed.
pub fn voice_chat(place: &Place, on: bool) -> bool {
    let value = if on { "true" } else { "false" };
    let mut changed = false;
    for file in ut3_settings(place) {
        changed |= with_setting(&file, "VoIP", "bHasVoiceEnabled", value);
    }
    changed
}

/// The known `wrap_oal.dll` without its wish for the sound card's buffers,
/// and content with the first device.
fn without_hardware(bytes: &[u8]) -> Option<Vec<u8>> {
    let (size, sha256) = WRAP_OAL;
    if bytes.len() as u64 != size || hash(bytes) != sha256 {
        return None;
    }
    let mut bytes = bytes.to_vec();
    for at in WRAP_OAL_HARDWARE {
        (bytes[at] == 0xB4).then_some(())?;
        bytes[at] = 0xB0;
    }
    for (at, was, will) in WRAP_OAL_DEVICES {
        (bytes[at] == was).then_some(())?;
        bytes[at] = will;
    }
    (hash(&bytes) == WRAP_OAL_FOR_WINE).then_some(bytes)
}

/// The file the game makes its settings from at its first start, and those
/// of a game that has started already.
pub(crate) fn ut3_settings(place: &Place) -> Vec<PathBuf> {
    let Some(game) = place.executable.parent().and_then(Path::parent) else {
        return Vec::new();
    };
    let mut files = vec![game.join("UTGame/Config/DefaultEngine.ini")];
    for documents in documents(place) {
        files.push(documents.join("My Games/Unreal Tournament 3/UTGame/Config/UTEngine.ini"));
    }
    files
}

/// The folders with the settings of the third and fourth engine, for every
/// user who may start the game. None for other games.
pub(crate) fn settings_folders(game: &str, place: &Place) -> Vec<PathBuf> {
    let within = match game {
        "ut3" => "My Games/Unreal Tournament 3/UTGame/Config",
        "ut4" => "UnrealTournament/Saved/Config/WindowsNoEditor",
        _ => return Vec::new(),
    };
    documents(place)
        .into_iter()
        .map(|documents| documents.join(within))
        .filter(|folder| folder.is_dir())
        .collect()
}

/// Sets one line in a settings file that is there. One byte for a
/// character, as the game writes them.
pub(crate) fn with_setting(file: &Path, section: &str, key: &str, value: &str) -> bool {
    let Ok(bytes) = fs::read(file) else {
        return false;
    };
    let text: String = bytes.iter().map(|&byte| byte as char).collect();
    let new = with_added(&text, section, key, value);
    if new == text {
        return false;
    }
    let bytes: Vec<u8> = new.chars().map(|c| c as u32 as u8).collect();
    crate::screen::replace(file, &bytes).is_ok()
}

pub(crate) fn hash(bytes: &[u8]) -> String {
    use sha2::Digest;
    crate::extract::hex(&sha2::Sha256::digest(bytes))
}

/// Where the game keeps the settings of its user: in their documents.
fn ut4_settings(place: &Place) -> Vec<PathBuf> {
    documents(place)
        .into_iter()
        .map(|documents| documents.join(UT4_SETTINGS))
        .collect()
}

/// The documents of everybody who may start the program at this place.
pub fn documents(place: &Place) -> Vec<PathBuf> {
    if let Some(prefix) = wine::prefix(&place.executable) {
        // Wine names its one user after the one of the Mac.
        let users = fs::read_dir(prefix.join("drive_c/users"));
        return users
            .into_iter()
            .flatten()
            .flatten()
            .filter(|user| user.file_name() != "Public")
            .map(|user| user.path().join("Documents"))
            .collect();
    }
    #[cfg(windows)]
    {
        crate::windows::documents().into_iter().collect()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Writes the addresses of the master server into a settings file of the
/// game, and makes the file if the game has not been started yet. Everything
/// else in it stays.
fn with_master(file: &Path) -> io::Result<bool> {
    let (text, encoding) = if file.is_file() {
        screen::read(file)?
    } else {
        (String::new(), screen::Encoding::Bytes)
    };
    let mut after = text.clone();
    for service in UT4_SERVICES {
        let section = format!("OnlineSubsystemMcp.{service}");
        for (key, value) in [("Protocol", "https"), ("Domain", UT4_MASTER)] {
            after = with_added(&after, &section, key, value);
        }
    }
    if after == text {
        return Ok(false);
    }
    screen::write(file, &after, encoding)?;
    Ok(true)
}

/// Where the settings of the game say which map it begins on.
const UT4_BEGINNING: &str = "/Script/EngineSettings.GameMapsSettings";
const UT4_FIRST_MAP: &str = "GameDefaultMap";
/// What it puts behind the map.
const UT4_FIRST_OPTIONS: &str = "LocalMapOptions";

/// Has the game of 2014 begin on this map, as it calls it itself, or in its
/// menu again: the line stays in its settings until the next start.
pub(crate) fn begin_on(place: &Place, map: Option<&str>, options: &str) {
    for file in ut4_settings(place) {
        let Ok((text, encoding)) = screen::read(&file) else {
            continue;
        };
        let after = beginning(&text, map, options);
        if after != text {
            let _ = screen::write(&file, &after, encoding);
        }
    }
}

fn beginning(text: &str, map: Option<&str>, options: &str) -> String {
    let is = |line: &str| {
        line.split_once('=').is_some_and(|(name, _)| {
            [UT4_FIRST_MAP, UT4_FIRST_OPTIONS]
                .iter()
                .any(|key| name.trim().eq_ignore_ascii_case(key))
        })
    };
    let lines = text.split_inclusive('\n');
    let mut after: String = lines.filter(|line| !is(line)).collect();
    if let Some(map) = map {
        after = with_added(&after, UT4_BEGINNING, UT4_FIRST_MAP, map);
        if !options.is_empty() {
            after = with_added(&after, UT4_BEGINNING, UT4_FIRST_OPTIONS, options);
        }
    }
    after
}

/// Where the game of 2014 keeps how its user wants the picture.
const UT4_PICTURE: &str = "UnrealTournament/Saved/Config/WindowsNoEditor/GameUserSettings.ini";
const UT4_USER: &str = "/Script/UnrealTournament.UTGameUserSettings";
/// A window, as the game counts the ways to fill a screen.
const UT4_IN_A_WINDOW: &str = "2";
/// The number the last edition of the game gives its settings.
const UT4_SETTINGS_OF: (&str, &str) = ("UTVersion", "1");

/// Tells the game of 2014 in its own settings what it is started with: a
/// window of this size. It is started in one where its full screen is a
/// window laid over the screen, and what it keeps there by itself is a full
/// screen in the size it took for the main screen: "apply" in its own
/// settings then takes that screen for itself.
///
/// A file without the number of its settings the game does not believe: it
/// starts with its own values and writes them over everything, the picture
/// rate and the beat of the screen that Deck16 put there included. So that
/// number goes into a file the game has not written yet. The file is made if
/// the game has not run; everything else in it stays.
pub fn ut4_in_a_window(place: &Place, (width, height): (u32, u32)) -> io::Result<bool> {
    let mut changed = false;
    for documents in documents(place) {
        let file = documents.join(UT4_PICTURE);
        let (text, encoding) = match file.is_file() {
            true => screen::read(&file)?,
            false => (String::new(), screen::Encoding::Bytes),
        };
        let (width, height) = (width.to_string(), height.to_string());
        let values = [
            ("ResolutionSizeX", width.as_str()),
            ("ResolutionSizeY", height.as_str()),
            ("LastUserConfirmedResolutionSizeX", width.as_str()),
            ("LastUserConfirmedResolutionSizeY", height.as_str()),
            ("FullscreenMode", UT4_IN_A_WINDOW),
            ("LastConfirmedFullscreenMode", UT4_IN_A_WINDOW),
            ("PreferredFullscreenMode", UT4_IN_A_WINDOW),
        ];
        let mut after = text.clone();
        for (key, value) in values {
            after = with_added(&after, UT4_USER, key, value);
        }
        let (key, value) = UT4_SETTINGS_OF;
        if value_of(&after, UT4_USER, key).is_none() {
            after = with_added(&after, UT4_USER, key, value);
        }
        if after != text {
            screen::write(&file, &after, encoding)?;
            changed = true;
        }
    }
    Ok(changed)
}

/// What keeps the game from drawing its world twice, in its settings.
const UT4_DRAWN_ONCE: [(&str, &str); 2] = [("r.EarlyZPass", "0"), ("r.DBuffer", "0")];
const UT4_DRAWING: &str = "SystemSettings";

/// How many megabytes of textures may be on their way at once. The game
/// allows 50, and shows a new map blurred for six seconds with it; with this
/// it is sharp after one, at the same speed.
const UT4_ON_THE_WAY: (&str, &str) = ("r.Streaming.MaxTempMemoryAllowed", "400");

/// The game holds itself back to keep its pictures even: after every one
/// that took long it waits before each of the next ones, and lets go of that
/// only slowly. Under Wine on a Mac its main thread slept a third of a fight
/// that way. On one map, at the pace of a screen with 120 beats, a fight
/// showed 85 and 101 pictures a second with it, 57 and 62 in the weakest
/// second, and 113 and 105 without, 80 and 74 in the weakest.
const UT4_OWN_PACE: (&str, &str) = ("ut.SmoothFrameRate", "0");

/// Lets the game fetch its textures faster. A line of its owner stays.
fn fetched_fast(file: &Path) -> io::Result<bool> {
    told(file, UT4_ON_THE_WAY)
}

/// Lets the game draw every picture as soon as it can. A line of its owner
/// stays.
fn unheld(file: &Path) -> io::Result<bool> {
    told(file, UT4_OWN_PACE)
}

/// Writes one line of ours among those for how the game draws, unless its
/// owner has one for the same thing.
fn told(file: &Path, (key, value): (&str, &str)) -> io::Result<bool> {
    let (text, encoding) = screen::read(file)?;
    let is = |line: &str| {
        line.split_once('=')
            .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(key))
    };
    if text.lines().any(is) {
        return Ok(false);
    }
    screen::write(file, &with_added(&text, UT4_DRAWING, key, value), encoding)?;
    Ok(true)
}

/// The game draws its world twice: first only how far everything is, then
/// the picture, of which it keeps a pixel only where it is as near as the
/// first time. Under DXMT on a Mac the two passes differ in the last digit
/// for everything that does not move, and about every second pixel of every
/// wall and floor stays black. The library of `packaging/wine/near.c` beside
/// the game mends that. Where Deck16 has no such library, the game is told
/// here to draw its world once: then nothing can differ. The first pass
/// cannot be left out while the game keeps a buffer for decals that are laid
/// under the light, so that buffer goes too, and the decals made for it
/// (arrows, signs, stains) are not drawn. A line that is there already stays
/// as its owner wrote it. With the library, the two lines go again.
fn drawn_once(file: &Path, once: bool) -> io::Result<bool> {
    let (text, encoding) = screen::read(file)?;
    let is = |line: &str, key: &str, value: Option<&str>| {
        line.split_once('=').is_some_and(|(name, set)| {
            name.trim().eq_ignore_ascii_case(key) && value.is_none_or(|value| set.trim() == value)
        })
    };
    let mut after = text.clone();
    if once {
        for (key, value) in UT4_DRAWN_ONCE {
            if !after.lines().any(|line| is(line, key, None)) {
                after = with_added(&after, UT4_DRAWING, key, value);
            }
        }
    } else {
        let header = format!("[{UT4_DRAWING}]");
        let mut inside = false;
        let mut ours = Vec::new();
        for (at, line) in text.split_inclusive('\n').enumerate() {
            if line.trim_start().starts_with('[') {
                inside = line.trim().eq_ignore_ascii_case(&header);
            } else if inside
                && UT4_DRAWN_ONCE
                    .iter()
                    .any(|(key, value)| is(line, key, Some(value)))
            {
                ours.push(at);
            }
        }
        // Both or none: one alone is somebody else's.
        if ours.len() == UT4_DRAWN_ONCE.len() {
            after = text
                .split_inclusive('\n')
                .enumerate()
                .filter(|(at, _)| !ours.contains(at))
                .map(|(_, line)| line)
                .collect();
        }
    }
    if after == text {
        return Ok(false);
    }
    screen::write(file, &after, encoding)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_of_2014_begins_on_a_map_once() {
        let text = "[Core.System]\r\nPaths=../../../Engine/Content\r\n";
        let on = beginning(text, Some("/Game/Maps/DM-New"), "?BotFill=4");
        assert!(on.contains("[/Script/EngineSettings.GameMapsSettings]"));
        assert!(on.contains("GameDefaultMap=/Game/Maps/DM-New"));
        let other = beginning(&on, Some("/Game/CTF-New"), "");
        assert_eq!(other.matches("GameDefaultMap").count(), 1);
        assert!(on.contains("LocalMapOptions=?BotFill=4"));
        assert!(!other.contains("BotFill"));
        assert!(!beginning(&other, None, "").contains("GameDefaultMap"));
        assert_eq!(beginning(text, None, ""), text);
    }

    #[test]
    fn xmp_asks_the_list_that_is_left() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("U2XMP.ini");
        let own = "[IpDrv.MasterServerLink]\r\nMasterServerPort[0]=27900\r\n\
                   MasterServerAddress[0]=master1.u2xmp.com\r\n";
        fs::write(&file, own).unwrap();
        let place = Place {
            install_dir: folder.path().to_owned(),
            data_dir: folder.path().to_owned(),
            executable: folder.path().join("U2XMP.exe"),
            settings: Some(file.clone()),
        };
        let user = folder.path().join("User.ini");
        fs::write(&user, "[DefaultPlayer]\r\nName=Player\r\nTeam=0\r\n").unwrap();
        assert!(xmp_list(&place));
        let named = fs::read_to_string(&user).unwrap();
        assert_eq!(named, "[DefaultPlayer]\r\nName=XMPPlayer\r\nTeam=0\r\n");
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text, own.replace("master1.u2xmp.com", XMP_MASTER));
        // A list of the player's own choice stays.
        fs::write(&file, own.replace("master1.u2xmp.com", "example.org")).unwrap();
        assert!(!xmp_list(&place));
    }

    #[test]
    fn the_voice_chat_of_ut3_goes_off_and_on_again() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("UTGame/Config/DefaultEngine.ini");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let own = "[VoIP]\r\nbHasVoiceEnabled=true\r\nVolumeThreshold=0.2\r\n";
        fs::write(&file, own).unwrap();
        let place = Place {
            install_dir: folder.path().to_owned(),
            data_dir: folder.path().to_owned(),
            executable: folder.path().join("Binaries/UT3.exe"),
            settings: None,
        };
        assert!(!voice_chat(&place, true));
        assert!(voice_chat(&place, false));
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text, own.replace("=true", "=false"));
        assert!(voice_chat(&place, true));
        assert_eq!(fs::read_to_string(&file).unwrap(), own);
    }

    #[test]
    fn ut4_is_drawn_once_and_a_line_of_its_owner_stays() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Engine.ini");
        let own = "[Core.System]\r\nPaths=x\r\n";
        fs::write(&file, own).unwrap();
        assert!(drawn_once(&file, true).unwrap());
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with(own));
        let ours = text.split_once("[SystemSettings]\r\n").unwrap().1;
        assert!(ours.contains("r.EarlyZPass=0\r\n") && ours.contains("r.DBuffer=0\r\n"));
        assert!(!drawn_once(&file, true).unwrap());
        // With the library beside the game both lines go again.
        assert!(drawn_once(&file, false).unwrap());
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with(own) && !text.contains("r."));
        assert!(!drawn_once(&file, false).unwrap());

        let own = "[SystemSettings]\nr.DBuffer=1\nr.SSR.Quality=0\n";
        fs::write(&file, own).unwrap();
        assert!(drawn_once(&file, true).unwrap());
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("r.DBuffer=1\n"));
        assert!(text.contains("r.SSR.Quality=0\n"));
        assert_eq!(text.matches("r.EarlyZPass=0").count(), 1);
        assert_eq!(text.matches("r.DBuffer").count(), 1);
        assert_eq!(text.matches("[SystemSettings]").count(), 1);
        // One line alone is not ours to take.
        fs::write(&file, "[SystemSettings]\nr.DBuffer=0\n").unwrap();
        assert!(!drawn_once(&file, false).unwrap());
    }

    #[test]
    fn ut4_is_told_the_window_it_is_started_in() {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("windows/ut4/drive_c/Games/UT4");
        let place = Place {
            install_dir: game.clone(),
            data_dir: game.clone(),
            executable: game.join("Engine/Binaries/Win64/UE4-Win64-Shipping.exe"),
            settings: None,
        };
        let documents = folder
            .path()
            .join("windows/ut4/drive_c/users/somebody/Documents");
        let file = documents.join(UT4_PICTURE);
        if cfg!(windows) {
            // The documents are those of whoever runs this.
            return;
        }
        if !cfg!(target_os = "macos") {
            // Only Wine on a Mac keeps the documents there.
            assert!(!ut4_in_a_window(&place, (1920, 1080)).unwrap());
            return;
        }
        fs::create_dir_all(&documents).unwrap();
        // Before its first start there is no such file.
        assert!(ut4_in_a_window(&place, (1920, 1080)).unwrap());
        let fresh = fs::read_to_string(&file).unwrap();
        assert!(fresh.contains("[/Script/UnrealTournament.UTGameUserSettings]\n"));
        assert!(fresh.contains("ResolutionSizeX=1920\n"));
        assert!(fresh.contains("PreferredFullscreenMode=2\n"));
        assert!(fresh.contains("UTVersion=1\n"));
        assert!(!ut4_in_a_window(&place, (1920, 1080)).unwrap());
        // What the game wrote after it had tried the Mac.
        let own = "[/Script/UnrealTournament.UTGameUserSettings]\r\nAAMode=2\r\nResolutionSizeX=1440\r\nResolutionSizeY=1080\r\nLastUserConfirmedResolutionSizeX=1440\r\nLastUserConfirmedResolutionSizeY=1080\r\nLastConfirmedFullscreenMode=0\r\nPreferredFullscreenMode=0\r\nFrameRateLimit=82.000000\r\n\r\n[ScalabilityGroups]\r\nsg.ShadowQuality=2\r\n";
        fs::write(&file, own).unwrap();
        assert!(ut4_in_a_window(&place, (1920, 1080)).unwrap());
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("ResolutionSizeX=1920\r\nResolutionSizeY=1080\r\n"));
        assert!(text.contains("LastUserConfirmedResolutionSizeX=1920\r\n"));
        assert!(text.contains("LastConfirmedFullscreenMode=2\r\nPreferredFullscreenMode=2\r\n"));
        assert!(text.contains("FullscreenMode=2\r\n"));
        assert!(text.contains("AAMode=2\r\n") && text.contains("FrameRateLimit=82.000000\r\n"));
        // The game's own number stays the game's.
        fs::write(&file, own.replace("AAMode=2", "UTVersion=7")).unwrap();
        assert!(ut4_in_a_window(&place, (1920, 1080)).unwrap());
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("UTVersion=7\r\n") && !text.contains("UTVersion=1"));
        assert!(text.ends_with("[ScalabilityGroups]\r\nsg.ShadowQuality=2\r\n"));
    }

    #[test]
    fn ut4_fetches_its_textures_faster_unless_its_owner_says_how() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Engine.ini");
        fs::write(&file, "[Core.System]\nPaths=x\n").unwrap();
        assert!(fetched_fast(&file).unwrap());
        assert!(!fetched_fast(&file).unwrap());
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.ends_with("[SystemSettings]\nr.Streaming.MaxTempMemoryAllowed=400\n"));
        fs::write(
            &file,
            "[SystemSettings]\nr.Streaming.MaxTempMemoryAllowed=90\n",
        )
        .unwrap();
        assert!(!fetched_fast(&file).unwrap());
    }

    #[test]
    fn ut4_does_not_hold_itself_back_unless_its_owner_says_so() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Engine.ini");
        fs::write(
            &file,
            "[SystemSettings]\nr.Streaming.MaxTempMemoryAllowed=400\n",
        )
        .unwrap();
        assert!(unheld(&file).unwrap());
        assert!(!unheld(&file).unwrap());
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text.matches("ut.SmoothFrameRate=0").count(), 1);
        assert!(text.contains("r.Streaming.MaxTempMemoryAllowed=400"));
        fs::write(&file, "[SystemSettings]\nut.SmoothFrameRate=1\n").unwrap();
        assert!(!unheld(&file).unwrap());
    }

    #[test]
    fn the_master_server_is_written_once_and_the_rest_stays() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Config/Engine.ini");
        assert!(with_master(&file).unwrap());
        let fresh = fs::read_to_string(&file).unwrap();
        assert!(fresh.contains("[OnlineSubsystemMcp.GameServiceMcp]"));
        assert_eq!(fresh.matches("Domain=master-ut4.timiimit.com").count(), 7);
        assert!(!with_master(&file).unwrap());

        let own = "[Core.System]\nPaths=x\n\n[OnlineSubsystemMcp.GameServiceMcp]\nDomain=gone.example\nServiceName=ut\n";
        fs::write(&file, own).unwrap();
        assert!(with_master(&file).unwrap());
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("[Core.System]\nPaths=x\n"));
        assert!(!text.contains("gone.example"));
        assert_eq!(text.matches("Domain=master-ut4.timiimit.com").count(), 7);
        assert_eq!(
            text.matches("[OnlineSubsystemMcp.GameServiceMcp]").count(),
            1
        );
    }

    #[test]
    fn ut3_keeps_no_frames_back_and_its_settings_stay() {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("UT3");
        let program = game.join("Binaries/UT3.exe");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::create_dir_all(game.join("UTGame/Config")).unwrap();
        fs::write(&program, "").unwrap();
        let defaults = game.join("UTGame/Config/DefaultEngine.ini");
        let before = b"[URL]\r\nMap=UTFrontEnd.ut3\r\n\r\n[Engine.GameEngine]\r\nb\xe9=1\r\n";
        fs::write(&defaults, before).unwrap();
        let place = Place {
            install_dir: game.clone(),
            data_dir: game.clone(),
            executable: program,
            settings: None,
        };
        assert!(unsmoothed(&place));
        let after = fs::read(&defaults).unwrap();
        assert!(after.starts_with(b"[URL]\r\nMap=UTFrontEnd.ut3\r\n"));
        assert!(after.windows(4).any(|w| w == b"b\xe9=1"));
        let text = String::from_utf8_lossy(&after);
        assert_eq!(text.matches("bSmoothFrameRate=FALSE").count(), 1);
        assert!(!unsmoothed(&place));
    }

    #[test]
    fn ut3_is_lifted_from_the_lowest_level_once() {
        let levels = "[AppCompatBucket4]\r\nBloom=False\r\n[AppCompatBucket5]\r\nBloom=True\r\n\
                      ResX=1280\r\nDetailMode=2\r\n\r\n[Other]\r\nBloom=No\r\n";
        let mine = "[SystemSettings]\r\nBloom=False\r\nResX=3456\r\nDetailMode=0\r\n\r\n\
                    [AppCompat]\r\nCompatLevelComposite=0\r\nCompatLevelGPU=0\r\n";
        let after = lifted(mine.to_owned(), levels, UT3_BEST).unwrap();
        for (key, value) in [("Bloom", "True"), ("ResX", "3456"), ("DetailMode", "2")] {
            assert_eq!(value_of(&after, "SystemSettings", key), Some(value));
        }
        assert_eq!(lifted(after, levels, UT3_BEST), None);
        assert_eq!(lifted(mine.to_owned(), "[Other]\r\n", UT3_BEST), None);
    }

    /// `DECK16_WRAP_OAL=<wrap_oal.dll of UT3>` checks the real file.
    #[test]
    fn only_the_known_wrap_oal_is_changed() {
        assert!(without_hardware(b"not it").is_none());
        let Some(file) = std::env::var_os("DECK16_WRAP_OAL") else {
            return;
        };
        let bytes = fs::read(file).unwrap();
        let new = without_hardware(&bytes).unwrap();
        assert_eq!(hash(&new), WRAP_OAL_FOR_WINE);
        let differ = bytes.iter().zip(&new).filter(|(a, b)| a != b).count();
        assert_eq!(differ, 6);
    }
}
