// SPDX-License-Identifier: GPL-3.0-only

//! Acceptance tests for the signed catalog: the example catalog is complete
//! and consistent, and tampered, outdated or too-new catalogs are rejected.
//!
//! The checks that depend on a policy pass the test key explicitly, so they
//! behave the same in debug and release builds. Only the tests at the end look
//! at the keys compiled into this build.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use deck16_core::api::ErrorInfo;
use deck16_core::catalog::envelope::{signing_key_from_hex, EnvelopeSignature};
use deck16_core::catalog::state::load_sequence;
use deck16_core::catalog::{
    accept_catalog, key_id, sign_payload, validate, verify_catalog, Catalog, CatalogError,
    DataRole, DiscInstaller, SignedEnvelope, Stability, TrustedKey, VerifyPolicy,
    CONTENT_TYPE_CATALOG, MAX_ENVELOPE_BYTES,
};
use deck16_core::platform::{Arch, Os};
use ed25519_dalek::SigningKey;
use serde_json::{json, Value};

const EXAMPLE_CATALOG: &[u8] = include_bytes!("../../../catalog/catalog.json");
const CATALOG_SCHEMA: &str = include_str!("../../../catalog/schema/catalog.schema.json");
const TEST_KEY_FILE: &str = include_str!("../../../testdata/keys/TEST-ONLY-catalog-signing.key");
const SIGNED_EXAMPLE: &[u8] = include_bytes!("../../../testdata/catalog/catalog.test-signed.json");

fn test_key() -> SigningKey {
    signing_key_from_hex(TEST_KEY_FILE).unwrap()
}

/// A key nobody trusts.
fn stranger_key() -> SigningKey {
    SigningKey::from_bytes(&[42u8; 32])
}

fn trusted(name: &'static str, key: &SigningKey) -> TrustedKey {
    TrustedKey {
        name,
        public_key: key.verifying_key().to_bytes(),
    }
}

/// A policy that trusts the test key, at app version 0.1.0.
fn policy(min_sequence: u64) -> VerifyPolicy {
    VerifyPolicy {
        trusted_keys: vec![trusted("test", &test_key())],
        app_version: semver::Version::new(0, 1, 0),
        min_sequence,
    }
}

fn sign(payload: &[u8], keys: &[&SigningKey]) -> Vec<u8> {
    sign_payload(CONTENT_TYPE_CATALOG, payload, keys)
        .to_json()
        .into_bytes()
}

/// A change applied to the example catalog to make it wrong in one way.
type Change = Box<dyn Fn(&mut Value)>;

fn example_value() -> Value {
    serde_json::from_slice(EXAMPLE_CATALOG).unwrap()
}

/// The example catalog with one change applied, as catalog bytes.
fn changed(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value = example_value();
    change(&mut value);
    serde_json::to_vec_pretty(&value).unwrap()
}

fn rejection(envelope: &[u8], policy: &VerifyPolicy) -> CatalogError {
    verify_catalog(envelope, policy).expect_err("the catalog must be rejected")
}

// ---------------------------------------------------------------------------
// The example catalog
// ---------------------------------------------------------------------------

#[test]
fn example_catalog_parses_and_is_consistent() {
    let catalog: Catalog = serde_json::from_slice(EXAMPLE_CATALOG).unwrap();
    assert_eq!(validate(&catalog), Vec::<String>::new());
    assert_eq!(catalog.schema_version, 1);
    assert!(catalog.sequence >= 1);
}

#[test]
fn example_catalog_matches_the_json_schema() {
    let schema: Value = serde_json::from_str(CATALOG_SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).expect("the schema itself is valid");
    let instance = example_value();
    let errors: Vec<String> = validator
        .iter_errors(&instance)
        .map(|e| format!("{} at {}", e, e.instance_path()))
        .collect();
    assert_eq!(errors, Vec::<String>::new());
}

#[test]
fn json_schema_rejects_what_the_rules_reject() {
    let schema: Value = serde_json::from_str(CATALOG_SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let cases: Vec<(&str, Change)> = vec![
        ("unknown property", Box::new(|v| v["surprise"] = json!(1))),
        (
            "http address",
            Box::new(|v| v["games"][0]["terms"]["url"] = json!("http://legal.epicgames.com/tos")),
        ),
        (
            "short checksum",
            Box::new(|v| v["games"][0]["data"][0]["file"]["sha256"] = json!("abc123")),
        ),
        (
            "path leaving the install directory",
            Box::new(|v| {
                v["games"][0]["versions"][0]["builds"][0]["executable"] = json!("../../bin/sh")
            }),
        ),
        (
            "macOS build without signature",
            Box::new(|v| {
                v["games"][0]["versions"][0]["builds"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("code_signature");
            }),
        ),
        (
            "unsupported without reason",
            Box::new(|v| v["games"][0]["platforms"]["linux"] = json!({ "supported": false })),
        ),
        (
            "unknown placeholder",
            Box::new(|v| v["games"][0]["install"]["macos"]["data_dir"] = json!("{temp}/ut")),
        ),
        ("sequence zero", Box::new(|v| v["sequence"] = json!(0))),
        (
            "display name for a language",
            Box::new(|v| v["games"][0]["languages"][0]["name"] = json!("English")),
        ),
        (
            "language without a tag",
            Box::new(|v| {
                v["games"][0]["languages"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("locale");
            }),
        ),
        (
            "language tag that is none",
            Box::new(|v| v["games"][0]["languages"][0]["locale"] = json!("English")),
        ),
        (
            "display name for a graphics preset",
            Box::new(|v| v["games"][0]["graphics_presets"][0]["name"] = json!("Classic")),
        ),
        (
            "launch argument with a line break",
            Box::new(|v| {
                v["games"][0]["versions"][0]["builds"][0]["launch_args"] =
                    json!(["-windowed\n-exec=evil"])
            }),
        ),
        (
            "empty launch argument",
            Box::new(|v| v["games"][0]["versions"][0]["builds"][0]["launch_args"] = json!([""])),
        ),
        (
            "exclude pattern leaving the package",
            Box::new(|v| v["games"][0]["data"][0]["exclude"] = json!(["../System/*.ini"])),
        ),
        (
            "absolute exclude pattern",
            Box::new(|v| v["games"][0]["data"][0]["exclude"] = json!(["/etc/passwd"])),
        ),
    ];
    for (name, change) in cases {
        let mut instance = example_value();
        change(&mut instance);
        assert!(!validator.is_valid(&instance), "schema accepted: {name}");
    }
}

/// The JSON schema and the rules in the core are two descriptions of the
/// same thing. For values at the edges they must give the same answer.
#[test]
fn schema_and_core_rules_agree_at_the_edges() {
    let schema: Value = serde_json::from_str(CATALOG_SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let launch = |value: String| -> Change {
        Box::new(move |v| {
            v["games"][0]["versions"][0]["builds"][0]["launch_args"] = json!([value.clone()])
        })
    };
    let exclude = |value: String| -> Change {
        Box::new(move |v| v["games"][0]["data"][0]["exclude"] = json!([value.clone()]))
    };
    let cases: Vec<(&str, bool, Change)> = vec![
        // Lengths count characters, not bytes.
        ("argument of 256 characters", true, launch("x".repeat(256))),
        ("argument of 257 characters", false, launch("x".repeat(257))),
        (
            "argument of 256 umlauts (512 bytes)",
            true,
            launch("ä".repeat(256)),
        ),
        ("argument of 257 umlauts", false, launch("ä".repeat(257))),
        ("pattern of 256 characters", true, exclude("é".repeat(256))),
        ("pattern of 257 characters", false, exclude("é".repeat(257))),
        // Control characters include U+007F to U+009F.
        ("argument with U+007F", false, launch("a\u{7f}b".to_owned())),
        ("argument with U+0085", false, launch("a\u{85}b".to_owned())),
        ("argument with U+00A0", true, launch("a\u{a0}b".to_owned())),
        (
            "pattern with U+007F",
            false,
            exclude("Sys\u{7f}tem".to_owned()),
        ),
        (
            "pattern with U+009F",
            false,
            exclude("Sys\u{9f}tem".to_owned()),
        ),
        ("pattern with a tab", false, exclude("Sys\ttem".to_owned())),
        (
            "pattern with wildcards",
            true,
            exclude("System/*.d??".to_owned()),
        ),
        (
            "executable with U+0085",
            false,
            Box::new(|v| {
                v["games"][0]["versions"][0]["builds"][0]["executable"] = json!("Sys\u{85}/ut")
            }),
        ),
        (
            "file name with U+007F",
            false,
            Box::new(|v| v["games"][0]["data"][0]["file"]["name"] = json!("disc\u{7f}.iso")),
        ),
        (
            "file name that is a dot",
            false,
            Box::new(|v| v["games"][0]["data"][0]["file"]["name"] = json!("..")),
        ),
        (
            "name of spaces only",
            false,
            Box::new(|v| v["games"][0]["name"] = json!("   ")),
        ),
        (
            "name with U+009B",
            false,
            Box::new(|v| v["games"][0]["name"] = json!("Unreal\u{9b}Tournament")),
        ),
        (
            "name with an umlaut",
            true,
            Box::new(|v| v["games"][0]["name"] = json!("Unreal Tournament für alle")),
        ),
    ];
    for (name, valid, change) in cases {
        let mut instance = example_value();
        change(&mut instance);
        assert_eq!(validator.is_valid(&instance), valid, "schema: {name}");
        let catalog: Catalog = serde_json::from_value(instance).unwrap();
        let problems = validate(&catalog);
        assert_eq!(problems.is_empty(), valid, "core: {name}: {problems:?}");
    }
}

#[test]
fn example_catalog_has_ut99_complete_for_all_three_systems() {
    let catalog: Catalog = serde_json::from_slice(EXAMPLE_CATALOG).unwrap();
    let ut99 = catalog.game("ut99").expect("ut99 is in the catalog");
    let recommended = ut99.recommended().expect("recommended version exists");
    assert_eq!(recommended.id, "469e");

    for os in Os::ALL {
        assert!(ut99.is_supported_on(os), "ut99 supported on {os}");
        let layout = ut99.install.get(os).unwrap().as_ref();
        let layout = layout.unwrap_or_else(|| panic!("install layout for {os}"));
        assert!(!layout.install_dirs.is_empty());
        assert_eq!(layout.ini_files.game, "UnrealTournament.ini");
        let defaults = ut99.defaults.get(os).unwrap().as_ref();
        let defaults = defaults.unwrap_or_else(|| panic!("defaults for {os}"));
        assert!(ut99.languages.iter().any(|l| l.code == defaults.language));

        // Every version offers a build for both 64-bit architectures on every system.
        for version in &ut99.versions {
            for arch in [Arch::X86_64, Arch::Arm64] {
                let found = version
                    .build_for(os, arch)
                    .unwrap_or_else(|| panic!("{} has no build for {os} {arch}", version.id));
                assert_eq!(found.build.file.sha256.len(), 64);
                assert!(found
                    .build
                    .file
                    .url
                    .starts_with("https://github.com/OldUnreal/"));
                assert!(found.build.ucc.is_some());
                if os == Os::Macos {
                    let signature = found.build.code_signature.as_ref().unwrap();
                    assert_eq!(signature.team_id, "PXDZ44MGX8");
                    assert!(!found.emulated);
                }
            }
        }
    }

    // 469e has no 64-bit Windows build; the 32-bit one is used through emulation.
    let windows = recommended.build_for(Os::Windows, Arch::X86_64).unwrap();
    assert!(windows.emulated);
    assert_eq!(windows.build.arch, vec![Arch::X86]);
    // 469f has a native one, which wins.
    let rc = ut99.version("469f-rc7").unwrap();
    assert!(!rc.build_for(Os::Windows, Arch::X86_64).unwrap().emulated);
    assert!(rc.build_for(Os::Windows, Arch::Arm64).unwrap().emulated);
    assert!(!rc.build_for(Os::Windows, Arch::X86).unwrap().emulated);

    // Game data: the disc image with its permitted source, Bonus Pack 4 without one.
    let disc = ut99.data.iter().find(|d| d.id == "ut99-goty-cd1").unwrap();
    assert_eq!(disc.role, DataRole::Base);
    assert_eq!(disc.file.size, 649_633_792);
    assert_eq!(
        disc.file.sha256,
        "e184984ca88f001c5ddd52035d76cd64e266e26c74975161b5ed72366c74704f"
    );
    assert!(disc.sources.iter().any(|s| s.provider == "archive.org"));
    let bonus = ut99
        .data
        .iter()
        .find(|d| d.id == "ut99-bonus-pack-4")
        .unwrap();
    assert_eq!(bonus.role, DataRole::Optional);
    assert!(bonus.sources.is_empty());

    assert_eq!(ut99.languages.len(), 10);
    assert_eq!(
        ut99.terms.url,
        "https://legal.epicgames.com/en-US/epicgames/tos"
    );
    // No preset has been tested by us yet, so none is offered anywhere; the
    // game itself was installed and started on macOS only.
    assert_eq!(ut99.graphics_presets.len(), 3);
    for os in Os::ALL {
        assert!(ut99.graphics_presets.iter().all(|p| !p.is_offered_on(os)));
        assert_eq!(recommended.is_tested_on(os), os == Os::Macos);
    }
}

/// What the installer relies on for the two games added after UT99.
#[test]
fn unreal_and_ut2004_are_described_completely() {
    let catalog: Catalog = serde_json::from_slice(EXAMPLE_CATALOG).unwrap();
    for (id, bundle_id, sources, folders) in [
        ("unreal", "com.oldunreal.unreal", 1, 5),
        ("ut2004", "com.oldunreal.UT2004", 2, 13),
    ] {
        let game = catalog.game(id).unwrap();
        // OldUnreal has no final release of either patch.
        assert_eq!(game.stability, Stability::Testing, "{id}");
        let version = game.recommended().unwrap();
        for os in Os::ALL {
            for arch in [Arch::X86_64, Arch::Arm64] {
                let build = version.build_for(os, arch).unwrap().build;
                assert!(build.file.url.starts_with("https://github.com/OldUnreal/"));
                if os == Os::Macos {
                    let signature = build.code_signature.as_ref().unwrap();
                    assert_eq!(signature.team_id, "PXDZ44MGX8");
                    assert_eq!(signature.bundle_id, bundle_id);
                }
            }
        }
        let disc = game.data.iter().find(|d| d.role == DataRole::Base).unwrap();
        assert_eq!(disc.sources.len(), sources, "{id}");
        assert_eq!(disc.folders.len(), folders, "{id}");
        // The disc's old programs must never reach the data directory.
        assert!(disc.folders.iter().all(|f| f.to != "System"), "{id}");
    }
    // Epic allowed OldUnreal alone to hand out UT2004: only from their servers.
    let ut2004 = catalog.game("ut2004").unwrap();
    for source in &ut2004.data[0].sources {
        assert!(source.url.contains(".oldunreal.net/"), "{}", source.url);
    }
    assert_eq!(ut2004.data[0].installer, Some(DiscInstaller::Installshield));
}

#[test]
fn committed_signed_example_matches_the_catalog_source() {
    let envelope: SignedEnvelope = serde_json::from_slice(SIGNED_EXAMPLE).unwrap();
    assert_eq!(
        envelope.decode_payload().unwrap(),
        EXAMPLE_CATALOG,
        "testdata/catalog/catalog.test-signed.json is out of date; run \
         `cargo run -p deck16-sign -- sign --test-key testdata/keys/TEST-ONLY-catalog-signing.key \
         --previous <the test-signed catalog before this one> \
         --in catalog/catalog.json --out testdata/catalog/catalog.test-signed.json`"
    );
    let verified = verify_catalog(SIGNED_EXAMPLE, &policy(0)).unwrap();
    assert_eq!(
        verified.catalog.game("ut99").unwrap().name,
        "Unreal Tournament"
    );
}

// ---------------------------------------------------------------------------
// Acceptance and rejection
// ---------------------------------------------------------------------------

#[test]
fn a_correctly_signed_catalog_is_accepted() {
    let key = test_key();
    let verified = verify_catalog(&sign(EXAMPLE_CATALOG, &[&key]), &policy(0)).unwrap();
    assert_eq!(verified.signed_by, "test");
    assert_eq!(verified.key_id, key_id(&key.verifying_key().to_bytes()));
    let source: Value = serde_json::from_slice(EXAMPLE_CATALOG).unwrap();
    assert_eq!(verified.catalog.sequence, source["sequence"]);
}

#[test]
fn a_changed_payload_is_rejected() {
    let mut envelope: SignedEnvelope =
        serde_json::from_slice(&sign(EXAMPLE_CATALOG, &[&test_key()])).unwrap();
    // Point the download at another host; the signature no longer fits.
    let tampered = String::from_utf8(EXAMPLE_CATALOG.to_vec())
        .unwrap()
        .replace(
            "https://archive.org/download/",
            "https://evil.example/download/",
        );
    assert_ne!(tampered.as_bytes(), EXAMPLE_CATALOG);
    envelope.payload = BASE64.encode(tampered);
    let error = rejection(envelope.to_json().as_bytes(), &policy(0));
    assert_eq!(error, CatalogError::BadSignature { key: "test" });
    assert_eq!(error.code(), "bad-signature");
}

#[test]
fn a_single_flipped_bit_is_rejected() {
    let mut payload = EXAMPLE_CATALOG.to_vec();
    let mut envelope: SignedEnvelope =
        serde_json::from_slice(&sign(&payload, &[&test_key()])).unwrap();
    let position = payload.len() / 2;
    payload[position] ^= 0x01;
    envelope.payload = BASE64.encode(&payload);
    assert_eq!(
        rejection(envelope.to_json().as_bytes(), &policy(0)).code(),
        "bad-signature"
    );
}

#[test]
fn a_changed_signature_is_rejected() {
    let mut envelope: SignedEnvelope =
        serde_json::from_slice(&sign(EXAMPLE_CATALOG, &[&test_key()])).unwrap();
    let mut signature = BASE64.decode(&envelope.signatures[0].signature).unwrap();
    signature[10] ^= 0xff;
    envelope.signatures[0].signature = BASE64.encode(signature);
    assert_eq!(
        rejection(envelope.to_json().as_bytes(), &policy(0)).code(),
        "bad-signature"
    );

    envelope.signatures[0].signature = "not base64 at all".to_owned();
    assert_eq!(
        rejection(envelope.to_json().as_bytes(), &policy(0)).code(),
        "bad-signature"
    );
}

#[test]
fn a_catalog_signed_by_an_unknown_key_is_rejected() {
    let error = rejection(&sign(EXAMPLE_CATALOG, &[&stranger_key()]), &policy(0));
    assert_eq!(error, CatalogError::NoTrustedSignature);
    assert_eq!(error.code(), "untrusted-signature");
}

#[test]
fn a_stranger_cannot_borrow_a_trusted_key_id() {
    // Signed by the stranger, but labelled with the trusted key's id.
    let mut envelope: SignedEnvelope =
        serde_json::from_slice(&sign(EXAMPLE_CATALOG, &[&stranger_key()])).unwrap();
    envelope.signatures[0].key_id = key_id(&test_key().verifying_key().to_bytes());
    assert_eq!(
        rejection(envelope.to_json().as_bytes(), &policy(0)).code(),
        "bad-signature"
    );
}

#[test]
fn an_unsigned_catalog_is_rejected() {
    let mut envelope: SignedEnvelope =
        serde_json::from_slice(&sign(EXAMPLE_CATALOG, &[&test_key()])).unwrap();
    envelope.signatures.clear();
    assert_eq!(
        rejection(envelope.to_json().as_bytes(), &policy(0)).code(),
        "untrusted-signature"
    );
    // The bare catalog document is not an envelope at all.
    assert_eq!(
        rejection(EXAMPLE_CATALOG, &policy(0)).code(),
        "malformed-envelope"
    );
    assert_eq!(rejection(b"", &policy(0)).code(), "malformed-envelope");
}

#[test]
fn an_older_catalog_is_rejected() {
    let key = test_key();
    let sequence_5 = sign(&changed(|v| v["sequence"] = json!(5)), &[&key]);
    // Seen nothing, or exactly this one before: fine.
    assert!(verify_catalog(&sequence_5, &policy(0)).is_ok());
    assert!(verify_catalog(&sequence_5, &policy(5)).is_ok());
    // Already accepted number 6: number 5 must not come back.
    let error = rejection(&sequence_5, &policy(6));
    assert_eq!(error, CatalogError::Rollback { found: 5, seen: 6 });
    assert_eq!(error.code(), "rollback");
}

#[test]
fn a_catalog_with_a_newer_schema_is_rejected() {
    let newer = sign(&changed(|v| v["schema_version"] = json!(2)), &[&test_key()]);
    let error = rejection(&newer, &policy(0));
    assert_eq!(
        error,
        CatalogError::SchemaTooNew {
            found: 2,
            supported: 1
        }
    );
    assert_eq!(error.code(), "schema-too-new");

    // A future schema may look completely different apart from the header.
    let alien = serde_json::to_vec(&json!({
        "schema_version": 7,
        "sequence": 900,
        "min_app_version": "0.1.0",
        "titles": { "ut99": "?" }
    }))
    .unwrap();
    assert_eq!(
        rejection(&sign(&alien, &[&test_key()]), &policy(0)).code(),
        "schema-too-new"
    );

    let ancient = sign(&changed(|v| v["schema_version"] = json!(0)), &[&test_key()]);
    assert_eq!(rejection(&ancient, &policy(0)).code(), "schema-too-old");
}

#[test]
fn a_catalog_that_needs_a_newer_app_is_rejected() {
    let key = test_key();
    let needs_0_2 = sign(&changed(|v| v["min_app_version"] = json!("0.2.0")), &[&key]);
    let error = rejection(&needs_0_2, &policy(0));
    assert_eq!(
        error,
        CatalogError::AppTooOld {
            required: "0.2.0".to_owned(),
            app: "0.1.0".to_owned()
        }
    );
    assert_eq!(error.code(), "app-too-old");

    // The same catalog is fine for an app that is new enough.
    let mut newer_app = policy(0);
    newer_app.app_version = semver::Version::new(0, 2, 0);
    assert!(verify_catalog(&needs_0_2, &newer_app).is_ok());

    let nonsense = sign(&changed(|v| v["min_app_version"] = json!("soon")), &[&key]);
    assert_eq!(rejection(&nonsense, &policy(0)).code(), "malformed-catalog");
}

#[test]
fn a_signature_for_another_kind_of_document_is_rejected() {
    // The same bytes signed as a "mod-index" must not pass as a catalog.
    let key = test_key();
    let other = sign_payload("mod-index", EXAMPLE_CATALOG, &[&key]);
    assert_eq!(
        rejection(other.to_json().as_bytes(), &policy(0)).code(),
        "wrong-content-type"
    );
    let mut relabelled = other;
    relabelled.content_type = CONTENT_TYPE_CATALOG.to_owned();
    assert_eq!(
        rejection(relabelled.to_json().as_bytes(), &policy(0)).code(),
        "bad-signature"
    );
}

#[test]
fn an_unknown_envelope_format_is_rejected() {
    let mut envelope: SignedEnvelope =
        serde_json::from_slice(&sign(EXAMPLE_CATALOG, &[&test_key()])).unwrap();
    envelope.format = "deck16-signed-v2".to_owned();
    assert_eq!(
        rejection(envelope.to_json().as_bytes(), &policy(0)).code(),
        "unsupported-envelope"
    );
}

#[test]
fn key_rotation_works_with_two_signatures() {
    let old = test_key();
    let new = SigningKey::from_bytes(&[7u8; 32]);
    let both = sign(EXAMPLE_CATALOG, &[&old, &new]);

    // An app that only knows the old key, one that only knows the new key, and
    // one that knows both all accept the catalog.
    for keys in [
        vec![trusted("old", &old)],
        vec![trusted("new", &new)],
        vec![trusted("old", &old), trusted("new", &new)],
    ] {
        let mut p = policy(0);
        p.trusted_keys = keys;
        assert!(verify_catalog(&both, &p).is_ok());
    }

    // One good signature does not excuse a broken one from a trusted key.
    let mut envelope: SignedEnvelope = serde_json::from_slice(&both).unwrap();
    envelope.signatures[1].signature = BASE64.encode([0u8; 64]);
    let mut p = policy(0);
    p.trusted_keys = vec![trusted("old", &old), trusted("new", &new)];
    assert_eq!(
        rejection(envelope.to_json().as_bytes(), &p),
        CatalogError::BadSignature { key: "new" }
    );
}

#[test]
fn too_many_signatures_and_oversized_files_are_rejected() {
    let mut envelope: SignedEnvelope =
        serde_json::from_slice(&sign(EXAMPLE_CATALOG, &[&test_key()])).unwrap();
    let extra = EnvelopeSignature {
        key_id: "ffffffffffffffff".to_owned(),
        algorithm: "ed25519".to_owned(),
        signature: BASE64.encode([0u8; 64]),
    };
    envelope.signatures.extend(std::iter::repeat_n(extra, 8));
    assert_eq!(
        rejection(envelope.to_json().as_bytes(), &policy(0)).code(),
        "malformed-envelope"
    );

    let huge = vec![b' '; MAX_ENVELOPE_BYTES + 1];
    assert_eq!(rejection(&huge, &policy(0)).code(), "catalog-too-large");
}

#[test]
fn a_signed_but_inconsistent_catalog_is_rejected() {
    let key = test_key();
    let cases: Vec<(&str, Change)> = vec![
        (
            "recommended_version",
            Box::new(|v| v["games"][0]["recommended_version"] = json!("470")),
        ),
        (
            "must start with https://",
            Box::new(|v| {
                v["games"][0]["data"][0]["sources"][0]["url"] =
                    json!("http://archive.org/download/ut-goty/UT_GOTY_CD1.iso")
            }),
        ),
        (
            "64 lower-case hex digits",
            Box::new(|v| {
                v["games"][0]["versions"][0]["builds"][0]["file"]["sha256"] = json!("E184")
            }),
        ),
        (
            "relative path",
            Box::new(|v| {
                v["games"][0]["versions"][0]["builds"][1]["executable"] =
                    json!("../../Windows/System32/cmd.exe")
            }),
        ),
        (
            "gives no reason",
            Box::new(|v| {
                v["games"][0]["platforms"]["linux"] = json!({ "supported": false });
            }),
        ),
        (
            "install.windows is missing",
            Box::new(|v| v["games"][0]["install"]["windows"] = Value::Null),
        ),
        (
            "used twice",
            Box::new(|v| {
                let game = v["games"][0].clone();
                v["games"].as_array_mut().unwrap().push(game);
            }),
        ),
        (
            "unknown placeholder",
            Box::new(|v| v["games"][0]["install"]["linux"]["data_dir"] = json!("{tmp}/utpg")),
        ),
        (
            "plain host",
            Box::new(|v| {
                v["games"][0]["terms"]["url"] = json!("https://user:secret@legal.epicgames.com/tos")
            }),
        ),
        (
            "needs code_signature",
            Box::new(|v| {
                v["games"][0]["versions"][0]["builds"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("code_signature");
            }),
        ),
        (
            "not one of the game's languages",
            Box::new(|v| v["games"][0]["defaults"]["macos"]["language"] = json!("xx")),
        ),
        (
            "no base data package",
            Box::new(|v| v["games"][0]["data"][0]["role"] = json!("optional")),
        ),
        (
            "sequence must be 1 or higher",
            Box::new(|v| v["sequence"] = json!(0)),
        ),
        (
            "expected a tag like",
            Box::new(|v| v["games"][0]["languages"][1]["locale"] = json!("German")),
        ),
        (
            "launch argument contains control characters",
            Box::new(|v| {
                v["games"][0]["versions"][0]["builds"][0]["launch_args"] =
                    json!(["-windowed\n-exec=evil"])
            }),
        ),
        (
            "launch argument is empty",
            Box::new(|v| v["games"][0]["versions"][0]["builds"][1]["launch_args"] = json!([""])),
        ),
        (
            "launch argument is longer than",
            Box::new(|v| {
                v["games"][0]["versions"][0]["builds"][0]["launch_args"] = json!(["x".repeat(300)])
            }),
        ),
        (
            "more than 32 launch arguments",
            Box::new(|v| {
                v["games"][0]["versions"][0]["builds"][0]["launch_args"] = json!(vec!["-a"; 33])
            }),
        ),
        (
            "must be a relative path pattern",
            Box::new(|v| v["games"][0]["data"][0]["exclude"] = json!(["../System/*.ini"])),
        ),
        (
            "must be a relative path pattern",
            Box::new(|v| v["games"][0]["data"][0]["exclude"] = json!(["/etc/passwd"])),
        ),
        (
            "must be a relative path pattern",
            Box::new(|v| v["games"][0]["data"][0]["exclude"] = json!(["System\\*.dll"])),
        ),
        (
            "must be a relative path pattern",
            Box::new(|v| v["games"][0]["data"][0]["exclude"] = json!(["System//x"])),
        ),
    ];
    for (expected, change) in cases {
        let error = rejection(&sign(&changed(change), &[&key]), &policy(0));
        match &error {
            CatalogError::Invalid(problems) => assert!(
                problems.iter().any(|p| p.contains(expected)),
                "expected a problem mentioning \"{expected}\", got {problems:?}"
            ),
            other => panic!("expected invalid content for \"{expected}\", got {other:?}"),
        }
        assert_eq!(error.code(), "invalid-content");
    }
}

#[test]
fn additions_an_older_app_does_not_know_are_tolerated() {
    let payload = changed(|v| {
        v["future_top_level_field"] = json!({ "anything": [1, 2, 3] });
        v["games"][0]["future_game_field"] = json!("ignored");
        // A build for a system and a format this build has never heard of.
        let mut build = v["games"][0]["versions"][0]["builds"][0].clone();
        build["os"] = json!("haiku");
        build["arch"] = json!(["riscv64"]);
        build["file"]["format"] = json!("tar.zst");
        build.as_object_mut().unwrap().remove("code_signature");
        v["games"][0]["versions"][0]["builds"]
            .as_array_mut()
            .unwrap()
            .push(build);
    });
    let verified = verify_catalog(&sign(&payload, &[&test_key()]), &policy(0)).unwrap();
    let version = verified
        .catalog
        .game("ut99")
        .unwrap()
        .recommended()
        .unwrap();
    // The unknown build is carried along but never chosen.
    assert_eq!(version.builds.len(), 5);
    assert_eq!(version.builds[4].os, Os::Unknown);
    assert!(version.build_for(Os::Unknown, Arch::Unknown).is_none());
    assert!(version.build_for(Os::Macos, Arch::Arm64).is_some());
}

#[test]
fn an_unknown_archive_format_for_a_known_system_is_rejected() {
    // The app could not unpack it, so such a catalog has to raise
    // min_app_version instead of reaching older apps.
    let payload = changed(|v| {
        v["games"][0]["versions"][0]["builds"][2]["file"]["format"] = json!("tar.zst");
    });
    match rejection(&sign(&payload, &[&test_key()]), &policy(0)) {
        CatalogError::Invalid(problems) => {
            assert!(problems.iter().any(|p| p.contains("file.format")))
        }
        other => panic!("unexpected rejection: {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// The keys compiled into this build
// ---------------------------------------------------------------------------

/// Debug builds (the default for `cargo test`) trust the test key.
#[cfg(debug_assertions)]
#[test]
fn debug_build_accepts_the_test_signed_catalog() {
    assert!(deck16_core::catalog::test_key_trusted());
    let verified = verify_catalog(SIGNED_EXAMPLE, &VerifyPolicy::for_this_build(0)).unwrap();
    assert_eq!(verified.signed_by, "TEST-ONLY");
}

/// Release builds (`cargo test --release`) must refuse the very same file.
#[cfg(not(debug_assertions))]
#[test]
fn release_build_rejects_the_test_signed_catalog() {
    assert!(!deck16_core::catalog::test_key_trusted());
    let error = rejection(SIGNED_EXAMPLE, &VerifyPolicy::for_this_build(0));
    assert_eq!(error, CatalogError::TestKeyRejected);
    assert_eq!(error.code(), "test-key-rejected");
}

// ------------------------------------------------- accepting, in one call

#[test]
fn accepting_a_catalog_reads_checks_and_remembers_in_one_call() {
    let temp = tempfile::tempdir().unwrap();
    let state = temp.path().join("data").join("catalog-state.json");
    let first = accept_catalog(SIGNED_EXAMPLE, &state);

    if !cfg!(debug_assertions) {
        // A release build refuses the test key, and a refused catalog leaves
        // no trace.
        let error = first.unwrap_err();
        assert!(error.is_rejection());
        assert_eq!(error.code(), "test-key-rejected");
        assert!(!state.exists());
        return;
    }

    let sequence = first.unwrap().catalog.sequence;
    assert_eq!(load_sequence(&state).unwrap(), sequence);

    let newer = sign(
        &changed(|v| v["sequence"] = json!(sequence + 5)),
        &[&test_key()],
    );
    assert_eq!(
        accept_catalog(&newer, &state).unwrap().catalog.sequence,
        sequence + 5
    );
    assert_eq!(load_sequence(&state).unwrap(), sequence + 5);

    // The older one is now refused, and the record stays where it was.
    let error = accept_catalog(SIGNED_EXAMPLE, &state).unwrap_err();
    assert!(error.is_rejection());
    assert_eq!(error.code(), "rollback");
    assert_eq!(ErrorInfo::from(&error).code, "rollback");
    assert_eq!(load_sequence(&state).unwrap(), sequence + 5);

    // The same catalog again is fine.
    accept_catalog(&newer, &state).unwrap();
}

#[test]
fn a_damaged_record_stops_acceptance() {
    let temp = tempfile::tempdir().unwrap();
    let state = temp.path().join("catalog-state.json");
    std::fs::write(&state, b"{ not json").unwrap();
    let error = accept_catalog(SIGNED_EXAMPLE, &state).unwrap_err();
    assert!(!error.is_rejection());
    assert_eq!(error.code(), "state-damaged");
    assert_eq!(std::fs::read(&state).unwrap(), b"{ not json");
}

#[test]
fn the_committed_test_key_is_the_one_the_code_names() {
    let public = test_key().verifying_key().to_bytes();
    assert_eq!(
        key_id(&public),
        deck16_core::catalog::keys::TEST_CATALOG_KEY_ID
    );
}
