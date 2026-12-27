// SPDX-License-Identifier: GPL-3.0-only

//! The main menu of the Unreal Tournament pre-alpha (UT4) in the look of
//! Deck16. Nothing of the game is changed or comes along: its pictures are
//! read from the user's own archive, get other colours and go into a small
//! archive beside it, which the game reads last. Where things stand and what
//! they say stays as it is.
//!
//! The letters are those of Deck16, Chakra Petch (SIL Open Font License 1.1),
//! each cut scaled so that no text of the menus is wider than it was with the
//! game's own, and every line as high as before. Nothing wraps that did not.
//!
//! The name of the archive begins like that of the game's own. Any other is
//! taken for a mod, held against a list of versions and refused.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use sha1::{Digest, Sha1};

use crate::music::ue4;

const OWN: &str = "UnrealTournament-WindowsNoEditor.pak";
const PREFIX: &str = "UnrealTournament-Deck16Menu";
/// With another number the archive is made anew.
const NAME: &str = "UnrealTournament-Deck16Menu1_P.pak";
const ASSETS: &str = "UnrealTournament/Content/RestrictedAssets/";

/// The large picture behind the main menu: one picture of this size, four by
/// four pixels in eight bytes (DXT1).
const BACK: &str = "SlateLargeImages/Background.uasset";
const BACK_SIZE: (usize, usize) = (2560, 1440);

/// The pictures on the tiles, and the frames around what is chosen.
const TILES: [&str; 10] = [
    "NewBadge1",
    "NewBadge2",
    "NewBadge3",
    "NewBadge4",
    "DMBadge",
    "CTFBadge",
    "IABadge",
    "TeamShowdownBadge",
    "BasicTraining",
    "ChallangesBackground",
];
const FRAMES: [&str; 2] = ["Highlight", "Pressed"];

const FONTS: [(&str, &[u8]); 7] = [
    (
        "UTStyle/Fonts/Lato/Lato-Bold.ttf",
        include_bytes!("ut4_menu/as-Lato-Bold.ttf"),
    ),
    (
        "UTStyle/Fonts/Lato/Lato-Regular.ttf",
        include_bytes!("ut4_menu/as-Lato-Regular.ttf"),
    ),
    (
        "UTStyle/Fonts/Lato/Lato-Light.ttf",
        include_bytes!("ut4_menu/as-Lato-Light.ttf"),
    ),
    (
        "UTStyle/Fonts/Lato/Lato-Black.ttf",
        include_bytes!("ut4_menu/as-Lato-Black.ttf"),
    ),
    ("Exo2-Bold.ttf", include_bytes!("ut4_menu/as-Exo2-Bold.ttf")),
    (
        "Exo2-Medium.ttf",
        include_bytes!("ut4_menu/as-Exo2-Medium.ttf"),
    ),
    (
        "Exo2-Regular.ttf",
        include_bytes!("ut4_menu/as-Exo2-Regular.ttf"),
    ),
];

type Colour = [f32; 3];
/// The colours of Deck16, see `ui/src/design/tokens.css`.
const GROUND: Colour = [7.0 / 255.0, 9.0 / 255.0, 12.0 / 255.0];
const ACCENT: Colour = [70.0 / 255.0, 211.0 / 255.0, 234.0 / 255.0];

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

/// Whether an archive of this name is the one made here.
pub(crate) fn is_ours(name: &str) -> bool {
    name.starts_with(PREFIX)
}

/// Lays the archive beside the game's own unless it is there. `install` is
/// the folder of the game. Not to be called while the game is running.
pub fn lay(install: &Path) -> io::Result<()> {
    let folder = install.join("UnrealTournament/Content/Paks");
    let target = folder.join(NAME);
    if target.is_file() {
        return Ok(());
    }
    let files = make(&folder.join(OWN))?;
    for file in fs::read_dir(&folder)?.flatten() {
        if is_ours(&file.file_name().to_string_lossy()) {
            fs::remove_file(file.path())?;
        }
    }
    let new = target.with_extension("new");
    let done = File::create(&new)
        .and_then(|mut file| write(&mut file, &files))
        .and_then(|()| crate::patient::rename(&new, &target));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done
}

/// What goes into the archive: paths and contents.
fn make(own: &Path) -> io::Result<Vec<(String, Vec<u8>)>> {
    let picture = |name: &str| format!("{ASSETS}Slate/UTStyle/MainPanel/{name}.png");
    let back = format!("{ASSETS}{BACK}");
    let tiles = TILES.map(picture);
    let frames = FRAMES.map(picture);
    let wanted =
        |name: &str| name == back || tiles.iter().chain(&frames).any(|picture| picture == name);
    let mut file = File::open(own)?;
    let mut files = Vec::new();
    for found in ue4::plain_files(own, &wanted)? {
        file.seek(SeekFrom::Start(found.offset))?;
        let mut bytes = vec![0; usize::try_from(found.size).map_err(|_| bad("too large"))?];
        file.read_exact(&mut bytes)?;
        let changed = if found.name == back {
            behind(bytes)?
        } else if frames.contains(&found.name) {
            painted(&bytes, |colour| {
                std::array::from_fn(|at| colour[at] * ACCENT[at])
            })?
        } else {
            painted(&bytes, tile)?
        };
        files.push((found.name, changed));
    }
    if files.is_empty() {
        return Err(bad("none of the menu's pictures are in the archive"));
    }
    for (name, font) in FONTS {
        files.push((format!("{ASSETS}Slate/{name}"), font.to_vec()));
    }
    Ok(files)
}

fn grey(colour: Colour) -> f32 {
    0.25 * colour[0] + 0.6 * colour[1] + 0.15 * colour[2]
}

/// A tile: most of its colour goes, the rest leans to Deck16's.
fn tile(colour: Colour) -> Colour {
    const TOWARDS: Colour = [0.70, 0.98, 1.06];
    let grey = grey(colour);
    std::array::from_fn(|at| {
        let less = (grey + (colour[at] - grey) * 0.42) * TOWARDS[at];
        (less - 0.5) * 1.06 + 0.47
    })
}

/// The same for the picture behind the menu, at a place in it from 0 to 1. It
/// grows out of Deck16's ground on the left, where the menu stands.
fn behind_at(colour: Colour, x: f32, y: f32) -> Colour {
    let grey = grey(colour);
    let towards = [
        (0.55 + 0.30 * grey) * 1.05,
        0.96 + 0.06 * grey,
        (1.02 + 0.04 * grey) * 1.04,
    ];
    let in_from_left = ((x - 0.30) / 0.34).clamp(0.0, 1.0);
    let to_the_rim = (((y - 0.5).abs() - 0.3) / 0.2).max(0.0);
    let shown = in_from_left
        * in_from_left
        * (3.0 - 2.0 * in_from_left)
        * (1.0 - 0.45 * to_the_rim.powf(1.5))
        * 0.92;
    let from_the_glow = ((x - 0.755) * 1.1).hypot((y - 0.98) * 1.6);
    let glow = (1.0 - from_the_glow / 0.42).max(0.0).powi(2) * 0.20;
    std::array::from_fn(|at| {
        let less = (grey + (colour[at] - grey) * 0.34) * towards[at];
        GROUND[at] * (1.0 - shown * 0.6) + less * shown + ACCENT[at] * glow * shown
    })
}

/// The asset with the large picture, with other colours. The picture stays
/// in its blocks: each holds two colours and what lies between them, and only
/// those two are changed.
fn behind(mut asset: Vec<u8>) -> io::Result<Vec<u8>> {
    let (width, height) = BACK_SIZE;
    let (across, down) = (width / 4, height / 4);
    let length = across * down * 8;
    let format = b"PF_DXT1\0";
    let named = asset
        .windows(format.len())
        .rposition(|bytes| bytes == format)
        .ok_or_else(|| bad("the picture has another format"))?;
    // Its first and number of steps in size, then the head of the only one.
    let start = named + format.len() + 32;
    let size = (width as u32).to_le_bytes();
    let size: Vec<u8> = size
        .into_iter()
        .chain((height as u32).to_le_bytes())
        .collect();
    if asset.get(start + length..start + length + 8) != Some(&size[..]) {
        return Err(bad("the picture has another size"));
    }
    for (at, block) in asset[start..start + length].chunks_exact_mut(8).enumerate() {
        let x = ((at % across) as f32 + 0.5) / across as f32;
        let y = ((at / across) as f32 + 0.5) / down as f32;
        let colour = |at: usize| u16::from_le_bytes([block[at], block[at + 1]]);
        let (one, other) = (colour(0), colour(2));
        let mut pixels = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
        let mut new = [one, other].map(|colour| packed(behind_at(unpacked(colour), x, y)));
        // Which of the two is larger says how the others are to be read.
        const FIRST_BITS: u32 = 0x5555_5555;
        if one > other {
            if new[0] < new[1] {
                new.swap(0, 1);
                pixels ^= FIRST_BITS;
            } else if new[0] == new[1] {
                pixels = 0;
            }
        } else if new[0] > new[1] {
            new.swap(0, 1);
            pixels ^= FIRST_BITS & !(pixels >> 1);
        }
        block[..2].copy_from_slice(&new[0].to_le_bytes());
        block[2..4].copy_from_slice(&new[1].to_le_bytes());
        block[4..].copy_from_slice(&pixels.to_le_bytes());
    }
    Ok(asset)
}

fn unpacked(colour: u16) -> Colour {
    [
        f32::from(colour >> 11) / 31.0,
        f32::from((colour >> 5) & 63) / 63.0,
        f32::from(colour & 31) / 31.0,
    ]
}

fn packed(colour: Colour) -> u16 {
    let part = |value: f32, most: f32| (value * most).round().clamp(0.0, most) as u16;
    part(colour[0], 31.0) << 11 | part(colour[1], 63.0) << 5 | part(colour[2], 31.0)
}

/// A PNG with other colours, as clear as it was.
fn painted(picture: &[u8], paint: impl Fn(Colour) -> Colour) -> io::Result<Vec<u8>> {
    let mut decoder = png::Decoder::new(io::Cursor::new(picture));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(io::Error::other)?;
    let size = reader
        .output_buffer_size()
        .filter(|size| *size <= 64 * 1024 * 1024)
        .ok_or_else(|| bad("too large a picture"))?;
    let mut pixels = vec![0; size];
    let about = reader.next_frame(&mut pixels).map_err(io::Error::other)?;
    let channels = match about.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return Err(bad("a picture without colours")),
    };
    pixels.truncate(about.buffer_size());
    for pixel in pixels.chunks_exact_mut(channels) {
        let colour = std::array::from_fn(|at| f32::from(pixel[at]) / 255.0);
        for (part, value) in pixel.iter_mut().zip(paint(colour)) {
            *part = (value * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    let mut made = Vec::new();
    let mut encoder = png::Encoder::new(&mut made, about.width, about.height);
    encoder.set_color(about.color_type);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&pixels))
        .map_err(io::Error::other)?;
    Ok(made)
}

/// What is said of a file in the index, and once more before the file.
fn entry(offset: u64, contents: &[u8]) -> Vec<u8> {
    let length = (contents.len() as u64).to_le_bytes();
    let mut entry = offset.to_le_bytes().to_vec();
    entry.extend(length);
    entry.extend(length);
    entry.extend([0; 4]);
    entry.extend(Sha1::digest(contents));
    entry.extend([0; 5]);
    entry
}

fn write(to: &mut impl Write, files: &[(String, Vec<u8>)]) -> io::Result<()> {
    let text = |text: &str| {
        let mut bytes = (text.len() as u32 + 1).to_le_bytes().to_vec();
        bytes.extend(text.as_bytes());
        bytes.push(0);
        bytes
    };
    let mut index = text("../../../");
    index.extend((files.len() as u32).to_le_bytes());
    let mut at = 0;
    for (name, contents) in files {
        let before = entry(0, contents);
        to.write_all(&before)?;
        to.write_all(contents)?;
        index.extend(text(name));
        index.extend(entry(at, contents));
        at += (before.len() + contents.len()) as u64;
    }
    to.write_all(&index)?;
    to.write_all(&ue4::MAGIC.to_le_bytes())?;
    to.write_all(&3_u32.to_le_bytes())?;
    to.write_all(&at.to_le_bytes())?;
    to.write_all(&(index.len() as u64).to_le_bytes())?;
    to.write_all(&Sha1::digest(&index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(pixel: [u8; 4]) -> Vec<u8> {
        let mut made = Vec::new();
        let mut encoder = png::Encoder::new(&mut made, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixel)
            .unwrap();
        made
    }

    #[test]
    fn the_archive_is_made_once_from_the_one_of_the_game() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("UnrealTournament/Content/Paks");
        fs::create_dir_all(&folder).unwrap();
        assert!(lay(home.path()).is_err());

        let (width, height) = BACK_SIZE;
        let mut asset = b"PF_DXT1\0".to_vec();
        asset.extend([0; 32]);
        // A light block, its first colour the larger.
        asset.extend([0xff, 0xff, 0, 0, 0, 0, 0, 0].repeat(width * height / 16));
        asset.extend((width as u32).to_le_bytes());
        asset.extend((height as u32).to_le_bytes());
        let frame = format!("{ASSETS}Slate/UTStyle/MainPanel/Highlight.png");
        let files = [
            (format!("{ASSETS}{BACK}"), asset.clone()),
            (frame.clone(), png_of([255, 255, 255, 128])),
            ("UnrealTournament/Other.png".to_owned(), vec![1]),
        ];
        write(&mut File::create(folder.join(OWN)).unwrap(), &files).unwrap();

        // One of an older Deck16 goes.
        fs::write(folder.join("UnrealTournament-Deck16Menu0_P.pak"), "").unwrap();
        lay(home.path()).unwrap();
        let made = folder.join(NAME);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        let found = ue4::plain_files(&made, &|_| true).unwrap();
        assert_eq!(found.len(), 2 + FONTS.len());
        let bytes = fs::read(&made).unwrap();
        let of = |name: &str| {
            let file = found.iter().find(|file| file.name == name).unwrap();
            let start = file.offset as usize;
            bytes[start..start + file.size as usize].to_vec()
        };
        assert_eq!(of(&frame), png_of([70, 211, 234, 128]));
        let back = of(&files[0].0);
        assert_eq!(back.len(), asset.len());
        // Dark on the left, the picture on the right.
        let light = |x: usize| {
            let at = 40 + (height / 8 * width / 4 + x / 4) * 8;
            grey(unpacked(u16::from_le_bytes([back[at], back[at + 1]])))
        };
        assert!(light(100) < 0.1 && light(width - 100) > 0.7);

        // Laid, it is left alone.
        fs::write(&made, "here").unwrap();
        lay(home.path()).unwrap();
        assert_eq!(fs::read(&made).unwrap(), b"here");
    }

    #[test]
    fn a_block_keeps_which_colour_each_pixel_has() {
        for (one, other) in [(0xffff_u16, 0x8410_u16), (0x8410, 0xffff)] {
            let new = [one, other].map(|colour| packed(behind_at(unpacked(colour), 0.9, 0.5)));
            assert_eq!(one > other, new[0] > new[1]);
        }
    }
}
