// SPDX-License-Identifier: GPL-3.0-only

//! Controller profiles: which button of the controller in the hand does what
//! a game expects of a button in that place.
//!
//! Every controller is taken by the places of its buttons, the way SDL
//! names them: the lowest of the four on the right is South, whether it
//! says A, B or ✕ on it. A profile only says where it differs from that.
//! There is one for everything and, if wanted, one for a game, which then
//! counts instead.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// A button of a controller, by its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Control {
    South,
    East,
    West,
    North,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    Back,
    Start,
    LeftStick,
    RightStick,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
}

impl Control {
    pub const ALL: [Control; 16] = [
        Control::South,
        Control::East,
        Control::West,
        Control::North,
        Control::LeftShoulder,
        Control::RightShoulder,
        Control::LeftTrigger,
        Control::RightTrigger,
        Control::Back,
        Control::Start,
        Control::LeftStick,
        Control::RightStick,
        Control::DpadUp,
        Control::DpadDown,
        Control::DpadLeft,
        Control::DpadRight,
    ];

    /// The name SDL gives the place, as PCSX2 writes it.
    pub fn sdl_name(self) -> &'static str {
        match self {
            Control::South => "FaceSouth",
            Control::East => "FaceEast",
            Control::West => "FaceWest",
            Control::North => "FaceNorth",
            Control::LeftShoulder => "LeftShoulder",
            Control::RightShoulder => "RightShoulder",
            Control::LeftTrigger => "+LeftTrigger",
            Control::RightTrigger => "+RightTrigger",
            Control::Back => "Back",
            Control::Start => "Start",
            Control::LeftStick => "LeftStick",
            Control::RightStick => "RightStick",
            Control::DpadUp => "DPadUp",
            Control::DpadDown => "DPadDown",
            Control::DpadLeft => "DPadLeft",
            Control::DpadRight => "DPadRight",
        }
    }

    /// What SDL reports for the place when it reads a controller itself, as
    /// it does with all common ones: a button by its number, a trigger by
    /// its axis.
    pub fn sdl_input(self) -> SdlInput {
        match self {
            Control::South => SdlInput::Button(0),
            Control::East => SdlInput::Button(1),
            Control::West => SdlInput::Button(2),
            Control::North => SdlInput::Button(3),
            Control::Back => SdlInput::Button(4),
            Control::Start => SdlInput::Button(6),
            Control::LeftStick => SdlInput::Button(7),
            Control::RightStick => SdlInput::Button(8),
            Control::LeftShoulder => SdlInput::Button(9),
            Control::RightShoulder => SdlInput::Button(10),
            Control::DpadUp => SdlInput::Button(11),
            Control::DpadDown => SdlInput::Button(12),
            Control::DpadLeft => SdlInput::Button(13),
            Control::DpadRight => SdlInput::Button(14),
            Control::LeftTrigger => SdlInput::Axis(4),
            Control::RightTrigger => SdlInput::Axis(5),
        }
    }

    fn of_button(number: u32) -> Option<Control> {
        Control::ALL
            .into_iter()
            .find(|control| control.sdl_input() == SdlInput::Button(number))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdlInput {
    Button(u32),
    Axis(u32),
}

/// How a controller is laid out for one game or for all.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    /// For a place the game expects, the button pressed for it instead.
    /// Places not named stay where they are.
    pub buttons: BTreeMap<Control, Control>,
    /// Pushing the right stick forward looks down.
    pub invert_look: bool,
    /// How fast the right stick looks around, in percent of what Deck16
    /// lays out. `None`: just that. For the classic games, see
    /// [`crate::classic`]; the others have it in their own menus.
    pub look_speed: Option<u32>,
}

/// The slowest and the fastest the right stick may be.
const LOOK_SPEED: RangeInclusive<u32> = 30..=250;

impl Profile {
    /// The button in the hand for a place the game expects.
    pub fn pressed_for(&self, wanted: Control) -> Control {
        self.buttons.get(&wanted).copied().unwrap_or(wanted)
    }

    /// How fast the right stick looks around, in percent.
    pub fn look_speed(&self) -> u32 {
        self.look_speed
            .unwrap_or(100)
            .clamp(*LOOK_SPEED.start(), *LOOK_SPEED.end())
    }

    /// Whether it is the way every controller comes.
    pub fn is_plain(&self) -> bool {
        !self.invert_look
            && self.look_speed() == 100
            && self
                .buttons
                .iter()
                .all(|(wanted, pressed)| wanted == pressed)
    }

    /// Without the places that stay where they are.
    fn tidied(mut self) -> Self {
        self.buttons.retain(|wanted, pressed| wanted != pressed);
        self
    }
}

/// All profiles.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Controls {
    pub all: Profile,
    pub games: BTreeMap<String, Profile>,
}

const FILE: &str = "controls.json";

impl Controls {
    /// What is kept. A file that cannot be read counts as none.
    pub fn load(data_dir: &Path) -> Self {
        fs::read(data_dir.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        fs::create_dir_all(data_dir)?;
        let temporary = data_dir.join(format!("{FILE}.{}.tmp", std::process::id()));
        let written = fs::write(&temporary, serde_json::to_vec_pretty(self)?)
            .and_then(|()| crate::patient::rename(&temporary, data_dir.join(FILE)));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written
    }

    /// The profile a game is played with.
    pub fn for_game(&self, game: &str) -> &Profile {
        self.games.get(game).unwrap_or(&self.all)
    }

    /// Sets the profile for everything (`game` left out) or for one game;
    /// `None` takes a game's own away, or puts everything back.
    pub fn set(&mut self, game: Option<&str>, profile: Option<Profile>) {
        let profile = profile.map(Profile::tidied);
        match (game, profile) {
            (None, profile) => self.all = profile.unwrap_or_default(),
            (Some(game), Some(profile)) => {
                self.games.insert(game.to_owned(), profile);
            }
            (Some(game), None) => {
                self.games.remove(game);
            }
        }
    }
}

/// Rewrites a mapping of Flycast, line by line, for a profile: a button the
/// game expects in one place is then pressed in another.
pub(crate) fn flycast_mapping(text: &str, profile: &Profile) -> String {
    let mut out = String::with_capacity(text.len());
    let mut section = "";
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = if trimmed == "[digital]" {
                "digital"
            } else if trimmed == "[analog]" {
                "analog"
            } else {
                ""
            };
            out.push_str(line);
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            out.push_str(line);
            continue;
        };
        let value = value.trim();
        let changed = match section {
            "digital" => value.split_once(':').and_then(|(code, target)| {
                let wanted = Control::of_button(code.trim().parse().ok()?)?;
                let input = match profile.pressed_for(wanted).sdl_input() {
                    SdlInput::Button(number) => format!("{number}"),
                    // Flycast lets an axis drive a button too.
                    SdlInput::Axis(number) => return Some((format!("{number}+"), target, true)),
                };
                Some((input, target, false))
            }),
            "analog" => value.split_once(':').map(|(code, target)| {
                let code = code.trim();
                let flipped = match code {
                    "3-" if profile.invert_look => "3+",
                    "3+" if profile.invert_look => "3-",
                    other => other,
                };
                let axis = match code.trim_end_matches(['+', '-']) {
                    "4" => Some(Control::LeftTrigger),
                    "5" => Some(Control::RightTrigger),
                    _ => None,
                };
                let input = match axis.map(|wanted| profile.pressed_for(wanted).sdl_input()) {
                    Some(SdlInput::Button(number)) => {
                        return (format!("{number}"), target, true);
                    }
                    Some(SdlInput::Axis(number)) => format!("{number}+"),
                    None => flipped.to_owned(),
                };
                (input, target, false)
            }),
            _ => None,
        };
        match changed {
            // A button that moved to the other kind of input goes into the
            // section of that kind; Flycast reads it from there.
            Some((input, target, moved)) => {
                let mark = if moved { "; moved " } else { "" };
                out.push_str(&format!(
                    "{}= {input}:{target}{mark}\n",
                    name.trim_end().to_owned() + " "
                ));
            }
            None => out.push_str(line),
        }
    }
    move_crossed(&out)
}

/// Moves lines marked as having changed kind into the other section and
/// numbers the binds of each section afresh.
fn move_crossed(text: &str) -> String {
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        if line.trim().starts_with('[') {
            sections.push((line.trim().to_owned(), Vec::new()));
        } else if let Some((_, lines)) = sections.last_mut() {
            lines.push(line.to_owned());
        } else {
            sections.push((String::new(), vec![line.to_owned()]));
        }
    }
    let mut moving: Vec<(String, String)> = Vec::new();
    for (header, lines) in &mut sections {
        let other = match header.as_str() {
            "[digital]" => "[analog]",
            "[analog]" => "[digital]",
            _ => continue,
        };
        lines.retain(|line| {
            if let Some(kept) = line.strip_suffix("; moved ") {
                if let Some((_, value)) = kept.split_once('=') {
                    moving.push((other.to_owned(), value.trim().to_owned()));
                }
                false
            } else {
                true
            }
        });
    }
    for (header, value) in moving {
        if let Some((_, lines)) = sections.iter_mut().find(|(name, _)| *name == header) {
            let at = lines
                .iter()
                .rposition(|line| line.trim_start().starts_with("bind"))
                .map_or(0, |at| at + 1);
            lines.insert(at, format!("bind = {value}"));
        }
    }
    let mut out = String::new();
    for (header, lines) in sections {
        if !header.is_empty() {
            out.push_str(&header);
            out.push('\n');
        }
        let mut number = 0;
        for line in lines {
            if let Some((name, value)) = line.split_once('=') {
                if name.trim().starts_with("bind") {
                    out.push_str(&format!("bind{number} = {}\n", value.trim()));
                    number += 1;
                    continue;
                }
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

/// The button everybody jumps with, for PCSX2. The game there uses it only
/// in its menus, and to walk slowly.
pub(crate) fn pcsx2_jump(profile: &Profile) -> String {
    format!("SDL-0/{}", profile.pressed_for(Control::South).sdl_name())
}

/// The controls of a PlayStation 2 controller for PCSX2: each of its
/// buttons and in which place of the controller in the hand. Unreal
/// Tournament, the one game there, looks up and down with the left stick and
/// walks with the right one. Here it is played as shooters are today: the
/// left stick moves, the right one looks, and the triggers fire, which the
/// console had on the buttons above and beside them.
pub(crate) fn pcsx2_pad(profile: &Profile) -> Vec<(&'static str, String)> {
    let at = |wanted: Control| format!("SDL-0/{}", profile.pressed_for(wanted).sdl_name());
    let look = |plain: &str, inverted: &str| {
        format!(
            "SDL-0/{}",
            if profile.invert_look { inverted } else { plain }
        )
    };
    vec![
        ("Up", at(Control::DpadUp)),
        ("Right", at(Control::DpadRight)),
        ("Down", at(Control::DpadDown)),
        ("Left", at(Control::DpadLeft)),
        ("Triangle", at(Control::North)),
        ("Circle", at(Control::East)),
        ("Cross", at(Control::South)),
        ("Square", at(Control::West)),
        ("Select", at(Control::Back)),
        ("Start", at(Control::Start)),
        ("L1", at(Control::LeftShoulder)),
        ("L2", at(Control::RightShoulder)),
        ("R1", at(Control::RightTrigger)),
        ("R2", at(Control::LeftTrigger)),
        ("L3", at(Control::LeftStick)),
        ("R3", at(Control::RightStick)),
        ("LUp", look("-RightY", "+RightY")),
        ("LDown", look("+RightY", "-RightY")),
        ("LLeft", "SDL-0/-LeftX".to_owned()),
        ("LRight", "SDL-0/+LeftX".to_owned()),
        ("RUp", "SDL-0/-LeftY".to_owned()),
        ("RDown", "SDL-0/+LeftY".to_owned()),
        ("RLeft", "SDL-0/-RightX".to_owned()),
        ("RRight", "SDL-0/+RightX".to_owned()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_of_its_own_counts_instead_and_plain_places_are_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let mut controls = Controls::load(dir.path());
        assert!(controls.for_game("ut-dreamcast").is_plain());
        let swapped = Profile {
            buttons: [
                (Control::South, Control::East),
                (Control::East, Control::East),
            ]
            .into(),
            invert_look: false,
            ..Profile::default()
        };
        controls.set(Some("ut-dreamcast"), Some(swapped));
        controls.save(dir.path()).unwrap();
        let controls = Controls::load(dir.path());
        let own = controls.for_game("ut-dreamcast");
        assert_eq!(own.buttons.len(), 1);
        assert_eq!(own.pressed_for(Control::South), Control::East);
        assert!(controls.for_game("halo").is_plain());
    }

    #[test]
    fn flycast_follows_the_profile() {
        let text = "[analog]\nbind0 = 3-:btn_y\nbind1 = 5+:btn_trigger_right\n\n[digital]\nbind0 = 0:btn_a\nbind1 = 9:btn_trigger_left\n\n[emulator]\nversion = 4\n";
        let profile = Profile {
            buttons: [
                (Control::South, Control::East),
                (Control::RightTrigger, Control::RightShoulder),
            ]
            .into(),
            invert_look: true,
            ..Profile::default()
        };
        let changed = flycast_mapping(text, &profile);
        assert!(changed.contains("bind0 = 3+:btn_y"), "{changed}");
        assert!(changed.contains("bind0 = 1:btn_a"), "{changed}");
        // The right trigger was an axis and is now a button.
        assert!(changed.contains("10:btn_trigger_right"), "{changed}");
        assert!(!changed.contains("5+:btn_trigger_right"), "{changed}");
        assert!(changed.contains("version = 4"));
        assert_eq!(flycast_mapping(text, &Profile::default()), text);
    }

    #[test]
    fn pcsx2_lays_buttons_by_place() {
        let profile = Profile {
            buttons: [
                (Control::South, Control::East),
                (Control::East, Control::South),
            ]
            .into(),
            invert_look: false,
            ..Profile::default()
        };
        let pad = pcsx2_pad(&profile);
        let of = |name| pad.iter().find(|(key, _)| *key == name).unwrap().1.clone();
        assert_eq!(of("Cross"), "SDL-0/FaceEast");
        assert_eq!(of("Circle"), "SDL-0/FaceSouth");
        assert_eq!(of("R1"), "SDL-0/+RightTrigger");
        assert_eq!(of("R2"), "SDL-0/+LeftTrigger");
    }
}
