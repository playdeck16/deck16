// SPDX-License-Identifier: GPL-3.0-only

//! The settings of Unreal Tournament 3 before its first start.
//!
//! The game makes them itself when it starts and there are none, and
//! measures the machine then. What Deck16 has to say about the picture, the
//! pace and the controller came too late for that start: on a small Intel it
//! drew 42 pictures a second instead of 60 at the first try. So they are made
//! here, by the rules of the game: what all games of this engine begin with,
//! then what this one changes about it.

use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// A section with its lines, both in their order.
type Sections = Vec<(String, Vec<(String, String)>)>;

fn sections(text: &str) -> Sections {
    let mut all = Sections::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            all.push((name.to_owned(), Vec::new()));
        } else if let (Some((key, value)), Some((_, lines))) =
            (line.split_once('='), all.last_mut())
        {
            lines.push((key.trim().to_owned(), value.trim().to_owned()));
        }
    }
    all
}

/// Lays the lines of one file over another, as the sign before each says:
/// `+` adds it if it is not there, `.` adds it in any case, `-` takes that
/// one away, `!` all of that name, and without one it takes the place of the
/// first.
fn lay_over(under: &mut Sections, over: Sections) {
    for (name, lines) in over {
        let there = under
            .iter()
            .position(|(other, _)| other.eq_ignore_ascii_case(&name));
        let at = there.unwrap_or_else(|| {
            under.push((name, Vec::new()));
            under.len() - 1
        });
        let own = &mut under[at].1;
        let before = own.len();
        let mut told: Vec<String> = Vec::new();
        for (key, value) in lines {
            let sign = key.chars().next().filter(|sign| "+.-!".contains(*sign));
            let key = match sign {
                Some(_) => key[1..].to_owned(),
                None => key,
            };
            let is = |line: &(String, String)| line.0.eq_ignore_ascii_case(&key);
            let first = own.iter().position(is);
            match (sign, first) {
                (Some('-'), _) => own.retain(|line| !(is(line) && line.1 == value)),
                (Some('!'), _) => own.retain(|line| !is(line)),
                (Some('+'), _) if own.iter().any(|line| is(line) && line.1 == value) => {}
                // Said twice in the same file, it is one line more.
                (None, Some(first)) if first < before && !told.contains(&key) => {
                    own[first].1 = value;
                    told.push(key);
                }
                _ => own.push((key, value)),
            }
        }
    }
}

/// When a file was written, as the game notes it: it makes its settings anew
/// once that is another time.
fn written(file: &Path) -> Option<u64> {
    let when = fs::metadata(file).ok()?.modified().ok()?;
    Some(when.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

/// The text of the settings called `kind` (such as `Engine`) for a game in
/// this folder, as it would write them at its first start.
pub(crate) fn settings(game: &Path, kind: &str) -> Option<String> {
    let base = game.join(format!("Engine/Config/Base{kind}.ini"));
    let own = game.join(format!("UTGame/Config/Default{kind}.ini"));
    let mut all = Sections::new();
    lay_over(&mut all, sections(&crate::screen::read(&base).ok()?.0));
    lay_over(&mut all, sections(&crate::screen::read(&own).ok()?.0));
    let mut text = String::new();
    for (name, lines) in &all {
        text.push_str(&format!("[{name}]\r\n"));
        for (key, value) in lines {
            text.push_str(&format!("{key}={value}\r\n"));
        }
        text.push_str("\r\n");
    }
    for (number, file) in [&base, &own].into_iter().enumerate() {
        let written = format!("{}.000000", written(file)?);
        text = crate::screen::with_value(&text, "IniVersion", &number.to_string(), &written);
    }
    Some(text.replace("%GAME%", "UT"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_game_changes_lies_over_what_all_begin_with() {
        let base = "[Core.System]\r\nPaths=..\\Engine\r\nPaths=..\\%GAME%Game\r\nPurge=60\r\n; a word\r\n[URL]\r\nPort=1\r\n";
        let own = "[Configuration]\r\nBasedOn=x\r\n[core.system]\r\n+Paths=..\\Engine\r\n+Paths=..\\More\r\n-Paths=..\\%GAME%Game\r\nPurge=30\r\n[URL]\r\n!Port=x\r\n.Port=2\r\n.Port=2\r\n";
        let mut all = sections(base);
        lay_over(&mut all, sections(own));
        let of = |name: &str| {
            let (_, lines) = all.iter().find(|(other, _)| other == name).unwrap();
            let lines = lines.iter().map(|(key, value)| format!("{key}={value}"));
            lines.collect::<Vec<_>>()
        };
        assert_eq!(
            of("Core.System"),
            ["Paths=..\\Engine", "Purge=30", "Paths=..\\More"]
        );
        assert_eq!(of("URL"), ["Port=2", "Port=2"]);
        assert_eq!(of("Configuration"), ["BasedOn=x"]);
    }
}
