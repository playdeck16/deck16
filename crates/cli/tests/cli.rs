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
    assert_eq!(info["app_id"], "io.github.playdeck16.Deck16");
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
    // Higher than the example catalog will get in a long time.
    let output = cli(&[
        "catalog",
        "verify",
        file.to_str().unwrap(),
        "--min-sequence",
        "1000",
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

    // The example catalog is now too old, and stays too old.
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

// ---------------------------------------------------------------------------
// What the app window will need: catalog at start, games, settings, log, report
// ---------------------------------------------------------------------------

fn multi_fixture() -> PathBuf {
    repo("testdata/catalog/catalog.multi.test-signed.json")
}

/// Runs the tool with `--data-dir <data>` in front of `args`.
fn cli_in(data: &Path, args: &[&str]) -> Output {
    let mut all = vec!["--data-dir", data.to_str().unwrap()];
    all.extend_from_slice(args);
    cli(&all)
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

#[test]
fn the_catalog_at_start_is_the_built_in_one_or_a_newer_kept_copy() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("Deck16");
    let multi = multi_fixture();

    // A fresh installation: the built-in catalog, signed with a real key.
    let start = cli_in(&data, &["catalog", "start", "--json"]);
    assert_eq!(start.status.code(), Some(0), "{}", stderr(&start));
    let result = json(&start);
    assert_eq!(result["ok"], true);
    assert_eq!(result["source"], "bundled");
    assert_eq!(result["last_accepted_sequence"], 0);
    assert_eq!(result["older_than_accepted"], false);
    assert!(result["signed_by"]
        .as_str()
        .unwrap()
        .starts_with("catalog-"));
    let built_in_sequence = result["catalog"]["sequence"].as_u64().unwrap();
    assert_eq!(files_in(&data), ["catalog-state.json"]);

    // A newer catalog arrives.
    let accept = cli_in(&data, &["catalog", "accept", multi.to_str().unwrap()]);
    if !DEBUG_BUILD {
        assert_rejected(&accept, "test-key-rejected");
        assert_eq!(files_in(&data), ["catalog-state.json"]);
        return;
    }
    assert_eq!(accept.status.code(), Some(0), "{}", stderr(&accept));
    assert!(stdout(&accept).contains("Catalog accepted."));
    assert_eq!(
        fs::read(data.join("catalog.signed.json")).unwrap(),
        fs::read(&multi).unwrap()
    );

    let result = json(&cli_in(&data, &["catalog", "start", "--json"]));
    assert_eq!(result["source"], "stored");
    assert_eq!(result["catalog"]["sequence"], 7);
    assert_eq!(result["catalog"]["games"].as_array().unwrap().len(), 3);
    assert_eq!(result["notes"], serde_json::json!([]));

    // An older one from outside is refused.
    let older = cli_in(
        &data,
        &["catalog", "accept", signed_fixture().to_str().unwrap()],
    );
    assert_rejected(&older, "rollback");

    // The kept copy disappears. The app is not locked out: it uses its
    // built-in catalog, says that it is older, and keeps the record.
    fs::remove_file(data.join("catalog.signed.json")).unwrap();
    let start = cli_in(&data, &["catalog", "start", "--json"]);
    assert_eq!(start.status.code(), Some(0), "{}", stderr(&start));
    let result = json(&start);
    assert_eq!(result["source"], "bundled");
    assert_eq!(result["catalog"]["sequence"], built_in_sequence);
    assert_eq!(result["last_accepted_sequence"], 7);
    assert_eq!(result["older_than_accepted"], true);
    assert_eq!(result["notes"][0]["code"], "older-than-accepted");
    let record: Value =
        serde_json::from_slice(&fs::read(data.join("catalog-state.json")).unwrap()).unwrap();
    assert_eq!(record["catalog_sequence"], 7);
    let text = stdout(&cli_in(&data, &["catalog", "start"]));
    assert!(text.contains("note [older-than-accepted]"), "{text}");
}

#[test]
fn a_start_without_any_usable_catalog_fails_with_a_code() {
    let temp = tempfile::tempdir().unwrap();
    let broken = temp.path().join("broken.json");
    fs::write(&broken, "not a catalog").unwrap();
    let start = cli_in(
        &temp.path().join("data"),
        &[
            "--built-in-catalog",
            broken.to_str().unwrap(),
            "catalog",
            "start",
            "--json",
        ],
    );
    assert_eq!(start.status.code(), Some(3));
    let result = json(&start);
    assert_eq!(result["ok"], false);
    assert_eq!(result["error"]["code"], "no-usable-catalog");
    assert!(!temp.path().join("data").exists());
}

#[test]
fn games_are_judged_for_the_machine_by_the_core() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("Deck16");

    // The built-in catalog, for the machine this runs on.
    let here = cli_in(&data, &["games", "--json"]);
    assert_eq!(here.status.code(), Some(0), "{}", stderr(&here));
    let result = json(&here);
    assert_eq!(result["catalog_source"], "bundled");
    assert!(!result["games"].as_array().unwrap().is_empty());
    for game in result["games"].as_array().unwrap() {
        // Either a build or a reason, never both and never neither.
        assert_eq!(
            game["available"].as_bool().unwrap(),
            game.get("build").is_some()
        );
        assert_eq!(
            game["available"].as_bool().unwrap(),
            game.get("reason").is_none()
        );
    }
    // Looking at the games leaves no trace.
    assert!(!data.exists());

    // The test catalog with three games, for three different machines.
    let multi = multi_fixture();
    let judge = |os: &str, arch: &str| {
        cli_in(
            &data,
            &[
                "--built-in-catalog",
                multi.to_str().unwrap(),
                "games",
                "--os",
                os,
                "--arch",
                arch,
                "--json",
            ],
        )
    };
    let mac = judge("macos", "arm64");
    if !DEBUG_BUILD {
        assert_eq!(mac.status.code(), Some(3));
        assert_eq!(json(&mac)["error"]["code"], "no-usable-catalog");
        return;
    }
    let mac = json(&mac);
    assert_eq!(mac["os"], "macos");
    assert_eq!(mac["catalog_sequence"], 7);
    let games = mac["games"].as_array().unwrap();
    assert_eq!(games.len(), 3);
    assert_eq!(games[0]["id"], "ut99");
    assert_eq!(games[0]["available"], true);
    assert_eq!(games[0]["build"]["emulated"], false);
    assert_eq!(games[1]["build"]["emulated"], true);
    assert_eq!(games[2]["id"], "test-windows-only");
    assert_eq!(games[2]["available"], false);
    assert_eq!(games[2]["reason"], "windows-only");

    let linux = json(&judge("linux", "arm64"));
    assert_eq!(linux["games"][1]["reason"], "no-build-for-this-processor");
    assert_eq!(linux["games"][2]["reason"], "not-offered");
    assert_eq!(linux["games"][2]["catalog_reason"], "needs-a-newer-deck16");

    let windows = json(&judge("windows", "x86_64"));
    assert!(windows["games"]
        .as_array()
        .unwrap()
        .iter()
        .all(|game| game["available"] == true));

    // As text, with this tool's own wording for the reason.
    let text = stdout(&cli_in(
        &data,
        &[
            "--built-in-catalog",
            multi.to_str().unwrap(),
            "games",
            "--os",
            "macos",
            "--arch",
            "arm64",
        ],
    ));
    assert!(
        text.contains("available:       no, exists for Windows only [windows-only]"),
        "{text}"
    );

    // A system without a processor is wrong usage.
    assert_eq!(cli(&["games", "--os", "macos"]).status.code(), Some(2));
    assert_eq!(
        cli(&["games", "--os", "amiga", "--arch", "arm64"])
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn settings_are_kept_by_the_core() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("Deck16");

    let fresh = json(&cli_in(&data, &["settings", "show", "--json"]));
    assert_eq!(fresh["language"], Value::Null);
    assert!(!data.exists(), "showing the settings creates nothing");

    assert_eq!(
        cli_in(&data, &["settings", "set", "language", "de"])
            .status
            .code(),
        Some(0)
    );
    let set = json(&cli_in(
        &data,
        &[
            "settings",
            "set",
            "interface.last-page",
            "library",
            "--json",
        ],
    ));
    assert_eq!(set["ok"], true);
    assert_eq!(set["language"], "de");
    assert_eq!(set["interface"]["last-page"], "library");
    let shown = stdout(&cli_in(&data, &["settings", "show"]));
    assert!(shown.contains("language:  de"), "{shown}");

    let wrong = cli_in(&data, &["settings", "set", "language", "deutsch", "--json"]);
    assert_eq!(wrong.status.code(), Some(1));
    assert_eq!(json(&wrong)["error"]["code"], "invalid-setting-value");
    let unknown = cli_in(&data, &["settings", "set", "colour", "red"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(stderr(&unknown).contains("error [unknown-setting]"));

    let unset = json(&cli_in(&data, &["settings", "unset", "language", "--json"]));
    assert_eq!(unset["language"], Value::Null);
    assert_eq!(unset["interface"]["last-page"], "library");

    // A damaged file is named as such, and the next change repairs it.
    fs::write(data.join("settings.json"), "{ broken").unwrap();
    let damaged = cli_in(&data, &["settings", "show", "--json"]);
    assert_eq!(damaged.status.code(), Some(1));
    assert_eq!(json(&damaged)["error"]["code"], "settings-damaged");
    cli_in(&data, &["settings", "set", "language", "en"]);
    assert_eq!(
        json(&cli_in(&data, &["settings", "show", "--json"]))["language"],
        "en"
    );
}

#[test]
fn the_log_is_written_and_read_by_the_core() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("Deck16");

    let empty = json(&cli_in(&data, &["log", "show", "--json"]));
    assert_eq!(empty["entries"], serde_json::json!([]));
    assert!(!data.exists());

    for (level, event, message) in [
        ("info", "first-event", "one"),
        ("warning", "second-event", "two"),
        ("error", "third-event", "three"),
    ] {
        let added = cli_in(&data, &["log", "add", level, event, message]);
        assert_eq!(added.status.code(), Some(0), "{}", stderr(&added));
    }
    let shown = json(&cli_in(&data, &["log", "show", "--last", "2", "--json"]));
    let entries = shown["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["event"], "second-event");
    assert_eq!(entries[0]["level"], "warning");
    assert_eq!(entries[1]["message"], "three");
    assert!(entries[1]["time"].as_str().unwrap().ends_with('Z'));
    assert!(data.join("logs").join("deck16.log").is_file());

    let wrong = cli_in(&data, &["log", "add", "info", "Not A Key", "x", "--json"]);
    assert_eq!(wrong.status.code(), Some(1));
    assert_eq!(json(&wrong)["error"]["code"], "invalid-log-event");
    assert_eq!(
        cli_in(&data, &["log", "add", "loud", "event", "x"])
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn diagnostics_report_the_state_and_change_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("Deck16");

    let report = cli_in(&data, &["diagnostics", "--json"]);
    assert_eq!(report.status.code(), Some(0), "{}", stderr(&report));
    let result = json(&report);
    assert_eq!(result["ok"], true);
    assert_eq!(result["build"]["accepts_test_key"], DEBUG_BUILD);
    assert_eq!(result["catalog"]["ok"]["source"], "bundled");
    assert!(!result["games"].as_array().unwrap().is_empty());
    assert_eq!(result["settings"]["ok"]["language"], Value::Null);
    assert_eq!(result["log"]["ok"], serde_json::json!([]));
    assert!(!data.exists());

    cli_in(&data, &["settings", "set", "language", "de"]);
    cli_in(&data, &["log", "add", "info", "report-test", "hello"]);
    fs::write(data.join("catalog-state.json"), "broken").unwrap();
    let before = files_in(&data);
    let result = json(&cli_in(&data, &["diagnostics", "--json"]));
    assert_eq!(result["settings"]["ok"]["language"], "de");
    assert_eq!(result["log"]["ok"][0]["event"], "report-test");
    assert_eq!(
        result["catalog"]["ok"]["notes"][0]["code"],
        "record-unusable"
    );
    assert_eq!(
        result["catalog"]["ok"]["notes"][0]["cause"],
        "state-damaged"
    );
    assert_eq!(files_in(&data), before);

    let text = stdout(&cli_in(&data, &["diagnostics"]));
    assert!(text.contains("note [record-unusable]"), "{text}");
    assert!(text.contains("report-test"), "{text}");
    assert_eq!(text.contains("ACCEPTS THE TEST KEY"), DEBUG_BUILD, "{text}");
}

#[test]
fn codes_lists_every_code_the_core_reports() {
    let output = cli(&["codes", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let lists = json(&output);
    let has = |list: &str, code: &str| {
        lists[list]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry == code)
    };
    for code in [
        "rollback",
        "bad-signature",
        "test-key-rejected",
        "catalog-too-large",
        "too-large",
        "unsafe-path",
        "state-damaged",
        "no-usable-catalog",
        "settings-damaged",
        "invalid-log-event",
        "no-home",
    ] {
        assert!(has("errors", code), "errors lack {code}");
    }
    assert!(has("unavailable_reasons", "windows-only"));
    assert!(has("start_notes", "older-than-accepted"));
    assert!(has("skip_reasons", "symbolic-link"));
    // Sorted, and nothing twice.
    for list in [
        "errors",
        "unavailable_reasons",
        "start_notes",
        "skip_reasons",
    ] {
        let codes: Vec<&str> = lists[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap())
            .collect();
        let mut sorted = codes.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(codes, sorted, "{list}");
    }
    assert!(stdout(&cli(&["codes"])).contains("Why a game cannot be used (4):"));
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
