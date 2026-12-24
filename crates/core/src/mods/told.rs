// SPDX-License-Identifier: GPL-3.0-only

//! Which game a mod is for, by what its files say themselves. Their names
//! alone do not tell: Unreal has maps called `DM-` as well, and nothing in
//! a name tells a map for Unreal Tournament 2003 from one for 2004.
//!
//! What a file needs stands in its list of names, which is at its beginning
//! for the first two engines. Every map Unreal Tournament came with names
//! `Botpack`, the package with its weapons, and none of Unreal does.

use std::io::Cursor;

use super::package;

/// As much of a file is asked for: the names of the largest map of these
/// games end after half of that.
pub const START: usize = 1024 * 1024;

/// What the files of one mod have said so far.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Told {
    /// Some of it could be read.
    pub first_engine: bool,
    pub second_engine: bool,
    ut99: bool,
    /// It takes something from the packages with the weapons and creatures
    /// of Unreal, which Unreal Tournament has too.
    older: bool,
    /// It needs the package of the mission pack, which only Unreal Gold has.
    gold: bool,
    ut2004: bool,
    unreal2: bool,
    ut3: bool,
}

impl Told {
    /// Takes in a file, or the start of one.
    pub fn hear(&mut self, name: &str, start: &[u8]) {
        let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
        if ["int", "ini"]
            .iter()
            .any(|text| ending.eq_ignore_ascii_case(text))
        {
            // Two bytes a letter in some: the zeros between say nothing.
            let text: Vec<u8> = start.iter().filter(|byte| **byte != 0).copied().collect();
            let text = String::from_utf8_lossy(&text).to_lowercase();
            self.ut99 |= text.contains("botpack.");
            self.older |= text.contains("unreali.") || text.contains("unrealshare.");
            return;
        }
        let Some((version, by)) = package::version(start) else {
            return;
        };
        match version {
            0..=99 => {
                let Ok(names) = package::names(&mut Cursor::new(start)) else {
                    return;
                };
                self.first_engine = true;
                for name in names {
                    match name.to_ascii_lowercase().as_str() {
                        "botpack" => self.ut99 = true,
                        "upak" => self.gold = true,
                        "unreali" | "unrealshare" => self.older = true,
                        _ => {}
                    }
                }
            }
            // Unreal II, and its game for several, which leaves the makers out.
            100..=128 if by == 2609 => self.unreal2 = true,
            126 if by == 0 => self.unreal2 = true,
            // The packages of 2003 go up to 121, all of its own and those of
            // its last patch; from 122 on they are of 2004.
            100..=128 => {
                self.second_engine = true;
                self.ut2004 |= version >= 122;
            }
            // Unreal Tournament 3 writes 512.
            400..=600 => self.ut3 = true,
            _ => {}
        }
    }

    /// The game it cannot do without.
    pub fn sure(&self) -> Option<&'static str> {
        if self.ut3 {
            Some("ut3")
        } else if self.unreal2 {
            Some("unreal2")
        } else if self.ut2004 {
            Some("ut2004")
        } else if self.ut99 {
            Some("ut99")
        } else {
            None
        }
    }

    /// The game it looks like, where the other one of the two can be meant
    /// just as well.
    pub fn leans(&self) -> Option<&'static str> {
        if self.sure().is_some() {
            None
        } else if self.second_engine {
            Some("ut2003")
        } else if self.first_engine && (self.gold || self.older) {
            Some("unreal")
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(files: &[(&str, Vec<u8>)]) -> Told {
        let mut told = Told::default();
        for (name, bytes) in files {
            told.hear(name, bytes);
        }
        told
    }

    #[test]
    fn a_file_tells_its_game() {
        let old = |needs: &[&str]| package::package_of(68, 0, needs);
        let map = |needs: &[&str]| told(&[("DM-Mine.unr", old(needs))]);
        assert_eq!(map(&["Engine", "Botpack", "UnrealI"]).sure(), Some("ut99"));
        assert_eq!(map(&["Engine", "Botpack", "UPak"]).sure(), Some("ut99"));
        assert_eq!(map(&["Engine", "Botpack"]).leans(), None);
        let unreal = map(&["Engine", "UnrealI"]);
        assert_eq!((unreal.sure(), unreal.leans()), (None, Some("unreal")));
        // Neither of them: nobody knows.
        let plain = map(&["Engine"]);
        assert_eq!((plain.sure(), plain.leans()), (None, None));
        assert!(plain.first_engine);
        for (version, by, sure, leans) in [
            (121, 29, None, Some("ut2003")),
            (120, 28, None, Some("ut2003")),
            (122, 29, Some("ut2004"), None),
            (128, 29, Some("ut2004"), None),
            (512, 0, Some("ut3"), None),
            // Unreal II and its game for several.
            (110, 2609, Some("unreal2"), None),
            (126, 0, Some("unreal2"), None),
        ] {
            let told = told(&[("Mine.u", package::package_of(version, by, &["Engine"]))]);
            assert_eq!((told.sure(), told.leans()), (sure, leans), "{version}");
        }
    }

    #[test]
    fn the_texts_of_a_mod_tell_it_too() {
        let text =
            "[Public]\r\nObject=(Name=Cat.Cat,Class=Class,MetaClass=Botpack.TournamentPlayer)";
        let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for bytes in [text.as_bytes().to_vec(), wide] {
            assert_eq!(told(&[("Cat.INT", bytes)]).sure(), Some("ut99"));
        }
        // Not a whole word of it, and nothing that can be read.
        assert_eq!(told(&[("Cat.int", b"no botpack".to_vec())]).sure(), None);
        assert_eq!(told(&[("Cat.unr", b"a map".to_vec())]), Told::default());
    }
}
