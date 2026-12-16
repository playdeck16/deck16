//! The public keys this build trusts for catalog signatures.
//!
//! Two production keys are compiled in so that one can replace the other
//! without locking out existing installations. Their private halves exist only
//! in the maintainer's macOS Keychain and an offline backup; they are never in
//! this repository and never on a build server.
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
/// Two keys, created on the maintainer's Mac with `deck16-sign keygen`. The
/// private halves exist only in that Mac's Keychain and in one encrypted
/// offline backup (see `docs/signing.md`). Every catalog is signed with both;
/// one valid signature is enough, so that either key can be replaced.
pub const PRODUCTION_CATALOG_KEYS: &[TrustedKey] = &[
    TrustedKey {
        name: "catalog-2026-a",
        public_key: [
            19, 81, 200, 67, 162, 66, 163, 8, 191, 43, 93, 198, 90, 108, 96, 73, 237, 210, 243,
            120, 110, 35, 235, 66, 47, 136, 180, 114, 202, 114, 211, 134,
        ],
    },
    TrustedKey {
        name: "catalog-2026-b",
        public_key: [
            246, 199, 81, 64, 138, 173, 41, 71, 113, 28, 1, 158, 94, 1, 151, 240, 100, 211, 134,
            243, 166, 116, 124, 37, 33, 88, 111, 201, 54, 71, 126, 163,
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

    #[test]
    fn there_are_two_usable_production_keys() {
        let ids: Vec<String> = PRODUCTION_CATALOG_KEYS.iter().map(|k| k.key_id()).collect();
        // Changing a production key is a deliberate act; this pins the two
        // that exist so that an accidental edit fails here.
        assert_eq!(ids, ["3f147e1cea147c63", "9f6a63714fe81e03"]);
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
