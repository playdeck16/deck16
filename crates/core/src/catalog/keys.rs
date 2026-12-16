// SPDX-License-Identifier: GPL-3.0-only

//! The public keys this build trusts for catalog signatures.
//!
//! Two production keys are compiled in so that one can replace the other
//! without locking out existing installations:
//!
//! * key **A** signs every catalog. Its private half lives in the
//!   maintainer's macOS Keychain, readable only after a confirmation in the
//!   macOS dialog, plus an encrypted backup on a stick.
//! * key **B** is the reserve. Its private half has never been in a Keychain
//!   or unencrypted on a disk: it exists only encrypted, as a file on a stick
//!   and as a printed page. It is used only if A is lost or has to be
//!   replaced.
//!
//! Neither private half is ever in this repository or on a build server.
//! `docs/signing.md` describes the procedure.
//!
//! The test key is different: its private half is public
//! (`testdata/keys/TEST-ONLY-catalog-signing.key`) so that tests can sign
//! catalogs. It is only trusted when debug assertions are on. A release build
//! does not contain the test public key at all and therefore cannot accept a
//! catalog signed with it.

use sha2::{Digest, Sha256};

/// A public key allowed to sign catalogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrustedKey {
    /// Name for messages and logs.
    pub name: &'static str,
    /// Raw Ed25519 public key.
    pub public_key: [u8; 32],
}

impl TrustedKey {
    pub fn key_id(&self) -> String {
        key_id(&self.public_key)
    }
}

/// Short identifier of a public key: the first 8 bytes of its SHA-256, in hex.
/// It only selects which key to check a signature with; trust never rests on it.
pub fn key_id(public_key: &[u8; 32]) -> String {
    let digest = Sha256::digest(public_key);
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Production catalog keys.
///
/// Key A signs every catalog and lives in the maintainer's Keychain; key B
/// is the offline reserve. Both were created by the maintainer in person on
/// 2026-12-16, following "Creating the keys" in `docs/signing.md`. Were this
/// list empty, a release build would trust no key and reject every catalog;
/// `deck16-cli version` shows what a build trusts.
///
/// Each entry is printed ready to paste by `deck16-sign keygen` (key A) and
/// `deck16-sign keygen-offline` (key B). Changing one also means changing
/// `PINNED_PRODUCTION_KEY_IDS` in the tests below.
pub const PRODUCTION_CATALOG_KEYS: &[TrustedKey] = &[
    TrustedKey {
        name: "catalog-2026-a",
        public_key: [
            157, 189, 154, 236, 231, 88, 90, 15, 134, 22, 38, 245, 151, 49, 253, 184, 127, 107, 18,
            68, 187, 125, 198, 101, 94, 29, 5, 209, 143, 186, 146, 37,
        ],
    },
    TrustedKey {
        name: "catalog-2026-b",
        public_key: [
            252, 142, 227, 217, 15, 164, 237, 203, 127, 144, 123, 95, 121, 191, 149, 67, 133, 242,
            183, 255, 147, 163, 202, 203, 95, 19, 169, 87, 249, 205, 37, 252,
        ],
    },
];

/// Key id of the public test key. Known to every build so that a release build
/// can say clearly why it refuses a test-signed catalog.
pub const TEST_CATALOG_KEY_ID: &str = "b0c62dec94936a6d";

/// The test key. Present in debug builds only.
#[cfg(debug_assertions)]
pub const TEST_CATALOG_KEY: TrustedKey = TrustedKey {
    name: "TEST-ONLY",
    public_key: [
        216, 22, 162, 32, 114, 195, 72, 16, 50, 108, 69, 26, 106, 47, 224, 43, 1, 140, 239, 223,
        137, 1, 178, 147, 161, 172, 166, 106, 4, 73, 182, 242,
    ],
};

/// Whether this build accepts catalogs signed with the test key.
pub const fn test_key_trusted() -> bool {
    cfg!(debug_assertions)
}

/// All keys this build accepts catalog signatures from.
pub fn trusted_catalog_keys() -> Vec<TrustedKey> {
    #[allow(unused_mut)]
    let mut keys = PRODUCTION_CATALOG_KEYS.to_vec();
    #[cfg(debug_assertions)]
    keys.push(TEST_CATALOG_KEY);
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_id_is_16_hex_digits() {
        let id = key_id(&[7u8; 32]);
        assert_eq!(id.len(), 16);
        assert!(id
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }

    #[test]
    fn production_keys_are_distinct_and_never_the_test_key() {
        for (i, a) in PRODUCTION_CATALOG_KEYS.iter().enumerate() {
            assert_ne!(
                a.key_id(),
                TEST_CATALOG_KEY_ID,
                "{} is the test key",
                a.name
            );
            for b in &PRODUCTION_CATALOG_KEYS[i + 1..] {
                assert_ne!(a.public_key, b.public_key, "duplicate production key");
            }
        }
    }

    /// The key ids of the production keys, written down a second time.
    /// Changing a production key is a deliberate act: whoever does it has to
    /// change this list as well, so a slip of the hand in the key bytes
    /// above fails here instead of locking every installation out.
    /// Filled in step 8 of "Creating the keys" in `docs/signing.md`.
    const PINNED_PRODUCTION_KEY_IDS: &[&str] = &["4d51001c050b0491", "027a8c2e5be1da39"];

    #[test]
    fn production_keys_are_the_pinned_ones() {
        let ids: Vec<String> = PRODUCTION_CATALOG_KEYS.iter().map(|k| k.key_id()).collect();
        assert_eq!(ids, PINNED_PRODUCTION_KEY_IDS);
        assert!(
            ids.is_empty() || ids.len() == 2,
            "there are either no production keys yet or exactly two (A and B)"
        );
        for key in PRODUCTION_CATALOG_KEYS {
            assert!(
                ed25519_dalek::VerifyingKey::from_bytes(&key.public_key).is_ok(),
                "{} is not a valid Ed25519 public key",
                key.name
            );
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn test_key_id_constant_matches_the_test_key() {
        assert_eq!(TEST_CATALOG_KEY.key_id(), TEST_CATALOG_KEY_ID);
        assert!(test_key_trusted());
        assert!(trusted_catalog_keys().contains(&TEST_CATALOG_KEY));
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn release_builds_trust_production_keys_only() {
        assert!(!test_key_trusted());
        assert_eq!(trusted_catalog_keys(), PRODUCTION_CATALOG_KEYS.to_vec());
        assert!(trusted_catalog_keys()
            .iter()
            .all(|k| k.key_id() != TEST_CATALOG_KEY_ID));
    }
}
