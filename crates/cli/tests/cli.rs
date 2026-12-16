// SPDX-License-Identifier: GPL-3.0-only

//! Runs the real `deck16-cli` binary. These are the acceptance checks of the
//! first build step: the tool reads and verifies a catalog, rejects tampered,
//! older and too-new ones, and a release build rejects the test key.
//!
//! The tests work in both profiles. Where debug and release builds must
//! behave differently, the expectation depends on `cfg!(debug_assertions)`.

use deck16_core::catalog::envelope::signing_key_from_hex;
use deck16_core::catalog::{sign_payload, CONTENT_TYPE_CATALOG};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const DEBUG_BUILD: bool = cfg!(debug_assertions);

fn repo(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative)
}

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_deck16-cli"))
        .args(args)
        .output()
        .expect("deck16-cli starts")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("not JSON ({e}): {}", stdout(output)))
}

fn signed_fixture() -> PathBuf {
    repo("testdata/catalog/catalog.test-signed.json")
}

/// The example catalog with changes applied, signed with the test key.
fn sign_modified(directory: &Path, change: impl FnOnce(&mut Value)) -> PathBuf {
    let mut catalog: Value =
        serde_json::from_slice(&fs::read(repo("catalog/catalog.json")).unwrap()).unwrap();
    change(&mut catalog);
    let key_text = fs::read_to_string(repo("testdata/keys/TEST-ONLY-catalog-signing.key")).unwrap();
    let key = signing_key_from_hex(&key_text).unwrap();
    let payload = serde_json::to_vec_pretty(&catalog).unwrap();
    let envelope = sign_payload(CONTENT_TYPE_CATALOG, &payload, &[&key]);
    let path = directory.join("catalog.signed.json");
    fs::write(&path, envelope.to_json()).unwrap();
    path
}

/// Asserts that the catalog was rejected. A debug build must name `reason`;
/// a release build refuses anything signed with the test key before it looks
/// at the content.
fn assert_rejected(output: &Output, reason: &str) {
    assert_eq!(output.status.code(), Some(3), "{}", stderr(output));
    let expected = if DEBUG_BUILD {
        reason
    } else {
        "test-key-rejected"
    };
    let text = stderr(output);
    assert!(text.contains("Catalog REJECTED."), "{text}");
    assert!(text.contains(&format!("error [{expected}]")), "{text}");
    assert!(stdout(output).is_empty());
}

// -------------------------------------------------------------------- version

#[test]
fn version_reports_the_build() {
    let output = cli(&["version", "--json"]);
    assert!(output.status.success());
    let info = json(&output);
    assert_eq!(info["app_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        info["profile"],
        if DEBUG_BUILD { "debug" } else { "release" }
    );
    assert_eq!(info["accepts_test_key"], DEBUG_BUILD);
    assert!(info["libarchive"]
        .as_str()
        .unwrap()
        .starts_with("libarchive 3."));
    assert!(!info["unshield"].as_str().unwrap().is_empty());

    let text = stdout(&cli(&["version"]));
    assert!(text.contains("libarchive"), "{text}");
    assert!(
        text.contains(if DEBUG_BUILD { "ACCEPTED" } else { "rejected" }),
        "{text}"
    );
}

// -------------------------------------------------------------------- catalog

#[test]
fn catalog_signed_with_the_test_key_is_accepted_only_by_debug_builds() {
    let file = signed_fixture();
    let output = cli(&["catalog", "verify", file.to_str().unwrap()]);
    if DEBUG_BUILD {
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let text = stdout(&output);
        assert!(text.contains("Catalog accepted."), "{text}");
        assert!(text.contains("ut99: Unreal Tournament"), "{text}");
        assert!(text.contains("on this machine:"), "{text}");
    } else {
        assert_rejected(&output, "test-key-rejected");
    }
}

#[test]
fn catalog_as_json_carries_the_whole_catalog() {
    let file = signed_fixture();
    let output = cli(&["catalog", "verify", file.to_str().unwrap(), "--json"]);
    let result = json(&output);
    if DEBUG_BUILD {
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(result["ok"], true);
        assert_eq!(result["catalog"]["games"][0]["id"], "ut99");
        assert_eq!(result["key_id"], "b0c62dec94936a6d");
    } else {
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(result["ok"], false);
        assert_eq!(result["error"]["code"], "test-key-rejected");
    }
}

#[test]
fn tampered_catalog_is_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let mut envelope: Value = serde_json::from_slice(&fs::read(signed_fixture()).unwrap()).unwrap();
    // Change one character in the middle of the signed content.
    let payload = envelope["payload"].as_str().unwrap().to_owned();
    let middle = payload.len() / 2;
    let replacement = if &payload[middle..=middle] == "A" {
        "B"
    } else {
        "A"
    };
    let tampered = format!(
        "{}{replacement}{}",
        &payload[..middle],
        &payload[middle + 1..]
    );
    envelope["payload"] = Value::String(tampered);
    let file = temp.path().join("tampered.json");
    fs::write(&file, serde_json::to_vec(&envelope).unwrap()).unwrap();

    assert_rejected(
        &cli(&["catalog", "verify", file.to_str().unwrap()]),
        "bad-signature",
    );
}

#[test]
fn older_catalog_is_rejected() {
    let file = signed_fixture();
    // The example catalog has sequence 1.
    let output = cli(&[
        "catalog",
        "verify",
        file.to_str().unwrap(),
        "--min-sequence",
        "2",
    ]);
    assert_rejected(&output, "rollback");
}

#[test]
fn state_file_remembers_the_newest_catalog() {
    let temp = tempfile::tempdir().unwrap();
    let state = temp.path().join("catalog-state.json");
    let newer = sign_modified(temp.path(), |catalog| catalog["sequence"] = 7.into());
    let older = signed_fixture();

    let accept_newer = cli(&[
        "catalog",
        "verify",
        newer.to_str().unwrap(),
        "--state",
        state.to_str().unwrap(),
    ]);
    if !DEBUG_BUILD {
        assert_rejected(&accept_newer, "test-key-rejected");
        assert!(
            !state.exists(),
            "a rejected catalog must not touch the state"
        );
        return;
    }
    assert_eq!(
        accept_newer.status.code(),
        Some(0),
        "{}",
        stderr(&accept_newer)
    );
    let stored: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    assert_eq!(stored["catalog_sequence"], 7);

    // The catalog with sequence 1 is now too old, and stays too old.
    let reject_older = cli(&[
        "catalog",
        "verify",
        older.to_str().unwrap(),
        "--state",
        state.to_str().unwrap(),
    ]);
    assert_rejected(&reject_older, "rollback");
    let stored: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    assert_eq!(stored["catalog_sequence"], 7);

    // The same catalog again is fine.
    let again = cli(&[
        "catalog",
        "verify",
        newer.to_str().unwrap(),
        "--state",
        state.to_str().unwrap(),
    ]);
    assert_eq!(again.status.code(), Some(0));
}

#[test]
fn damaged_state_file_is_an_error_not_a_fresh_start() {
    let temp = tempfile::tempdir().unwrap();
    let state = temp.path().join("catalog-state.json");
    fs::write(&state, b"{ not json").unwrap();
    let file = signed_fixture();
    let output = cli(&[
        "catalog",
        "verify",
        file.to_str().unwrap(),
        "--state",
        state.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("error [state-damaged]"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn catalog_with_a_newer_schema_is_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let file = sign_modified(temp.path(), |catalog| catalog["schema_version"] = 2.into());
    assert_rejected(
        &cli(&["catalog", "verify", file.to_str().unwrap()]),
        "schema-too-new",
    );
}

#[test]
fn catalog_that_needs_a_newer_app_is_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let file = sign_modified(temp.path(), |catalog| {
        catalog["min_app_version"] = "99.0.0".into()
    });
    assert_rejected(
        &cli(&["catalog", "verify", file.to_str().unwrap()]),
        "app-too-old",
    );
}

#[test]
fn unsigned_catalog_is_rejected() {
    let file = repo("catalog/catalog.json");
    let output = cli(&["catalog", "verify", file.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(3));
    assert!(
        stderr(&output).contains("error [malformed-envelope]"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn missing_catalog_file_is_a_plain_failure() {
    let output = cli(&["catalog", "verify", "does-not-exist.json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("error [io-error]"),
        "{}",
        stderr(&output)
    );
}

// ----------------------------------------------------------------- extraction

fn expected_files() -> Value {
    let manifest: Value =
        serde_json::from_slice(&fs::read(repo("testdata/fixtures.json")).unwrap()).unwrap();
    manifest["files"].clone()
}

fn sorted_files(result: &Value) -> Value {
    let mut files = result["files"].as_array().unwrap().clone();
    files.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Value::Array(files)
}

#[test]
fn extract_unpacks_the_test_iso() {
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("out");
    let archive = repo("testdata/archives/deck16-test.iso");
    let output = cli(&[
        "extract",
        archive.to_str().unwrap(),
        dest.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let result = json(&output);
    assert_eq!(result["ok"], true);
    assert_eq!(sorted_files(&result), expected_files());
    assert!(dest.join("System").join("Deck16Test.ini").is_file());

    // Text output lists the files too.
    let dest2 = temp.path().join("out2");
    let text = stdout(&cli(&[
        "extract",
        archive.to_str().unwrap(),
        dest2.to_str().unwrap(),
    ]));
    assert!(text.contains("Unpacked 4 file(s)"), "{text}");
    assert!(text.contains("Maps/DM-Deck16Test.unr"), "{text}");
}

#[test]
fn unshield_unpacks_the_test_cabinet() {
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("out");
    let directory = repo("testdata/iscab");
    let expect = cabinet_arguments("iscab");
    let mut arguments = vec![
        "unshield",
        directory.to_str().unwrap(),
        dest.to_str().unwrap(),
        "--json",
    ];
    arguments.extend(expect.iter().map(String::as_str));
    let output = cli(&arguments);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let result = json(&output);
    assert_eq!(result["format"], "InstallShield cabinet");
    assert_eq!(sorted_files(&result), expected_files());
    assert_eq!(result["skipped"][0]["path"], "System/Removed.dll");
    // The reason leaves the core as a code, not as a sentence.
    assert_eq!(result["skipped"][0]["reason"], "marked-invalid");
    assert!(dest.join("Maps").join("DM-Deck16Test.unr").is_file());
}

#[test]
fn unshield_refuses_a_cabinet_with_the_wrong_checksum() {
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("out");
    let directory = repo("testdata/iscab");
    // Checksums of another cabinet set: the files are intact, but not the
    // ones that were vouched for.
    let expect = cabinet_arguments("iscab-unsafe");
    let mut arguments = vec![
        "unshield",
        directory.to_str().unwrap(),
        dest.to_str().unwrap(),
        "--json",
    ];
    arguments.extend(expect.iter().map(String::as_str));
    let output = cli(&arguments);
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(json(&output)["error"]["code"], "checksum-mismatch");
    assert!(!dest.exists(), "nothing may be unpacked");

    // Without any checksum the command is not even accepted.
    let output = cli(&[
        "unshield",
        directory.to_str().unwrap(),
        dest.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));
}

/// `--expect NAME=SHA256` for every file of a cabinet set in `testdata/`.
fn cabinet_arguments(set: &str) -> Vec<String> {
    let manifest: Value =
        serde_json::from_slice(&fs::read(repo("testdata/fixtures.json")).unwrap()).unwrap();
    manifest["cabinets"][set]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|file| {
            [
                "--expect".to_owned(),
                format!(
                    "{}={}",
                    file["name"].as_str().unwrap(),
                    file["sha256"].as_str().unwrap()
                ),
            ]
        })
        .collect()
}

#[test]
fn hostile_archive_fails_with_its_own_exit_code() {
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("out");
    let archive = repo("testdata/archives/hostile-parent-dir.zip");
    let output = cli(&["extract", archive.to_str().unwrap(), dest.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(4));
    assert!(
        stderr(&output).contains("error [unsafe-path]"),
        "{}",
        stderr(&output)
    );
    assert!(!temp.path().join("escaped.txt").exists());

    let output = cli(&[
        "extract",
        archive.to_str().unwrap(),
        temp.path().join("out2").to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(json(&output)["error"]["code"], "unsafe-path");
}

// ---------------------------------------------------------------------- other

#[test]
fn paths_names_the_data_directory() {
    let output = cli(&["paths", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let result = json(&output);
    let path = result["path"].as_str().unwrap().to_lowercase();
    assert!(path.ends_with("deck16"), "{path}");
    let expected_kind: &[&str] = if cfg!(target_os = "macos") {
        &["macos-application-support"]
    } else if cfg!(target_os = "windows") {
        &["windows-appdata"]
    } else {
        &["linux-xdg", "linux-flatpak"]
    };
    assert!(
        expected_kind.contains(&result["kind"].as_str().unwrap()),
        "{result}"
    );
}

#[test]
fn licenses_lists_the_bundled_software() {
    let output = cli(&["licenses"]);
    assert!(output.status.success());
    let text = stdout(&output);
    for name in [
        "GNU General Public License",
        "libarchive",
        "unshield",
        "zlib",
        "bzip2",
        "liblzma",
    ] {
        assert!(
            text.contains(name),
            "the license list does not mention {name}"
        );
    }
}

#[test]
fn wrong_usage_exits_with_2() {
    assert_eq!(cli(&["no-such-command"]).status.code(), Some(2));
    assert_eq!(cli(&[]).status.code(), Some(2));
    // --min-sequence and --state exclude each other.
    let output = cli(&[
        "catalog",
        "verify",
        "x",
        "--min-sequence",
        "1",
        "--state",
        "s",
    ]);
    assert_eq!(output.status.code(), Some(2));
}
