// SPDX-License-Identifier: GPL-3.0-only

//! The three ways a setup of the Nullsoft kind packs its files.
//!
//! LZMA is the usual one, without a length in front. The other two are not
//! quite what other programs read under the same names: its bzip2 has no
//! head, no sums and one byte in front of a block, and its deflate has long
//! left out the second length of a piece that is stored as it is. So both are
//! read here. All of it is safe code: whatever a file says, the worst that comes
//! of it is an error.

use std::io::{self, Read};

/// Where the unpacked bytes go. An error of its ends the work.
pub(super) type Sink<'a> = &'a mut dyn FnMut(&[u8]) -> io::Result<()>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Method {
    Lzma,
    Bzip2,
    Deflate,
}

impl Method {
    /// Tells it by the first bytes of what is packed.
    pub fn of(start: &[u8]) -> Method {
        match start {
            [0x5d, 0, 0, _, _, 0, next, ..] if next & 0x80 == 0 => Method::Lzma,
            [0x31, next, ..] if *next < 14 => Method::Bzip2,
            _ => Method::Deflate,
        }
    }
}

pub(super) fn unpack(method: Method, from: &mut dyn Read, sink: Sink) -> io::Result<()> {
    match method {
        Method::Lzma => {
            let mut properties = [0; 5];
            from.read_exact(&mut properties)?;
            deck16_archive_sys::unpack_lzma_stream(properties, from, sink)
        }
        Method::Bzip2 => bzip2(&mut Bits::new(from), sink),
        Method::Deflate => deflate(&mut Bits::new(from), sink),
    }
}

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the packed data is damaged")
}

/// The bytes of a file, bit by bit.
struct Bits<'a> {
    from: &'a mut dyn Read,
    buffer: Vec<u8>,
    at: usize,
    filled: usize,
    held: u64,
    count: u32,
}

impl<'a> Bits<'a> {
    fn new(from: &'a mut dyn Read) -> Self {
        Bits {
            from,
            buffer: vec![0; 64 * 1024],
            at: 0,
            filled: 0,
            held: 0,
            count: 0,
        }
    }

    fn byte(&mut self) -> io::Result<Option<u8>> {
        if self.at == self.filled {
            self.filled = loop {
                match self.from.read(&mut self.buffer) {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    read => break read?,
                }
            };
            self.at = 0;
            if self.filled == 0 {
                return Ok(None);
            }
        }
        self.at += 1;
        Ok(Some(self.buffer[self.at - 1]))
    }

    /// The next bits, the first one lowest: as deflate counts.
    fn low(&mut self, count: u32) -> io::Result<u32> {
        while self.count < count {
            let byte = self.byte()?.ok_or_else(damaged)?;
            self.held |= u64::from(byte) << self.count;
            self.count += 8;
        }
        let bits = self.held & ((1 << count) - 1);
        self.held >>= count;
        self.count -= count;
        Ok(bits as u32)
    }

    /// As many of the next bits as there are, up to `count`, without taking
    /// them.
    fn peek_low(&mut self, count: u32) -> io::Result<u32> {
        while self.count < count {
            let Some(byte) = self.byte()? else { break };
            self.held |= u64::from(byte) << self.count;
            self.count += 8;
        }
        Ok((self.held & ((1 << count) - 1)) as u32)
    }

    fn skip_low(&mut self, count: u32) -> io::Result<()> {
        if count > self.count {
            return Err(damaged());
        }
        self.held >>= count;
        self.count -= count;
        Ok(())
    }

    /// The next bits, the first one highest: as bzip2 counts.
    fn high(&mut self, count: u32) -> io::Result<u32> {
        while self.count < count {
            let byte = self.byte()?.ok_or_else(damaged)?;
            self.held = (self.held << 8) | u64::from(byte);
            self.count += 8;
        }
        self.count -= count;
        Ok(((self.held >> self.count) & ((1 << count) - 1)) as u32)
    }
}

// ---------------------------------------------------------------------------
// deflate
// ---------------------------------------------------------------------------

/// Codes up to this length are looked up in one step.
const QUICK: u32 = 10;
const WINDOW: usize = 32 * 1024;

/// A set of codes for deflate.
struct Codes {
    /// By the next ten bits: the symbol, and the length of its code. A
    /// length of 0 stands for a longer code, or for none.
    quick: Vec<(u16, u8)>,
    /// How many codes there are of each length.
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Codes {
    fn new(lengths: &[u8]) -> io::Result<Codes> {
        let mut counts = [0u16; 16];
        for &length in lengths {
            counts[usize::from(length)] += 1;
        }
        counts[0] = 0;
        let mut left = 1i32;
        for count in &counts[1..] {
            left = left * 2 - i32::from(*count);
            if left < 0 {
                return Err(damaged());
            }
        }
        let mut starts = [0u16; 16];
        for length in 1..15 {
            starts[length + 1] = starts[length] + counts[length];
        }
        let mut symbols = vec![0u16; lengths.len()];
        let mut next = starts;
        for (symbol, &length) in lengths.iter().enumerate() {
            if length > 0 {
                symbols[usize::from(next[usize::from(length)])] = symbol as u16;
                next[usize::from(length)] += 1;
            }
        }
        let mut quick = vec![(0, 0); 1 << QUICK];
        let mut code = 0u32;
        for length in 1..=QUICK {
            code <<= 1;
            let start = usize::from(starts[length as usize]);
            for at in 0..usize::from(counts[length as usize]) {
                let turned = code.reverse_bits() >> (32 - length);
                let entry = (symbols[start + at], length as u8);
                for place in (turned as usize..1 << QUICK).step_by(1 << length) {
                    quick[place] = entry;
                }
                code += 1;
            }
        }
        Ok(Codes {
            quick,
            counts,
            symbols,
        })
    }

    fn read(&self, bits: &mut Bits) -> io::Result<u16> {
        let ahead = bits.peek_low(15)?;
        let (symbol, length) = self.quick[(ahead & ((1 << QUICK) - 1)) as usize];
        if length > 0 {
            bits.skip_low(length.into())?;
            return Ok(symbol);
        }
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for length in 1..16u32 {
            code |= ((ahead >> (length - 1)) & 1) as i32;
            let count = i32::from(self.counts[length as usize]);
            if code - count < first {
                bits.skip_low(length)?;
                let at = (index + code - first) as usize;
                return self.symbols.get(at).copied().ok_or_else(damaged);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(damaged())
    }
}

/// What was unpacked last, for repeating it, and what is not handed on yet.
struct Window {
    bytes: Vec<u8>,
    /// How much of it is handed on.
    told: usize,
}

impl Window {
    fn room(&mut self, sink: Sink) -> io::Result<()> {
        if self.bytes.len() >= 8 * WINDOW {
            self.tell(sink)?;
            self.bytes.drain(..self.bytes.len() - WINDOW);
            self.told = self.bytes.len();
        }
        Ok(())
    }

    fn tell(&mut self, sink: Sink) -> io::Result<()> {
        if self.told < self.bytes.len() {
            sink(&self.bytes[self.told..])?;
            self.told = self.bytes.len();
        }
        Ok(())
    }
}

fn deflate(bits: &mut Bits, sink: Sink) -> io::Result<()> {
    const LENGTHS: [(u16, u32); 29] = [
        (3, 0),
        (4, 0),
        (5, 0),
        (6, 0),
        (7, 0),
        (8, 0),
        (9, 0),
        (10, 0),
        (11, 1),
        (13, 1),
        (15, 1),
        (17, 1),
        (19, 2),
        (23, 2),
        (27, 2),
        (31, 2),
        (35, 3),
        (43, 3),
        (51, 3),
        (59, 3),
        (67, 4),
        (83, 4),
        (99, 4),
        (115, 4),
        (131, 5),
        (163, 5),
        (195, 5),
        (227, 5),
        (258, 0),
    ];
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut out = Window {
        bytes: Vec::with_capacity(9 * WINDOW),
        told: 0,
    };
    loop {
        let last = bits.low(1)? == 1;
        let (symbols, distances) = match bits.low(2)? {
            0 => {
                // As it is. Setups of older makers give its length once, newer
                // ones a second time with every bit turned, as deflate has it.
                let odd = bits.count % 8;
                bits.low(odd)?;
                let length = bits.low(16)?;
                if bits.peek_low(16)? == length ^ 0xffff {
                    bits.skip_low(16)?;
                }
                for _ in 0..length {
                    let byte = bits.low(8)? as u8;
                    out.bytes.push(byte);
                }
                out.room(sink)?;
                if last {
                    return out.tell(sink);
                }
                continue;
            }
            1 => {
                let mut lengths = [8u8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                (Codes::new(&lengths)?, Codes::new(&[5; 30])?)
            }
            2 => {
                let literals = bits.low(5)? as usize + 257;
                let distances = bits.low(5)? as usize + 1;
                let count = bits.low(4)? as usize + 4;
                let mut short = [0u8; 19];
                for &place in &ORDER[..count] {
                    short[place] = bits.low(3)? as u8;
                }
                let short = Codes::new(&short)?;
                let mut lengths = Vec::with_capacity(320);
                while lengths.len() < literals + distances {
                    let (value, times) = match short.read(bits)? {
                        16 => {
                            let before = lengths.last().copied().ok_or_else(damaged)?;
                            (before, 3 + bits.low(2)?)
                        }
                        17 => (0, 3 + bits.low(3)?),
                        18 => (0, 11 + bits.low(7)?),
                        length => (length as u8, 1),
                    };
                    lengths.extend(std::iter::repeat_n(value, times as usize));
                }
                if lengths.len() != literals + distances || literals > 286 {
                    return Err(damaged());
                }
                let (one, other) = lengths.split_at(literals);
                (Codes::new(one)?, Codes::new(other)?)
            }
            _ => return Err(damaged()),
        };
        loop {
            let symbol = symbols.read(bits)?;
            match symbol {
                0..=255 => out.bytes.push(symbol as u8),
                256 => break,
                _ => {
                    let (base, extra) = LENGTHS
                        .get(usize::from(symbol) - 257)
                        .copied()
                        .ok_or_else(damaged)?;
                    let length = usize::from(base) + bits.low(extra)? as usize;
                    let symbol = u32::from(distances.read(bits)?);
                    let back = match symbol {
                        0..=3 => symbol + 1,
                        4..=29 => {
                            let extra = symbol / 2 - 1;
                            ((2 + symbol % 2) << extra) + 1 + bits.low(extra)?
                        }
                        _ => return Err(damaged()),
                    } as usize;
                    let start = out.bytes.len().checked_sub(back).ok_or_else(damaged)?;
                    for at in start..start + length {
                        out.bytes.push(out.bytes[at]);
                    }
                }
            }
            out.room(sink)?;
        }
        if last {
            return out.tell(sink);
        }
    }
}

// ---------------------------------------------------------------------------
// bzip2
// ---------------------------------------------------------------------------

/// No block is larger than this unpacked, before its runs are spread out.
const BLOCK: usize = 900_000;

fn bzip2(bits: &mut Bits, sink: Sink) -> io::Result<()> {
    let mut block: Vec<u32> = Vec::new();
    let mut out: Vec<u8> = Vec::with_capacity(64 * 1024 + 256);
    loop {
        match bits.high(8)? {
            0x31 => {}
            0x17 => return Ok(()),
            _ => return Err(damaged()),
        }
        let origin = bits.high(24)? as usize;
        read_block(bits, &mut block)?;
        if origin >= block.len() {
            return Err(damaged());
        }
        // Back from the sorted order to that of the file.
        let mut starts = [0u32; 256];
        for value in &block {
            starts[(value & 0xff) as usize] += 1;
        }
        let mut sum = 0;
        for start in &mut starts {
            sum += std::mem::replace(start, sum);
        }
        for at in 0..block.len() {
            let start = &mut starts[(block[at] & 0xff) as usize];
            block[*start as usize] |= (at as u32) << 8;
            *start += 1;
        }
        // Four times the same byte: how often it comes again is said next.
        let mut place = (block[origin] >> 8) as usize;
        let (mut same, mut before) = (0, None);
        for _ in 0..block.len() {
            let value = block[place];
            let byte = (value & 0xff) as u8;
            place = (value >> 8) as usize;
            if same == 4 {
                let again = before.unwrap_or_default();
                out.extend(std::iter::repeat_n(again, byte.into()));
                (same, before) = (0, None);
            } else {
                same = if before == Some(byte) { same + 1 } else { 1 };
                before = Some(byte);
                out.push(byte);
            }
            if out.len() >= 64 * 1024 {
                sink(&out)?;
                out.clear();
            }
        }
        sink(&out)?;
        out.clear();
    }
}

/// Codes for bzip2, which reads them from their highest bit on.
struct HighCodes {
    /// The last code of each length, and what to take off for its place.
    limits: [i32; 22],
    bases: [i32; 22],
    symbols: Vec<u16>,
    shortest: usize,
}

impl HighCodes {
    fn new(lengths: &[u8]) -> HighCodes {
        let mut symbols = Vec::with_capacity(lengths.len());
        let mut limits = [-1; 22];
        let mut bases = [0; 22];
        let mut code = 0i32;
        for length in 1..=20u8 {
            let first = symbols.len() as i32;
            let of_it = (0..lengths.len()).filter(|&at| lengths[at] == length);
            symbols.extend(of_it.map(|at| at as u16));
            let count = symbols.len() as i32 - first;
            bases[usize::from(length)] = code - first;
            code += count;
            if count > 0 {
                limits[usize::from(length)] = code - 1;
            }
            code <<= 1;
        }
        let shortest = lengths.iter().min().copied().unwrap_or(1);
        HighCodes {
            limits,
            bases,
            symbols,
            shortest: shortest.into(),
        }
    }

    fn read(&self, bits: &mut Bits) -> io::Result<u16> {
        let mut length = self.shortest;
        let mut code = bits.high(length as u32)? as i32;
        while code > self.limits[length] {
            length += 1;
            if length > 20 {
                return Err(damaged());
            }
            code = (code << 1) | bits.high(1)? as i32;
        }
        let at = usize::try_from(code - self.bases[length]).map_err(|_| damaged())?;
        self.symbols.get(at).copied().ok_or_else(damaged)
    }
}

fn read_block(bits: &mut Bits, block: &mut Vec<u32>) -> io::Result<()> {
    block.clear();
    // Which bytes there are at all.
    let mut used = Vec::with_capacity(256);
    let groups = bits.high(16)?;
    for group in 0..16u32 {
        if groups & (0x8000 >> group) != 0 {
            let members = bits.high(16)?;
            let there = (0..16u32).filter(|member| members & (0x8000 >> member) != 0);
            used.extend(there.map(|member| (group * 16 + member) as u8));
        }
    }
    let tables = bits.high(3)? as usize;
    let count = bits.high(15)? as usize;
    if used.is_empty() || !(2..=6).contains(&tables) || count == 0 {
        return Err(damaged());
    }
    let mut order: Vec<u8> = (0..tables as u8).collect();
    let mut selectors = Vec::with_capacity(count);
    for _ in 0..count {
        let mut place = 0;
        while bits.high(1)? == 1 {
            place += 1;
            if place >= tables {
                return Err(damaged());
            }
        }
        order[..=place].rotate_right(1);
        selectors.push(order[0]);
    }
    let symbols = used.len() + 2;
    let mut codes = Vec::with_capacity(tables);
    for _ in 0..tables {
        let mut lengths = Vec::with_capacity(symbols);
        let mut length = bits.high(5)?;
        for _ in 0..symbols {
            loop {
                if !(1..=20).contains(&length) {
                    return Err(damaged());
                }
                match bits.high(1)? {
                    0 => break,
                    _ if bits.high(1)? == 0 => length += 1,
                    _ => length -= 1,
                }
            }
            lengths.push(length as u8);
        }
        codes.push(HighCodes::new(&lengths));
    }
    let end = symbols as u16 - 1;
    let (mut run, mut weight) = (0usize, 1usize);
    for selector in selectors {
        let codes = &codes[usize::from(selector)];
        for _ in 0..50 {
            let symbol = codes.read(bits)?;
            if symbol < 2 {
                // How often the first one comes again, in a count of its own.
                run += weight << symbol;
                weight <<= 1;
                if run > BLOCK {
                    return Err(damaged());
                }
                continue;
            }
            if run > 0 {
                if block.len() + run > BLOCK {
                    return Err(damaged());
                }
                block.extend(std::iter::repeat_n(u32::from(used[0]), run));
                (run, weight) = (0, 1);
            }
            if symbol == end {
                return Ok(());
            }
            if block.len() >= BLOCK {
                return Err(damaged());
            }
            used[..usize::from(symbol)].rotate_right(1);
            block.push(used[0].into());
        }
    }
    Err(damaged())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_piece_is_read_with_its_length_given_once_or_twice() {
        let once = [0, 3, 0, b'D', b'M', b'-'];
        let twice = [0, 3, 0, 0xfc, 0xff, b'D', b'M', b'-'];
        let last = [1, 0, 0];
        for packed in [
            [&once[..], &once, &last].concat(),
            [&twice[..], &twice, &last, &[0xff, 0xff]].concat(),
        ] {
            let mut out = Vec::new();
            unpack(Method::Deflate, &mut packed.as_slice(), &mut |bytes| {
                out.extend_from_slice(bytes);
                Ok(())
            })
            .unwrap();
            assert_eq!(out, b"DM-DM-");
        }
    }
}
