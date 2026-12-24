// SPDX-License-Identifier: GPL-3.0-only

//! What Unreal and the first Unreal Tournament came with themselves, as far
//! as it tells something about a mod: which of the two it is for, and
//! whether textures are better ones for the game or a mod's own.
//!
//! The names are in small letters and without their ending. They are written
//! down here instead of read from the folders of the games, where the files
//! of mods lie among them.

/// Textures that both games have.
#[rustfmt::skip]
const BOTH: &[&str] = &[
    "alfafx", "ancient", "belt_fx", "blufffx", "castle1", "chizraefx", "credits", "crypt",
    "decayeds", "detail", "dmeffects", "female1skins", "female2skins", "fireeng", "genearth",
    "genfluid", "genfx", "genin", "genterra", "genwarp", "greatfire", "greatfire2",
    "hubeffects", "isvfx", "jwsky", "ladderfonts", "lavafx", "liquids", "male1skins",
    "male2skins", "male3skins", "menugr", "mine", "nalicast", "nalifx", "palettes", "playrshp",
    "queen", "render", "shaneday", "shanesky", "skaarj", "sktrooperskins", "skybox", "skycity",
    "spacefx", "starship", "tcrystal", "terranius", "uwindowfonts", "xfx",
];

/// Textures that only Unreal Tournament has, with its bonus packs.
#[rustfmt::skip]
const ONLY_UT99: &[&str] = &[
    "arenatex", "bossskins", "city", "commandoskins", "coret_fx", "creative", "crypt2",
    "crypt_fx", "ctf", "dacomafem", "dacomaskins", "ddayfx", "egypt", "egyptpan", "eol",
    "faces", "fcommandoskins", "flarefx", "fractalfx", "gothfem", "gothskins", "indus1",
    "indus2", "indus3", "indus4", "indus5", "indus6", "indus7", "ladrarrow", "ladrstatic",
    "lian-x", "logo", "metalmys", "nivenfx", "noxxpack", "of1", "old_fx", "phraelfx", "rainfx",
    "rotatingu", "scripted", "sgirlskins", "shanechurch", "slums", "soldierskins",
    "tcowmeshskins", "tnalimeshskins", "trenchesfx", "tskmskins", "ut", "ut_artfx", "utbase1",
    "utcrypt", "uttech1", "uttech2", "uttech3", "xbpfx", "xtortion", "xutfx",
];

/// Textures that only Unreal Gold has.
#[rustfmt::skip]
const ONLY_UNREAL: &[&str] = &[
    "defpreview", "japanese", "langs", "ubluewindowfonts", "ugoldcredits", "ugreenwindowfonts",
    "upakfonts", "uredwindowfonts",
];

/// Whether a game came with textures of this name.
pub fn has_textures(game: &str, file: &str) -> bool {
    let file = file.to_ascii_lowercase();
    let Some(name) = file.strip_suffix(".utx") else {
        return false;
    };
    let own = match game {
        "ut99" => ONLY_UT99,
        "unreal" => ONLY_UNREAL,
        _ => return false,
    };
    BOTH.contains(&name) || own.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_knows_its_own_textures() {
        assert!(has_textures("ut99", "Ancient.UTX"));
        assert!(has_textures("unreal", "ancient.utx"));
        assert!(has_textures("ut99", "UTtech1.utx"));
        assert!(!has_textures("unreal", "UTtech1.utx"));
        assert!(has_textures("unreal", "Langs.utx"));
        assert!(!has_textures("ut99", "SoldierSkins_Mine.utx"));
        assert!(!has_textures("ut99", "Ancient.u"));
        assert!(!has_textures("ut2004", "Ancient.utx"));
    }
}
