// SPDX-License-Identifier: GPL-3.0-only

//! A match with bots, started without the menus of the game.
//!
//! It is played the way the user set it up in the game: how many bots, how
//! good they are, how far it goes. What is changed in Deck16 is written back
//! to where the game keeps it, so the two always say the same. Unreal
//! Tournament 3 and 4 keep these things where nobody else can read them; for
//! them Deck16 remembers what was chosen.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::online;
use crate::play::{is_map_name, Installed};
use crate::screen::{self, value_of};
use crate::style::{self, with_added};

/// Where Deck16 remembers what a game does not say.
const KEPT: &str = "quick-start.json";
/// Where it notes the mutators it left out of one start.
const ASIDE: &str = "mutators-aside.json";
/// How good the bots are at most: the games count from 0, "Novice", to 7,
/// "Godlike".
const BEST: u32 = 7;
/// The players of Unreal Tournament 3 and 4 on a map, if nothing was chosen.
const USUAL_BOTS: u32 = 5;
const LONGEST: u32 = 999;

/// A kind of match a game can play with bots.
struct Kind {
    game: &'static str,
    id: &'static str,
    name: &'static str,
    /// What the maps for it begin with.
    maps: &'static [&'static str],
    /// The class of the game that plays it.
    class: &'static str,
    /// Where the game keeps how far it goes, and for how many minutes.
    /// Nothing for a kind that ends by itself.
    ends: Option<Ends>,
}

struct Ends {
    section: &'static str,
    goal: &'static str,
    time: &'static str,
    /// What the goal is called when the game starts.
    option: &'static str,
}

const fn ends(
    section: &'static str,
    goal: &'static str,
    time: &'static str,
    option: &'static str,
) -> Option<Ends> {
    Some(Ends {
        section,
        goal,
        time,
        option,
    })
}

const fn kind(
    game: &'static str,
    id: &'static str,
    name: &'static str,
    maps: &'static [&'static str],
    class: &'static str,
    ends: Option<Ends>,
) -> Kind {
    Kind {
        game,
        id,
        name,
        maps,
        class,
        ends,
    }
}

const fn of_1999(section: &'static str, goal: &'static str) -> Option<Ends> {
    ends(section, goal, "TimeLimit", goal)
}

const fn of_2003(section: &'static str) -> Option<Ends> {
    ends(section, "LastGoalScore", "LastTimeLimit", "GoalScore")
}

const fn later(section: &'static str) -> Option<Ends> {
    ends(section, "GoalScore", "TimeLimit", "GoalScore")
}

const DM: &[&str] = &["DM"];
const CTF: &[&str] = &["CTF"];
const DOM: &[&str] = &["DOM"];
const BR: &[&str] = &["BR"];

#[rustfmt::skip]
const KINDS: [Kind; 42] = [
    kind("ut99", "dm", "Deathmatch", DM, "Botpack.DeathMatchPlus", of_1999("Botpack.DeathMatchPlus", "FragLimit")),
    kind("ut99", "tdm", "Team Deathmatch", DM, "Botpack.TeamGamePlus", of_1999("Botpack.TeamGamePlus", "GoalTeamScore")),
    kind("ut99", "ctf", "Capture the Flag", CTF, "Botpack.CTFGame", of_1999("Botpack.CTFGame", "GoalTeamScore")),
    kind("ut99", "dom", "Domination", DOM, "Botpack.Domination", of_1999("Botpack.Domination", "GoalTeamScore")),
    kind("ut99", "as", "Assault", &["AS"], "Botpack.Assault", None),
    kind("ut99", "lms", "Last Man Standing", DM, "Botpack.LastManStanding", None),
    kind("ut99", "mh", "Monster Hunt", &["MH"], "MonsterHunt.MonsterHunt", None),
    kind("ut99", "jb", "Jailbreak", &["JB"], "JailBreak.JailBreak", None),
    kind("ut99", "ra", "Rocket Arena", &["RA"], "RocketArena.RocketArenaGame", None),
    kind("ut99", "scr", "Soccer", &["SCR"], "Soccer.SoccerMatch", None),

    kind("ut2003", "dm", "Deathmatch", DM, "XGame.xDeathMatch", of_2003("xInterface.Tab_IADeathMatch")),
    kind("ut2003", "tdm", "Team Deathmatch", DM, "XGame.xTeamGame", of_2003("xInterface.Tab_IATeamDeathMatch")),
    kind("ut2003", "ctf", "Capture the Flag", CTF, "XGame.xCTFGame", of_2003("xInterface.Tab_IACaptureTheFlag")),
    kind("ut2003", "dom", "Double Domination", DOM, "XGame.xDoubleDom", of_2003("xInterface.Tab_IADoubleDomination")),
    kind("ut2003", "br", "Bombing Run", BR, "XGame.xBombingRun", of_2003("xInterface.Tab_IABombingRun")),
    kind("ut2003", "lms", "Last Man Standing", DM, "BonusPack.xLastManStandingGame", None),
    kind("ut2003", "mutant", "Mutant", DM, "BonusPack.xMutantGame", None),
    kind("ut2003", "invasion", "Invasion", DM, "SkaarjPack.Invasion", None),
    kind("ut2003", "freeze", "Team Freeze", DM, "TeamFreeze.TeamFreezeTeamGame", None),
    kind("ut2003", "koth", "King of the Hill", &["KOTH"], "ChaosGames.KOTH", None),
    kind("ut2003", "duel", "Chaos Duel", &["Duel"], "ChaosGames.Duel", None),

    kind("ut2004", "dm", "Deathmatch", DM, "XGame.xDeathMatch", later("XGame.xDeathMatch")),
    kind("ut2004", "tdm", "Team Deathmatch", DM, "XGame.xTeamGame", later("XGame.xTeamGame")),
    kind("ut2004", "ctf", "Capture the Flag", CTF, "XGame.xCTFGame", later("XGame.xCTFGame")),
    kind("ut2004", "ons", "Onslaught", &["ONS"], "Onslaught.ONSOnslaughtGame", later("Onslaught.ONSOnslaughtGame")),
    kind("ut2004", "as", "Assault", &["AS"], "UT2k4Assault.ASGameInfo", None),
    kind("ut2004", "dom", "Double Domination", DOM, "XGame.xDoubleDom", later("XGame.xDoubleDom")),
    kind("ut2004", "br", "Bombing Run", BR, "XGame.xBombingRun", later("XGame.xBombingRun")),
    kind("ut2004", "invasion", "Invasion", DM, "SkaarjPack.Invasion", None),
    kind("ut2004", "tam", "Team ArenaMaster", DM, "3SPNv3141.TeamArenaMaster", None),
    kind("ut2004", "freon", "Freon", DM, "3SPNv3141.Freon", None),

    kind("ut3", "dm", "Deathmatch", DM, "UTGame.UTDeathmatch", later("UTGame.UTGame")),
    kind("ut3", "tdm", "Team Deathmatch", DM, "UTGame.UTTeamGame", later("UTGame.UTTeamGame")),
    kind("ut3", "ctf", "Capture the Flag", CTF, "UTGameContent.UTCTFGame_Content", later("UTGame.UTCTFGame")),
    kind("ut3", "vctf", "Vehicle CTF", &["VCTF"], "UTGameContent.UTVehicleCTFGame_Content", later("UTGame.UTCTFGame")),
    kind("ut3", "war", "Warfare", &["WAR"], "UTGameContent.UTOnslaughtGame_Content", later("UTGame.UTOnslaughtGame")),
    kind("ut3", "duel", "Duel", DM, "UTGame.UTDuelGame", None),

    kind("ut4", "dm", "Deathmatch", DM, "/Script/UnrealTournament.UTDMGameMode", later("")),
    kind("ut4", "tdm", "Team Deathmatch", DM, "/Script/UnrealTournament.UTTeamDMGameMode", later("")),
    kind("ut4", "ctf", "Capture the Flag", CTF, "/Script/UnrealTournament.UTCTFGameMode", later("")),
    kind("ut4", "fr", "Flag Run", &["FR"], "/Script/UnrealTournament.UTFlagRunGame", None),
    kind("ut4", "duel", "Duel", DM, "/Script/UnrealTournament.UTDuelGame", None),
];

/// How a match is played.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    /// `None` is as many as the map is made for.
    pub bots: Option<u32>,
    pub skill: u32,
    /// `None` is what the game takes by itself, 0 is no end.
    pub goal: Option<u32>,
    pub time: Option<u32>,
    /// With the mutators chosen in the game.
    pub mutators: bool,
}

/// A match to begin with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Beginning {
    pub map: String,
    /// The kind of match, by its short name. Without it, what the map is for.
    #[serde(default)]
    pub mode: Option<String>,
    /// How it is played, if it was said.
    #[serde(default)]
    pub rules: Option<Rules>,
}

impl Beginning {
    pub fn on(map: &str) -> Self {
        Beginning {
            map: map.to_owned(),
            ..Beginning::default()
        }
    }
}

/// A kind of match that can be chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mode {
    pub id: &'static str,
    pub name: &'static str,
    pub maps: Vec<String>,
    /// Whether it ends at a number of points or after some minutes.
    pub ends: bool,
    pub goal: Option<u32>,
    pub time: Option<u32>,
}

/// What a match can be started with, and how it was played last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuickStart {
    pub modes: Vec<Mode>,
    /// The kind played last.
    pub mode: Option<String>,
    /// The map played last, if it is still there.
    pub map: Option<String>,
    pub bots: Option<u32>,
    pub most_bots: u32,
    /// Whether the game knows how many bots a map is made for.
    pub fits_map: bool,
    pub skill: u32,
    /// The mutators chosen in the game, without the names of their packages.
    pub mutators: Vec<String>,
    pub use_mutators: bool,
}

/// What Deck16 remembers of one game.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    mode: Option<String>,
    map: Option<String>,
    without_mutators: bool,
    bots: Option<u32>,
    skill: Option<u32>,
    ends: BTreeMap<String, (Option<u32>, Option<u32>)>,
}

type AllKept = BTreeMap<String, Kept>;

/// The quick start of one installed game.
struct Quick<'a> {
    installed: &'a Installed,
    folder: &'a Path,
    kept: Kept,
    /// The settings file, and the one that belongs to the user.
    main: Option<Settings>,
    user: Option<Settings>,
}

/// A settings file as the game left it last. Remastered has one of its own.
struct Settings {
    files: Vec<PathBuf>,
    text: String,
}

impl Settings {
    fn open(file: &Path) -> Option<Self> {
        let mut files: Vec<PathBuf> = [file.to_owned(), style::marked(file)]
            .into_iter()
            .filter(|file| file.is_file())
            .collect();
        files.sort_by_key(|file| fs::metadata(file).and_then(|meta| meta.modified()).ok());
        let (text, _) = screen::read(files.last()?).ok()?;
        Some(Settings { files, text })
    }

    fn number(&self, section: &str, key: &str) -> Option<u32> {
        // The games write 3 as 3.000000.
        let value = value_of(&self.text, section, key)?.parse::<f64>().ok()?;
        (0.0..=f64::from(LONGEST))
            .contains(&value)
            .then_some(value as u32)
    }

    fn flag(&self, section: &str, key: &str) -> Option<bool> {
        Some(value_of(&self.text, section, key)?.eq_ignore_ascii_case("true"))
    }

    /// Sets values in every file there is, and touches none that has them.
    fn set(&self, values: &[(&str, &str, String)]) -> io::Result<()> {
        for file in &self.files {
            let (text, encoding) = screen::read(file)?;
            let mut after = text.clone();
            for (section, key, value) in values {
                let now = value_of(&after, section, key);
                let same = now.is_some_and(|now| {
                    now.eq_ignore_ascii_case(value)
                        || matches!((now.parse::<f64>(), value.parse::<f64>()), (Ok(a), Ok(b)) if a == b)
                });
                if !same {
                    after = with_added(&after, section, key, value);
                }
            }
            if after != text {
                screen::write(file, &after, encoding)?;
            }
        }
        Ok(())
    }
}

const BOTS_1999: &str = "Botpack.DeathMatchPlus";
const SKILL_1999: &str = "Botpack.ChallengeBotInfo";
const MENU_2003: &str = "xInterface.Tab_InstantActionMain";
const BOTS_2004: &str = "UnrealGame.UnrealMPGameInfo";
const SKILL_2004: &str = "Engine.GameInfo";

impl<'a> Quick<'a> {
    fn open(installed: &'a Installed, folder: &'a Path) -> Option<Self> {
        let game = installed.game.as_str();
        if !KINDS.iter().any(|kind| kind.game == game) {
            return None;
        }
        let own = installed.place.settings.as_deref();
        let (main, user) = match game {
            "ut3" => {
                let file = "My Games/Unreal Tournament 3/UTGame/Config/UTGame.ini";
                let documents = online::documents(&installed.place);
                let files = documents.iter().map(|documents| documents.join(file));
                (
                    files.into_iter().find_map(|file| Settings::open(&file)),
                    None,
                )
            }
            "ut4" => (None, None),
            _ => (
                own.and_then(Settings::open),
                own.and_then(|own| Settings::open(&own.with_file_name("User.ini"))),
            ),
        };
        Some(Quick {
            installed,
            folder,
            kept: all_kept(folder).remove(game).unwrap_or_default(),
            main,
            user,
        })
    }

    fn game(&self) -> &str {
        &self.installed.game
    }

    /// The kinds of match that are there: a mod has to be put in first.
    fn kinds(&self) -> impl Iterator<Item = &'static Kind> + '_ {
        let place = &self.installed.place;
        let systems = [&place.data_dir, &place.install_dir].map(|root| root.join("System"));
        KINDS.iter().filter(move |kind| {
            let package = kind.class.split('.').next().unwrap_or_default();
            kind.game == self.game()
                && (matches!(kind.game, "ut2004" | "ut3" | "ut4")
                    || matches!(package, "Botpack" | "XGame")
                    || systems
                        .iter()
                        .any(|system| system.join(format!("{package}.u")).is_file()))
        })
    }

    /// What is played on a map: the kind asked for, the one played last, or
    /// the first there is.
    fn kind_for(&self, map: &str, asked: Option<&str>) -> Option<&'static Kind> {
        let fitting = || self.kinds().filter(|kind| fits(kind, map));
        let named = |id: &str| fitting().find(|kind| kind.id == id);
        asked
            .and_then(named)
            .or_else(|| self.kept.mode.as_deref().and_then(named))
            .or_else(|| fitting().next())
    }

    fn bots(&self, kind: Option<&Kind>) -> Option<u32> {
        let main = self.main.as_ref();
        match self.game() {
            "ut99" => {
                let of = |section| main.and_then(|main| main.number(section, "InitialBots"));
                let own = kind.and_then(|kind| of(kind.class));
                Some(own.or_else(|| of(BOTS_1999)).unwrap_or(4))
            }
            "ut2003" => {
                let main = main?;
                let fit = main.flag(MENU_2003, "LastUseMapBots").unwrap_or(true);
                main.number(MENU_2003, "LastBotCount").filter(|_| !fit)
            }
            "ut2004" => {
                let main = main?;
                // The lowest two bits are for a match alone: 0 is a number.
                let mode = main.number(BOTS_2004, "BotMode").unwrap_or(1) & 3;
                main.number(BOTS_2004, "MinPlayers").filter(|_| mode == 0)
            }
            _ => Some(self.kept.bots.unwrap_or(USUAL_BOTS)),
        }
        .map(|bots| bots.min(self.most_bots()))
    }

    fn most_bots(&self) -> u32 {
        match self.game() {
            "ut99" => 16,
            _ => 31,
        }
    }

    fn fits_map(&self) -> bool {
        matches!(self.game(), "ut2003" | "ut2004")
    }

    fn skill(&self) -> u32 {
        let read = match self.game() {
            "ut99" => self
                .user
                .as_ref()
                .and_then(|user| user.number(SKILL_1999, "Difficulty")),
            "ut2003" => self
                .main
                .as_ref()
                .and_then(|main| main.number(MENU_2003, "LastBotSkill")),
            "ut2004" => self
                .main
                .as_ref()
                .and_then(|main| main.number(SKILL_2004, "GameDifficulty")),
            _ => self.kept.skill,
        };
        read.unwrap_or(1).min(BEST)
    }

    /// How far a match goes and for how long.
    fn ends(&self, kind: &Kind) -> (Option<u32>, Option<u32>) {
        let Some(ends) = &kind.ends else {
            return (None, None);
        };
        if let Some(kept) = self.kept.ends.get(kind.id) {
            return *kept;
        }
        let of = |section: &str, key: &str| self.main.as_ref()?.number(section, key);
        let goal = of(ends.section, ends.goal);
        let time = of(ends.section, ends.time).or_else(|| match self.game() {
            "ut99" => of(BOTS_1999, ends.time),
            "ut3" => of("UTGame.UTGame", ends.time),
            _ => None,
        });
        (goal, time)
    }

    /// Where the game keeps the mutators chosen in it: the file, the section
    /// and the key.
    fn mutator_list(&self) -> Option<(&Settings, &'static str, &'static str)> {
        let (file, sections, key): (_, &[&'static str], _) = match self.game() {
            "ut99" => (&self.main, &["UTMenu.UTMenuBotmatchCW"], "MutatorList"),
            "ut2003" => (
                &self.main,
                &["xInterface.Tab_InstantActionMutators"],
                "LastActiveMutators",
            ),
            "ut2004" => (
                &self.user,
                &["GUI2K4.UT2K4Tab_MutatorSP", "GUI2K4.UT2K4Tab_MutatorBase"],
                "LastActiveMutators",
            ),
            _ => return None,
        };
        let file = file.as_ref()?;
        let is_there = |section: &&&str| value_of(&file.text, section, key).is_some();
        let section = sections.iter().find(is_there)?;
        Some((file, *section, key))
    }

    /// The mutators chosen in the game, as it calls them.
    fn mutators(&self) -> Vec<String> {
        let list = self
            .mutator_list()
            .and_then(|(file, section, key)| value_of(&file.text, section, key))
            .unwrap_or_default();
        names_in(list)
            .filter(|name| {
                name.split('.').count() == 2
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
            })
            .map(str::to_owned)
            .collect()
    }

    fn rules(&self, kind: &Kind) -> Rules {
        let (goal, time) = self.ends(kind);
        Rules {
            bots: self.bots(Some(kind)),
            skill: self.skill(),
            goal,
            time,
            mutators: !self.kept.without_mutators,
        }
    }

    /// Writes what was chosen to where the game keeps it.
    fn keep(&mut self, kind: &'static Kind, rules: &Rules) -> io::Result<()> {
        let before = self.rules(kind);
        let skill = rules.skill.to_string();
        let mut main = Vec::new();
        let mut user = Vec::new();
        if rules.bots != before.bots {
            let number = rules.bots.map(|bots| bots.to_string());
            match self.game() {
                "ut99" => {
                    let bots = number.unwrap_or_else(|| "4".into());
                    main.push((kind.class, "InitialBots", bots));
                }
                "ut2003" => {
                    let fit = if number.is_none() { "True" } else { "False" };
                    main.push((MENU_2003, "LastUseMapBots", fit.to_owned()));
                    main.extend(number.map(|bots| (MENU_2003, "LastBotCount", bots)));
                }
                "ut2004" => {
                    let file = self.main.as_ref();
                    let now = file.and_then(|file| file.number(BOTS_2004, "BotMode"));
                    let mode = (now.unwrap_or(5) & !3) | u32::from(number.is_none());
                    main.push((BOTS_2004, "BotMode", mode.to_string()));
                    main.extend(number.map(|bots| (BOTS_2004, "MinPlayers", bots)));
                }
                _ => self.kept.bots = rules.bots,
            }
        }
        if rules.skill != before.skill {
            match self.game() {
                "ut99" => user.push((SKILL_1999, "Difficulty", skill)),
                "ut2003" => main.push((MENU_2003, "LastBotSkill", skill)),
                "ut2004" => main.push((SKILL_2004, "GameDifficulty", skill)),
                _ => self.kept.skill = Some(rules.skill),
            }
        }
        if let Some(ends) = &kind.ends {
            if matches!(self.game(), "ut3" | "ut4") {
                if (rules.goal, rules.time) != (before.goal, before.time) {
                    let chosen = (rules.goal, rules.time);
                    self.kept.ends.insert(kind.id.to_owned(), chosen);
                }
            } else {
                let goal = rules.goal.filter(|_| rules.goal != before.goal);
                let time = rules.time.filter(|_| rules.time != before.time);
                main.extend(goal.map(|goal| (ends.section, ends.goal, goal.to_string())));
                main.extend(time.map(|time| (ends.section, ends.time, time.to_string())));
            }
        }
        self.kept.mode = Some(kind.id.to_owned());
        self.kept.without_mutators = !rules.mutators;
        if let Some(file) = &self.main {
            file.set(&main)?;
        }
        if let Some(file) = &self.user {
            file.set(&user)?;
        }
        let mut all = all_kept(self.folder);
        all.insert(self.game().to_owned(), self.kept.clone());
        fs::create_dir_all(self.folder)?;
        let text = serde_json::to_string_pretty(&all).map_err(io::Error::other)?;
        fs::write(self.folder.join(KEPT), text)
    }

    /// What follows the map when the game starts.
    fn options(&self, kind: &Kind, rules: &Rules) -> String {
        let mut options = format!("?Game={}", kind.class);
        let mut add = |name: &str, value: String| {
            options.push('?');
            options.push_str(name);
            options.push('=');
            options.push_str(&value);
        };
        let bots = rules.bots.map(|bots| bots.min(self.most_bots()));
        // The game of 1999 reads both from its settings alone.
        if self.game() != "ut99" {
            add("Difficulty", rules.skill.min(BEST).to_string());
            match (self.game(), bots) {
                ("ut3", bots) => add("NumPlay", (bots.unwrap_or(USUAL_BOTS) + 1).to_string()),
                ("ut4", bots) => add("BotFill", (bots.unwrap_or(USUAL_BOTS) + 1).to_string()),
                (_, None) => add("bAutoNumBots", "true".into()),
                (_, Some(bots)) => {
                    add("bAutoNumBots", "false".into());
                    add("NumBots", bots.to_string());
                }
            }
        }
        if self.fits_map() {
            // No waiting for a click before it begins.
            add("QuickStart", "true".into());
        }
        if let Some(ends) = &kind.ends {
            for (name, value) in [(ends.option, rules.goal), ("TimeLimit", rules.time)] {
                if let Some(value) = value {
                    add(name, value.min(LONGEST).to_string());
                }
            }
        }
        let mutators = self.mutators();
        if rules.mutators && !mutators.is_empty() {
            add("Mutator", mutators.join(","));
        }
        options
    }
}

fn all_kept(folder: &Path) -> AllKept {
    fs::read(folder.join(KEPT))
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

fn fits(kind: &Kind, map: &str) -> bool {
    map.split_once('-').is_some_and(|(start, _)| {
        kind.maps
            .iter()
            .any(|known| known.eq_ignore_ascii_case(start))
    })
}

/// Whether a map is for one of the matches Deck16 knows, by its name.
pub(crate) fn for_a_match(game: &str, map: &str) -> bool {
    let mut kinds = KINDS.iter().filter(|kind| kind.game == game);
    kinds.any(|kind| fits(kind, map))
}

/// What a match can be started with. Nothing for a game without bots to
/// start with, or without a map to play on.
pub fn look(installed: &Installed, folder: &Path, maps: &[String]) -> Option<QuickStart> {
    let quick = Quick::open(installed, folder)?;
    let modes: Vec<Mode> = quick
        .kinds()
        .map(|kind| {
            let (goal, time) = quick.ends(kind);
            Mode {
                id: kind.id,
                name: kind.name,
                maps: maps.iter().filter(|map| fits(kind, map)).cloned().collect(),
                ends: kind.ends.is_some(),
                goal,
                time,
            }
        })
        .filter(|mode| !mode.maps.is_empty())
        .collect();
    let last = quick.kept.mode.clone();
    let mode = last.filter(|last| modes.iter().any(|mode| mode.id == last));
    let kind = quick
        .kinds()
        .find(|kind| Some(kind.id) == mode.as_deref())
        .or_else(|| quick.kinds().next());
    (!modes.is_empty()).then(|| QuickStart {
        bots: quick.bots(kind),
        most_bots: quick.most_bots(),
        fits_map: quick.fits_map(),
        skill: quick.skill(),
        mutators: quick
            .mutators()
            .iter()
            .map(|name| short_name(name))
            .collect(),
        use_mutators: !quick.kept.without_mutators,
        map: quick
            .kept
            .map
            .clone()
            .filter(|last| modes.iter().any(|mode| mode.maps.contains(last))),
        modes,
        mode,
    })
}

/// What the game has to be told behind the name of the map, and remembers
/// what was chosen. Empty for a map that is for no match, such as a level of
/// a story. `None` if that cannot be the name of a map.
pub fn begin(installed: &Installed, folder: &Path, beginning: &Beginning) -> Option<String> {
    if !is_map_name(&beginning.map) {
        return None;
    }
    let Some(mut quick) = Quick::open(installed, folder) else {
        return Some(String::new());
    };
    let Some(kind) = quick.kind_for(&beginning.map, beginning.mode.as_deref()) else {
        return Some(String::new());
    };
    let Some(rules) = &beginning.rules else {
        return Some(quick.options(kind, &quick.rules(kind)));
    };
    let options = quick.options(kind, rules);
    quick.kept.map = Some(beginning.map.clone());
    // A match that cannot be remembered is still played.
    let _ = quick.keep(kind, rules);
    Some(options)
}

/// The packages, in small letters, a match that begins like this is started
/// with: that of its kind and those of the mutators.
pub(crate) fn packages_for(
    installed: &Installed,
    folder: &Path,
    beginning: &Beginning,
) -> Vec<String> {
    let Some(quick) = Quick::open(installed, folder) else {
        return Vec::new();
    };
    let Some(kind) = quick.kind_for(&beginning.map, beginning.mode.as_deref()) else {
        return Vec::new();
    };
    // What is asked for now counts, not what was played last.
    let with_mutators = match &beginning.rules {
        Some(rules) => rules.mutators,
        None => !quick.kept.without_mutators,
    };
    let mutators = quick.mutators();
    let mutators = mutators.iter().map(String::as_str);
    std::iter::once(kind.class)
        .chain(mutators.filter(|_| with_mutators))
        .map(package_of)
        .collect()
}

/// The packages, in small letters, of the mutators chosen in the game,
/// whether Deck16 starts its own matches with them or not.
pub(crate) fn chosen_packages(installed: &Installed, folder: &Path) -> Vec<String> {
    let quick = Quick::open(installed, folder);
    let mutators = quick.map(|quick| quick.mutators()).unwrap_or_default();
    mutators.iter().map(|name| package_of(name)).collect()
}

fn package_of(class: &str) -> String {
    class.split('.').next().unwrap_or_default().to_lowercase()
}

fn names_in(list: &str) -> impl Iterator<Item = &str> {
    list.trim_matches('"')
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// A list of mutators that was made shorter for one start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Aside {
    file: PathBuf,
    section: String,
    key: String,
    before: String,
    left: String,
}

type AllAside = BTreeMap<String, Vec<Aside>>;

fn all_aside(folder: &Path) -> AllAside {
    fs::read(folder.join(ASIDE))
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

fn note_aside(folder: &Path, all: &AllAside) -> io::Result<()> {
    let file = folder.join(ASIDE);
    if all.is_empty() {
        return match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(folder)?;
    let text = serde_json::to_string_pretty(all).map_err(io::Error::other)?;
    fs::write(file, text)
}

/// Takes the mutators of these packages out of those chosen in the game, for
/// one start: something they need is missing, and a match begun in the menu
/// of the game would end with an error. [`put_back`] undoes it. Answers with
/// the names of the ones that were taken out.
pub(crate) fn set_aside(
    installed: &Installed,
    folder: &Path,
    packages: &[String],
) -> io::Result<Vec<String>> {
    let Some(quick) = Quick::open(installed, folder) else {
        return Ok(Vec::new());
    };
    let Some((settings, section, key)) = quick.mutator_list() else {
        return Ok(Vec::new());
    };
    let goes = |name: &str| packages.contains(&package_of(name));
    let mut notes = Vec::new();
    for file in &settings.files {
        let (text, _) = screen::read(file)?;
        let Some(before) = value_of(&text, section, key) else {
            continue;
        };
        if !names_in(before).any(goes) {
            continue;
        }
        let stay: Vec<&str> = names_in(before).filter(|name| !goes(name)).collect();
        let quote = if before.starts_with('"') { "\"" } else { "" };
        notes.push(Aside {
            file: file.clone(),
            section: section.to_owned(),
            key: key.to_owned(),
            before: before.to_owned(),
            left: format!("{quote}{}{quote}", stay.join(",")),
        });
    }
    if notes.is_empty() {
        return Ok(Vec::new());
    }
    // Noted first: whatever happens from here on, the way back is known.
    let mut all = all_aside(folder);
    all.insert(installed.game.clone(), notes.clone());
    note_aside(folder, &all)?;
    for note in &notes {
        replace(note, &note.left)?;
    }
    let gone = quick.mutators().into_iter().filter(|name| goes(name));
    Ok(gone.map(|name| short_name(&name)).collect())
}

/// Puts the mutators back that were left out of a start. What was chosen in
/// the game meanwhile stays: the last word counts. Not to be called while
/// the game is running.
pub fn put_back(folder: &Path, game: &str) -> io::Result<()> {
    let mut all = all_aside(folder);
    let Some(notes) = all.remove(game) else {
        return Ok(());
    };
    for note in &notes {
        if !note.file.is_file() {
            continue;
        }
        let (text, _) = screen::read(&note.file)?;
        let now = value_of(&text, &note.section, &note.key).unwrap_or_default();
        if names_in(now).eq(names_in(&note.left)) {
            replace(note, &note.before)?;
        }
    }
    note_aside(folder, &all)
}

fn replace(note: &Aside, value: &str) -> io::Result<()> {
    let (text, encoding) = screen::read(&note.file)?;
    let after = with_added(&text, &note.section, &note.key, value);
    if after == text {
        return Ok(());
    }
    screen::write(&note.file, &after, encoding)
}

/// A mutator without the name of its package, as people call it.
fn short_name(name: &str) -> String {
    let name = name.split('.').nth(1).unwrap_or(name);
    name.trim_start_matches("Mut").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::Place;

    fn game(dir: &Path, game: &str, settings: &str) -> Installed {
        Installed {
            game: game.into(),
            version: None,
            complete: true,
            running: false,
            needs_key: false,
            takes_key: false,
            tried: None,
            extras: Vec::new(),
            place: Place {
                install_dir: dir.into(),
                data_dir: dir.into(),
                executable: dir.join("game"),
                settings: Some(dir.join("System").join(settings)),
            },
        }
    }

    fn put(dir: &Path, name: &str, text: &str) {
        fs::create_dir_all(dir.join("System")).unwrap();
        fs::write(dir.join("System").join(name), text).unwrap();
    }

    fn on(map: &str, mode: &str, rules: Rules) -> Beginning {
        Beginning {
            map: map.into(),
            mode: Some(mode.into()),
            rules: Some(rules),
        }
    }

    #[test]
    fn a_match_of_1999_is_played_as_the_game_has_it() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        put(
            dir,
            "UnrealTournament.ini",
            "[Botpack.DeathMatchPlus]\r\nFragLimit=30\r\nTimeLimit=0\r\nInitialBots=4\r\n[Botpack.CTFGame]\r\nGoalTeamScore=3\r\n[UTMenu.UTMenuBotmatchCW]\r\nMutatorList=Botpack.InstaGibDM,Evil?x\r\n",
        );
        put(
            dir,
            "User.ini",
            "[Botpack.ChallengeBotInfo]\r\nDifficulty=2\r\n",
        );
        let ut = game(dir, "ut99", "UnrealTournament.ini");
        let maps = ["CTF-Face".to_owned(), "DM-Deck16][".into()];
        let quick = look(&ut, dir, &maps).unwrap();
        let modes: Vec<_> = quick.modes.iter().map(|mode| mode.id).collect();
        assert_eq!(modes, ["dm", "tdm", "ctf", "lms"]);
        assert_eq!((quick.bots, quick.skill), (Some(4), 2));
        assert_eq!(quick.mutators, ["InstaGibDM"]);
        assert_eq!(
            begin(&ut, dir, &Beginning::on("ctf-Face")).unwrap(),
            "?Game=Botpack.CTFGame?GoalTeamScore=3?TimeLimit=0?Mutator=Botpack.InstaGibDM"
        );
        // What is chosen goes back to where the game keeps it.
        let rules = Rules {
            bots: Some(7),
            skill: 5,
            goal: Some(5),
            time: Some(10),
            mutators: false,
        };
        assert_eq!(
            begin(&ut, dir, &on("CTF-Face", "ctf", rules.clone())).unwrap(),
            "?Game=Botpack.CTFGame?GoalTeamScore=5?TimeLimit=10"
        );
        let text = fs::read_to_string(dir.join("System/UnrealTournament.ini")).unwrap();
        assert_eq!(value_of(&text, "Botpack.CTFGame", "InitialBots"), Some("7"));
        assert_eq!(value_of(&text, "Botpack.CTFGame", "TimeLimit"), Some("10"));
        assert_eq!(value_of(&text, BOTS_1999, "InitialBots"), Some("4"));
        let user = fs::read_to_string(dir.join("System/User.ini")).unwrap();
        assert_eq!(value_of(&user, SKILL_1999, "Difficulty"), Some("5"));
        let quick = look(&ut, dir, &maps).unwrap();
        assert_eq!(quick.mode.as_deref(), Some("ctf"));
        assert_eq!((quick.bots, quick.skill), (Some(7), 5));
        assert!(!quick.use_mutators);
    }

    #[test]
    fn every_game_gets_its_own_list_back() {
        for (id, main, file, section, key, before, left) in [
            (
                "ut99",
                "UnrealTournament.ini",
                "UnrealTournament.ini",
                "UTMenu.UTMenuBotmatchCW",
                "MutatorList",
                "Botpack.InstaGibDM,Odd.Thing",
                "Botpack.InstaGibDM",
            ),
            (
                "ut2004",
                "UT2004.ini",
                "User.ini",
                "GUI2K4.UT2K4Tab_MutatorBase",
                "LastActiveMutators",
                "\"Odd.MutThing,XGame.MutInstaGib\"",
                "\"XGame.MutInstaGib\"",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let dir = dir.path();
            put(dir, main, "[URL]\r\nName=Me\r\n");
            let with = |list: &str| format!("[{section}]\r\n{key}={list}\r\n");
            put(dir, file, &with(before));
            let installed = game(dir, id, main);
            assert!(chosen_packages(&installed, dir).contains(&"odd".to_owned()));
            let gone = set_aside(&installed, dir, &["odd".to_owned()]).unwrap();
            assert_eq!(gone, ["Thing"], "{id}");
            let text = || fs::read_to_string(dir.join("System").join(file)).unwrap();
            assert_eq!(text(), with(left), "{id}");
            put_back(dir, id).unwrap();
            assert_eq!(text(), with(before), "{id}");
            put_back(dir, id).unwrap();
        }
    }

    #[test]
    fn mods_are_played_once_they_are_there() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let ut = game(dir, "ut99", "UnrealTournament.ini");
        let hunt = Beginning::on("MH-Canyon");
        assert_eq!(begin(&ut, dir, &hunt).unwrap(), "");
        put(dir, "MonsterHunt.u", "");
        assert_eq!(
            begin(&ut, dir, &hunt).unwrap(),
            "?Game=MonsterHunt.MonsterHunt"
        );
        assert_eq!(begin(&ut, dir, &Beginning::on("DM-X?Game=Evil.Evil")), None);
        let unreal = game(dir, "unreal", "Unreal.ini");
        assert_eq!(begin(&unreal, dir, &Beginning::on("Dig")).unwrap(), "");
    }

    #[test]
    fn later_games_are_told_everything() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        put(
            dir,
            "UT2004.ini",
            "[Engine.GameInfo]\nGameDifficulty=3.000000\n[XGame.xCTFGame]\nGoalScore=3\nTimeLimit=20\n[UnrealGame.UnrealMPGameInfo]\nBotMode=5\nMinPlayers=0\n",
        );
        let ut = game(dir, "ut2004", "UT2004.ini");
        let map = "CTF-Face3";
        assert_eq!(
            begin(&ut, dir, &Beginning::on(map)).unwrap(),
            "?Game=XGame.xCTFGame?Difficulty=3?bAutoNumBots=true?QuickStart=true?GoalScore=3?TimeLimit=20"
        );
        let rules = Rules {
            bots: Some(9),
            skill: 3,
            goal: Some(3),
            time: Some(20),
            mutators: true,
        };
        let options = begin(&ut, dir, &on(map, "ctf", rules)).unwrap();
        assert!(options.contains("?bAutoNumBots=false?NumBots=9?"));
        let text = fs::read_to_string(dir.join("System/UT2004.ini")).unwrap();
        assert_eq!(value_of(&text, BOTS_2004, "BotMode"), Some("4"));
        assert_eq!(value_of(&text, BOTS_2004, "MinPlayers"), Some("9"));
        // Not written anew, only because the game writes it another way.
        assert_eq!(
            value_of(&text, SKILL_2004, "GameDifficulty"),
            Some("3.000000")
        );
    }

    #[test]
    fn what_a_game_does_not_say_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut ut = game(dir, "ut4", "none");
        ut.place.settings = None;
        let rules = Rules {
            bots: Some(3),
            skill: 6,
            goal: None,
            time: Some(5),
            mutators: true,
        };
        let first = begin(&ut, dir, &on("DM-Chill", "tdm", rules)).unwrap();
        assert_eq!(
            first,
            "?Game=/Script/UnrealTournament.UTTeamDMGameMode?Difficulty=6?BotFill=4?TimeLimit=5"
        );
        assert_eq!(begin(&ut, dir, &Beginning::on("DM-Chill")).unwrap(), first);
    }
}
