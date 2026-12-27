// SPDX-License-Identifier: GPL-3.0-only

//! The pictures of The Vault: scans of rare editions and whole manuals. And
//! those of maps and mods, which come the same way from the Unreal Archive.
//!
//! They belong to others. Where the app does not bring them along, each
//! comes from the Internet Archive when somebody looks at it, and is kept
//! for the next time. What can be fetched is in a list; nothing else is.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, LazyLock, Mutex, PoisonError};

use image::codecs::jpeg::JpegEncoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::art::Art;
use crate::mods::archive::picture_address;
use crate::web::{self, WebError};

/// Directory of these pictures inside the Deck16 data directory.
pub const DIR_NAME: &str = "vault";

/// Upper bound for one page. The archive makes them in the size asked for,
/// so there is no checksum to hold them to.
const MAX_PAGE_BYTES: u64 = 6 * 1024 * 1024;

/// How many are fetched at once. The archive is a gift; be gentle with it.
const AT_ONCE: usize = 4;
/// A small page goes ahead while that many large ones are still coming, so
/// that a page turned to shows something at once.
const SMALL_AT_ONCE: usize = AT_ONCE + 2;
/// The width a small page is asked for in: a few kilobytes, sharp enough
/// to see what is on it.
const SMALL_PAGE_WIDTH: u32 = 300;

/// Pictures of maps and mods come from the Unreal Archive, under this and
/// the name they have there. See [`crate::mods`].
const MODS: &str = "mods/";
/// `mods/<name>/small` is the same picture for a card. The archive has only
/// the original, so Deck16 makes the small one itself and keeps it.
const SMALL: &str = "/small";
/// Where the small ones are kept, beside the others.
const SMALL_DIR: &str = "mods-small";
/// The longest side of a small one: a card on a screen with fine pixels.
const SMALL_SIDE: u32 = 640;
/// They are a tenth of the size, so far more of them may stay.
const SMALL_KEPT: usize = 4000;
/// They are small, and a page of them shows two dozen.
const MODS_AT_ONCE: usize = 10;
/// How many of them are kept. Looking around goes through thousands.
const MODS_KEPT: usize = 800;
/// Upper bound for one of them: the large ones of a gallery are bigger
/// than a page of a book.
const MOD_PICTURE_BYTES: u64 = 12 * 1024 * 1024;
/// Pages of each book fetched ahead, so that opening one is quick.
const PAGES_AHEAD: u32 = 3;

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("there is no picture \"{0}\" in the vault")]
    Unknown(String),
    #[error(transparent)]
    Web(#[from] WebError),
    #[error("the picture \"{0}\" is not what was expected")]
    Wrong(String),
}

#[derive(Debug, Deserialize)]
struct Picture {
    item: String,
    file: String,
    size: u64,
    sha256: String,
}

#[derive(Debug, Deserialize)]
struct Book {
    item: String,
    pages: u32,
    /// The width the pages are asked for in, in pixels.
    width: u32,
}

#[derive(Debug, Deserialize)]
struct List {
    pictures: BTreeMap<String, Picture>,
    books: BTreeMap<String, Book>,
}

static LIST: LazyLock<List> = LazyLock::new(|| {
    serde_json::from_str(include_str!("vault.json")).expect("vault.json lists pictures and books")
});

/// One thing to fetch.
struct Wanted<'a> {
    address: String,
    limit: u64,
    sha256: Option<&'a str>,
    at_once: usize,
}

/// `anthology-front` is a picture, `anthology-front/small` the same for a
/// button, and `unreal-de/3` the fourth page of a book.
fn wanted(name: &str) -> Option<Wanted<'static>> {
    if let Some(name) = name.strip_prefix(MODS) {
        return Some(Wanted {
            address: picture_address(name)?,
            limit: MOD_PICTURE_BYTES,
            sha256: None,
            at_once: MODS_AT_ONCE,
        });
    }
    let list = &*LIST;
    if let Some(name) = name.strip_suffix("/small") {
        if let Some((book, page)) = page_of(name) {
            return Some(Wanted {
                address: format!(
                    "https://archive.org/download/{}/page/n{page}_w{SMALL_PAGE_WIDTH}.jpg",
                    book.item
                ),
                limit: MAX_PAGE_BYTES,
                sha256: None,
                at_once: SMALL_AT_ONCE,
            });
        }
        let Picture { item, file, .. } = list.pictures.get(name)?;
        let (stem, _) = file.rsplit_once('.')?;
        return Some(Wanted {
            address: format!("https://archive.org/download/{item}/{stem}_thumb.jpg"),
            limit: MAX_PAGE_BYTES,
            sha256: None,
            at_once: AT_ONCE,
        });
    }
    if name.contains('/') {
        let (Book { item, width, .. }, page) = page_of(name)?;
        return Some(Wanted {
            address: format!("https://archive.org/download/{item}/page/n{page}_w{width}.jpg"),
            limit: MAX_PAGE_BYTES,
            sha256: None,
            at_once: AT_ONCE,
        });
    }
    let Picture {
        item,
        file,
        size,
        sha256,
    } = list.pictures.get(name)?;
    Some(Wanted {
        address: format!("https://archive.org/download/{item}/{file}"),
        limit: *size,
        sha256: Some(sha256),
        at_once: AT_ONCE,
    })
}

/// What [`Vault::warm`] goes through, in its order.
fn ahead(more: &[String]) -> impl Iterator<Item = String> + '_ {
    let list = &*LIST;
    let small = list.pictures.keys().map(|name| format!("{name}/small"));
    let large = list.pictures.keys().cloned();
    let pages = list.books.iter().flat_map(|(book, Book { pages, .. })| {
        (0..PAGES_AHEAD.min(*pages)).map(move |page| format!("{book}/{page}"))
    });
    small.chain(large).chain(pages).chain(more.iter().cloned())
}

/// The book and page number of `book/page`.
fn page_of(name: &str) -> Option<(&'static Book, u32)> {
    let (book, page) = name.split_once('/')?;
    let book = LIST.books.get(book)?;
    // Written the one way it is kept on the disk: no "+1", no "01".
    let number: u32 = page.parse().ok()?;
    (number < book.pages && number.to_string() == page).then_some((book, number))
}

fn media_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        _ => None,
    }
}

/// Where the app has its own copy of a recommended mod's picture, below the
/// folder of its pictures. `name` is the one the archive has, which is too
/// long for a file, so half of its checksum stands for it.
pub fn pick_picture(name: &str) -> String {
    let sum = format!("{:x}", Sha256::digest(name.as_bytes()));
    format!("mods/picks/{}.jpg", &sum[..32])
}

/// Gives out the pictures and keeps them.
#[derive(Debug)]
pub struct Vault {
    folder: PathBuf,
    /// What is being fetched right now.
    busy: Mutex<HashSet<String>>,
    done: Condvar,
}

impl Vault {
    pub fn new(data_dir: &Path) -> Self {
        Vault {
            folder: data_dir.join(DIR_NAME),
            busy: Mutex::default(),
            done: Condvar::new(),
        }
    }

    /// The picture with this name, from the disk or else from the archive.
    /// Takes as long as the archive takes.
    pub fn picture(&self, name: &str) -> Result<Art, VaultError> {
        self.picture_with(name, |wanted| web::fetch(&wanted.address, wanted.limit))
    }

    /// Everything in the list, fetched ahead one by one, the buttons first,
    /// then the pictures and the first pages of the books, then `more`.
    /// What is kept already costs nothing; what fails is tried next time.
    /// What is `there` without the archive, because the app brought it
    /// along, is left out.
    pub fn warm(&self, more: &[String], there: impl Fn(&str) -> bool) {
        for name in ahead(more).filter(|name| !there(name)) {
            let _ = self.picture(&name);
        }
    }

    fn picture_with(
        &self,
        name: &str,
        fetch: impl FnOnce(&Wanted) -> Result<Vec<u8>, WebError>,
    ) -> Result<Art, VaultError> {
        if let Some(large) = name
            .strip_suffix(SMALL)
            .filter(|name| name.starts_with(MODS))
        {
            return self.small_with(large, fetch);
        }
        let wanted = wanted(name).ok_or_else(|| VaultError::Unknown(name.to_owned()))?;
        let file = self.file(name);
        if let Some(art) = kept(&file) {
            return Ok(art);
        }
        let _turn = self.turn(name, wanted.at_once);
        // Somebody else may just have fetched it.
        if let Some(art) = kept(&file) {
            return Ok(art);
        }
        let bytes = fetch(&wanted)?;
        let right = wanted
            .sha256
            .is_none_or(|sha256| format!("{:x}", Sha256::digest(&bytes)) == sha256);
        let media_type = media_type(&bytes)
            .filter(|_| right)
            .ok_or_else(|| VaultError::Wrong(name.to_owned()))?;
        // A full disk is no reason not to show it.
        let half = file.with_extension("half");
        let folder = file.parent().unwrap_or(&self.folder);
        let _ = fs::create_dir_all(folder)
            .and_then(|()| fs::write(&half, &bytes))
            .and_then(|()| crate::patient::rename(&half, &file));
        if name.starts_with(MODS) {
            keep_newest(folder, MODS_KEPT);
        }
        Ok(Art { bytes, media_type })
    }

    /// The small copy of a mod's picture, made from the original once.
    fn small_with(
        &self,
        large: &str,
        fetch: impl FnOnce(&Wanted) -> Result<Vec<u8>, WebError>,
    ) -> Result<Art, VaultError> {
        let folder = self.folder.join(SMALL_DIR);
        let file = folder.join(format!("{:x}", Sha256::digest(large.as_bytes())));
        if let Some(art) = kept(&file) {
            return Ok(art);
        }
        let original = self.picture_with(large, fetch)?;
        // One after the other: a large one takes much memory while it is read.
        static READING: Mutex<()> = Mutex::new(());
        let reading = READING.lock().unwrap_or_else(PoisonError::into_inner);
        let made = smaller(&original.bytes);
        drop(reading);
        // Small already, and kept so that it is not looked at each time. What
        // cannot be read here the page may still be able to show.
        let kept_as_is = made.is_none();
        if kept_as_is && original.bytes.len() > 1024 * 1024 {
            return Ok(original);
        }
        let bytes = made.unwrap_or(original.bytes);
        let half = file.with_extension("half");
        let _ = fs::create_dir_all(&folder)
            .and_then(|()| fs::write(&half, &bytes))
            .and_then(|()| crate::patient::rename(&half, &file));
        keep_newest(&folder, SMALL_KEPT);
        let media_type = if kept_as_is {
            original.media_type
        } else {
            "image/jpeg"
        };
        Ok(Art { bytes, media_type })
    }

    /// Where a picture is kept.
    fn file(&self, name: &str) -> PathBuf {
        match name.strip_prefix(MODS) {
            // These names are long and not ours.
            Some(name) => {
                let name = format!("{:x}", Sha256::digest(name.as_bytes()));
                self.folder.join(MODS).join(name)
            }
            // This one is from the list, so it is a plain one.
            None => self.folder.join(name.replace('/', "_")),
        }
    }

    /// Waits until nobody fetches the same and not too many fetch at all.
    fn turn(&self, name: &str, at_once: usize) -> Turn<'_> {
        let busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        let mut busy = self
            .done
            .wait_while(busy, |busy| busy.len() >= at_once || busy.contains(name))
            .unwrap_or_else(PoisonError::into_inner);
        busy.insert(name.to_owned());
        Turn {
            vault: self,
            name: name.to_owned(),
        }
    }
}

struct Turn<'a> {
    vault: &'a Vault,
    name: String,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let busy = &self.vault.busy;
        busy.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.name);
        self.vault.done.notify_all();
    }
}

/// The picture at the size of a card. `None` if it is small already, or not
/// one that can be read.
fn smaller(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    // Pictures come from strangers: none may ask for all the memory.
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(300 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    if picture.width().max(picture.height()) <= SMALL_SIDE {
        return None;
    }
    let small = picture.thumbnail(SMALL_SIDE, SMALL_SIDE).to_rgb8();
    let mut made = Vec::new();
    JpegEncoder::new_with_quality(&mut made, 84)
        .encode_image(&small)
        .ok()?;
    Some(made)
}

/// Removes the oldest files until few enough are left, with some room so
/// that it is not done for each one.
fn keep_newest(folder: &Path, most: usize) {
    let mut files: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file.path())))
        .collect();
    if files.len() <= most {
        return;
    }
    files.sort();
    let too_many = files.len() - most * 3 / 4;
    for (_, file) in files.into_iter().take(too_many) {
        let _ = fs::remove_file(file);
    }
}

fn kept(file: &Path) -> Option<Art> {
    let bytes = fs::read(file).ok()?;
    let media_type = media_type(&bytes)?;
    Some(Art { bytes, media_type })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 1, 2, 3];

    #[test]
    fn only_what_is_in_the_list_is_fetched() {
        for name in [
            "",
            "nothing",
            "unreal-de",
            "unreal-de/",
            "unreal-de/32",
            "unreal-de/-1",
            "unreal-de/+1",
            "unreal-de/01",
            "unreal-de/1/2",
            "unreal-de/../x",
            "../anthology-front",
            "anthology-front/0",
            "anthology-front/",
            "unreal-de/small",
            "unreal-de/32/small",
            "unreal-de/31/small/small",
            "/small",
        ] {
            assert!(wanted(name).is_none(), "{name}");
        }
        let page = wanted("unreal-de/31").unwrap();
        assert_eq!(
            page.address,
            "https://archive.org/download/unreal-1998-german-manual/page/n31_w1000.jpg"
        );
        let small = wanted("unreal-de/31/small").unwrap();
        assert_eq!(
            small.address,
            "https://archive.org/download/unreal-1998-german-manual/page/n31_w300.jpg"
        );
        assert!(small.at_once > page.at_once);
        let front = wanted("anthology-front").unwrap();
        assert_eq!(
            front.address,
            "https://archive.org/download/Unreal_Anthology_USA/01.%20Box%20Front.jpg"
        );
        assert_eq!(front.sha256.unwrap().len(), 64);
        let small = wanted("disc-te/small").unwrap();
        assert_eq!(
            small.address,
            "https://archive.org/download/redump-id-99166/Scan2022-11-08_082713_004_thumb.jpg"
        );
    }

    #[test]
    fn a_card_gets_a_small_copy_made_once() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path());
        let mut large = Vec::new();
        image::RgbImage::from_pixel(1600, 1200, image::Rgb([200, 40, 10]))
            .write_to(&mut Cursor::new(&mut large), image::ImageFormat::Png)
            .unwrap();
        let name = "mods/s/unreal-tournament/x/shot_1.png/small";
        let art = vault.picture_with(name, |_| Ok(large.clone())).unwrap();
        assert_eq!(art.media_type, "image/jpeg");
        let small = image::load_from_memory(&art.bytes).unwrap();
        assert_eq!((small.width(), small.height()), (640, 480));
        // Without the original at hand, and without the archive.
        fs::remove_dir_all(dir.path().join(DIR_NAME).join(MODS)).unwrap();
        let again = vault.picture_with(name, |_| panic!("it is there already"));
        assert_eq!(again.unwrap().bytes, art.bytes);
        // Small already: it stays what it is.
        assert!(smaller(&art.bytes).is_none());
        assert!(smaller(PAGE).is_none());
    }

    #[test]
    fn a_picture_is_fetched_once_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path());
        let art = vault
            .picture_with("unreal-de/3", |_| Ok(PAGE.to_vec()))
            .unwrap();
        assert_eq!((art.bytes.as_slice(), art.media_type), (PAGE, "image/jpeg"));
        let again = vault.picture_with("unreal-de/3", |_| panic!("it is there already"));
        assert_eq!(again.unwrap(), art);
        assert_eq!(fs::read_dir(dir.path().join(DIR_NAME)).unwrap().count(), 1);
    }

    #[test]
    fn pictures_of_mods_are_kept_apart_and_not_too_many() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path());
        let name = "mods/i/Unreal%20Tournament/a_1.png";
        assert_eq!(
            wanted(name).unwrap().address,
            "https://unreal-archive-img.s3.sgp.io.cloud.ovh.net/Unreal%20Tournament/a_1.png"
        );
        assert!(wanted("mods/i/../a.png").is_none());
        assert!(wanted("mods/anthology-front").is_none());
        vault.picture_with(name, |_| Ok(PAGE.to_vec())).unwrap();
        vault.picture_with(name, |_| panic!("kept")).unwrap();
        let folder = dir.path().join(DIR_NAME).join(MODS);
        for number in 0..9 {
            fs::write(folder.join(number.to_string()), "x").unwrap();
        }
        keep_newest(&folder, 10);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 10);
        keep_newest(&folder, 8);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 6);
    }

    #[test]
    fn what_is_not_the_right_picture_is_neither_shown_nor_kept() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path());
        // A page that says "try again later", and another picture.
        for (name, bytes) in [("unreal-de/3", &b"<html>"[..]), ("anthology-front", PAGE)] {
            let answer = vault.picture_with(name, |_| Ok(bytes.to_vec()));
            assert!(matches!(answer, Err(VaultError::Wrong(_))));
        }
        assert!(!dir.path().join(DIR_NAME).exists());
    }
}
