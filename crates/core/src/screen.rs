// SPDX-License-Identifier: GPL-3.0-only

//! Whether a game opens on the whole screen or in a window.
//!
//! The games have no argument for this that works everywhere. They all read
//! one line of their own settings file when they start, so that line is set
//! before. Nothing else in a file that is already there is touched.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::play::Place;
use crate::wine;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Screen {
    Fullscreen,
    Window,
}

impl std::str::FromStr for Screen {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        match text {
            "fullscreen" => Ok(Self::Fullscreen),
            "window" => Ok(Self::Window),
            _ => Err(()),
        }
    }
}

/// The sections of the settings file that decide about the window, for
/// Windows and for all other systems.
const SECTIONS: [&str; 2] = ["SDLDrv.SDLClient", "WinDrv.WindowsClient"];
/// The size of the window in a fresh settings file, in pixels. The games'
/// own 640 x 480 is a stamp on today's screens.
const WINDOW: [(&str, &str); 2] = [("WindowedViewportX", "1600"), ("WindowedViewportY", "900")];
/// Larger than any settings file of these games.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

/// Makes the game open the way the user wants it. Not to be called while
/// the game is running, because it writes its settings when it ends. `size`
/// is that of the screen in its own pixels. The games that run with Wine need
/// it, the others know best themselves.
pub fn prepare(place: &Place, screen: Screen, size: Option<(u32, u32)>) -> io::Result<()> {
    let Some(file) = &place.settings else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "it is not known where the game keeps its settings",
        ));
    };
    let (source, fresh) = if file.exists() {
        // Behind a link is the real file; the link stays.
        (fs::canonicalize(file)?, false)
    } else {
        // Before its first start the game has no settings. It would copy
        // them from its defaults, so this does the same.
        let defaults = defaults(place, file).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "the game's defaults are missing")
        })?;
        (defaults, true)
    };
    let (text, encoding) = read(&source)?;
    let mut after = text.clone();
    let size = size.filter(|_| wine::needed(&place.executable));
    for section in SECTIONS {
        let full = match screen {
            Screen::Fullscreen => "True",
            Screen::Window => "False",
        };
        after = with_value(&after, section, "StartupFullscreen", full);
        if let Some(size) = size {
            after = with_size(&after, section, size);
        } else if fresh {
            for (key, value) in WINDOW {
                after = with_value(&after, section, key, value);
            }
        }
    }
    if !fresh && after == text {
        return Ok(());
    }
    let target = if fresh { file } else { &source };
    write(target, &after, encoding)
}

/// The same for the games that are told on the command line how to open:
/// those of the third and fourth engine. `None` for all others.
pub fn arguments(game: &str, screen: Screen, size: Option<(u32, u32)>) -> Option<Vec<String>> {
    if !matches!(game, "ut3" | "ut4") {
        return None;
    }
    let mut arguments = vec![match screen {
        Screen::Fullscreen => "-fullscreen".to_owned(),
        Screen::Window => "-windowed".to_owned(),
    }];
    if let Some((width, height)) = size {
        let (width, height) = match screen {
            Screen::Fullscreen => (width, height),
            // Three quarters of the screen, in the shape of today's.
            Screen::Window => (width / 4 * 3, width / 4 * 3 / 16 * 9),
        };
        arguments.push(format!("-ResX={width}"));
        arguments.push(format!("-ResY={height}"));
    }
    Some(arguments)
}

/// Below this a size can only be the game's own choice of long ago.
const OLD_WIDTH: u32 = 1280;

/// The sizes of a game that counts in pixels, unless somebody has chosen them.
pub(crate) fn with_size(text: &str, section: &str, (width, height): (u32, u32)) -> String {
    let window = width / 4 * 3;
    let sizes = [
        ("FullscreenViewport", width, height),
        ("WindowedViewport", window, window / 16 * 9),
    ];
    let mut text = text.to_owned();
    for (name, x, y) in sizes {
        let key = format!("{name}X");
        let old = value_of(&text, section, &key).and_then(|value| value.parse().ok());
        if old.is_none_or(|old: u32| old < OLD_WIDTH) {
            text = with_value(&text, section, &key, &x.to_string());
            text = with_value(&text, section, &format!("{name}Y"), &y.to_string());
        }
    }
    text
}

/// Reads a settings file of a game.
pub(crate) fn read(path: &Path) -> io::Result<(String, Encoding)> {
    let refused = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why.to_owned());
    if fs::metadata(path)?.len() > MAX_BYTES {
        return Err(refused("the settings file is far too large"));
    }
    decode(&fs::read(path)?).ok_or_else(|| refused("the settings file cannot be read"))
}

/// Writes a settings file in one go: it is there as a whole or not at all.
pub(crate) fn write(target: &Path, text: &str, encoding: Encoding) -> io::Result<()> {
    if let Some(directory) = target.parent() {
        fs::create_dir_all(directory)?;
    }
    let mut name = target.file_name().unwrap_or_default().to_owned();
    name.push(".deck16-tmp");
    let temporary = target.with_file_name(name);
    let written = fs::write(&temporary, encode(text, encoding)).and_then(|()| {
        if let Ok(old) = fs::metadata(target) {
            fs::set_permissions(&temporary, old.permissions())?;
        }
        fs::rename(&temporary, target)
    });
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// The defaults the game makes its settings file from: `Default.ini` next
/// to `UT2004.ini`, `DefaultOSX.ini` next to `UnrealOSX.ini`.
pub(crate) fn defaults(place: &Place, file: &Path) -> Option<PathBuf> {
    let program = place.executable.file_stem()?.to_str()?;
    let rest = file.file_name()?.to_str()?.strip_prefix(program)?;
    let name = format!("Default{rest}");
    let beside = place.executable.parent()?;
    [
        beside.join(&name),
        beside.join("System").join(&name),
        beside.join("../Resources/System").join(&name),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

#[derive(Clone, Copy)]
pub(crate) enum Encoding {
    /// One byte for each character, whatever the code page.
    Bytes,
    Utf16Le,
}

/// Reads the text so that every part left alone is written back unchanged.
fn decode(bytes: &[u8]) -> Option<(String, Encoding)> {
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = rest
            .chunks(2)
            .map(|pair| Some(u16::from_le_bytes(pair.try_into().ok()?)))
            .collect::<Option<_>>()?;
        return Some((String::from_utf16(&units).ok()?, Encoding::Utf16Le));
    }
    if bytes.contains(&0) {
        return None;
    }
    Some((
        bytes.iter().map(|&byte| char::from(byte)).collect(),
        Encoding::Bytes,
    ))
}

fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        // Only what `decode` made from bytes and plain ASCII gets here.
        Encoding::Bytes => text.chars().map(|c| c as u8).collect(),
        Encoding::Utf16Le => [0xff, 0xfe]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect(),
    }
}

/// The first value of a key in one section.
pub(crate) fn value_of<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let header = format!("[{section}]");
    text.lines()
        .skip_while(|line| !line.trim().eq_ignore_ascii_case(&header))
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case(key))
        .map(|(_, value)| value.trim())
}

/// The text with one value set in one section. A section that is not there
/// is not added.
pub(crate) fn with_value(text: &str, section: &str, key: &str, value: &str) -> String {
    let header = format!("[{section}]");
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    let Some(start) = lines
        .iter()
        .position(|line| line.trim().eq_ignore_ascii_case(&header))
    else {
        return text.to_owned();
    };
    let ending = if lines[start].ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .map_or(lines.len(), |length| start + 1 + length);
    let found = lines[start + 1..end].iter().position(|line| {
        line.split_once('=')
            .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(key))
    });
    match found {
        Some(at) => {
            let line = &mut lines[start + 1 + at];
            let same = line
                .split_once('=')
                .is_some_and(|(_, old)| old.trim().eq_ignore_ascii_case(value));
            if !same {
                *line = format!("{key}={value}{ending}");
            }
        }
        None => {
            if !lines[start].ends_with('\n') {
                lines[start].push('\n');
            }
            lines.insert(start + 1, format!("{key}={value}{ending}"));
        }
    }
    lines.concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(directory: &Path) -> Place {
        Place {
            install_dir: directory.into(),
            data_dir: directory.join("data"),
            executable: directory.join("Unreal.app/Contents/MacOS/Unreal"),
            settings: Some(directory.join("data/System/UnrealOSX.ini")),
        }
    }

    fn put(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn only_the_one_line_changes() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let file = place.settings.clone().unwrap();
        put(
            &file,
            b"[Other]\r\nStartupFullscreen=True\r\n[SDLDrv.SDLClient]\r\nName=J\xf6rg\r\nstartupfullscreen=True\r\nWindowedViewportX=640\r\n\r\n[Last]\r\nA=1",
        );
        prepare(&place, Screen::Window, None).unwrap();
        assert_eq!(
            fs::read(&file).unwrap(),
            b"[Other]\r\nStartupFullscreen=True\r\n[SDLDrv.SDLClient]\r\nName=J\xf6rg\r\nStartupFullscreen=False\r\nWindowedViewportX=640\r\n\r\n[Last]\r\nA=1"
        );
        prepare(&place, Screen::Fullscreen, None).unwrap();
        assert!(String::from_utf8_lossy(&fs::read(&file).unwrap())
            .contains("\r\nStartupFullscreen=True\r\nWindowedViewportX=640"));
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_file_that_fits_already_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let file = place.settings.clone().unwrap();
        put(&file, b"[SDLDrv.SDLClient]\nStartupFullscreen=true\n");
        let before = fs::metadata(&file).unwrap().modified().unwrap();
        prepare(&place, Screen::Fullscreen, None).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn a_missing_line_is_added_to_its_section() {
        assert_eq!(
            with_value("[A]\nx=1\n[B]\ny=2\n", "A", "z", "3"),
            "[A]\nz=3\nx=1\n[B]\ny=2\n"
        );
        assert_eq!(with_value("[A]", "A", "z", "3"), "[A]\nz=3\n");
        assert_eq!(with_value("[B]\nz=1\n", "A", "z", "3"), "[B]\nz=1\n");
    }

    #[test]
    fn a_size_somebody_chose_stays() {
        let text = "[A]\nFullscreenViewportX=800\nFullscreenViewportY=600\nWindowedViewportX=1920\nWindowedViewportY=1080\n";
        assert_eq!(
            with_size(text, "A", (3456, 2234)),
            "[A]\nFullscreenViewportX=3456\nFullscreenViewportY=2234\nWindowedViewportX=1920\nWindowedViewportY=1080\n"
        );
        assert!(with_size("[A]\n", "A", (3456, 2234)).contains("WindowedViewportX=2592\n"));
        assert_eq!(with_size("[B]\n", "A", (3456, 2234)), "[B]\n");
    }

    #[test]
    fn utf_16_stays_utf_16() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        let file = place.settings.clone().unwrap();
        let text = "[SDLDrv.SDLClient]\r\nName=Żółw\r\nStartupFullscreen=True\r\n";
        put(&file, &encode(text, Encoding::Utf16Le));
        prepare(&place, Screen::Window, None).unwrap();
        assert_eq!(
            fs::read(&file).unwrap(),
            encode(&text.replace("True", "False"), Encoding::Utf16Le)
        );
    }

    #[test]
    fn before_the_first_start_the_defaults_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let place = place(dir.path());
        assert!(prepare(&place, Screen::Window, None).is_err());
        let defaults = dir
            .path()
            .join("Unreal.app/Contents/Resources/System/DefaultOSX.ini");
        let text = b"[SDLDrv.SDLClient]\nWindowedViewportX=640\nWindowedViewportY=480\nStartupFullscreen=False\n";
        put(&defaults, text);
        put(&place.executable, b"");
        prepare(&place, Screen::Fullscreen, None).unwrap();
        assert_eq!(
            fs::read_to_string(place.settings.unwrap()).unwrap(),
            "[SDLDrv.SDLClient]\nWindowedViewportX=1600\nWindowedViewportY=900\nStartupFullscreen=True\n"
        );
        assert_eq!(fs::read(&defaults).unwrap(), text);
    }
}
