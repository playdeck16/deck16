// SPDX-License-Identifier: GPL-3.0-only

//! The camera of Unreal II XMP while it shows a recording.
//!
//! A recording made while playing on a server hands the screen to the
//! player who made it, and that player lacks the figure for the whole of
//! it: the picture stays where they waited to enter the field while the
//! figure runs off. No key and no command of the game points the camera
//! anywhere else while such a recording runs.
//!
//! XMP has a place of its own for small additions: its console loads the
//! plug-ins its settings name, and calls each once a picture. So Deck16
//! lays one beside the game, `Follow`, written in the language of the game
//! and made with the game's own compiler, which keeps the camera on the
//! figure the player steers. It also tells that figure how it moves, which
//! nobody does while a recording runs, so that the game lets it run, stand
//! and land instead of sliding along in one stance. See
//! `xmp_camera/Follow.uc` for what it does and what it leaves alone, and
//! `scripts/make-xmp-camera.sh` for how the package is made of it.
//!
//! The game is told of it only for the one start that shows a recording:
//! through a copy of its settings with the plug-in named in it. In a match
//! the package lies beside the game and nothing loads it.
//!
//! The package may be bound to Core and Engine and to nothing else of the
//! game. XMP reads the settings of its console, and loads the plug-in with
//! them, at the moment it takes in the library the console is in. A package
//! that needs one more library of the game right then ends the game with an
//! error before the first map: "Assertion failed: !GAutoRegister".
//!
//! What a recording made in a game of one's own shows is left as it is:
//! there the screen belongs to a spectator the game put beside the player,
//! no figure is the player's own to move, and the plug-in finds none.

use std::fs;
use std::io;
use std::path::Path;

use crate::screen;

/// The package, as the compiler of XMP made it.
const PACKAGE: &[u8] = include_bytes!("xmp_camera/Deck16Demo.u");
const PACKAGE_FILE: &str = "Deck16Demo.u";
/// How a line of the settings names the plug-in. Written like this the
/// game loads the package for it; a bare name it only looks up among what
/// is loaded already, and finds nothing.
const PLUG_IN: &str = "PlugIn=Class'Deck16Demo.Follow'";
/// The settings XMP is started with to show a recording.
const SETTINGS: &str = "deck16-watch-game.ini";
/// Where the settings name the console of the game, and the one XMP comes
/// with. The plug-ins of a console stand under the name of its class.
const ENGINE: &str = "Engine.Engine";
const CONSOLE: &str = "UI.UIConsole";

/// Lays the package beside the game, writes the settings that name it, and
/// answers with the argument that makes the game take them.
///
/// The settings are the player's, both files of them: the one the game
/// came with and the one it keeps beside it for what was changed, which it
/// looks for under the name of the first. Their own are not touched, and
/// what the game changes while it shows a recording stays in the copies,
/// which are made anew each time.
pub(crate) fn lay(settings: &Path) -> io::Result<Option<String>> {
    let (Some(system), Some(name)) = (settings.parent(), settings.file_name()) else {
        return Ok(None);
    };
    if !settings.is_file() {
        // The game has not run yet and makes its settings now.
        return Ok(None);
    }
    let (text, encoding) = screen::read(settings)?;
    let own = system.join(format!("My{}", name.to_string_lossy()));
    let own = own.is_file().then(|| screen::read(&own)).transpose()?;

    let package = system.join(PACKAGE_FILE);
    if fs::read(&package).ok().as_deref() != Some(PACKAGE) {
        screen::replace(&package, PACKAGE)?;
    }
    // What the player changed counts before what the game came with.
    let console = own
        .iter()
        .map(|(own, _)| own.as_str())
        .chain([text.as_str()])
        .find_map(|text| screen::value_of(text, ENGINE, "Console"))
        .filter(|console| !console.is_empty())
        .unwrap_or(CONSOLE);
    screen::write_as_is(&system.join(SETTINGS), &named(&text, console), encoding)?;
    let own_copy = system.join(format!("My{SETTINGS}"));
    match own {
        Some((own, encoding)) => screen::write_as_is(&own_copy, &own, encoding)?,
        None if own_copy.exists() => fs::remove_file(&own_copy)?,
        None => {}
    }
    Ok(Some(format!("-ini={SETTINGS}")))
}

/// The settings with the plug-in named among those of the console: first
/// in its section, or in a section of its own at the end. Others that are
/// named there stay.
fn named(text: &str, console: &str) -> String {
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let header = format!("[{console}]");
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    let plain = |line: &str| line.trim().to_ascii_lowercase();
    let line = format!("{PLUG_IN}{ending}");
    match lines.iter().position(|line| plain(line) == plain(&header)) {
        Some(start) => {
            let there = lines[start + 1..]
                .iter()
                .take_while(|line| !line.trim_start().starts_with('['))
                .any(|line| plain(line) == plain(PLUG_IN));
            if there {
                return text.to_owned();
            }
            lines.insert(start + 1, &line);
            lines.concat()
        }
        None => {
            let gap = match text {
                "" => "",
                _ if text.ends_with('\n') => ending,
                _ => &format!("{ending}{ending}"),
            };
            format!("{text}{gap}{header}{ending}{line}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = include_str!("xmp_camera/Follow.uc");

    fn holds(all: &[u8], part: &[u8]) -> bool {
        all.windows(part.len()).any(|window| window == part)
    }

    #[test]
    fn the_package_is_made_of_the_source_beside_it() {
        // The compiler keeps the text it was given in the package, with the
        // line ends of Windows. So a change of the source without making
        // the package anew is seen here.
        assert!(SOURCE.is_ascii());
        assert!(!SOURCE.contains('\r'));
        let kept = SOURCE.replace('\n', "\r\n");
        assert!(holds(PACKAGE, kept.as_bytes()));
        // The names the settings call it by.
        assert!(SOURCE.contains("class Follow extends ConsolePlugIn;"));
        assert!(PLUG_IN.ends_with("'Deck16Demo.Follow'"));
        assert_eq!(PACKAGE_FILE, "Deck16Demo.u");
    }

    /// The packages the plug-in takes something from, as its own list of
    /// what it takes from others names them.
    fn bound_to(package: &[u8]) -> Vec<String> {
        // A number as Unreal packs it: six bits and a sign in the first
        // byte, seven in each that follows.
        fn number(bytes: &[u8], at: &mut usize) -> usize {
            let first = bytes[*at];
            *at += 1;
            let mut value = usize::from(first & 0x3f);
            let mut more = first & 0x40 != 0;
            let mut shift = 6;
            while more {
                let next = bytes[*at];
                *at += 1;
                value |= usize::from(next & 0x7f) << shift;
                shift += 7;
                more = next & 0x80 != 0;
            }
            assert_eq!(first & 0x80, 0, "a name is not counted from behind");
            value
        }
        let word = |at: usize| {
            let bytes: [u8; 4] = package[at..at + 4].try_into().unwrap();
            usize::try_from(u32::from_le_bytes(bytes)).unwrap()
        };
        assert_eq!(word(0), 0x9E2A_83C1, "not a package of Unreal");
        let mut at = word(16);
        let names: Vec<String> = (0..word(12))
            .map(|_| {
                let length = number(package, &mut at);
                let name = String::from_utf8_lossy(&package[at..at + length - 1]).into_owned();
                at += length + 4;
                name
            })
            .collect();
        let mut at = word(32);
        let mut packages = Vec::new();
        for _ in 0..word(28) {
            number(package, &mut at);
            let class = number(package, &mut at);
            at += 4;
            let name = number(package, &mut at);
            if names[class] == "Package" {
                packages.push(names[name].clone());
            }
        }
        packages.sort();
        packages
    }

    #[test]
    fn the_package_is_bound_to_core_and_engine_alone() {
        // Bound to one more package of the game, it ends the game at its
        // start: the game loads it while it takes in the library of its
        // console, and bears no further library coming in right then.
        assert_eq!(bound_to(PACKAGE), ["Core", "Engine"]);
    }

    #[test]
    fn the_source_keeps_nothing_between_two_pictures() {
        // A plug-in lives as long as the console. What it kept of a level
        // would hold that level when the game leaves it.
        let body = SOURCE.split_once("class Follow").unwrap().1;
        assert!(!body
            .lines()
            .any(|line| line.starts_with("var ") || line.starts_with("var(")));
    }

    #[test]
    fn the_source_never_tells_the_figure_to_rest() {
        // Told that it does not move, a figure loses its speed in the game,
        // and the speed the recording carries is what the game picks the
        // stance from.
        assert!(SOURCE.contains("SetPhysics( PHYS_Walking )"));
        assert!(!SOURCE.contains("SetPhysics( PHYS_None )"));
        assert!(!SOURCE.contains("SetPhysics( PHYS_Rotating )"));
    }

    #[test]
    fn the_plug_in_is_named_under_the_console() {
        // XMP comes without a section for its console.
        let came = "[Engine.Engine]\r\nConsole=UI.UIConsole\r\n\r\n[URL]\r\nPort=7777\r\n";
        assert_eq!(
            named(came, "UI.UIConsole"),
            format!("{came}\r\n[UI.UIConsole]\r\n{PLUG_IN}\r\n")
        );
        // Without a last line end, and with nothing at all.
        assert_eq!(
            named("[URL]\r\nPort=7777", "UI.UIConsole"),
            format!("[URL]\r\nPort=7777\r\n\r\n[UI.UIConsole]\r\n{PLUG_IN}\r\n")
        );
        assert_eq!(
            named("", "UI.UIConsole"),
            format!("[UI.UIConsole]\n{PLUG_IN}\n")
        );
        // A section that is there keeps what it has, another plug-in too.
        let with =
            "[ui.uiconsole]\r\nPlugIn=Class'Other.Thing'\r\nSpeed=1\r\n[URL]\r\nPort=7777\r\n";
        let told = named(with, "UI.UIConsole");
        assert_eq!(
            told,
            format!(
                "[ui.uiconsole]\r\n{PLUG_IN}\r\nPlugIn=Class'Other.Thing'\r\nSpeed=1\r\n\
                [URL]\r\nPort=7777\r\n"
            )
        );
        // Named once, however often it is asked.
        assert_eq!(named(&told, "UI.UIConsole"), told);
        // Not taken for named by a line of another section.
        let elsewhere = format!("[UI.UIConsole]\r\nSpeed=1\r\n[Other]\r\n{PLUG_IN}\r\n");
        assert!(named(&elsewhere, "UI.UIConsole")
            .starts_with(&format!("[UI.UIConsole]\r\n{PLUG_IN}\r\nSpeed=1\r\n")));
    }

    #[test]
    fn the_game_gets_the_package_and_settings_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("System");
        fs::create_dir_all(&system).unwrap();
        let settings = system.join("U2XMP.ini");
        // Not before the game has settings.
        assert_eq!(lay(&settings).unwrap(), None);
        assert!(!system.join(PACKAGE_FILE).exists());

        let came = "[Engine.Engine]\r\nConsole=UI.UIConsole\r\n\r\n[WinDrv.WindowsClient]\r\n\
            WindowedViewportY=1084\r\n";
        fs::write(&settings, came).unwrap();
        let own = "[WinDrv.WindowsClient]\r\nWindowedViewportY=1052\r\n";
        fs::write(system.join("MyU2XMP.ini"), own).unwrap();
        // A package of an earlier Deck16 is replaced.
        fs::write(system.join(PACKAGE_FILE), "old").unwrap();

        assert_eq!(
            lay(&settings).unwrap().as_deref(),
            Some("-ini=deck16-watch-game.ini")
        );
        assert_eq!(fs::read(system.join(PACKAGE_FILE)).unwrap(), PACKAGE);
        assert_eq!(
            fs::read_to_string(system.join(SETTINGS)).unwrap(),
            format!("{came}\r\n[UI.UIConsole]\r\n{PLUG_IN}\r\n")
        );
        // What the player changed goes along as it is.
        let own_copy = system.join("Mydeck16-watch-game.ini");
        assert_eq!(fs::read_to_string(&own_copy).unwrap(), own);
        // Their own settings stay as they are.
        assert_eq!(fs::read_to_string(&settings).unwrap(), came);
        assert_eq!(fs::read_to_string(system.join("MyU2XMP.ini")).unwrap(), own);

        // A console of another name gets the plug-in under that name, and
        // the one the player chose counts before the one the game came with.
        fs::write(
            system.join("MyU2XMP.ini"),
            "[Engine.Engine]\r\nConsole=Mod.ModConsole\r\n",
        )
        .unwrap();
        lay(&settings).unwrap();
        assert!(fs::read_to_string(system.join(SETTINGS))
            .unwrap()
            .ends_with(&format!("\r\n[Mod.ModConsole]\r\n{PLUG_IN}\r\n")));

        // Without changes of theirs, none of an earlier time may count.
        fs::remove_file(system.join("MyU2XMP.ini")).unwrap();
        lay(&settings).unwrap();
        assert!(!own_copy.exists());
    }
}
