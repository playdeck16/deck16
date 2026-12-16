// SPDX-License-Identifier: GPL-3.0-only

//! The signed envelope: a document plus signatures over its exact bytes.
//!
//! ```json
//! {
//!   "format": "deck16-signed-v1",
//!   "content_type": "catalog",
//!   "payload": "<base64 of the document>",
//!   "signatures": [
//!     { "key_id": "0123456789abcdef", "algorithm": "ed25519", "signature": "<base64>" }
//!   ]
//! }
//! ```
//!
//! The document is carried as base64 so that the signed bytes can never be
//! changed by reformatting. A signature covers `format`, `content_type` and
//! the payload together (see [`signing_message`]), so a signature made for one
//! kind of document can never be reused for another.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};

use super::keys::key_id;

/// Identifies this envelope layout and is part of every signed message.
pub const ENVELOPE_FORMAT: &str = "deck16-signed-v1";
/// `content_type` of a game catalog.
pub const CONTENT_TYPE_CATALOG: &str = "catalog";
/// The only signature algorithm in use.
pub const ALGORITHM_ED25519: &str = "ed25519";
/// More signatures than this are never needed and are treated as an error.
pub const MAX_SIGNATURES: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedEnvelope {
    pub format: String,
    pub content_type: String,
    /// The document, base64 encoded.
    pub payload: String,
    pub signatures: Vec<EnvelopeSignature>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvelopeSignature {
    /// Short identifier of the public key (see [`key_id`]).
    pub key_id: String,
    pub algorithm: String,
    /// The signature, base64 encoded.
    pub signature: String,
}

/// The exact bytes a signature covers: format, content type and payload,
/// separated by NUL bytes (which neither name can contain).
pub fn signing_message(content_type: &str, payload: &[u8]) -> Vec<u8> {
    let mut message =
        Vec::with_capacity(ENVELOPE_FORMAT.len() + content_type.len() + payload.len() + 2);
    message.extend_from_slice(ENVELOPE_FORMAT.as_bytes());
    message.push(0);
    message.extend_from_slice(content_type.as_bytes());
    message.push(0);
    message.extend_from_slice(payload);
    message
}

/// Wraps `payload` in an envelope signed with every key in `keys`.
///
/// Signing with two keys at once is how a key change is rolled out: apps that
/// only know the old key and apps that only know the new one both accept it.
pub fn sign_payload(content_type: &str, payload: &[u8], keys: &[&SigningKey]) -> SignedEnvelope {
    let message = signing_message(content_type, payload);
    let signatures = keys
        .iter()
        .map(|key| EnvelopeSignature {
            key_id: key_id(key.verifying_key().as_bytes()),
            algorithm: ALGORITHM_ED25519.to_owned(),
            signature: BASE64.encode(key.sign(&message).to_bytes()),
        })
        .collect();
    SignedEnvelope {
        format: ENVELOPE_FORMAT.to_owned(),
        content_type: content_type.to_owned(),
        payload: BASE64.encode(payload),
        signatures,
    }
}

impl SignedEnvelope {
    /// The envelope as the JSON text that is published.
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("envelope serialises");
        text.push('\n');
        text
    }

    /// Decodes the payload without checking any signature.
    pub fn decode_payload(&self) -> Result<Vec<u8>, base64::DecodeError> {
        BASE64.decode(&self.payload)
    }
}

/// Reads an Ed25519 private key stored as 64 hex digits (the 32-byte seed).
/// Blank lines and lines starting with `#` are ignored, so a key file can
/// carry a comment that says what it is.
pub fn signing_key_from_hex(text: &str) -> Result<SigningKey, String> {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    let line = lines.next().ok_or("the key file contains no key")?;
    if lines.next().is_some() {
        return Err("the key file contains more than one line of data".to_owned());
    }
    let seed = decode_hex_32(line).ok_or("the key must be exactly 64 hex digits")?;
    Ok(SigningKey::from_bytes(&seed))
}

/// Decodes exactly 64 hex digits.
pub fn decode_hex_32(text: &str) -> Option<[u8; 32]> {
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, pair) in bytes.chunks(2).enumerate() {
        let high = (pair[0] as char).to_digit(16)?;
        let low = (pair[1] as char).to_digit(16)?;
        out[i] = (high * 16 + low) as u8;
    }
    Some(out)
}
