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
    xmp: bool,
    ut3: bool,
    /// The one game every map and all code in it can only be for.
    proof: Proof,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Proof {
    #[default]
    None,
    Of(&'static str),
    /// Some of it can be for another one, or there are parts for several.
    Mixed,
}

impl Told {
    /// Takes in what one map or package of code can only be for.
    fn prove(&mut self, name: &str, game: Option<&'static str>) {
        let telling = ["unr", "ut2", "un2", "ut3", "u"];
        let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
        if !telling.iter().any(|one| ending.eq_ignore_ascii_case(one)) {
            return;
        }
        self.proof = match (self.proof, game) {
            (Proof::None, Some(game)) => Proof::Of(game),
            (Proof::Of(before), Some(game)) if before == game => Proof::Of(game),
            _ => Proof::Mixed,
        };
    }

    /// The game that is proven by every map and all code that was read, not
    /// by names or texts. This counts more than what a list says.
    pub fn proven(&self) -> Option<&'static str> {
        match self.proof {
            Proof::Of(game) if self.sure() == Some(game) => Some(game),
            _ => None,
        }
    }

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
                let own = names.iter().any(|one| one.eq_ignore_ascii_case("botpack"));
                self.prove(name, own.then_some("ut99"));
                self.ut99 |= own;
                for name in names {
                    match name.to_ascii_lowercase().as_str() {
                        "upak" => self.gold = true,
                        "unreali" | "unrealshare" => self.older = true,
                        _ => {}
                    }
                }
            }
            // Unreal II, and its game for several, which leaves the makers out.
            100..=128 if by == 2609 || (version, by) == (126, 0) => {
                self.unreal2 = true;
                self.xmp |= by == 0;
                self.prove(name, Some("unreal2"));
            }
            // The packages of 2003 go up to 121, all of its own and those of
            // its last patch; from 122 on they are of 2004.
            100..=128 => {
                self.second_engine = true;
                self.ut2004 |= version >= 122;
                self.prove(name, (version >= 122).then_some("ut2004"));
            }
            // Unreal Tournament 3 writes 512.
            400..=600 => {
                self.ut3 = true;
                self.prove(name, Some("ut3"));
            }
            _ => {}
        }
    }

    /// For the part of Unreal II for several.
    pub fn xmp(&self) -> bool {
        self.xmp && self.sure() == Some("unreal2")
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
    fn proven_is_only_what_all_maps_and_code_say() {
        let old = |needs: &[&str]| package::package_of(69, 0, needs);
        let late = |version| package::package_of(version, 29, &["Engine"]);
        let (ut, plain) = (old(&["Engine", "Botpack"]), old(&["Engine"]));
        let proven = |files: &[(&str, &Vec<u8>)]| {
            let files: Vec<_> = files.iter().map(|(n, b)| (*n, (*b).clone())).collect();
            told(&files).proven()
        };
        // Textures need nothing of a game.
        assert_eq!(proven(&[("a.unr", &ut), ("a.utx", &plain)]), Some("ut99"));
        assert_eq!(proven(&[("a.unr", &ut), ("b.unr", &plain)]), None);
        assert_eq!(proven(&[("a.utx", &ut)]), None);
        assert_eq!(proven(&[("a.ut2", &late(128))]), Some("ut2004"));
        assert_eq!(proven(&[("a.ut2", &late(128)), ("b.u", &late(121))]), None);
        assert_eq!(proven(&[("a.ut2", &late(121))]), None);
        // For two games at once.
        assert_eq!(proven(&[("a.u", &ut), ("b.u", &late(128))]), None);
        assert_eq!(proven(&[("a.int", &b"Botpack.Cat".to_vec())]), None);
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
