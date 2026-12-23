// SPDX-License-Identifier: GPL-3.0-only

//! Turning a signed envelope into a trusted [`Catalog`].

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};

use super::envelope::{
    signing_message, SignedEnvelope, ALGORITHM_ED25519, CONTENT_TYPE_CATALOG, ENVELOPE_FORMAT,
    MAX_SIGNATURES,
};
use super::keys::{trusted_catalog_keys, TrustedKey, TEST_CATALOG_KEY_ID};
use super::model::{Catalog, CatalogHeader, SCHEMA_VERSION};
use super::validate::validate;

/// Upper bound for a signed catalog file. A real catalog is a few hundred
/// kilobytes at most; anything far beyond that is not a catalog.
pub const MAX_ENVELOPE_BYTES: usize = 8 * 1024 * 1024;

/// What a catalog must satisfy to be accepted.
#[derive(Debug, Clone)]
pub struct VerifyPolicy {
    /// Keys whose signature is accepted. One valid signature is enough.
    pub trusted_keys: Vec<TrustedKey>,
    /// Version of the running app, compared with the catalog's `min_app_version`.
    pub app_version: semver::Version,
    /// The highest sequence number accepted so far. Lower ones are rejected.
    pub min_sequence: u64,
}

impl VerifyPolicy {
    /// The policy of this build: its compiled-in keys and its own version.
    pub fn for_this_build(min_sequence: u64) -> Self {
        Self {
            trusted_keys: trusted_catalog_keys(),
            app_version: crate::app_version(),
            min_sequence,
        }
    }
}

/// A catalog that passed every check.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct VerifiedCatalog {
    pub catalog: Catalog,
    /// Name of the trusted key that signed it.
    pub signed_by: &'static str,
    /// Identifier of that key.
    pub key_id: String,
}

/// Why a catalog was rejected. [`CatalogError::code`] gives a stable short
/// name for scripts and for translated messages.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CatalogError {
    #[error("the file is larger than a catalog can be ({size} bytes, limit {limit})")]
    TooLarge { size: usize, limit: usize },
    #[error("the file is not a signed Deck16 document: {0}")]
    MalformedEnvelope(String),
    #[error("unsupported envelope format \"{found}\" (this build reads \"{ENVELOPE_FORMAT}\")")]
    UnsupportedEnvelope { found: String },
    #[error("the signed document is a \"{found}\", not a catalog")]
    WrongContentType { found: String },
    #[error("the catalog is not signed with a key this build trusts")]
    NoTrustedSignature,
    #[error("the catalog is signed with the Deck16 test key, which this build does not accept")]
    TestKeyRejected,
    #[error(
        "the signature of key \"{key}\" does not match the catalog: it was altered or damaged"
    )]
    BadSignature { key: &'static str },
    #[error("the catalog content cannot be read: {0}")]
    MalformedCatalog(String),
    #[error("the catalog uses schema version {found}; this build reads version {supported}. Update Deck16.")]
    SchemaTooNew { found: u32, supported: u32 },
    #[error("the catalog uses schema version {found}, which this build no longer reads (it reads version {supported})")]
    SchemaTooOld { found: u32, supported: u32 },
    #[error("the catalog needs Deck16 {required} or newer; this is Deck16 {app}. Update Deck16.")]
    AppTooOld { required: String, app: String },
    #[error(
        "the catalog is older than one already accepted (sequence {found}, already at {seen})"
    )]
    Rollback { found: u64, seen: u64 },
    #[error("the catalog content is inconsistent:\n  - {}", .0.join("\n  - "))]
    Invalid(Vec<String>),
}

stable_codes! {
    /// Stable identifier of the rejection reason.
    CatalogError {
        CatalogError::TooLarge { .. } => "catalog-too-large",
        CatalogError::MalformedEnvelope(_) => "malformed-envelope",
        CatalogError::UnsupportedEnvelope { .. } => "unsupported-envelope",
        CatalogError::WrongContentType { .. } => "wrong-content-type",
        CatalogError::NoTrustedSignature => "untrusted-signature",
        CatalogError::TestKeyRejected => "test-key-rejected",
        CatalogError::BadSignature { .. } => "bad-signature",
        CatalogError::MalformedCatalog(_) => "malformed-catalog",
        CatalogError::SchemaTooNew { .. } => "schema-too-new",
        CatalogError::SchemaTooOld { .. } => "schema-too-old",
        CatalogError::AppTooOld { .. } => "app-too-old",
        CatalogError::Rollback { .. } => "rollback",
        CatalogError::Invalid(_) => "invalid-content",
    }
}

/// Checks a signed catalog file and returns the catalog it carries.
///
/// The checks run in a fixed order, and nothing from the document is believed
/// before its signature has been verified:
///
/// 1. size limit and envelope layout,
/// 2. signature by a trusted key over the exact payload bytes,
/// 3. schema version and minimum app version (is it too new for this build?),
/// 4. sequence number (is it older than one already accepted?),
/// 5. full parse and consistency rules.
pub fn verify_catalog(
    envelope_bytes: &[u8],
    policy: &VerifyPolicy,
) -> Result<VerifiedCatalog, CatalogError> {
    let (payload, signer) = open_envelope(
        envelope_bytes,
        CONTENT_TYPE_CATALOG,
        &policy.trusted_keys,
        MAX_ENVELOPE_BYTES,
    )?;

    // From here on the payload is known to come from a holder of a trusted key.
    let header: CatalogHeader = serde_json::from_slice(&payload)
        .map_err(|e| CatalogError::MalformedCatalog(e.to_string()))?;
    if header.schema_version > SCHEMA_VERSION {
        return Err(CatalogError::SchemaTooNew {
            found: header.schema_version,
            supported: SCHEMA_VERSION,
        });
    }
    if header.schema_version < SCHEMA_VERSION {
        return Err(CatalogError::SchemaTooOld {
            found: header.schema_version,
            supported: SCHEMA_VERSION,
        });
    }
    let required = semver::Version::parse(&header.min_app_version).map_err(|e| {
        CatalogError::MalformedCatalog(format!(
            "min_app_version \"{}\" is not a version: {e}",
            header.min_app_version
        ))
    })?;
    if required > policy.app_version {
        return Err(CatalogError::AppTooOld {
            required: required.to_string(),
            app: policy.app_version.to_string(),
        });
    }
    if header.sequence < policy.min_sequence {
        return Err(CatalogError::Rollback {
            found: header.sequence,
            seen: policy.min_sequence,
        });
    }

    let catalog: Catalog = serde_json::from_slice(&payload)
        .map_err(|e| CatalogError::MalformedCatalog(e.to_string()))?;
    let problems = validate(&catalog);
    if !problems.is_empty() {
        return Err(CatalogError::Invalid(problems));
    }

    Ok(VerifiedCatalog {
        catalog,
        signed_by: signer.name,
        key_id: signer.key_id(),
    })
}

/// Opens a signed envelope of one kind and answers with what it carries and
/// the trusted key that signed it: the size limit, the layout, the kind, and
/// a signature by a trusted key over exactly the payload. Nothing in the
/// payload is believed before that, by the catalog or by any other document
/// that travels this way.
pub(crate) fn open_envelope(
    envelope_bytes: &[u8],
    content_type: &str,
    trusted_keys: &[TrustedKey],
    limit: usize,
) -> Result<(Vec<u8>, TrustedKey), CatalogError> {
    if envelope_bytes.len() > limit {
        return Err(CatalogError::TooLarge {
            size: envelope_bytes.len(),
            limit,
        });
    }

    let envelope: SignedEnvelope = serde_json::from_slice(envelope_bytes)
        .map_err(|e| CatalogError::MalformedEnvelope(e.to_string()))?;
    if envelope.format != ENVELOPE_FORMAT {
        return Err(CatalogError::UnsupportedEnvelope {
            found: envelope.format,
        });
    }
    if envelope.content_type != content_type {
        return Err(CatalogError::WrongContentType {
            found: envelope.content_type,
        });
    }
    if envelope.signatures.is_empty() {
        return Err(CatalogError::NoTrustedSignature);
    }
    if envelope.signatures.len() > MAX_SIGNATURES {
        return Err(CatalogError::MalformedEnvelope(format!(
            "{} signatures (at most {MAX_SIGNATURES} are allowed)",
            envelope.signatures.len()
        )));
    }
    let payload = envelope.decode_payload().map_err(|e| {
        CatalogError::MalformedEnvelope(format!("payload is not valid base64: {e}"))
    })?;

    let signer = check_signatures(&envelope, &payload, trusted_keys)?;
    Ok((payload, signer))
}

/// Returns the trusted key that signed the payload.
///
/// A signature that claims a trusted key but does not verify is always fatal,
/// even if another signature in the envelope is fine: it means the file was
/// altered after signing.
fn check_signatures(
    envelope: &SignedEnvelope,
    payload: &[u8],
    trusted_keys: &[TrustedKey],
) -> Result<TrustedKey, CatalogError> {
    let message = signing_message(&envelope.content_type, payload);
    let mut accepted: Option<TrustedKey> = None;
    let mut saw_test_key = false;

    for entry in &envelope.signatures {
        let Some(key) = trusted_keys.iter().find(|k| k.key_id() == entry.key_id) else {
            if entry.key_id == TEST_CATALOG_KEY_ID {
                saw_test_key = true;
            }
            continue;
        };
        if entry.algorithm != ALGORITHM_ED25519 {
            return Err(CatalogError::BadSignature { key: key.name });
        }
        let signature = BASE64
            .decode(&entry.signature)
            .ok()
            .and_then(|bytes| Signature::from_slice(&bytes).ok())
            .ok_or(CatalogError::BadSignature { key: key.name })?;
        let verifying_key = VerifyingKey::from_bytes(&key.public_key)
            .map_err(|_| CatalogError::BadSignature { key: key.name })?;
        verifying_key
            .verify_strict(&message, &signature)
            .map_err(|_| CatalogError::BadSignature { key: key.name })?;
        accepted.get_or_insert(*key);
    }

    match accepted {
        Some(key) => Ok(key),
        None if saw_test_key => Err(CatalogError::TestKeyRejected),
        None => Err(CatalogError::NoTrustedSignature),
    }
}
