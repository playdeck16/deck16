//! Unpacks the artificial archives in `testdata/` with both bundled libraries.
//!
//! This is the proof that libarchive and unshield are built and linked
//! correctly on a target: each test writes real files and compares their
//! SHA-256 with the manifest the fixture generator wrote.

use deck16_core::extract::{
    extract_archive, extract_installshield_cab, ExtractError, ExtractLimits, ExtractReport,
    ExtractedFile, UnsafePath,
};
use std::fs;
use std::path::{Path, PathBuf};

fn testdata(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

/// The files every good fixture unpacks to, sorted by path.
fn expected_files() -> Vec<ExtractedFile> {
    let text = fs::read_to_string(testdata("fixtures.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| ExtractedFile {
            path: file["path"].as_str().unwrap().to_owned(),
            size: file["size"].as_u64().unwrap(),
            sha256: file["sha256"].as_str().unwrap().to_owned(),
        })
        .collect()
}

fn sorted(report: &ExtractReport) -> Vec<ExtractedFile> {
    let mut files = report.files.clone();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

/// Checks the report against the manifest and the files on disk against the report.
fn assert_unpacked_correctly(report: &ExtractReport, dest: &Path) {
    let expected = expected_files();
    assert_eq!(sorted(report), expected);
    assert_eq!(
        report.total_bytes(),
        expected.iter().map(|f| f.size).sum::<u64>()
    );
    for file in &expected {
        let on_disk = fs::read(dest.join(&file.path)).unwrap();
        assert_eq!(on_disk.len() as u64, file.size, "{}", file.path);
    }
}

fn unpack(
    archive: &str,
) -> (
    tempfile::TempDir,
    PathBuf,
    Result<ExtractReport, ExtractError>,
) {
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("out");
    let result = extract_archive(&testdata(archive), &dest, &ExtractLimits::default());
    (temp, dest, result)
}

fn unpack_cabinet(
    cabinet: &str,
) -> (
    tempfile::TempDir,
    PathBuf,
    Result<ExtractReport, ExtractError>,
) {
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("out");
    let result = extract_installshield_cab(&testdata(cabinet), &dest, &ExtractLimits::default());
    (temp, dest, result)
}

// ---------------------------------------------------------------- libarchive

#[test]
fn iso_image_is_unpacked() {
    let (_temp, dest, result) = unpack("archives/deck16-test.iso");
    let report = result.unwrap();
    assert!(report.format.contains("ISO9660"), "{}", report.format);
    assert!(report.skipped.is_empty());
    assert_unpacked_correctly(&report, &dest);
}

#[test]
fn zip_archive_is_unpacked() {
    let (_temp, dest, result) = unpack("archives/deck16-test.zip");
    let report = result.unwrap();
    assert!(report.format.contains("ZIP"), "{}", report.format);
    assert_unpacked_correctly(&report, &dest);
}

#[test]
fn seven_zip_archive_is_unpacked() {
    let (_temp, dest, result) = unpack("archives/deck16-test.7z");
    let report = result.unwrap();
    assert!(report.format.contains("7-Zip"), "{}", report.format);
    assert_unpacked_correctly(&report, &dest);
}

#[test]
fn tar_bz2_archive_is_unpacked() {
    let (_temp, dest, result) = unpack("archives/deck16-test.tar.bz2");
    let report = result.unwrap();
    assert!(
        report.format.to_lowercase().contains("tar"),
        "{}",
        report.format
    );
    assert_unpacked_correctly(&report, &dest);
}

#[test]
fn path_with_parent_directory_is_refused() {
    let (temp, _dest, result) = unpack("archives/hostile-parent-dir.zip");
    match result {
        Err(ExtractError::UnsafePath { path, reason }) => {
            assert_eq!(path, "../escaped.txt");
            assert_eq!(reason, UnsafePath::ParentDirectory);
        }
        other => panic!("expected an unsafe path error, got {other:?}"),
    }
    assert!(!temp.path().join("escaped.txt").exists());
}

#[test]
fn absolute_path_is_refused() {
    let (_temp, _dest, result) = unpack("archives/hostile-absolute-path.tar");
    match result {
        Err(ExtractError::UnsafePath { reason, .. }) => assert_eq!(reason, UnsafePath::Absolute),
        other => panic!("expected an unsafe path error, got {other:?}"),
    }
    assert!(!Path::new("/deck16-test-absolute.txt").exists());
}

#[test]
fn links_are_skipped_and_reported() {
    let (_temp, dest, result) = unpack("archives/links.tar");
    let report = result.unwrap();
    let written: Vec<&str> = report.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(written, ["real.txt"]);
    let skipped: Vec<(&str, &str)> = report
        .skipped
        .iter()
        .map(|s| (s.path.as_str(), s.reason))
        .collect();
    assert_eq!(
        skipped,
        [
            ("link-to-outside", "symbolic link"),
            ("hard-link", "hard link")
        ]
    );
    assert!(dest.join("link-to-outside").symlink_metadata().is_err());
    assert!(dest.join("hard-link").symlink_metadata().is_err());
}

#[test]
fn byte_limit_stops_the_extraction() {
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("out");
    let limits = ExtractLimits {
        max_total_bytes: 1000,
        ..ExtractLimits::default()
    };
    let result = extract_archive(&testdata("archives/deck16-test.zip"), &dest, &limits);
    assert!(matches!(
        result,
        Err(ExtractError::TooLarge { limit: 1000 })
    ));
    // The file that crossed the limit is not left behind half written.
    assert!(!dest.join("Maps/DM-Deck16Test.unr").exists());
}

#[test]
fn entry_limit_stops_the_extraction() {
    let temp = tempfile::tempdir().unwrap();
    let limits = ExtractLimits {
        max_entries: 2,
        ..ExtractLimits::default()
    };
    let result = extract_archive(
        &testdata("archives/deck16-test.zip"),
        &temp.path().join("out"),
        &limits,
    );
    assert!(matches!(
        result,
        Err(ExtractError::TooManyEntries { limit: 2 })
    ));
}

#[test]
fn destination_must_be_empty() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("already-here.txt"), b"x").unwrap();
    let result = extract_archive(
        &testdata("archives/deck16-test.zip"),
        temp.path(),
        &ExtractLimits::default(),
    );
    assert!(matches!(
        result,
        Err(ExtractError::DestinationNotEmpty { .. })
    ));
    let result = extract_installshield_cab(
        &testdata("iscab/data1.cab"),
        temp.path(),
        &ExtractLimits::default(),
    );
    assert!(matches!(
        result,
        Err(ExtractError::DestinationNotEmpty { .. })
    ));
}

#[test]
fn a_file_that_is_no_archive_is_refused() {
    let (_temp, dest, result) = unpack("fixtures.json");
    assert!(
        matches!(
            result,
            Err(ExtractError::Open { .. }) | Err(ExtractError::Read(_))
        ),
        "{result:?}"
    );
    assert!(!dest.join("fixtures.json").exists());
}

#[test]
fn a_missing_archive_is_reported() {
    let (_temp, _dest, result) = unpack("archives/does-not-exist.iso");
    assert!(
        matches!(result, Err(ExtractError::Open { .. })),
        "{result:?}"
    );
    let (_temp, _dest, result) = unpack_cabinet("iscab/does-not-exist.cab");
    assert!(
        matches!(result, Err(ExtractError::Open { .. })),
        "{result:?}"
    );
}

// ------------------------------------------------------------------ unshield

#[test]
fn installshield_cabinet_is_unpacked() {
    let (_temp, dest, result) = unpack_cabinet("iscab/data1.cab");
    let report = result.unwrap();
    assert_eq!(report.format, "InstallShield cabinet");
    assert_unpacked_correctly(&report, &dest);
    let skipped: Vec<(&str, &str)> = report
        .skipped
        .iter()
        .map(|s| (s.path.as_str(), s.reason))
        .collect();
    assert_eq!(
        skipped,
        [("System/Removed.dll", "marked invalid in the cabinet")]
    );
    assert!(!dest.join("System/Removed.dll").exists());
}

#[test]
fn installshield_cabinet_can_be_named_by_its_header_file() {
    let (_temp, dest, result) = unpack_cabinet("iscab/data1.hdr");
    assert_unpacked_correctly(&result.unwrap(), &dest);
}

#[test]
fn installshield_directory_that_escapes_is_refused() {
    let (temp, _dest, result) = unpack_cabinet("iscab-unsafe/data1.cab");
    match result {
        Err(ExtractError::UnsafePath { reason, .. }) => {
            assert_eq!(reason, UnsafePath::ParentDirectory)
        }
        other => panic!("expected an unsafe path error, got {other:?}"),
    }
    assert!(!temp.path().join("Escaped").exists());
}

#[test]
fn installshield_checksum_mismatch_is_refused() {
    let (_temp, dest, result) = unpack_cabinet("iscab-badmd5/data1.cab");
    assert!(matches!(result, Err(ExtractError::Read(_))), "{result:?}");
    // The damaged file is removed again.
    assert!(!dest.join("Maps/DM-Deck16Test.unr").exists());
}

#[test]
fn installshield_byte_limit_is_checked_before_writing() {
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("out");
    let limits = ExtractLimits {
        max_total_bytes: 1000,
        ..ExtractLimits::default()
    };
    let result = extract_installshield_cab(&testdata("iscab/data1.cab"), &dest, &limits);
    assert!(matches!(
        result,
        Err(ExtractError::TooLarge { limit: 1000 })
    ));
    assert!(!dest.join("Maps/DM-Deck16Test.unr").exists());
}
