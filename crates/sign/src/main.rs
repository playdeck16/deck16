//! `deck16-sign`: the maintainer's tool for catalog signing keys and signatures.
//!
//! This program is never shipped to users. It does three things:
//!
//! * `keygen` creates a signing key and stores its private half in the macOS
//!   Keychain. The private key is never printed and never written to a file.
//! * `sign` checks a catalog and wraps it in a signed envelope.
//! * `backup`, `check-backup` and `restore` handle the offline backup, a file
//!   encrypted with a passphrase.
//!
//! See `docs/signing.md` for the procedure.

mod backup;
mod keychain;

use clap::{Parser, Subcommand};
use deck16_core::catalog::envelope::signing_key_from_hex;
use deck16_core::catalog::{
    key_id, sign_payload, trusted_catalog_keys, validate, verify_catalog, Catalog, SignedEnvelope,
    VerifyPolicy, CONTENT_TYPE_CATALOG,
};
use ed25519_dalek::SigningKey;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "deck16-sign",
    version,
    about = "Deck16 catalog signing (maintainer tool)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a new signing key in the macOS Keychain and print its public half.
    Keygen {
        /// Name of the key, for example catalog-2026-a.
        #[arg(long)]
        name: String,
    },
    /// Print the public half of a key stored in the Keychain.
    Public {
        #[arg(long)]
        name: String,
    },
    /// Check a catalog and write it as a signed envelope.
    Sign {
        /// The catalog document (JSON).
        #[arg(long = "in")]
        input: PathBuf,
        /// Where to write the signed envelope.
        #[arg(long = "out")]
        output: PathBuf,
        /// Name of a Keychain key to sign with. Give it twice to sign with two keys.
        #[arg(long = "key")]
        keys: Vec<String>,
        /// Sign with the public test key file instead (for test data only).
        #[arg(long, conflicts_with = "keys")]
        test_key: Option<PathBuf>,
        /// The envelope published before this one. Its sequence number must be lower.
        #[arg(long)]
        previous: Option<PathBuf>,
    },
    /// Write an encrypted offline backup of Keychain keys.
    Backup {
        #[arg(long = "name", required = true)]
        names: Vec<String>,
        #[arg(long = "out")]
        output: PathBuf,
    },
    /// Decrypt a backup in memory and list the keys in it, without changing anything.
    CheckBackup {
        #[arg(long = "in")]
        input: PathBuf,
    },
    /// Put the keys from a backup back into the Keychain.
    Restore {
        #[arg(long = "in")]
        input: PathBuf,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::Keygen { name } => keygen(&name),
        Command::Public { name } => {
            let key = keychain::load(&name)?;
            print_public(&name, &key);
            Ok(())
        }
        Command::Sign {
            input,
            output,
            keys,
            test_key,
            previous,
        } => sign(input, output, keys, test_key, previous),
        Command::Backup { names, output } => backup::write(&names, &output),
        Command::CheckBackup { input } => backup::check(&input),
        Command::Restore { input } => backup::restore(&input),
    }
}

fn check_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err("a key name consists of lower-case letters, digits and dashes".to_owned())
    }
}

fn keygen(name: &str) -> Result<(), String> {
    check_name(name)?;
    if keychain::exists(name)? {
        return Err(format!(
            "a key named \"{name}\" already exists in the Keychain; nothing was changed"
        ));
    }
    let key = SigningKey::generate(&mut rand_core::OsRng);
    keychain::store(name, &key)?;
    println!("Created key \"{name}\" in the macOS Keychain.");
    print_public(name, &key);
    println!();
    println!("Next: add the entry above to PRODUCTION_CATALOG_KEYS in");
    println!("crates/core/src/catalog/keys.rs and make the offline backup (docs/signing.md).");
    Ok(())
}

fn print_public(name: &str, key: &SigningKey) {
    let public = key.verifying_key().to_bytes();
    println!("key id:     {}", key_id(&public));
    println!("public key: {}", hex(&public));
    println!();
    println!("    TrustedKey {{");
    println!("        name: \"{name}\",");
    println!("        public_key: {public:?},");
    println!("    }},");
}

fn sign(
    input: PathBuf,
    output: PathBuf,
    key_names: Vec<String>,
    test_key: Option<PathBuf>,
    previous: Option<PathBuf>,
) -> Result<(), String> {
    let payload = fs::read(&input).map_err(|e| format!("cannot read {}: {e}", input.display()))?;

    // Never sign something the app would reject.
    let catalog: Catalog = serde_json::from_slice(&payload)
        .map_err(|e| format!("{} is not a catalog: {e}", input.display()))?;
    let problems = validate(&catalog);
    if !problems.is_empty() {
        return Err(format!(
            "the catalog is inconsistent, nothing was signed:\n  - {}",
            problems.join("\n  - ")
        ));
    }
    if let Some(previous) = &previous {
        let bytes =
            fs::read(previous).map_err(|e| format!("cannot read {}: {e}", previous.display()))?;
        let envelope: SignedEnvelope = serde_json::from_slice(&bytes)
            .map_err(|e| format!("{} is not a signed envelope: {e}", previous.display()))?;
        let old_payload = envelope
            .decode_payload()
            .map_err(|e| format!("{}: {e}", previous.display()))?;
        let old: Catalog = serde_json::from_slice(&old_payload)
            .map_err(|e| format!("{}: {e}", previous.display()))?;
        if catalog.sequence <= old.sequence {
            return Err(format!(
                "sequence {} is not higher than the previous catalog's {}; apps would reject it",
                catalog.sequence, old.sequence
            ));
        }
    }

    let signing_keys: Vec<SigningKey> = match (&test_key, key_names.is_empty()) {
        (Some(path), _) => {
            let text = fs::read_to_string(path)
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            vec![signing_key_from_hex(&text)?]
        }
        (None, false) => key_names
            .iter()
            .map(|name| keychain::load(name))
            .collect::<Result<_, _>>()?,
        (None, true) => return Err("give --key <name> or --test-key <file>".to_owned()),
    };

    let key_refs: Vec<&SigningKey> = signing_keys.iter().collect();
    let envelope = sign_payload(CONTENT_TYPE_CATALOG, &payload, &key_refs);
    let text = envelope.to_json();

    // Check the result the way an app would, when this build knows the key.
    let trusted = trusted_catalog_keys();
    let known = envelope
        .signatures
        .iter()
        .any(|s| trusted.iter().any(|k| k.key_id() == s.key_id));
    if known {
        verify_catalog(text.as_bytes(), &VerifyPolicy::for_this_build(0))
            .map_err(|e| format!("the signed result does not verify: {e}"))?;
    }

    fs::write(&output, &text).map_err(|e| format!("cannot write {}: {e}", output.display()))?;
    println!(
        "Signed catalog sequence {} with {} key(s): {}",
        catalog.sequence,
        envelope.signatures.len(),
        envelope
            .signatures
            .iter()
            .map(|s| s.key_id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    if test_key.is_some() {
        println!("This is a TEST signature. Release builds of Deck16 reject it.");
    } else if !known {
        println!("Note: this build of deck16-sign does not list the key as trusted yet.");
    }
    println!("Wrote {}", output.display());
    Ok(())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
