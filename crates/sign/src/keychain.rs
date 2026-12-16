//! Storing signing keys in the macOS login Keychain.
//!
//! Each key is a "generic password" item with the service name below and the
//! key name as account. The secret is the 32-byte Ed25519 seed. macOS asks the
//! logged-in user for permission whenever a program other than the one that
//! created the item wants to read it, and a rebuilt `deck16-sign` counts as
//! another program. Signing therefore always needs the maintainer in person.

use ed25519_dalek::SigningKey;

/// Keychain service name shared by all Deck16 signing keys.
pub const SERVICE: &str = "Deck16 catalog signing key";

#[cfg(target_os = "macos")]
mod imp {
    use super::SERVICE;
    use ed25519_dalek::SigningKey;
    use security_framework::passwords::{get_generic_password, set_generic_password};
    use zeroize::Zeroize;

    /// `errSecItemNotFound`
    const NOT_FOUND: i32 = -25300;

    pub fn exists(name: &str) -> Result<bool, String> {
        match get_generic_password(SERVICE, name) {
            Ok(mut secret) => {
                secret.zeroize();
                Ok(true)
            }
            Err(e) if e.code() == NOT_FOUND => Ok(false),
            Err(e) => Err(format!("cannot query the Keychain: {e}")),
        }
    }

    pub fn store(name: &str, key: &SigningKey) -> Result<(), String> {
        let mut seed = key.to_bytes();
        let result = set_generic_password(SERVICE, name, &seed)
            .map_err(|e| format!("cannot store the key in the Keychain: {e}"));
        seed.zeroize();
        result
    }

    pub fn load(name: &str) -> Result<SigningKey, String> {
        let mut secret = get_generic_password(SERVICE, name).map_err(|e| {
            if e.code() == NOT_FOUND {
                format!("there is no key named \"{name}\" in the Keychain")
            } else {
                format!("cannot read key \"{name}\" from the Keychain: {e}")
            }
        })?;
        let seed: Result<[u8; 32], _> = secret.as_slice().try_into();
        let key = seed
            .map(|mut seed| {
                let key = SigningKey::from_bytes(&seed);
                seed.zeroize();
                key
            })
            .map_err(|_| format!("the Keychain item \"{name}\" is not a Deck16 signing key"));
        secret.zeroize();
        key
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use ed25519_dalek::SigningKey;

    const MESSAGE: &str =
        "signing keys live in the macOS Keychain; this command only works on the maintainer's Mac";

    pub fn exists(_name: &str) -> Result<bool, String> {
        Err(MESSAGE.to_owned())
    }
    pub fn store(_name: &str, _key: &SigningKey) -> Result<(), String> {
        Err(MESSAGE.to_owned())
    }
    pub fn load(_name: &str) -> Result<SigningKey, String> {
        Err(MESSAGE.to_owned())
    }
}

pub fn exists(name: &str) -> Result<bool, String> {
    imp::exists(name)
}

pub fn store(name: &str, key: &SigningKey) -> Result<(), String> {
    imp::store(name, key)
}

pub fn load(name: &str) -> Result<SigningKey, String> {
    imp::load(name)
}
