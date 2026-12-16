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

use clap::{Parser, Subcommand};
use deck16_core::api::{build_info, ErrorInfo};
use deck16_core::catalog::{accept_catalog, verify_catalog, Game, VerifiedCatalog, VerifyPolicy};
use deck16_core::extract::{
    extract_archive, extract_installshield_cab, ExpectedFile, ExtractError, ExtractLimits,
    ExtractReport, SkipReason, VerifiedCabinetSet,
};
use deck16_core::paths::data_dir;
use deck16_core::platform::{Arch, Os};
use serde::Serialize;
use std::path::PathBuf;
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
        /// Print the result as JSON
        #[arg(long)]
        json: bool,
    },
    /// Print the licenses of Deck16 and of all software it contains
    Licenses,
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
}

fn main() -> ExitCode {
    let cli = Cli::parse();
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
            json,
        } => report_extraction(
            VerifiedCabinetSet::verify(&directory, &expected).and_then(|set| {
                extract_installshield_cab(&set, &destination, &ExtractLimits::default())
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
    for game in &catalog.games {
        println!();
        print_game(game);
    }
}

fn print_game(game: &Game) {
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

    // What the app would pick on the machine this runs on.
    let (os, arch) = (Os::current(), Arch::current());
    let here = format!("{} {}", os.as_str(), arch.as_str());
    match game.recommended().and_then(|v| v.build_for(os, arch)) {
        Some(found) => println!(
            "  on this machine: {} from {}{}",
            found.build.executable,
            found.build.file.name,
            if found.emulated {
                " (runs through emulation)"
            } else {
                ""
            }
        ),
        None => println!("  on this machine: no build for {here}"),
    }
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

/// The wording is the front end's business; the core only gives the reason.
fn skip_reason_text(reason: SkipReason) -> &'static str {
    match reason {
        SkipReason::SymbolicLink => "symbolic link",
        SkipReason::HardLink => "hard link",
        SkipReason::NotARegularFile => "not a regular file",
        SkipReason::MarkedInvalid => "marked invalid in the cabinet",
    }
}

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
            skip_reason_text(skipped.reason)
        );
    }
    0
}
