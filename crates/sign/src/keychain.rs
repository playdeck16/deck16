// SPDX-License-Identifier: GPL-3.0-only

//! Storing signing keys in the macOS login Keychain.
//!
//! Each key is a "generic password" item with the service name below and the
//! key name as account. The secret is the 32-byte Ed25519 seed.
//!
//! # Nobody reads a key silently
//!
//! By default macOS lets the program that created a Keychain item read it
//! again without asking. For a signing key that is wrong: the binary that ran
//! `keygen` could then sign anything, at any time, started by anyone.
//!
//! Items are therefore created with an access list that trusts **no**
//! application, not even this one. Every read, by any program, makes macOS
//! show its password dialog, so a signature always needs the maintainer in
//! front of the Mac.
//!
//! This is checked, not assumed. After creating an item this module
//!
//! 1. reads the access list back and refuses to keep the item if any
//!    application is trusted, and
//! 2. tries to read the secret with dialogs switched off. macOS must refuse
//!    (it answers "authorization failed" because it may not ask). If the
//!    read succeeds, this program can read the key silently and the item is
//!    removed again.
//!
//! `deck16-sign access` runs the same two checks on an existing key.
//!
//! In that dialog the maintainer chooses "Allow", never "Always Allow":
//! "Always Allow" would put the program on the trusted list. `access` shows
//! the current state of a key and reports exactly that, and the tool
//! refuses to use a key in that state (`load_from_keychain` in `main.rs`).

use ed25519_dalek::SigningKey;

/// Keychain service name shared by all Deck16 signing keys.
pub const SERVICE: &str = "Deck16 catalog signing key";

/// Who may read a key's private half without the user being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SilentAccess {
    /// No program. Every read shows the macOS dialog.
    Nobody,
    /// This many programs are on the item's trusted list.
    Applications(usize),
    /// The item has no restriction at all.
    Everybody,
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{SilentAccess, SERVICE};
    use core_foundation::array::{CFArray, CFArrayRef};
    use core_foundation::base::{CFType, CFTypeRef, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::data::CFData;
    use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
    use core_foundation::string::{CFString, CFStringRef};
    use ed25519_dalek::SigningKey;
    use std::os::raw::c_void;
    use std::ptr;
    use std::sync::Mutex;

    /// "Dialogs allowed" is one switch for the whole process. Whoever turns
    /// it off holds this lock until it is on again; otherwise two threads
    /// could interleave and one of them would read with dialogs on.
    static DIALOG_SWITCH: Mutex<()> = Mutex::new(());
    use zeroize::Zeroize;

    type OSStatus = i32;
    type SecAccessRef = *mut c_void;
    type SecACLRef = *mut c_void;
    type SecKeychainItemRef = *mut c_void;

    const ERR_SEC_ITEM_NOT_FOUND: OSStatus = -25300;
    const ERR_SEC_DUPLICATE_ITEM: OSStatus = -25299;
    const ERR_SEC_INTERACTION_NOT_ALLOWED: OSStatus = -25308;
    const ERR_SEC_INTERACTION_REQUIRED: OSStatus = -25315;
    /// What macOS 26 answers when it would have to ask and may not.
    const ERR_SEC_AUTH_FAILED: OSStatus = -25293;

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        static kSecClass: CFStringRef;
        static kSecClassGenericPassword: CFStringRef;
        static kSecAttrService: CFStringRef;
        static kSecAttrAccount: CFStringRef;
        static kSecAttrLabel: CFStringRef;
        static kSecAttrAccess: CFStringRef;
        static kSecValueData: CFStringRef;
        static kSecReturnData: CFStringRef;
        static kSecReturnRef: CFStringRef;
        static kSecReturnAttributes: CFStringRef;
        static kSecMatchLimit: CFStringRef;
        static kSecMatchLimitOne: CFStringRef;
        static kSecACLAuthorizationDecrypt: CFStringRef;
        static kSecACLAuthorizationAny: CFStringRef;

        fn SecAccessCreate(
            descriptor: CFStringRef,
            trusted_list: CFArrayRef,
            access: *mut SecAccessRef,
        ) -> OSStatus;
        fn SecItemAdd(attributes: CFDictionaryRef, result: *mut CFTypeRef) -> OSStatus;
        fn SecItemCopyMatching(query: CFDictionaryRef, result: *mut CFTypeRef) -> OSStatus;
        fn SecItemDelete(query: CFDictionaryRef) -> OSStatus;
        fn SecKeychainItemCopyAccess(
            item: SecKeychainItemRef,
            access: *mut SecAccessRef,
        ) -> OSStatus;
        fn SecAccessCopyACLList(access: SecAccessRef, acl_list: *mut CFArrayRef) -> OSStatus;
        fn SecACLCopyAuthorizations(acl: SecACLRef) -> CFArrayRef;
        fn SecACLCopyContents(
            acl: SecACLRef,
            application_list: *mut CFArrayRef,
            description: *mut CFStringRef,
            prompt_selector: *mut u16,
        ) -> OSStatus;
        fn SecCopyErrorMessageString(status: OSStatus, reserved: *mut c_void) -> CFStringRef;
        fn SecKeychainSetUserInteractionAllowed(state: u8) -> OSStatus;
    }

    fn describe(status: OSStatus) -> String {
        // SAFETY: returns NULL or a string we own.
        let message = unsafe { SecCopyErrorMessageString(status, ptr::null_mut()) };
        if message.is_null() {
            format!("Keychain error {status}")
        } else {
            // SAFETY: non-NULL and owned by us (create rule).
            let text = unsafe { CFString::wrap_under_create_rule(message) };
            format!("{text} (Keychain error {status})")
        }
    }

    /// A constant of the Security framework as a dictionary key or value.
    fn constant(value: CFStringRef) -> CFType {
        // SAFETY: the framework's constants are valid for the life of the process.
        unsafe { CFString::wrap_under_get_rule(value) }.as_CFType()
    }

    /// The part of a query that selects the item of one key.
    fn item_query(name: &str) -> Vec<(CFType, CFType)> {
        // SAFETY (all three): reading the address of framework constants.
        unsafe {
            vec![
                (constant(kSecClass), constant(kSecClassGenericPassword)),
                (
                    constant(kSecAttrService),
                    CFString::new(SERVICE).as_CFType(),
                ),
                (constant(kSecAttrAccount), CFString::new(name).as_CFType()),
            ]
        }
    }

    fn dictionary(pairs: &[(CFType, CFType)]) -> CFDictionary<CFType, CFType> {
        CFDictionary::from_CFType_pairs(pairs)
    }

    /// Looks the item up without asking for its secret, so macOS shows no dialog.
    pub fn exists(name: &str) -> Result<bool, String> {
        let mut pairs = item_query(name);
        // SAFETY: framework constants.
        unsafe {
            pairs.push((constant(kSecMatchLimit), constant(kSecMatchLimitOne)));
            pairs.push((
                constant(kSecReturnAttributes),
                CFBoolean::true_value().as_CFType(),
            ));
        }
        let query = dictionary(&pairs);
        let mut result: CFTypeRef = ptr::null();
        // SAFETY: valid dictionary; `result` receives an object we own.
        let status = unsafe { SecItemCopyMatching(query.as_concrete_TypeRef(), &mut result) };
        if !result.is_null() {
            // SAFETY: owned by us (create rule); released here.
            drop(unsafe { CFType::wrap_under_create_rule(result) });
        }
        match status {
            0 => Ok(true),
            ERR_SEC_ITEM_NOT_FOUND => Ok(false),
            other => Err(format!("cannot query the Keychain: {}", describe(other))),
        }
    }

    /// Adds the item. With `trust_nobody` no application may read it
    /// without the user being asked; without it the item gets what macOS
    /// does by default, which trusts the creating program. The default
    /// exists only so that the self-test can show that the checks tell the
    /// two apart.
    fn add_item(name: &str, key: &SigningKey, trust_nobody: bool) -> Result<(), String> {
        let label = format!("{SERVICE} {name}");

        // An empty trusted list means nobody; NULL means "this program".
        let nobody: CFArray<CFType> = CFArray::from_CFTypes(&[]);
        let trusted: CFArrayRef = if trust_nobody {
            nobody.as_concrete_TypeRef()
        } else {
            ptr::null()
        };
        let mut access: SecAccessRef = ptr::null_mut();
        // SAFETY: valid string, and a valid array or NULL; `access` receives
        // an object we own.
        let status = unsafe {
            SecAccessCreate(
                CFString::new(&label).as_concrete_TypeRef(),
                trusted,
                &mut access,
            )
        };
        if status != 0 || access.is_null() {
            return Err(format!(
                "cannot prepare the access list for the key: {}",
                describe(status)
            ));
        }
        // SAFETY: non-NULL and owned by us.
        let access = unsafe { CFType::wrap_under_create_rule(access as CFTypeRef) };

        let mut seed = key.to_bytes();
        let secret = CFData::from_buffer(&seed);
        seed.zeroize();

        let mut pairs = item_query(name);
        // SAFETY: framework constants.
        unsafe {
            pairs.push((constant(kSecAttrLabel), CFString::new(&label).as_CFType()));
            pairs.push((constant(kSecValueData), secret.as_CFType()));
            pairs.push((constant(kSecAttrAccess), access));
        }
        let attributes = dictionary(&pairs);
        // SAFETY: valid dictionary; no result requested.
        let status = unsafe { SecItemAdd(attributes.as_concrete_TypeRef(), ptr::null_mut()) };
        match status {
            0 => Ok(()),
            ERR_SEC_DUPLICATE_ITEM => Err(format!(
                "a key named \"{name}\" already exists in the Keychain"
            )),
            other => Err(format!(
                "cannot store the key in the Keychain: {}",
                describe(other)
            )),
        }
    }

    /// For the self-test only: an item as macOS creates it by default.
    #[cfg(test)]
    pub fn store_with_default_access(name: &str, key: &SigningKey) -> Result<(), String> {
        add_item(name, key, false)
    }

    pub fn store(name: &str, key: &SigningKey) -> Result<(), String> {
        let label = format!("{SERVICE} {name}");
        add_item(name, key, true)?;

        // Trust nothing we have not seen: read the access list back, then
        // try to get at the secret without the user.
        let problem = match silent_access(name) {
            Ok(SilentAccess::Nobody) => match this_program_reads_silently(name) {
                Ok(false) => return Ok(()),
                Ok(true) => "this program can read the new key without asking".to_owned(),
                Err(e) => {
                    format!("cannot confirm that reading the new key needs your consent ({e})")
                }
            },
            Ok(other) => format!("macOS did not apply the empty access list ({other:?})"),
            Err(e) => format!("cannot confirm the access list of the new key ({e})"),
        };
        match delete(name) {
            Ok(()) => Err(format!("{problem}; the key was removed again")),
            Err(e) => Err(format!(
                "{problem}, and the key could NOT be removed again ({e}); \
                 delete the item \"{label}\" in Keychain Access by hand"
            )),
        }
    }

    /// Tries to read the secret with dialogs switched off. Returns `false`
    /// if macOS refuses because it would have to ask, which is the goal.
    pub fn this_program_reads_silently(name: &str) -> Result<bool, String> {
        let mut pairs = item_query(name);
        // SAFETY: framework constants.
        unsafe {
            pairs.push((constant(kSecMatchLimit), constant(kSecMatchLimitOne)));
            pairs.push((
                constant(kSecReturnData),
                CFBoolean::true_value().as_CFType(),
            ));
        }
        let query = dictionary(&pairs);
        let mut result: CFTypeRef = ptr::null();

        let _switch = DIALOG_SWITCH
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // SAFETY: plain calls; the setting is per process, guarded by the
        // lock above, and switched back on directly after the one query.
        let status = unsafe {
            let off = SecKeychainSetUserInteractionAllowed(0);
            if off != 0 {
                return Err(format!("cannot switch off dialogs: {}", describe(off)));
            }
            let status = SecItemCopyMatching(query.as_concrete_TypeRef(), &mut result);
            SecKeychainSetUserInteractionAllowed(1);
            status
        };
        if !result.is_null() {
            // SAFETY: owned by us. The secret is released unread.
            drop(unsafe { CFType::wrap_under_create_rule(result) });
        }
        match status {
            0 => Ok(true),
            ERR_SEC_INTERACTION_NOT_ALLOWED
            | ERR_SEC_INTERACTION_REQUIRED
            | ERR_SEC_AUTH_FAILED => Ok(false),
            ERR_SEC_ITEM_NOT_FOUND => {
                Err(format!("there is no key named \"{name}\" in the Keychain"))
            }
            other => Err(describe(other)),
        }
    }

    /// Reads the private key. macOS asks the user every time.
    pub fn load(name: &str) -> Result<SigningKey, String> {
        let mut pairs = item_query(name);
        // SAFETY: framework constants.
        unsafe {
            pairs.push((constant(kSecMatchLimit), constant(kSecMatchLimitOne)));
            pairs.push((
                constant(kSecReturnData),
                CFBoolean::true_value().as_CFType(),
            ));
        }
        let query = dictionary(&pairs);
        let mut result: CFTypeRef = ptr::null();
        // SAFETY: valid dictionary; `result` receives an object we own.
        let status = unsafe { SecItemCopyMatching(query.as_concrete_TypeRef(), &mut result) };
        if status == ERR_SEC_ITEM_NOT_FOUND {
            return Err(format!("there is no key named \"{name}\" in the Keychain"));
        }
        if status != 0 || result.is_null() {
            return Err(format!(
                "cannot read key \"{name}\" from the Keychain: {}",
                describe(status)
            ));
        }
        // SAFETY: with kSecReturnData the result is a CFData we own.
        let secret = unsafe { CFData::wrap_under_create_rule(result as _) };
        let seed: Result<[u8; 32], _> = secret.bytes().try_into();
        seed.map(|mut seed| {
            let key = SigningKey::from_bytes(&seed);
            seed.zeroize();
            key
        })
        .map_err(|_| format!("the Keychain item \"{name}\" is not a Deck16 signing key"))
    }

    pub fn delete(name: &str) -> Result<(), String> {
        let query = dictionary(&item_query(name));
        // SAFETY: valid dictionary.
        match unsafe { SecItemDelete(query.as_concrete_TypeRef()) } {
            0 => Ok(()),
            ERR_SEC_ITEM_NOT_FOUND => {
                Err(format!("there is no key named \"{name}\" in the Keychain"))
            }
            other => Err(format!("cannot delete key \"{name}\": {}", describe(other))),
        }
    }

    /// Reads the item's access list. Does not touch the secret, so macOS shows
    /// no dialog.
    pub fn silent_access(name: &str) -> Result<SilentAccess, String> {
        let mut pairs = item_query(name);
        // SAFETY: framework constants.
        unsafe {
            pairs.push((constant(kSecMatchLimit), constant(kSecMatchLimitOne)));
            pairs.push((constant(kSecReturnRef), CFBoolean::true_value().as_CFType()));
        }
        let query = dictionary(&pairs);
        let mut item: CFTypeRef = ptr::null();
        // SAFETY: valid dictionary; `item` receives an object we own.
        let status = unsafe { SecItemCopyMatching(query.as_concrete_TypeRef(), &mut item) };
        if status == ERR_SEC_ITEM_NOT_FOUND {
            return Err(format!("there is no key named \"{name}\" in the Keychain"));
        }
        if status != 0 || item.is_null() {
            return Err(format!("cannot find key \"{name}\": {}", describe(status)));
        }
        // SAFETY: with kSecReturnRef the result is a keychain item we own.
        let item = unsafe { CFType::wrap_under_create_rule(item) };

        let mut access: SecAccessRef = ptr::null_mut();
        // SAFETY: valid item; `access` receives an object we own.
        let status = unsafe {
            SecKeychainItemCopyAccess(item.as_CFTypeRef() as SecKeychainItemRef, &mut access)
        };
        if status != 0 || access.is_null() {
            return Err(format!(
                "cannot read the access list of key \"{name}\": {}",
                describe(status)
            ));
        }
        // SAFETY: non-NULL and owned by us.
        let access = unsafe { CFType::wrap_under_create_rule(access as CFTypeRef) };

        let mut entries: CFArrayRef = ptr::null();
        // SAFETY: valid access object; `entries` receives an array we own.
        let status =
            unsafe { SecAccessCopyACLList(access.as_CFTypeRef() as SecAccessRef, &mut entries) };
        if status != 0 || entries.is_null() {
            return Err(format!(
                "cannot read the access list of key \"{name}\": {}",
                describe(status)
            ));
        }
        // SAFETY: non-NULL and owned by us.
        let entries: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(entries) };
        // SAFETY: framework constants.
        let (decrypt, any) = unsafe {
            (
                constant(kSecACLAuthorizationDecrypt),
                constant(kSecACLAuthorizationAny),
            )
        };

        let mut trusted = 0usize;
        for entry in entries.iter() {
            // Only the entries that govern reading the secret matter.
            // SAFETY: `entry` is an ACL object; the result is NULL or an
            // array we own.
            let rights = unsafe { SecACLCopyAuthorizations(entry.as_CFTypeRef() as SecACLRef) };
            if rights.is_null() {
                continue;
            }
            // SAFETY: non-NULL and owned by us.
            let rights: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(rights) };
            if !rights
                .iter()
                .any(|right| *right == decrypt || *right == any)
            {
                continue;
            }

            let mut applications: CFArrayRef = ptr::null();
            let mut description: CFStringRef = ptr::null();
            let mut prompt: u16 = 0;
            // SAFETY: `entry` is an ACL object from the array above; the two
            // out-objects are NULL or owned by us.
            let status = unsafe {
                SecACLCopyContents(
                    entry.as_CFTypeRef() as SecACLRef,
                    &mut applications,
                    &mut description,
                    &mut prompt,
                )
            };
            if !description.is_null() {
                // SAFETY: owned by us; released here.
                drop(unsafe { CFString::wrap_under_create_rule(description) });
            }
            if status != 0 {
                return Err(format!(
                    "cannot read an access list entry of key \"{name}\": {}",
                    describe(status)
                ));
            }
            if applications.is_null() {
                // A missing list means "any application, without asking".
                return Ok(SilentAccess::Everybody);
            }
            // SAFETY: non-NULL and owned by us.
            let applications: CFArray<CFType> =
                unsafe { CFArray::wrap_under_create_rule(applications) };
            trusted += applications.len() as usize;
        }
        Ok(if trusted == 0 {
            SilentAccess::Nobody
        } else {
            SilentAccess::Applications(trusted)
        })
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::SilentAccess;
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
    pub fn delete(_name: &str) -> Result<(), String> {
        Err(MESSAGE.to_owned())
    }
    pub fn silent_access(_name: &str) -> Result<SilentAccess, String> {
        Err(MESSAGE.to_owned())
    }
    pub fn this_program_reads_silently(_name: &str) -> Result<bool, String> {
        Err(MESSAGE.to_owned())
    }
}

/// Whether a key of this name exists. Never shows a dialog.
pub fn exists(name: &str) -> Result<bool, String> {
    imp::exists(name)
}

/// Stores a key so that no program can read it without the user being asked,
/// and confirms that by reading the access list back.
pub fn store(name: &str, key: &SigningKey) -> Result<(), String> {
    imp::store(name, key)
}

/// Reads a key. macOS asks the user for permission.
pub fn load(name: &str) -> Result<SigningKey, String> {
    imp::load(name)
}

/// Removes a key from the Keychain for good.
pub fn delete(name: &str) -> Result<(), String> {
    imp::delete(name)
}

/// Who may read the key without the user being asked. Never shows a dialog.
pub fn silent_access(name: &str) -> Result<SilentAccess, String> {
    imp::silent_access(name)
}

/// For self-tests only: an item as macOS creates it by default, which the
/// creating program may read silently, like a key after "Always Allow".
#[cfg(all(test, target_os = "macos"))]
pub fn store_with_default_access_for_tests(name: &str, key: &SigningKey) -> Result<(), String> {
    imp::store_with_default_access(name, key)
}

/// Whether this very program gets the key without the user being asked.
/// Tries it with dialogs switched off, so it never shows one. `false` is
/// the goal.
pub fn this_program_reads_silently(name: &str) -> Result<bool, String> {
    imp::this_program_reads_silently(name)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// Creates a throwaway item in the real login Keychain, so it only runs on
    /// request: `cargo test -p deck16-sign -- --ignored`. The one attempt to
    /// read the secret runs with dialogs switched off, so nothing appears on
    /// screen. That also holds when the two self-tests run in parallel: the
    /// switch is guarded by a lock.
    #[test]
    #[ignore = "writes a throwaway item to the login Keychain"]
    fn a_new_key_trusts_no_application() {
        let name = format!("selftest-{}", std::process::id());
        let key = SigningKey::from_bytes(&[7u8; 32]);
        assert!(!exists(&name).unwrap());
        store(&name, &key).unwrap();
        assert!(exists(&name).unwrap());
        let access = silent_access(&name);
        let silent_read = this_program_reads_silently(&name);
        // A second store must not replace the item.
        let again = store(&name, &key);
        delete(&name).unwrap();
        assert_eq!(access.unwrap(), SilentAccess::Nobody);
        // The program that created the key seconds ago does not get it back
        // without the user.
        assert_eq!(silent_read, Ok(false));
        assert!(again.unwrap_err().contains("already exists"));
        assert!(!exists(&name).unwrap());
    }

    /// The counterpart: an item as macOS makes it by default IS readable by
    /// the program that created it, and both checks notice. Without this the
    /// test above could pass with checks that always say "fine".
    #[test]
    #[ignore = "writes a throwaway item to the login Keychain"]
    fn the_checks_notice_an_item_that_trusts_its_creator() {
        let name = format!("selftest-default-{}", std::process::id());
        let key = SigningKey::from_bytes(&[7u8; 32]);
        imp::store_with_default_access(&name, &key).unwrap();
        let access = silent_access(&name);
        let silent_read = this_program_reads_silently(&name);
        delete(&name).unwrap();
        assert_eq!(access.unwrap(), SilentAccess::Applications(1));
        assert_eq!(silent_read, Ok(true));
    }
}
