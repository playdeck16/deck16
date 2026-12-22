// SPDX-License-Identifier: GPL-3.0-only

//! Picks the catalog that is built into the app: the newest file in
//! `catalog/signed/`. Those files are named after their sequence number
//! (`catalog-0002.signed.json`), so the newest is the highest number.

use std::path::PathBuf;

fn main() {
    // Asked while it runs: a copy of the sources elsewhere that shares the
    // folder of what was built would look where this was compiled.
    let here = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo names the folder");
    let directory = PathBuf::from(here).join("../../catalog/signed");
    println!("cargo:rerun-if-changed={}", directory.display());

    let mut newest: Option<(u64, PathBuf)> = None;
    let entries = std::fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("cannot list {}: {error}", directory.display()));
    for entry in entries {
        let path = entry.expect("directory entry").path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let number = name
            .strip_prefix("catalog-")
            .and_then(|rest| rest.strip_suffix(".signed.json"))
            .and_then(|digits| digits.parse::<u64>().ok());
        if let Some(number) = number {
            if newest.as_ref().is_none_or(|(highest, _)| number > *highest) {
                newest = Some((number, path));
            }
        }
    }
    let (_, path) = newest.unwrap_or_else(|| {
        panic!(
            "no catalog-NNNN.signed.json in {}; the app needs a signed catalog to ship with",
            directory.display()
        )
    });
    // The path is used as it is: making it canonical would turn it into a
    // "\\\\?\\" path on Windows, which not every tool reads.
    println!("cargo:rustc-env=DECK16_BUNDLED_CATALOG={}", path.display());
}
