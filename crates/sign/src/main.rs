// SPDX-License-Identifier: GPL-3.0-only

//! `deck16-sign`: the maintainer's tool for catalog signing keys and signatures.
//!
//! This program is never shipped to users. It does three things:
//!
//! * `keygen` creates a signing key and stores its private half in the macOS
//!   Keychain so that no program, this one included, can read it without the
//!   maintainer confirming in the macOS dialog. `keygen-offline` creates a key
//!   that only ever exists in an encrypted backup file. Private keys are never
//!   printed.
//! * `sign` checks a catalog and wraps it in a signed envelope.
//! * `backup`, `check-backup`, `change-passphrase` and `restore` handle the
//!   backup, a file encrypted with a passphrase that is kept away from the
//!   Mac. "Offline" in the command names means exactly that: not on the Mac.
//!   How safe the file is then depends on where it is kept and on the
//!   passphrase.
//!
//! A Keychain key that some program may read without the maintainer being
//! asked is not used for anything: `sign`, `backup` and `public` stop with
//! an error and write nothing until the key's access list is empty again.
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
    /// Create a signing key that exists only in an encrypted backup file,
    /// never in the Keychain, and print its public half.
    KeygenOffline {
        /// Name of the key, for example catalog-2026-b.
        #[arg(long)]
        name: String,
        /// The backup file to write. It must not exist yet.
        #[arg(long = "out")]
        output: PathBuf,
    },
    /// Print the public half of a key stored in the Keychain (macOS asks first).
    Public {
        #[arg(long)]
        name: String,
    },
    /// Show whether any program can read a Keychain key without asking.
    /// Shows no dialog and does not read the key.
    Access {
        #[arg(long)]
        name: String,
    },
    /// Remove a key from the Keychain for good.
    Delete {
        #[arg(long)]
        name: String,
        /// Repeat the name to confirm.
        #[arg(long)]
        confirm: String,
    },
    /// Check a catalog and write it as a signed envelope.
    #[command(group(clap::ArgGroup::new("predecessor").required(true).args(["previous", "first"])))]
    Sign {
        /// The catalog document (JSON).
        #[arg(long = "in")]
        input: PathBuf,
        /// Where to write the signed envelope.
        #[arg(long = "out")]
        output: PathBuf,
        /// Name of a Keychain key to sign with (macOS asks first).
        #[arg(long = "key")]
        keys: Vec<String>,
        /// Also sign with the keys in this encrypted backup file (asks for
        /// its passphrase). For the key that is kept offline.
        #[arg(long = "offline-key", value_name = "BACKUP")]
        offline_keys: Vec<PathBuf>,
        /// Sign with the public test key file instead (for test data only).
        #[arg(long, conflicts_with_all = ["keys", "offline_keys"])]
        test_key: Option<PathBuf>,
        /// The envelope published before this one. Its sequence number must be lower.
        #[arg(long)]
        previous: Option<PathBuf>,
        /// State that this is the very first catalog, with nothing before it.
        /// Only accepted for sequence number 1.
        #[arg(long)]
        first: bool,
    },
    /// Write an encrypted offline backup of Keychain keys (macOS asks first).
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
    /// Write the keys of a backup into a new file under a new passphrase.
    /// The old file is left as it is.
    ChangePassphrase {
        /// The existing backup.
        #[arg(long = "in")]
        input: PathBuf,
        /// The new backup file to write. It must not exist yet.
        #[arg(long = "out")]
        output: PathBuf,
    },
    /// Put the keys from a backup into the Keychain.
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
        Command::KeygenOffline { name, output } => {
            check_name(&name)?;
            let public = backup::create_offline_key(&name, &output)?;
            println!("Created key \"{name}\". It exists only in that file.");
            print_public(&name, &public);
            Ok(())
        }
        Command::Public { name } => {
            let key = load_from_keychain(&name)?;
            print_public(&name, &key.verifying_key().to_bytes());
            Ok(())
        }
        Command::Access { name } => access(&name),
        Command::Delete { name, confirm } => {
            if name != confirm {
                return Err("--confirm must repeat the name; nothing was deleted".to_owned());
            }
            keychain::delete(&name)?;
            println!("Deleted key \"{name}\" from the Keychain.");
            Ok(())
        }
        Command::Sign {
            input,
            output,
            keys,
            offline_keys,
            test_key,
            previous,
            first,
        } => sign(input, output, keys, offline_keys, test_key, previous, first),
        Command::Backup { names, output } => backup::write(&names, &output),
        Command::CheckBackup { input } => backup::check(&input),
        Command::ChangePassphrase { input, output } => backup::change_passphrase(&input, &output),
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
    // `store` creates the item so that no program may read it silently, and
    // checks that before it returns.
    keychain::store(name, &key)?;
    println!("Created key \"{name}\" in the macOS Keychain.");
    println!("No program can read it without your confirmation, this one included.");
    print_public(name, &key.verifying_key().to_bytes());
    println!();
    println!("Next: add the entry above to PRODUCTION_CATALOG_KEYS in");
    println!("crates/core/src/catalog/keys.rs and make the offline backup (docs/signing.md).");
    Ok(())
}

/// What is wrong with a key's access list, if anything.
fn access_list_problem(name: &str, access: keychain::SilentAccess) -> Result<(), String> {
    match access {
        keychain::SilentAccess::Nobody => Ok(()),
        keychain::SilentAccess::Applications(count) => Err(format!(
            "key \"{name}\": {count} program(s) can read it WITHOUT asking you. \
             Someone chose \"Always Allow\" in the macOS dialog. Open Keychain Access, \
             find the item \"{} {name}\", open Access Control and remove every program \
             from the list. Then check with: deck16-sign access --name {name}",
            keychain::SERVICE
        )),
        keychain::SilentAccess::Everybody => Err(format!(
            "key \"{name}\": EVERY program can read it without asking. \
             Treat the key as exposed and replace it (docs/signing.md)."
        )),
    }
}

fn access(name: &str) -> Result<(), String> {
    access_list_problem(name, keychain::silent_access(name)?)?;
    if keychain::this_program_reads_silently(name)? {
        return Err(format!(
            "key \"{name}\": the access list is empty, yet this program could read the key \
             without asking. Treat the key as exposed and replace it (docs/signing.md)."
        ));
    }
    println!("Key \"{name}\": no program can read it without asking you. Good.");
    println!("(Access list read back, and a read attempt without dialog was refused by macOS.)");
    Ok(())
}

/// Reads a key for use (macOS asks first), but only a key that no program
/// can read silently, before the dialog and after it.
///
/// A warning is not enough here: "Always Allow" is one click away in that
/// dialog, and a key that is then used anyway stays readable without the
/// maintainer for good. So the caller gets no key, and writes nothing, until
/// the access list is empty again.
pub(crate) fn load_from_keychain(name: &str) -> Result<SigningKey, String> {
    const NOTHING_DONE: &str = "Nothing was signed or written.";

    // Before: do not even ask for a key that is already open.
    let before = keychain::silent_access(name)
        .map_err(|e| format!("cannot check the access list of key \"{name}\": {e}"))?;
    access_list_problem(name, before).map_err(|e| format!("{e}\n{NOTHING_DONE}"))?;

    let key = keychain::load(name)?;

    // After: the answer in the dialog must not have been "Always Allow".
    // The key that was just read is dropped without being used.
    let after = keychain::silent_access(name).map_err(|e| {
        format!("cannot check the access list of key \"{name}\": {e}\n{NOTHING_DONE}")
    })?;
    access_list_problem(name, after).map_err(|e| format!("{e}\n{NOTHING_DONE}"))?;
    Ok(key)
}

fn print_public(name: &str, public: &[u8; 32]) {
    println!("key id:     {}", key_id(public));
    println!("public key: {}", hex(public));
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
    offline_keys: Vec<PathBuf>,
    test_key: Option<PathBuf>,
    previous: Option<PathBuf>,
    first: bool,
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
    if first && catalog.sequence != 1 {
        return Err(format!(
            "--first is only for the very first catalog (sequence 1); this one has sequence {}. \
             Give the last published envelope with --previous.",
            catalog.sequence
        ));
    }
    // A guard against the maintainer's own mistakes, not a security check:
    // only the sequence number of the previous file is read.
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

    let mut signing_keys: Vec<SigningKey> = Vec::new();
    if let Some(path) = &test_key {
        let text =
            fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        signing_keys.push(signing_key_from_hex(&text)?);
    } else {
        for name in &key_names {
            signing_keys.push(load_from_keychain(name)?);
        }
        for path in &offline_keys {
            for (_name, key) in backup::load_keys(path)? {
                signing_keys.push(key);
            }
        }
    }
    if signing_keys.is_empty() {
        return Err("give --key <name>, --offline-key <backup> or --test-key <file>".to_owned());
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_empty_access_list_is_accepted() {
        use keychain::SilentAccess;
        assert!(access_list_problem("k", SilentAccess::Nobody).is_ok());
        let one = access_list_problem("k", SilentAccess::Applications(1)).unwrap_err();
        assert!(
            one.contains("WITHOUT asking") && one.contains("Always Allow"),
            "{one}"
        );
        let all = access_list_problem("k", SilentAccess::Everybody).unwrap_err();
        assert!(all.contains("EVERY program"), "{all}");
    }

    /// Uses a throwaway item in the real login Keychain, so it only runs on
    /// request: `cargo test -p deck16-sign -- --ignored`. The item is one
    /// that trusts its creator, as a key does after "Always Allow". It is
    /// refused before any attempt to read it, so no dialog appears.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "writes a throwaway item to the login Keychain"]
    fn a_key_that_a_program_may_read_silently_is_not_used() {
        let name = format!("selftest-open-{}", std::process::id());
        let key = SigningKey::from_bytes(&[7u8; 32]);
        keychain::store_with_default_access_for_tests(&name, &key).unwrap();
        let result = load_from_keychain(&name);
        keychain::delete(&name).unwrap();
        let error = match result {
            Ok(_) => panic!("an open key must not be handed out"),
            Err(error) => error,
        };
        assert!(error.contains("WITHOUT asking"), "{error}");
        assert!(error.contains("Nothing was signed or written."), "{error}");
    }
}
