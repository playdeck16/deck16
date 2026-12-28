// SPDX-License-Identifier: GPL-3.0-only

//! `deck16-cli`: the Deck16 core on the command line.
//!
//! This tool is the first front end of the core and deliberately a thin one:
//! it parses arguments, calls the core and prints what comes back, either as
//! text or (with `--json`) exactly the data the core returned. It exists so
//! that everything the core does can be tested on every system without a
//! window.
//!
//! Exit codes: 0 success, 1 failure (file not found and the like),
//! 2 wrong usage, 3 catalog rejected, 4 extraction failed.
//!
//! Like every front end, the tool has its own wording for the codes the
//! core hands out ([`wording`]). A test checks it against the core's lists,
//! so a code without a text cannot slip through.

mod mods;

use clap::{Parser, Subcommand};
use deck16_core::api::{build_info, code_lists, ErrorInfo};
use deck16_core::catalog::{
    accept_catalog, bundled_catalog, overview, overview_for_this_machine, verify_catalog, Catalog,
    CatalogStore, Game, GameOverview, MachineOverview, StartCatalog, StartNote, VerifiedCatalog,
    VerifyPolicy,
};
use deck16_core::diagnostics::{diagnostics, Diagnostics, Part};
use deck16_core::drive;
use deck16_core::dropped;
use deck16_core::emulator::{self, Emulator};
use deck16_core::extract::{
    extract_archive, extract_installshield_cab, extract_installshield_groups, ExpectedFile,
    ExtractError, ExtractLimits, ExtractReport, VerifiedCabinetSet,
};
use deck16_core::install::{self, Cancel};
use deck16_core::log::{Level, Log, LogEntry};
use deck16_core::paths::data_dir;
use deck16_core::platform::{Arch, Os};
use deck16_core::play::{self, Installed, PlayError, Visitor};
use deck16_core::quick::Beginning;
use deck16_core::remove;
use deck16_core::screen::{self, Screen};
use deck16_core::servers::{Answer, SavedServers, ServerBook, ServerError, Visit};
use deck16_core::settings::{self, Settings};
use deck16_core::style::{self, Style, Styles, Wish};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const EXIT_FAILURE: u8 = 1;
const EXIT_CATALOG_REJECTED: u8 = 3;
const EXIT_EXTRACTION_FAILED: u8 = 4;

/// Every piece of foreign software in this binary, with its license text.
const THIRD_PARTY_LICENSES: &str = include_str!("../../../licenses/THIRD-PARTY.txt");

#[derive(Parser)]
#[command(
    name = "deck16-cli",
    version,
    about = "Command line tool for the Deck16 core",
    long_about = "Command line tool for the Deck16 core.\n\n\
                  Deck16 is free software under the GNU General Public License, version 3.\n\
                  It comes with ABSOLUTELY NO WARRANTY. Run `deck16-cli licenses` for details."
)]
struct Cli {
    /// Work in this directory instead of the Deck16 data directory of this
    /// system (see `paths`)
    #[arg(long, global = true, value_name = "DIRECTORY")]
    data_dir: Option<PathBuf>,
    /// Use this signed catalog in place of the one built into the tool
    #[arg(long, global = true, value_name = "FILE")]
    built_in_catalog: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show what this build is and which catalog keys it trusts
    Version {
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Work with a signed catalog
    Catalog {
        #[command(subcommand)]
        command: CatalogCommand,
    },
    /// Show where Deck16 keeps its own data on this system
    Paths {
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Unpack an ISO image or a zip, 7z, rar or tar archive into a new directory
    Extract {
        archive: PathBuf,
        /// Must not exist yet, or be empty
        destination: PathBuf,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Unpack an InstallShield cabinet (data1.cab with data1.hdr) into a new directory
    Unshield {
        /// The directory with data1.hdr, data1.cab, data2.cab ...
        directory: PathBuf,
        /// Must not exist yet, or be empty
        destination: PathBuf,
        /// A file of the cabinet set and its SHA-256, as NAME=HEX. Give it
        /// once for every file; nothing is unpacked unless all of them match
        #[arg(long = "expect", value_name = "NAME=SHA256", required = true, value_parser = parse_expected_file)]
        expected: Vec<ExpectedFile>,
        /// Unpack only this file group, into a folder of that name. Give it
        /// once for every group
        #[arg(long = "group", value_name = "NAME")]
        groups: Vec<String>,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Show every game of the catalog as it stands for a machine: usable or
    /// not, with which build, and if not, why
    Games {
        /// Judge for this system instead of the one this runs on
        #[arg(long, value_parser = parse_os, requires = "arch")]
        os: Option<Os>,
        /// Judge for this processor instead of the one this runs on
        #[arg(long, value_parser = parse_arch, requires = "os")]
        arch: Option<Arch>,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Find the games on this machine, however they got there
    Installed {
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Install a game: fetch it, check it, put it in place
    Install {
        /// Its id, for example `ut99`
        game: String,
        /// An image of the original disc you have, instead of a download
        #[arg(long, value_name = "FILE")]
        disc: Option<PathBuf>,
        /// Only show what would be fetched
        #[arg(long)]
        plan: bool,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// The emulators and Wines on this machine, and the version each runs in
    Versions {
        /// Use the version before the newest one of this program
        #[arg(long, value_name = "ID", conflicts_with_all = ["forward", "update"])]
        back: Option<String>,
        /// Use the newest version of this program again
        #[arg(long, value_name = "ID", conflicts_with = "update")]
        forward: Option<String>,
        /// Fetch what this Deck16 wants newer than it is on the disk
        #[arg(long)]
        update: bool,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Take a signed list of newer versions from a file, as the app takes
    /// the one its page gives it. It counts from the next run
    VersionsList {
        /// The signed list
        file: PathBuf,
    },
    /// Take a game off this machine again. Only what Deck16 installed itself
    Remove {
        /// Its id, for example `ut99`
        game: String,
        /// Leave the settings, saved games and what came after the installation
        #[arg(long)]
        keep_settings: bool,
        /// Only show what would go
        #[arg(long)]
        plan: bool,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Maps, mutators and mods from the Unreal Archive, and the library
    Mods {
        #[command(subcommand)]
        command: mods::ModsCommand,
    },
    /// Look at files as if they had been dropped onto the window: what they
    /// are, whatever they are packed in, and what Deck16 can do with them
    Drop {
        /// Files or folders
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// The game or title the files are meant for if they do not say it
        #[arg(long, value_name = "GAME")]
        for_game: Option<String>,
        /// Put everything usable where it belongs, and install games
        #[arg(long)]
        take: bool,
        /// Copy what is for a console and lies on another drive, like a stick
        #[arg(long, requires = "take")]
        copy: bool,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Show the disc with a game that is in the drive, and read it into a
    /// folder
    Disc {
        /// Read it into this folder, as Deck16 does before it sets a game up
        #[arg(long, value_name = "FOLDER")]
        read: Option<PathBuf>,
        /// Set the game up once all its discs are read
        #[arg(long, requires = "read")]
        install: bool,
        /// Take images that were opened for discs, to try this without a drive
        #[arg(long)]
        images: bool,
    },
    /// Start a game that is installed
    Play {
        /// Its id, for example `ut99`
        game: String,
        /// Go to this server from the list
        #[arg(long, value_name = "IP:PORT")]
        server: Option<String>,
        /// Only watch on the server
        #[arg(long, requires = "server")]
        watch: bool,
        /// How to open it: fullscreen or window (default: the setting "screen")
        #[arg(long, value_name = "HOW", value_parser = parse_screen)]
        screen: Option<Screen>,
        /// How to play it: original or remastered (default: as last time)
        #[arg(long, value_name = "STYLE", value_parser = parse_style)]
        style: Option<Style>,
        /// The size of the screen in pixels, for the view of remastered and
        /// the window of the games of the third and fourth engine
        #[arg(long, value_name = "WIDTHxHEIGHT", value_parser = parse_size)]
        size: Option<(u32, u32)>,
        /// The screen to open a console game on, in points from the upper
        /// left corner of the main screen, and its number with the main
        /// screen as 0, as the app passes the one it is on
        #[arg(long, value_name = "LEFT,TOP,WIDTHxHEIGHT,NUMBER", value_parser = parse_area)]
        on: Option<deck16_core::screen::OnScreen>,
        /// Start this mod of the library with the menu of its own
        #[arg(long = "mod", value_name = "ID", conflicts_with = "style")]
        own: Option<String>,
        /// Begin on this map, without its ending
        #[arg(long, value_name = "MAP", conflicts_with_all = ["own", "server"])]
        map: Option<String>,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Look at running game servers (list by 333networks)
    Servers {
        #[command(subcommand)]
        command: ServersCommand,
    },
    /// Show or change what the app remembers
    Settings {
        #[command(subcommand)]
        command: SettingsCommand,
    },
    /// Show or extend the app's log
    Log {
        #[command(subcommand)]
        command: LogCommand,
    },
    /// Report the state of the app: build, data directory, catalog, games,
    /// settings and the last log entries. Changes nothing
    Diagnostics {
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// List every code the core can report
    Codes {
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Print the licenses of Deck16 and of all software it contains
    Licenses,
}

#[derive(Subcommand)]
enum ServersCommand {
    /// Show the list of a game. Gets a new one at most every eight minutes
    List {
        game: String,
        /// Show the list from last time without any connection
        #[arg(long)]
        stored: bool,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Ask up to 20 servers from the list how they are
    Ping {
        game: String,
        #[arg(required = true, value_name = "IP:PORT")]
        addresses: Vec<String>,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Show everything about one server from the list
    Show {
        game: String,
        #[arg(value_name = "IP:PORT")]
        address: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Find a good server to play on right now
    Quick {
        game: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Show the favourites and the servers joined last
    Saved {
        game: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Take the address of a server that is on no list, such as
    /// `192.168.0.5` or `ut.example.org:7800`
    Enter {
        game: String,
        address: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Forget such an address
    Forget {
        game: String,
        address: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Add a server to the favourites or take it out
    Favourite {
        game: String,
        #[arg(value_name = "IP:PORT")]
        address: String,
        #[arg(long)]
        remove: bool,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum SettingsCommand {
    /// Show the settings
    Show {
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Change a setting: `language` or `interface.<name>`
    Set {
        key: String,
        value: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Put a setting back to its default
    Unset {
        key: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum LogCommand {
    /// Show the newest entries, oldest first
    Show {
        /// How many entries
        #[arg(long, value_name = "NUMBER", default_value_t = 20)]
        last: usize,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Write an entry
    Add {
        #[arg(value_parser = parse_level)]
        level: Level,
        /// What happened, as a key such as `download-failed`
        event: String,
        message: String,
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum CatalogCommand {
    /// Check a signed catalog exactly as the app does and show what is in it
    Verify {
        /// The signed catalog file
        file: PathBuf,
        /// Reject catalogs with a sequence number below this one
        #[arg(long, value_name = "NUMBER", conflicts_with = "state")]
        min_sequence: Option<u64>,
        /// Remember the accepted sequence number in this file, as the app does:
        /// a catalog older than the last accepted one is rejected
        #[arg(long, value_name = "FILE")]
        state: Option<PathBuf>,
        /// Print the result as JSON, including the whole catalog
        #[arg(long)]
        json: bool,
    },
    /// Choose the catalog as the app does when it starts: the built-in one
    /// or a newer kept copy. Brings the record up to date
    Start {
        /// Print the result as JSON, including the whole catalog
        #[arg(long)]
        json: bool,
    },
    /// Accept a catalog that arrived from outside, as the app does: check it
    /// against the record, keep a copy, record its number
    Accept {
        /// The signed catalog file
        file: PathBuf,
        /// Print the result as JSON, including the whole catalog
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let app = App {
        data_dir: cli.data_dir,
        built_in_catalog: cli.built_in_catalog,
    };
    // The versions the app would use: those of the list its page gave it,
    // if one is at hand.
    if let Ok(folder) = app.data_dir() {
        deck16_core::listed::start(&folder);
    }
    let code = match cli.command {
        Command::Version { json } => version(json),
        Command::Catalog {
            command:
                CatalogCommand::Verify {
                    file,
                    min_sequence,
                    state,
                    json,
                },
        } => catalog_verify(&file, min_sequence, state.as_deref(), json),
        Command::Catalog {
            command: CatalogCommand::Start { json },
        } => catalog_start(&app, json),
        Command::Catalog {
            command: CatalogCommand::Accept { file, json },
        } => catalog_accept(&app, &file, json),
        Command::Games { os, arch, json } => games(&app, os.zip(arch), json),
        Command::Installed { json } => installed(&app, json),
        Command::Install {
            game,
            disc,
            plan,
            json,
        } => install_command(&app, &game, disc.as_deref(), plan, json),
        Command::Play {
            game,
            server,
            watch,
            screen,
            style,
            size,
            on,
            own,
            map,
            json,
        } => {
            let opening = Opening {
                screen,
                style,
                size,
                on,
                own,
                map,
            };
            play_command(&app, &game, server.as_deref(), watch, opening, json)
        }
        Command::Remove {
            game,
            keep_settings,
            plan,
            json,
        } => remove_command(&app, &game, keep_settings, plan, json),
        Command::Versions {
            back,
            forward,
            update,
            json,
        } => versions_command(&app, back, forward, update, json),
        Command::VersionsList { file } => versions_list(&app, &file),
        Command::Mods { command } => {
            let json = command.json();
            let work = || {
                let games = find_installed(&app)?;
                command.run(&app.data_dir()?, &games)
            };
            match work() {
                Ok((value, _)) if json => print_ok_json(&value),
                Ok((_, lines)) => lines.iter().for_each(|line| println!("{line}")),
                Err(error) => return ExitCode::from(fail(error, json, EXIT_FAILURE)),
            }
            0
        }
        Command::Drop {
            files,
            for_game,
            take,
            copy,
            json,
        } => drop_command(&app, &files, for_game, take, copy, json),
        Command::Disc {
            read,
            install,
            images,
        } => disc_command(read.as_deref(), install, images),
        Command::Servers { command } => servers_command(&app, command),
        Command::Settings { command } => settings_command(&app, command),
        Command::Log { command } => log_command(&app, command),
        Command::Diagnostics { json } => diagnostics_command(&app, json),
        Command::Codes { json } => codes(json),
        Command::Paths { json } => paths(json),
        Command::Extract {
            archive,
            destination,
            json,
        } => report_extraction(
            extract_archive(&archive, &destination, &ExtractLimits::default()),
            json,
        ),
        Command::Unshield {
            directory,
            destination,
            expected,
            groups,
            json,
        } => report_extraction(
            VerifiedCabinetSet::verify(&directory, &expected).and_then(|set| {
                let limits = ExtractLimits::default();
                let groups: Vec<&str> = groups.iter().map(String::as_str).collect();
                if groups.is_empty() {
                    extract_installshield_cab(&set, &destination, &limits)
                } else {
                    extract_installshield_groups(
                        &set,
                        &groups,
                        &destination,
                        &limits,
                        &mut |_, _| true,
                    )
                }
            }),
            json,
        ),
        Command::Licenses => {
            print!("{THIRD_PARTY_LICENSES}");
            0
        }
    };
    ExitCode::from(code)
}

fn parse_expected_file(text: &str) -> Result<ExpectedFile, String> {
    let (name, sha256) = text
        .split_once('=')
        .ok_or_else(|| "expected NAME=SHA256, for example data1.cab=3a7b...".to_owned())?;
    Ok(ExpectedFile {
        name: name.to_owned(),
        sha256: sha256.to_ascii_lowercase(),
    })
}

fn parse_os(text: &str) -> Result<Os, String> {
    Os::ALL
        .into_iter()
        .find(|os| os.as_str() == text)
        .ok_or_else(|| "expected macos, windows or linux".to_owned())
}

fn parse_arch(text: &str) -> Result<Arch, String> {
    [Arch::Arm64, Arch::X86_64, Arch::X86]
        .into_iter()
        .find(|arch| arch.as_str() == text)
        .ok_or_else(|| "expected arm64, x86_64 or x86".to_owned())
}

fn parse_level(text: &str) -> Result<Level, String> {
    Level::parse(text).ok_or_else(|| "expected info, warning or error".to_owned())
}

/// Where the app's data lives and which catalog it was built with, for the
/// commands that act like the app.
struct App {
    data_dir: Option<PathBuf>,
    built_in_catalog: Option<PathBuf>,
}

impl App {
    fn data_dir(&self) -> Result<PathBuf, ErrorInfo> {
        match &self.data_dir {
            Some(path) => Ok(path.clone()),
            None => data_dir()
                .map(|dir| dir.path)
                .map_err(|error| ErrorInfo::from(&error)),
        }
    }

    fn built_in_catalog(&self) -> Result<Vec<u8>, ErrorInfo> {
        match &self.built_in_catalog {
            Some(path) => std::fs::read(path).map_err(|error| io_error("read", path, error)),
            None => Ok(bundled_catalog().to_vec()),
        }
    }

    /// The catalog store and the built-in catalog.
    fn catalog(&self) -> Result<(CatalogStore, Vec<u8>), ErrorInfo> {
        Ok((
            CatalogStore::new(self.data_dir()?),
            self.built_in_catalog()?,
        ))
    }
}

/// This front end's wording for the codes the core reports apart from
/// errors. (For errors it prints the core's English message.) A test checks
/// the table against the core's lists in both directions.
const WORDING: &[(&str, &str)] = &[
    // Why a game cannot be used on a machine.
    ("windows-only", "exists for Windows only"),
    ("not-offered", "not offered for this system"),
    ("no-build-for-this-processor", "no build for this processor"),
    ("unsupported-system", "Deck16 does not know this system"),
    // How the catalog was chosen at start.
    (
        "record-unusable",
        "the record of the last accepted catalog cannot be read",
    ),
    (
        "record-not-updated",
        "the record of the last accepted catalog could not be updated",
    ),
    (
        "stored-copy-unreadable",
        "the kept copy of the catalog cannot be read",
    ),
    (
        "stored-copy-rejected",
        "the kept copy of the catalog was not used",
    ),
    (
        "older-than-accepted",
        "this catalog is older than one accepted earlier",
    ),
    // Why an entry was skipped while unpacking.
    ("symbolic-link", "symbolic link"),
    ("hard-link", "hard link"),
    ("not-a-regular-file", "not a regular file"),
    ("marked-invalid", "marked invalid in the cabinet"),
];

fn wording(code: &str) -> Option<&'static str> {
    WORDING
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, text)| *text)
}

/// The wording for a code, or the code itself if this front end is older
/// than the core and does not know it.
fn words(code: &'static str) -> &'static str {
    wording(code).unwrap_or(code)
}

fn print_json<T: Serialize>(value: &T) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("core results can always be written as JSON")
    );
}

/// Prints an error in the requested form and returns `exit_code`.
fn fail(error: ErrorInfo, json: bool, exit_code: u8) -> u8 {
    if json {
        #[derive(Serialize)]
        struct Failure {
            ok: bool,
            error: ErrorInfo,
        }
        print_json(&Failure { ok: false, error });
    } else {
        eprintln!("error [{}]: {}", error.code, error.message);
    }
    exit_code
}

/// Prints a result as JSON with `"ok": true` in front.
fn print_ok_json<T: Serialize>(value: &T) {
    #[derive(Serialize)]
    struct Success<'a, T: Serialize> {
        ok: bool,
        #[serde(flatten)]
        value: &'a T,
    }
    print_json(&Success { ok: true, value });
}

fn io_error(what: &str, path: &std::path::Path, error: std::io::Error) -> ErrorInfo {
    ErrorInfo {
        code: "io-error",
        message: format!("cannot {what} {}: {error}", path.display()),
        details: Vec::new(),
    }
}

// -------------------------------------------------------------------- version

fn version(json: bool) -> u8 {
    let info = build_info();
    if json {
        print_json(&info);
        return 0;
    }
    println!("deck16-cli {}", info.app_version);
    println!("  app id:           {}", info.app_id);
    println!(
        "  system:           {} {}",
        info.os.as_str(),
        info.arch.as_str()
    );
    println!("  build profile:    {}", info.profile);
    println!("  catalog schema:   {}", info.schema_version);
    println!("  libarchive:       {}", info.libarchive);
    println!("  unshield:         {}", info.unshield);
    if info.trusted_keys.is_empty() {
        println!("  trusted keys:     none (this build accepts no catalog)");
    }
    for key in &info.trusted_keys {
        println!("  trusted key:      {} ({})", key.name, key.key_id);
    }
    println!(
        "  test key:         {}",
        if info.accepts_test_key {
            "ACCEPTED (debug build, not for release)"
        } else {
            "rejected"
        }
    );
    0
}

// -------------------------------------------------------------------- catalog

fn catalog_verify(
    file: &std::path::Path,
    min_sequence: Option<u64>,
    state: Option<&std::path::Path>,
    json: bool,
) -> u8 {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) => return fail(io_error("read", file, error), json, EXIT_FAILURE),
    };
    // With a state file the core does everything the app does, in one call.
    // Without one the catalog is only looked at and nothing is remembered.
    let result = match state {
        Some(path) => accept_catalog(&bytes, path).map_err(|error| {
            let exit = if error.is_rejection() {
                EXIT_CATALOG_REJECTED
            } else {
                EXIT_FAILURE
            };
            (ErrorInfo::from(&error), exit)
        }),
        None => verify_catalog(
            &bytes,
            &VerifyPolicy::for_this_build(min_sequence.unwrap_or(0)),
        )
        .map_err(|error| (ErrorInfo::from(&error), EXIT_CATALOG_REJECTED)),
    };
    let verified = match result {
        Ok(verified) => verified,
        Err((info, exit)) => {
            if exit == EXIT_CATALOG_REJECTED && !json {
                eprintln!("Catalog REJECTED.");
            }
            return fail(info, json, exit);
        }
    };

    if json {
        #[derive(Serialize)]
        struct Accepted<'a> {
            ok: bool,
            #[serde(flatten)]
            verified: &'a VerifiedCatalog,
        }
        print_json(&Accepted {
            ok: true,
            verified: &verified,
        });
    } else {
        print_catalog(&verified);
    }
    0
}

fn print_catalog(verified: &VerifiedCatalog) {
    let catalog = &verified.catalog;
    println!("Catalog accepted.");
    println!(
        "  signed by:       {} ({})",
        verified.signed_by, verified.key_id
    );
    println!("  sequence:        {}", catalog.sequence);
    println!("  published:       {}", catalog.published);
    println!("  schema version:  {}", catalog.schema_version);
    println!("  needs Deck16:    {} or newer", catalog.min_app_version);
    println!("  games:           {}", catalog.games.len());
    // What each game means for this machine is the core's decision.
    let here = overview_for_this_machine(catalog);
    for (game, on_this_machine) in catalog.games.iter().zip(&here.games) {
        println!();
        print_game(game, on_this_machine);
    }
}

fn print_game(game: &Game, on_this_machine: &GameOverview) {
    let edition = game
        .edition
        .as_deref()
        .map(|e| format!(" ({e})"))
        .unwrap_or_default();
    println!("{}: {}{}", game.id, game.name, edition);
    println!("  maintained by:   {}", game.maintainer);
    println!("  recommended:     {}", game.recommended_version);
    for (os, support) in game.platforms.iter() {
        let status = if support.supported {
            "available".to_owned()
        } else {
            format!(
                "not available ({})",
                support.reason.as_deref().unwrap_or("no reason given")
            )
        };
        println!("  {:<16} {status}", format!("{}:", os.as_str()));
    }
    for version in &game.versions {
        let systems: Vec<&str> = Os::ALL
            .into_iter()
            .filter(|os| version.builds.iter().any(|b| b.os == *os))
            .map(Os::as_str)
            .collect();
        println!(
            "  version {:<8} released {}, builds for {}",
            version.id,
            version.released,
            systems.join(", ")
        );
    }
    for package in &game.data {
        println!(
            "  data {:<11} {} ({} bytes, {} download source(s))",
            package.id,
            package.file.name,
            package.file.size,
            package.sources.len()
        );
    }

    match (&on_this_machine.build, on_this_machine.reason) {
        (Some(build), _) => println!(
            "  on this machine: version {} from {}{}",
            build.version,
            build.file,
            if build.emulated {
                " (runs through emulation)"
            } else {
                ""
            }
        ),
        (None, reason) => {
            let code = reason.map(|r| r.code()).unwrap_or("not-offered");
            println!("  on this machine: not available, {} [{code}]", words(code));
        }
    }
}

// ---------------------------------------------------- the catalog at start

fn catalog_start(app: &App, json: bool) -> u8 {
    let (store, built_in) = match app.catalog() {
        Ok(parts) => parts,
        Err(error) => return fail(error, json, EXIT_FAILURE),
    };
    match store.load_at_start(&built_in) {
        Ok(start) => {
            if json {
                print_ok_json(&start);
            } else {
                print_start(&start);
            }
            0
        }
        Err(error) => fail(ErrorInfo::from(&error), json, EXIT_CATALOG_REJECTED),
    }
}

fn print_start(start: &StartCatalog) {
    let catalog = &start.verified.catalog;
    println!("Catalog in use.");
    println!("  source:          {}", start.source.as_str());
    println!(
        "  signed by:       {} ({})",
        start.verified.signed_by, start.verified.key_id
    );
    println!("  sequence:        {}", catalog.sequence);
    println!("  published:       {}", catalog.published);
    println!("  games:           {}", catalog.games.len());
    match start.last_accepted_sequence {
        Some(sequence) => println!("  record before:   sequence {sequence}"),
        None => println!("  record before:   unreadable"),
    }
    print_notes(&start.notes);
}

fn print_notes(notes: &[StartNote]) {
    for note in notes {
        println!("  note [{}]: {}", note.code.code(), words(note.code.code()));
        println!("      {}", note.message);
    }
}

fn catalog_accept(app: &App, file: &Path, json: bool) -> u8 {
    let store = match app.data_dir() {
        Ok(directory) => CatalogStore::new(directory),
        Err(error) => return fail(error, json, EXIT_FAILURE),
    };
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) => return fail(io_error("read", file, error), json, EXIT_FAILURE),
    };
    match store.accept(&bytes) {
        Ok(verified) => {
            if json {
                print_ok_json(&verified);
            } else {
                print_catalog(&verified);
                println!();
                println!("Kept as {}", store.stored_file().display());
            }
            0
        }
        Err(error) => {
            let exit = if error.is_rejection() {
                if !json {
                    eprintln!("Catalog REJECTED.");
                }
                EXIT_CATALOG_REJECTED
            } else {
                EXIT_FAILURE
            };
            fail(ErrorInfo::from(&error), json, exit)
        }
    }
}

// ---------------------------------------------------------------------- games

fn games(app: &App, machine: Option<(Os, Arch)>, json: bool) -> u8 {
    let (store, built_in) = match app.catalog() {
        Ok(parts) => parts,
        Err(error) => return fail(error, json, EXIT_FAILURE),
    };
    // Looking only: this command leaves no trace.
    let start = match store.look(&built_in) {
        Ok(start) => start,
        Err(error) => return fail(ErrorInfo::from(&error), json, EXIT_CATALOG_REJECTED),
    };
    let (os, arch) = machine.unwrap_or((Os::current(), Arch::current()));
    let result = overview(&start.verified.catalog, os, arch);
    if json {
        #[derive(Serialize)]
        struct Games<'a> {
            catalog_source: &'static str,
            catalog_sequence: u64,
            #[serde(flatten)]
            overview: &'a MachineOverview,
        }
        print_ok_json(&Games {
            catalog_source: start.source.as_str(),
            catalog_sequence: start.verified.catalog.sequence,
            overview: &result,
        });
        return 0;
    }
    println!(
        "Games for {} {} (catalog sequence {}, {}):",
        result.os.as_str(),
        result.arch.as_str(),
        start.verified.catalog.sequence,
        start.source.as_str()
    );
    for game in &result.games {
        print_game_overview(game);
    }
    0
}

fn print_game_overview(game: &GameOverview) {
    let edition = game
        .edition
        .as_deref()
        .map(|e| format!(" ({e})"))
        .unwrap_or_default();
    println!();
    println!("{}: {}{}", game.id, game.name, edition);
    match (&game.build, game.reason) {
        (Some(build), _) => {
            println!("  available:       yes");
            println!(
                "  build:           {} from {} ({} bytes){}",
                build.version,
                build.file,
                build.size,
                if build.emulated {
                    ", runs through emulation"
                } else {
                    ""
                }
            );
            println!(
                "  tested here:     {}",
                if build.tested { "yes" } else { "not yet" }
            );
        }
        (None, reason) => {
            let code = reason.map(|r| r.code()).unwrap_or("not-offered");
            println!("  available:       no, {} [{code}]", words(code));
            if let Some(key) = &game.catalog_reason {
                println!("  catalog says:    {key}");
            }
        }
    }
    let offered: Vec<&str> = game
        .systems
        .iter()
        .filter(|system| system.offered)
        .map(|system| system.os.as_str())
        .collect();
    println!("  offered for:     {}", offered.join(", "));
}

// ------------------------------------------------------------------- settings

fn settings_command(app: &App, command: SettingsCommand) -> u8 {
    let (json, change) = match &command {
        SettingsCommand::Show { json } => (*json, None),
        SettingsCommand::Set { key, value, json } => (*json, Some((key, Some(value.as_str())))),
        SettingsCommand::Unset { key, json } => (*json, Some((key, None))),
    };
    let directory = match app.data_dir() {
        Ok(directory) => directory,
        Err(error) => return fail(error, json, EXIT_FAILURE),
    };
    let result = match change {
        None => settings::load(&directory),
        Some((key, value)) => settings::set(&directory, key, value),
    };
    match result {
        Ok(stored) => {
            if json {
                print_ok_json(&stored);
            } else {
                print_settings(&stored);
            }
            0
        }
        Err(error) => fail(ErrorInfo::from(&error), json, EXIT_FAILURE),
    }
}

fn print_settings(stored: &Settings) {
    println!(
        "language:  {}",
        stored.language.as_deref().unwrap_or("(follows the system)")
    );
    println!(
        "screen:    {}",
        match stored.screen {
            Some(Screen::Fullscreen) => "fullscreen",
            Some(Screen::Window) => "window",
            None => "(not decided)",
        }
    );
    for (name, value) in &stored.interface {
        println!("interface.{name}:  {value}");
    }
}

// ------------------------------------------------------------------------ log

fn log_command(app: &App, command: LogCommand) -> u8 {
    let json = match &command {
        LogCommand::Show { json, .. } | LogCommand::Add { json, .. } => *json,
    };
    let log = match app.data_dir() {
        Ok(directory) => Log::in_data_dir(&directory),
        Err(error) => return fail(error, json, EXIT_FAILURE),
    };
    let result = match &command {
        LogCommand::Show { last, .. } => log.read_last(*last),
        LogCommand::Add {
            level,
            event,
            message,
            ..
        } => log.write(*level, event, message).map(|entry| vec![entry]),
    };
    match result {
        Ok(entries) => {
            if json {
                #[derive(Serialize)]
                struct Entries<'a> {
                    entries: &'a [LogEntry],
                }
                print_ok_json(&Entries { entries: &entries });
            } else {
                print_log(&entries);
            }
            0
        }
        Err(error) => fail(ErrorInfo::from(&error), json, EXIT_FAILURE),
    }
}

fn print_log(entries: &[LogEntry]) {
    for entry in entries {
        println!(
            "{}  {:<7}  {}  {}",
            entry.time,
            entry.level.as_str(),
            entry.event,
            entry.message
        );
    }
}

// ---------------------------------------------------------------- diagnostics

fn diagnostics_command(app: &App, json: bool) -> u8 {
    let directory = match app.data_dir() {
        Ok(directory) => directory,
        Err(error) => return fail(error, json, EXIT_FAILURE),
    };
    let built_in = match app.built_in_catalog() {
        Ok(bytes) => bytes,
        Err(error) => return fail(error, json, EXIT_FAILURE),
    };
    let report = diagnostics(&directory, &built_in);
    if json {
        print_ok_json(&report);
    } else {
        print_diagnostics(&report);
    }
    0
}

fn print_diagnostics(report: &Diagnostics) {
    println!("Deck16 diagnostics, {}", report.created);
    println!();
    println!(
        "Build:      {} for {} {} ({}{})",
        report.build.app_version,
        report.build.os.as_str(),
        report.build.arch.as_str(),
        report.build.profile,
        if report.build.accepts_test_key {
            ", ACCEPTS THE TEST KEY"
        } else {
            ""
        }
    );
    println!("Data:       {}", report.data_dir);
    match &report.catalog {
        Part::Ok(catalog) => {
            println!(
                "Catalog:    sequence {} of {}, {}, signed by {} ({})",
                catalog.sequence,
                catalog.published,
                catalog.source.as_str(),
                catalog.signed_by,
                catalog.key_id
            );
            print_notes(&catalog.notes);
        }
        Part::Error(error) => println!("Catalog:    error [{}]: {}", error.code, error.message),
    }
    println!("Games:      {}", report.games.len());
    for game in &report.games {
        match game.reason {
            None => println!("  {}: available", game.id),
            Some(reason) => println!("  {}: not available [{}]", game.id, reason.code()),
        }
    }
    match &report.settings {
        Part::Ok(stored) => {
            println!("Settings:");
            print_settings(stored);
        }
        Part::Error(error) => println!("Settings:   error [{}]: {}", error.code, error.message),
    }
    match &report.log {
        Part::Ok(entries) => {
            println!("Log:        last {} entries", entries.len());
            print_log(entries);
        }
        Part::Error(error) => println!("Log:        error [{}]: {}", error.code, error.message),
    }
}

// ---------------------------------------------------------------------- codes

fn codes(json: bool) -> u8 {
    let lists = code_lists();
    if json {
        print_ok_json(&lists);
        return 0;
    }
    for (title, list) in [
        ("Errors", &lists.errors),
        ("Why a game cannot be used", &lists.unavailable_reasons),
        ("Notes about the catalog at start", &lists.start_notes),
        (
            "Why an entry was skipped while unpacking",
            &lists.skip_reasons,
        ),
    ] {
        println!("{title} ({}):", list.len());
        for code in list {
            println!("  {code}");
        }
        println!();
    }
    0
}

// ---------------------------------------------------------------------- paths

fn paths(json: bool) -> u8 {
    match data_dir() {
        Ok(dir) => {
            if json {
                print_json(&dir);
            } else {
                println!("Deck16 data directory: {}", dir.path.display());
                println!("  kind: {}", dir.kind.as_str());
            }
            0
        }
        Err(error) => fail(ErrorInfo::from(&error), json, EXIT_FAILURE),
    }
}

// ----------------------------------------------------------------- extraction

fn report_extraction(result: Result<ExtractReport, ExtractError>, json: bool) -> u8 {
    let report = match result {
        Ok(report) => report,
        Err(error) => return fail(ErrorInfo::from(&error), json, EXIT_EXTRACTION_FAILED),
    };
    if json {
        #[derive(Serialize)]
        struct Unpacked<'a> {
            ok: bool,
            total_bytes: u64,
            #[serde(flatten)]
            report: &'a ExtractReport,
        }
        print_json(&Unpacked {
            ok: true,
            total_bytes: report.total_bytes(),
            report: &report,
        });
        return 0;
    }
    println!(
        "Unpacked {} file(s), {} bytes, format: {}",
        report.files.len(),
        report.total_bytes(),
        report.format
    );
    for file in &report.files {
        println!("  {}  {:>12}  {}", file.sha256, file.size, file.path);
    }
    for skipped in &report.skipped {
        println!(
            "  skipped: {} ({})",
            skipped.path,
            words(skipped.reason.code())
        );
    }
    0
}

// ------------------------------------------------- servers, installed games

/// The disc in the drive, and reading it.
fn disc_command(read: Option<&Path>, set_up: bool, images: bool) -> u8 {
    let discs = drive::Watcher::new(images).look().unwrap_or_default();
    let found: Vec<_> = discs.iter().filter_map(drive::recognise).collect();
    if found.is_empty() {
        println!("no disc with a game Deck16 knows");
    }
    for inserted in &found {
        let number = inserted.number.map(|n| format!(", disc {n}"));
        println!(
            "{} ({}{}): {:?}",
            inserted.disc.label,
            inserted.game,
            number.unwrap_or_default(),
            inserted.way,
        );
        let Some(folder) = read else { continue };
        let mut last = 0;
        let mut tell = |now: install::Progress| {
            if now.overall / 100 != last {
                last = now.overall / 100;
                eprintln!("{:>3} %", now.overall / 10);
            }
        };
        let cancel = Cancel::default();
        let done = match inserted.way {
            drive::Way::Files => {
                drive::read_files(inserted, folder, &cancel, &mut tell).map(|place| {
                    let discs = drive::already_read(folder, inserted.game);
                    let missing = drive::missing(inserted.game, &discs);
                    format!("{}, still missing: {missing:?}", place.display())
                })
            }
            _ => {
                let image = folder.join(format!("{}.iso", inserted.game));
                drive::read_image(&inserted.disc, &image, None, &cancel, &mut tell)
                    .map(|sum| format!("{}, SHA-256 {sum}", image.display()))
            }
        };
        match done {
            Ok(text) => println!("read: {text}"),
            Err(error) => return fail(ErrorInfo::from(&error), false, EXIT_FAILURE),
        }
        let discs = drive::already_read(folder, inserted.game);
        let complete = drive::missing(inserted.game, &discs) == drive::Missing::Nothing;
        if set_up && inserted.way == drive::Way::Files && complete {
            match install::own::bring(inserted.game, &discs, &cancel, &mut tell) {
                Ok(brought) => println!("set up: {} ({brought:?})", inserted.game),
                Err(error) => return fail(ErrorInfo::from(&error), false, EXIT_FAILURE),
            }
            break;
        }
    }
    0
}

/// Prints what worked with `print`, or the error.
fn report<T: Serialize>(result: Result<T, ErrorInfo>, json: bool, print: impl FnOnce(&T)) -> u8 {
    match result {
        Ok(value) => {
            if json {
                print_ok_json(&value);
            } else {
                print(&value);
            }
            0
        }
        Err(error) => fail(error, json, EXIT_FAILURE),
    }
}

fn catalog_in_use(app: &App) -> Result<Catalog, ErrorInfo> {
    let (store, built_in) = app.catalog()?;
    let start = store
        .load_at_start(&built_in)
        .map_err(|error| ErrorInfo::from(&error))?;
    Ok(start.verified.catalog)
}

fn find_installed(app: &App) -> Result<Vec<Installed>, ErrorInfo> {
    Ok(play::find_all(&catalog_in_use(app)?))
}

fn install_command(app: &App, game: &str, disc: Option<&Path>, plan: bool, json: bool) -> u8 {
    let prepared = catalog_in_use(app).and_then(|catalog| Ok((catalog, app.data_dir()?)));
    let (catalog, data_dir) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => return fail(error, json, EXIT_FAILURE),
    };
    if plan {
        let plan = install::plan(&catalog, game, &data_dir);
        return report(plan.map_err(|e| ErrorInfo::from(&e)), json, |plan| {
            for file in &plan.files {
                println!("{:>12} bytes  {} from {}", file.size, file.name, file.from);
            }
            if let Some(disc) = &plan.own_disc {
                println!(
                    "{:>12} bytes  {}, your own copy (--disc)",
                    disc.size, disc.name
                );
            }
            println!("{:>12} bytes still to be fetched", plan.download);
            println!("{:>12} bytes of disk space needed", plan.space);
            println!("terms: {}", plan.terms);
        });
    }
    let mut last = (None, 0);
    let mut tell = |progress: install::Progress| {
        let now = (Some(progress.step), progress.overall / 10);
        if now != last {
            last = now;
            eprintln!("{:>3} %  {:?}", progress.overall / 10, progress.step);
        }
    };
    if let Some(emulator) = deck16_core::emulator::Emulator::for_title(game) {
        // A title for a console: what is set up is the program that runs it.
        let done = deck16_core::emulator::set_up(game, &data_dir, &Cancel::default(), &mut tell);
        let port = deck16_core::emulator::Consoles::load(&data_dir).port_of(game);
        return report(
            done.map_err(|e| ErrorInfo::from(&e)),
            json,
            |()| match port {
                Some(port) => println!("set up: {} {} (a port)", port.name, port.version),
                None => println!("set up: {} {}", emulator.name, emulator.version_here()),
            },
        );
    }
    if install::own::fetched(game).is_some() {
        // Not in the catalog: fetched as a whole from those who keep it.
        let started = std::time::SystemTime::now();
        let brought = install::own::fetch_and_bring(game, &data_dir, &Cancel::default(), &mut tell);
        let found = brought.map_err(|e| ErrorInfo::from(&e)).and_then(|_| {
            play::find(&catalog, game)
                .ok_or_else(|| ErrorInfo::from(&PlayError::NotInstalled(game.to_owned())))
        });
        if let Ok(installed) = &found {
            remove::note(&data_dir, installed, started);
            let online =
                deck16_core::online::set_up(game, &installed.place, &data_dir, &Cancel::default());
            if let Err(error) = online {
                eprintln!("not set up for online play: {error}");
            }
        }
        return report(found, json, |installed| {
            println!("installed: {}", installed.place.executable.display());
        });
    }
    let result = install::install(
        &catalog,
        game,
        disc,
        &data_dir,
        &Cancel::default(),
        &mut tell,
    );
    report(result.map_err(|e| ErrorInfo::from(&e)), json, |installed| {
        println!("installed: {}", installed.place.executable.display());
    })
}

fn versions_command(
    app: &App,
    back: Option<String>,
    forward: Option<String>,
    update: bool,
    json: bool,
) -> u8 {
    use deck16_core::versions;
    let work = || -> Result<Vec<versions::State>, ErrorInfo> {
        let data_dir = app.data_dir()?;
        let refused = |error: versions::VersionError| ErrorInfo::from(&error);
        if let Some(id) = &back {
            versions::go_back(&data_dir, id).map_err(refused)?;
        }
        if let Some(id) = &forward {
            versions::go_forward(&data_dir, id).map_err(refused)?;
        }
        if update {
            for (name, result) in versions::update(&data_dir, &Cancel::default()) {
                match result {
                    Ok(()) => eprintln!("fetched: {name}"),
                    Err(error) => eprintln!("not fetched: {name}: {error}"),
                }
            }
        }
        Ok(versions::states(&data_dir))
    };
    report(work(), json, |states| {
        for state in states {
            let mut notes = Vec::new();
            if state.back {
                notes.push(format!("went back from {}", state.newest));
            } else if let Some(previous) = &state.previous {
                notes.push(format!("{previous} is kept"));
            }
            if state.waiting {
                notes.push(format!("{} not fetched yet", state.newest));
            }
            println!(
                "{:<12} {:<16} {:<24} {}",
                state.id,
                state.name,
                state.version,
                notes.join(", ")
            );
        }
    })
}

fn versions_list(app: &App, file: &Path) -> u8 {
    use deck16_core::listed;
    let folder = match app.data_dir() {
        Ok(folder) => folder,
        Err(error) => return fail(error, false, EXIT_FAILURE),
    };
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) => return fail(io_error("read", file, error), false, EXIT_FAILURE),
    };
    match listed::accept(&folder, &listed::Policy::for_this_build(), &bytes) {
        Ok(number) => {
            println!(
                "Took the list of versions with number {number}. It counts from the next run."
            );
            0
        }
        Err(error) => {
            eprintln!("List of versions REFUSED [{}]: {error}", error.code());
            EXIT_FAILURE
        }
    }
}

fn remove_command(app: &App, game: &str, keep_settings: bool, plan: bool, json: bool) -> u8 {
    #[derive(Serialize)]
    struct Removed {
        plan: remove::Plan,
        /// Bytes that became free; nothing if only the plan was asked for.
        freed: Option<u64>,
    }
    let work = || -> Result<Removed, ErrorInfo> {
        let data_dir = app.data_dir()?;
        if Emulator::for_title(game).is_some() {
            let failed = |error| ErrorInfo::from(&error);
            let about = emulator::remove::plan(game, &data_dir).map_err(failed)?;
            let freed = (!plan)
                .then(|| emulator::remove::remove(game, &data_dir, keep_settings))
                .transpose()
                .map_err(failed)?;
            return Ok(Removed { plan: about, freed });
        }
        let installed = find_installed(app)?
            .into_iter()
            .find(|installed| installed.game == game)
            .ok_or_else(|| ErrorInfo::from(&PlayError::NotInstalled(game.to_owned())))?;
        let about = remove::plan(&installed, &data_dir).map_err(|error| ErrorInfo::from(&error))?;
        let freed = if plan {
            None
        } else {
            deck16_core::mods::Mods::new(&data_dir)
                .all_off(&installed)
                .map_err(|error| ErrorInfo::from(&error))?;
            let freed = remove::remove(&installed, &data_dir, keep_settings);
            Some(freed.map_err(|error| ErrorInfo::from(&error))?)
        };
        Ok(Removed { plan: about, freed })
    };
    report(work(), json, |removed| {
        for place in &removed.plan.places {
            println!("{}", place.display());
        }
        println!(
            "{:>14} bytes with the settings kept",
            removed.plan.frees_keeping
        );
        println!("{:>14} bytes with everything", removed.plan.frees_all);
        if let Some(freed) = removed.freed {
            println!("removed, {freed} bytes are free again");
        }
    })
}

fn drop_command(
    app: &App,
    files: &[PathBuf],
    in_view: Option<String>,
    take: bool,
    copy: bool,
    json: bool,
) -> u8 {
    #[derive(Serialize)]
    struct Dropped {
        finds: Vec<dropped::Find>,
        /// Games that were installed or whose setup was started.
        games: Vec<String>,
        titles: Vec<String>,
        added: Vec<(String, u32)>,
        kept: u32,
        nothing: Vec<String>,
        /// Files that will be used from where they are and not fetched.
        remembered: u32,
    }
    let work = || -> Result<Dropped, ErrorInfo> {
        let catalog = catalog_in_use(app)?;
        let data_dir = app.data_dir()?;
        let installed = find_installed(app)?;
        let hd_textures = installed
            .iter()
            .filter(|game| style::choices(&game.game, Os::current()).is_some_and(|c| c.hd_textures))
            .map(|game| game.game.clone())
            .collect();
        let context = dropped::Context {
            // Named on the command line, it is the game that is meant.
            on_page: in_view.is_some(),
            in_view,
            installed,
            hd_textures,
            data_dir: data_dir.clone(),
            known: deck16_core::known::all(&catalog),
            discs: install::discs(&catalog, &data_dir),
            library: false,
        };
        let files: Vec<PathBuf> = files
            .iter()
            .map(|file| std::path::absolute(file).unwrap_or_else(|_| file.clone()))
            .collect();
        // Which file the look is at, and since when: a large folder takes
        // minutes, and this shows where they go.
        let begun = std::time::Instant::now();
        let mut at = 0;
        let finds = dropped::look_and_tell(&files, &context, &mut |now| {
            if now.file != at {
                at = now.file;
                let seconds = begun.elapsed().as_secs_f32();
                eprintln!("{seconds:7.1} s  {}/{}  {}", now.file, now.files, now.name);
            }
            true
        });
        eprintln!("{:7.1} s  done", begun.elapsed().as_secs_f32());
        let mut done = Dropped {
            finds: finds.clone(),
            games: Vec::new(),
            titles: Vec::new(),
            added: Vec::new(),
            kept: 0,
            nothing: Vec::new(),
            remembered: 0,
        };
        if !take {
            return Ok(done);
        }
        let all: Vec<u32> = finds.iter().map(|find| find.id).collect();
        let cancel = Cancel::default();
        let mut last = 0;
        let mut tell = |progress: install::Progress| {
            if progress.overall / 100 != last {
                last = progress.overall / 100;
                eprintln!("{:>3} %  {:?}", progress.overall / 10, progress.step);
            }
        };
        let brought = dropped::bring(&finds, &all, copy, &context, &cancel, &mut tell)
            .map_err(|error| ErrorInfo::from(&error))?;
        for (game, files) in brought.games {
            let started = std::time::SystemTime::now();
            install::own::bring(&game, &files, &cancel, &mut tell)
                .map_err(|error| ErrorInfo::from(&error))?;
            let found = find_installed(app)?;
            if let Some(installed) = found.iter().find(|found| found.game == game) {
                remove::note(&context.data_dir, installed, started);
                let place = &installed.place;
                // A game that cannot be changed still plays.
                let _ = deck16_core::online::set_up(&game, place, &context.data_dir, &cancel);
            }
            done.games.push(game);
        }
        for game in brought.from_discs {
            install::install(&catalog, &game, None, &data_dir, &cancel, &mut tell)
                .map_err(|error| ErrorInfo::from(&error))?;
            done.games.push(game);
        }
        done.titles = brought.titles;
        done.added = brought.added.into_iter().collect();
        done.kept = brought.kept;
        done.nothing = brought.nothing;
        done.remembered = brought.remembered;
        Ok(done)
    };
    report(work(), json, |done| {
        for find in &done.finds {
            println!(
                "{} {:<34} {:>13} bytes  {}{}",
                if find.usable { "+" } else { "-" },
                serde_json::to_string(&find.what).unwrap_or_default(),
                find.size,
                find.name,
                find.target
                    .as_ref()
                    .map(|target| format!("  -> {}", target.display()))
                    .unwrap_or_default(),
            );
            if let Some(note) = &find.note {
                println!(
                    "    note: {}",
                    serde_json::to_string(note).unwrap_or_default()
                );
            }
        }
        if done.remembered > 0 {
            println!(
                "used from where they are, not fetched: {} files",
                done.remembered
            );
        }
        for game in &done.games {
            println!("brought: {game}");
        }
        for title in &done.titles {
            println!("for the console title: {title}");
        }
        for (game, count) in &done.added {
            println!(
                "added to {game}: {count} files, {} were there already",
                done.kept
            );
        }
        for name in &done.nothing {
            println!("nothing in it after all: {name}");
        }
    })
}

fn installed(app: &App, json: bool) -> u8 {
    #[derive(Serialize)]
    struct Found {
        games: Vec<Installed>,
    }
    let found = find_installed(app).map(|games| Found { games });
    report(found, json, |found| {
        if found.games.is_empty() {
            println!("no known game found on this machine");
        }
        for game in &found.games {
            println!(
                "{:<8} {:<8} {}{}",
                game.game,
                game.version.as_deref().unwrap_or("?"),
                game.place.executable.display(),
                match (game.complete, game.running) {
                    (false, _) => " (game data missing)",
                    (true, true) => " (running)",
                    (true, false) => "",
                }
            );
        }
    })
}

fn parse_screen(text: &str) -> Result<Screen, String> {
    text.parse()
        .map_err(|()| "use fullscreen or window".to_owned())
}

fn parse_style(text: &str) -> Result<Style, String> {
    text.parse()
        .map_err(|()| "use original or remastered".to_owned())
}

fn parse_size(text: &str) -> Result<(u32, u32), String> {
    text.split_once('x')
        .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
        .ok_or_else(|| "write it like 1920x1080".to_owned())
}

fn parse_area(text: &str) -> Result<deck16_core::screen::OnScreen, String> {
    let parts: Vec<&str> = text.split(',').map(str::trim).collect();
    let [left, top, size, index] = parts.as_slice() else {
        return Err("write it like 1728,0,1920x1080,1".to_owned());
    };
    let (width, height) = parse_size(size)?;
    let number = |text: &str| text.parse().map_err(|_| format!("not a number: {text}"));
    Ok(deck16_core::screen::OnScreen {
        area: deck16_core::screen::Area {
            left: number(left)?,
            top: number(top)?,
            width,
            height,
        },
        index: index
            .parse()
            .map_err(|_| format!("not a number: {index}"))?,
    })
}

/// How a game is to be opened, as far as the command line says.
struct Opening {
    screen: Option<Screen>,
    style: Option<Style>,
    size: Option<(u32, u32)>,
    /// The screen a console game opens on.
    on: Option<deck16_core::screen::OnScreen>,
    /// A mod that is a game of its own.
    own: Option<String>,
    /// The map to begin on.
    map: Option<String>,
}

fn play_command(
    app: &App,
    game: &str,
    server: Option<&str>,
    watch: bool,
    opening: Opening,
    json: bool,
) -> u8 {
    #[derive(Serialize)]
    struct Started {
        game: String,
        process: u32,
    }
    let start = || {
        if deck16_core::emulator::Emulator::for_title(game).is_some() {
            // A title for a console, with the user's own game.
            let directory = app.data_dir()?;
            let screen = opening.screen.unwrap_or(Screen::Fullscreen);
            let child = deck16_core::emulator::Consoles::load(&directory)
                .play(game, &directory, screen, opening.on, None)
                .map_err(|error| ErrorInfo::from(&error))?;
            // Some emulators get the game only once they run.
            deck16_core::emulator::wait_for_hand_overs();
            return Ok(Started {
                game: game.to_owned(),
                process: child.id(),
            });
        }
        let mut installed = find_installed(app)?
            .into_iter()
            .find(|installed| installed.game == game)
            .ok_or_else(|| ErrorInfo::from(&PlayError::NotInstalled(game.to_owned())))?;
        if let Some(extra) = server.and_then(|_| play::visits_with(game)) {
            (installed, _) = installed
                .with_extra(extra)
                .map_err(|error| ErrorInfo::from(&error))?;
        }
        let visitor = match server {
            None => None,
            Some(address) => {
                let book = ServerBook::new(&app.data_dir()?);
                let server = book
                    .check(game, address)
                    .map_err(|error| ErrorInfo::from(&error))?;
                Some(Visitor {
                    server,
                    watch,
                    password: None,
                })
            }
        };
        let Opening { style, size, .. } = opening;
        let screen = opening.screen.or_else(|| {
            let directory = app.data_dir().ok()?;
            settings::load_at_start(&directory).settings.screen
        });
        let ready = installed.complete && !installed.running;
        let styles = app
            .data_dir()
            .map(|directory| Styles::load(&directory))
            .unwrap_or_default();
        let style = match server.and_then(|_| play::visits_with(game)) {
            // The levels are those of the game itself, not of what belongs to it.
            Some(_) => Style::Original,
            None => style.unwrap_or_else(|| styles.last.get(game).copied().unwrap_or_default()),
        };
        let mut more = Vec::new();
        if let Some(id) = &opening.own {
            let cannot = |message: String| ErrorInfo {
                code: "io-error",
                message,
                details: Vec::new(),
            };
            let own = deck16_core::mods::Mods::new(&app.data_dir()?)
                .start(id, &installed.place)
                .map_err(|error| {
                    cannot(format!(
                        "the settings of the mod cannot be written: {error}"
                    ))
                })?
                .ok_or_else(|| cannot("the mod is off or has no menu of its own".to_owned()))?;
            if let Some(screen) = screen {
                if let Err(error) =
                    screen::prepare_mod(&installed.place, &own.settings, screen, size)
                {
                    eprintln!("The screen mode could not be set: {error}");
                }
            }
            more = own.arguments;
        } else if style == Style::Remastered && ready {
            let wish = Wish {
                game,
                os: Os::current(),
                tuning: &styles.tuning(game),
                profile: &styles.profile,
                screen,
                size,
            };
            more = style::prepare(&installed.place, &wish).map_err(|error| ErrorInfo {
                code: "style-not-ready",
                message: format!("the settings for Remastered cannot be written: {error}"),
                details: Vec::new(),
            })?;
        } else if let Some(arguments) = screen.and_then(|screen| {
            // With the size of a screen, as the app tells it.
            let display = size.map(|size| screen::Display {
                size,
                origin: None,
                sharp: true,
                camera: 0,
                hertz: None,
            });
            screen::arguments(game, screen, display)
        }) {
            more = arguments;
        } else if let Some(screen) = screen.filter(|_| ready) {
            // With the size of a screen, as the app tells it.
            if let Err(error) = screen::prepare(&installed.place, screen, size) {
                eprintln!("The screen mode could not be set: {error}");
            }
        }
        if deck16_core::wine::has_to_move(game) && !installed.running {
            eprintln!("{game} gets a new Wine first …");
            let moved = deck16_core::wine::set_up(game, &install::Cancel::default(), &mut |_| {});
            if let Err(error) = moved {
                eprintln!("It starts with the one it had: {error}");
            }
        }
        // The games read it before everything else.
        let mods = deck16_core::mods::Mods::new(&app.data_dir()?);
        let first = opening.map.as_deref().map(Beginning::on);
        if let Some(map) = mods.begin_on(&installed, first.as_ref()) {
            more.insert(0, map);
        }
        let child =
            play::start(&installed, visitor, &more).map_err(|error| ErrorInfo::from(&error))?;
        Ok(Started {
            game: game.to_owned(),
            process: child.id(),
        })
    };
    report(start(), json, |started| {
        println!("{} started (process {})", started.game, started.process)
    })
}

fn servers_command(app: &App, command: ServersCommand) -> u8 {
    let json = match &command {
        ServersCommand::List { json, .. }
        | ServersCommand::Ping { json, .. }
        | ServersCommand::Show { json, .. }
        | ServersCommand::Quick { json, .. }
        | ServersCommand::Saved { json, .. }
        | ServersCommand::Enter { json, .. }
        | ServersCommand::Forget { json, .. }
        | ServersCommand::Favourite { json, .. } => *json,
    };
    let book = match app.data_dir() {
        Ok(directory) => ServerBook::new(&directory),
        Err(error) => return fail(error, json, EXIT_FAILURE),
    };
    fn told<T>(result: Result<T, ServerError>) -> Result<T, ErrorInfo> {
        result.map_err(|error| ErrorInfo::from(&error))
    }
    match command {
        ServersCommand::List { game, stored, .. } => {
            let list = if stored {
                book.stored_list(&game)
            } else {
                book.list(&game)
            };
            report(told(list), json, |list| {
                if let Some(problem) = &list.problem {
                    eprintln!("no new list [{}]: {}", problem.code, problem.message);
                }
                for server in &list.servers {
                    println!(
                        "{:>3}/{:<3} {:<22} {:<28} {}",
                        server.players, server.max_players, server.address, server.map, server.name
                    );
                }
                let sources = list.sources.join(", ");
                println!("{} servers. Server data by {sources}", list.servers.len());
            })
        }
        ServersCommand::Ping {
            game, addresses, ..
        } => {
            #[derive(Serialize)]
            struct Answers {
                answers: Vec<Answer>,
            }
            let answers = book
                .ping(&game, &addresses)
                .map(|answers| Answers { answers });
            report(told(answers), json, |Answers { answers }| {
                for answer in answers {
                    match answer.ping {
                        Some(ping) => println!("{:<22} {ping} ms", answer.address),
                        None => println!("{:<22} no answer", answer.address),
                    }
                }
            })
        }
        ServersCommand::Show { game, address, .. } => {
            report(told(book.visit(&game, &address)), json, print_visit)
        }
        ServersCommand::Quick { game, .. } => report(told(book.quick(&game)), json, print_visit),
        ServersCommand::Saved { game, .. } => report(told(book.saved(&game)), json, print_saved),
        ServersCommand::Enter { game, address, .. } => {
            report(told(book.enter(&game, &address)), json, |entered| {
                print_saved(&entered.saved);
            })
        }
        ServersCommand::Forget { game, address, .. } => {
            report(told(book.forget(&game, &address)), json, print_saved)
        }
        ServersCommand::Favourite {
            game,
            address,
            remove,
            ..
        } => report(
            told(book.set_favourite(&game, &address, !remove)),
            json,
            print_saved,
        ),
    }
}

fn print_visit(visit: &Visit) {
    let facts = &visit.details.facts;
    println!("{}", facts.name);
    println!(
        "  {}  {}  {} ms  {}/{} players  version {}",
        visit.address,
        facts.map,
        visit.ping,
        facts.players.unwrap_or(0),
        facts.max_players.unwrap_or(0),
        facts.version.as_deref().unwrap_or("?"),
    );
    for player in &visit.details.players {
        println!("  {:>5}  {}", player.score, player.name);
    }
}

fn print_saved(saved: &SavedServers) {
    for (title, servers) in [
        ("favourites", &saved.favourites),
        ("joined last", &saved.recent),
        ("typed in", &saved.typed),
    ] {
        println!("{title}:");
        for server in servers {
            println!("  {:<22} {}", server.address, server.name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The check every translating front end needs: each code the core can
    /// report has a text here, and no text is left over for a code that no
    /// longer exists.
    #[test]
    fn every_code_has_a_wording() {
        let lists = code_lists();
        let all: Vec<&str> = [
            lists.unavailable_reasons,
            lists.start_notes,
            lists.skip_reasons,
        ]
        .concat();
        for code in &all {
            assert!(wording(code).is_some(), "no wording for \"{code}\"");
        }
        for (code, text) in WORDING {
            assert!(
                all.contains(code),
                "wording for \"{code}\", which the core does not report"
            );
            assert!(!text.is_empty());
        }
        assert_eq!(WORDING.len(), all.len(), "a code is in the table twice");
        assert_eq!(wording("no-such-code"), None);
    }
}
