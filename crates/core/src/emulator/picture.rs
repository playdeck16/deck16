// SPDX-License-Identifier: GPL-3.0-only

//! How finely the game of a console is drawn: as on the console, sharper, or
//! with as many lines as the sharpest screens have. The emulators are told at
//! every start, see [`super::set_up`]. The ports have a menu of their own for
//! it, so there the choice is written into their settings once, and what the
//! player changes in that menu afterwards stays.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::screen::value_of;
use crate::style::with_added;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Picture {
    /// The lines the console had.
    Original,
    /// What a computer of today draws without effort.
    Balanced,
    /// As many lines as a 4K screen has.
    Maximum,
}

const ALL: [Picture; 3] = [Picture::Original, Picture::Balanced, Picture::Maximum];

/// The section and the key of the ports that are built from the disc.
const LINES: (&str, &str) = ("video", "height");

/// The lines these ports draw. Graphics built into the processor get fewer,
/// see `lay_picture` in `port.rs`.
pub(super) fn lines(picture: Picture, modest: bool) -> &'static str {
    match picture {
        Picture::Original => "480",
        Picture::Balanced if modest => "720",
        Picture::Balanced => "1080",
        Picture::Maximum => "2160",
    }
}

/// The same for the port that comes finished: the share of the screen's
/// pixels in percent, the samples for each at the edges, and the filter.
fn finished(picture: Picture, modest: bool) -> [(&'static str, &'static str); 3] {
    let (percent, edges, filter) = match picture {
        Picture::Original => ("50", "0", "0"),
        Picture::Balanced if modest => ("67", "0", "4"),
        Picture::Balanced => ("100", "4", "16"),
        // 150 and 8 brought a Radeon RX 6700 XT from 179 pictures a second down
        // to 61, in 2560 by 1440.
        Picture::Maximum => ("125", "4", "16"),
    };
    [
        ("render_percent", percent),
        ("anti_aliasing", edges),
        ("anisotropic_filtering", filter),
    ]
}

/// What one of the ports is set to. `None`: to something of the player's own.
/// Without a word about it, it is what Deck16 lays at the next start.
pub(super) fn read(file: &Path, ready_made: bool, modest: bool) -> Option<Picture> {
    let text = fs::read_to_string(file).unwrap_or_default();
    if !ready_made {
        let Some(now) = value_of(&text, LINES.0, LINES.1) else {
            return Some(Picture::Balanced);
        };
        return ALL.into_iter().find(|one| lines(*one, modest) == now);
    }
    if says_nothing(&text) {
        return Some(Picture::Balanced);
    }
    let is = |(key, value): (&str, &str)| top_value(&text, key) == Some(value);
    ALL.into_iter()
        .find(|one| finished(*one, modest).into_iter().all(is))
}

/// Writes a choice into the settings of a port.
pub(super) fn write(
    file: &Path,
    ready_made: bool,
    picture: Picture,
    modest: bool,
) -> io::Result<()> {
    let mut text = match fs::read_to_string(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        read => read?,
    };
    if ready_made {
        for (key, value) in finished(picture, modest) {
            text = with_top_value(&text, key, value);
        }
    } else {
        text = with_added(&text, LINES.0, LINES.1, lines(picture, modest));
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(file, text)
}

/// The settings of the port that comes finished, with the picture it starts
/// with where they say nothing about it. It writes all of them at once, so
/// one that is there was chosen, or was there when something was.
pub(super) fn first(text: &str, modest: bool) -> Option<String> {
    says_nothing(text).then(|| {
        finished(Picture::Balanced, modest)
            .into_iter()
            .fold(text.to_owned(), |text, (key, value)| {
                with_top_value(&text, key, value)
            })
    })
}

fn says_nothing(text: &str) -> bool {
    finished(Picture::Balanced, false)
        .iter()
        .all(|(key, _)| top_value(text, key).is_none())
}

/// The lines of a TOML file before its first table.
fn top(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .take_while(|line| !line.trim_start().starts_with('['))
}

fn is_key(line: &str, key: &str) -> bool {
    line.split_once('=')
        .is_some_and(|(name, _)| name.trim() == key)
}

pub(super) fn top_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let line = top(text).find(|line| is_key(line, key))?;
    Some(line.split_once('=')?.1.trim())
}

/// With one value before the first table of a TOML file.
pub(super) fn with_top_value(text: &str, key: &str, value: &str) -> String {
    let own = format!("{key} = {value}");
    let above = top(text).count();
    let others = text
        .lines()
        .enumerate()
        .filter(|(at, line)| *at >= above || !is_key(line, key))
        .map(|(_, line)| line);
    // Before everything else: what comes later may belong to a table.
    let all: Vec<&str> = std::iter::once(own.as_str()).chain(others).collect();
    all.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_written_and_what_the_player_changes_stays() {
        let dir = tempfile::tempdir().unwrap();
        for ready_made in [false, true] {
            let file = dir.path().join(format!("deeper/{ready_made}"));
            assert_eq!(read(&file, ready_made, false), Some(Picture::Balanced));
            for modest in [false, true] {
                for picture in ALL {
                    write(&file, ready_made, picture, modest).unwrap();
                    assert_eq!(read(&file, ready_made, modest), Some(picture));
                }
            }
        }
        let built = dir.path().join("built.ini");
        fs::write(&built, "[video]\r\nheight=1440\r\nwidescreen=1\r\n").unwrap();
        assert_eq!(read(&built, false, false), None);
        write(&built, false, Picture::Original, false).unwrap();
        let text = fs::read_to_string(&built).unwrap();
        assert_eq!(text, "[video]\r\nheight=480\r\nwidescreen=1\r\n");
    }

    #[test]
    fn the_finished_port_keeps_its_other_settings_and_its_tables() {
        let own = "anti_aliasing = 2\nfps_cap = 1\n\n[keys]\nanti_aliasing = \"x\"\n";
        assert_eq!(first(own, false), None);
        let after = with_top_value(own, "anti_aliasing", "8");
        assert_eq!(
            after,
            "anti_aliasing = 8\nfps_cap = 1\n\n[keys]\nanti_aliasing = \"x\"\n"
        );
        let new = first("display_mode = 'windowed'\n", true).unwrap();
        assert_eq!(top_value(&new, "render_percent"), Some("67"));
        assert_eq!(top_value(&new, "anisotropic_filtering"), Some("4"));
        assert_eq!(top_value(&new, "display_mode"), Some("'windowed'"));
    }
}
