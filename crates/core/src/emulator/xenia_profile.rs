// SPDX-License-Identifier: GPL-3.0-only

//! A profile for Xenia, so that a game finds someone signed in and asks
//! nothing. It is an offline profile, the kind a console makes when no Live
//! account is chosen: nothing is sent anywhere.
//!
//! Xenia keeps each profile as a folder named by its id, with the account in
//! a file encrypted the way a console encrypts it (HMAC-SHA1 and RC4 under a
//! key every console shares, as in Xenia's own `profile_manager.cc`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

/// The name a new profile gets.
pub const NAME: &str = "Player";

/// The dashboard, which owns the profiles.
const DASHBOARD: &str = "FFFE07D1";
/// The content type of a profile.
const PROFILE: &str = "00010000";
/// The key of account files on retail consoles.
const KEY: [u8; 16] = [
    0xE1, 0xBC, 0x15, 0x9C, 0x73, 0xB1, 0xEA, 0xE9, 0xAB, 0x31, 0x70, 0xF3, 0xAD, 0x47, 0xEB, 0xF3,
];
/// The size of the account itself.
const ACCOUNT: usize = 0x17C;

/// The id of the profile to sign in: the first there is, or a new one named
/// [`NAME`]. `home` is Xenia's own folder, the one with `content` in it.
pub fn ensure(home: &Path) -> io::Result<String> {
    let content = home.join("content");
    if let Some(id) = existing(&content) {
        return Ok(id);
    }
    let id = format!("{:016X}", new_id());
    let folder = package(&content, &id);
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("Account"), account_file(NAME))?;
    Ok(id)
}

fn package(content: &Path, id: &str) -> PathBuf {
    content.join(id).join(DASHBOARD).join(PROFILE).join(id)
}

/// A profile Xenia would list: a folder with a 16-digit id and its package.
fn existing(content: &Path) -> Option<String> {
    let mut ids: Vec<String> = fs::read_dir(content)
        .ok()?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| {
            name.len() == 16
                && name
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
                && name.bytes().any(|b| b != b'0')
        })
        .filter(|id| package(content, id).join("Account").is_file())
        .collect();
    ids.sort();
    ids.into_iter().next()
}

/// An offline id as Xenia makes them: E03 on top and 31 random bits.
fn new_id() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|time| time.as_nanos())
            .unwrap_or_default(),
    );
    (0xE03 << 52) + (hasher.finish() % (1 << 31))
}

/// The encrypted account: a hash, then confounder and account under RC4.
fn account_file(name: &str) -> Vec<u8> {
    let mut account = vec![0u8; ACCOUNT];
    // The name in UTF-16, big-endian, at most 15 characters and a zero.
    for (index, unit) in name.encode_utf16().take(15).enumerate() {
        account[8 + index * 2..10 + index * 2].copy_from_slice(&unit.to_be_bytes());
    }
    let mut data = vec![0xFD; 8];
    data.extend(account);
    let hash = hmac_sha1(&KEY, &data);
    let key = hmac_sha1(&KEY, &hash[..16]);
    rc4(&key[..16], &mut data);
    let mut file = hash[..16].to_vec();
    file.extend(data);
    file
}

fn hmac_sha1(key: &[u8; 16], data: &[u8]) -> [u8; 20] {
    let mut block = [0u8; 64];
    block[..16].copy_from_slice(key);
    let pad = |byte: u8| block.map(|b| b ^ byte);
    let inner = Sha1::new()
        .chain_update(pad(0x36))
        .chain_update(data)
        .finalize();
    Sha1::new()
        .chain_update(pad(0x5C))
        .chain_update(inner)
        .finalize()
        .into()
}

fn rc4(key: &[u8], data: &mut [u8]) {
    let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    for byte in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        *byte ^= s[s[i as usize].wrapping_add(s[j as usize]) as usize];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a file back the way Xenia does and checks its hash.
    fn decrypt(file: &[u8]) -> Option<Vec<u8>> {
        let key = hmac_sha1(&KEY, &file[..16]);
        let mut data = file[16..].to_vec();
        rc4(&key[..16], &mut data);
        (hmac_sha1(&KEY, &data)[..16] == file[..16]).then(|| data[8..].to_vec())
    }

    #[test]
    fn the_account_reads_back_with_its_name() {
        let file = account_file("Player");
        assert_eq!(file.len(), 0x194);
        let account = decrypt(&file).unwrap();
        assert_eq!(&account[..8], &[0; 8], "offline, no Live flag");
        let name: Vec<u16> = account[8..40]
            .chunks(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .take_while(|&unit| unit != 0)
            .collect();
        assert_eq!(String::from_utf16(&name).unwrap(), "Player");
    }

    #[test]
    fn rc4_matches_a_known_vector() {
        let mut data = *b"Plaintext";
        rc4(b"Key", &mut data);
        assert_eq!(data, [0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3]);
    }

    #[test]
    fn hmac_matches_python() {
        // hmac.new(bytes([0x0b] * 16), b"Hi There", hashlib.sha1)
        let mac = hmac_sha1(&[0x0b; 16], b"Hi There");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "675b0b3a1b4ddf4e124872da6c2f632bfed957e9");
    }

    #[test]
    fn a_profile_is_made_once_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let first = ensure(dir.path()).unwrap();
        assert!(first.starts_with("E03"));
        assert_eq!(ensure(dir.path()).unwrap(), first);
        let account = package(&dir.path().join("content"), &first).join("Account");
        assert!(decrypt(&fs::read(account).unwrap()).is_some());
    }
}
