// SPDX-License-Identifier: GPL-3.0-only

//! The backup of the signing keys: one file, encrypted with a passphrase, to
//! be kept away from the Mac.
//!
//! Layout (`deck16-key-backup-v1`), all binary values base64:
//!
//! ```json
//! {
//!   "format": "deck16-key-backup-v1",
//!   "kdf": { "name": "scrypt", "log_n": 17, "r": 8, "p": 1, "salt": "..." },
//!   "cipher": { "name": "xchacha20poly1305", "nonce": "..." },
//!   "ciphertext": "..."
//! }
//! ```
//!
//! The encryption key is `scrypt(passphrase, salt)` with the stated parameters
//! (32 bytes). The ciphertext is XChaCha20-Poly1305 over a JSON list of keys,
//! with the format name as associated data. Both are standard algorithms, so
//! the backup can be read without this program if it ever comes to that.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use deck16_core::catalog::envelope::decode_hex_32;
use deck16_core::catalog::{key_id, trusted_catalog_keys};
use ed25519_dalek::SigningKey;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};

use crate::{hex, keychain};

const FORMAT: &str = "deck16-key-backup-v1";
const SCRYPT_LOG_N: u8 = 17;
const SCRYPT_R: u32 = 8;
const SCRYPT_P: u32 = 1;
const MIN_PASSPHRASE_CHARS: usize = 12;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BackupFile {
    format: String,
    kdf: Kdf,
    cipher: Cipher,
    ciphertext: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kdf {
    name: String,
    log_n: u8,
    r: u32,
    p: u32,
    salt: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cipher {
    name: String,
    nonce: String,
}

/// The decrypted content.
#[derive(Serialize, Deserialize)]
struct Contents {
    keys: Vec<StoredKey>,
}

#[derive(Serialize, Deserialize)]
struct StoredKey {
    name: String,
    /// Private seed, hex.
    seed: String,
    /// Public key, hex. Lets a restore detect a damaged seed.
    public_key: String,
    /// Set for a key that was created with `keygen-offline`. Such a key must
    /// never enter a Keychain, so `restore` refuses it. The marker is inside
    /// the encrypted part and cannot be removed without the passphrase.
    #[serde(default, skip_serializing_if = "is_false")]
    offline_only: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl Drop for Contents {
    fn drop(&mut self) {
        for key in &mut self.keys {
            key.seed.zeroize();
        }
    }
}

/// Writes an encrypted backup of keys that are in the Keychain.
/// macOS asks for permission once per key.
pub fn write(names: &[String], output: &Path) -> Result<(), String> {
    refuse_existing(output)?;
    let mut contents = Contents { keys: Vec::new() };
    for name in names {
        let key = crate::load_from_keychain(name)?;
        contents.keys.push(StoredKey::new(name, &key));
    }
    write_contents(&contents, output)
}

/// Creates a key that exists only in an encrypted backup file and never in
/// the Keychain. Returns its public half.
pub fn create_offline_key(name: &str, output: &Path) -> Result<[u8; 32], String> {
    refuse_existing(output)?;
    let key = SigningKey::generate(&mut OsRng);
    let public = key.verifying_key().to_bytes();
    let mut stored = StoredKey::new(name, &key);
    stored.offline_only = true;
    let contents = Contents { keys: vec![stored] };
    write_contents(&contents, output)?;
    Ok(public)
}

/// Decrypts a backup in memory and returns its keys for signing.
/// Nothing is written anywhere.
pub fn load_keys(input: &Path) -> Result<Vec<(String, SigningKey)>, String> {
    let contents = read_and_decrypt(input)?;
    contents
        .keys
        .iter()
        .map(|stored| Ok((stored.name.clone(), stored.signing_key()?)))
        .collect()
}

fn refuse_existing(output: &Path) -> Result<(), String> {
    if output.exists() {
        return Err(format!(
            "{} already exists; choose another file name",
            output.display()
        ));
    }
    Ok(())
}

/// Asks twice for a passphrase that is about to protect a file.
fn ask_new_passphrase(first: &str, second: &str) -> Result<Zeroizing<String>, String> {
    let passphrase = Zeroizing::new(
        rpassword::prompt_password(first)
            .map_err(|e| format!("cannot read the passphrase: {e}"))?,
    );
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(format!(
            "the passphrase needs at least {MIN_PASSPHRASE_CHARS} characters"
        ));
    }
    let again = Zeroizing::new(
        rpassword::prompt_password(second)
            .map_err(|e| format!("cannot read the passphrase: {e}"))?,
    );
    if *passphrase != *again {
        return Err("the two passphrases differ; nothing was written".to_owned());
    }
    Ok(passphrase)
}

fn write_contents(contents: &Contents, output: &Path) -> Result<(), String> {
    let passphrase = ask_new_passphrase("Passphrase for the backup: ", "Repeat the passphrase: ")?;
    let file = encrypt(contents, &passphrase)?;
    write_file(&file, contents.keys.len(), output)?;
    println!(
        "Check it with: deck16-sign check-backup --in {}",
        output.display()
    );
    println!("Keep it away from this Mac, on a stick. Whoever gets the file still needs");
    println!("the passphrase, so the passphrase is never kept with it. Without the backup");
    println!("a lost Mac means the keys are gone for good.");
    Ok(())
}

/// Writes a new file and never replaces one, even one that appeared meanwhile.
fn write_file(file: &BackupFile, keys: usize, output: &Path) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(&file).expect("backup serialises");
    text.push('\n');
    // Never replace an existing file, even one that appeared meanwhile.
    let mut handle = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
    std::io::Write::write_all(&mut handle, text.as_bytes())
        .map_err(|e| format!("cannot write {}: {e}", output.display()))?;

    println!("Wrote {} with {keys} key(s).", output.display());
    Ok(())
}

/// Writes the keys of one backup into a new file under a new passphrase.
/// The old file stays as it is; the private keys exist only in memory.
pub fn change_passphrase(input: &Path, output: &Path) -> Result<(), String> {
    refuse_existing(output)?;
    let file = read_file(input)?;
    let current = Zeroizing::new(
        rpassword::prompt_password("Current passphrase of the backup: ")
            .map_err(|e| format!("cannot read the passphrase: {e}"))?,
    );
    // Wrong passphrase: stop before asking for a new one.
    let contents = decrypt(&file, &current)?;
    let new = ask_new_passphrase("New passphrase: ", "Repeat the new passphrase: ")?;
    if *new == *current {
        return Err("the new passphrase is the old one; nothing was written".to_owned());
    }
    let new_file = encrypt(&contents, &new)?;
    write_file(&new_file, contents.keys.len(), output)?;
    println!(
        "Check it with: deck16-sign check-backup --in {}",
        output.display()
    );
    println!(
        "{} is untouched. Every copy of it, a printed page included, still opens",
        input.display()
    );
    println!("with the old passphrase: destroy those copies once the new file is checked,");
    println!("and print a new page if there was one. Deleting a file on a stick does not");
    println!("wipe it, so the old passphrase keeps mattering for that stick.");
    Ok(())
}

pub fn check(input: &Path) -> Result<(), String> {
    let contents = read_and_decrypt(input)?;
    let trusted = trusted_catalog_keys();
    println!(
        "The backup decrypts and contains {} key(s):",
        contents.keys.len()
    );
    for stored in &contents.keys {
        let key = stored.signing_key()?;
        let public = key.verifying_key().to_bytes();
        let known = trusted.iter().any(|k| k.public_key == public);
        println!(
            "  {}{}  key id {}  {}",
            stored.name,
            if stored.offline_only {
                " (offline key, never restored to a Keychain)"
            } else {
                ""
            },
            key_id(&public),
            if known {
                "trusted by this build"
            } else {
                "NOT in this build's list of trusted keys"
            }
        );
    }
    Ok(())
}

pub fn restore(input: &Path) -> Result<(), String> {
    let contents = read_and_decrypt(input)?;
    refuse_offline_keys(&contents)?;
    for stored in &contents.keys {
        let key = stored.signing_key()?;
        if keychain::exists(&stored.name)? {
            println!("  {}  already in the Keychain, left untouched", stored.name);
            continue;
        }
        keychain::store(&stored.name, &key)?;
        println!("  {}  restored", stored.name);
    }
    Ok(())
}

/// A key made to stay offline is not put into a Keychain, and neither is
/// anything else from the same file.
fn refuse_offline_keys(contents: &Contents) -> Result<(), String> {
    match contents.keys.iter().find(|stored| stored.offline_only) {
        None => Ok(()),
        Some(stored) => Err(format!(
            "key \"{}\" is an offline key and must never be in a Keychain; nothing was restored. \
             Sign with it straight from the file: deck16-sign sign --offline-key <file> ...",
            stored.name
        )),
    }
}

impl StoredKey {
    fn new(name: &str, key: &SigningKey) -> Self {
        StoredKey {
            name: name.to_owned(),
            seed: hex(&key.to_bytes()),
            public_key: hex(&key.verifying_key().to_bytes()),
            offline_only: false,
        }
    }

    /// The private key, after checking that it matches the stored public key.
    fn signing_key(&self) -> Result<SigningKey, String> {
        let mut seed = decode_hex_32(&self.seed)
            .ok_or_else(|| format!("key \"{}\" in the backup is damaged", self.name))?;
        let key = SigningKey::from_bytes(&seed);
        seed.zeroize();
        if hex(&key.verifying_key().to_bytes()) != self.public_key {
            return Err(format!(
                "key \"{}\" in the backup does not match its public key",
                self.name
            ));
        }
        Ok(key)
    }
}

fn read_file(input: &Path) -> Result<BackupFile, String> {
    let bytes = fs::read(input).map_err(|e| format!("cannot read {}: {e}", input.display()))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| format!("{} is not a Deck16 key backup: {e}", input.display()))
}

fn read_and_decrypt(input: &Path) -> Result<Contents, String> {
    let file = read_file(input)?;
    let mut passphrase = rpassword::prompt_password("Passphrase of the backup: ")
        .map_err(|e| format!("cannot read the passphrase: {e}"))?;
    let contents = decrypt(&file, &passphrase);
    passphrase.zeroize();
    contents
}

fn derive_key(
    passphrase: &str,
    salt: &[u8],
    log_n: u8,
    r: u32,
    p: u32,
) -> Result<[u8; 32], String> {
    let params = scrypt::Params::new(log_n, r, p, 32)
        .map_err(|e| format!("invalid scrypt parameters: {e}"))?;
    let mut key = [0u8; 32];
    scrypt::scrypt(passphrase.as_bytes(), salt, &params, &mut key)
        .map_err(|e| format!("key derivation failed: {e}"))?;
    Ok(key)
}

fn encrypt(contents: &Contents, passphrase: &str) -> Result<BackupFile, String> {
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);

    let mut key = derive_key(passphrase, &salt, SCRYPT_LOG_N, SCRYPT_R, SCRYPT_P)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    key.zeroize();
    let mut plaintext = serde_json::to_vec(contents).expect("contents serialise");
    let ciphertext = cipher.encrypt(
        XNonce::from_slice(&nonce),
        Payload {
            msg: &plaintext,
            aad: FORMAT.as_bytes(),
        },
    );
    plaintext.zeroize();
    let ciphertext = ciphertext.map_err(|_| "encryption failed".to_owned())?;

    Ok(BackupFile {
        format: FORMAT.to_owned(),
        kdf: Kdf {
            name: "scrypt".to_owned(),
            log_n: SCRYPT_LOG_N,
            r: SCRYPT_R,
            p: SCRYPT_P,
            salt: BASE64.encode(salt),
        },
        cipher: Cipher {
            name: "xchacha20poly1305".to_owned(),
            nonce: BASE64.encode(nonce),
        },
        ciphertext: BASE64.encode(ciphertext),
    })
}

fn decrypt(file: &BackupFile, passphrase: &str) -> Result<Contents, String> {
    if file.format != FORMAT {
        return Err(format!("unknown backup format \"{}\"", file.format));
    }
    if file.kdf.name != "scrypt" || file.cipher.name != "xchacha20poly1305" {
        return Err("the backup uses algorithms this version does not know".to_owned());
    }
    // Bounds keep a manipulated file from demanding absurd amounts of memory.
    if !(10..=20).contains(&file.kdf.log_n) || file.kdf.r != 8 || !(1..=4).contains(&file.kdf.p) {
        return Err("the backup has implausible key derivation parameters".to_owned());
    }
    let damaged = || "the backup file is damaged".to_owned();
    let salt = BASE64.decode(&file.kdf.salt).map_err(|_| damaged())?;
    let nonce = BASE64.decode(&file.cipher.nonce).map_err(|_| damaged())?;
    let ciphertext = BASE64.decode(&file.ciphertext).map_err(|_| damaged())?;
    if nonce.len() != 24 || salt.len() < 8 {
        return Err(damaged());
    }

    let mut key = derive_key(passphrase, &salt, file.kdf.log_n, file.kdf.r, file.kdf.p)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    key.zeroize();
    let mut plaintext = cipher
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: FORMAT.as_bytes(),
            },
        )
        .map_err(|_| "wrong passphrase, or the backup file is damaged".to_owned())?;
    let contents = serde_json::from_slice(&plaintext).map_err(|_| damaged());
    plaintext.zeroize();
    contents
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Contents {
        let key = SigningKey::from_bytes(&[9u8; 32]);
        Contents {
            keys: vec![StoredKey {
                name: "sample".to_owned(),
                seed: hex(&key.to_bytes()),
                public_key: hex(&key.verifying_key().to_bytes()),
                offline_only: false,
            }],
        }
    }

    #[test]
    fn a_backup_round_trips_with_the_right_passphrase_only() {
        let file = encrypt(&sample(), "correct horse battery").unwrap();
        let text = serde_json::to_string(&file).unwrap();
        assert!(
            !text.contains(&sample().keys[0].seed),
            "the seed must not appear in clear"
        );

        let file: BackupFile = serde_json::from_str(&text).unwrap();
        let contents = decrypt(&file, "correct horse battery").unwrap();
        assert_eq!(contents.keys.len(), 1);
        assert_eq!(contents.keys[0].name, "sample");
        assert_eq!(
            contents.keys[0].signing_key().unwrap().to_bytes(),
            [9u8; 32]
        );

        assert!(decrypt(&file, "wrong passphrase!").is_err());
    }

    #[test]
    fn a_changed_backup_is_rejected() {
        let mut file = encrypt(&sample(), "correct horse battery").unwrap();
        let mut ciphertext = BASE64.decode(&file.ciphertext).unwrap();
        ciphertext[5] ^= 1;
        file.ciphertext = BASE64.encode(ciphertext);
        assert!(decrypt(&file, "correct horse battery").is_err());

        let mut file = encrypt(&sample(), "correct horse battery").unwrap();
        file.kdf.log_n = 40;
        assert!(decrypt(&file, "correct horse battery").is_err());
    }

    #[test]
    fn a_seed_that_does_not_match_its_public_key_is_rejected() {
        let mut contents = sample();
        contents.keys[0].seed = hex(&[8u8; 32]);
        assert!(contents.keys[0].signing_key().is_err());
    }

    #[test]
    fn an_offline_key_keeps_its_marker_and_is_not_restored() {
        let mut contents = sample();
        contents.keys[0].offline_only = true;
        let file = encrypt(&contents, "correct horse battery").unwrap();
        let read = decrypt(&file, "correct horse battery").unwrap();
        assert!(read.keys[0].offline_only);
        let error = refuse_offline_keys(&read).unwrap_err();
        assert!(error.contains("offline key"), "{error}");

        // The marker survives a change of passphrase.
        let moved = encrypt(&read, "a different passphrase").unwrap();
        assert!(decrypt(&moved, "correct horse battery").is_err());
        let read = decrypt(&moved, "a different passphrase").unwrap();
        assert!(read.keys[0].offline_only);
        assert_eq!(read.keys[0].signing_key().unwrap().to_bytes(), [9u8; 32]);

        // An ordinary backup has no marker and may be restored.
        let file = encrypt(&sample(), "correct horse battery").unwrap();
        let read = decrypt(&file, "correct horse battery").unwrap();
        assert!(!read.keys[0].offline_only);
        assert!(refuse_offline_keys(&read).is_ok());
    }
}
