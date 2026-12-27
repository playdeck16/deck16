// SPDX-License-Identifier: GPL-3.0-only

//! Names as game servers send them: with colours, in old encodings and
//! sometimes hostile. What leaves this module is plain, short text.

use serde::{Deserialize, Serialize};

/// Longest text taken over from a server, in characters.
pub const MAX_TEXT: usize = 120;

/// The character that starts a colour: it and three bytes for red, green, blue.
const ESCAPE: u8 = 0x1b;

/// A piece of text in one colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub text: String,
    /// `#rrggbb`, or `None` for the normal text colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
}

fn is_unwanted(c: char) -> bool {
    c.is_control()
        // Characters that turn the writing direction or hide themselves.
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fffd}')
}

/// UTF-8 if it is, otherwise what old Windows programs wrote.
pub fn decode(bytes: &[u8]) -> String {
    unfold(&as_sent(bytes))
}

fn as_sent(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    // Some send both at once, and cut the name off in the middle of a letter.
    let mut text = String::new();
    let mut modern = false;
    for chunk in bytes.utf8_chunks() {
        modern |= !chunk.valid().is_ascii();
        text.push_str(chunk.valid());
        text.extend(chunk.invalid().iter().map(|&b| b as char));
    }
    if modern && bytes.last().is_some_and(|last| *last >= 0xc2) {
        text.pop();
    }
    text
}

/// Some names were taken for old text once and made into UTF-8 a second time:
/// `»` arrives as `Â»`. Undoes that where every letter beyond the plain ones
/// says so. Only the starts that Western names come to count, as `ß»` or
/// `É®` would be such a pair as well.
fn unfold(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    meant(&chars).map_or_else(
        || text.to_owned(),
        |letters| letters.into_iter().map(|(_, letter)| letter).collect(),
    )
}

/// The letters that were meant, each with the place it began at. `None` if
/// the text is right as it is. A last letter that was cut in half is left out
/// where one before it was put together.
fn meant(chars: &[char]) -> Option<Vec<(usize, char)>> {
    let mut out = Vec::with_capacity(chars.len());
    let mut at = 0;
    while at < chars.len() {
        let length = match chars[at] {
            c if c.is_ascii() => 1,
            '\u{c2}' | '\u{c3}' => 2,
            '\u{e2}' => 3,
            _ => return None,
        };
        let rest = &chars[at..];
        if rest.len() < length {
            let halves = rest[1..].iter().all(|c| matches!(c, '\u{80}'..='\u{bf}'));
            return (halves && out.len() < at).then_some(out);
        }
        let bytes: Vec<u8> = rest[..length]
            .iter()
            .map(|&c| u8::try_from(c).ok())
            .collect::<Option<_>>()?;
        out.push((at, std::str::from_utf8(&bytes).ok()?.chars().next()?));
        at += length;
    }
    Some(out)
}

/// Single spaces, no control characters, at most [`MAX_TEXT`] characters.
pub fn clean(text: &str) -> String {
    let text: String = text
        .chars()
        .filter(|c| !is_unwanted(*c) || *c == '\t')
        .collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    text.chars()
        .take(MAX_TEXT)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// Splits raw bytes at the colours. The pieces together are the clean text.
pub fn pieces(bytes: &[u8]) -> Vec<Piece> {
    let mut found: Vec<(Option<String>, Vec<u8>)> = vec![(None, Vec::new())];
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == ESCAPE && at + 3 < bytes.len() {
            let [r, g, b] = [bytes[at + 1], bytes[at + 2], bytes[at + 3]];
            found.push((Some(format!("#{r:02x}{g:02x}{b:02x}")), Vec::new()));
            at += 4;
        } else {
            found.last_mut().expect("never empty").1.push(bytes[at]);
            at += 1;
        }
    }
    // A name that changes its colour with every letter has the two halves of
    // one in two pieces: what was meant shows only in the whole of it.
    let (mut chars, mut from) = (Vec::new(), Vec::new());
    for (piece, (_, raw)) in found.iter().enumerate() {
        chars.extend(as_sent(raw).chars());
        from.resize(chars.len(), piece);
    }
    let letters = meant(&chars).unwrap_or_else(|| chars.into_iter().enumerate().collect());
    let mut texts = vec![String::new(); found.len()];
    for (at, letter) in letters {
        texts[from[at]].push(letter);
    }
    let mut out: Vec<Piece> = Vec::new();
    let mut length = 0;
    for ((colour, _), raw) in found.into_iter().zip(texts) {
        let mut text = String::new();
        for c in raw.chars() {
            let c = if c.is_whitespace() { ' ' } else { c };
            let before = text
                .chars()
                .last()
                .or_else(|| out.last().and_then(|p| p.text.chars().last()));
            if is_unwanted(c) || length >= MAX_TEXT || (c == ' ' && before.is_none_or(|b| b == ' '))
            {
                continue;
            }
            text.push(c);
            length += 1;
        }
        if text.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.colour == colour => last.text.push_str(&text),
            _ => out.push(Piece { text, colour }),
        }
    }
    if let Some(last) = out.last_mut() {
        last.text.truncate(last.text.trim_end().len());
        if last.text.is_empty() {
            out.pop();
        }
    }
    out
}

/// The text without its colours.
pub fn plain(pieces: &[Piece]) -> String {
    pieces.iter().map(|piece| piece.text.as_str()).collect()
}

/// A name from the web list: marks such as `&gt;` are written out, and the
/// colours have partly been destroyed on the way. They are taken out as well
/// as that allows.
pub fn from_web(text: &str) -> String {
    let mut text = text.to_owned();
    for (mark, meaning) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#039;", "'"),
        ("&#39;", "'"),
        ("&amp;", "&"),
    ] {
        text = text.replace(mark, meaning);
    }
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        // Three bytes follow. Two of them may have become one character.
        let mut bytes = 0;
        while bytes < 3 {
            match chars.next() {
                Some('\u{fffd}') | None => bytes += 1,
                Some(c) => bytes += c.len_utf8(),
            }
        }
    }
    clean(&unfold(&out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_separated_from_the_text() {
        let name = pieces(b"\x1b\x40\xf8\x40Camper und \x1b\xf8\x40\x40 Sniper ");
        assert_eq!(plain(&name), "Camper und Sniper");
        assert_eq!(name[0].colour.as_deref(), Some("#40f840"));
        assert_eq!(name[1].colour.as_deref(), Some("#f84040"));
        // A colour that breaks off, and one without any text.
        assert_eq!(
            plain(&pieces(b"ab\x1b\x01")),
            "ab\u{1}".trim_end_matches('\u{1}')
        );
        assert!(pieces(b"\x1b\x01\x02\x03").is_empty());
    }

    #[test]
    fn old_encodings_and_tricks_are_harmless() {
        assert_eq!(plain(&pieces(b"Stra\xdfe")), "Straße");
        assert_eq!(plain(&pieces("Straße".as_bytes())), "Straße");
        // Both in one name, as a server really sends it.
        let both = b"\xc2\xabBrothers\xbb\xa0TAM\xa0Chicago\xc2";
        assert_eq!(plain(&pieces(both)), "«Brothers» TAM Chicago");
        assert_eq!(clean("a\u{202e}b\0c\n  d"), "abc d");
        assert_eq!(clean(&"x".repeat(500)).len(), MAX_TEXT);
        assert_eq!(plain(&pieces(&[b'x'; 500])).len(), MAX_TEXT);
        // Made into UTF-8 twice, as a server and the web list show it.
        let twice = "Elite \u{c2}» Server \u{c2}« \u{c3}\u{bc}ber";
        assert_eq!(plain(&pieces(twice.as_bytes())), "Elite » Server « über");
        assert_eq!(from_web(twice), "Elite » Server « über");
        for name in [
            "CAFÉ Âme né à 5€",
            "Spaß» Server",
            "¤Ø¤ Clan",
            "É®",
            "Â",
            "»Âme«",
        ] {
            assert_eq!(from_web(name), name);
            assert_eq!(plain(&pieces(name.as_bytes())), name);
        }
        // Markup stays what it is: text.
        assert_eq!(
            clean("<img src=x onerror=alert(1)>"),
            "<img src=x onerror=alert(1)>"
        );
    }

    #[test]
    fn names_from_the_web_list_lose_their_remains_of_colours() {
        assert_eq!(from_web("Classic ~~~&gt; Grapple"), "Classic ~~~> Grapple");
        assert_eq!(
            from_web("\u{1b}\u{fffd})EAnonymous Onslaught"),
            "Anonymous Onslaught"
        );
        assert_eq!(
            from_web("\u{1b}\u{1}\u{fffd}\u{fffd}UT2004.BEST \u{1b}UUUASSAULT"),
            "UT2004.BEST ASSAULT"
        );
        // Two of the three bytes happened to be one valid character.
        assert_eq!(from_web("\u{1b}é@Name"), "Name");
        assert_eq!(from_web("end\u{1b}"), "end");
    }

    /// As a server of Unreal Tournament 2004 sends it, with a colour for
    /// every letter.
    #[test]
    fn a_letter_torn_in_two_by_a_colour_is_put_together() {
        let sent = b"\x1b\xe6\x48\x8fFails \x1b\xe6\x4d\x79\xc3\x82\x1b\xe7\x4d\x74\xc2\xbb \x1b\xe6\x4f\x6aElite";
        let pieces = pieces(sent);
        assert_eq!(plain(&pieces), "Fails » Elite");
        assert_eq!(pieces[1].text, "»");
        assert_eq!(pieces[1].colour.as_deref(), Some("#e64d79"));
        // Cut off in the middle of the last one.
        for end in ["\u{c2}", "\u{e2}\u{80}"] {
            let cut = format!("Fails \u{c2}» Elite{end}");
            assert_eq!(plain(&super::pieces(cut.as_bytes())), "Fails » Elite");
            assert_eq!(from_web(&cut), "Fails » Elite");
        }
        assert_eq!(from_web("\u{c2}» \u{e2}x"), "\u{c2}» \u{e2}x");
        // One that is right stays, its colours too.
        let sent = "\u{1b}abcÂ\u{1b}abdme »";
        let right = super::pieces(sent.as_bytes());
        assert_eq!(plain(&right), "Âme »");
        assert_eq!(right.len(), 2);
    }
}
