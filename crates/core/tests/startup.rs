// SPDX-License-Identifier: GPL-3.0-only

//! What the app needs before it can show anything: the catalog to start
//! with, the games as they stand for a machine, and the report of its own
//! state.
//!
//! The tests that need a catalog other than the built-in one sign it with
//! the test key. A release build does not accept that key, so those tests
//! check the opposite there: such a catalog is never used.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use deck16_core::api::ErrorInfo;
use deck16_core::catalog::envelope::signing_key_from_hex;
use deck16_core::catalog::keys::PRODUCTION_CATALOG_KEYS;
use deck16_core::catalog::state::{load_sequence, store_sequence};
use deck16_core::catalog::{
    bundled_catalog, overview, validate, verify_catalog, Catalog, CatalogSource, CatalogStore,
    SignedEnvelope, StartNoteKind, TrustedKey, UnavailableReason, VerifyPolicy,
};
use deck16_core::diagnostics::{diagnostics, Part};
use deck16_core::log::{Level, Log};
use deck16_core::platform::{Arch, Os};
use deck16_core::settings;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const CATALOG_SOURCE: &[u8] = include_bytes!("../../../catalog/catalog.json");
const CATALOG_SCHEMA: &str = include_str!("../../../catalog/schema/catalog.schema.json");
const TEST_KEY_FILE: &str = include_str!("../../../testdata/keys/TEST-ONLY-catalog-signing.key");
/// The example catalog (sequence 1), signed with the test key.
const SIGNED_EXAMPLE: &[u8] = include_bytes!("../../../testdata/catalog/catalog.test-signed.json");
/// Three games, one of them for Windows only (sequence 7), signed with the test key.
const MULTI_SOURCE: &[u8] = include_bytes!("../../../testdata/catalog/catalog.multi.json");
const SIGNED_MULTI: &[u8] =
    include_bytes!("../../../testdata/catalog/catalog.multi.test-signed.json");

const DEBUG_BUILD: bool = cfg!(debug_assertions);

fn repo(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative)
}

/// A policy that trusts only the test key, whatever the build profile.
fn test_policy() -> VerifyPolicy {
    VerifyPolicy {
        trusted_keys: vec![TrustedKey {
            name: "test",
            public_key: signing_key_from_hex(TEST_KEY_FILE)
                .unwrap()
                .verifying_key()
                .to_bytes(),
        }],
        app_version: semver::Version::new(0, 1, 0),
        min_sequence: 0,
    }
}

fn multi_catalog() -> Catalog {
    verify_catalog(SIGNED_MULTI, &test_policy())
        .unwrap()
        .catalog
}

fn note_codes(notes: &[deck16_core::catalog::StartNote]) -> Vec<&'static str> {
    notes.iter().map(|note| note.code.code()).collect()
}

fn files_in(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .map(|entries| {
            entries
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

// ---------------------------------------------------------------------------
// The signed catalogs in the repository
// ---------------------------------------------------------------------------

/// Every catalog a production key has signed is kept in `catalog/signed/`.
/// Together they are one history: no number twice, each file named after its
/// number, and the catalog source never ahead of or beside them unnoticed.
#[test]
fn signed_catalogs_form_one_history() {
    let policy = VerifyPolicy {
        trusted_keys: PRODUCTION_CATALOG_KEYS.to_vec(),
        app_version: deck16_core::app_version(),
        min_sequence: 0,
    };
    let directory = repo("catalog/signed");
    let mut newest: Option<(u64, Vec<u8>)> = None;
    let mut count = 0;
    for name in files_in(&directory) {
        let bytes = fs::read(directory.join(&name)).unwrap();
        let verified = verify_catalog(&bytes, &policy)
            .unwrap_or_else(|error| panic!("catalog/signed/{name} is not accepted: {error}"));
        let sequence = verified.catalog.sequence;
        assert_eq!(
            name,
            format!("catalog-{sequence:04}.signed.json"),
            "a signed catalog is named after its sequence number"
        );
        assert!(verified.signed_by.starts_with("catalog-"));
        if newest
            .as_ref()
            .is_none_or(|(highest, _)| sequence > *highest)
        {
            newest = Some((sequence, bytes));
        }
        count += 1;
    }
    let (highest, newest_bytes) = newest.expect("catalog/signed/ holds at least one catalog");
    assert!(count >= 1);

    // The newest one is what the app is built with.
    assert_eq!(bundled_catalog(), newest_bytes.as_slice());

    // The catalog source is either exactly the newest signed catalog, or it
    // has a higher number and waits to be signed. Changing the source and
    // keeping its number would lead to two different catalogs with one
    // number.
    let source: Value = serde_json::from_slice(CATALOG_SOURCE).unwrap();
    let source_sequence = source["sequence"].as_u64().unwrap();
    assert!(
        source_sequence >= highest,
        "catalog/catalog.json has sequence {source_sequence}, but sequence {highest} is already signed"
    );
    if source_sequence == highest {
        let envelope: SignedEnvelope = serde_json::from_slice(&newest_bytes).unwrap();
        assert!(
            envelope.decode_payload().unwrap() == CATALOG_SOURCE,
            "catalog/catalog.json was changed but still has sequence {highest}, which is already \
             signed (catalog/signed/). Raise \"sequence\" before signing it again."
        );
    }
}

// ---------------------------------------------------------------------------
// The catalog at start
// ---------------------------------------------------------------------------

#[test]
fn a_fresh_installation_starts_with_the_built_in_catalog() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("Deck16");
    let store = CatalogStore::new(&data);

    // Looking changes nothing, not even the directory.
    let looked = store.look(bundled_catalog()).unwrap();
    assert!(!data.exists());

    let start = store.load_at_start(bundled_catalog()).unwrap();
    assert_eq!(start, looked);
    assert_eq!(start.source, CatalogSource::Bundled);
    assert_eq!(start.last_accepted_sequence, Some(0));
    assert!(!start.older_than_accepted);
    assert!(start.notes.is_empty(), "{:?}", start.notes);
    assert!(start.verified.signed_by.starts_with("catalog-"));
    assert!(!start.verified.catalog.games.is_empty());

    // The built-in catalog now counts as accepted; no copy of it is kept.
    let sequence = start.verified.catalog.sequence;
    assert_eq!(load_sequence(&store.state_file()).unwrap(), sequence);
    assert_eq!(files_in(&data), ["catalog-state.json"]);

    // The second start is the same, with the record in place.
    let again = store.load_at_start(bundled_catalog()).unwrap();
    assert_eq!(again.last_accepted_sequence, Some(sequence));
    assert!(again.notes.is_empty());
}

/// The case that used to lock the app out: the record says a newer catalog
/// was accepted, its copy is gone, and the built-in catalog is older.
#[test]
fn a_record_ahead_of_every_catalog_at_hand_does_not_lock_the_app_out() {
    let temp = tempfile::tempdir().unwrap();
    let store = CatalogStore::new(temp.path());
    store_sequence(&store.state_file(), 99).unwrap();

    let start = store.load_at_start(bundled_catalog()).unwrap();
    assert_eq!(start.source, CatalogSource::Bundled);
    assert_eq!(start.last_accepted_sequence, Some(99));
    assert!(start.older_than_accepted);
    assert_eq!(note_codes(&start.notes), ["older-than-accepted"]);
    assert!(!start.verified.catalog.games.is_empty());

    // The record keeps its number: a catalog that arrives later must still
    // be at least that new.
    assert_eq!(load_sequence(&store.state_file()).unwrap(), 99);
    let error = store.accept(bundled_catalog()).unwrap_err();
    assert_eq!(error.code(), "rollback");
    assert!(!store.stored_file().exists());
}

#[test]
fn a_damaged_record_is_reported_and_left_alone() {
    let temp = tempfile::tempdir().unwrap();
    let store = CatalogStore::new(temp.path());
    fs::write(store.state_file(), "{ not json").unwrap();

    let start = store.load_at_start(bundled_catalog()).unwrap();
    assert_eq!(start.source, CatalogSource::Bundled);
    assert_eq!(start.last_accepted_sequence, None);
    assert!(!start.older_than_accepted);
    assert_eq!(note_codes(&start.notes), ["record-unusable"]);
    assert_eq!(start.notes[0].cause, Some("state-damaged"));
    assert_eq!(
        fs::read_to_string(store.state_file()).unwrap(),
        "{ not json"
    );

    // Without a readable record nothing from outside is accepted.
    let error = store.accept(bundled_catalog()).unwrap_err();
    assert_eq!(error.code(), "state-damaged");
    assert!(!error.is_rejection());
    assert!(!store.stored_file().exists());
}

#[test]
fn a_damaged_copy_is_not_used() {
    let temp = tempfile::tempdir().unwrap();
    let store = CatalogStore::new(temp.path());
    fs::write(store.stored_file(), "not a catalog").unwrap();

    let start = store.load_at_start(bundled_catalog()).unwrap();
    assert_eq!(start.source, CatalogSource::Bundled);
    assert_eq!(note_codes(&start.notes), ["stored-copy-rejected"]);
    assert_eq!(start.notes[0].cause, Some("malformed-envelope"));
    assert_eq!(start.notes[0].code, StartNoteKind::StoredCopyRejected);
}

#[test]
fn a_copy_that_was_tampered_with_is_not_used() {
    let temp = tempfile::tempdir().unwrap();
    let store = CatalogStore::new(temp.path());

    // The built-in catalog with a higher number and its old signature.
    let mut envelope: SignedEnvelope = serde_json::from_slice(bundled_catalog()).unwrap();
    let mut catalog: Value = serde_json::from_slice(&envelope.decode_payload().unwrap()).unwrap();
    catalog["sequence"] = json!(1000);
    envelope.payload = BASE64.encode(serde_json::to_vec(&catalog).unwrap());
    fs::write(store.stored_file(), envelope.to_json()).unwrap();

    let start = store.load_at_start(bundled_catalog()).unwrap();
    assert_eq!(start.source, CatalogSource::Bundled);
    assert_eq!(start.notes[0].cause, Some("bad-signature"));
    assert!(load_sequence(&store.state_file()).unwrap() < 1000);
}

#[test]
fn without_any_usable_catalog_the_start_fails_with_a_code() {
    let temp = tempfile::tempdir().unwrap();
    let store = CatalogStore::new(temp.path());
    fs::write(store.stored_file(), "not a catalog either").unwrap();

    let error = store.load_at_start(b"not a catalog").unwrap_err();
    assert_eq!(error.code(), "no-usable-catalog");
    let info = ErrorInfo::from(&error);
    assert_eq!(info.code, "no-usable-catalog");
    assert!(info.details[0].contains("malformed-envelope"), "{info:?}");
    assert!(info.details[1].contains("stored-copy-rejected"), "{info:?}");
    assert!(!store.state_file().exists());
}

#[cfg(debug_assertions)]
mod with_the_test_key {
    use super::*;

    #[test]
    fn an_accepted_catalog_is_kept_and_used_at_the_next_start() {
        let temp = tempfile::tempdir().unwrap();
        let store = CatalogStore::new(temp.path().join("Deck16"));
        store.load_at_start(bundled_catalog()).unwrap();

        let accepted = store.accept(SIGNED_MULTI).unwrap();
        assert_eq!(accepted.catalog.sequence, 7);
        assert_eq!(fs::read(store.stored_file()).unwrap(), SIGNED_MULTI);
        assert_eq!(load_sequence(&store.state_file()).unwrap(), 7);

        let start = store.load_at_start(bundled_catalog()).unwrap();
        assert_eq!(start.source, CatalogSource::Stored);
        assert_eq!(start.verified.catalog.sequence, 7);
        assert_eq!(start.verified.catalog.games.len(), 3);
        assert_eq!(start.last_accepted_sequence, Some(7));
        assert!(start.notes.is_empty());

        // An older catalog from outside is refused and the copy stays.
        let error = store.accept(SIGNED_EXAMPLE).unwrap_err();
        assert_eq!(error.code(), "rollback");
        assert_eq!(fs::read(store.stored_file()).unwrap(), SIGNED_MULTI);

        // The copy disappears: the app falls back to its built-in catalog,
        // says so, and keeps the record.
        fs::remove_file(store.stored_file()).unwrap();
        let start = store.load_at_start(bundled_catalog()).unwrap();
        assert_eq!(start.source, CatalogSource::Bundled);
        assert!(start.older_than_accepted);
        assert_eq!(note_codes(&start.notes), ["older-than-accepted"]);
        assert_eq!(load_sequence(&store.state_file()).unwrap(), 7);

        // The same catalog arrives again: everything is as before.
        store.accept(SIGNED_MULTI).unwrap();
        let start = store.load_at_start(bundled_catalog()).unwrap();
        assert_eq!(start.source, CatalogSource::Stored);
        assert!(!start.older_than_accepted);
    }

    #[test]
    fn a_newer_built_in_catalog_wins_over_an_older_copy() {
        // An app update brings a newer catalog than the copy kept so far.
        let temp = tempfile::tempdir().unwrap();
        let store = CatalogStore::new(temp.path());
        store.accept(SIGNED_EXAMPLE).unwrap();
        let older = load_sequence(&store.state_file()).unwrap();
        assert!(older < 7);

        let start = store.load_at_start(SIGNED_MULTI).unwrap();
        assert_eq!(start.source, CatalogSource::Bundled);
        assert_eq!(start.verified.catalog.sequence, 7);
        assert_eq!(start.last_accepted_sequence, Some(older));
        assert_eq!(load_sequence(&store.state_file()).unwrap(), 7);
    }

    #[test]
    fn a_crash_between_copy_and_record_is_put_right_at_the_next_start() {
        let temp = tempfile::tempdir().unwrap();
        let store = CatalogStore::new(temp.path());
        fs::write(store.stored_file(), SIGNED_MULTI).unwrap();

        let start = store.load_at_start(SIGNED_EXAMPLE).unwrap();
        assert_eq!(start.source, CatalogSource::Stored);
        assert_eq!(start.last_accepted_sequence, Some(0));
        assert_eq!(load_sequence(&store.state_file()).unwrap(), 7);
    }

    #[test]
    fn a_refused_catalog_leaves_no_copy() {
        let temp = tempfile::tempdir().unwrap();
        let store = CatalogStore::new(temp.path());
        let mut envelope: SignedEnvelope = serde_json::from_slice(SIGNED_MULTI).unwrap();
        envelope.payload = BASE64.encode(b"{}");
        let error = store.accept(envelope.to_json().as_bytes()).unwrap_err();
        assert_eq!(error.code(), "bad-signature");
        assert!(files_in(temp.path()).is_empty());
    }
}

/// A release build never works with a catalog signed with the test key,
/// wherever it comes from.
#[cfg(not(debug_assertions))]
#[test]
fn a_release_build_never_uses_a_test_signed_catalog() {
    let temp = tempfile::tempdir().unwrap();
    let store = CatalogStore::new(temp.path());

    let error = store.accept(SIGNED_MULTI).unwrap_err();
    assert_eq!(error.code(), "test-key-rejected");
    assert!(files_in(temp.path()).is_empty());

    fs::write(store.stored_file(), SIGNED_MULTI).unwrap();
    let start = store.load_at_start(bundled_catalog()).unwrap();
    assert_eq!(start.source, CatalogSource::Bundled);
    assert_eq!(note_codes(&start.notes), ["stored-copy-rejected"]);
    assert_eq!(start.notes[0].cause, Some("test-key-rejected"));

    let error = store.load_at_start(SIGNED_MULTI).unwrap_err();
    assert_eq!(error.code(), "no-usable-catalog");
}

// ---------------------------------------------------------------------------
// The games for one machine
// ---------------------------------------------------------------------------

#[test]
fn the_test_catalog_with_several_games_is_a_valid_catalog() {
    let envelope: SignedEnvelope = serde_json::from_slice(SIGNED_MULTI).unwrap();
    assert!(
        envelope.decode_payload().unwrap() == MULTI_SOURCE,
        "testdata/catalog/catalog.multi.test-signed.json is out of date; run \
         `cargo run -p deck16-sign -- sign --test-key testdata/keys/TEST-ONLY-catalog-signing.key \
         --previous testdata/catalog/catalog.test-signed.json \
         --in testdata/catalog/catalog.multi.json \
         --out testdata/catalog/catalog.multi.test-signed.json`"
    );
    let schema: Value = serde_json::from_str(CATALOG_SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let document: Value = serde_json::from_slice(MULTI_SOURCE).unwrap();
    let problems: Vec<String> = validator
        .iter_errors(&document)
        .map(|e| e.to_string())
        .collect();
    assert!(problems.is_empty(), "{problems:#?}");

    let catalog = multi_catalog();
    assert_eq!(validate(&catalog), Vec::<String>::new());
    assert_eq!(catalog.sequence, 7);
    let ids: Vec<&str> = catalog.games.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(ids, ["ut99", "test-emulated", "test-windows-only"]);
}

#[test]
fn each_game_is_judged_for_the_machine() {
    let catalog = multi_catalog();

    // An Apple silicon Mac.
    let mac = overview(&catalog, Os::Macos, Arch::Arm64);
    assert_eq!((mac.os, mac.arch), (Os::Macos, Arch::Arm64));
    let [ut99, emulated, windows_only] = mac.games.as_slice() else {
        panic!("three games expected");
    };
    assert!(ut99.available);
    assert_eq!(ut99.reason, None);
    let build = ut99.build.as_ref().unwrap();
    assert_eq!(build.version, "469e");
    assert!(!build.emulated);
    assert!(build.file.ends_with(".dmg"));
    assert!(build.size > 0);

    assert!(emulated.available);
    let build = emulated.build.as_ref().unwrap();
    assert!(build.emulated, "an Intel build on Apple silicon");
    assert!(build.tested);

    assert!(!windows_only.available);
    assert_eq!(windows_only.reason, Some(UnavailableReason::WindowsOnly));
    assert_eq!(windows_only.catalog_reason.as_deref(), Some("windows-only"));
    assert_eq!(windows_only.build, None);
    let offered: Vec<(Os, bool)> = windows_only
        .systems
        .iter()
        .map(|s| (s.os, s.offered))
        .collect();
    assert_eq!(
        offered,
        [(Os::Macos, false), (Os::Windows, true), (Os::Linux, false)]
    );

    // Linux on ARM: one game has no build for that processor, one gives a
    // reason this build has never heard of.
    let linux = overview(&catalog, Os::Linux, Arch::Arm64);
    assert!(linux.games[0].available);
    assert!(!linux.games[1].available);
    assert_eq!(
        linux.games[1].reason,
        Some(UnavailableReason::NoBuildForThisProcessor)
    );
    assert_eq!(linux.games[1].catalog_reason, None);
    assert_eq!(linux.games[2].reason, Some(UnavailableReason::NotOffered));
    assert_eq!(
        linux.games[2].catalog_reason.as_deref(),
        Some("needs-a-newer-deck16")
    );

    // 64-bit Windows: everything is there, through the 32-bit build.
    let windows = overview(&catalog, Os::Windows, Arch::X86_64);
    assert!(windows.games.iter().all(|game| game.available));
    assert!(windows.games[2].build.as_ref().unwrap().emulated);
    // Run by hand since the catalogue was written, and not.
    assert!(windows.games[0].build.as_ref().unwrap().tested);
    assert!(!windows.games[1].build.as_ref().unwrap().tested);

    // A system or processor Deck16 does not know.
    for (os, arch) in [(Os::Unknown, Arch::Arm64), (Os::Macos, Arch::Unknown)] {
        let unknown = overview(&catalog, os, arch);
        assert!(unknown.games.iter().all(|game| game.reason
            == Some(UnavailableReason::UnsupportedSystem)
            && game.build.is_none()));
    }
}

#[test]
fn the_overview_leaves_the_core_as_plain_data_with_codes() {
    let value = serde_json::to_value(overview(&multi_catalog(), Os::Macos, Arch::Arm64)).unwrap();
    assert_eq!(value["os"], "macos");
    assert_eq!(value["arch"], "arm64");
    let windows_only = &value["games"][2];
    assert_eq!(windows_only["id"], "test-windows-only");
    assert_eq!(windows_only["available"], false);
    assert_eq!(windows_only["reason"], "windows-only");
    assert!(windows_only.get("build").is_none());
    assert_eq!(
        windows_only["systems"][1],
        json!({ "os": "windows", "offered": true })
    );
    let ut99 = &value["games"][0];
    assert_eq!(ut99["available"], true);
    assert!(ut99.get("reason").is_none());
    assert_eq!(ut99["build"]["emulated"], false);
    assert_eq!(ut99["stability"], "stable");
}

// ---------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------

#[test]
fn the_report_describes_the_state_and_changes_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("Deck16");

    // Nothing there yet: the report still works and creates nothing.
    let report = diagnostics(&data, bundled_catalog());
    assert!(!data.exists());
    let Part::Ok(catalog) = &report.catalog else {
        panic!("{:?}", report.catalog);
    };
    assert_eq!(catalog.source, CatalogSource::Bundled);
    assert!(catalog.signed_by.starts_with("catalog-"));
    assert!(!report.games.is_empty());
    assert_eq!(report.settings, Part::Ok(settings::Settings::default()));
    assert_eq!(report.log, Part::Ok(Vec::new()));
    assert_eq!(report.build.accepts_test_key, DEBUG_BUILD);
    assert!(report.created.ends_with('Z'));

    // With settings, a log and a broken record.
    settings::set(&data, "language", Some("de")).unwrap();
    Log::in_data_dir(&data)
        .write(Level::Warning, "something-happened", "for the report")
        .unwrap();
    fs::write(CatalogStore::new(&data).state_file(), "broken").unwrap();
    let before = files_in(&data);

    let report = diagnostics(&data, bundled_catalog());
    let Part::Ok(catalog) = &report.catalog else {
        panic!("{:?}", report.catalog);
    };
    assert_eq!(note_codes(&catalog.notes), ["record-unusable"]);
    let Part::Ok(stored) = &report.settings else {
        panic!("{:?}", report.settings);
    };
    assert_eq!(stored.language.as_deref(), Some("de"));
    let Part::Ok(entries) = &report.log else {
        panic!("{:?}", report.log);
    };
    assert_eq!(entries[0].event, "something-happened");
    assert_eq!(files_in(&data), before);

    // Each part fails on its own.
    fs::write(settings::settings_file(&data), "broken").unwrap();
    let report = diagnostics(&data, b"no catalog");
    let Part::Error(error) = &report.catalog else {
        panic!("{:?}", report.catalog);
    };
    assert_eq!(error.code, "no-usable-catalog");
    assert!(report.games.is_empty());
    let Part::Error(error) = &report.settings else {
        panic!("{:?}", report.settings);
    };
    assert_eq!(error.code, "settings-damaged");
    assert!(matches!(report.log, Part::Ok(_)));

    // As JSON, each part says which of the two it is.
    let value = serde_json::to_value(&report).unwrap();
    assert_eq!(value["catalog"]["error"]["code"], "no-usable-catalog");
    assert_eq!(value["log"]["ok"][0]["level"], "warning");
}
