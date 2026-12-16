// SPDX-License-Identifier: GPL-3.0-only

//! Unpacks the compressed maps on the discs of Unreal and Unreal Tournament
//! (`*.unr.uz`).
//!
//! The format puts a file through several simple steps: run lengths, a
//! Burrows-Wheeler transform, move-to-front, (in newer files run lengths
//! again) and Huffman codes. Unpacking goes the other way round.

/// The oldest form of the format, without run lengths.
const PLAIN: u32 = 1234;
/// The form of Unreal Tournament's own tools.
const WITH_RUN_LENGTHS: u32 = 5678;
/// The most one step may produce; the largest maps have about 60 MB.
const MAX_SIZE: usize = 512 * 1024 * 1024;
const BLOCK: usize = 0x40000;

type Result<T> = std::result::Result<T, &'static str>;

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        if count > self.0.len() {
            return Err("the file ends too early");
        }
        let (taken, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(taken)
    }

    fn number(&mut self) -> Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes(bytes.try_into().expect("four bytes")))
    }

    /// Unreal's compact numbers: sign, "more follows", six bits; then seven
    /// bits a byte.
    fn compact(&mut self) -> Result<i64> {
        let first = self.take(1)?[0];
        let mut value = i64::from(first & 0x3f);
        let mut more = first & 0x40 != 0;
        let mut shift = 6;
        while more {
            if shift > 27 {
                return Err("a number is too long");
            }
            let next = self.take(1)?[0];
            value |= i64::from(next & 0x7f) << shift;
            more = next & 0x80 != 0;
            shift += 7;
        }
        Ok(if first & 0x80 != 0 { -value } else { value })
    }
}

/// Unpacks a whole file.
pub fn unpack(file: &[u8]) -> Result<Vec<u8>> {
    let mut input = Bytes(file);
    let kind = input.number()?;
    if kind != PLAIN && kind != WITH_RUN_LENGTHS {
        return Err("this is not a compressed map");
    }
    // The original name, which we do not trust: positive lengths count
    // bytes, negative ones two-byte characters.
    let length = input.compact()?;
    let bytes = if length < 0 { -length * 2 } else { length };
    input.take(usize::try_from(bytes).map_err(|_| "a name is too long")?)?;

    let mut data = huffman(input.0)?;
    if kind == WITH_RUN_LENGTHS {
        data = run_lengths(&data)?;
    }
    move_to_front(&mut data);
    run_lengths(&burrows_wheeler(&data)?)
}

// ----------------------------------------------------------------- Huffman

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    /// The lowest bit of a byte comes first.
    fn next(&mut self) -> Result<usize> {
        let byte = self
            .bytes
            .get(self.at / 8)
            .ok_or("the file ends too early")?;
        let bit = byte >> (self.at % 8) & 1;
        self.at += 1;
        Ok(bit.into())
    }

    fn byte(&mut self) -> Result<u8> {
        let mut byte = 0;
        for place in 0..8 {
            byte |= (self.next()? as u8) << place;
        }
        Ok(byte)
    }
}

#[derive(Clone, Copy)]
enum Node {
    Byte(u8),
    Fork([u16; 2]),
}

/// Reads the code table: a one is a fork with two branches, a zero an end
/// with its byte.
fn read_table(bits: &mut Bits, nodes: &mut Vec<Node>, depth: u32) -> Result<u16> {
    if depth > 256 || nodes.len() > 1024 {
        return Err("the code table is damaged");
    }
    let at = nodes.len() as u16;
    if bits.next()? == 1 {
        nodes.push(Node::Fork([0, 0]));
        let left = read_table(bits, nodes, depth + 1)?;
        let right = read_table(bits, nodes, depth + 1)?;
        nodes[usize::from(at)] = Node::Fork([left, right]);
    } else {
        let byte = bits.byte()?;
        nodes.push(Node::Byte(byte));
    }
    Ok(at)
}

fn huffman(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut input = Bytes(bytes);
    let total = input.number()? as usize;
    if total > MAX_SIZE {
        return Err("the content is larger than allowed");
    }
    let mut bits = Bits {
        bytes: input.0,
        at: 0,
    };
    let mut nodes = Vec::new();
    read_table(&mut bits, &mut nodes, 0)?;
    // Not by `total` alone: a damaged number must not reserve the memory.
    let mut output = Vec::with_capacity(total.min(bytes.len().saturating_mul(8)));
    if let [Node::Byte(_)] = nodes[..] {
        return Err("the code table is damaged");
    }
    while output.len() < total {
        let mut at = 0;
        loop {
            match nodes[at] {
                Node::Byte(byte) => break output.push(byte),
                Node::Fork(branches) => at = branches[bits.next()?].into(),
            }
        }
    }
    Ok(output)
}

// ---------------------------------------------------------- the other steps

/// After five equal bytes in a row stands how many there were.
fn run_lengths(bytes: &[u8]) -> Result<Vec<u8>> {
    const LEAD: u32 = 5;
    let mut output = Vec::with_capacity(bytes.len());
    let mut input = bytes.iter().copied();
    let mut previous = 0;
    let mut count = 0;
    while let Some(byte) = input.next() {
        output.push(byte);
        if byte != previous {
            previous = byte;
            count = 1;
            continue;
        }
        count += 1;
        if count == LEAD {
            let all = u32::from(input.next().ok_or("the file ends too early")?);
            if all < 2 {
                return Err("a run length is damaged");
            }
            output.extend((LEAD..all).map(|_| byte));
            count = 0;
        }
        if output.len() > MAX_SIZE {
            return Err("the content is larger than allowed");
        }
    }
    Ok(output)
}

fn move_to_front(bytes: &mut [u8]) {
    let mut list: [u8; 256] = std::array::from_fn(|i| i as u8);
    for byte in bytes {
        let at = usize::from(*byte);
        let value = list[at];
        list.copy_within(0..at, 1);
        list[0] = value;
        *byte = value;
    }
}

fn burrows_wheeler(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut output = Vec::with_capacity(bytes.len());
    let mut input = Bytes(bytes);
    let mut next = vec![0u32; BLOCK + 1];
    while !input.0.is_empty() {
        let length = input.number()? as usize;
        let first = input.number()? as usize;
        let last = input.number()? as usize;
        if length > BLOCK || first > length || last > length {
            return Err("a block is damaged");
        }
        let block = input.take(length + 1)?;
        // One more symbol than bytes: the end, which stands at `last`.
        let symbol = |i: usize| {
            if i == last {
                256
            } else {
                usize::from(block[i])
            }
        };
        let mut places = [0u32; 257];
        for i in 0..=length {
            places[symbol(i)] += 1;
        }
        let mut sum = 0;
        for place in &mut places {
            let count = *place;
            *place = sum;
            sum += count;
        }
        for i in 0..=length {
            let place = &mut places[symbol(i)];
            next[*place as usize] = i as u32;
            *place += 1;
        }
        let mut at = first;
        for _ in 0..length {
            output.push(block[at]);
            at = next[at] as usize;
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_lengths_are_unfolded() {
        assert_eq!(run_lengths(b"abc").unwrap(), b"abc");
        assert_eq!(run_lengths(b"aaaaa\x08b").unwrap(), b"aaaaaaaab");
        assert_eq!(run_lengths(b"aaaaa\x05a").unwrap(), b"aaaaaa");
        assert!(run_lengths(b"aaaaa").is_err());
        assert!(run_lengths(b"aaaaa\x01").is_err());
    }

    #[test]
    fn bytes_move_to_the_front() {
        let mut bytes = [98, 98, 0, 1];
        move_to_front(&mut bytes);
        assert_eq!(bytes, [98, 97, 97, 98]);
    }

    #[test]
    fn blocks_are_put_back_in_order() {
        // "banana" with an end that sorts last: "bnn_aaa", the end at 3.
        let mut block = Vec::new();
        for number in [6u32, 0, 3] {
            block.extend(number.to_le_bytes());
        }
        block.extend(b"bnn\0aaa");
        // `first` points at the row of the whole text.
        let first = (0..=6u32).find(|first| {
            block[4..8].copy_from_slice(&first.to_le_bytes());
            burrows_wheeler(&block).is_ok_and(|text| text == b"banana")
        });
        assert!(first.is_some());
        block[0] = 200;
        assert!(burrows_wheeler(&block).is_err());
    }

    #[test]
    fn huffman_codes_are_read() {
        // Table: fork, 'a', 'b'; then the text "abba".
        let mut bits: Vec<u8> = vec![1];
        for letter in *b"ab" {
            bits.push(0);
            bits.extend((0..8).map(|i| letter >> i & 1));
        }
        bits.extend([0, 1, 1, 0]);
        let mut file = 4u32.to_le_bytes().to_vec();
        for chunk in bits.chunks(8) {
            file.push(chunk.iter().enumerate().map(|(i, bit)| bit << i).sum());
        }
        assert_eq!(huffman(&file).unwrap(), b"abba");
        file[0] = 100;
        assert!(huffman(&file).is_err());
    }

    #[test]
    fn damaged_files_are_errors_and_never_a_crash() {
        assert!(unpack(b"").is_err());
        assert!(unpack(b"\xd2\x04\x00\x00").is_err());
        assert!(unpack(&[0xff; 64]).is_err());
        // Any content behind a valid start.
        let mut state = 1u32;
        for length in 0..600usize {
            let mut file = PLAIN.to_le_bytes().to_vec();
            file.extend([1, 0]);
            file.extend((0..length).map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            }));
            if file.len() > 10 {
                file[8..10].fill(0);
            }
            let _ = unpack(&file);
        }
    }
}
