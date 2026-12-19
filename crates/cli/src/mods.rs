// SPDX-License-Identifier: GPL-3.0-only

//! `deck16-cli mods`: the library of maps, mutators and mods.

use clap::{Subcommand, ValueEnum};
use deck16_core::api::ErrorInfo;
use deck16_core::install::Cancel;
use deck16_core::mods::{self, Entry, Kind, ModError, Mods, Order, Wish};
use deck16_core::play::Installed;
use serde::Serialize;
use std::path::Path;

#[derive(Subcommand)]
pub enum ModsCommand {
    /// Look for something in the Unreal Archive
    Search {
        game: String,
        words: Vec<String>,
        /// Only this kind
        #[arg(long)]
        kind: Option<KindName>,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Show what can be fetched from a page of the archive
    Show {
        /// The address without the name of the site
        page: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Fetch something into the library
    Get {
        game: String,
        page: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Show the library
    List {
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Switch a mod on
    On {
        id: String,
        /// Switch off the ones it cannot be on with
        #[arg(long)]
        replace: bool,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Switch a mod off
    Off {
        id: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove a mod from its game and from the library
    Remove {
        id: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum KindName {
    Gametype,
    Mutator,
    Map,
    Pack,
    Skin,
    Model,
    Voice,
}

impl From<KindName> for Kind {
    fn from(name: KindName) -> Self {
        match name {
            KindName::Gametype => Kind::Gametype,
            KindName::Mutator => Kind::Mutator,
            KindName::Map => Kind::Map,
            KindName::Pack => Kind::Pack,
            KindName::Skin => Kind::Skin,
            KindName::Model => Kind::Model,
            KindName::Voice => Kind::Voice,
        }
    }
}

/// What a command has to show: as JSON, or else these lines.
type Shown = Result<(serde_json::Value, Vec<String>), ErrorInfo>;

fn shown(value: impl Serialize, lines: Vec<String>) -> Shown {
    let value = serde_json::to_value(value).expect("core results can always be written as JSON");
    Ok((value, lines))
}

fn failed(error: ModError) -> ErrorInfo {
    ErrorInfo::from(&error)
}

impl ModsCommand {
    pub fn json(&self) -> bool {
        match self {
            ModsCommand::Search { json, .. }
            | ModsCommand::Show { json, .. }
            | ModsCommand::Get { json, .. }
            | ModsCommand::List { json }
            | ModsCommand::On { json, .. }
            | ModsCommand::Off { json, .. }
            | ModsCommand::Remove { json, .. } => *json,
        }
    }

    /// Does it. `games` are the ones on this machine.
    pub fn run(self, data_dir: &Path, games: &[Installed]) -> Shown {
        let library = Mods::new(data_dir);
        match self {
            ModsCommand::Search {
                game, words, kind, ..
            } => {
                let found = mods::search(&Wish {
                    game,
                    kind: kind.map(Kind::from),
                    words: words.join(" "),
                    offset: 0,
                    limit: 25,
                    hide_adult: false,
                })
                .map_err(failed)?;
                let mut lines: Vec<String> = found.entries.iter().map(line).collect();
                lines.push(format!("{} in all", found.total));
                shown(found, lines)
            }
            ModsCommand::Show { page, .. } => {
                let details = mods::details(&page).map_err(failed)?;
                let lines = details.downloads.iter().map(|one| {
                    format!(
                        "{}  {}  {} bytes, {} files, needs {:?}",
                        one.sha1,
                        one.file,
                        one.size,
                        one.files.len(),
                        one.needs
                    )
                });
                let lines = lines.collect();
                shown(details, lines)
            }
            ModsCommand::Get { game, page, .. } => {
                let name = page.rsplit('/').find(|part| *part != "index.html");
                let entry = Entry {
                    name: name.unwrap_or(&page).to_owned(),
                    // The pages of UT Custom Content are numbers; most are maps.
                    kind: Kind::in_page(&page)
                        .or(page.starts_with("cc/").then_some(Kind::Map))
                        .ok_or_else(|| failed(ModError::Unknown(page.clone())))?,
                    author: String::new(),
                    date: String::new(),
                    description: String::new(),
                    picture: None,
                    page,
                    game: None,
                    link: None,
                    source: None,
                    adult: false,
                };
                let order = Order { entry, sha1: None };
                let id = library
                    .fetch(&game, &order, &Cancel::default(), &mut |_| ())
                    .map_err(failed)?;
                shown(serde_json::json!({ "id": id }), vec![id])
            }
            ModsCommand::List { .. } => {
                let view = library.view(games);
                let lines = view.mods.iter().map(|one| {
                    format!(
                        "{}  {}  {:6}  {}  {:?}{}",
                        one.id,
                        if one.on { "on " } else { "off" },
                        one.game,
                        one.entry.name,
                        one.folders,
                        if one.needs.is_empty() {
                            String::new()
                        } else {
                            format!("  needs {:?}", one.needs)
                        }
                    )
                });
                let lines = lines.collect();
                shown(view, lines)
            }
            ModsCommand::On { id, replace, .. } => switch(&library, games, &id, true, replace),
            ModsCommand::Off { id, .. } => switch(&library, games, &id, false, false),
            ModsCommand::Remove { id, .. } => {
                let installed = game_of(&library, games, &id)?;
                library.remove(installed, &id).map_err(failed)?;
                shown(serde_json::json!({}), vec!["removed".to_owned()])
            }
        }
    }
}

fn line(entry: &Entry) -> String {
    let Entry {
        name,
        kind,
        author,
        date,
        page,
        ..
    } = entry;
    format!("{name}  ({kind:?}, {author}, {date})\n    {page}")
}

/// The game a mod is for, if it is on this machine.
fn game_of<'a>(
    library: &Mods,
    games: &'a [Installed],
    id: &str,
) -> Result<Option<&'a Installed>, ErrorInfo> {
    let mods = library.view(&[]).mods;
    let game = mods
        .into_iter()
        .find(|one| one.id == id)
        .ok_or_else(|| failed(ModError::Unknown(id.to_owned())))?
        .game;
    Ok(games.iter().find(|installed| installed.game == game))
}

fn switch(library: &Mods, games: &[Installed], id: &str, on: bool, replace: bool) -> Shown {
    let installed = game_of(library, games, id)?
        .ok_or_else(|| ErrorInfo::from(&deck16_core::play::PlayError::NotInstalled(id.into())))?;
    let outcome = library.switch(installed, id, on, replace).map_err(failed)?;
    let mut lines: Vec<String> = outcome
        .conflicts
        .iter()
        .map(|one| format!("collides with {} ({}): {:?}", one.name, one.id, one.files))
        .collect();
    if lines.is_empty() {
        lines.push(if on { "on" } else { "off" }.to_owned());
    }
    shown(outcome, lines)
}
