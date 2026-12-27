// SPDX-License-Identifier: GPL-3.0-only

//! A formatted memory card for PCSX2.
//!
//! PCSX2 makes a new card as an erased one, and a game asks at its first
//! start whether to format it. Deck16 puts a card in its place that is
//! formatted as a PlayStation 2 formats its 8 MB cards: one superblock, a
//! table of where the files lie, and an empty root folder. The layout is the
//! one documented by mymc (Ross Ridge) and used by PCSX2's folder cards.

use std::fs;
use std::io;
use std::path::Path;

const PAGE: usize = 512;
/// Error correction beside every page: three bytes for every 128, and four
/// unused.
const SPARE: usize = 16;
const PAGES: usize = 16 * 1024;
const PAGES_PER_CLUSTER: usize = 2;
const CLUSTER: usize = PAGE * PAGES_PER_CLUSTER;
const CLUSTERS: u32 = (PAGES / PAGES_PER_CLUSTER) as u32;
/// The cluster that lists the clusters of the table.
const INDIRECT: u32 = 8;
/// The table: one number of four bytes for each cluster after it.
const TABLE_CLUSTERS: u32 = 32;
/// The first cluster of files and folders.
const ALLOC_OFFSET: u32 = INDIRECT + 1 + TABLE_CLUSTERS;
/// Where they end: two erase blocks are kept for backups at the end.
const ALLOC_END: u32 = CLUSTERS - ALLOC_OFFSET - 16;
const FREE: u32 = 0x7FFF_FFFF;
const LAST: u32 = 0xFFFF_FFFF;

/// The size of a card file: 8 MB and the error correction.
pub const CARD_BYTES: u64 = (PAGES * (PAGE + SPARE)) as u64;

/// Writes a formatted card unless `file` is there. Answers whether it did.
pub fn ensure(file: &Path) -> io::Result<bool> {
    if file.exists() {
        return Ok(false);
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("ps2.deck16");
    fs::write(&new, formatted())?;
    crate::patient::rename(&new, file)?;
    Ok(true)
}

/// Whether a card is one PCSX2 made and nobody formatted: erased all over.
pub fn is_erased(file: &Path) -> bool {
    fs::metadata(file).is_ok_and(|meta| meta.len() == CARD_BYTES)
        && fs::read(file).is_ok_and(|bytes| bytes.iter().all(|&byte| byte == 0xFF))
}

/// The whole card, with its error correction.
pub fn formatted() -> Vec<u8> {
    let mut data = vec![0xFF_u8; PAGES * PAGE];
    // The superblock.
    let block = &mut data[..PAGE];
    block[..340].fill(0);
    block[..28].copy_from_slice(b"Sony PS2 Memory Card Format ");
    block[28..35].copy_from_slice(b"1.2.0.0");
    let put16 = |block: &mut [u8], at: usize, value: u16| {
        block[at..at + 2].copy_from_slice(&value.to_le_bytes());
    };
    let put32 = |block: &mut [u8], at: usize, value: u32| {
        block[at..at + 4].copy_from_slice(&value.to_le_bytes());
    };
    put16(block, 40, PAGE as u16);
    put16(block, 42, PAGES_PER_CLUSTER as u16);
    put16(block, 44, 16);
    put16(block, 46, 0xFF00);
    put32(block, 48, CLUSTERS);
    put32(block, 52, ALLOC_OFFSET);
    put32(block, 56, ALLOC_END);
    put32(block, 60, 0);
    put32(block, 64, 1023);
    put32(block, 68, 1022);
    put32(block, 80, INDIRECT);
    for slot in 0..32 {
        put32(block, 208 + slot * 4, u32::MAX);
    }
    block[336] = 2;
    block[337] = 0x52;
    // The indirect cluster: where the table lies.
    let indirect = &mut data[INDIRECT as usize * CLUSTER..][..CLUSTER];
    indirect.fill(0);
    for n in 0..TABLE_CLUSTERS {
        put32(indirect, n as usize * 4, INDIRECT + 1 + n);
    }
    // The table: everything free but the root folder, which is one cluster.
    let table = &mut data[(INDIRECT as usize + 1) * CLUSTER..][..TABLE_CLUSTERS as usize * CLUSTER];
    for (n, entry) in table.chunks_mut(4).enumerate() {
        let value = if n == 0 { LAST } else { FREE };
        entry.copy_from_slice(&value.to_le_bytes());
    }
    // The root folder: "." and "..".
    let root = &mut data[ALLOC_OFFSET as usize * CLUSTER..][..CLUSTER];
    root.fill(0);
    entry(&mut root[..PAGE], 0x8427, 2, b".");
    entry(&mut root[PAGE..], 0xA426, 0, b"..");
    // Every page with its error correction.
    let mut card = Vec::with_capacity(PAGES * (PAGE + SPARE));
    for page in data.chunks(PAGE) {
        card.extend_from_slice(page);
        for part in page.chunks(128) {
            card.extend_from_slice(&ecc(part));
        }
        card.extend_from_slice(&[0; SPARE - 12]);
    }
    card
}

/// One entry of a folder. The dates are 2001-01-01, 00:00.
fn entry(at: &mut [u8], mode: u16, length: u32, name: &[u8]) {
    let time = [0, 0, 0, 0, 1, 1, 0xD1, 0x07];
    at[..2].copy_from_slice(&mode.to_le_bytes());
    at[4..8].copy_from_slice(&length.to_le_bytes());
    at[8..16].copy_from_slice(&time);
    at[24..32].copy_from_slice(&time);
    at[64..64 + name.len()].copy_from_slice(name);
}

fn odd(byte: u8) -> bool {
    byte.count_ones() % 2 == 1
}

/// The Hamming code of 128 bytes as the PlayStation 2 writes it.
fn ecc(part: &[u8]) -> [u8; 3] {
    let mut column: u8 = 0x77;
    let mut line_0: u8 = 0x7F;
    let mut line_1: u8 = 0x7F;
    for (index, &byte) in part.iter().enumerate() {
        let mut mask = 0;
        for (bits, flag) in [
            (0x55, 0x01),
            (0x33, 0x02),
            (0x0F, 0x04),
            (0xAA, 0x10),
            (0xCC, 0x20),
            (0xF0, 0x40),
        ] {
            if odd(byte & bits) {
                mask |= flag;
            }
        }
        column ^= mask;
        if odd(byte) {
            // Only the low seven bits count: 128 bytes.
            line_0 ^= !(index as u8);
            line_1 ^= index as u8;
        }
    }
    [column, line_0 & 0x7F, line_1 & 0x7F]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_formatted_and_has_its_size() {
        let card = formatted();
        assert_eq!(card.len() as u64, CARD_BYTES);
        assert!(card.starts_with(b"Sony PS2 Memory Card Format 1.2.0.0"));
        // The first entry of the root folder, in the cluster after the table.
        let page = |n: usize| &card[n * (PAGE + SPARE)..][..PAGE];
        let root = page(ALLOC_OFFSET as usize * PAGES_PER_CLUSTER);
        assert_eq!(&root[..2], &0x8427_u16.to_le_bytes());
        assert_eq!(root[64], b'.');
        assert_eq!(ALLOC_END, 8135);
    }

    #[test]
    fn an_erased_part_has_the_code_of_an_erased_part() {
        assert_eq!(ecc(&[0xFF; 128]), [0x77, 0x7F, 0x7F]);
        assert_eq!(ecc(&[0; 128]), [0x77, 0x7F, 0x7F]);
    }

    #[test]
    fn a_card_is_written_once() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Mcd001.ps2");
        assert!(ensure(&file).unwrap());
        assert!(!ensure(&file).unwrap());
        assert!(!is_erased(&file));
    }
}
