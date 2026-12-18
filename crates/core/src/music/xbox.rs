// SPDX-License-Identifier: GPL-3.0-only

//! The music of the two Unreal Championships, from what the setup of their
//! ports took off the user's own disc: wave banks (`.xwb`) of the Xbox's
//! sound system, with recordings in its ADPCM, four bits for each sample. No
//! web view plays that, so a piece is unpacked to a WAV in memory when it is
//! wanted; nothing is written. Recordings in another format, WMA, are left
//! alone.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const MAGIC: &[u8; 4] = b"WBND";
/// The start of a bank: magic, version, then where its four parts are.
const HEADER: usize = 40;
/// The entries of a bank come in a short form, four bytes each.
const COMPACT: u32 = 0x0002_0000;
/// The kind of recording: the Xbox's ADPCM.
const ADPCM: u32 = 1;
/// More entries than this no bank of music has.
const MOST_ENTRIES: u32 = 4096;
/// The longest piece is about 15 MB; more is refused.
const MOST_RECORDING: u64 = 64 * 1024 * 1024;
/// A block of one channel: a first sample, a step, then 64 halves of a byte.
const BLOCK: usize = 36;
/// The samples it stands for. The last half byte leads to the first sample
/// of the next block, which says it itself.
const SAMPLES: usize = 64;

/// One recording in a bank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wave {
    /// Its place among the bank's entries.
    pub index: usize,
    offset: u64,
    size: u64,
    channels: u16,
    rate: u32,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

fn u32_at(bytes: &[u8], at: usize) -> io::Result<u32> {
    at.checked_add(4)
        .and_then(|end| bytes.get(at..end))
        .map(|four| u32::from_le_bytes(four.try_into().expect("four bytes")))
        .ok_or_else(|| bad("the bank ends too soon"))
}

/// The recordings of a bank that can be played, in its own order.
pub fn waves(path: &Path) -> io::Result<Vec<Wave>> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let mut header = [0; HEADER];
    file.read_exact(&mut header)?;
    if &header[..4] != MAGIC {
        return Err(bad("not a wave bank"));
    }
    if !matches!(u32_at(&header, 4)?, 2 | 3) {
        return Err(bad("a wave bank of another version"));
    }
    let part = |at: usize| Ok::<_, io::Error>((u32_at(&header, at)?, u32_at(&header, at + 4)?));
    let (about_at, _) = part(8)?;
    let (entries_at, _) = part(16)?;
    let (data_at, data_size) = part(32)?;

    // Flags, count, a name of 16 bytes, the size of an entry, of a name,
    // the alignment; in the short form the one format of all entries too.
    let mut about = [0; 40];
    file.seek(SeekFrom::Start(u64::from(about_at)))?;
    file.read_exact(&mut about)?;
    let compact = u32_at(&about, 0)? & COMPACT != 0;
    let count = u32_at(&about, 4)?;
    let entry = u32_at(&about, 24)? as usize;
    let align = u64::from(u32_at(&about, 32)?);
    if count > MOST_ENTRIES || entry != if compact { 4 } else { 24 } {
        return Err(bad("entries no bank has"));
    }
    let mut entries = vec![0; count as usize * entry];
    file.seek(SeekFrom::Start(u64::from(entries_at)))?;
    file.read_exact(&mut entries)?;

    let mut waves = Vec::new();
    for index in 0..count as usize {
        let at = index * entry;
        let (format, offset, size) = if compact {
            // Where it begins, in steps of the alignment, and above that by
            // how much it ends before the next one.
            let begin = |value: u32| u64::from(value & 0x1F_FFFF) * align;
            let own = u32_at(&entries, at)?;
            let end = if index + 1 < count as usize {
                begin(u32_at(&entries, at + entry)?)
            } else {
                u64::from(data_size)
            };
            let size = end
                .checked_sub(begin(own) + u64::from(own >> 21))
                .ok_or_else(|| bad("an entry that ends before it begins"))?;
            (u32_at(&about, 36)?, begin(own), size)
        } else {
            (
                u32_at(&entries, at + 4)?,
                u64::from(u32_at(&entries, at + 8)?),
                u64::from(u32_at(&entries, at + 12)?),
            )
        };
        let channels = (format >> 2 & 7) as u16;
        let rate = format >> 5 & 0x3_FFFF;
        let offset = u64::from(data_at) + offset;
        if format & 3 == ADPCM
            && matches!(channels, 1 | 2)
            && rate > 0
            && size > 0
            && size <= MOST_RECORDING
            && offset + size <= length
        {
            waves.push(Wave {
                index,
                offset,
                size,
                channels,
                rate,
            });
        }
    }
    Ok(waves)
}

/// A recording, unpacked to a WAV.
pub fn recording(path: &Path, wave: &Wave) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(wave.offset))?;
    let mut packed = vec![0; wave.size as usize];
    file.read_exact(&mut packed)?;
    Ok(wav(&packed, wave.channels, wave.rate))
}

fn wav(packed: &[u8], channels: u16, rate: u32) -> Vec<u8> {
    let wide = usize::from(channels);
    let blocks = packed.chunks_exact(BLOCK * wide);
    let size = blocks.len() * SAMPLES * wide * 2;
    let mut out = Vec::with_capacity(44 + size);
    out.extend(b"RIFF");
    out.extend((36 + size as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(channels) * 2).to_le_bytes());
    out.extend((channels * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((size as u32).to_le_bytes());
    let mut samples = vec![0i16; SAMPLES * wide];
    for block in blocks {
        for channel in 0..wide {
            unpack(block, channel, wide, &mut samples);
        }
        out.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    }
    out
}

/// How far a step goes; IMA's table.
const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

/// Unpacks one channel of a block into its places in `samples`. The
/// channels take turns: four bytes each at the head, then four and four.
fn unpack(block: &[u8], channel: usize, wide: usize, samples: &mut [i16]) {
    let head = &block[channel * 4..];
    let mut sample = i32::from(i16::from_le_bytes([head[0], head[1]]));
    let mut step = usize::from(head[2]).min(STEPS.len() - 1);
    samples[channel] = sample as i16;
    for at in 1..SAMPLES {
        let half = at - 1;
        let byte = block[4 * wide * (1 + half / 8) + 4 * channel + half % 8 / 2];
        let code = byte >> (half % 2 * 4) & 15;
        let size = STEPS[step];
        let mut change = size >> 3;
        for (bit, part) in [(1, size >> 2), (2, size >> 1), (4, size)] {
            if code & bit != 0 {
                change += part;
            }
        }
        sample += if code & 8 == 0 { change } else { -change };
        sample = sample.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
        step = match code & 7 {
            up @ 4.. => (step + usize::from(up - 3) * 2).min(STEPS.len() - 1),
            _ => step.saturating_sub(1),
        };
        samples[at * wide + channel] = sample as i16;
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Two channels of the Xbox's ADPCM at 32 kHz.
    const FORMAT: u32 = 32_000 << 5 | 2 << 2 | ADPCM;

    /// A bank with the long entries of the first game: one per format.
    fn long(formats: &[u32], data: &[u8]) -> Vec<u8> {
        let each = data.len() / formats.len();
        let mut entries = Vec::new();
        for (index, format) in formats.iter().enumerate() {
            for value in [0, *format, (index * each) as u32, each as u32, 0, 0] {
                entries.extend(value.to_le_bytes());
            }
        }
        bank(2, 0, 24, formats.len(), &entries, data, 0)
    }

    /// A bank with the short entry of the second game.
    pub(in crate::music) fn short(format: u32, data: &[u8], less: u32) -> Vec<u8> {
        bank(3, COMPACT, 4, 1, &(less << 21).to_le_bytes(), data, format)
    }

    pub(in crate::music) fn music_bank(count: usize) -> Vec<u8> {
        long(&vec![FORMAT; count], &vec![0; 72 * count])
    }

    fn bank(
        version: u32,
        flags: u32,
        entry: u32,
        count: usize,
        entries: &[u8],
        data: &[u8],
        format: u32,
    ) -> Vec<u8> {
        let data_at = 80 + entries.len() as u32;
        let mut bytes = MAGIC.to_vec();
        for value in [
            version,
            40,
            40,
            80,
            entries.len() as u32,
            0,
            0,
            data_at,
            data.len() as u32,
            flags,
            count as u32,
        ] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend([0; 16]);
        for value in [entry, 64, 2048, format] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(entries);
        bytes.extend(data);
        bytes
    }

    #[test]
    fn a_block_is_unpacked_as_the_xbox_does() {
        // Left begins at 100, right at -100, both with the smallest step.
        let mut block = vec![100, 0, 0, 0];
        block.extend((-100i16).to_le_bytes());
        block.extend([0, 0]);
        block.resize(72, 0);
        // Left: up by 7/8 + 7, the step grows by 8; then down by 16/8.
        block[8] = 0x87;
        let wav = wav(&block, 2, 32_000);
        assert_eq!(wav.len(), 44 + 64 * 4);
        let samples: Vec<i16> = wav[44..]
            .chunks_exact(2)
            .map(|two| i16::from_le_bytes([two[0], two[1]]))
            .collect();
        assert_eq!(samples[..6], [100, -100, 111, -100, 109, -100]);
    }

    #[test]
    fn the_recordings_of_both_kinds_of_bank_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("MUSIC.xwb");
        // The second one is WMA, and stays out.
        std::fs::write(&path, long(&[FORMAT, FORMAT + 1, FORMAT], &[0; 216])).unwrap();
        let found = waves(&path).unwrap();
        let indices: Vec<_> = found.iter().map(|wave| wave.index).collect();
        assert_eq!(indices, [0, 2]);
        assert_eq!((found[1].channels, found[1].rate), (2, 32_000));
        assert_eq!(recording(&path, &found[1]).unwrap().len(), 44 + 64 * 4);

        // The last eight bytes only fill the bank up.
        std::fs::write(&path, short(FORMAT, &[0; 152], 8)).unwrap();
        let found = waves(&path).unwrap();
        assert_eq!(found[0].size, 144);

        std::fs::write(&path, b"short").unwrap();
        assert!(waves(&path).is_err());
        std::fs::write(&path, [0; 100]).unwrap();
        assert!(waves(&path).is_err());
    }
}
