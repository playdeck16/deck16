// SPDX-License-Identifier: GPL-3.0-only

//! Unpacks the artificial archives in `testdata/` with both bundled libraries.
//!
//! This is the proof that libarchive and unshield are built and linked
//! correctly on a target: each test writes real files and compares their
//! SHA-256 with the manifest the fixture generator wrote.

use deck16_core::extract::{
    extract_archive, extract_installshield_cab, extract_installshield_groups, ExpectedFile,
    ExtractError, ExtractLimits, ExtractReport, ExtractedFile, SkipReason, UnsafePath,
    VerifiedCabinetSet, MAX_CABINET_PATH_BYTES,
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

/// The checksums the fixture generator recorded for a cabinet set.
fn cabinet_checksums(set: &str) -> Vec<ExpectedFile> {
    let text = fs::read_to_string(testdata("fixtures.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    serde_json::from_value(manifest["cabinets"][set].clone()).unwrap()
}

/// Verifies a cabinet set from `testdata/` and unpacks it.
fn unpack_cabinet(
    set: &str,
) -> (
    tempfile::TempDir,
    PathBuf,
    Result<ExtractReport, ExtractError>,
) {
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("out");
    let result =
        VerifiedCabinetSet::verify(&testdata(set), &cabinet_checksums(set)).and_then(|verified| {
            extract_installshield_cab(&verified, &dest, &ExtractLimits::default())
        });
    (temp, dest, result)
}

/// A private copy of the good cabinet set that a test may damage.
fn copied_cabinet_set() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("cabinets");
    fs::create_dir(&directory).unwrap();
    for file in cabinet_checksums("iscab") {
        fs::copy(
            testdata("iscab").join(&file.name),
            directory.join(&file.name),
        )
        .unwrap();
    }
    (temp, directory)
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

/// The large texture pack for Unreal Gold is such a one: over 4 GB, and the
/// pointer to its 64-bit table counts no volume at all. The file is nearly
/// all hole, which only some file systems keep small.
#[cfg(unix)]
#[test]
fn zip_archive_over_four_gigabytes_that_counts_no_volume_is_unpacked() {
    use std::io::{Seek, SeekFrom, Write};

    let name = b"far.txt";
    let text = b"behind four gigabytes";
    // CRC-32 of the text.
    let crc = text.iter().fold(!0u32, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ (0xedb8_8320 & (sum & 1).wrapping_neg())
        })
    }) ^ !0;
    let far = (1u64 << 32) + 4096;
    let mut end = Vec::new();
    // What both headers of the file have in common.
    let mut about = Vec::new();
    about.extend([45, 0, 0, 0, 0, 0, 0, 0, 0x21, 0x50]);
    about.extend(crc.to_le_bytes());
    about.extend((text.len() as u32).to_le_bytes());
    about.extend((text.len() as u32).to_le_bytes());
    about.extend((name.len() as u16).to_le_bytes());
    end.extend(b"PK\x03\x04");
    end.extend(&about);
    end.extend([0, 0]);
    end.extend(name);
    end.extend(text);
    let table = far + end.len() as u64;
    end.extend(b"PK\x01\x02\x2d\x00");
    end.extend(&about);
    end.extend([12, 0]);
    end.extend([0; 10]);
    end.extend([0xff; 4]);
    end.extend(name);
    end.extend([1, 0, 8, 0]);
    end.extend(far.to_le_bytes());
    let after = far + end.len() as u64;
    let length = after - table;
    end.extend(b"PK\x06\x06");
    end.extend(44u64.to_le_bytes());
    end.extend([45, 0, 45, 0]);
    end.extend([0; 8]);
    end.extend(1u64.to_le_bytes());
    end.extend(1u64.to_le_bytes());
    end.extend(length.to_le_bytes());
    end.extend(table.to_le_bytes());
    end.extend(b"PK\x06\x07");
    end.extend([0; 4]);
    end.extend(after.to_le_bytes());
    end.extend([0; 4]);
    end.extend(b"PK\x05\x06");
    end.extend([0, 0, 0, 0, 1, 0, 1, 0]);
    end.extend((length as u32).to_le_bytes());
    end.extend([0xff; 4]);
    end.extend([0, 0]);

    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("large.zip");
    let mut file = fs::File::create(&archive).unwrap();
    // It has to begin like a zip.
    file.write_all(b"PK\x03\x04").unwrap();
    file.seek(SeekFrom::Start(far)).unwrap();
    file.write_all(&end).unwrap();
    drop(file);
    let dest = temp.path().join("out");
    let report = extract_archive(&archive, &dest, &ExtractLimits::default()).unwrap();
    assert_eq!(report.files.len(), 1);
    assert_eq!(fs::read(dest.join("far.txt")).unwrap(), text);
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
    let skipped: Vec<(&str, SkipReason)> = report
        .skipped
        .iter()
        .map(|s| (s.path.as_str(), s.reason))
        .collect();
    assert_eq!(
        skipped,
        [
            ("link-to-outside", SkipReason::SymbolicLink),
            ("hard-link", SkipReason::HardLink)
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
    let set = VerifiedCabinetSet::verify(&testdata("iscab"), &cabinet_checksums("iscab")).unwrap();
    let result = extract_installshield_cab(&set, temp.path(), &ExtractLimits::default());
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
    // A cabinet directory that does not exist.
    let result = VerifiedCabinetSet::verify(
        &testdata("iscab-does-not-exist"),
        &cabinet_checksums("iscab"),
    );
    assert!(
        matches!(result, Err(ExtractError::Open { .. })),
        "{result:?}"
    );
    // A directory that exists but lacks the listed file.
    let missing = [ExpectedFile {
        name: "data1.cab".to_owned(),
        sha256: "0".repeat(64),
    }];
    let result = VerifiedCabinetSet::verify(&testdata("archives"), &missing);
    assert!(
        matches!(result, Err(ExtractError::Open { .. })),
        "{result:?}"
    );
}

// ------------------------------------------------------------------ unshield

#[test]
fn installshield_cabinet_is_unpacked() {
    let (_temp, dest, result) = unpack_cabinet("iscab");
    let report = result.unwrap();
    assert_eq!(report.format, "InstallShield cabinet");
    assert_unpacked_correctly(&report, &dest);
    let skipped: Vec<(&str, SkipReason)> = report
        .skipped
        .iter()
        .map(|s| (s.path.as_str(), s.reason))
        .collect();
    assert_eq!(skipped, [("System/Removed.dll", SkipReason::MarkedInvalid)]);
    assert!(!dest.join("System/Removed.dll").exists());
}

/// The name of a user is in every path on Windows.
#[test]
fn a_cabinet_is_unpacked_in_a_folder_of_any_name() {
    let (temp, directory) = copied_cabinet_set();
    let user = temp.path().join("Jörg Łódź 地図");
    fs::rename(directory, &user).unwrap();
    let dest = user.join("Übung");
    let verified = VerifiedCabinetSet::verify(&user, &cabinet_checksums("iscab")).unwrap();
    let limits = ExtractLimits::default();
    let report = extract_installshield_cab(&verified, &dest, &limits).unwrap();
    assert_unpacked_correctly(&report, &dest);
}

#[test]
fn skip_reasons_leave_the_core_as_stable_codes() {
    for (reason, code) in [
        (SkipReason::SymbolicLink, "symbolic-link"),
        (SkipReason::HardLink, "hard-link"),
        (SkipReason::NotARegularFile, "not-a-regular-file"),
        (SkipReason::MarkedInvalid, "marked-invalid"),
    ] {
        assert_eq!(reason.code(), code);
        assert_eq!(serde_json::to_value(reason).unwrap(), code);
    }
}

// ------------------------------------------- unshield only sees verified files

#[test]
fn a_truncated_header_never_reaches_unshield() {
    // unshield crashes on a header cut off like this. The checksum check
    // stops it first, and the process is still alive to say so.
    let (temp, directory) = copied_cabinet_set();
    let header = directory.join("data1.hdr");
    let bytes = fs::read(&header).unwrap();
    fs::write(&header, &bytes[..bytes.len() / 3]).unwrap();

    let result = VerifiedCabinetSet::verify(&directory, &cabinet_checksums("iscab"));
    match result {
        Err(error @ ExtractError::ChecksumMismatch { .. }) => {
            assert_eq!(error.code(), "checksum-mismatch")
        }
        other => panic!("expected a checksum mismatch, got {other:?}"),
    }
    assert!(!temp.path().join("out").exists());
}

#[test]
fn a_single_changed_byte_in_a_cabinet_is_refused() {
    let (_temp, directory) = copied_cabinet_set();
    let cabinet = directory.join("data1.cab");
    let mut bytes = fs::read(&cabinet).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    fs::write(&cabinet, bytes).unwrap();
    let result = VerifiedCabinetSet::verify(&directory, &cabinet_checksums("iscab"));
    assert!(
        matches!(result, Err(ExtractError::ChecksumMismatch { .. })),
        "{result:?}"
    );
}

#[test]
fn an_unlisted_file_of_the_same_set_is_refused() {
    // unshield would open data2.cab or a differently spelled header by itself.
    for stray in ["data2.cab", "Data3.CAB", "DATA2.hdr"] {
        let (_temp, directory) = copied_cabinet_set();
        fs::write(directory.join(stray), b"nobody vouched for this").unwrap();
        let result = VerifiedCabinetSet::verify(&directory, &cabinet_checksums("iscab"));
        match result {
            Err(error @ ExtractError::UnverifiedFile { .. }) => {
                assert_eq!(error.code(), "unverified-file")
            }
            other => panic!("{stray}: expected an unverified file error, got {other:?}"),
        }
    }
    // Files that unshield does not look at are nobody's business.
    let (_temp, directory) = copied_cabinet_set();
    fs::write(directory.join("setup.inx"), b"other file").unwrap();
    fs::write(directory.join("layout.bin"), b"other file").unwrap();
    VerifiedCabinetSet::verify(&directory, &cabinet_checksums("iscab")).unwrap();
}

#[test]
fn a_cabinet_set_needs_every_file_and_a_usable_list() {
    let (_temp, directory) = copied_cabinet_set();
    let good = cabinet_checksums("iscab");

    // A file on disk that the list does not cover.
    let only_cabinet: Vec<ExpectedFile> = good
        .iter()
        .filter(|f| f.name == "data1.cab")
        .cloned()
        .collect();
    assert!(matches!(
        VerifiedCabinetSet::verify(&directory, &only_cabinet),
        Err(ExtractError::UnverifiedFile { .. })
    ));

    // A listed file that is not there.
    let mut with_missing = good.clone();
    with_missing.push(ExpectedFile {
        name: "data2.cab".to_owned(),
        sha256: "a".repeat(64),
    });
    assert!(matches!(
        VerifiedCabinetSet::verify(&directory, &with_missing),
        Err(ExtractError::Open { .. })
    ));

    let named = |name: &str| {
        vec![ExpectedFile {
            name: name.to_owned(),
            sha256: "a".repeat(64),
        }]
    };
    let unusable: Vec<(&str, Vec<ExpectedFile>)> = vec![
        ("empty list", Vec::new()),
        ("path instead of a name", named("../iscab/data1.cab")),
        ("subdirectory", named("sub/data1.cab")),
        ("other kind of file", named("data1.exe")),
        ("no volume number", named("data.cab")),
        ("first volume missing", named("data2.cab")),
        (
            "two sets mixed",
            vec![good[0].clone(), named("other1.cab").remove(0)],
        ),
        ("listed twice", vec![good[0].clone(), good[0].clone()]),
        (
            "upper-case checksum",
            vec![ExpectedFile {
                name: "data1.cab".to_owned(),
                sha256: "A".repeat(64),
            }],
        ),
        (
            "short checksum",
            vec![ExpectedFile {
                name: "data1.cab".to_owned(),
                sha256: "abc".to_owned(),
            }],
        ),
    ];
    for (what, list) in unusable {
        let result = VerifiedCabinetSet::verify(&directory, &list);
        match result {
            Err(error @ ExtractError::InvalidCabinetSet(_)) => {
                assert_eq!(error.code(), "invalid-cabinet-set", "{what}")
            }
            other => panic!("{what}: expected an unusable list, got {other:?}"),
        }
    }
}

#[test]
fn a_cabinet_path_too_long_for_unshield_is_refused() {
    // unshield cuts names off at 256 bytes and would then open some other,
    // unverified file. An intact set in such a place is refused up front.
    let temp = tempfile::tempdir().unwrap();
    let mut directory = temp.path().to_owned();
    while directory.as_os_str().len() <= MAX_CABINET_PATH_BYTES {
        directory.push("a-directory-with-a-rather-long-name");
    }
    fs::create_dir_all(&directory).unwrap();
    for file in cabinet_checksums("iscab") {
        fs::copy(
            testdata("iscab").join(&file.name),
            directory.join(&file.name),
        )
        .unwrap();
    }
    let result = VerifiedCabinetSet::verify(&directory, &cabinet_checksums("iscab"));
    match result {
        Err(error @ ExtractError::UnsupportedPath { .. }) => {
            assert_eq!(error.code(), "unsupported-path")
        }
        other => panic!("expected an unsupported path, got {other:?}"),
    }

    // Just below the limit the same set unpacks.
    let mut directory = temp.path().join("ok");
    let room = MAX_CABINET_PATH_BYTES - "/data1.cab".len() - directory.as_os_str().len() - 1;
    directory.push("b".repeat(room));
    assert_eq!(
        directory.join("data1.cab").as_os_str().len(),
        MAX_CABINET_PATH_BYTES
    );
    fs::create_dir_all(&directory).unwrap();
    for file in cabinet_checksums("iscab") {
        fs::copy(
            testdata("iscab").join(&file.name),
            directory.join(&file.name),
        )
        .unwrap();
    }
    let set = VerifiedCabinetSet::verify(&directory, &cabinet_checksums("iscab")).unwrap();
    let dest = temp.path().join("out");
    let report = extract_installshield_cab(&set, &dest, &ExtractLimits::default()).unwrap();
    assert_unpacked_correctly(&report, &dest);
}

#[cfg(unix)]
#[test]
fn a_link_in_place_of_a_cabinet_file_is_refused() {
    let (temp, directory) = copied_cabinet_set();
    let real = temp.path().join("elsewhere.hdr");
    fs::rename(directory.join("data1.hdr"), &real).unwrap();
    std::os::unix::fs::symlink(&real, directory.join("data1.hdr")).unwrap();
    let result = VerifiedCabinetSet::verify(&directory, &cabinet_checksums("iscab"));
    assert!(
        matches!(result, Err(ExtractError::Open { .. })),
        "{result:?}"
    );
}

#[test]
fn installshield_directory_that_escapes_is_refused() {
    let (temp, _dest, result) = unpack_cabinet("iscab-unsafe");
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
    let (_temp, dest, result) = unpack_cabinet("iscab-badmd5");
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
    let set = VerifiedCabinetSet::verify(&testdata("iscab"), &cabinet_checksums("iscab")).unwrap();
    let result = extract_installshield_cab(&set, &dest, &limits);
    assert!(matches!(
        result,
        Err(ExtractError::TooLarge { limit: 1000 })
    ));
    assert!(!dest.join("Maps/DM-Deck16Test.unr").exists());
}

#[test]
fn a_file_group_is_unpacked_into_a_folder_of_its_name() {
    let set = VerifiedCabinetSet::verify(&testdata("iscab"), &cabinet_checksums("iscab")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let limits = ExtractLimits::default();
    let all = extract_installshield_cab(&set, &dir.path().join("all"), &limits).unwrap();
    let group = dir.path().join("group");
    let report = extract_installshield_groups(
        &set,
        &["Deck16Test"],
        &group,
        &limits,
        &mut |done, total| {
            assert!(done <= total);
            true
        },
    )
    .unwrap();
    assert_eq!(report.files.len(), all.files.len());
    for (file, same) in report.files.iter().zip(&all.files) {
        assert_eq!(file.path, format!("Deck16Test/{}", same.path));
        assert_eq!(file.sha256, same.sha256);
        assert!(group.join(&file.path).is_file());
    }
    let stopped = dir.path().join("stopped");
    let groups = ["Deck16Test"];
    assert!(
        extract_installshield_groups(&set, &groups, &stopped, &limits, &mut |_, _| false).is_err()
    );
    assert!(std::fs::read_dir(&stopped).unwrap().next().is_none());
    let other = dir.path().join("other");
    let error = extract_installshield_groups(&set, &["Missing"], &other, &limits, &mut |_, _| true)
        .unwrap_err();
    assert_eq!(error.code(), "damaged-archive");
}
