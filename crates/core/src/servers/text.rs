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
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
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
    let mut out: Vec<Piece> = Vec::new();
    let mut length = 0;
    for (colour, raw) in found {
        let mut text = String::new();
        for c in decode(&raw).chars() {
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
    clean(&out)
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
        assert_eq!(clean("a\u{202e}b\0c\n  d"), "abc d");
        assert_eq!(clean(&"x".repeat(500)).len(), MAX_TEXT);
        assert_eq!(plain(&pieces(&[b'x'; 500])).len(), MAX_TEXT);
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
}
