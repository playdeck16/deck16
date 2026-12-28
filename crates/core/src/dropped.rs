// SPDX-License-Identifier: GPL-3.0-only

//! What the user drops onto the window, whatever it is packed in. First it
//! is only looked at, so the user sees what was found and what Deck16 can do
//! with it. Then what was chosen is put where it belongs. The user's own
//! files are only read; nothing that is there already is replaced.

use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::demos;
use crate::disc;
use crate::emulator::port::Port;
use crate::emulator::recognise::{self, Console, Found, SystemFile};
use crate::emulator::set_up::GAMES_DIR_NAME;
use crate::emulator::set_up::{with_folders, with_folders_and_closed};
use crate::emulator::trial::{self, Release};
use crate::emulator::{Consoles, Taken, DIR_NAME};
use crate::extract::program::{self, Kinds};
use crate::extract::{
    extract_some, is_later_volume, is_solid_rar, list_archive, volumes, ExtractLimits, Listed,
};
use crate::install::common::write_error;
use crate::install::{
    free_space, own, packs, same_drive, Cancel, InstallError, Progress, Ready, Step,
};
use crate::known::{self, Known, Near, Part};
use crate::mods::told::{self, Told};
use crate::mods::{self, stock, umod};
use crate::patch_trial::{self, Patch};
use crate::platform::Os;
use crate::play::{self, Extra, Installed};
use crate::wine;

const ARCHIVES: &[&str] = &[
    "rar", "zip", "7z", "tar", "gz", "tgz", "xz", "txz", "bz2", "tbz", "tbz2", "lzma", "001",
];
/// Archives of kinds Deck16 does not open. Few mods come in them, but it has
/// to be said what they are.
const SEALED: &[&str] = &["lzh", "lha", "ace", "arj", "sit"];
const IMAGES: &[&str] = &[
    "iso", "img", "bin", "mdf", "chd", "cdi", "cso", "gdi", "cue", "nrg", "raw", "xiso",
];
/// Images that only discs for consoles come in.
const CONSOLE_IMAGES: &[&str] = &["chd", "cdi", "cso", "gdi", "xiso"];
/// Archives in archives, as deep as Deck16 looks.
const ROUNDS: usize = 3;
/// Archives in archives in folders, as deep as Deck16 unpacks them to look.
const DEEP: usize = 8;
/// What stays free on the disk when an archive is unpacked to look into it.
const SPARE_ROOM: u64 = 5 * 1024 * 1024 * 1024;
/// The most one archive that does not say its size unpacks to for a look.
const OPEN_MOST: u64 = 512 * 1024 * 1024 * 1024;
/// The most files one archive unpacks to for a look.
const OPEN_ENTRIES: u64 = 500_000;
/// Deck16's folder for what was unpacked to look at it.
pub const OPENED_DIR_NAME: &str = "opened";
/// The most that is unpacked during a look, to see what the archives in an
/// archive hold.
const WITHIN: u64 = 1024 * 1024 * 1024;
/// Where the parts of a game go, by the ending of the file.
const PARTS: &[(&str, &str)] = &[
    ("unr", "Maps"),
    ("ut2", "Maps"),
    ("un2", "Maps"),
    ("utx", "Textures"),
    ("uax", "Sounds"),
    ("umx", "Music"),
    ("ogg", "Music"),
    ("usx", "StaticMeshes"),
    ("ukx", "Animations"),
    ("ka", "KarmaData"),
    ("u", "System"),
    ("int", "System"),
    ("ucl", "System"),
    ("upl", "System"),
];
/// Endings only a later game has, and which one.
const LATER: &[(&str, &str)] = &[("ut3", "ut3"), ("upk", "ut3"), ("pak", "ut4")];
/// Endings only the games from UT2003 on have.
const SECOND_ENGINE: &[&str] = &[
    "ut2", "usx", "ukx", "ka", "ucl", "upl", "ogg", "ut2mod", "ut4mod",
];
/// Maps and packages by which a disc that is no game is known to carry some.
const CARRIED: &[&str] = &[
    "unr", "ut2", "un2", "ut3", "utx", "uax", "umx", "usx", "ukx", "upk", "u",
];
/// How maps for Unreal Tournament begin, which Unreal has none of.
const TOURNAMENT_MAPS: &[&str] = &["dm-", "ctf-", "dom-", "as-", "bt-", "mh-", "jb-", "ra-"];

/// What one thing among the dropped ones is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum What {
    /// A game for Windows, as discs, as a setup or complete. `sure` is false
    /// where only the page the user is looking at says which game.
    Game {
        game: String,
        sure: bool,
    },
    /// Better textures for a game that is installed.
    Textures {
        game: String,
    },
    /// Maps, skins, sounds and the like for a game.
    Additions {
        game: String,
        maps: u32,
        files: u32,
        /// The game is there to take them.
        installed: bool,
    },
    ConsoleGame {
        title: String,
        console: Console,
    },
    System {
        file: SystemFile,
    },
    /// A match recorded in a game, to be watched there. `sure` is false
    /// where only the page the user is looking at says which game.
    Recording {
        game: String,
        sure: bool,
        /// The map it was played on, if it says so.
        map: Option<String>,
        /// The files it was made with that the game does not have. Without
        /// them the game cannot show it.
        missing: Vec<String>,
        /// The game is there to take it.
        installed: bool,
        /// It is among the recordings of the game already.
        there: bool,
    },
    /// A release of a port that Deck16 has not tried.
    Trial {
        title: String,
        version: String,
        #[serde(skip)]
        release: Release,
    },
    /// A patch of a game that Deck16 has not tried.
    NewerPatch {
        game: String,
        version: String,
        /// The game is there to take it.
        installed: bool,
        #[serde(skip)]
        patch: Patch,
    },
    /// A disc that can only be told once it is unpacked.
    Disc,
    /// A game for a console Deck16 knows, but none of its titles.
    OtherGame {
        console: Console,
        name: String,
    },
    /// A file Deck16 would fetch otherwise: `of` is the game or the program
    /// it belongs to.
    Download {
        part: Part,
        of: String,
        /// The disc of a game that is not here yet: it is installed from it.
        installs: bool,
        #[serde(skip)]
        sha256: String,
    },
    Unknown,
}

/// What is wrong with a find, where Deck16 can tell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum Note {
    /// Another version of a file Deck16 fetches. `wanted` is the one it uses.
    OtherVersion { wanted: String },
    /// Called like a file Deck16 fetches, but something else is in it.
    Changed { wanted: String },
    /// Only for other systems than this one.
    OtherSystem { systems: Vec<Os> },
    /// A BIOS from Japan: it works, but its menus are in Japanese.
    FromJapan,
    /// Made to get round the copy protection of a game. Deck16 leaves it.
    Crack,
    /// A folder or a file this account may not read: Deck16 could not look
    /// at it, and says so instead of passing it over.
    Closed,
    /// A setup for Windows of a kind Deck16 cannot look into.
    Setup { maker: program::Maker },
    /// A program for Windows, and none of the setups Deck16 knows.
    Program,
    /// A setup that is broken off or damaged.
    Broken,
    /// An archive or the image of a disc that ends too early or that has the
    /// size of one Deck16 knows, but not its content.
    Damaged,
    /// Deck16 could look into the setup, but nothing in it is for a game.
    Nothing,
    /// An archive whose files are packed in one go, of a kind Deck16 cannot
    /// open, or something with such a one in it. Other programs can.
    Solid,
    /// An archive of a kind Deck16 does not open at all.
    Sealed { ending: String },
    /// For the game for several that belongs to Unreal II, which is not here.
    NeedsXmp,
    /// Made for this other game than the one the user is looking at, whose
    /// engine cannot read it.
    NotFor { game: String },
    /// A recorded match that does not say which of these games it is of,
    /// dropped where no page says so either.
    WhoseRecording { games: Vec<String> },
}

/// One thing among the dropped ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Find {
    pub id: u32,
    pub name: String,
    /// The archive it is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inside: Option<String>,
    pub size: u64,
    /// Further files that belong to it.
    pub more: u32,
    pub what: What,
    /// Deck16 can do something with it on this machine.
    pub usable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
    /// The other game a mod can be meant for just as well: the files do not
    /// tell, both are here, and the user can say which, see [`choose`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub or: Option<String>,
    /// Its maps and code can only be for the game it is named for: that
    /// counts more than what the index says.
    #[serde(skip)]
    pub proven: bool,
    /// For the game for several that belongs to Unreal II and can have a
    /// folder of its own.
    #[serde(skip)]
    pub xmp: bool,
    /// Where it goes. `None`: it stays where it is and Deck16 remembers the
    /// place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<PathBuf>,
    /// The room that has to be free on the disk for bringing it, in bytes.
    /// Nothing where it stays where it is. For a game it is an estimate:
    /// what is unpacked on the way counts, and goes again afterwards.
    pub needs: u64,
    /// The bytes of a game or a system file for a console that lies on
    /// another drive, a stick for example. Without a copy on this computer
    /// it is only there while that drive is. `None`: no copy is needed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copies: Option<u64>,
    /// What it needs besides and is fetched once, however many of the
    /// finds need it: a Wine or an emulator.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub with: Option<Shared>,
    /// What is in the archive, unpacked. Nothing for files as they lie there.
    #[serde(skip)]
    unpacked: u64,
    /// Another copy of a game that is in the list as well. One is enough.
    #[serde(skip_serializing_if = "is_false")]
    pub copy: bool,
    /// A whole game or its setup, not only a disc of it.
    #[serde(skip)]
    entire: bool,
    /// The installed game itself: unpacked, it is done.
    #[serde(skip)]
    ready: bool,
    /// The dropped folders its files lie in, for files as they lie there.
    #[serde(skip)]
    folders: Vec<PathBuf>,
    #[serde(skip)]
    source: Source,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !value
}

/// Something that is fetched once for all the finds that need it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shared {
    pub name: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    /// Files as they lie there.
    Files(Vec<PathBuf>),
    /// These files in an archive; all of them if none is named.
    Packed {
        archive: PathBuf,
        entries: Vec<String>,
    },
}

/// What the look depends on besides the files.
#[derive(Debug, Clone, Default)]
pub struct Context {
    /// The game or title the user is looking at.
    pub in_view: Option<String>,
    /// Whether it is that game's own page they are on. Among the boxes of
    /// all games the one in the middle is looked at too, which says less.
    pub on_page: bool,
    pub installed: Vec<Installed>,
    /// Installed games that can take better textures.
    pub hd_textures: Vec<String>,
    /// The folder of Deck16.
    pub data_dir: PathBuf,
    /// The files Deck16 would fetch, see [`known::all`].
    pub known: Vec<Known>,
    /// The discs a game would be installed from, see [`install::discs`].
    pub discs: Vec<Ready>,
    /// Maps and the like are handed back for the library of mods, where
    /// they can be switched off again, instead of going into the game.
    pub library: bool,
}

impl Context {
    fn place(&self, game: &str) -> Option<&Installed> {
        self.installed.iter().find(|found| found.game == game)
    }

    /// The game that is to be installed from this disc.
    fn disc(&self, sha256: &str) -> Option<&Ready> {
        self.discs.iter().find(|disc| disc.sha256 == sha256)
    }

    /// A game for Windows that can be brought here and is not there yet.
    fn can_bring(&self, game: &str) -> bool {
        play::own_program(game).is_some() && (cfg!(windows) || wine::runs(game))
    }

    fn brought_dir(&self) -> PathBuf {
        self.data_dir.join(DIR_NAME).join(GAMES_DIR_NAME)
    }

    /// Whether this very game was brought into Deck16's own folder before.
    fn has_copy(&self, consoles: &Consoles, what: &What, files: &[PathBuf]) -> bool {
        let (What::ConsoleGame { title, .. }, Some(file)) = (what, files.first()) else {
            return false;
        };
        let Ok(Some((_, start))) = recognise::identify(file) else {
            return false;
        };
        consoles.game_file(title).is_some_and(|copy| {
            let size = |file: &Path| fs::metadata(file).map(|file| file.len()).ok();
            copy.starts_with(self.brought_dir())
                && copy.file_name() == start.file_name()
                && size(copy).is_some()
                && size(copy) == size(&start)
        })
    }

    fn opened_dir(&self) -> PathBuf {
        self.data_dir.join(OPENED_DIR_NAME)
    }
}

fn ending(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|ending| ending.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn has(name: &str, endings: &[&str]) -> bool {
    endings.contains(&ending(name).as_str())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn is_archive(path: &Path) -> bool {
    has(&file_name(path), ARCHIVES) && !is_later_volume(path)
}

fn size_of(paths: &[PathBuf]) -> u64 {
    paths
        .iter()
        .map(|path| fs::metadata(path).map_or(0, |file| file.len()))
        .sum()
}

/// The game for Windows that a name of a file or of a disc stands for.
fn game_named(name: &str) -> Option<&'static str> {
    own::recognize(&[PathBuf::from(format!("{name}.x"))])
}

/// The game whose program has this path.
fn game_with_program(path: &str) -> Option<&'static str> {
    let path = path.replace('\\', "/").to_ascii_lowercase();
    ["unreal2", "ut2003", "ut3", "ut4"]
        .into_iter()
        .find(|game| {
            play::own_program(game).is_some_and(|program| {
                let program = play::program_path(program).to_ascii_lowercase();
                path == program || path.ends_with(&format!("/{program}"))
            })
        })
}

/// How far a look has come.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Looking {
    /// The file it is at, counted from 1, and how many there are.
    pub file: u32,
    pub files: u32,
    pub name: String,
    /// Out of 1000. A large file that has to be read whole moves it too.
    pub overall: u32,
}

/// Looks at what was dropped. Reads little of it and writes nothing.
/// `go_on` ends the look with false.
pub fn look(files: &[PathBuf], context: &Context, go_on: &mut dyn FnMut() -> bool) -> Vec<Find> {
    look_and_tell(files, context, &mut |_| go_on())
}

/// Like `look`, and says how far it is. `watch` ends the look with false.
pub fn look_and_tell(
    files: &[PathBuf],
    context: &Context,
    watch: &mut dyn FnMut(&Looking) -> bool,
) -> Vec<Find> {
    forget_opened(context);
    let mut last = None;
    let mut finds = look_files(files, context, 0, &mut |now| {
        last = Some(now.clone());
        watch(now)
    });
    let mut go_on = || last.as_ref().is_none_or(&mut *watch);
    name_known_games(&mut finds, context, &mut |archive| {
        mods::known_game(archive, &mut go_on)
    });
    for find in &mut finds {
        let silent = find.what == What::Unknown && find.note.is_none() && find.more == 0;
        let files = match &find.source {
            Source::Files(files) => files.as_slice(),
            Source::Packed { archive, .. } => std::slice::from_ref(archive),
        };
        // A game on half a disc would only fail later, after a long wait.
        let cut_short = files.iter().any(|file| is_cut_short(file));
        if cut_short || (silent && files.first().is_some_and(|file| is_damaged(file, context))) {
            find.what = What::Unknown;
            find.note = Some(Note::Damaged);
        }
    }
    finish(finds, context)
}

/// The folder of a game that maps and the like go into. `xmp`: they are for
/// the part of Unreal II for several.
fn folder_for(game: &str, xmp: bool, context: &Context) -> Option<PathBuf> {
    let installed = context.place(game)?;
    if !(xmp && game == "unreal2") {
        return Some(installed.place.data_dir.clone());
    }
    let (xmp, _) = installed.clone().with_extra(Extra::Xmp).ok()?;
    Some(xmp.place.data_dir)
}

/// Names the right game for maps and the like that came as an archive the
/// index knows: its sum says more than the names of the files in it. Only
/// for a game that is here, as [`mods::Mods::bring`] takes them in.
fn name_known_games(
    finds: &mut [Find],
    context: &Context,
    known: &mut dyn FnMut(&Path) -> Option<String>,
) {
    for find in finds {
        let (
            What::Additions {
                game, installed, ..
            },
            Source::Packed { archive, .. },
        ) = (&mut find.what, &find.source)
        else {
            continue;
        };
        let theirs = known(archive).filter(|theirs| context.place(theirs).is_some());
        let Some(theirs) = theirs else {
            continue;
        };
        // The archive has some under the wrong game.
        if find.proven && context.place(game).is_some() {
            continue;
        }
        find.or = None;
        if theirs != *game {
            *game = theirs;
            *installed = true;
        }
        let before = find.note.take();
        let before = before.filter(|note| !matches!(note, Note::NotFor { .. }));
        find.note = not_for(&find.what, None, context).or(before);
    }
}

/// Takes a mod for the other game it can be meant for, where the user said
/// so. Anything else that is asked for changes nothing.
pub fn choose(finds: &mut [Find], games: &BTreeMap<u32, String>) {
    for find in finds {
        let wanted = games
            .get(&find.id)
            .filter(|game| find.or.as_ref() == Some(*game));
        if let (Some(wanted), What::Additions { game, .. }) = (wanted, &mut find.what) {
            find.or = Some(std::mem::replace(game, wanted.clone()));
        }
    }
}

/// What is in these files, `depth` archives deep.
fn look_files(
    files: &[PathBuf],
    context: &Context,
    depth: usize,
    watch: &mut dyn FnMut(&Looking) -> bool,
) -> Vec<Find> {
    let mut finds: Vec<Find> = Vec::new();
    let mut loose_games: Vec<PathBuf> = Vec::new();
    let mut loose_parts: Vec<PathBuf> = Vec::new();
    let mut loose_settings: Vec<PathBuf> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    let find = |name: String, size: u64, what: What, source: Source| Find {
        id: 0,
        name,
        inside: None,
        size,
        more: 0,
        usable: false,
        note: None,
        target: None,
        needs: 0,
        copies: None,
        with: None,
        unpacked: 0,
        entire: false,
        ready: false,
        copy: false,
        or: None,
        proven: false,
        xmp: false,
        folders: Vec::new(),
        what,
        source,
    };
    let (all, closed) = with_folders_and_closed(files);
    // The tracks of a disc for a console are that disc, not things of their own.
    let mut tracks: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
    for list in all
        .iter()
        .filter(|file| has(&file_name(file), &["gdi", "cue"]))
    {
        if let Ok(Some((_, start))) = recognise::identify(list) {
            tracks.push((start, recognise::tracks(list).unwrap_or_default()));
        }
    }
    // So are the files of a game of the PlayStation 3, which is a folder:
    // what says which game it is, the folder, its size and its files.
    let mut folders: Vec<(PathBuf, PathBuf, u64, u32)> = Vec::new();
    for description in all
        .iter()
        .filter(|file| file_name(file).eq_ignore_ascii_case(recognise::PS3_DESCRIPTION))
    {
        let game = matches!(recognise::identify(description), Ok(Some(_)));
        let folder = recognise::playstation3_folder(description).filter(|_| game);
        if let Some(folder) = folder {
            let inside = all.iter().filter(|file| file.starts_with(folder));
            let (size, files) = inside.fold((0, 0), |(size, files), file| {
                (size + size_of(std::slice::from_ref(file)), files + 1)
            });
            folders.push((description.clone(), folder.to_owned(), size, files));
        }
    }
    // And so are those of a port that was unpacked before.
    let brought = unpacked_releases(&all, files);
    let files_in_all = all.len().max(1) as u64;
    let marked = marked_for(all.iter().filter_map(|file| file.file_name()?.to_str()));
    for (index, file) in all.into_iter().enumerate() {
        let now = Looking {
            file: index as u32 + 1,
            files: files_in_all as u32,
            name: file_name(&file),
            overall: (index as u64 * 1000 / files_in_all) as u32,
        };
        if !watch(&now) {
            break;
        }
        let track =
            |(start, tracks): &(PathBuf, Vec<PathBuf>)| *start != file && tracks.contains(&file);
        if is_later_volume(&file) || seen.contains(&file) || tracks.iter().any(track) {
            continue;
        }
        let port = brought
            .iter()
            .find(|(folder, _)| file.starts_with(folder) && !trial::is_image(&file));
        if let Some((folder, release)) = port {
            let what = trial_of(release);
            if !finds.iter().any(|find| find.what == what) {
                let mut inside = files_below(folder);
                inside.retain(|file| !trial::is_image(file));
                let source = Source::Files(vec![folder.clone()]);
                finds.push(find(file_name(folder), size_of(&inside), what, source));
            }
            continue;
        }
        let folder = folders
            .iter()
            .find(|(_, folder, ..)| file.starts_with(folder));
        if let Some((description, folder, size, files)) = folder {
            if file == *description {
                if let Ok(Some((found, _))) = recognise::identify(&file) {
                    let source = Source::Files(vec![file.clone()]);
                    let mut found = find(file_name(folder), *size, what_of(found), source);
                    found.more = files - 1;
                    finds.push(found);
                }
            }
            continue;
        }
        let name = file_name(&file);
        let size = size_of(std::slice::from_ref(&file));
        if is_closed(&file) {
            let mut found = find(name, size, What::Unknown, Source::Files(vec![file]));
            found.note = Some(Note::Closed);
            finds.push(found);
            continue;
        }
        if own::is_crack(&file.to_string_lossy()) {
            let mut found = find(name, size, What::Unknown, Source::Files(vec![file]));
            found.note = Some(Note::Crack);
            finds.push(found);
            continue;
        }
        // A file Deck16 would fetch is that file, whatever else it is.
        if context.known.iter().any(|known| known.size == size) {
            // The whole file is read for this, a megabyte at a time.
            let mut read = 0u64;
            let part = now.clone();
            let sum = known::sha256_of(&file, &mut || {
                read += 1024 * 1024;
                let share = read.min(size) * 1000 / size.max(1);
                let mut told = part.clone();
                told.overall = ((index as u64 * 1000 + share) / files_in_all) as u32;
                watch(&told)
            })
            .ok()
            .flatten();
            let known = sum.and_then(|sum| context.known.iter().find(|known| known.sha256 == sum));
            // One that Deck16 does not install itself can be tried.
            let known = known.filter(|known| {
                !(patch_trial::POSSIBLE && known.preview)
                    || patch_trial::in_archive(&file, &mut || watch(&now)).is_none()
            });
            // So can one that it only installs on another system.
            let known = known.filter(|known| {
                !can_be_tried(known, Os::current())
                    || trial::in_archive(&file, &mut || watch(&now)).is_none()
            });
            if let Some(known) = known {
                let what = What::Download {
                    part: known.part,
                    of: known.of.clone(),
                    installs: context.disc(&known.sha256).is_some(),
                    sha256: known.sha256.clone(),
                };
                finds.push(find(name, size, what, Source::Files(vec![file])));
                continue;
            }
        }
        let release = (trial::POSSIBLE && is_archive(&file))
            .then(|| trial::in_archive(&file, &mut || watch(&now)))
            .flatten();
        if let Some(release) = release {
            let source = Source::Packed {
                archive: file,
                entries: Vec::new(),
            };
            finds.push(find(name, size, trial_of(&release), source));
            continue;
        }
        let packed = is_archive(&file) || cfg!(target_os = "macos");
        let patch = (packed && patch_trial::can_be(&file))
            .then(|| patch_trial::in_archive(&file, &mut || watch(&now)))
            .flatten()
            .filter(|patch| {
                // What comes before the one Deck16 lays is no step forward.
                let ours = context.known.iter().find(|known| {
                    known.part == Part::Patch
                        && known.of == patch.game
                        && known.is_for(Os::current())
                        && !known.preview
                });
                !ours.is_some_and(|ours| {
                    let ours = patch_trial::version_in(&ours.name);
                    patch_trial::is_older(&patch.version, &ours)
                })
            });
        if let Some(patch) = patch {
            let what = What::NewerPatch {
                game: patch.game.to_owned(),
                version: patch.version.clone(),
                installed: context.place(patch.game).is_some(),
                patch,
            };
            let source = Source::Packed {
                archive: file,
                entries: Vec::new(),
            };
            finds.push(find(name, size, what, source));
            continue;
        }
        let near = known::near(&context.known, &name, size, Os::current()).map(|near| match near {
            Near::Changed(known) => Note::Changed {
                wanted: known.name.clone(),
            },
            Near::OtherVersion(known) => Note::OtherVersion {
                wanted: known.name.clone(),
            },
        });
        if near.is_some() {
            let mut found = find(name, size, What::Unknown, Source::Files(vec![file]));
            found.note = near;
            finds.push(found);
            continue;
        }
        if is_archive(&file) {
            finds.extend(look_into(&file, context, depth, &now, watch));
            continue;
        }
        if has(&name, &["exe"]) {
            if let Some(found) = look_program(&file, context, depth, &now, watch) {
                finds.extend(found);
                continue;
            }
        }
        if let Ok(Some((found, start))) = recognise::identify(&file) {
            // A list of tracks and its tracks are one game.
            if seen.contains(&start) {
                continue;
            }
            seen.push(start.clone());
            let parts = tracks.iter().find(|(known, _)| *known == start);
            let parts = parts.map_or(&[][..], |(_, tracks)| tracks);
            let size = size_of(std::slice::from_ref(&start))
                + size_of(parts) * u64::from(!parts.contains(&start));
            let source = Source::Files(vec![start.clone()]);
            let japanese = found
                == (Found::System {
                    file: SystemFile::PlayStation2Bios,
                })
                && recognise::playstation2_region(&start) == Some('J');
            let mut found = find(file_name(&start), size, what_of(found), source);
            found.note = japanese.then_some(Note::FromJapan);
            found.more = parts.iter().filter(|part| **part != start).count() as u32;
            finds.push(found);
        } else if has(&name, IMAGES) || has(&name, &["exe"]) {
            loose_games.push(file);
        } else if umod::is_package(&name) {
            // A package of one mod; its name says which engine it is for.
            let mut names = vec![name.clone()];
            let mut told = Told::default();
            if let Ok(items) = umod::list(&file) {
                names.extend(items.iter().map(|item| last_name(&item.name)));
                for item in to_ask(items, |item| last_name(&item.name)) {
                    let start = umod::start(&file, &item, told::START as u64);
                    told.hear(&last_name(&item.name), &start.unwrap_or_default());
                }
            }
            let sure = marked_for(names.iter().map(String::as_str));
            names.retain(|one| is_part(one));
            let (mut what, or) = parts_told(&names, sure, told, context);
            if let What::Additions { files, .. } = &mut what {
                *files = (*files - 1).max(1);
            }
            let source = Source::Packed {
                archive: file,
                entries: Vec::new(),
            };
            let mut found = find(name, size, what, source);
            found.note = not_for(&found.what, or.as_deref(), context);
            found.or = or;
            found.proven = proven(told, &found.what);
            found.xmp = told.xmp();
            finds.push(found);
        } else if has(&name, demos::ENDINGS) {
            let (what, note) = recording(&file, context);
            let mut found = find(name, size, what, Source::Files(vec![file]));
            found.note = note;
            finds.push(found);
        } else if is_part(&name) {
            loose_parts.push(file);
        } else if has(&name, &["ini"]) {
            loose_settings.push(file);
        } else {
            let size = size_of(std::slice::from_ref(&file));
            let sealed = SEALED.iter().find(|ending| has(&name, &[ending]));
            let mut found = find(name, size, What::Unknown, Source::Files(vec![file]));
            found.note = sealed.map(|ending| Note::Sealed {
                ending: (*ending).to_owned(),
            });
            finds.push(found);
        }
    }
    // Discs and setups that lie there as they are: one game for each folder.
    // Where a folder holds the discs of a game in folders of their own, those
    // without a name of their own belong to the one that has one.
    let mut groups: Vec<Vec<PathBuf>> = Vec::new();
    for file in loose_games {
        match groups
            .iter_mut()
            .find(|group| group[0].parent() == file.parent())
        {
            Some(group) => group.push(file),
            None => groups.push(vec![file]),
        }
    }
    let above = |group: &Vec<PathBuf>| group[0].parent().and_then(Path::parent).map(Path::to_owned);
    let named = |group: &Vec<PathBuf>| {
        let stem = |file: &PathBuf| {
            file.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        };
        let folder = group[0]
            .parent()
            .and_then(|folder| stem(&folder.to_owned()));
        let names = group.iter().filter_map(stem).chain(folder);
        names.filter_map(|name| game_named(&name)).next()
    };
    let (known, nameless): (Vec<_>, Vec<_>) =
        groups.into_iter().partition(|group| named(group).is_some());
    let mut groups = known;
    for group in nameless {
        let mut beside = groups
            .iter_mut()
            .filter(|other| above(other) == above(&group));
        match (beside.next(), beside.next()) {
            (Some(other), None) if above(&group).is_some() => other.extend(group),
            _ => groups.push(group),
        }
    }
    for mut loose_games in groups {
        let names = loose_games.iter().map(|file| {
            let stem = file.file_stem().unwrap_or_default().to_string_lossy();
            stem.into_owned()
        });
        let labels = loose_games.iter().filter_map(|file| {
            let mut start = Vec::new();
            let file = fs::File::open(file).ok()?;
            file.take(1024 * 1024).read_to_end(&mut start).ok()?;
            recognise::disc_label(&start)
        });
        let folder = loose_games[0].parent().and_then(Path::file_name);
        let folder = folder.map(|name| name.to_string_lossy().into_owned());
        let named: Vec<String> = names.chain(labels).chain(folder).collect();
        // A disc nobody can name may be no game at all, but archives and
        // maps somebody put on a disc. Such a one is looked into like an
        // archive, without unpacking the whole of it, and counts as that
        // only where maps or the like were found. A disc of a game stays
        // what it was, and so do the discs beside one: the later discs of
        // a game have no setup on them either.
        if !named.iter().any(|name| game_named(name).is_some()) {
            let at = |file: &Path| Looking {
                file: files_in_all as u32,
                files: files_in_all as u32,
                name: file_name(file),
                overall: 999,
            };
            // The lists first: they cost little, and one disc with a
            // setup among them settles it.
            let all = loose_games
                .iter()
                .all(|file| holds_packs(file, &mut || watch(&at(file))));
            if all {
                let mut others = Vec::new();
                for file in loose_games {
                    match carried_on(&file, context, &mut || watch(&at(&file))) {
                        Some(found) => finds.push(found),
                        None => others.push(file),
                    }
                }
                loose_games = others;
                if loose_games.is_empty() {
                    continue;
                }
            }
        }
        let what = game_of(&named, &loose_games, context);
        let size = size_of(&loose_games);
        let mut found = find(
            file_name(&loose_games[0]),
            size,
            what,
            Source::Files(Vec::new()),
        );
        found.more = loose_games.len() as u32 - 1;
        found.entire = loose_games
            .iter()
            .any(|file| has(&file_name(file), &["exe"]));
        if let (What::Unknown, [file]) = (&found.what, loose_games.as_slice()) {
            found.note = program::kind(file).and_then(note_of);
        }
        found.source = Source::Files(loose_games);
        finds.push(found);
    }
    if !loose_parts.is_empty() {
        let names: Vec<String> = loose_parts.iter().map(|file| file_name(file)).collect();
        let told = told_by_files(&loose_parts);
        let (mut what, or) = parts_told(&names, marked, told, context);
        // What Unreal Tournament 3 is to know of a mod is in its settings,
        // and where it is to find them in the folders they are in.
        let mut folders = Vec::new();
        if let What::Additions {
            game, files: all, ..
        } = &mut what
        {
            if game == "ut3" {
                *all += loose_settings.len() as u32;
                loose_parts.append(&mut loose_settings);
                folders.extend(files.iter().filter(|file| file.is_dir()).cloned());
            }
        }
        let size = size_of(&loose_parts);
        let mut found = find(names[0].clone(), size, what, Source::Files(Vec::new()));
        found.note = not_for(&found.what, or.as_deref(), context);
        found.or = or;
        found.proven = proven(told, &found.what);
        found.xmp = told.xmp();
        found.more = loose_parts.len() as u32 - 1;
        found.folders = folders;
        found.source = Source::Files(loose_parts);
        finds.push(found);
    }
    for file in loose_settings {
        let size = size_of(std::slice::from_ref(&file));
        let source = Source::Files(vec![file.clone()]);
        finds.push(find(file_name(&file), size, What::Unknown, source));
    }
    // What could not be looked into is said, with its name.
    for folder in closed {
        let mut found = find(
            file_name(&folder),
            0,
            What::Unknown,
            Source::Files(Vec::new()),
        );
        found.note = Some(Note::Closed);
        finds.push(found);
    }
    finds
}

/// Whether a file that Deck16 knows can still be a release of a port to try:
/// the second port comes finished for Windows, and runs on a Mac all the same.
fn can_be_tried(known: &Known, os: Os) -> bool {
    trial::POSSIBLE && known.part == Part::Emulator && !known.is_for(os)
}

fn trial_of(release: &Release) -> What {
    What::Trial {
        title: release.title.to_owned(),
        version: release.version.clone(),
        release: release.clone(),
    }
}

/// The releases of ports among files that lie there unpacked, and their
/// folders. Only a folder that was dropped, or is in one that was: beside a
/// single file can lie anything.
fn unpacked_releases(files: &[PathBuf], dropped: &[PathBuf]) -> Vec<(PathBuf, Release)> {
    if !trial::POSSIBLE {
        return Vec::new();
    }
    let names: Vec<String> = files
        .iter()
        .map(|file| file.to_string_lossy().into_owned())
        .collect();
    trial::recognise_all(names.iter().map(String::as_str), "")
        .into_iter()
        .map(|release| (PathBuf::from(release.top.trim_end_matches('/')), release))
        .filter(|(folder, _)| {
            folder.is_dir() && dropped.iter().any(|dropped| folder.starts_with(dropped))
        })
        .collect()
}

/// Looks into one archive, and unpacks it to look at it like a folder where
/// only that says what is in it.
fn look_into(
    archive: &Path,
    context: &Context,
    depth: usize,
    now: &Looking,
    watch: &mut dyn FnMut(&Looking) -> bool,
) -> Vec<Find> {
    match look_archive(archive, context, &mut || watch(now)) {
        Looked::Finds(found) => found,
        Looked::Open(found, unpacked) => {
            let opened = (depth < DEEP)
                .then(|| open(archive, unpacked, context, now, watch))
                .flatten();
            match opened {
                Some(folder) => look_files(&[folder], context, depth + 1, watch),
                None => found,
            }
        }
    }
}

/// Looks into a program for Windows that carries files, as many mods were
/// given out. It is read like an archive and never started. `None`: it says
/// nothing this way, or it is the setup of a game itself, which goes the way
/// those go.
fn look_program(
    file: &Path,
    context: &Context,
    depth: usize,
    now: &Looking,
    watch: &mut dyn FnMut(&Looking) -> bool,
) -> Option<Vec<Find>> {
    if program::kind(file)? != Kinds::Readable {
        return None;
    }
    let ours = |find: &Find| {
        matches!(
            find.what,
            What::Additions { .. } | What::Textures { .. } | What::Recording { .. }
        )
    };
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let mut nothing = Vec::new();
    let mut found = match look_archive(file, context, &mut || watch(now)) {
        Looked::Finds(found) => {
            // The program of a game is in it, or its name says it is one.
            if found
                .iter()
                .any(|find| matches!(&find.what, What::Game { sure: true, .. }))
            {
                return None;
            }
            nothing.extend(found.iter().take(1).cloned());
            found
        }
        Looked::Open(found, unpacked) => {
            nothing.extend(found.into_iter().take(1));
            if game_named(&stem).is_some() || depth >= DEEP {
                return None;
            }
            let size = size_of(std::slice::from_ref(&file.to_owned()));
            let small = size.max(unpacked) <= WITHIN;
            let folder = small
                .then(|| open(file, unpacked, context, now, watch))
                .flatten()?;
            look_files(&[folder], context, depth + 1, watch)
        }
    };
    found.retain(ours);
    if found.is_empty() {
        let mut find = nothing.pop()?;
        find.what = What::Unknown;
        find.note = Some(Note::Nothing);
        found.push(find);
    }
    Some(found)
}

/// What to say about a program Deck16 can do nothing with.
fn note_of(kind: Kinds) -> Option<Note> {
    match kind {
        Kinds::Setup(maker) => Some(Note::Setup { maker }),
        Kinds::Program => Some(Note::Program),
        Kinds::Broken => Some(Note::Broken),
        Kinds::Readable => None,
    }
}

/// Whether an image of a disc only carries things: no program and no setup
/// on it, but archives, maps or the like. Only the list of its files is
/// read for this.
fn holds_packs(image: &Path, go_on: &mut dyn FnMut() -> bool) -> bool {
    if !has(&file_name(image), IMAGES) || !crate::extract::iso::is_image(image) {
        return false;
    }
    let limits = ExtractLimits::default();
    let Ok(mut listed) = list_archive(image, &limits, &mut |_, _| 0, go_on) else {
        return false;
    };
    listed.retain(|file| !own::is_crack(&file.path));
    // What a disc with a game on it has, for Windows or for a console.
    let of_a_game = |path: &str| {
        let name = last_name(path).to_ascii_lowercase();
        has(path, &["exe", "msi", "cab", "hdr", "xbe", "xex", "elf"])
            || [
                "autorun.inf",
                "system.cnf",
                "param.sfo",
                "eboot.bin",
                "ip.bin",
            ]
            .contains(&name.as_str())
    };
    // Other games have files with some of our endings; these are ours alone.
    let carried = |path: &str| {
        (has(path, ARCHIVES) && !has(path, &["001"]))
            || umod::is_package(path)
            || has(path, CARRIED)
    };
    !listed.iter().any(|file| of_a_game(&file.path))
        && listed.iter().any(|file| carried(&file.path))
}

/// What a disc carries that only carries things, see [`holds_packs`]: the
/// maps and the like in its archives and beside them, as one find. `None`
/// where nothing of the kind is in it.
fn carried_on(image: &Path, context: &Context, go_on: &mut dyn FnMut() -> bool) -> Option<Find> {
    // Whatever would have to be unpacked as a whole to say more is left
    // alone: a disc holds far more than an archive, and may be anything.
    let Looked::Finds(found) = look_archive(image, context, go_on) else {
        return None;
    };
    let [found] = <[Find; 1]>::try_from(found).ok()?;
    matches!(found.what, What::Additions { .. } | What::Textures { .. }).then_some(found)
}

/// Whether a disc or a setup ends before it says it does.
fn is_cut_short(file: &Path) -> bool {
    let name = file_name(file);
    crate::extract::iso::is_cut_short(file)
        || (has(&name, IMAGES) && recognise::is_cut_short(file))
        || (has(&name, &["exe"]) && crate::install::gog::is_cut_short(file))
}

/// Whether a file nobody could read anything out of is a damaged one: an
/// archive that cannot be listed though it begins like one, or a disc of
/// exactly the size of a known one.
fn is_damaged(file: &Path, context: &Context) -> bool {
    /// Below this, files of the same size are no wonder.
    const LARGE: u64 = 100 * 1024 * 1024;
    let mut start = [0u8; 6];
    let begins_like_one = fs::File::open(file)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut start))
        .is_ok_and(|()| {
            start.starts_with(b"PK\x03\x04")
                || start.starts_with(b"Rar!\x1a\x07")
                || start == *b"7z\xBC\xAF\x27\x1C"
        });
    let unreadable = || {
        let limits = ExtractLimits::default();
        !is_solid_rar(file) && list_archive(file, &limits, &mut |_, _| 0, &mut || true).is_err()
    };
    let size = size_of(&[file.to_owned()]);
    (begins_like_one && unreadable())
        || (size >= LARGE && context.known.iter().any(|known| known.size == size))
}

/// Whether a file is kept from this account.
fn is_closed(file: &Path) -> bool {
    fs::File::open(file).is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied)
}

/// A recorded match, told by its ending and by what it names: which game
/// it is of, and what that game lacks to show it. Three of the games end
/// their recordings alike; one that does not say whose it is goes to the
/// one of them whose page the user is on, and is asked about otherwise.
fn recording(file: &Path, context: &Context) -> (What, Option<Note>) {
    let Some((whose, inside)) = demos::of_game(file) else {
        return (What::Unknown, None);
    };
    let (game, sure) = match whose {
        demos::Whose::Game(game) => (game, true),
        demos::Whose::OneOf(games) => {
            let viewed = context.in_view.as_deref().filter(|_| context.on_page);
            match games.iter().find(|game| viewed == Some(**game)) {
                Some(game) => (*game, false),
                None => {
                    let games = games.into_iter().map(str::to_owned).collect();
                    return (What::Unknown, Some(Note::WhoseRecording { games }));
                }
            }
        }
    };
    // Where the game keeps them: Unreal II in its XMP.
    let place = context
        .place(game)
        .and_then(demos::at)
        .map(|installed| installed.place)
        .filter(|place| demos::folder(game, place).is_some());
    let place = place.as_ref();
    let what = What::Recording {
        game: game.to_owned(),
        sure,
        missing: place
            .map(|place| demos::missing(place, &inside))
            .unwrap_or_default(),
        installed: place.is_some(),
        there: place.is_some_and(|place| demos::is_there(game, place, file)),
        map: inside.map,
    };
    (what, None)
}

/// The game a disc or a setup is for, by the names around it.
fn game_of(names: &[String], files: &[PathBuf], context: &Context) -> What {
    if let Some(game) = names.iter().find_map(|name| game_named(name)) {
        return What::Game {
            game: game.to_owned(),
            sure: true,
        };
    }
    // Some kinds of images only consoles have. Those are told when unpacked.
    if files
        .iter()
        .any(|file| has(&file_name(file), CONSOLE_IMAGES))
    {
        return What::Unknown;
    }
    match context.in_view.as_deref() {
        Some(game) if context.can_bring(game) && context.place(game).is_none() => What::Game {
            game: game.to_owned(),
            sure: false,
        },
        _ => What::Unknown,
    }
}

fn what_of(found: Found) -> What {
    match found {
        Found::Game { title, console, .. } => What::ConsoleGame {
            title: title.to_owned(),
            console,
        },
        Found::OtherGame { console, name } => What::OtherGame { console, name },
        Found::System { file } => What::System { file },
    }
}

/// Which of the two games of the second engine a mod says it is for: by the
/// file that marks one with a start of its own, or by its kind of package.
fn marked_for<'a>(names: impl Iterator<Item = &'a str>) -> Option<&'static str> {
    let (mut third, mut fourth) = (false, false);
    for name in names {
        let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
        third |= last.eq_ignore_ascii_case("ut2k3mod.ini");
        fourth |= last.eq_ignore_ascii_case("ut2k4mod.ini") || has(last, &["ut4mod"]);
    }
    match (third, fourth) {
        (true, false) => Some("ut2003"),
        (false, true) => Some("ut2004"),
        _ => None,
    }
}

/// Files that say which game they were made with, those that say most first.
const TELLING: &[&str] = &[
    "unr", "ut2", "u", "int", "utx", "uax", "usx", "ukx", "umx", "ini",
];
/// How many of them are asked, and how much is unpacked for that at most.
const ASKED: usize = 12;
const ASKED_WITHIN: u64 = 300 * 1024 * 1024;

/// The files to ask: of each kind some, before there are more of one.
fn to_ask<T>(files: Vec<T>, name: impl Fn(&T) -> String) -> Vec<T> {
    let mut seen = [0usize; TELLING.len()];
    let mut asked: Vec<((usize, usize), T)> = Vec::new();
    for file in files {
        let name = name(&file);
        let Some(kind) = TELLING.iter().position(|ending| has(&name, &[ending])) else {
            continue;
        };
        asked.push(((seen[kind] / 3, kind), file));
        seen[kind] += 1;
    }
    asked.sort_by_key(|(place, _)| *place);
    asked.truncate(ASKED);
    asked.into_iter().map(|(_, file)| file).collect()
}

/// What the files in an archive say about their game.
fn told_in_archive(
    archive: &Path,
    listed: &[Listed],
    unpacked: u64,
    go_on: &mut dyn FnMut() -> bool,
) -> Told {
    let mut told = Told::default();
    let paths = listed.iter().map(|file| file.path.as_str()).collect();
    let asked = to_ask(paths, |path| (*path).to_owned());
    if asked.is_empty() || unpacked > ASKED_WITHIN {
        return told;
    }
    // Some setups do not say how large their files are.
    let mut peek = |path: &str, size: u64| match (asked.contains(&path), size) {
        (false, _) => 0,
        (true, 0) => told::START,
        // Not a byte more: at the end of a file some archives fail.
        (true, size) => size.min(told::START as u64) as usize,
    };
    let read = list_archive(archive, &ExtractLimits::default(), &mut peek, go_on);
    for file in read.unwrap_or_default() {
        told.hear(&file.path, &file.start);
    }
    told
}

/// The same for files as they lie there.
fn told_by_files(files: &[PathBuf]) -> Told {
    let mut told = Told::default();
    for file in to_ask(files.iter().collect(), |file| file_name(file)) {
        let mut start = Vec::new();
        let most = told::START as u64;
        if fs::File::open(file)
            .and_then(|file| file.take(most).read_to_end(&mut start))
            .is_ok()
        {
            told.hear(&file_name(file), &start);
        }
    }
    told
}

/// Whether the files prove the very game something was named for.
fn proven(told: Told, what: &What) -> bool {
    matches!(what, What::Additions { game, .. } if told.proven() == Some(game))
}

/// Which game these are for, by their names, by what the files say and, where
/// that leaves it open, by the page the user is on. The second answer is the
/// other game they can be meant for just as well.
fn parts_told(
    names: &[String],
    marked: Option<&'static str>,
    told: Told,
    context: &Context,
) -> (What, Option<String>) {
    let what = parts_of(names, marked, context);
    let of_one =
        |name: &String| has(name, &["un2"]) || LATER.iter().any(|(ending, _)| has(name, &[ending]));
    let What::Additions { game: plain, .. } = &what else {
        return (what, None);
    };
    if marked.is_some() || names.iter().any(of_one) {
        return (what, None);
    }
    // Mods for the later engine may bring textures of the first one along.
    let later = names.iter().any(|name| has(name, SECOND_ENGINE))
        && !names.iter().any(|name| has(name, &["unr"]));
    if let Some(sure) = told.sure().filter(|game| !later || *game != "ut99") {
        return (parts_of(names, Some(sure), context), None);
    }
    let plain = plain.as_str();
    let (first, second) = (["unreal", "ut99"], ["ut2003", "ut2004"]);
    let two = if later || told.second_engine {
        second
    } else if told.first_engine || first.contains(&plain) {
        first
    } else {
        return (what, None);
    };
    let is = |game: &str| context.place(game).is_some();
    let other = |game: &str| if game == two[0] { two[1] } else { two[0] };
    let view = two
        .into_iter()
        .find(|game| context.in_view.as_deref() == Some(*game) && is(game));
    let plain = two
        .into_iter()
        .find(|game| *game == plain)
        .unwrap_or(two[1]);
    // Mods for 2004 were made with the tools of 2003, too. Then only a name
    // may tell.
    let named = |years: [&str; 2]| {
        let mut names = names.iter().map(|name| name.to_ascii_lowercase());
        names.any(|name| years.iter().any(|year| name.contains(year)))
    };
    let leans = match told.leans() {
        Some("ut2003") if named(["2k4", "2004"]) && !named(["2k3", "2003"]) => Some("ut2004"),
        leans => leans.filter(|game| two.contains(game)),
    };
    let read = if later {
        told.second_engine
    } else {
        told.first_engine || told.second_engine
    };
    // Every map for Unreal Tournament takes something of its own, so one that
    // takes only from Unreal is none, whatever page is open.
    let maps = names.iter().any(|name| has(name, &["unr"]));
    let game = match view {
        _ if maps && leans == Some("unreal") => "unreal",
        Some(view) if read => view,
        _ => leans.unwrap_or(plain),
    };
    let game = if read && !is(game) && is(other(game)) {
        other(game)
    } else {
        game
    };
    let agreed = view == Some(game) && leans == Some(game);
    let or = (is(game) && is(other(game)) && !agreed).then(|| other(game).to_owned());
    (parts_of(names, Some(game), context), or)
}

/// Says so where a find is for the other one of two games that are easily
/// mixed up than the one the user is looking at.
fn not_for(what: &What, or: Option<&str>, context: &Context) -> Option<Note> {
    let (What::Additions { game, .. }, Some(view)) = (what, context.in_view.as_deref()) else {
        return None;
    };
    let mixed_up = matches!(
        (view, game.as_str()),
        ("ut2003", "ut2004") | ("ut2004", "ut2003") | ("unreal", "ut99") | ("ut99", "unreal")
    );
    // Where the user can choose, the choice says it.
    (mixed_up && or.is_none() && context.place(view).is_some()).then(|| Note::NotFor {
        game: view.to_owned(),
    })
}

/// Maps and the like: which game they are for and how many there are.
/// `sure` is the game where that is known already.
fn parts_of(names: &[String], sure: Option<&'static str>, context: &Context) -> What {
    let is = |game: &str| context.place(game).is_some();
    let in_view = context.in_view.as_deref();
    let maps = names
        .iter()
        .filter(|name| has(name, &["unr", "ut2", "un2", "ut3"]));
    let later = LATER
        .iter()
        .find(|(ending, _)| names.iter().any(|name| has(name, &[ending])));
    // Code alone could be for any of them: then for the one looked at.
    let code = names.iter().all(|name| has(name, &["u", "int"]));
    let game = if let Some((_, game)) = later {
        game
    } else if names.iter().any(|name| has(name, &["un2"])) {
        "unreal2"
    } else if let Some(game) = sure {
        game
    } else if code && in_view == Some("ut3") && is("ut3") {
        "ut3"
    } else if names.iter().any(|name| has(name, SECOND_ENGINE)) {
        match in_view {
            Some(game @ ("ut2003" | "ut2004")) if is(game) => game,
            _ if is("ut2004") || !is("ut2003") => "ut2004",
            _ => "ut2003",
        }
    } else {
        let tournament = maps.clone().any(|name| {
            let name = name.to_ascii_lowercase();
            TOURNAMENT_MAPS.iter().any(|start| name.starts_with(start))
        });
        match in_view {
            _ if tournament => "ut99",
            Some(game @ ("unreal" | "ut99")) if is(game) => game,
            _ if is("ut99") || !is("unreal") => "ut99",
            _ => "unreal",
        }
    };
    What::Additions {
        game: game.to_owned(),
        maps: maps.count() as u32,
        files: names.len() as u32,
        installed: is(game),
    }
}

/// The game these are better textures for: one of the packs Deck16 offers, or
/// textures named like those of the game looked at. The game takes them in
/// place of its own by that name alone. All others, skins above all, would
/// only lie there unseen: they are mods.
fn better_textures(
    archive: &Path,
    packages: &[String],
    context: &Context,
    go_on: &mut dyn FnMut() -> bool,
) -> Option<String> {
    // Figures for a later game are mostly textures as well, whichever game
    // is looked at.
    let others = |name: &String| has(name, &["unr", "ut2", "un2"]) || has(name, SECOND_ENGINE);
    let textures: Vec<&String> = packages.iter().filter(|name| has(name, &["utx"])).collect();
    if textures.is_empty() || packages.iter().any(others) {
        return None;
    }
    let takes = |game: &&str| {
        context.hd_textures.iter().any(|one| one == game) && context.place(game).is_some()
    };
    if let Some(game) = packs::named(&file_name(archive)).filter(takes) {
        return Some(game.to_owned());
    }
    let game = context.in_view.as_deref().filter(takes)?;
    let own = textures
        .iter()
        .filter(|name| stock::has_textures(game, name));
    let same = own.count();
    // A pack may bring one or the other of its own along. Skins that go by
    // the name of the game's own are told by the index.
    let better = same * 2 >= textures.len() && mods::known_game(archive, go_on).is_none();
    better.then(|| game.to_owned())
}

/// What is in one archive.
fn look_archive(archive: &Path, context: &Context, go_on: &mut dyn FnMut() -> bool) -> Looked {
    let name = file_name(archive);
    let parts = volumes(archive);
    let whole = |what: What| Find {
        id: 0,
        name: name.clone(),
        inside: None,
        size: size_of(&parts),
        more: parts.len() as u32 - 1,
        usable: false,
        note: None,
        target: None,
        needs: 0,
        copies: None,
        with: None,
        unpacked: 0,
        entire: false,
        ready: false,
        copy: false,
        or: None,
        proven: false,
        xmp: false,
        folders: Vec::new(),
        what,
        source: Source::Packed {
            archive: archive.to_owned(),
            entries: Vec::new(),
        },
    };
    let limits = ExtractLimits::default();
    // Of a game of the PlayStation 3 only its description says something;
    // its other files are not looked into, however much they look like
    // discs.
    let mut wants = |name: &str, size: u64| {
        let in_game = name
            .split(['/', '\\'])
            .any(|part| part.eq_ignore_ascii_case("PS3_GAME"));
        let description = name
            .rsplit(['/', '\\'])
            .next()
            .is_some_and(|last| last.eq_ignore_ascii_case(recognise::PS3_DESCRIPTION));
        if in_game && !description {
            0
        } else {
            recognise::glance_wants(name, size)
        }
    };
    let Ok(mut listed) = list_archive(archive, &limits, &mut wants, go_on) else {
        return Looked::Finds(vec![Find {
            note: is_solid_rar(archive).then_some(Note::Solid),
            ..whole(What::Unknown)
        }]);
    };
    listed.retain(|file| !own::is_crack(&file.path));
    // Now it is known how much is in it.
    let mut unpacked: u64 = listed.iter().map(|file| file.size).sum();
    if unpacked == 0 && has(&name, &["exe"]) {
        unpacked = program::announced(archive).unwrap_or(0);
    }
    let whole = |what: What| Find {
        unpacked,
        ..whole(what)
    };
    // Games and system files for consoles, each one by itself.
    let mut finds = Vec::new();
    let mut labels = Vec::new();
    for Listed { path, size, start } in &listed {
        if has(path, &["gdi", "cue"]) {
            continue;
        }
        labels.extend(recognise::disc_label(start));
        let inner = path.rsplit(['/', '\\']).next().unwrap_or(path);
        if let Some(found) = recognise::glance(inner, *size, start.clone()) {
            let folder = recognise::console(&found) == Some(Console::PlayStation3);
            let mut find = whole(what_of(found));
            find.name = inner.to_owned();
            find.inside = Some(name.clone());
            find.size = *size;
            find.unpacked = *size;
            find.more = 0;
            let mut entries = vec![path.clone()];
            if folder {
                // A game of the PlayStation 3 is its whole folder.
                let Some(folder) = packed_folder(path, &listed) else {
                    continue;
                };
                let inside = |entry: &&Listed| entry.path.starts_with(&folder);
                entries = listed
                    .iter()
                    .filter(inside)
                    .map(|entry| entry.path.clone())
                    .collect();
                find.size = listed.iter().filter(inside).map(|entry| entry.size).sum();
                find.unpacked = find.size;
                find.more = entries.len() as u32 - 1;
                let last = folder
                    .trim_end_matches(['/', '\\'])
                    .rsplit(['/', '\\'])
                    .next();
                find.name = last
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&name)
                    .to_owned();
            }
            find.source = Source::Packed {
                archive: archive.to_owned(),
                entries,
            };
            finds.push(find);
        }
    }
    if !finds.is_empty() {
        // Beside them there may be more: a whole collection packed in one.
        let taken: Vec<&String> = finds
            .iter()
            .flat_map(|find| match &find.source {
                Source::Packed { entries, .. } => entries.iter().collect(),
                Source::Files(_) => Vec::new(),
            })
            .collect();
        let more = listed
            .iter()
            .any(|file| significant(&file.path) && !taken.contains(&&file.path));
        return match more {
            true => Looked::Open(finds, unpacked),
            false => Looked::Finds(finds),
        };
    }
    let names: Vec<&str> = listed.iter().map(|entry| entry.path.as_str()).collect();
    // Every game of the fourth engine has a program of the same name.
    let pre_alpha = || {
        names.iter().any(|path| {
            let path = path.replace('\\', "/").to_ascii_lowercase();
            path.contains("unrealtournament/content/paks/")
        })
    };
    let with_program = names
        .iter()
        .find_map(|path| game_with_program(path))
        .filter(|game| *game != "ut4" || pre_alpha());
    if let Some(game) = with_program {
        let (game, sure) = (game.to_owned(), true);
        // A disc may have the program as well, beside its setup.
        let disc = |path: &&str| last_name(path).eq_ignore_ascii_case("autorun.inf");
        return Looked::Finds(vec![Find {
            entire: true,
            ready: !names.iter().any(disc),
            ..whole(What::Game { game, sure })
        }]);
    }
    // Discs or setups of more games than one: each is looked at by itself.
    let mut games: Vec<&str> = names
        .iter()
        .filter(|path| significant(path))
        .flat_map(|path| {
            let mut parts = path.rsplit(['/', '\\']);
            let file = parts.next().unwrap_or(path);
            let stem = Path::new(file).file_stem().unwrap_or_default();
            [
                Some(stem.to_string_lossy().into_owned()),
                parts.next().map(str::to_owned),
            ]
        })
        .flatten()
        .filter_map(|name| game_named(&name))
        .collect();
    games.sort_unstable();
    games.dedup();
    if games.len() > 1 {
        return Looked::Open(vec![whole(What::Unknown)], unpacked);
    }
    let stem = |path: &str| {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        Path::new(name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let inner = |endings: &[&str]| names.iter().filter(|name| has(name, endings)).count();
    let discs = inner(IMAGES) + inner(ARCHIVES);
    // Recorded matches say what they are only when they are read. What is
    // packed with them, the map perhaps, is looked at beside them.
    if discs == 0 && inner(&["exe"]) == 0 && inner(demos::ENDINGS) > 0 {
        return Looked::Open(vec![whole(What::Unknown)], unpacked);
    }
    let mut packages: Vec<String> = names
        .iter()
        .filter(|name| is_part(name))
        .map(|name| last_name(name))
        .collect();
    // The name of the archive and of the discs in it, and what they call
    // themselves.
    let mut named = vec![stem(&name)];
    named.extend(labels);
    if discs > 0 || inner(&["exe"]) > 0 {
        let images = names.iter().filter(|name| has(name, IMAGES));
        named.extend(images.map(|name| stem(name)));
    }
    // Whether one of the archives in it is of the kind that stays closed.
    let mut solid = false;
    // A mod in a setup in an archive: the setup says what it is.
    if packages.is_empty() && discs == 0 && inner(&["exe"]) > 0 {
        packages.extend(packages_within(
            archive, &listed, ROUNDS, &is_part, &mut solid, go_on,
        ));
    }
    // Maps are often packed twice: a pack of packs. Discs are not looked
    // into here; they are unpacked when they are brought.
    let mut within = Vec::new();
    if inner(ARCHIVES) > 0 && inner(IMAGES) == 0 && inner(&["exe"]) == 0 {
        let wanted = |name: &str| is_part(name) || has(name, &["exe"]);
        within = packages_within(archive, &listed, ROUNDS, &wanted, &mut solid, go_on);
    }
    // Its name may only say which game it is for. One that is packed in it
    // comes with its program.
    let is_game = within.iter().any(|name| has(name, &["exe"]));
    within.retain(|name| is_part(name));
    if let Some(game) = named.iter().find_map(|name| game_named(name)) {
        let is_game = is_game || (within.is_empty() && !solid);
        if is_game && (discs > 0 || packages.is_empty()) {
            let (game, sure) = (game.to_owned(), true);
            return Looked::Finds(vec![Find {
                entire: discs == 0,
                ..whole(What::Game { game, sure })
            }]);
        }
    }
    packages.extend(within);
    if !packages.is_empty() {
        if let Some(game) = better_textures(archive, &packages, context, go_on) {
            return Looked::Finds(vec![whole(What::Textures { game })]);
        }
        let marked = marked_for(names.iter().copied());
        let told = told_in_archive(archive, &listed, unpacked, go_on);
        let (what, or) = parts_told(&packages, marked, told, context);
        let note = not_for(&what, or.as_deref(), context).or(solid.then_some(Note::Solid));
        return Looked::Finds(vec![Find {
            note,
            or,
            proven: proven(told, &what),
            xmp: told.xmp(),
            ..whole(what)
        }]);
    }
    // Archives in it that were too large to look into, discs nobody could
    // name, setups: unpacked, each of them says more.
    if names.iter().any(|name| significant(name)) {
        let what = match inner(CONSOLE_IMAGES) > 0 || discs > 0 {
            true => What::Disc,
            false => What::Unknown,
        };
        return Looked::Open(vec![whole(what)], unpacked);
    }
    if inner(CONSOLE_IMAGES) > 0 {
        return Looked::Finds(vec![whole(What::Disc)]);
    }
    if discs > 0 || inner(&["exe"]) > 0 {
        let files: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
        return Looked::Finds(vec![whole(match game_of(&named, &files, context) {
            What::Unknown if discs > 0 => What::Disc,
            what => what,
        })]);
    }
    Looked::Finds(vec![whole(What::Unknown)])
}

/// What a look into one archive came to.
enum Looked {
    /// All there is in it.
    Finds(Vec<Find>),
    /// More than one thing, or archives, discs or setups that say what they
    /// are only once unpacked: the archive is unpacked and looked at like a
    /// folder. The finds are what is known without that, for when there is
    /// no room for it; the number is how much it unpacks to.
    Open(Vec<Find>, u64),
}

/// A file in an archive that is something of its own: an archive, a disc,
/// a setup or a file of a console. Not what a Mac adds to an archive.
fn significant(path: &str) -> bool {
    let junk = path
        .split(['/', '\\'])
        .any(|part| part == "__MACOSX" || (part.starts_with('.') && part != "."));
    !junk && (has(path, ARCHIVES) || has(path, IMAGES) || has(path, &["exe", "pup", "dmg"]))
}

/// Unpacks an archive into a folder of Deck16's, to be looked at like a
/// folder. Archives Deck16 unpacked itself go once they are open. `None`:
/// no room for it, a failure, or the look was ended.
fn open(
    archive: &Path,
    unpacked: u64,
    context: &Context,
    now: &Looking,
    watch: &mut dyn FnMut(&Looking) -> bool,
) -> Option<PathBuf> {
    let room = context.opened_dir();
    fs::create_dir_all(&room).ok()?;
    let free = free_space(&room).unwrap_or(u64::MAX);
    // Where the archive does not say how much is in it, what is free decides.
    let most = match unpacked {
        0 => free.saturating_sub(SPARE_ROOM).min(OPEN_MOST),
        unpacked => unpacked.saturating_add(unpacked / 10 + 1024 * 1024),
    };
    if unpacked.saturating_add(SPARE_ROOM) > free || most == 0 {
        return None;
    }
    let folder = fresh_folder(&room, archive);
    let filling = crate::tidy::Filling::begin(&folder).ok()?;
    let limits = ExtractLimits {
        max_total_bytes: most,
        max_entries: OPEN_ENTRIES,
    };
    let mut told = now.clone();
    told.name = format!("{} …", now.name);
    let mut wanted = |path: &str| !path.split(['/', '\\']).any(|part| part == "__MACOSX");
    let done = extract_some(archive, &folder, &limits, &mut wanted, &mut |_| {
        watch(&told)
    });
    let ended = !watch(&told);
    filling.done();
    if done.is_err() || ended {
        let _ = crate::patient::remove_dir_all(&folder);
        return None;
    }
    if archive.starts_with(&room) {
        for part in volumes(archive) {
            let _ = fs::remove_file(part);
        }
    }
    Some(folder)
}

/// Takes away what earlier looks unpacked, once nothing can still need it.
fn forget_opened(context: &Context) {
    let young = std::time::Duration::from_secs(60 * 60);
    for entry in fs::read_dir(context.opened_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let age = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age > young) {
            let _ = crate::patient::remove_dir_all(entry.path());
        }
    }
}

/// Moves what a look unpacked and the user chose into Deck16's own folder
/// for console games, where it stays: a disc with its tracks, the folder of
/// a game of the PlayStation 3. Other files stay where they are. If it is
/// cancelled meanwhile, nothing of them is left there.
fn keep_opened(
    files: &[PathBuf],
    context: &Context,
    cancel: &Cancel,
) -> Result<Vec<PathBuf>, InstallError> {
    let room = context.opened_dir();
    let mut made = Vec::new();
    let kept = files
        .iter()
        .map(|file| {
            if !file.starts_with(&room) {
                return file.clone();
            }
            let mut kept = || -> Option<PathBuf> {
                let into = context.brought_dir();
                fs::create_dir_all(&into).ok()?;
                if file_name(file).eq_ignore_ascii_case(recognise::PS3_DESCRIPTION) {
                    let folder = recognise::playstation3_folder(file)?;
                    let moved = fresh_folder(&into, folder);
                    crate::patient::rename_unpacked(folder, &moved).ok()?;
                    made.push(moved.clone());
                    return Some(moved.join(file.strip_prefix(folder).ok()?));
                }
                let folder = fresh_folder(&into, file);
                fs::create_dir_all(&folder).ok()?;
                made.push(folder.clone());
                let mut beside = recognise::tracks(file).unwrap_or_default();
                beside.retain(|track| track != file && track.starts_with(&room));
                for track in beside {
                    let _ =
                        crate::patient::rename_unpacked(&track, folder.join(track.file_name()?));
                }
                let moved = folder.join(file.file_name()?);
                crate::patient::rename_unpacked(file, &moved).ok()?;
                Some(moved)
            };
            kept().unwrap_or_else(|| file.clone())
        })
        .collect();
    cancel.check().inspect_err(|_| {
        for folder in &made {
            let _ = crate::patient::remove_dir_all(folder);
        }
    })?;
    Ok(kept)
}

/// Whether a file is a map or another part of a game, by its ending.
fn is_part(name: &str) -> bool {
    let of = |all: &[(&str, &str)]| all.iter().any(|(ending, _)| has(name, &[ending]));
    umod::is_package(name) || of(PARTS) || of(LATER)
}

/// The name of a file in an archive without the folders it is in.
fn last_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

/// The maps and the like in the archives inside an archive, `rounds` deep:
/// the files whose names `wanted` says yes to. `solid` becomes true where
/// one of the archives is of the kind that cannot be opened.
/// To be read, those archives have to be unpacked: into a folder for
/// passing things, which is gone again when this returns. Where they are
/// too large for that, or there is no room, they are left alone.
fn packages_within(
    archive: &Path,
    listed: &[Listed],
    rounds: usize,
    wanted: &dyn Fn(&str) -> bool,
    solid: &mut bool,
    go_on: &mut dyn FnMut() -> bool,
) -> Vec<String> {
    static LOOKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let size: u64 = listed
        .iter()
        .filter(|file| has(&file.path, ARCHIVES) || has(&file.path, &["exe"]))
        .map(|file| file.size)
        .sum();
    let room = std::env::temp_dir();
    let tight = free_space(&room).is_some_and(|free| free < size.saturating_mul(2));
    if rounds == 0 || size > WITHIN || tight {
        return Vec::new();
    }
    let look = LOOKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let work = room.join(format!(
        "{}{}-{look}",
        crate::tidy::LOOK,
        std::process::id()
    ));
    let limits = ExtractLimits {
        max_total_bytes: WITHIN,
        ..ExtractLimits::default()
    };
    let mut found = Vec::new();
    let mut inner = |path: &str| has(path, ARCHIVES) || has(path, &["exe"]);
    if let Ok(report) = extract_some(archive, &work, &limits, &mut inner, &mut |_| go_on()) {
        for file in &report.files {
            let inner = work.join(&file.path);
            let is_program = has(&file.path, &["exe"]);
            if is_program && program::kind(&inner) != Some(Kinds::Readable) {
                continue;
            }
            let Ok(mut listed) = list_archive(&inner, &limits, &mut |_, _| 0, go_on) else {
                *solid |= is_solid_rar(&inner);
                continue;
            };
            listed.retain(|file| !own::is_crack(&file.path));
            // The setup or the patch of a game is no mod for it.
            if is_program
                && listed
                    .iter()
                    .any(|file| game_with_program(&file.path).is_some())
            {
                continue;
            }
            let parts = listed.iter().filter(|file| wanted(&file.path));
            found.extend(parts.map(|file| last_name(&file.path)));
            found.extend(packages_within(
                &inner,
                &listed,
                rounds - 1,
                wanted,
                solid,
                go_on,
            ));
        }
    }
    let _ = crate::patient::remove_dir_all(&work);
    found
}

/// Every file below a folder.
fn files_below(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut open = vec![folder.to_owned()];
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            // Not through links, which may lead in a circle.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                open.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// The folder of a game of the PlayStation 3 in an archive, as the beginning
/// of the paths in it, from the path of its description.
fn packed_folder(description: &str, listed: &[Listed]) -> Option<String> {
    let cut = |path: &str| path.rfind(['/', '\\']).map_or(0, |at| at + 1);
    let inner = &description[..cut(description)];
    let name = inner.trim_end_matches(['/', '\\']);
    if !name[cut(name)..].eq_ignore_ascii_case("PS3_GAME") {
        return None;
    }
    let outer = &name[..cut(name)];
    let mark = format!("{outer}PS3_DISC.SFB");
    let disc = listed
        .iter()
        .any(|entry| entry.path.eq_ignore_ascii_case(&mark));
    Some(if disc { outer } else { inner }.to_owned())
}

/// Numbers the finds, puts those for one game together and says where each
/// one goes.
/// The makers release a patch once for 32 bits and once for 64. The game that
/// Deck16 lays has 32, and what goes into it as well: where both were brought,
/// only the first is offered. Unreal's comes in one.
fn of_two_builds(finds: &mut Vec<Find>) {
    let wide = |find: &Find| {
        let name = find.name.to_ascii_lowercase();
        ["amd64", "x64", "win64", "arm64"]
            .iter()
            .any(|word| name.contains(word))
    };
    let plain: Vec<What> = finds
        .iter()
        .filter(|find| matches!(find.what, What::NewerPatch { .. }) && !wide(find))
        .map(|find| find.what.clone())
        .collect();
    finds.retain(|find| !(wide(find) && plain.contains(&find.what)));
}

fn finish(mut finds: Vec<Find>, context: &Context) -> Vec<Find> {
    of_two_builds(&mut finds);
    let mut all: Vec<Find> = Vec::new();
    let consoles = Consoles::load(&context.data_dir);
    for mut find in finds {
        let packed = matches!(find.source, Source::Packed { .. });
        // One of two copies of a disc is enough to install the game from.
        let again = all.iter().any(|before| before.what == find.what);
        if let What::Download { installs, .. } = &mut find.what {
            *installs &= !again;
        }
        // What is in an archive is larger than the archive; where that is
        // not known, the archive is the least it can be.
        let content = if packed {
            find.unpacked.max(find.size)
        } else {
            find.size
        };
        let (needs, with) = match &find.what {
            What::Game { game, .. } => {
                // Unpacked first if it is packed, and then set up, which
                // takes its size and half of it again for a while.
                let unpacking = if packed { content } else { 0 };
                let wine = crate::wine::to_fetch(game, &play::environment);
                let needs = if packed && find.ready {
                    // It is only moved from there. That much has to be free
                    // before an archive is unpacked at all.
                    content.max(find.size + find.size / 2)
                } else {
                    unpacking + content + content / 2
                };
                (needs, wine)
            }
            What::Textures { .. } | What::Additions { .. } | What::Recording { .. } => {
                (content, None)
            }
            What::ConsoleGame { title, .. } => {
                let emulator = crate::emulator::set_up::to_fetch(title, &context.data_dir);
                (if packed { content } else { 0 }, emulator)
            }
            // The archive says neither; unpacked it is three times as large.
            // On another disk than the one that is compared with. There it is
            // looked for when it is laid.
            What::NewerPatch { game, .. } => {
                let disk = |path: &Path| {
                    path.components()
                        .next()
                        .map(|part| part.as_os_str().to_owned())
                };
                let there = context
                    .place(game)
                    .map(|game| disk(&game.place.install_dir));
                let elsewhere = there.is_some_and(|there| there != disk(&context.data_dir));
                (if elsewhere { 0 } else { find.size * 4 }, None)
            }
            What::Trial { title, .. } => (Port::tried_space(title).max(find.size), None),
            What::Disc | What::System { .. } if packed => (content, None),
            What::Download {
                installs: true,
                sha256,
                ..
            } => (context.disc(sha256).map_or(0, |disc| disc.space), None),
            _ => (0, None),
        };
        find.needs = needs;
        find.copies = match (&find.what, &find.source) {
            (What::ConsoleGame { .. } | What::System { .. }, Source::Files(files)) => files
                .first()
                .filter(|file| {
                    !file.starts_with(context.opened_dir())
                        && !same_drive(file, &context.data_dir)
                        && !context.has_copy(&consoles, &find.what, files)
                })
                .map(|_| find.size),
            _ => None,
        };
        find.with = with.map(|(name, bytes)| Shared { name, bytes });
        // Several archives with the discs of one game are one game. Two
        // copies of it are not: one of them is enough.
        if let What::Game { game, sure } = &find.what {
            let same = all.iter_mut().find(|before| {
                matches!(&before.what, What::Game { game: theirs, .. } if theirs == game)
                    && belong_together(before, &find)
            });
            if let Some(before) = same {
                before.needs += find.needs;
                before.size += find.size;
                before.more += find.more + 1;
                if let What::Game { sure: theirs, .. } = &mut before.what {
                    *theirs |= *sure;
                }
                let mut files = before.source.files();
                files.extend(find.source.files());
                before.source = Source::Files(files);
                continue;
            }
        }
        (find.usable, find.target) = match &find.what {
            What::Game { game, .. } => (
                context.can_bring(game) && context.place(game).is_none(),
                play::own_place(game, &play::environment),
            ),
            What::Textures { game } => (
                true,
                context
                    .place(game)
                    .map(|game| crate::style::hd_folder(&game.place)),
            ),
            What::Additions {
                game, installed, ..
            } => (
                {
                    let lacks = *installed && find.xmp && folder_for(game, true, context).is_none();
                    if lacks {
                        find.note = Some(Note::NeedsXmp);
                    }
                    *installed && !lacks
                },
                folder_for(game, find.xmp, context),
            ),
            What::Recording {
                game,
                installed,
                there,
                ..
            } => {
                let here = context.place(game);
                let keeps = here.and_then(demos::at);
                // The game is here, only what records in it is not.
                if here.is_some() && keeps.is_none() {
                    find.note = Some(Note::NeedsXmp);
                }
                (
                    *installed && !*there,
                    keeps.and_then(|installed| demos::folder(game, &installed.place)),
                )
            }
            What::ConsoleGame { .. } | What::System { .. } | What::Disc => {
                (true, packed.then(|| context.brought_dir()))
            }
            What::Download { sha256, .. } => {
                let known = context.known.iter().find(|known| known.sha256 == *sha256);
                let systems = known.map(|known| known.systems.clone()).unwrap_or_default();
                let here = systems.is_empty() || systems.contains(&Os::current());
                if !here {
                    find.note = Some(Note::OtherSystem { systems });
                }
                (here, None)
            }
            What::Trial { .. } => (true, None),
            What::NewerPatch { game, .. } => {
                // The files of a game that is open cannot be changed.
                (context.place(game).is_some_and(|game| !game.running), None)
            }
            What::OtherGame { .. } | What::Unknown => (false, None),
        };
        all.push(find);
    }
    // Of several copies of a game the one that is all there goes first, as
    // it needs no discs to be changed. The others are there to choose.
    for index in 0..all.len() {
        let What::Game { game, .. } = all[index].what.clone() else {
            continue;
        };
        let same =
            |find: &&Find| matches!(&find.what, What::Game { game: theirs, .. } if *theirs == game);
        let copies: Vec<u32> = all.iter().filter(same).map(rank).collect();
        let earlier = all[..index].iter().filter(same).count();
        let best = copies
            .iter()
            .position(|rank| Some(rank) == copies.iter().min());
        all[index].copy = best != Some(earlier);
    }
    // What can be used comes first, and of that the ports last: they take
    // longest to set up, and the games are to be there soon.
    all.sort_by_key(|find| {
        let port = matches!(&find.what, What::ConsoleGame { title, .. } if Port::for_title(title).is_some());
        (!find.usable, port)
    });
    for (id, find) in all.iter_mut().enumerate() {
        find.id = id as u32;
    }
    all
}

/// How much there is to do with a copy of a game; the least is best.
fn rank(find: &Find) -> u32 {
    u32::from(!find.entire)
}

/// Whether two finds for one game are parts of one copy, its discs, and not
/// two copies of it.
fn belong_together(one: &Find, other: &Find) -> bool {
    if one.entire || other.entire {
        return false;
    }
    let numbers = |find: &Find| -> Vec<u32> {
        let files = find.source.files();
        files.iter().filter_map(|file| disc_number(file)).collect()
    };
    let (ours, theirs) = (numbers(one), numbers(other));
    if ours.is_empty() && theirs.is_empty() {
        // Without any number, what is as large as a DVD is a whole game.
        return one.size.min(other.size) < 2_000_000_000;
    }
    !ours.iter().any(|number| theirs.contains(number))
}

/// Which disc a file is, by its name or that of its folder: "CD2", "Disc 1".
pub(crate) fn disc_number(file: &Path) -> Option<u32> {
    let number = |name: &str| {
        let name = name.to_ascii_lowercase();
        ["disc", "disk", "cd", "dvd"].iter().find_map(|word| {
            name.match_indices(word).find_map(|(at, word)| {
                let rest = name[at + word.len()..].trim_start_matches([' ', '_', '-', '.', '#']);
                let digits =
                    rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                rest[..digits]
                    .parse()
                    .ok()
                    .filter(|number| (1..20).contains(number))
            })
        })
    };
    let folder = file.parent().and_then(Path::file_name);
    number(&file.file_stem()?.to_string_lossy()).or_else(|| number(&folder?.to_string_lossy()))
}

impl Source {
    /// The files to hand on as they are: the archive itself for packed ones.
    fn files(&self) -> Vec<PathBuf> {
        match self {
            Source::Files(files) => files.clone(),
            Source::Packed { archive, .. } => vec![archive.clone()],
        }
    }
}

/// What became of the chosen finds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Brought {
    /// Games to install now, with the files for it.
    pub games: Vec<(String, Vec<PathBuf>)>,
    /// Games to install now from a disc that is remembered.
    pub from_discs: Vec<String>,
    /// Titles for consoles that got something.
    pub titles: Vec<String>,
    /// Maps and the like that are in their game now, by game.
    pub added: BTreeMap<String, u32>,
    /// Those for the library of mods, see [`Context::library`].
    pub mods: Vec<mods::Own>,
    /// Recorded matches that are among those of their game now, by game.
    pub recordings: BTreeMap<String, u32>,
    /// Those that were there already and stayed as they were.
    pub kept: u32,
    /// Names of finds that turned out to be nothing Deck16 knows.
    pub nothing: Vec<String>,
    /// Games with a newer patch now, and which.
    pub patches: Vec<(String, String)>,
    /// Files Deck16 will use from where they are and not fetch.
    pub remembered: u32,
}

/// Puts the chosen finds where they belong. Games for Windows are only
/// handed back: installing them is a step of its own. With `copy`, what is
/// for a console and lies on another drive is copied, see [`Find::copies`].
pub fn bring(
    finds: &[Find],
    chosen: &[u32],
    copy: bool,
    context: &Context,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<Brought, InstallError> {
    let mut chosen: Vec<&Find> = finds
        .iter()
        .filter(|find| find.usable && chosen.contains(&find.id))
        .collect();
    chosen.sort_by_key(|find| find.copy);
    // Only what has to be unpacked or copied takes time.
    let slow = |find: &&&Find| {
        !matches!(find.what, What::Game { .. } | What::Textures { .. })
            && (find.target.is_some()
                || matches!(find.source, Source::Packed { .. })
                || matches!(find.what, What::Trial { .. })
                || (copy && find.copies.is_some()))
    };
    let total: u64 = chosen.iter().filter(slow).map(|find| find.size).sum();
    let mut before = 0;
    let mut brought = Brought::default();
    let before_all = Consoles::load(&context.data_dir);
    let mut consoles = before_all.clone();
    let in_view = context.in_view.as_deref();
    for find in &chosen {
        cancel.check()?;
        let mut watch = |read: u64| {
            let done = (before + read.min(find.size)).min(total);
            tell(Progress {
                step: Step::Unpack,
                done,
                total,
                overall: (done as f64 / total.max(1) as f64 * 1000.0) as u32,
            });
            cancel.check().is_ok()
        };
        match (&find.what, &find.source) {
            (What::Game { game, .. } | What::Textures { game }, source) => {
                let files = source.files();
                match brought.games.iter_mut().find(|(known, _)| known == game) {
                    // One copy of a game is enough, whoever chose two.
                    Some(_) if matches!(find.what, What::Game { .. }) => {}
                    Some((_, known)) => known.extend(files),
                    None => brought.games.push((game.clone(), files)),
                }
                continue;
            }
            (What::Additions { game, .. }, source) if context.library && mods::possible(game) => {
                let stem = Path::new(&find.name).file_stem().unwrap_or_default();
                brought.mods.push(mods::Own {
                    game: game.clone(),
                    name: stem.to_string_lossy().into_owned(),
                    files: source.files(),
                    packed: matches!(source, Source::Packed { .. }),
                    folders: find.folders.clone(),
                    sure: find.proven,
                });
                continue;
            }
            (What::Additions { game, .. }, source) => {
                let Some(place) = folder_for(game, find.xmp, context) else {
                    continue;
                };
                let work = context.data_dir.join("dropped");
                let (added, kept) = add_parts(source, &place, &work, &mut watch);
                let _ = crate::patient::remove_dir_all(&work);
                cancel.check()?;
                let (added, kept) = (added?, kept);
                *brought.added.entry(game.clone()).or_default() += added;
                brought.kept += kept;
            }
            (What::Recording { game, .. }, source) => {
                let Some(place) = context.place(game).and_then(demos::at) else {
                    continue;
                };
                let folder = demos::folder(game, &place.place).unwrap_or_default();
                for file in source.files() {
                    let taken =
                        demos::take(game, &place.place, &file).map_err(write_error(&folder))?;
                    match taken.fresh {
                        true => *brought.recordings.entry(game.clone()).or_default() += 1,
                        false => brought.kept += 1,
                    }
                }
            }
            (What::Download { sha256, .. }, source) => {
                let own: Vec<(String, PathBuf)> = keep_opened(&source.files(), context, cancel)?
                    .into_iter()
                    .map(|file| (sha256.clone(), file))
                    .collect();
                known::remember(&context.data_dir, &own).map_err(write_error(&context.data_dir))?;
                brought.remembered += 1;
                if let Some(disc) = context.disc(sha256) {
                    if !brought.from_discs.contains(&disc.game) {
                        brought.from_discs.push(disc.game.clone());
                    }
                }
                continue;
            }
            (What::NewerPatch { game, patch, .. }, source) => {
                let (Some(installed), Some(archive)) = (context.place(game), source.files().pop())
                else {
                    continue;
                };
                patch_trial::take(patch, &archive, &installed.place, cancel, &mut watch)?;
                brought.patches.push((game.clone(), patch.version.clone()));
            }
            (What::Trial { title, release, .. }, source) => {
                let from = source.files().pop().unwrap_or_default();
                trial::take(release, &from, &context.data_dir, cancel, &mut watch)?;
                Consoles::change(&context.data_dir, |now| now.choose_port(title, true))
                    .map_err(write_error(&context.data_dir))?;
                brought.titles.push(title.clone());
            }
            (What::ConsoleGame { title, .. }, Source::Files(files))
                if context.has_copy(&consoles, &find.what, files) =>
            {
                brought.titles.push(title.clone());
            }
            (_, Source::Files(files)) if copy && find.copies.is_some() => {
                let into = context.brought_dir();
                let needed = find.size;
                match free_space(&into) {
                    Some(free) if free < needed => {
                        return Err(InstallError::NoSpace { needed, free })
                    }
                    _ => {}
                }
                let mut taken = None;
                for file in files {
                    let (folder, parts) = parts_of_console(file, &into);
                    let filling =
                        crate::tidy::Filling::begin(&folder).map_err(write_error(&into))?;
                    let copied = copy_parts(&parts, &folder, &mut watch);
                    let taken_now = copied
                        .is_ok()
                        .then(|| consoles.take(std::slice::from_ref(&folder), in_view));
                    let title = match taken_now.flatten() {
                        Some(Taken::For(title)) => Some(title),
                        _ => None,
                    };
                    if title.is_none() {
                        let _ = crate::patient::remove_dir_all(&folder);
                    }
                    filling.done();
                    copied?;
                    taken = taken.or(title);
                }
                match taken {
                    Some(title) => brought.titles.push(title),
                    None => brought.nothing.push(find.name.clone()),
                }
            }
            (_, Source::Files(files)) => {
                let kept = keep_opened(files, context, cancel)?;
                match consoles.take(&kept, in_view) {
                    Some(Taken::For(title)) => brought.titles.push(title),
                    _ => brought.nothing.push(find.name.clone()),
                }
            }
            (_, Source::Packed { archive, entries }) => {
                let folder = fresh_folder(&context.brought_dir(), archive);
                // Killed in the middle, half a game would lie there for good.
                let filling = crate::tidy::Filling::begin(&folder)
                    .map_err(write_error(&context.brought_dir()))?;
                let taken = unpack_for_console(
                    archive,
                    entries,
                    &folder,
                    &mut consoles,
                    in_view,
                    &mut watch,
                );
                // Nothing in it, a failure, or stopped by the user: what is
                // there so far goes again.
                if cancel.check().is_err() || !matches!(taken, Ok(Some(_))) {
                    let _ = crate::patient::remove_dir_all(&folder);
                }
                filling.done();
                cancel.check()?;
                match taken {
                    Ok(Some(title)) => brought.titles.push(title),
                    Ok(None) => brought.nothing.push(find.name.clone()),
                    Err(error) => return Err(error),
                }
            }
        }
        before += find.size;
    }
    brought.titles.dedup();
    if !brought.titles.is_empty() {
        // Copying takes minutes, and the user may have changed something.
        Consoles::change(&context.data_dir, |now| {
            now.take_over(&consoles, &before_all);
        })
        .map_err(write_error(&context.data_dir))?;
    }
    Ok(brought)
}

/// Where a game or a system file for a console is copied to, and its files,
/// each with its place in that folder: a disc with its tracks, the whole
/// folder of a game of the PlayStation 3.
fn parts_of_console(file: &Path, into: &Path) -> (PathBuf, Vec<(PathBuf, PathBuf)>) {
    if let Some(game) = recognise::playstation3_folder(file) {
        // A folder that is only called PS3_GAME says nothing about the game.
        let named = match file_name(game).eq_ignore_ascii_case("PS3_GAME") {
            true => game.parent().unwrap_or(game),
            false => game,
        };
        let folder = fresh_folder(into, Path::new(&format!("{}.x", file_name(named))));
        let above = game.parent().unwrap_or(game);
        let parts = files_below(game)
            .into_iter()
            .filter_map(|part| {
                let place = part.strip_prefix(above).ok()?.to_owned();
                Some((part, place))
            })
            .collect();
        return (folder, parts);
    }
    let mut files = vec![file.to_owned()];
    if has(&file_name(file), &["gdi", "cue"]) {
        files.extend(recognise::tracks(file).unwrap_or_default());
    }
    files.dedup();
    let parts = files
        .into_iter()
        .map(|part| {
            let name = PathBuf::from(file_name(&part));
            (part, name)
        })
        .collect();
    (fresh_folder(into, file), parts)
}

/// Copies files into a folder, piece by piece, so that it can be stopped.
fn copy_parts(
    parts: &[(PathBuf, PathBuf)],
    folder: &Path,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<(), InstallError> {
    let unreadable = |path: &Path, source| InstallError::Read {
        path: path.to_owned(),
        source,
    };
    let mut piece = vec![0; 1024 * 1024];
    let mut done = 0;
    for (from, place) in parts {
        let to = folder.join(place);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(write_error(parent))?;
        }
        let mut source = fs::File::open(from).map_err(|error| unreadable(from, error))?;
        let mut target = fs::File::create(&to).map_err(write_error(&to))?;
        loop {
            let read = match source.read(&mut piece) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(unreadable(from, error)),
            };
            target.write_all(&piece[..read]).map_err(write_error(&to))?;
            done += read as u64;
            if !watch(done) {
                return Err(InstallError::Cancelled);
            }
        }
    }
    Ok(())
}

/// A folder that is not there yet, named after an archive.
fn fresh_folder(parent: &Path, archive: &Path) -> PathBuf {
    let stem = archive.file_stem().unwrap_or_default().to_string_lossy();
    let stem: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(60)
        .collect();
    (0..)
        .map(|n| match n {
            0 => parent.join(&stem),
            n => parent.join(format!("{stem} {n}")),
        })
        .find(|folder| folder.symlink_metadata().is_err())
        .unwrap_or_else(|| parent.join(stem))
}

fn enough_space(folder: &Path, files: &[PathBuf]) -> Result<(), InstallError> {
    let needed = size_of(files) * 3 / 2;
    match free_space(folder) {
        Some(free) if free < needed => Err(InstallError::NoSpace { needed, free }),
        _ => Ok(()),
    }
}

/// Unpacks a game or a system file for a console into a folder of Deck16
/// and remembers it. `None`: there was nothing in it after all.
fn unpack_for_console(
    archive: &Path,
    entries: &[String],
    folder: &Path,
    consoles: &mut Consoles,
    in_view: Option<&str>,
    watch: &mut dyn FnMut(u64) -> bool,
) -> Result<Option<String>, InstallError> {
    // A disc can be several files that lie side by side.
    let beside: Vec<&str> = entries
        .iter()
        .map(|entry| {
            entry
                .rsplit_once(['/', '\\'])
                .map_or("", |(folder, _)| folder)
        })
        .collect();
    let mut wanted = |path: &str| {
        let folder = path
            .rsplit_once(['/', '\\'])
            .map_or("", |(folder, _)| folder);
        entries.is_empty() || beside.contains(&folder)
    };
    let limits = ExtractLimits::default();
    let mut todo = vec![archive.to_owned()];
    for round in 0..ROUNDS {
        let mut next = Vec::new();
        for (i, archive) in todo.iter().enumerate() {
            enough_space(folder, &volumes(archive))?;
            let into = match round {
                0 => folder.to_owned(),
                _ => folder.join(format!("{round}-{i}")),
            };
            let mut all = |_: &str| true;
            let wanted: &mut dyn FnMut(&str) -> bool = match round {
                0 => &mut wanted,
                _ => &mut all,
            };
            extract_some(archive, &into, &limits, wanted, watch)?;
            if round > 0 {
                // It was unpacked by us, and is not needed twice.
                let _ = fs::remove_file(archive);
            }
            if let Some(Taken::For(title)) = consoles.take(std::slice::from_ref(&into), in_view) {
                return Ok(Some(title));
            }
            next.extend(
                with_folders(&[into])
                    .into_iter()
                    .filter(|file| is_archive(file)),
            );
        }
        if next.is_empty() {
            break;
        }
        todo = next;
    }
    Ok(None)
}

/// Puts maps and the like into the folders of a game. Answers with how many
/// went in, and how many were there already and stayed.
fn add_parts(
    source: &Source,
    game: &Path,
    work: &Path,
    watch: &mut dyn FnMut(u64) -> bool,
) -> (Result<u32, InstallError>, u32) {
    let mut kept = 0;
    let mut add = || {
        let files = match source {
            Source::Files(files) => files.clone(),
            Source::Packed { archive, .. } => {
                let _ = crate::patient::remove_dir_all(work);
                enough_space(work, &volumes(archive))?;
                let mut wanted =
                    |path: &str| is_part(path) || has(path, ARCHIVES) || has(path, &["exe"]);
                let limits = ExtractLimits::default();
                extract_some(archive, work, &limits, &mut wanted, watch)?;
                // The archives that were in it, and those in them: each is
                // unpacked beside the others and then gone.
                for round in 1..=ROUNDS {
                    let inner = files_below(work).into_iter().filter(|file| {
                        has(&file_name(file), ARCHIVES)
                            || (has(&file_name(file), &["exe"])
                                && program::kind(file) == Some(Kinds::Readable))
                    });
                    for (i, inner) in inner.enumerate() {
                        let into = work.join(format!("{round}-{i}"));
                        enough_space(work, std::slice::from_ref(&inner))?;
                        // One that cannot be read holds no maps for us.
                        let mut go_on = |_: u64| watch(u64::MAX);
                        let _ = extract_some(&inner, &into, &limits, &mut wanted, &mut go_on);
                        let _ = fs::remove_file(&inner);
                    }
                }
                files_below(work)
            }
        };
        let moved = matches!(source, Source::Packed { .. });
        let mut added = 0;
        let mut done = 0;
        for file in files {
            let name = file_name(&file);
            let Some((_, part)) = PARTS.iter().find(|(ending, _)| has(&name, &[ending])) else {
                continue;
            };
            // However the folder is written: there is only one.
            let folder = fs::read_dir(game)
                .into_iter()
                .flatten()
                .flatten()
                .find(|entry| entry.file_name().eq_ignore_ascii_case(part))
                .map_or_else(|| game.join(part), |entry| entry.path());
            fs::create_dir_all(&folder).map_err(write_error(&folder))?;
            if disc::entry(&folder, &name).is_some() {
                kept += 1;
                continue;
            }
            let target = folder.join(&name);
            let laid = moved.then(|| crate::patient::rename_unpacked(&file, &target));
            if let Some(Err(error)) = &laid {
                if error.kind() == std::io::ErrorKind::Interrupted {
                    return Err(InstallError::Cancelled);
                }
            }
            if !matches!(laid, Some(Ok(()))) {
                fs::copy(&file, &target).map_err(write_error(&target))?;
                if !moved {
                    done += fs::metadata(&target).map_or(0, |file| file.len());
                    if !watch(done) {
                        let _ = fs::remove_file(&target);
                        return Err(InstallError::Cancelled);
                    }
                }
            }
            added += 1;
        }
        Ok(added)
    };
    let added = add();
    (added, kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::{solid_rar, stored_rar};

    fn put(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn pack(folder: &Path, archive: &Path, kind: &str) {
        let done = std::process::Command::new("tar")
            .args(["--format", kind, "-cf"])
            .arg(archive)
            .arg("-C")
            .arg(folder)
            .arg(".")
            .status();
        assert!(done.is_ok_and(|status| status.success()));
    }

    fn context(dir: &Path, in_view: Option<&str>, installed: &[&str]) -> Context {
        Context {
            in_view: in_view.map(str::to_owned),
            on_page: in_view.is_some(),
            installed: installed
                .iter()
                .map(|game| Installed {
                    game: (*game).to_owned(),
                    version: None,
                    complete: true,
                    running: false,
                    needs_key: false,
                    takes_key: false,
                    tried: None,
                    extras: Vec::new(),
                    place: play::Place {
                        install_dir: dir.join(game),
                        data_dir: dir.join(game),
                        executable: dir.join(game).join("program"),
                        settings: None,
                    },
                })
                .collect(),
            hd_textures: Vec::new(),
            data_dir: dir.join("deck16"),
            known: Vec::new(),
            discs: Vec::new(),
            library: false,
        }
    }

    #[test]
    fn a_port_made_for_another_system_can_be_tried_where_ports_run() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        put(&from.join("ucc2_recomp.exe"), b"port");
        let archive = dir.path().join("UC2Recomp-v9.9.9-Windows-x64.tar");
        pack(&from, &archive, "ustar");
        let seen = |systems: &[Os]| {
            let mut context = context(dir.path(), None, &[]);
            context.known = vec![Known {
                name: file_name(&archive),
                size: fs::metadata(&archive).unwrap().len(),
                sha256: known::sha256_of(&archive, &mut || true).unwrap().unwrap(),
                part: Part::Emulator,
                of: "uc2-recomp".to_owned(),
                systems: systems.to_vec(),
                preview: false,
            }];
            let finds = look_files(std::slice::from_ref(&archive), &context, 0, &mut |_| true);
            let finds = finish(finds, &context);
            matches!(&finds[0].what, What::Trial { title, .. } if title == "uc2")
        };
        let other = if cfg!(windows) {
            Os::Macos
        } else {
            Os::Windows
        };
        assert_eq!(seen(&[other]), trial::POSSIBLE);
        // The one Deck16 installs here is no other release.
        assert!(!seen(&[Os::current()]));
    }

    #[test]
    fn an_archive_the_index_knows_is_for_the_game_it_says() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        // By its name this map is for Unreal Tournament.
        put(&from.join("Maps/DM-Old.unr"), b"map");
        let archive = dir.path().join("old.tar");
        pack(&from, &archive, "ustar");
        let seen = |here: &[&str], theirs: Option<&str>| {
            let context = context(dir.path(), None, here);
            let mut finds = look_files(std::slice::from_ref(&archive), &context, 0, &mut |_| true);
            name_known_games(&mut finds, &context, &mut |asked| {
                assert_eq!(asked, archive);
                theirs.map(str::to_owned)
            });
            let finds = finish(finds, &context);
            let What::Additions { game, .. } = &finds[0].what else {
                panic!("{:?}", finds[0].what);
            };
            (game.clone(), finds[0].usable)
        };
        let is = |game: &str, usable| (game.to_owned(), usable);
        assert_eq!(seen(&["unreal", "ut99"], None), is("ut99", true));
        assert_eq!(
            seen(&["unreal", "ut99"], Some("unreal")),
            is("unreal", true)
        );
        // It could not be chosen at all before.
        assert_eq!(seen(&["unreal"], None), is("ut99", false));
        assert_eq!(seen(&["unreal"], Some("unreal")), is("unreal", true));
        // For a game that is not here the names decide, as they did.
        assert_eq!(seen(&["ut99"], Some("unreal")), is("ut99", true));
    }

    fn boot_rom() -> Vec<u8> {
        let mut rom = vec![0; 512];
        rom[..2].copy_from_slice(&[0x33, 0xc0]);
        rom[510..].copy_from_slice(&[0x02, 0xee]);
        rom
    }

    fn dreamcast_disc() -> Vec<u8> {
        let mut disc = vec![0; 4096];
        disc[..15].copy_from_slice(b"SEGA SEGAKATANA");
        disc[128..145].copy_from_slice(b"UNREAL TOURNAMENT");
        disc
    }

    #[test]
    fn a_look_says_how_far_it_is_and_can_be_ended() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
            put(&dir.path().join("mine").join(name), b"nothing known");
        }
        let context = context(dir.path(), None, &[]);
        let files = [dir.path().join("mine")];
        let mut told = Vec::new();
        let finds = look_and_tell(&files, &context, &mut |now| {
            told.push(now.clone());
            true
        });
        assert_eq!(finds.len(), 4);
        let at: Vec<u32> = told.iter().map(|now| now.file).collect();
        assert_eq!(at, [1, 2, 3, 4]);
        assert!(told.iter().all(|now| now.files == 4 && now.overall < 1000));
        assert!(told
            .windows(2)
            .all(|pair| pair[0].overall < pair[1].overall));
        assert_eq!(told[2].name, "c.txt");

        // Ended at the second file: nothing after it is looked at.
        let mut asked = 0;
        look_and_tell(&files, &context, &mut |_| {
            asked += 1;
            asked < 2
        });
        assert_eq!(asked, 2);
    }

    #[test]
    fn what_is_in_an_archive_is_listed_before_anything_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let packed = dir.path().join("packed");
        put(
            &packed.join("Unreal Tournament/disc.bin"),
            &dreamcast_disc(),
        );
        put(&packed.join("Unreal Tournament/readme.txt"), b"hello");
        put(&packed.join("bios/mcpx_1.0.bin"), &boot_rom());
        for kind in ["zip", "7zip", "ustar"] {
            let archive = dir.path().join(format!("things.{kind}"));
            pack(&packed, &archive, kind);
            let archive = match kind {
                "7zip" => dir.path().join("things.7z"),
                "ustar" => dir.path().join("things.tar"),
                _ => archive,
            };
            let _ = crate::patient::rename(dir.path().join(format!("things.{kind}")), &archive);
            let context = context(dir.path(), None, &[]);
            let finds = look(std::slice::from_ref(&archive), &context, &mut || true);
            let mut whats: Vec<&What> = finds.iter().map(|find| &find.what).collect();
            whats.sort_by_key(|what| matches!(what, What::System { .. }));
            assert_eq!(
                whats,
                [
                    &What::ConsoleGame {
                        title: "dc".to_owned(),
                        console: Console::Dreamcast
                    },
                    &What::System {
                        file: SystemFile::XboxBootRom
                    },
                ],
                "{kind}"
            );
            assert!(finds
                .iter()
                .all(|find| find.usable && find.inside.is_some()));
            assert!(
                !context.data_dir.exists(),
                "{kind}: nothing is written by looking"
            );

            // Bringing unpacks them into the folder of Deck16 and remembers them.
            let ids: Vec<u32> = finds.iter().map(|find| find.id).collect();
            let cancel = Cancel::default();
            let brought = bring(&finds, &ids, false, &context, &cancel, &mut |_| {}).unwrap();
            assert!(brought.titles.contains(&"dc".to_owned()), "{kind}");
            let consoles = Consoles::load(&context.data_dir);
            let titles = consoles.titles(&context.data_dir);
            if let Some(title) = titles.iter().find(|title| title.title == "dc") {
                assert_eq!(title.game.as_deref(), Some("disc.bin"), "{kind}");
            }
            assert!(archive.is_file(), "{kind}: the user's file stays");
            fs::remove_dir_all(&context.data_dir).unwrap();
        }
    }

    #[test]
    fn a_game_of_the_playstation_3_is_its_whole_folder() {
        use crate::emulator::recognise::tests::description;
        let dir = tempfile::tempdir().unwrap();
        let game = dir
            .path()
            .join("brought/PS3/Unreal Tournament III (Europe)");
        put(&game.join("PS3_DISC.SFB"), b".SFB");
        let ours = description("DG", "BLES00200", "Unreal Tournament 3");
        put(&game.join("PS3_GAME/PARAM.SFO"), &ours);
        put(
            &game.join("PS3_GAME/USRDIR/EBOOT.BIN"),
            b"SCE\0 the program",
        );
        put(
            &game.join("PS3_GAME/USRDIR/UTGAME/COOKEDPS3/CORE.XXX"),
            &[7; 5000],
        );
        let wanted = What::ConsoleGame {
            title: "ut3ps3".to_owned(),
            console: Console::PlayStation3,
        };

        // As it lies there: one find, and it stays where it is.
        let context = context(dir.path(), None, &[]);
        let finds = look(&[dir.path().join("brought")], &context, &mut || true);
        assert_eq!(finds.len(), 1, "{finds:?}");
        assert_eq!((&finds[0].what, finds[0].more), (&wanted, 3));
        assert_eq!(finds[0].name, "Unreal Tournament III (Europe)");
        assert!(finds[0].usable && finds[0].target.is_none());
        let cancel = Cancel::default();
        let brought = bring(&finds, &[0], false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.titles, ["ut3ps3"]);
        let titles = Consoles::load(&context.data_dir).titles(&context.data_dir);
        if let Some(title) = titles.iter().find(|title| title.title == "ut3ps3") {
            assert_eq!(
                title.game.as_deref(),
                Some("Unreal Tournament III (Europe)")
            );
        }
        fs::remove_dir_all(&context.data_dir).unwrap();

        // Packed, and named like the game for Windows: still this one, whole.
        let archive = dir.path().join("Unreal Tournament III PS3.7z");
        pack(
            &dir.path().join("brought/PS3"),
            &dir.path().join("x.7zip"),
            "7zip",
        );
        crate::patient::rename(dir.path().join("x.7zip"), &archive).unwrap();
        let finds = look(std::slice::from_ref(&archive), &context, &mut || true);
        assert_eq!(finds.len(), 1, "{finds:?}");
        assert_eq!((&finds[0].what, finds[0].more), (&wanted, 3));
        assert_eq!(finds[0].name, "Unreal Tournament III (Europe)");
        let brought = bring(&finds, &[0], false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.titles, ["ut3ps3"]);
        let unpacked = context.brought_dir().join("Unreal Tournament III PS3");
        let inner = unpacked.join("Unreal Tournament III (Europe)/PS3_GAME/USRDIR");
        assert!(inner.join("EBOOT.BIN").is_file());
        assert_eq!(
            fs::read(inner.join("UTGAME/COOKEDPS3/CORE.XXX"))
                .unwrap()
                .len(),
            5000
        );
    }

    #[test]
    fn files_deck16_would_fetch_are_known_by_what_is_in_them() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("mine/deep/deeper/deepest");
        put(&folder.join("renamed by me.zip"), b"the patch");
        put(&folder.join("for windows.zip"), b"the other patch");
        put(
            &folder.join("OldUnreal-UTPatch469d-macOS.dmg"),
            b"an older one",
        );
        put(&folder.join(".DS_Store"), b"nothing");
        let sum =
            |bytes: &[u8]| crate::extract::hex(&<sha2::Sha256 as sha2::Digest>::digest(bytes));
        let known = |name: &str, bytes: &[u8], os| Known {
            name: name.to_owned(),
            size: bytes.len() as u64,
            sha256: sum(bytes),
            part: Part::Patch,
            of: "ut99".to_owned(),
            systems: vec![os],
            preview: false,
        };
        let other = match Os::current() {
            Os::Windows => Os::Linux,
            _ => Os::Windows,
        };
        let mut context = context(dir.path(), None, &[]);
        context.known = vec![
            known(
                "OldUnreal-UTPatch469e-macOS.dmg",
                b"the patch",
                Os::current(),
            ),
            known(
                "OldUnreal-UTPatch469e-Windows-x86.zip",
                b"the other patch",
                other,
            ),
        ];
        let finds = look(&[dir.path().join("mine")], &context, &mut || true);
        assert_eq!(finds.len(), 3, "{finds:?}");
        let named = |name: &str| finds.iter().find(|find| find.name == name).unwrap();
        let ours = named("renamed by me.zip");
        assert!(matches!(&ours.what, What::Download { part: Part::Patch, of, .. } if of == "ut99"));
        assert!(ours.usable && ours.note.is_none() && ours.target.is_none());
        let theirs = named("for windows.zip");
        assert!(!theirs.usable);
        assert_eq!(
            theirs.note,
            Some(Note::OtherSystem {
                systems: vec![other]
            })
        );
        let older = named("OldUnreal-UTPatch469d-macOS.dmg");
        assert_eq!((&older.what, older.usable), (&What::Unknown, false));
        let wanted = "OldUnreal-UTPatch469e-macOS.dmg".to_owned();
        assert_eq!(older.note, Some(Note::OtherVersion { wanted }));

        assert!(finds.iter().all(|find| find.needs == 0));
        assert!(matches!(&ours.what, What::Download { installs, .. } if !installs));

        // Taking them writes down where they are, and nothing else.
        let ids: Vec<u32> = finds.iter().map(|find| find.id).collect();
        let cancel = Cancel::default();
        let brought = bring(&finds, &ids, false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!((brought.remembered, brought.from_discs.len()), (1, 0));
        let downloads = context.data_dir.join(crate::install::DOWNLOADS_DIR_NAME);
        assert_eq!(
            known::own_copy(&downloads, &sum(b"the patch"), 9),
            Some(folder.join("renamed by me.zip"))
        );
        assert_eq!(
            known::own_copy(&downloads, &sum(b"the other patch"), 15),
            None
        );
    }

    #[test]
    fn a_game_is_installed_from_the_disc_it_waits_for() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["one.iso", "the same.iso"] {
            put(&dir.path().join("mine").join(name), b"the disc");
        }
        let sha256 = crate::extract::hex(&<sha2::Sha256 as sha2::Digest>::digest(b"the disc"));
        let mut context = context(dir.path(), None, &[]);
        context.known = vec![Known {
            name: "UT_GOTY_CD1.ISO".to_owned(),
            size: 8,
            sha256: sha256.clone(),
            part: Part::Disc,
            of: "ut99".to_owned(),
            systems: Vec::new(),
            preview: false,
        }];
        context.discs = vec![Ready {
            game: "ut99".to_owned(),
            sha256,
            space: 13,
        }];
        let finds = look(&[dir.path().join("mine")], &context, &mut || true);
        assert_eq!(finds.len(), 2, "{finds:?}");
        assert_eq!(finds[0].needs, 13);
        assert_eq!(finds[1].needs, 0, "the second copy takes no room");
        assert!(matches!(&finds[0].what, What::Download { installs, .. } if *installs));
        let cancel = Cancel::default();
        let none = bring(&finds, &[], false, &context, &cancel, &mut |_| {}).unwrap();
        assert!(none.from_discs.is_empty());
        let brought = bring(&finds, &[0, 1], false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.from_discs, ["ut99"], "once, whoever has two copies");
    }

    #[test]
    fn what_lies_in_a_folder_for_cracks_is_left_and_said() {
        let dir = tempfile::tempdir().unwrap();
        let all = dir.path().join("all");
        put(&all.join("UT2003/Crack/UT2003.exe"), b"not ours");
        put(&all.join("UT2003/NoCD/readme.txt"), b"not ours");
        put(&all.join("UT2003/notes.txt"), b"something else");
        let context = context(dir.path(), None, &[]);
        let finds = look(std::slice::from_ref(&all), &context, &mut || true);
        assert_eq!(finds.len(), 3, "{finds:?}");
        for find in &finds {
            let cracked = find.name != "notes.txt";
            assert_eq!(find.note == Some(Note::Crack), cracked, "{find:?}");
            assert_eq!((&find.what, find.usable), (&What::Unknown, false));
        }
        assert!(own::is_crack("Crack/UT2003.exe") && own::is_crack("disc\\NOCD\\a.exe"));
        assert!(own::is_crack("a/no-cd/b") && own::is_crack("keygen"));
        assert!(!own::is_crack("System/UT2003.exe") && !own::is_crack("Maps/DM-Crackdown.ut2"));
        assert!(!own::is_crack("Sounds/crack.uax"));
    }

    #[test]
    fn discs_in_folders_of_their_own_are_games_of_their_own() {
        let dir = tempfile::tempdir().unwrap();
        let all = dir.path().join("all");
        put(&all.join("Unreal II/CD1.iso"), b"one");
        put(&all.join("Unreal II/CD2.iso"), b"two");
        put(&all.join("UT2003/disc1.iso"), b"one");
        put(&all.join("Extras/vc_redist.x64.exe"), b"something else");
        let context = context(dir.path(), None, &[]);
        let finds = look(std::slice::from_ref(&all), &context, &mut || true);
        let game = |name: &str| {
            let is = |find: &&Find| matches!(&find.what, What::Game { game, .. } if game == name);
            finds.iter().find(is).map(|find| find.more)
        };
        assert_eq!(finds.len(), 3, "{finds:?}");
        assert_eq!((game("unreal2"), game("ut2003")), (Some(1), Some(0)));
        assert!(finds.iter().any(|find| find.what == What::Unknown));
    }

    #[test]
    fn two_copies_of_a_game_are_two_things_to_choose_from() {
        let dir = tempfile::tempdir().unwrap();
        let all = dir.path().join("all");
        put(&all.join("Image/UT3.iso"), b"the disc");
        put(&all.join("Other/Unreal Tournament 3/setup.exe"), b"MZ");
        put(&all.join("Unreal II CD1/a.iso"), b"one");
        put(&all.join("Unreal II CD2/b.iso"), b"two");
        let context = context(dir.path(), None, &[]);
        let finds = look(std::slice::from_ref(&all), &context, &mut || true);
        let of = |name: &str| -> Vec<(u32, bool)> {
            let is = |find: &&Find| matches!(&find.what, What::Game { game, .. } if game == name);
            let found = finds.iter().filter(is);
            found.map(|find| (find.more, find.copy)).collect()
        };
        // The discs of one copy are still one.
        assert_eq!(of("unreal2"), [(1, false)], "{finds:?}");
        // The setup is the one to take, the image the other.
        let mut ut3 = of("ut3");
        ut3.sort_unstable();
        assert_eq!(ut3, [(0, false), (0, true)], "{finds:?}");
        assert!(finds.iter().all(|find| find.size < 20));
        if finds.iter().all(|find| find.usable) {
            let every: Vec<u32> = finds.iter().map(|find| find.id).collect();
            let go = &Cancel::default();
            let brought = bring(&finds, &every, false, &context, go, &mut |_| {}).unwrap();
            let files = |name: &str| {
                let found = brought.games.iter().find(|(game, _)| game == name);
                found.map_or(0, |(_, files)| files.len())
            };
            assert_eq!((files("ut3"), files("unreal2")), (1, 2));
        }
    }

    #[test]
    fn the_number_of_a_disc_is_in_its_name() {
        for (name, number) in [
            ("d/Unreal II CD2.iso", Some(2)),
            ("d/disc_1.iso", Some(1)),
            ("Disk 3/image.iso", Some(3)),
            ("d/Unreal Tournament 3.iso", None),
            ("d/cd2003.iso", None),
        ] {
            assert_eq!(disc_number(Path::new(name)), number, "{name}");
        }
    }

    #[test]
    fn a_game_for_windows_is_told_by_its_program_or_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let packed = dir.path().join("packed");
        put(&packed.join("Some Folder/System/UT2003.exe"), b"MZ");
        put(&packed.join("Some Folder/Maps/DM-Antalus.ut2"), b"map");
        let archive = dir.path().join("backup.zip");
        pack(&packed, &archive, "zip");
        let disc = dir.path().join("Unreal II CD1.iso");
        put(&disc, &[0; 4096]);
        let unknown = dir.path().join("holiday.jpg");
        put(&unknown, b"picture");
        let context = context(dir.path(), None, &[]);
        let finds = look(&[archive, disc, unknown], &context, &mut || true);
        let games: Vec<&str> = finds
            .iter()
            .filter_map(|find| match &find.what {
                What::Game { game, sure: true } => Some(game.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(games, ["ut2003", "unreal2"]);
        let unknown = finds
            .iter()
            .find(|find| matches!(find.what, What::Unknown))
            .unwrap();
        assert!(!unknown.usable);
        assert_eq!(unknown.name, "holiday.jpg");
        // Where the game cannot be brought, the find says so.
        let possible = cfg!(windows) || crate::wine::HERE;
        assert_eq!(finds[0].usable, possible);
    }

    #[test]
    fn maps_go_into_their_game_and_replace_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let packed = dir.path().join("packed");
        put(&packed.join("DM-New.ut2"), b"new map");
        put(&packed.join("Textures/NewTex.utx"), b"textures");
        put(&packed.join("DM-Old.ut2"), b"from the archive");
        put(&packed.join("readme.txt"), b"hello");
        let archive = dir.path().join("mappack.zip");
        pack(&packed, &archive, "zip");
        let context = context(dir.path(), None, &["ut2004"]);
        let game = dir.path().join("ut2004");
        put(&game.join("maps/DM-Old.ut2"), b"the user's own");

        let finds = look(&[archive], &context, &mut || true);
        assert_eq!(
            finds[0].what,
            What::Additions {
                game: "ut2004".to_owned(),
                maps: 2,
                files: 3,
                installed: true
            }
        );
        let cancel = Cancel::default();
        let brought = bring(&finds, &[0], false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.added.get("ut2004"), Some(&2));
        assert_eq!(brought.kept, 1);
        assert_eq!(fs::read(game.join("maps/DM-New.ut2")).unwrap(), b"new map");
        assert_eq!(
            fs::read(game.join("maps/DM-Old.ut2")).unwrap(),
            b"the user's own"
        );
        assert!(game.join("Textures/NewTex.utx").is_file());
        assert!(!game.join("Maps").exists() || cfg!(any(windows, target_os = "macos")));
        assert!(!context.data_dir.join("dropped").exists());

        // Without the game there is nowhere to put them.
        let nowhere = context_without(dir.path());
        let finds = look(&[dir.path().join("mappack.zip")], &nowhere, &mut || true);
        assert!(!finds[0].usable);
    }

    #[test]
    fn a_recorded_match_goes_to_its_game_and_says_what_it_lacks() {
        let dir = tempfile::tempdir().unwrap();
        let mut context = context(dir.path(), None, &["ut99"]);
        let game = dir.path().join("ut99");
        context.installed[0].place.settings = Some(game.join("System/UnrealTournament.ini"));
        let files = [
            ("1C69657611D38AC04F0046AB5B5DC0CB", "Botpack", "Botpack.u"),
            ("46A54E61447D24626E236AAF3C7A7287", "DM-Far", "DM-Far.unr"),
        ];
        let packed = dir.path().join("packed");
        put(
            &packed.join("cup final.dem"),
            &demos::sample("DM-Far", &files),
        );
        put(&packed.join("readme.txt"), b"hello");
        let archive = dir.path().join("demos.zip");
        pack(&packed, &archive, "zip");
        // What only ends like a recording is none.
        let other = dir.path().join("other.dem");
        put(&other, &[7; 4_000]);

        let finds = look(&[archive, other], &context, &mut || true);
        assert_eq!(
            finds[0].what,
            What::Recording {
                game: "ut99".to_owned(),
                sure: true,
                map: Some("DM-Far".to_owned()),
                missing: vec!["DM-Far.unr".to_owned(), "Botpack.u".to_owned()],
                installed: true,
                there: false,
            }
        );
        assert!(finds[0].usable && finds[0].name == "cup final.dem");
        assert_eq!(finds[0].target, Some(game.join("System")));
        let unknown = finds.iter().find(|find| find.name == "other.dem").unwrap();
        assert_eq!((&unknown.what, unknown.usable), (&What::Unknown, false));
        let cancel = Cancel::default();
        let chosen = [finds[0].id];
        let brought = bring(&finds, &chosen, false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.recordings.get("ut99"), Some(&1));
        assert!(game.join("System/cup_final.dem").is_file());

        // Dropped again it is there already, and nothing is to do.
        let again = dir.path().join("again/cup final.dem");
        put(&again, &demos::sample("DM-Far", &files));
        let finds = look(std::slice::from_ref(&again), &context, &mut || true);
        assert!(matches!(finds[0].what, What::Recording { there: true, .. }));
        assert!(!finds[0].usable);
        // Without the game there is nowhere to put it.
        let nowhere = context_without(dir.path());
        let finds = look(&[again], &nowhere, &mut || true);
        assert!(matches!(
            finds[0].what,
            What::Recording {
                installed: false,
                ..
            }
        ));
        assert!(!finds[0].usable);
    }

    #[test]
    fn a_recorded_match_goes_to_the_game_it_names_whatever_it_ends_in() {
        let dir = tempfile::tempdir().unwrap();
        let games = ["ut99", "unreal", "ut2003"];
        let mut context = context(dir.path(), None, &games);
        for (installed, program) in context.installed.iter_mut().zip(games) {
            let system = dir.path().join(program).join("System");
            installed.place.settings = Some(system.join("Game.ini"));
        }
        let guid = "46A54E61447D24626E236AAF3C7A7287";
        let made = |name: &str, package: &str| {
            let file = dir.path().join("from").join(name);
            let files = [(guid, "Engine", "Engine.u"), (guid, package, "Own.u")];
            put(&file, &demos::sample("Map", &files));
            file
        };
        let dropped = [
            made("first.dem", "Botpack"),
            made("older.dem", "\"UnrealShare\""),
            made("second.dem", "UnrealGame"),
            made("whose.dem", "Else"),
        ];
        let of = |finds: &[Find], name: &str| {
            let find = finds.iter().find(|find| find.name == name).unwrap();
            let game = match &find.what {
                What::Recording { game, sure, .. } => Some((game.clone(), *sure)),
                _ => None,
            };
            (game, find.usable, find.target.clone())
        };
        let sure = |game: &str| Some((game.to_owned(), true));

        // All three end alike, and each goes where it belongs: by what it
        // names, not by the page somebody is on.
        context.in_view = Some("ut99".to_owned());
        context.on_page = true;
        let finds = look(&dropped, &context, &mut || true);
        let folder = |game: &str, folder: &str| Some(dir.path().join(game).join(folder));
        assert_eq!(
            of(&finds, "first.dem"),
            (sure("ut99"), true, folder("ut99", "System"))
        );
        assert_eq!(
            of(&finds, "older.dem"),
            (sure("unreal"), true, folder("unreal", "Demo"))
        );
        assert_eq!(
            of(&finds, "second.dem"),
            (sure("ut2003"), true, folder("ut2003", "System"))
        );
        // The one that does not say goes to the game whose page is open.
        assert_eq!(
            of(&finds, "whose.dem"),
            (
                Some(("ut99".to_owned(), false)),
                true,
                folder("ut99", "System")
            )
        );
        let cancel = Cancel::default();
        let usable = finds.iter().filter(|find| find.usable);
        let chosen: Vec<u32> = usable.map(|find| find.id).collect();
        let brought = bring(&finds, &chosen, false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.recordings.get("ut99"), Some(&2));
        assert_eq!(brought.recordings.get("ut2003"), Some(&1));
        assert_eq!(brought.recordings.get("unreal"), Some(&1));
        assert!(dir.path().join("unreal/Demo/older.dem").is_file());
        assert!(dir.path().join("ut2003/System/second.dem").is_file());

        // Among the boxes of all games the one in the middle is no word
        // for it, and neither is the page of another game: Deck16 asks
        // instead of guessing.
        let asked = |context: &Context| {
            let finds = look(&dropped[3..], context, &mut || true);
            assert_eq!(finds[0].what, What::Unknown);
            let games = ["ut99", "ut2003", "unreal", "unreal2"];
            let games = games.map(str::to_owned).to_vec();
            assert_eq!(finds[0].note, Some(Note::WhoseRecording { games }));
            assert!(!finds[0].usable);
        };
        context.on_page = false;
        asked(&context);
        context.in_view = Some("ut2004".to_owned());
        context.on_page = true;
        asked(&context);
    }

    #[test]
    fn a_recorded_match_of_unreal_ii_goes_to_its_xmp() {
        let dir = tempfile::tempdir().unwrap();
        let mut context = context(dir.path(), None, &["unreal2"]);
        let guid = "46A54E61447D24626E236AAF3C7A7287";
        let file = dir.path().join("from").join("match.dem");
        let files = [
            (guid, "Engine", "Engine.u"),
            (guid, "Deployables", "Deployables.u"),
        ];
        put(&file, &demos::sample("XMP-Lowlands", &files));
        let dropped = [file];
        // The game played alone keeps none: without its XMP there is no
        // place for one, and the find says what is missing.
        let finds = look(&dropped, &context, &mut || true);
        let whose = |find: &Find| match &find.what {
            What::Recording {
                game, installed, ..
            } => Some((game.clone(), *installed)),
            _ => None,
        };
        assert_eq!(whose(&finds[0]), Some(("unreal2".to_owned(), false)));
        assert_eq!(
            (finds[0].usable, &finds[0].note),
            (false, &Some(Note::NeedsXmp))
        );

        let game = &mut context.installed[0];
        let folder = game.place.install_dir.clone();
        game.extras.push(Extra::Xmp);
        put(&folder.join("XMP/System/U2XMP.exe"), b"program");
        let finds = look(&dropped, &context, &mut || true);
        assert_eq!(whose(&finds[0]), Some(("unreal2".to_owned(), true)));
        assert_eq!(
            (finds[0].usable, &finds[0].note, finds[0].target.clone()),
            (true, &None, Some(folder.join("XMP/System")))
        );
        let cancel = Cancel::default();
        let chosen = [finds[0].id];
        let brought = bring(&finds, &chosen, false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.recordings.get("unreal2"), Some(&1));
        assert!(folder.join("XMP/System/match.dem").is_file());
        // The second time it is there already.
        let finds = look(&dropped, &context, &mut || true);
        assert!(!finds[0].usable);
    }

    #[test]
    fn maps_in_an_archive_in_an_archive_are_found_and_brought() {
        let dir = tempfile::tempdir().unwrap();
        // A pack of packs, three deep, with a map at every depth.
        let third = dir.path().join("third");
        put(&third.join("DM-Third.ut2"), b"third");
        put(&dir.path().join("second/more/readme.txt"), b"hello");
        pack(&third, &dir.path().join("second/more/third.zip"), "zip");
        put(&dir.path().join("second/DM-Second.ut2"), b"second");
        put(&dir.path().join("first/Textures/First.utx"), b"first");
        pack(
            &dir.path().join("second"),
            &dir.path().join("first/second.zip"),
            "zip",
        );
        let archive = dir.path().join("Mega Pack.zip");
        pack(&dir.path().join("first"), &archive, "zip");
        let context = context(dir.path(), None, &["ut2004"]);
        let game = dir.path().join("ut2004");
        fs::create_dir_all(&game).unwrap();
        let passing = || {
            let mine = format!("deck16-look-{}-", std::process::id());
            fs::read_dir(std::env::temp_dir())
                .unwrap()
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(&mine))
                .count()
        };

        let finds = look(std::slice::from_ref(&archive), &context, &mut || true);
        assert_eq!(
            finds[0].what,
            What::Additions {
                game: "ut2004".to_owned(),
                maps: 2,
                files: 3,
                installed: true
            }
        );
        assert!(finds[0].usable);
        assert!(!context.data_dir.exists(), "nothing is kept from looking");
        // Another test may be looking at this moment, so give it some time.
        let gone = (0..100).any(|_| {
            let gone = passing() == 0;
            if !gone {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            gone
        });
        assert!(gone, "what was unpacked for the look is gone");

        let cancel = Cancel::default();
        let brought = bring(&finds, &[0], false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.added.get("ut2004"), Some(&3));
        let maps = fs::read_dir(&game)
            .unwrap()
            .flatten()
            .find(|entry| entry.file_name().eq_ignore_ascii_case("maps"))
            .unwrap()
            .path();
        assert_eq!(fs::read(maps.join("DM-Third.ut2")).unwrap(), b"third");
        assert_eq!(fs::read(maps.join("DM-Second.ut2")).unwrap(), b"second");
        assert!(game.join("Textures/First.utx").is_file());
        assert!(!context.data_dir.join("dropped").exists());
        assert!(archive.is_file(), "the user's archive stays");
    }

    #[test]
    fn archives_on_a_disc_that_is_no_game_are_looked_into() {
        let dir = tempfile::tempdir().unwrap();
        // A map in a ZIP in a 7z on a disc.
        put(&dir.path().join("deep/DM-Deep.ut2"), b"deep");
        fs::create_dir_all(dir.path().join("mid")).unwrap();
        pack(
            &dir.path().join("deep"),
            &dir.path().join("mid/deep.zip"),
            "zip",
        );
        fs::create_dir_all(dir.path().join("on-disc")).unwrap();
        pack(
            &dir.path().join("mid"),
            &dir.path().join("on-disc/maps.7z"),
            "7zip",
        );
        let dropped = dir.path().join("dropped");
        fs::create_dir_all(dropped.join("more")).unwrap();
        let first = dropped.join("backup.iso");
        pack(&dir.path().join("on-disc"), &first, "iso9660");
        // And one in a ZIP in a RAR, on another disc that lies in a folder.
        put(&dir.path().join("other/DM-Other.ut2"), b"other");
        let zip = dir.path().join("other.zip");
        pack(&dir.path().join("other"), &zip, "zip");
        let zip = fs::read(zip).unwrap();
        let rar = stored_rar(&[("notes.txt", b"hello"), ("other.zip", &zip)]);
        put(&dir.path().join("on-other/Maps/other.rar"), &rar);
        let second = dropped.join("more/second.iso");
        pack(&dir.path().join("on-other"), &second, "iso9660");
        let context = context(dir.path(), None, &["ut2004"]);
        let game = dir.path().join("ut2004");
        fs::create_dir_all(&game).unwrap();

        let maps = What::Additions {
            game: "ut2004".to_owned(),
            maps: 1,
            files: 1,
            installed: true,
        };
        for disc in [&first, &second] {
            let finds = look(std::slice::from_ref(disc), &context, &mut || true);
            assert_eq!(finds.len(), 1, "{finds:#?}");
            assert_eq!((&finds[0].what, finds[0].usable), (&maps, true));
        }
        // In a folder they are found the same.
        let finds = look(std::slice::from_ref(&dropped), &context, &mut || true);
        assert_eq!(finds.len(), 2, "{finds:#?}");
        assert!(finds.iter().all(|find| find.what == maps && find.usable));
        assert!(!context.data_dir.exists(), "nothing is kept from looking");

        let cancel = Cancel::default();
        let all: Vec<u32> = finds.iter().map(|find| find.id).collect();
        let brought = bring(&finds, &all, false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.added.get("ut2004"), Some(&2));
        let maps = fs::read_dir(&game)
            .unwrap()
            .flatten()
            .find(|entry| entry.file_name().eq_ignore_ascii_case("maps"))
            .unwrap()
            .path();
        assert_eq!(fs::read(maps.join("DM-Deep.ut2")).unwrap(), b"deep");
        assert_eq!(fs::read(maps.join("DM-Other.ut2")).unwrap(), b"other");
        assert!(!context.data_dir.join("dropped").exists());
        assert!(first.is_file() && second.is_file(), "the discs stay");
    }

    #[test]
    fn a_disc_of_a_game_is_not_taken_for_a_disc_of_archives() {
        let dir = tempfile::tempdir().unwrap();
        // The disc of a game has maps and archives too, beside its setup.
        let disc = dir.path().join("disc");
        put(&disc.join("Setup.exe"), b"MZ");
        put(&disc.join("Maps/DM-Deck16.unr"), b"a map");
        put(&disc.join("Extras/bonus.zip"), b"PK");
        let named = dir.path().join("a/Unreal II CD1.iso");
        let nameless = dir.path().join("b/disc.iso");
        fs::create_dir_all(dir.path().join("a")).unwrap();
        fs::create_dir_all(dir.path().join("b")).unwrap();
        pack(&disc, &named, "iso9660");
        pack(&disc, &nameless, "iso9660");
        // A later disc has no setup; its name says which game it is of.
        put(&dir.path().join("later/Textures/More.utx"), b"textures");
        let later = dir.path().join("c/Unreal II CD2.iso");
        fs::create_dir_all(dir.path().join("c")).unwrap();
        pack(&dir.path().join("later"), &later, "iso9660");
        // And a disc of a console nobody knows: nothing of ours on it.
        put(&dir.path().join("console/default.xbe"), b"XBEH");
        put(&dir.path().join("console/data/levels.zip"), b"PK");
        let console = dir.path().join("d/other.iso");
        fs::create_dir_all(dir.path().join("d")).unwrap();
        pack(&dir.path().join("console"), &console, "iso9660");

        let context = context(dir.path(), None, &["ut99"]);
        let what = |file: &PathBuf| {
            let finds = look(std::slice::from_ref(file), &context, &mut || true);
            assert_eq!(finds.len(), 1, "{finds:#?}");
            finds[0].what.clone()
        };
        let game = What::Game {
            game: "unreal2".to_owned(),
            sure: true,
        };
        assert_eq!(what(&named), game);
        assert_eq!(what(&later), game);
        assert_eq!(what(&nameless), What::Unknown);
        assert_eq!(what(&console), What::Unknown);
    }

    #[test]
    fn only_discs_that_carry_maps_are_taken_for_such() {
        let dir = tempfile::tempdir().unwrap();
        let context = context(dir.path(), None, &["ut2004"]);
        let disc = |name: &str, files: &[(&str, &[u8])]| {
            let from = dir.path().join("from").join(name);
            for (file, bytes) in files {
                put(&from.join(file), bytes);
            }
            let image = dir.path().join(name).with_extension("iso");
            fs::create_dir_all(image.parent().unwrap()).unwrap();
            pack(&from, &image, "iso9660");
            image
        };
        let look_at = |files: &[PathBuf]| look(files, &context, &mut || true);
        let maps = |maps| What::Additions {
            game: "ut2004".to_owned(),
            maps,
            files: maps,
            installed: true,
        };
        // Maps that lie on a disc as they are.
        let loose = disc(
            "loose/maps",
            &[("Maps/DM-One.ut2", b"one"), ("Maps/DM-Two.ut2", b"two")],
        );
        let finds = look_at(std::slice::from_ref(&loose));
        assert_eq!(finds.len(), 1, "{finds:#?}");
        assert_eq!((&finds[0].what, finds[0].usable), (&maps(2), true));
        // Two such discs in one folder are two finds.
        let beside = disc("loose/more", &[("DM-Three.ut2", b"three")]);
        let finds = look_at(&[loose.clone(), beside]);
        assert_eq!(finds.len(), 2, "{finds:#?}");
        assert!(finds.iter().any(|find| find.what == maps(2)));
        assert!(finds.iter().any(|find| find.what == maps(1)));
        // The later disc of a game nobody can name has no setup on it, and
        // maps. Beside the first one it stays a disc of that game.
        let first = disc("game/disc1", &[("Setup.exe", b"MZ"), ("data1.cab", b"x")]);
        let second = disc("game/disc2", &[("Maps/DM-Four.ut2", b"four")]);
        let finds = look_at(&[first, second.clone()]);
        assert_eq!(finds.len(), 1, "{finds:#?}");
        assert_eq!((&finds[0].what, finds[0].more), (&What::Unknown, 1));
        // So does a list of tracks beside what it lists.
        let track = dir.path().join("tracks/disc.bin");
        fs::create_dir_all(track.parent().unwrap()).unwrap();
        fs::copy(&second, &track).unwrap();
        let list = track.with_extension("cue");
        fs::write(&list, "FILE \"disc.bin\" BINARY\n  TRACK 01 MODE1/2048\n").unwrap();
        let finds = look_at(&[list, track]);
        assert_eq!(finds.len(), 1, "{finds:#?}");
        assert_eq!((&finds[0].what, finds[0].more), (&What::Unknown, 1));
        // A disc with archives that hold nothing of ours is a disc nobody
        // knows, and is not unpacked to find that out.
        fs::create_dir_all(dir.path().join("papers")).unwrap();
        put(&dir.path().join("papers/in/letter.txt"), b"hello");
        let zip = dir.path().join("papers/letters.zip");
        pack(&dir.path().join("papers/in"), &zip, "zip");
        let zip = fs::read(zip).unwrap();
        let backup = disc(
            "other/backup",
            &[("letters.zip", &zip), ("photos/one.jpg", b"a picture")],
        );
        let finds = look_at(std::slice::from_ref(&backup));
        assert_eq!(finds.len(), 1, "{finds:#?}");
        assert_eq!(finds[0].what, What::Unknown);
        // Beside a disc of maps it does not hide that one.
        let beside = dir.path().join("other/maps.iso");
        fs::copy(&loose, &beside).unwrap();
        let finds = look_at(&[backup.clone(), beside]);
        assert_eq!(finds.len(), 2, "{finds:#?}");
        assert!(finds.iter().any(|find| find.what == maps(2) && find.usable));
        assert!(finds.iter().any(|find| find.what == What::Unknown));
        assert!(!context.data_dir.exists(), "nothing is unpacked to look");
    }

    #[test]
    fn a_pack_in_a_pack_that_names_its_game_is_not_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let twice = |name: &str, files: &[&str]| {
            let inside = dir.path().join(format!("{name}-inside"));
            for file in files {
                put(&inside.join(file), b"content");
            }
            let folder = dir.path().join(format!("{name}-folder"));
            put(&folder.join("readme.txt"), b"hello");
            pack(&inside, &folder.join("content.zip"), "zip");
            let zip = dir.path().join(format!("{name}.zip"));
            pack(&folder, &zip, "zip");
            zip
        };
        let context = context(dir.path(), None, &["ut2003", "ut3"]);
        let figure = "UTGame/Published/CookedPC/CustomChars/Crow.upk";
        for (zip, wanted) in [
            (twice("Crow_UT3_v1.2", &[figure]), "ut3"),
            (twice("UT2003 Map Pack", &["Maps/DM-One.ut2"]), "ut2003"),
        ] {
            let find = &look_at(&zip, &context)[0];
            assert!(
                matches!(&find.what, What::Additions { game, .. } if game == wanted),
                "{:?}",
                find.what
            );
            assert!(find.usable);
        }
        // The game itself has its program with it.
        let game = twice("UT2003", &["System/Game.exe", "Maps/DM-One.ut2"]);
        let what = &look_at(&game, &context)[0].what;
        assert!(
            matches!(what, What::Game { game, .. } if game == "ut2003"),
            "{what:?}"
        );
    }

    #[test]
    fn an_archive_packed_in_one_go_says_that_it_stays_closed() {
        let dir = tempfile::tempdir().unwrap();
        let context = context(dir.path(), None, &["ut3"]);
        let solid = solid_rar(&[("readme.txt", b"hello"), ("CustomChars/Xan.upk", b"x")]);
        let rar = dir.path().join("Robots-UT3.rar");
        put(&rar, &solid);
        let folder = dir.path().join("folder");
        put(&folder.join("Robots-UT3.rar"), &solid);
        let zip = dir.path().join("Robots_UT3_v1.zip");
        pack(&folder, &zip, "zip");
        for file in [&rar, &zip] {
            let finds = look_at(file, &context);
            assert_eq!(finds.len(), 1, "{finds:?}");
            assert_eq!(finds[0].what, What::Unknown);
            assert_eq!(finds[0].note, Some(Note::Solid));
            assert!(!finds[0].usable);
        }
        // Beside something of use, that is said and the rest is offered.
        put(&folder.join("DM-Deck.ut3"), b"map");
        let both = dir.path().join("both.zip");
        pack(&folder, &both, "zip");
        let find = &look_at(&both, &context)[0];
        assert!(matches!(&find.what, What::Additions { game, .. } if game == "ut3"));
        assert_eq!(find.note, Some(Note::Solid));
    }

    #[test]
    fn a_folder_for_ut3_keeps_its_places_and_its_settings() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Robots");
        let settings = folder.join("CustomChars/CH_UT/UTCustomChar.ini");
        put(&settings, b"+Characters=(robot)");
        put(&folder.join("CustomChars/CH_UT.upk"), b"figures");
        put(&folder.join("Script/UTFamilyInfo_Xan.u"), b"code");
        let context = Context {
            library: true,
            ..context(dir.path(), Some("ut3"), &["ut3"])
        };
        let finds = look_at(&folder, &context);
        assert_eq!(finds.len(), 1, "{finds:?}");
        assert!(matches!(&finds[0].what, What::Additions { game, files: 3, .. } if game == "ut3"));
        let mut tell = |_: Progress| ();
        let ids = [finds[0].id];
        let brought = bring(&finds, &ids, false, &context, &Cancel::default(), &mut tell).unwrap();
        let own = &brought.mods[0];
        assert!(own.files.contains(&settings));
        assert_eq!(own.folders, [folder]);
        // For the games before it all stays as it was: loose files, and
        // settings of anybody are none of a mod.
        for (game, map) in [
            ("unreal", "DmOne.unr"),
            ("ut99", "DM-One.unr"),
            ("ut2003", "DM-One.ut2"),
            ("ut2004", "DM-One.ut2"),
        ] {
            let context = Context {
                library: true,
                ..self::context(dir.path(), Some(game), &[game])
            };
            let older = dir.path().join(game).join("dropped");
            put(&older.join("Maps").join(map), b"map");
            put(&older.join("System/Any.ini"), b"text");
            let finds = look_at(&older, &context);
            assert_eq!(finds.len(), 2, "{finds:?}");
            let ids: Vec<u32> = finds.iter().map(|find| find.id).collect();
            let brought =
                bring(&finds, &ids, false, &context, &Cancel::default(), &mut tell).unwrap();
            let own = &brought.mods[0];
            assert_eq!(own.game, game);
            assert_eq!(own.files, [older.join("Maps").join(map)]);
            assert!(own.folders.is_empty());
        }
    }

    #[test]
    fn a_collection_in_an_archive_is_looked_at_like_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        // As a user packs a whole folder of games: discs for Windows, a disc
        // and a file for consoles, and an archive with another disc in it.
        let root = dir.path().join("packed/unreal-files");
        put(
            &root.join("PC/Unreal Tournament 2003/Unreal Tournament 2003 CD1.iso"),
            b"a disc",
        );
        put(
            &root.join("PC/Unreal II/Unreal II - The Awakening.iso"),
            b"another disc",
        );
        put(&root.join("Dreamcast/disc.bin"), &dreamcast_disc());
        put(&root.join("Xbox/BIOS/mcpx_1.0.bin"), &boot_rom());
        // A disc in a zip in a 7z in the zip.
        put(&dir.path().join("deepest/second.bin"), &dreamcast_disc());
        fs::create_dir_all(dir.path().join("inner/deeper")).unwrap();
        pack(
            &dir.path().join("deepest"),
            &dir.path().join("inner/deeper/more.zip"),
            "zip",
        );
        fs::create_dir_all(root.join("Box")).unwrap();
        pack(
            &dir.path().join("inner"),
            &root.join("Box/inner.7z"),
            "7zip",
        );
        put(&dir.path().join("packed/__MACOSX/._x"), b"mac");
        let archive = dir.path().join("unreal-files.zip");
        pack(&dir.path().join("packed"), &archive, "zip");
        let context = context(dir.path(), None, &[]);

        let finds = look(std::slice::from_ref(&archive), &context, &mut || true);
        let has = |what: &What| finds.iter().filter(|find| find.what == *what).count();
        let game = |game: &str| What::Game {
            game: game.to_owned(),
            sure: true,
        };
        assert_eq!(has(&game("ut2003")), 1, "{finds:#?}");
        assert_eq!(has(&game("unreal2")), 1, "{finds:#?}");
        let dreamcast = What::ConsoleGame {
            title: "dc".to_owned(),
            console: Console::Dreamcast,
        };
        assert_eq!(has(&dreamcast), 2, "{finds:#?}");
        let rom = What::System {
            file: SystemFile::XboxBootRom,
        };
        assert_eq!(has(&rom), 1, "{finds:#?}");

        // What the user chose for a console goes from there into Deck16's
        // own folder for it, and stays.
        let disc = finds.iter().find(|find| find.what == dreamcast).unwrap();
        let cancel = Cancel::default();
        let brought = bring(&finds, &[disc.id], false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.titles, ["dc"]);
        let kept = Consoles::load(&context.data_dir);
        let file = kept.place_of("dc").unwrap();
        assert!(file.starts_with(context.brought_dir()), "{file:?}");
        assert!(file.is_file());
        assert!(archive.is_file(), "the user's archive stays");
    }

    #[test]
    fn a_find_says_how_much_room_it_needs() {
        let dir = tempfile::tempdir().unwrap();
        let disc = dreamcast_disc();
        let packed = dir.path().join("packed");
        put(&packed.join("Unreal Tournament/disc.bin"), &disc);
        let archive = dir.path().join("things.zip");
        pack(&packed, &archive, "zip");
        let context = context(dir.path(), None, &[]);
        let finds = look(std::slice::from_ref(&archive), &context, &mut || true);
        // What is in the archive, not the archive, which is far smaller.
        assert_eq!(finds[0].needs, disc.len() as u64);
        assert!(finds[0].needs > fs::metadata(&archive).unwrap().len());
        // And its emulator, which is fetched once for all its titles.
        let shared = finds[0].with.as_ref().unwrap();
        assert_eq!(shared.name, "Flycast");
        assert!(shared.bytes > 0);

        // As it lies there it stays where it is and needs nothing.
        let loose = packed.join("Unreal Tournament/disc.bin");
        let finds = look(std::slice::from_ref(&loose), &context, &mut || true);
        assert!(matches!(finds[0].what, What::ConsoleGame { .. }));
        assert_eq!(finds[0].needs, 0);

        // An installed game is done once it is unpacked; a disc is not.
        let game = dir.path().join("game");
        put(&game.join("UT3/Binaries/UT3.exe"), &[0; 100_000]);
        let archive = dir.path().join("game.zip");
        pack(&game, &archive, "zip");
        let finds = look(std::slice::from_ref(&archive), &context, &mut || true);
        assert_eq!(finds[0].needs, 100_000, "{finds:?}");
        put(&game.join("UT3/autorun.inf"), b"");
        let archive = dir.path().join("disc.zip");
        pack(&game, &archive, "zip");
        let finds = look(std::slice::from_ref(&archive), &context, &mut || true);
        assert_eq!(finds[0].needs, 250_000, "{finds:?}");
    }

    #[test]
    fn a_game_for_a_console_that_is_stopped_half_way_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let packed = dir.path().join("packed");
        put(
            &packed.join("Unreal Tournament/disc.bin"),
            &dreamcast_disc(),
        );
        let archive = dir.path().join("things.zip");
        pack(&packed, &archive, "zip");
        let context = context(dir.path(), None, &[]);
        let finds = look(std::slice::from_ref(&archive), &context, &mut || true);
        assert!(finds[0].usable);

        let cancel = Cancel::default();
        let stopped = bring(&finds, &[0], false, &context, &cancel, &mut |_| {
            cancel.now()
        });
        assert!(matches!(stopped, Err(InstallError::Cancelled)));
        let left: Vec<_> = fs::read_dir(context.brought_dir())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert!(left.is_empty(), "{left:?}");

        // And brought to the end, only the game is there.
        let cancel = Cancel::default();
        let brought = bring(&finds, &[0], false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(brought.titles, ["dc"]);
        let there: Vec<_> = fs::read_dir(context.brought_dir())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(there, ["things"]);
    }

    fn context_without(dir: &Path) -> Context {
        context(dir, None, &[])
    }

    // Rights as a Mac and Linux have them.
    #[cfg(unix)]
    #[test]
    fn what_may_not_be_read_is_named() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let brought = dir.path().join("brought");
        let folder = brought.join("Xbox/Of another account");
        let file = brought.join("kept.iso");
        put(&folder.join("game.iso"), b"a disc");
        put(&file, b"a disc");
        put(&brought.join("open.txt"), b"a note");
        let rights = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        };
        rights(&folder, 0o700);
        rights(&file, 0o600);
        let context = context_without(dir.path());
        let names = |finds: &[Find]| -> Vec<(String, Option<Note>)> {
            let named = finds
                .iter()
                .map(|find| (find.name.clone(), find.note.clone()));
            named.collect()
        };
        let open = look(std::slice::from_ref(&brought), &context, &mut || true);
        assert!(open.iter().all(|find| find.note.is_none()), "{open:?}");
        rights(&folder, 0o000);
        rights(&file, 0o000);
        let finds = look(std::slice::from_ref(&brought), &context, &mut || true);
        // So that the folder of the test can go again.
        rights(&folder, 0o700);
        rights(&file, 0o600);
        // Who may read everything anyway cannot be shown this.
        if fs::read_dir(&folder).is_ok() && open.len() == finds.len() {
            return;
        }
        let closed: Vec<_> = names(&finds)
            .into_iter()
            .filter(|(_, note)| note.is_some())
            .collect();
        assert_eq!(
            closed,
            [
                ("kept.iso".to_owned(), Some(Note::Closed)),
                ("Of another account".to_owned(), Some(Note::Closed)),
            ],
            "{finds:?}"
        );
        assert!(finds.iter().all(|find| find.note.is_none() || !find.usable));
    }

    #[test]
    fn archives_in_several_parts_are_one() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "game.part1.rar",
            "game.part2.rar",
            "game.part3.rar",
            "other.rar",
        ] {
            put(&dir.path().join(name), b"not really");
        }
        let all = volumes(&dir.path().join("game.part1.rar"));
        assert_eq!(all.len(), 3);
        assert!(is_later_volume(&dir.path().join("game.part2.rar")));
        assert!(!is_later_volume(&dir.path().join("game.part1.rar")));
        assert!(is_later_volume(Path::new("game.r00")));
        assert!(is_later_volume(Path::new("game.7z.002")));
        assert!(!is_later_volume(Path::new("game.7z.001")));
        assert!(!is_later_volume(Path::new("game.rar")));
        // All parts dropped at once are still one thing, and a damaged
        // archive is nothing Deck16 can use.
        let context = context(dir.path(), None, &[]);
        let files: Vec<PathBuf> = ["game.part1.rar", "game.part2.rar", "game.part3.rar"]
            .iter()
            .map(|name| dir.path().join(name))
            .collect();
        let finds = look(&files, &context, &mut || true);
        assert_eq!(finds.len(), 1);
        assert_eq!((finds[0].more, &finds[0].what), (2, &What::Unknown));
    }

    #[test]
    fn maps_go_to_the_library_where_there_is_one() {
        let dir = tempfile::tempdir().unwrap();
        let map = dir.path().join("mine/DM-Mine.unr");
        put(&map, b"map");
        put(&dir.path().join("mine/Mine.utx"), b"texture");
        let mut context = context(dir.path(), None, &["ut99"]);
        context.library = true;
        let finds = look(&[dir.path().join("mine")], &context, &mut || true);
        let brought = bring(
            &finds,
            &[0],
            false,
            &context,
            &Cancel::default(),
            &mut |_| {},
        )
        .unwrap();
        assert!(brought.added.is_empty());
        let [own] = brought.mods.as_slice() else {
            panic!("{:?}", brought.mods);
        };
        assert_eq!((own.game.as_str(), own.name.as_str()), ("ut99", "DM-Mine"));
        assert_eq!((own.files.len(), own.packed), (2, false));
    }

    #[test]
    fn what_is_for_a_console_is_copied_from_a_stick_if_wished() {
        use crate::emulator::recognise::tests::description;
        let dir = tempfile::tempdir().unwrap();
        let stick = dir.path().join("stick");
        put(&stick.join("UT/disc.gdi"), b"1\n1 0 4 2048 track01.bin 0\n");
        put(&stick.join("UT/track01.bin"), &dreamcast_disc());
        put(&stick.join("UT/readme.txt"), b"not a part of it");
        let game = stick.join("UT3.v1 (Europe)/PS3_GAME");
        let ours = description("DG", "BLES00200", "Unreal Tournament 3");
        put(&game.join("PARAM.SFO"), &ours);
        put(&game.join("USRDIR/EBOOT.BIN"), b"SCE\0 the program");
        put(&game.join("USRDIR/UTGAME/CORE.XXX"), &[7; 5000]);
        let context = context(dir.path(), None, &[]);
        let cancel = Cancel::default();
        let mut finds = look(std::slice::from_ref(&stick), &context, &mut || true);
        let games = |find: &&mut Find| matches!(find.what, What::ConsoleGame { .. });
        assert_eq!(finds.iter_mut().filter(games).count(), 2, "{finds:?}");
        // On the same drive there is nothing to copy.
        assert!(finds.iter().all(|find| find.copies.is_none()));
        for find in finds.iter_mut().filter(games) {
            find.copies = Some(find.size);
        }
        let place = |title: &str| {
            let consoles = Consoles::load(&context.data_dir);
            consoles.game_file(title).map(Path::to_owned).unwrap()
        };

        // Not wished: they stay where they are.
        bring(&finds, &[0, 1], false, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(place("dc"), stick.join("UT/disc.gdi"));

        // Stopped on the way, nothing is left, and the old place still counts.
        let stop = Cancel::default();
        let stopped = bring(&finds, &[0, 1], true, &context, &stop, &mut |_| stop.now());
        assert!(matches!(stopped, Err(InstallError::Cancelled)));
        assert!(files_below(&context.brought_dir()).is_empty());
        assert_eq!(place("dc"), stick.join("UT/disc.gdi"));

        let mut last = 0;
        let mut tell = |now: Progress| last = now.overall;
        let brought = bring(&finds, &[0, 1], true, &context, &cancel, &mut tell).unwrap();
        assert_eq!(brought.titles.len(), 2, "{brought:?}");
        assert_eq!(last, 1000);
        crate::patient::rename(&stick, dir.path().join("pulled out")).unwrap();
        let list = place("dc");
        assert_eq!(list, context.brought_dir().join("disc/disc.gdi"));
        assert!(list.with_file_name("track01.bin").is_file());
        assert!(!list.with_file_name("readme.txt").exists());
        let there = context
            .brought_dir()
            .join("UT3_v1 (Europe)/PS3_GAME/USRDIR");
        assert!(place("ut3ps3").starts_with(&there), "{:?}", place("ut3ps3"));
        assert_eq!(fs::read(there.join("UTGAME/CORE.XXX")).unwrap().len(), 5000);

        // The stick is back: the copy stays the one that is played, alone.
        crate::patient::rename(dir.path().join("pulled out"), &stick).unwrap();
        let before = files_below(&context.brought_dir());
        bring(&finds, &[0, 1], true, &context, &cancel, &mut |_| {}).unwrap();
        assert_eq!(place("dc"), list);
        assert_eq!(files_below(&context.brought_dir()), before);
    }

    fn setup(name: &str) -> Vec<u8> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/setups");
        fs::read(folder.join(name)).unwrap()
    }

    fn look_at(file: &Path, context: &Context) -> Vec<Find> {
        look(&[file.to_owned()], context, &mut || true)
    }

    #[cfg(windows)]
    #[test]
    fn of_a_patch_in_two_builds_the_one_for_the_game_is_offered() {
        let dir = tempfile::tempdir().unwrap();
        let context = context(dir.path(), None, &["ut99"]);
        let left = |names: &[&str]| {
            let (inside, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            put(
                &inside.path().join("System/UnrealTournament.exe"),
                b"program",
            );
            for name in names {
                // As the makers pack it, without a folder "." before all.
                let done = std::process::Command::new("tar")
                    .args(["--format", "zip", "-cf"])
                    .arg(folder.path().join(name))
                    .arg("-C")
                    .arg(inside.path())
                    .arg("System")
                    .status();
                assert!(done.is_ok_and(|status| status.success()));
            }
            let finds = look_at(folder.path(), &context).into_iter();
            let mut names: Vec<String> = finds.map(|find| find.name).collect();
            names.sort();
            names
        };
        let wide = "OldUnreal-UTPatch470f-Windows-amd64.zip";
        let ours = "OldUnreal-UTPatch470f-Windows-x86.zip";
        assert_eq!(left(&[wide, ours]), [ours]);
        // Better than nothing, and another version is another patch.
        assert_eq!(left(&[wide]), [wide]);
        let next = "OldUnreal-UTPatch470g-Windows-x86.zip";
        assert_eq!(left(&[wide, next]), [wide, next]);
    }

    #[test]
    fn a_mod_in_a_setup_is_told_and_goes_to_its_own_game() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mine/cool24w.exe");
        put(&file, &setup("lzma-ansi.exe"));
        // It is for 2004, whichever game the user is looking at.
        for view in [None, Some("ut2003"), Some("ut2004")] {
            let mut context = context(dir.path(), view, &["ut2003", "ut2004"]);
            context.library = true;
            let finds = look_at(&file, &context);
            assert_eq!(finds.len(), 1);
            let What::Additions { game, maps, .. } = &finds[0].what else {
                panic!("{:?}", finds[0].what);
            };
            assert_eq!((game.as_str(), *maps), ("ut2004", 1));
            assert!(finds[0].usable && finds[0].needs > 36_000);
            let note = (view == Some("ut2003")).then(|| Note::NotFor {
                game: "ut2003".to_owned(),
            });
            assert_eq!(finds[0].note, note);
            let brought = bring(
                &finds,
                &[0],
                false,
                &context,
                &Cancel::default(),
                &mut |_| {},
            )
            .unwrap();
            assert_eq!(brought.mods.len(), 1);
            assert_eq!(brought.mods[0].game, "ut2004");
            assert!(brought.mods[0].packed);
        }
        // Without that game it is said which one is missing.
        let context = context(dir.path(), Some("ut2003"), &["ut2003"]);
        let finds = look_at(&file, &context);
        assert!(matches!(
            &finds[0].what,
            What::Additions { game, installed: false, .. } if game == "ut2004"
        ));
        assert!(!finds[0].usable);
    }

    #[test]
    fn a_setup_in_an_archive_is_looked_into_as_well() {
        let dir = tempfile::tempdir().unwrap();
        for (at, name) in ["Cool.zip", "UT2004 Cool.zip"].into_iter().enumerate() {
            let folder = dir.path().join(format!("in{at}"));
            put(&folder.join("setup.exe"), &setup("zlib-solid-unicode.exe"));
            put(&folder.join("readme.txt"), b"hello");
            let archive = dir.path().join(name);
            pack(&folder, &archive, "zip");
            let context = context(dir.path(), None, &["ut2004"]);
            let finds = look_at(&archive, &context);
            assert_eq!(finds.len(), 1, "{name}");
            assert!(
                matches!(&finds[0].what, What::Additions { game, .. } if game == "ut2004"),
                "{name}: {:?}",
                finds[0].what
            );
            assert!(finds[0].usable, "{name}");
            // Also where the files go right into the game.
            let brought = bring(
                &finds,
                &[0],
                false,
                &context,
                &Cancel::default(),
                &mut |_| {},
            )
            .unwrap();
            assert!(brought.added["ut2004"] > 0, "{name}");
            let map = dir.path().join("ut2004/Maps/DM-Cool.ut2");
            assert!(map.is_file(), "{name}");
            assert!(files_below(&dir.path().join("ut2004"))
                .iter()
                .all(|file| !has(&file_name(file), &["exe", "dll"])));
            fs::remove_dir_all(dir.path().join("ut2004")).unwrap();
        }
    }

    #[test]
    fn a_damaged_file_is_told_from_one_deck16_does_not_know() {
        let dir = tempfile::tempdir().unwrap();
        let mut context = context(dir.path(), None, &[]);
        let note = |name: &str, bytes: &[u8], context: &Context| {
            let file = dir.path().join("mine").join(name);
            put(&file, bytes);
            let finds = look_at(&file, context);
            assert_eq!(finds.len(), 1, "{name}");
            assert_eq!((&finds[0].what, finds[0].usable), (&What::Unknown, false));
            finds[0].note.clone()
        };
        let noise = [b"PK\x03\x04".to_vec(), vec![7; 500]].concat();
        assert_eq!(note("game.zip", &noise, &context), Some(Note::Damaged));
        assert_eq!(note("notes.txt", b"hello", &context), None);
        // An image that says it has 4000 sectors of 2048 bytes.
        let mut image = vec![0; 40 * 2048];
        image[16 * 2048] = 1;
        image[16 * 2048 + 1..16 * 2048 + 6].copy_from_slice(b"CD001");
        image[16 * 2048 + 80..16 * 2048 + 84].copy_from_slice(&4000u32.to_le_bytes());
        image[16 * 2048 + 128..16 * 2048 + 130].copy_from_slice(&2048u16.to_le_bytes());
        assert_eq!(note("disc.iso", &image, &context), Some(Note::Damaged));
        // Some programs leave out the empty end of a disc.
        image.resize(3800 * 2048, 0);
        assert_eq!(note("disc.iso", &image, &context), None);
        // A disc for a console whose first folder lies behind its end, and a
        // setup by its right name that says it is longer.
        let mut image = vec![0; 34 * 2048];
        image[32 * 2048..32 * 2048 + 20].copy_from_slice(b"MICROSOFT*XBOX*MEDIA");
        image[32 * 2048 + 20..32 * 2048 + 24].copy_from_slice(&40u32.to_le_bytes());
        image[32 * 2048 + 24..32 * 2048 + 28].copy_from_slice(&2048u32.to_le_bytes());
        let name = "Unreal Tournament 3 (Xbox 360).iso";
        assert_eq!(note(name, &image, &context), Some(Note::Damaged));
        let mark = b"rDlPtS\xcd\xe6\xd7\x7b\x0b\x2a\x01\0\0\0\0\0\0\x01";
        let half = [&program::tests::front()[..], b"Inno Setup", mark].concat();
        let name = "setup_unreal_2_-_the_awakening.exe";
        assert_eq!(note(name, &half, &context), Some(Note::Damaged));
        // The size of a small file says nothing.
        context.known.clear();
        assert_eq!(note("disc.iso", &[0; 9000], &context), None);
        let told = serde_json::to_value(Note::Damaged).unwrap();
        assert_eq!(told, serde_json::json!({"kind": "damaged"}));
    }

    #[test]
    fn a_program_deck16_can_do_nothing_with_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let context = context(dir.path(), Some("ut2003"), &["ut2003"]);
        let file = dir.path().join("mine/some.exe");
        let note = |bytes: &[u8]| {
            put(&file, bytes);
            let finds = look_at(&file, &context);
            assert_eq!(finds.len(), 1);
            assert_eq!((&finds[0].what, finds[0].usable), (&What::Unknown, false));
            finds[0].note.clone()
        };
        let front = program::tests::front();
        assert_eq!(note(&front), Some(Note::Program));
        let maker = program::Maker::Inno;
        assert_eq!(
            note(&[&front[..], b"Inno Setup"].concat()),
            Some(Note::Setup { maker })
        );
        let whole = setup("lzma-ansi.exe");
        assert_eq!(note(&whole[..whole.len() / 2]), Some(Note::Broken));
        let nothing = stored_rar(&[("notes.txt", b"hello")]);
        assert_eq!(note(&[&front[..], &nothing].concat()), Some(Note::Nothing));
        // The interface reads them by these names.
        let told = serde_json::to_value(Note::Setup { maker }).unwrap();
        assert_eq!(
            told,
            serde_json::json!({"kind": "setup", "maker": "Inno Setup"})
        );
        let told = serde_json::to_value(Note::NotFor { game: "x".into() }).unwrap();
        assert_eq!(told, serde_json::json!({"kind": "not-for", "game": "x"}));
    }

    #[test]
    fn the_setup_of_a_game_stays_one() {
        let dir = tempfile::tempdir().unwrap();
        let context = context(dir.path(), Some("ut3"), &[]);
        let front = program::tests::front();
        let game = stored_rar(&[("Binaries/UT3.exe", b"MZ"), ("UTGame/a.upk", b"x")]);
        let file = dir.path().join("mine/UT3 setup.exe");
        put(&file, &[&front[..], &game].concat());
        let finds = look_at(&file, &context);
        assert_eq!(finds.len(), 1);
        assert!(matches!(&finds[0].what, What::Game { game, .. } if game == "ut3"));
    }

    #[test]
    fn files_made_with_2004_do_not_go_to_2003() {
        let dir = tempfile::tempdir().unwrap();
        let context = context(dir.path(), Some("ut2003"), &["ut2003", "ut2004"]);
        for (version, wanted) in [
            (120u8, "ut2003"),
            (121, "ut2003"),
            (122, "ut2004"),
            (128, "ut2004"),
        ] {
            let map = [0xc1, 0x83, 0x2a, 0x9e, version, 0, 29, 0, 1, 2];
            let folder = dir.path().join(format!("v{version}"));
            put(&folder.join("DM-Mine.ut2"), &map);
            let zip = dir.path().join(format!("v{version}.zip"));
            pack(&folder, &zip, "zip");
            for file in [folder.join("DM-Mine.ut2"), zip] {
                let finds = look_at(&file, &context);
                assert!(
                    matches!(&finds[0].what, What::Additions { game, .. } if game == wanted),
                    "{version}: {:?}",
                    finds[0].what
                );
                assert_eq!(finds[0].note.is_some(), wanted == "ut2004", "{version}");
            }
        }
    }

    #[test]
    fn figures_for_2004_are_no_better_textures_for_an_older_game() {
        let dir = tempfile::tempdir().unwrap();
        let packed = |name: &str, files: &[&str]| {
            let folder = dir.path().join(name);
            for file in files {
                put(&folder.join(file), b"package");
            }
            let zip = dir.path().join(format!("{name}.zip"));
            pack(&folder, &zip, "zip");
            zip
        };
        let figures = [
            packed("mesh", &["Animations/A.ukx", "Textures/A.utx"]),
            packed("list", &["System/B.u", "System/B.upl", "Textures/B.utx"]),
            packed("doll", &["KarmaData/C.ka", "Textures/C.utx"]),
        ];
        let better = [
            packed("hd", &["Textures/GenEarth.utx", "readme.txt"]),
            packed("hd-more", &["Textures/GenIn.utx", "System/More.u"]),
        ];
        for game in ["ut99", "unreal"] {
            let context = Context {
                hd_textures: vec!["ut99".into(), "unreal".into()],
                ..context(dir.path(), Some(game), &["ut99", "unreal", "ut2004"])
            };
            for zip in &figures {
                let what = &look_at(zip, &context)[0].what;
                assert!(
                    matches!(what, What::Additions { game, .. } if game == "ut2004"),
                    "{game}: {what:?}"
                );
            }
            for zip in &better {
                let what = &look_at(zip, &context)[0].what;
                assert!(
                    matches!(what, What::Textures { game: hd } if hd == game),
                    "{game}: {what:?}"
                );
            }
        }
    }

    #[test]
    fn skins_are_a_mod_and_no_better_textures() {
        let dir = tempfile::tempdir().unwrap();
        let packed = |name: &str, files: &[&str]| {
            let folder = dir.path().join(name);
            for file in files {
                put(&folder.join(file), b"package");
            }
            let zip = dir.path().join(format!("{name}.zip"));
            pack(&folder, &zip, "zip");
            zip
        };
        let seen = |zip: &Path, game: &str| {
            let context = Context {
                hd_textures: vec!["ut99".into(), "unreal".into()],
                ..context(dir.path(), Some(game), &["ut99", "unreal", "ut2004"])
            };
            look_at(zip, &context)[0].what.clone()
        };
        let skin = packed(
            "skin",
            &["Textures/SoldierSkins_Mine.utx", "System/Mine.int"],
        );
        // More of its own than of the game's.
        let mixed = packed("mixed", &["GenIn.utx", "MyWall.utx", "MyFloor.utx"]);
        for game in ["ut99", "unreal"] {
            for zip in [&skin, &mixed] {
                let what = seen(zip, game);
                assert!(
                    matches!(&what, What::Additions { game: to, .. } if to == game),
                    "{game}: {what:?}"
                );
            }
        }
        // The packs Deck16 offers are known by their names, whatever is in
        // them and whatever page is open.
        let offered = packed("UT99-HD-Remastered-v5", &["New/A.utx", "New/B.utx"]);
        for page in ["ut99", "unreal", "ut2004"] {
            let what = seen(&offered, page);
            assert!(
                matches!(&what, What::Textures { game } if game == "ut99"),
                "{page}: {what:?}"
            );
        }
    }

    #[test]
    fn what_the_files_say_counts_more_than_their_names_and_the_page() {
        use crate::mods::package::package_of;
        let dir = tempfile::tempdir().unwrap();
        let all = ["unreal", "ut99", "ut2003", "ut2004", "ut3"];
        let case = |name: &str, files: &[(&str, Vec<u8>)]| {
            let folder = dir.path().join(name);
            for (file, bytes) in files {
                put(&folder.join(file), bytes);
            }
            let zip = dir.path().join(format!("{name}.zip"));
            pack(&folder, &zip, "zip");
            let umod = dir.path().join(format!("{name}.umod"));
            let packed: Vec<(&str, &[u8])> =
                files.iter().map(|(n, bytes)| (*n, &bytes[..])).collect();
            put(&umod, &umod::tests::package(&packed));
            (folder, zip, umod)
        };
        let seen = |file: &Path, view: &str, here: &[&str]| {
            let context = context(dir.path(), Some(view), here);
            let finds = look_at(file, &context);
            assert_eq!(finds.len(), 1, "{file:?}");
            let What::Additions { game, .. } = &finds[0].what else {
                panic!("{file:?}: {:?}", finds[0].what);
            };
            (game.clone(), finds[0].or.clone())
        };
        let old = |needs: &[&str]| package_of(68, 0, needs);
        let sure = |game: &str| (game.to_owned(), None);
        let or = |game: &str, other: &str| (game.to_owned(), Some(other.to_owned()));
        // The name says Unreal Tournament, whichever it is.
        let ut99 = case(
            "ut99",
            &[("DM-A.unr", old(&["Engine", "Botpack", "UnrealI"]))],
        );
        let unreal = case("unreal", &[("DM-B.unr", old(&["Engine", "UnrealShare"]))]);
        let skin = case("skin", &[("Mine.utx", old(&["Engine"]))]);
        let v2003 = case("v2003", &[("DM-C.ut2", package_of(121, 29, &["Engine"]))]);
        let named = case("named", &[("My2k4.utx", package_of(121, 29, &["Engine"]))]);
        let v2004 = case("v2004", &[("Mine.u", package_of(128, 29, &["Engine"]))]);
        let ut3 = case("ut3", &[("Mine.u", package_of(512, 0, &["Engine"]))]);
        for page in all {
            for file in [&ut99.0, &ut99.1, &ut99.2] {
                assert_eq!(seen(file, page, &all), sure("ut99"), "{page}");
            }
            for file in [&unreal.0, &unreal.1, &unreal.2] {
                let wanted = match page {
                    "unreal" => sure("unreal"),
                    _ => or("unreal", "ut99"),
                };
                assert_eq!(seen(file, page, &all), wanted, "{page}");
            }
            for file in [&skin.0, &skin.1, &skin.2] {
                let wanted = match page {
                    "unreal" => or("unreal", "ut99"),
                    _ => or("ut99", "unreal"),
                };
                assert_eq!(seen(file, page, &all), wanted, "{page}");
            }
            for file in [&v2003.0, &v2003.1] {
                let wanted = match page {
                    "ut2003" => sure("ut2003"),
                    "ut2004" => or("ut2004", "ut2003"),
                    _ => or("ut2003", "ut2004"),
                };
                assert_eq!(seen(file, page, &all), wanted, "{page}");
            }
            let wanted = match page {
                "ut2003" => or("ut2003", "ut2004"),
                "ut2004" => sure("ut2004"),
                _ => or("ut2004", "ut2003"),
            };
            assert_eq!(seen(&named.1, page, &all), wanted, "{page}");
            for file in [&v2004.0, &v2004.1] {
                assert_eq!(seen(file, page, &all), sure("ut2004"), "{page}");
            }
            for file in [&ut3.0, &ut3.1] {
                assert_eq!(seen(file, page, &all), sure("ut3"), "{page}");
            }
        }
        // With one of the two there is nothing to ask.
        assert_eq!(seen(&unreal.1, "unreal", &["unreal"]), sure("unreal"));
        assert_eq!(seen(&skin.1, "ut2004", &["unreal"]), sure("unreal"));
        assert_eq!(seen(&v2003.1, "ut2004", &["ut2004"]), sure("ut2004"));
        // For a game that is not here it says so.
        let without = context(dir.path(), Some("unreal"), &["unreal"]);
        let finds = look_at(&ut99.1, &without);
        assert!(!finds[0].usable);
        assert!(matches!(&finds[0].what, What::Additions { game, .. } if game == "ut99"));
    }

    #[test]
    fn the_user_says_which_game_it_is_for() {
        let dir = tempfile::tempdir().unwrap();
        let skin = dir.path().join("mine/Skin.utx");
        put(&skin, b"textures");
        let mut context = context(dir.path(), Some("ut99"), &["unreal", "ut99"]);
        context.library = true;
        let brought = |games: &[(u32, &str)]| {
            let mut finds = look_at(&skin, &context);
            let games = games.iter().map(|(id, game)| (*id, (*game).to_owned()));
            choose(&mut finds, &games.collect());
            let cancel = Cancel::default();
            let brought = bring(&finds, &[0], false, &context, &cancel, &mut |_| {}).unwrap();
            brought.mods[0].game.clone()
        };
        assert_eq!(brought(&[]), "ut99");
        assert_eq!(brought(&[(0, "unreal")]), "unreal");
        assert_eq!(brought(&[(0, "ut99")]), "ut99");
        // Only what was offered.
        assert_eq!(brought(&[(0, "ut2004")]), "ut99");
        assert_eq!(brought(&[(1, "unreal")]), "ut99");
    }

    #[test]
    fn what_is_proven_counts_more_than_the_index() {
        use crate::mods::package::package_of;
        let dir = tempfile::tempdir().unwrap();
        let named = |needs: &[&str], here: &[&str]| {
            let zip = dir.path().join("mine.zip");
            let folder = dir.path().join("mine");
            put(&folder.join("DM-Mine.unr"), &package_of(69, 0, needs));
            pack(&folder, &zip, "zip");
            let context = context(dir.path(), Some("unreal"), here);
            let mut finds = look_at(&zip, &context);
            name_known_games(&mut finds, &context, &mut |_| Some("unreal".to_owned()));
            let What::Additions { game, .. } = &finds[0].what else {
                panic!("{:?}", finds[0].what);
            };
            (game.clone(), finds[0].proven)
        };
        let both = ["unreal", "ut99"];
        assert_eq!(named(&["Botpack"], &both), ("ut99".to_owned(), true));
        // The index decides where nothing is proven, or only its game is here.
        assert_eq!(named(&["Engine"], &both).0, "unreal");
        assert_eq!(named(&["Botpack"], &["unreal"]).0, "unreal");
    }

    #[test]
    fn an_archive_of_another_kind_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mine/MH-Mine.LZH");
        put(&file, b"\x20\x00-lh5-");
        let finds = look_at(&file, &context(dir.path(), None, &["ut99"]));
        assert_eq!((&finds[0].what, finds[0].usable), (&What::Unknown, false));
        let ending = "lzh".to_owned();
        assert_eq!(finds[0].note, Some(Note::Sealed { ending }));
        let told = serde_json::to_value(&finds[0].note).unwrap();
        assert_eq!(told, serde_json::json!({"kind": "sealed", "ending": "lzh"}));
        let told = serde_json::to_value(Note::NeedsXmp).unwrap();
        assert_eq!(told, serde_json::json!({"kind": "needs-xmp"}));
    }

    #[test]
    fn what_is_for_xmp_goes_into_its_own_folder() {
        use crate::mods::package::package_of;
        let dir = tempfile::tempdir().unwrap();
        let (map, own) = (
            dir.path().join("mine/XMP-A.unr"),
            dir.path().join("mine/A.un2"),
        );
        put(&map, &package_of(126, 0, &["Engine"]));
        put(&own, &package_of(110, 2609, &["Engine"]));
        let mut context = context(dir.path(), None, &["unreal2", "ut99"]);
        context.library = true;
        // Without it nothing is laid where it would do nothing.
        let finds = look_at(&map, &context);
        assert_eq!(
            (finds[0].usable, &finds[0].note),
            (false, &Some(Note::NeedsXmp))
        );
        let game = context
            .installed
            .iter_mut()
            .find(|one| one.game == "unreal2");
        let game = game.unwrap();
        let folder = game.place.install_dir.clone();
        game.extras.push(Extra::Xmp);
        put(&folder.join("XMP/System/U2XMP.exe"), b"program");
        for (file, wanted) in [(&map, "XMP/Maps/XMP-A.unr"), (&own, "Maps/A.un2")] {
            let finds = look_at(file, &context);
            assert!(finds[0].usable);
            let cancel = Cancel::default();
            let brought = bring(&finds, &[0], false, &context, &cancel, &mut |_| {}).unwrap();
            assert_eq!(brought.added["unreal2"], 1);
            assert!(folder.join(wanted).is_file(), "{wanted}");
        }
    }
}
