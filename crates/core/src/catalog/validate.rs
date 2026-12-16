// SPDX-License-Identifier: GPL-3.0-only

//! Consistency rules a catalog must satisfy beyond having the right shape.
//!
//! These rules protect the app from a catalog that parses but makes no sense
//! (a recommended version that does not exist, a download without a checksum,
//! a plain-http address). They run on every catalog the app loads and on the
//! catalog source in this repository.

use std::collections::HashSet;

use super::model::*;
use crate::platform::{Arch, Os};

/// Returns every problem found; an empty list means the catalog is consistent.
pub fn validate(catalog: &Catalog) -> Vec<String> {
    let mut problems = Vec::new();
    let p = &mut problems;

    if catalog.schema_version != SCHEMA_VERSION {
        p.push(format!(
            "schema_version is {}, expected {SCHEMA_VERSION}",
            catalog.schema_version
        ));
    }
    if catalog.sequence == 0 {
        p.push("sequence must be 1 or higher".to_owned());
    }
    if semver::Version::parse(&catalog.min_app_version).is_err() {
        p.push(format!(
            "min_app_version \"{}\" is not a version",
            catalog.min_app_version
        ));
    }
    check_date(p, "published", &catalog.published);
    if catalog.games.is_empty() {
        p.push("the catalog lists no games".to_owned());
    }

    let mut game_ids = HashSet::new();
    for game in &catalog.games {
        if !game_ids.insert(game.id.as_str()) {
            p.push(format!("game id \"{}\" is used twice", game.id));
        }
        validate_game(p, game);
    }
    problems
}

fn validate_game(p: &mut Vec<String>, game: &Game) {
    let g = format!("game \"{}\"", game.id);
    check_id(p, &g, &game.id);
    check_text(p, &format!("{g}: name"), &game.name);
    check_text(p, &format!("{g}: maintainer"), &game.maintainer);
    check_text(p, &format!("{g}: terms.name"), &game.terms.name);
    check_url(p, &format!("{g}: terms.url"), &game.terms.url);
    if game.stability == Stability::Unknown {
        p.push(format!("{g}: stability has an unknown value"));
    }

    // Versions.
    let mut version_ids = HashSet::new();
    for version in &game.versions {
        let v = format!("{g} version \"{}\"", version.id);
        if !version_ids.insert(version.id.as_str()) {
            p.push(format!("{v}: id is used twice"));
        }
        check_text(p, &format!("{v}: id"), &version.id);
        check_text(p, &format!("{v}: name"), &version.name);
        check_date(p, &format!("{v}: released"), &version.released);
        check_url(p, &format!("{v}: release_page"), &version.release_page);
        if version.builds.is_empty() {
            p.push(format!("{v}: has no builds"));
        }
        let mut seen = HashSet::new();
        for build in &version.builds {
            // A build for a system this app does not know is never used by it,
            // so a newer catalog may describe it in ways this app cannot check.
            if build.os == Os::Unknown {
                continue;
            }
            let b = format!("{v} build {}", build.os);
            if build.arch.is_empty() {
                p.push(format!("{b}: lists no architecture"));
            }
            for arch in &build.arch {
                if *arch != Arch::Unknown && !seen.insert((build.os, *arch)) {
                    p.push(format!("{b}: more than one build for {arch}"));
                }
                if build.also_runs_on.contains(arch) {
                    p.push(format!(
                        "{b}: {arch} is listed in both arch and also_runs_on"
                    ));
                }
            }
            check_remote_file(p, &b, &build.file);
            check_relative_path(p, &format!("{b}: executable"), &build.executable);
            if build.launch_args.len() > MAX_LAUNCH_ARGS {
                p.push(format!("{b}: more than {MAX_LAUNCH_ARGS} launch arguments"));
            }
            for argument in &build.launch_args {
                check_launch_arg(p, &format!("{b}: launch argument"), argument);
            }
            if let Some(ucc) = &build.ucc {
                check_relative_path(p, &format!("{b}: ucc"), ucc);
            }
            match (&build.code_signature, build.os) {
                (None, Os::Macos) => p.push(format!(
                    "{b}: a macOS build needs code_signature (team and bundle id)"
                )),
                (Some(signature), _) => {
                    let team_ok = signature.team_id.len() == 10
                        && signature
                            .team_id
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
                    if !team_ok {
                        p.push(format!(
                            "{b}: code_signature.team_id must be 10 upper-case letters or digits"
                        ));
                    }
                    check_text(
                        p,
                        &format!("{b}: code_signature.bundle_id"),
                        &signature.bundle_id,
                    );
                }
                (None, _) => {}
            }
        }
    }

    // The recommended version must exist and cover every supported system.
    let recommended = game.recommended();
    if recommended.is_none() {
        p.push(format!(
            "{g}: recommended_version \"{}\" is not one of its versions",
            game.recommended_version
        ));
    }

    // Per-system consistency.
    for (os, support) in game.platforms.iter() {
        let layout = game.install.get(os).and_then(|l| l.as_ref());
        let defaults = game.defaults.get(os).and_then(|d| d.as_ref());
        if support.supported {
            if let Some(version) = recommended {
                if !version.builds.iter().any(|b| b.os == os) {
                    p.push(format!(
                        "{g}: supported on {os} but the recommended version has no {os} build"
                    ));
                }
            }
            match layout {
                Some(layout) => validate_layout(p, &format!("{g} install.{os}"), layout),
                None => p.push(format!(
                    "{g}: supported on {os} but install.{os} is missing"
                )),
            }
            match defaults {
                Some(defaults) => {
                    let d = format!("{g} defaults.{os}");
                    check_text(p, &format!("{d}: renderer"), &defaults.renderer);
                    if !game.languages.iter().any(|l| l.code == defaults.language) {
                        p.push(format!(
                            "{d}: language \"{}\" is not one of the game's languages",
                            defaults.language
                        ));
                    }
                    if !is_resolution(&defaults.resolution) {
                        p.push(format!(
                            "{d}: resolution must be \"desktop\" or \"<width>x<height>\""
                        ));
                    }
                }
                None => p.push(format!(
                    "{g}: supported on {os} but defaults.{os} is missing"
                )),
            }
        } else if support.reason.as_deref().unwrap_or("").is_empty() {
            p.push(format!("{g}: not supported on {os} but gives no reason"));
        }
    }

    // Game data.
    let mut data_ids = HashSet::new();
    for package in &game.data {
        let d = format!("{g} data \"{}\"", package.id);
        if !data_ids.insert(package.id.as_str()) {
            p.push(format!("{d}: id is used twice"));
        }
        check_id(p, &d, &package.id);
        check_text(p, &format!("{d}: name"), &package.name);
        if package.role == DataRole::Unknown {
            p.push(format!("{d}: role has an unknown value"));
        }
        check_file_name(p, &format!("{d}: file.name"), &package.file.name);
        check_size(p, &format!("{d}: file.size"), package.file.size);
        check_sha256(p, &format!("{d}: file.sha256"), &package.file.sha256);
        if package.file.format == ArchiveFormat::Unknown {
            p.push(format!("{d}: file.format has an unknown value"));
        }
        for source in &package.sources {
            check_text(p, &format!("{d}: source provider"), &source.provider);
            check_url(p, &format!("{d}: source url"), &source.url);
            if let Some(page) = &source.page {
                check_url(p, &format!("{d}: source page"), page);
            }
        }
        // A package without sources is allowed: the user supplies the file.
        if package.installer == Some(DiscInstaller::Unknown) {
            p.push(format!("{d}: installer has an unknown value"));
        }
        for folder in &package.folders {
            check_relative_path(p, &format!("{d}: folder from"), &folder.from);
            check_file_name(p, &format!("{d}: folder to"), &folder.to);
        }
        for pattern in &package.exclude {
            check_exclude_pattern(p, &format!("{d}: exclude pattern"), pattern);
        }
    }
    if !game.data.iter().any(|d| d.role == DataRole::Base) {
        p.push(format!("{g}: has no base data package"));
    }

    // Languages.
    if game.languages.is_empty() {
        p.push(format!("{g}: lists no languages"));
    }
    let mut language_codes = HashSet::new();
    for language in &game.languages {
        if !language_codes.insert(language.code.as_str()) {
            p.push(format!(
                "{g}: language \"{}\" is listed twice",
                language.code
            ));
        }
        check_text(p, &format!("{g}: language code"), &language.code);
        if !is_language_tag(&language.locale) {
            p.push(format!(
                "{g}: language \"{}\" has the locale \"{}\", expected a tag like \"de\" or \"pt-BR\"",
                language.code, language.locale
            ));
        }
    }

    // Presets and images.
    let mut preset_ids = HashSet::new();
    for preset in &game.graphics_presets {
        if !preset_ids.insert(preset.id.as_str()) {
            p.push(format!(
                "{g}: graphics preset \"{}\" is listed twice",
                preset.id
            ));
        }
        check_id(p, &format!("{g} graphics preset"), &preset.id);
    }
    for (slot, image) in [
        ("logo", &game.images.logo),
        ("poster", &game.images.poster),
        ("hero", &game.images.hero),
        ("character", &game.images.character),
    ] {
        if let Some(image) = image {
            let i = format!("{g} images.{slot}");
            check_url(p, &format!("{i}: url"), &image.url);
            check_sha256(p, &format!("{i}: sha256"), &image.sha256);
            check_text(p, &format!("{i}: origin"), &image.origin);
            if image.width == 0 || image.height == 0 {
                p.push(format!("{i}: width and height must be above zero"));
            }
        }
    }
}

fn validate_layout(p: &mut Vec<String>, what: &str, layout: &InstallLayout) {
    if layout.install_dirs.is_empty() {
        p.push(format!("{what}: install_dirs is empty"));
    }
    for dir in &layout.install_dirs {
        check_template(p, &format!("{what}: install_dirs"), dir);
        if dir.contains("{install_dir}") || dir.contains("{data_dir}") {
            p.push(format!(
                "{what}: install_dirs cannot refer to {{install_dir}} or {{data_dir}}"
            ));
        }
    }
    check_template(p, &format!("{what}: data_dir"), &layout.data_dir);
    if layout.data_dir.contains("{data_dir}") {
        p.push(format!("{what}: data_dir cannot refer to itself"));
    }
    check_template(p, &format!("{what}: ini_dir"), &layout.ini_dir);
    check_template(p, &format!("{what}: cache_dir"), &layout.cache_dir);
    check_file_name(
        p,
        &format!("{what}: ini_files.game"),
        &layout.ini_files.game,
    );
    check_file_name(
        p,
        &format!("{what}: ini_files.user"),
        &layout.ini_files.user,
    );
}

fn check_remote_file(p: &mut Vec<String>, what: &str, file: &RemoteFile) {
    check_file_name(p, &format!("{what}: file.name"), &file.name);
    check_url(p, &format!("{what}: file.url"), &file.url);
    check_size(p, &format!("{what}: file.size"), file.size);
    check_sha256(p, &format!("{what}: file.sha256"), &file.sha256);
    if file.format == ArchiveFormat::Unknown {
        p.push(format!("{what}: file.format has an unknown value"));
    }
}

fn check_text(p: &mut Vec<String>, what: &str, value: &str) {
    if value.trim().is_empty() {
        p.push(format!("{what} is empty"));
    } else if value.chars().any(char::is_control) {
        p.push(format!("{what} contains control characters"));
    }
}

/// Identifiers: lower-case letters, digits and single dashes, starting with a letter or digit.
fn check_id(p: &mut Vec<String>, what: &str, id: &str) {
    let ok = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.starts_with('-')
        && !id.ends_with('-');
    if !ok {
        p.push(format!(
            "{what}: id \"{id}\" must consist of lower-case letters, digits and dashes"
        ));
    }
}

fn check_size(p: &mut Vec<String>, what: &str, size: u64) {
    if size == 0 {
        p.push(format!("{what} must be above zero"));
    }
}

fn check_sha256(p: &mut Vec<String>, what: &str, value: &str) {
    let ok = value.len() == 64
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    if !ok {
        p.push(format!("{what} must be 64 lower-case hex digits"));
    }
}

/// Addresses must be https, name a host, and carry no user name or password.
fn check_url(p: &mut Vec<String>, what: &str, url: &str) {
    let Some(rest) = url.strip_prefix("https://") else {
        p.push(format!("{what} must start with https://"));
        return;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_ok = !authority.is_empty()
        && authority.contains('.')
        && authority
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if !host_ok {
        p.push(format!(
            "{what} must name a plain host (no user name, password or port)"
        ));
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        p.push(format!("{what} contains spaces or control characters"));
    }
}

/// A plain file name: no directory parts.
fn check_file_name(p: &mut Vec<String>, what: &str, name: &str) {
    let ok = !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !name.chars().any(char::is_control);
    if !ok {
        p.push(format!("{what} must be a plain file name"));
    }
}

// Lengths below are counted in characters, and "control characters" are
// U+0000 to U+001F and U+007F to U+009F, exactly as in the JSON schema
// (catalog/schema/catalog.schema.json). A test holds the two together.

/// Most arguments a build may be started with.
const MAX_LAUNCH_ARGS: usize = 32;

/// An argument passed to the game. Arguments are handed to the program one
/// by one and never through a shell, but they still must not be able to
/// smuggle in line breaks or be absurdly long.
fn check_launch_arg(p: &mut Vec<String>, what: &str, argument: &str) {
    if argument.is_empty() {
        p.push(format!("{what} is empty"));
    } else if argument.chars().count() > 256 {
        p.push(format!("{what} is longer than 256 characters"));
    } else if argument.chars().any(char::is_control) {
        p.push(format!("{what} contains control characters"));
    }
}

/// A pattern for files that are left out: a relative path with forward
/// slashes in which `*` and `?` stand for parts of one name. It can never
/// reach outside the package.
fn check_exclude_pattern(p: &mut Vec<String>, what: &str, pattern: &str) {
    let ok = !pattern.is_empty()
        && pattern.chars().count() <= 256
        && !pattern.starts_with('/')
        && !pattern.contains(['\\', ':'])
        && !pattern.chars().any(char::is_control)
        && pattern
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
    if !ok {
        p.push(format!(
            "{what} \"{pattern}\" must be a relative path pattern with forward slashes and no \"..\""
        ));
    }
}

/// A language tag as the interface understands it: `de`, `pt-BR`.
pub(crate) fn is_language_tag(value: &str) -> bool {
    let mut parts = value.split('-');
    let language = parts.next().unwrap_or("");
    let language_ok =
        (2..=3).contains(&language.len()) && language.chars().all(|c| c.is_ascii_lowercase());
    let region_ok = match parts.next() {
        None => true,
        Some(region) => region.len() == 2 && region.chars().all(|c| c.is_ascii_uppercase()),
    };
    language_ok && region_ok && parts.next().is_none()
}

/// A path below the install directory: relative, forward slashes, no `..`.
fn check_relative_path(p: &mut Vec<String>, what: &str, path: &str) {
    let ok = !path.is_empty()
        && !path.starts_with('/')
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
    if !ok {
        p.push(format!(
            "{what} must be a relative path with forward slashes and no \"..\""
        ));
    }
}

/// A path template: absolute or starting with a placeholder, known placeholders only, no `..`.
fn check_template(p: &mut Vec<String>, what: &str, template: &str) {
    if template.is_empty() {
        p.push(format!("{what} is empty"));
        return;
    }
    if !(template.starts_with('/') || template.starts_with('{')) {
        p.push(format!(
            "{what}: \"{template}\" must be absolute or start with a placeholder"
        ));
    }
    if template.contains('\\') || template.split('/').any(|part| part == "..") {
        p.push(format!(
            "{what}: \"{template}\" must use forward slashes and no \"..\""
        ));
    }
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let Some(end) = rest[start..].find('}') else {
            p.push(format!(
                "{what}: \"{template}\" has an unclosed placeholder"
            ));
            return;
        };
        let placeholder = &rest[start..start + end + 1];
        if !PATH_PLACEHOLDERS.contains(&placeholder) {
            p.push(format!("{what}: unknown placeholder {placeholder}"));
        }
        rest = &rest[start + end + 1..];
    }
    if rest.contains('}') {
        p.push(format!("{what}: \"{template}\" has a stray closing brace"));
    }
}

/// `YYYY-MM-DD` with plausible ranges.
fn check_date(p: &mut Vec<String>, what: &str, date: &str) {
    let parts: Vec<&str> = date.split('-').collect();
    let ok = date.len() == 10
        && parts.len() == 3
        && parts[0].len() == 4
        && parts[1].len() == 2
        && parts[2].len() == 2
        && parts.iter().all(|s| s.chars().all(|c| c.is_ascii_digit()))
        && (1..=12).contains(&parts[1].parse::<u32>().unwrap_or(0))
        && (1..=31).contains(&parts[2].parse::<u32>().unwrap_or(0));
    if !ok {
        p.push(format!("{what} \"{date}\" must be a date like 2026-12-16"));
    }
}

fn is_resolution(value: &str) -> bool {
    if value == "desktop" {
        return true;
    }
    match value.split_once('x') {
        Some((w, h)) => {
            let dimension = |s: &str| s.parse::<u32>().is_ok_and(|n| (1..=32768).contains(&n));
            dimension(w) && dimension(h)
        }
        None => false,
    }
}
