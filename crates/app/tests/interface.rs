// SPDX-License-Identifier: GPL-3.0-only

//! Checks the sources of the interface against the core and against the
//! rules of this project. Needs neither a browser nor the npm packages.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

type Texts = BTreeMap<String, String>;

fn interface() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui")
}

const LANGUAGES: [&str; 6] = ["en", "de", "fr", "es", "it", "pl"];

fn texts(language: &str) -> Texts {
    let file = interface().join(format!("src/i18n/{language}.json"));
    let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
}

fn keys(texts: &Texts) -> BTreeSet<&str> {
    texts.keys().map(String::as_str).collect()
}

/// "{version}" and the like, sorted.
fn placeholders(text: &str) -> Vec<&str> {
    let mut found: Vec<&str> = text
        .split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
        .collect();
    found.sort_unstable();
    found
}

fn sources(folder: &Path, found: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "ts" || e == "css") {
            found.push((
                path.display().to_string(),
                fs::read_to_string(&path).unwrap(),
            ));
        }
    }
}

fn all_sources() -> Vec<(String, String)> {
    let mut found = Vec::new();
    sources(&interface().join("src"), &mut found);
    assert!(found.len() > 20, "only {} files found", found.len());
    found
}

#[test]
fn every_language_has_exactly_the_same_texts() {
    let english = texts("en");
    for language in LANGUAGES {
        let other = texts(language);
        assert_eq!(keys(&english), keys(&other), "{language}");
        for (key, text) in &other {
            assert!(!text.trim().is_empty(), "{language} {key} is empty");
            assert_eq!(
                placeholders(&english[key]),
                placeholders(text),
                "{language} {key}"
            );
        }
    }
}

#[test]
fn no_other_language_files_lie_around() {
    let found: BTreeSet<String> = fs::read_dir(interface().join("src/i18n"))
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".json").map(str::to_owned)
        })
        .collect();
    assert_eq!(found, LANGUAGES.iter().map(|l| l.to_string()).collect());
}

/// Both ways: nothing the core can say is missing, and nothing is left over
/// from a code that no longer exists.
#[test]
fn every_code_of_the_core_has_a_text() {
    let english = texts("en");
    let lists = deck16_core::api::code_lists();
    let codes_in = |group: &str| -> BTreeSet<String> {
        english
            .keys()
            .filter_map(|key| key.strip_prefix(group)?.strip_prefix('.'))
            .map(str::to_owned)
            .collect()
    };
    let expect = |codes: &[&str]| -> BTreeSet<String> {
        codes.iter().map(|code| code.to_string()).collect()
    };

    let mut errors = expect(&lists.errors);
    errors.extend(expect(&deck16_app::ERROR_CODES));
    errors.insert("unknown".to_owned());
    assert_eq!(codes_in("error"), errors);

    let reasons = lists
        .unavailable_reasons
        .iter()
        .flat_map(|code| [code.to_string(), format!("{code}.text")])
        .collect();
    assert_eq!(codes_in("reason"), reasons);
    assert_eq!(codes_in("note"), expect(&lists.start_notes));
    assert_eq!(codes_in("skip"), expect(&lists.skip_reasons));
}

/// A text nobody uses is a text six people translate for nothing. Keys that
/// are put together at run time are listed here.
#[test]
fn every_text_is_used_somewhere() {
    let code: String = all_sources().into_iter().map(|(_, text)| text).collect();
    let built_at_run_time = ["error.", "reason.", "note.", "skip.", "thanks.", "rating."];
    for key in texts("en").keys() {
        if built_at_run_time.iter().any(|start| key.starts_with(start)) {
            continue;
        }
        assert!(code.contains(&format!("\"{key}\"")), "{key} is never used");
    }
}

/// Foreign text must never become part of the page as markup.
#[test]
fn text_is_never_turned_into_markup() {
    let forbidden = [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "DOMParser",
        "createContextualFragment",
        "setHTMLUnsafe",
        "srcdoc",
        "eval(",
        "new Function",
    ];
    for (file, text) in all_sources() {
        for word in forbidden {
            assert!(!text.contains(word), "{file} uses {word}");
        }
    }
}

/// The interface opens pages by name; the addresses stay in links.json.
#[test]
fn links_are_names_from_the_fixed_list() {
    let links = deck16_app::links();
    let mut used = BTreeSet::new();
    for (file, text) in all_sources() {
        assert!(!text.contains("window.open"), "{file}");
        assert!(!text.contains("https://"), "{file} contains an address");
        for start in ["openLink(\"", "link: \""] {
            for rest in text.split(start).skip(1) {
                used.insert(rest.split('"').next().unwrap().to_owned());
            }
        }
    }
    // The records of the games' music name their page in the core's list.
    let music: serde_json::Value =
        serde_json::from_str(include_str!("../../core/src/music/catalog.json")).unwrap();
    for album in music["official_releases"].as_array().unwrap() {
        used.insert(album["link"].as_str().unwrap().to_owned());
    }
    // And so do the packs of better textures.
    for game in ["unreal", "ut99"] {
        let packs = deck16_core::install::packs::packs(game);
        used.extend(packs.iter().map(|pack| pack.link.to_owned()));
    }
    assert_eq!(used, links.keys().cloned().collect());
}

/// Epic's policy asks for exactly these words, so nobody may improve them.
#[test]
fn the_notice_for_epic_is_word_for_word() {
    let settings = fs::read_to_string(interface().join("src/views/settings.ts")).unwrap();
    let joined = settings.replace("\" +\n  \"", "");
    assert!(joined.contains(
        "Portions of the materials used are trademarks and/or copyrighted works of Epic Games, \
         Inc. All rights reserved by Epic. This material is not official and is not endorsed by \
         Epic."
    ));
}

/// A command the window may not call fails only in the real app, not in the
/// preview in a browser.
#[test]
fn the_window_may_call_every_command() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |file: &str| fs::read_to_string(app.join(file)).unwrap();
    let (code, build, allowed) = (
        read("src/lib.rs"),
        read("build.rs"),
        read("capabilities/main.json"),
    );
    let (_, list) = code.split_once("generate_handler![").unwrap();
    let (list, _) = list.split_once(']').unwrap();
    let names = list.split(',').map(str::trim).filter(|n| !n.is_empty());
    for name in names {
        assert!(build.contains(&format!("\"{name}\"")), "build.rs: {name}");
        let permission = format!("\"allow-{}\"", name.replace('_', "-"));
        assert!(allowed.contains(&permission), "main.json: {name}");
    }
}
