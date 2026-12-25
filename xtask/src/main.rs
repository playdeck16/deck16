// SPDX-License-Identifier: GPL-3.0-only

//! Repository maintenance tasks.
//!
//! `cargo xtask licenses` writes one list for each program we give to people:
//! `licenses/THIRD-PARTY.txt` for the command line tool and
//! `licenses/THIRD-PARTY-APP.txt` for the app. Each names every piece of
//! foreign software inside, with its license text.
//! `cargo xtask licenses --check` fails if a committed list is out of date
//! or if a dependency has a license that is not on the allow list. CI runs
//! the check, so a new dependency cannot slip in unnoticed. The list of the
//! app needs the npm packages (`npm ci` in `ui/`).
//!
//! `cargo xtask headers --check` fails if a source file does not name its
//! license in its first lines (`SPDX-License-Identifier: GPL-3.0-only`).

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// A program we give to people.
struct Shipped {
    /// The package whose dependencies end up in it.
    package: &'static str,
    /// Where its list is written, relative to the repository root.
    output: &'static str,
    /// Whether it contains the interface with its npm packages and fonts.
    interface: bool,
}

const SHIPPED: &[Shipped] = &[
    Shipped {
        package: "deck16-cli",
        output: "licenses/THIRD-PARTY.txt",
        interface: false,
    },
    Shipped {
        package: "deck16-app",
        output: "licenses/THIRD-PARTY-APP.txt",
        interface: true,
    },
];

/// The systems Deck16 is built for. Packages that other systems alone need,
/// such as Android or browsers, are in no binary and so not in the lists.
const SYSTEMS: &[&str] = &[
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-pc-windows-msvc",
    "x86_64-pc-windows-msvc",
    "aarch64-unknown-linux-gnu",
    "x86_64-unknown-linux-gnu",
];

/// Licenses that may be combined with GPL-3.0-only code in one binary.
/// Adding one here is a deliberate decision, not a formality.
const ALLOWED_LICENSES: &[&str] = &[
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "ISC",
    "MIT",
    "MIT-0",
    // Weak copyleft per file; section 3.3 allows the combination with the GPL.
    "MPL-2.0",
    // Fonts. Bundling them with any software is allowed, selling them alone is not.
    "OFL-1.1",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Unlicense",
    "Zlib",
    "bzip2-1.0.6",
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["licenses"] => licenses(false),
        ["licenses", "--check"] => licenses(true),
        ["headers"] | ["headers", "--check"] => headers(),
        _ => Err("usage: cargo xtask licenses [--check] | cargo xtask headers --check".to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives one level below the repository root")
        .to_owned()
}

// ------------------------------------------------------------ cargo metadata

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Resolve,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    license: Option<String>,
    repository: Option<String>,
    manifest_path: PathBuf,
    source: Option<String>,
}

#[derive(Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<NodeDep>,
}

#[derive(Deserialize)]
struct NodeDep {
    pkg: String,
    dep_kinds: Vec<DepKind>,
}

#[derive(Deserialize)]
struct DepKind {
    kind: Option<String>,
}

fn cargo_metadata(root: &Path, system: &str) -> Result<Metadata, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked"])
        .args(["--filter-platform", system])
        .current_dir(root)
        .output()
        .map_err(|e| format!("cannot run cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("cannot read cargo metadata: {e}"))
}

/// Every package the shipped binary links on the system of `metadata`: the
/// normal (not build, not dev) dependencies, followed transitively.
fn shipped_packages<'a>(metadata: &'a Metadata, shipped: &str) -> Result<Vec<&'a Package>, String> {
    let by_id: BTreeMap<&str, &Package> = metadata
        .packages
        .iter()
        .map(|p| (p.id.as_str(), p))
        .collect();
    let nodes: BTreeMap<&str, &Node> = metadata
        .resolve
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n))
        .collect();
    let start = metadata
        .packages
        .iter()
        .find(|p| p.name == shipped)
        .ok_or_else(|| format!("package {shipped} not found"))?;

    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut queue = vec![start.id.as_str()];
    while let Some(id) = queue.pop() {
        if !seen.insert(id) {
            continue;
        }
        let node = nodes
            .get(id)
            .ok_or_else(|| format!("no dependency information for {id}"))?;
        for dep in &node.deps {
            if dep.dep_kinds.iter().any(|k| k.kind.is_none()) {
                queue.push(dep.pkg.as_str());
            }
        }
    }
    let mut packages: Vec<&Package> = seen
        .into_iter()
        .map(|id| by_id[id])
        // Our own crates are covered by the repository's LICENSE.
        .filter(|p| p.source.is_some())
        .collect();
    packages.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(packages)
}

// ------------------------------------------------------- license expressions

/// Checks an SPDX expression against the allow list. With `OR` one side is
/// enough, with `AND` both sides are needed. Returns the first license that
/// is not allowed and has no allowed alternative.
fn check_expression(expression: &str) -> Result<(), String> {
    // Older crates write "MIT/Apache-2.0" for "MIT OR Apache-2.0".
    let normalized = expression.replace('/', " OR ");
    let spaced = normalized.replace('(', " ( ").replace(')', " ) ");
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    let mut position = 0;
    let result = parse_or(&tokens, &mut position)?;
    if position != tokens.len() {
        return Err(format!("cannot read license expression \"{expression}\""));
    }
    result.map_err(|license| format!("license \"{license}\" is not on the allow list"))
}

type Verdict = Result<(), String>;

fn parse_or(tokens: &[&str], position: &mut usize) -> Result<Verdict, String> {
    let mut verdict = parse_and(tokens, position)?;
    while tokens.get(*position) == Some(&"OR") {
        *position += 1;
        let right = parse_and(tokens, position)?;
        verdict = match (verdict, right) {
            (Ok(()), _) | (_, Ok(())) => Ok(()),
            (Err(left), Err(_)) => Err(left),
        };
    }
    Ok(verdict)
}

fn parse_and(tokens: &[&str], position: &mut usize) -> Result<Verdict, String> {
    let mut verdict = parse_atom(tokens, position)?;
    while tokens.get(*position) == Some(&"AND") {
        *position += 1;
        let right = parse_atom(tokens, position)?;
        verdict = verdict.and(right);
    }
    Ok(verdict)
}

fn parse_atom(tokens: &[&str], position: &mut usize) -> Result<Verdict, String> {
    let token = *tokens
        .get(*position)
        .ok_or_else(|| "license expression ends unexpectedly".to_owned())?;
    *position += 1;
    if token == "(" {
        let inner = parse_or(tokens, position)?;
        if tokens.get(*position) != Some(&")") {
            return Err("license expression has an unclosed bracket".to_owned());
        }
        *position += 1;
        return Ok(inner);
    }
    if matches!(token, ")" | "OR" | "AND" | "WITH") {
        return Err(format!("unexpected \"{token}\" in license expression"));
    }
    let mut license = token.to_owned();
    if tokens.get(*position) == Some(&"WITH") {
        let exception = tokens
            .get(*position + 1)
            .ok_or_else(|| "license expression ends after WITH".to_owned())?;
        license = format!("{token} WITH {exception}");
        *position += 2;
    }
    Ok(if ALLOWED_LICENSES.contains(&license.as_str()) {
        Ok(())
    } else {
        Err(license)
    })
}

// ----------------------------------------------------------------- components

/// One piece of software in the list.
struct Component {
    name: String,
    version: String,
    license: String,
    origin: String,
    /// (file name, text)
    texts: Vec<(String, String)>,
}

fn is_license_file(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    ["LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"]
        .iter()
        .any(|prefix| upper.starts_with(prefix))
}

fn read_text(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    // A few old license files are Latin-1; keep every byte readable.
    let text = String::from_utf8(bytes.clone())
        .unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect());
    Ok(normalize(&text))
}

/// Same text on every system: LF line ends, no trailing blanks, one final newline.
fn normalize(text: &str) -> String {
    let mut out = String::new();
    for line in text.replace("\r\n", "\n").replace('\r', "\n").lines() {
        out.push_str(line.trim_end());
        out.push('\n');
    }
    format!("{}\n", out.trim_matches('\n'))
}

fn crate_component(package: &Package) -> Result<Component, String> {
    let license = package
        .license
        .clone()
        .ok_or_else(|| format!("{} {} declares no license", package.name, package.version))?;
    check_expression(&license).map_err(|e| format!("{} {}: {e}", package.name, package.version))?;

    let directory = package
        .manifest_path
        .parent()
        .ok_or("a manifest has no directory")?;
    Ok(Component {
        name: package.name.clone(),
        version: package.version.clone(),
        license,
        origin: package
            .repository
            .clone()
            .unwrap_or_else(|| "https://crates.io/crates/".to_owned() + &package.name),
        texts: license_texts(directory)?,
    })
}

/// Every license file directly inside a package.
fn license_texts(directory: &Path) -> Result<Vec<(String, String)>, String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .map_err(|e| format!("cannot list {}: {e}", directory.display()))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_license_file(name))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| Ok((name.clone(), read_text(&directory.join(&name))?)))
        .collect()
}

// ------------------------------------------------------------- npm packages

#[derive(Deserialize)]
struct NpmLock {
    packages: BTreeMap<String, NpmEntry>,
}

#[derive(Deserialize)]
struct NpmEntry {
    version: Option<String>,
    license: Option<String>,
    /// Only needed to build: Vite, TypeScript and what they need.
    #[serde(default)]
    dev: bool,
    /// Never reaches the app: an optional part for another system.
    #[serde(default)]
    optional: bool,
}

/// The npm packages that end up in the interface, fonts included, as the
/// lock file has them: everything that is not only there for building.
fn npm_components(root: &Path) -> Result<Vec<Component>, String> {
    let lock = root.join("ui/package-lock.json");
    let text =
        fs::read_to_string(&lock).map_err(|e| format!("cannot read {}: {e}", lock.display()))?;
    let lock: NpmLock =
        serde_json::from_str(&text).map_err(|e| format!("cannot read the npm lock file: {e}"))?;
    let mut components = Vec::new();
    for (place, entry) in &lock.packages {
        // The entry without a name is the interface itself.
        if place.is_empty() || entry.dev || entry.optional {
            continue;
        }
        let name = place.rsplit("node_modules/").next().unwrap_or(place);
        let version = entry.version.clone().unwrap_or_default();
        let license = entry
            .license
            .clone()
            .ok_or_else(|| format!("{name} {version} declares no license"))?;
        check_expression(&license).map_err(|e| format!("{name} {version}: {e}"))?;
        let directory = root.join("ui").join(place);
        if !directory.is_dir() {
            return Err(format!(
                "the npm package {name} is not installed. Run `npm ci` in ui/ first."
            ));
        }
        // chiptune3 is MIT, but holds libopenmpt, built to WebAssembly,
        // under the BSD license of the OpenMPT project.
        if name == "chiptune3" {
            let (made_for, inside) = LIBOPENMPT_IN_CHIPTUNE3;
            if version != made_for {
                return Err(format!(
                    "chiptune3 is now {version}: look up which libopenmpt it holds \
                     (its README) and change LIBOPENMPT_IN_CHIPTUNE3"
                ));
            }
            components.push(Component {
                name: "libopenmpt (in chiptune3)".to_owned(),
                version: inside.to_owned(),
                license: "BSD-3-Clause".to_owned(),
                origin: "https://lib.openmpt.org/libopenmpt/".to_owned(),
                texts: vec![(
                    "LICENSE".to_owned(),
                    read_text(&root.join("licenses/libopenmpt-LICENSE.txt"))?,
                )],
            });
        }
        components.push(Component {
            name: format!("{name} (npm)"),
            version,
            license,
            origin: format!("https://www.npmjs.com/package/{name}"),
            texts: license_texts(&directory)?,
        });
    }
    Ok(components)
}

/// The version of chiptune3 and that of the libopenmpt it holds.
const LIBOPENMPT_IN_CHIPTUNE3: (&str, &str) = ("0.8.10", "0.8.9");

/// The directory of a crate from the registry, to reach the C sources it bundles.
fn crate_dir<'a>(packages: &[&'a Package], name: &str) -> Result<&'a Path, String> {
    packages
        .iter()
        .find(|p| p.name == name)
        .and_then(|p| p.manifest_path.parent())
        .ok_or_else(|| format!("the crate {name} is not among the shipped dependencies"))
}

/// The text after `marker` up to the next character that cannot be part of a
/// version number.
fn version_after(text: &str, marker: &str) -> Option<String> {
    let start = text.find(marker)? + marker.len();
    let version: String = text[start..]
        .trim_start_matches([' ', '"'])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.')
        .collect();
    (!version.is_empty()).then_some(version)
}

/// C libraries that are compiled into the binary but are not crates of their
/// own: the two submodules and what the compression crates bundle.
fn bundled_components(root: &Path, packages: &[&Package]) -> Result<Vec<Component>, String> {
    let read = |path: PathBuf| {
        fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))
    };
    let mut components = Vec::new();

    // libarchive: build/version holds 3008011 for 3.8.11.
    let libarchive = root.join("third_party/libarchive");
    let number: u32 = read(libarchive.join("build/version"))?
        .trim()
        .parse()
        .map_err(|_| "cannot read the libarchive version".to_owned())?;
    components.push(Component {
        name: "libarchive".to_owned(),
        version: format!(
            "{}.{}.{}",
            number / 1_000_000,
            number / 1000 % 1000,
            number % 1000
        ),
        // From COPYING: most files BSD-2-Clause, two with the 3-clause UC
        // Regents notice, BLAKE2 triple-licensed, one file public domain.
        license: "BSD-2-Clause AND BSD-3-Clause AND (CC0-1.0 OR OpenSSL OR Apache-2.0)".to_owned(),
        origin: "https://github.com/libarchive/libarchive".to_owned(),
        texts: vec![(
            "COPYING".to_owned(),
            read_text(&libarchive.join("COPYING"))?,
        )],
    });

    // unshield. Its bundled MD5 code (RSA reference implementation) is not
    // compiled; see crates/archive-sys/shim/openssl/evp.h.
    let unshield = root.join("third_party/unshield");
    let cmake = read(unshield.join("CMakeLists.txt"))?;
    let part = |name: &str| {
        version_after(&cmake, &format!("set(PROJECT_VERSION_{name}"))
            .ok_or_else(|| "cannot read the unshield version".to_owned())
    };
    components.push(Component {
        name: "unshield".to_owned(),
        version: format!("{}.{}.{}", part("MAJOR")?, part("MINOR")?, part("PATCH")?),
        license: "MIT".to_owned(),
        origin: "https://github.com/twogood/unshield".to_owned(),
        texts: vec![("LICENSE".to_owned(), read_text(&unshield.join("LICENSE"))?)],
    });
    // zlib inside libz-sys.
    let zlib = crate_dir(packages, "libz-sys")?.join("src/zlib");
    components.push(Component {
        name: "zlib (built by the libz-sys crate)".to_owned(),
        version: version_after(&read(zlib.join("zlib.h"))?, "#define ZLIB_VERSION")
            .ok_or("cannot read the zlib version")?,
        license: "Zlib".to_owned(),
        origin: "https://zlib.net".to_owned(),
        texts: vec![("LICENSE".to_owned(), read_text(&zlib.join("LICENSE"))?)],
    });

    // liblzma (XZ Utils) inside liblzma-sys. Only liblzma is linked, which is 0BSD.
    let xz = crate_dir(packages, "liblzma-sys")?.join("xz");
    let version_header = read(xz.join("src/liblzma/api/lzma/version.h"))?;
    let part = |name: &str| {
        version_after(&version_header, &format!("#define LZMA_VERSION_{name}"))
            .ok_or_else(|| "cannot read the liblzma version".to_owned())
    };
    components.push(Component {
        name: "liblzma from XZ Utils (built by the liblzma-sys crate)".to_owned(),
        version: format!("{}.{}.{}", part("MAJOR")?, part("MINOR")?, part("PATCH")?),
        license: "0BSD".to_owned(),
        origin: "https://tukaani.org/xz/".to_owned(),
        texts: vec![
            ("COPYING".to_owned(), read_text(&xz.join("COPYING"))?),
            (
                "COPYING.0BSD".to_owned(),
                read_text(&xz.join("COPYING.0BSD"))?,
            ),
        ],
    });

    // bzip2 inside bzip2-sys. The source directory carries the version.
    let bzip2_crate = crate_dir(packages, "bzip2-sys")?;
    let bzip2_dir = fs::read_dir(bzip2_crate)
        .map_err(|e| format!("cannot list {}: {e}", bzip2_crate.display()))?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .find(|name| name.starts_with("bzip2-"))
        .ok_or("the bzip2-sys crate no longer bundles a bzip2-* directory")?;
    components.push(Component {
        name: "bzip2 (built by the bzip2-sys crate)".to_owned(),
        version: bzip2_dir.trim_start_matches("bzip2-").to_owned(),
        license: "bzip2-1.0.6".to_owned(),
        origin: "https://sourceware.org/bzip2/".to_owned(),
        texts: vec![(
            "LICENSE".to_owned(),
            read_text(&bzip2_crate.join(&bzip2_dir).join("LICENSE"))?,
        )],
    });

    // The C parts go through the same allow list as the crates.
    for component in &components {
        check_expression(&component.license)
            .map_err(|e| format!("{} {}: {e}", component.name, component.version))?;
    }
    Ok(components)
}

// --------------------------------------------------------------------- output

fn render(components: &[Component]) -> String {
    let mut out = String::new();
    out.push_str(
        "Third-party software in Deck16\n\
         ==============================\n\
         \n\
         Written by `cargo xtask licenses`. Do not edit by hand.\n\
         \n\
         Deck16 itself is free software under the GNU General Public License,\n\
         version 3 (see the file LICENSE). It contains the software listed below.\n\
         Part 1 lists every component with its license, part 2 has the license\n\
         texts. A text shared by several components is printed once.\n\
         \n\
         \n\
         Part 1: Components\n\
         ------------------\n\
         \n",
    );
    for component in components {
        out.push_str(&format!(
            "{} {}\n    License: {}\n    Source:  {}\n",
            component.name, component.version, component.license, component.origin
        ));
        if component.texts.is_empty() {
            out.push_str("    (the package contains no license file)\n");
        }
        out.push('\n');
    }

    // Group identical texts.
    let mut order: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for component in components {
        for (file, text) in &component.texts {
            let digest: String = Sha256::digest(text.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let user = format!("{} {} ({file})", component.name, component.version);
            match groups.get_mut(&digest) {
                Some((_, users)) => users.push(user),
                None => {
                    order.push(digest.clone());
                    groups.insert(digest, (text.clone(), vec![user]));
                }
            }
        }
    }
    out.push_str("\nPart 2: License texts\n---------------------\n");
    for digest in order {
        let (text, users) = &groups[&digest];
        out.push_str(&format!("\n{}\n", "=".repeat(78)));
        out.push_str("Applies to:\n");
        for user in users {
            out.push_str(&format!("  - {user}\n"));
        }
        out.push_str(&format!("{}\n\n", "=".repeat(78)));
        out.push_str(text);
    }
    out
}

fn licenses(check: bool) -> Result<(), String> {
    let root = repo_root();
    // One at a time: cargo fails when asked for several systems at once.
    let systems = SYSTEMS
        .iter()
        .map(|system| cargo_metadata(&root, system))
        .collect::<Result<Vec<_>, _>>()?;
    for shipped in SHIPPED {
        license_list(&root, &systems, shipped, check)?;
    }
    Ok(())
}

fn license_list(
    root: &Path,
    systems: &[Metadata],
    shipped: &Shipped,
    check: bool,
) -> Result<(), String> {
    let output = shipped.output;
    let mut found = BTreeMap::new();
    for metadata in systems {
        for package in shipped_packages(metadata, shipped.package)? {
            found.insert((&package.name, &package.version), package);
        }
    }
    let packages: Vec<&Package> = found.into_values().collect();

    let mut components = bundled_components(root, &packages)?;
    if shipped.interface {
        components.extend(npm_components(root)?);
    }
    for package in &packages {
        components.push(crate_component(package)?);
    }
    let missing: Vec<String> = components
        .iter()
        .filter(|c| c.texts.is_empty())
        .map(|c| format!("{} {}", c.name, c.version))
        .collect();
    if !missing.is_empty() {
        eprintln!(
            "note: no license file inside the package of: {}",
            missing.join(", ")
        );
    }

    let rendered = render(&components);
    let target = root.join(output);
    if check {
        let committed = fs::read_to_string(&target)
            .map_err(|e| format!("cannot read {}: {e}", target.display()))?;
        if normalize(&committed) != normalize(&rendered) {
            return Err(format!(
                "{output} is out of date. Run `cargo xtask licenses` and commit the result."
            ));
        }
        println!("{output} is up to date ({} components).", components.len());
    } else {
        fs::create_dir_all(target.parent().expect("the output has a directory"))
            .and_then(|()| fs::write(&target, &rendered))
            .map_err(|e| format!("cannot write {}: {e}", target.display()))?;
        println!("Wrote {output} ({} components).", components.len());
    }
    Ok(())
}

// -------------------------------------------------------------------- headers

/// The line every source file of this repository carries near its top.
const LICENSE_LINE: &str = "SPDX-License-Identifier: GPL-3.0-only";

/// Directories that hold no source files of this repository.
const NOT_OUR_SOURCES: &[&str] = &[
    ".git",
    "target",
    // Foreign sources with their own licenses.
    "third_party",
    // Generated license list.
    "licenses",
    // Files of libarchive with fixes, under libarchive's own license.
    "crates/archive-sys/fixed/libarchive",
    "crates/archive-sys/fixed/rar4-fix.patch",
    "crates/archive-sys/fixed/zip64-fix.patch",
    // Game patches by others, who are named in them.
    "crates/core/src/emulator/patches",
    // Private material of the maintainer, never committed.
    "assets",
    "local",
    // Installed npm packages, the built interface and files Tauri writes.
    "ui/node_modules",
    "ui/dist",
    "crates/app/gen",
    "crates/app/permissions/autogenerated",
    // Binary test fixtures.
    "testdata/archives",
    "testdata/iscab",
    "testdata/iscab-unsafe",
    "testdata/iscab-badmd5",
];

/// What the header check makes of a file, going by its name.
#[derive(Debug, PartialEq, Eq)]
enum HeaderRule {
    /// Must carry the license line.
    Required,
    /// Cannot carry a comment (JSON, key material) or is generated.
    Exempt,
    /// A kind of file nobody has decided about yet.
    Unknown,
}

fn header_rule(relative: &str) -> HeaderRule {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    let extension = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match name {
        ".gitignore" | ".gitattributes" | ".gitmodules" => return HeaderRule::Required,
        // The license itself, and files cargo writes.
        "LICENSE" | "Cargo.lock" | ".DS_Store" => return HeaderRule::Exempt,
        // macOS has refused entitlements with comments in them.
        "entitlements.plist" => return HeaderRule::Exempt,
        _ => {}
    }
    match extension {
        "rs" | "py" | "sh" | "toml" | "yml" | "yaml" | "md" | "h" | "c" | "ts" | "css" | "html"
        | "swift" | "patch" | "m" | "def" | "nsh" | "plist" | "uc" => HeaderRule::Required,
        // JSON has no comments; the test key file is read as raw hex, and the
        // test key backup is JSON that must stay byte for byte what it is.
        "json" | "key" | "backup" => HeaderRule::Exempt,
        // The app's icons, drawn by scripts/make-icons.swift.
        "png" | "ico" | "icns" => HeaderRule::Exempt,
        // The pictures of the README.
        "jpg" | "webp" => HeaderRule::Exempt,
        // The pictures of the Windows installer, drawn by packaging/windows.
        "bmp" => HeaderRule::Exempt,
        // Chakra Petch, under the SIL Open Font License, which it names itself.
        "ttf" => HeaderRule::Exempt,
        // What the compiler of Unreal II XMP makes of the source beside it,
        // see scripts/make-xmp-camera.sh.
        "u" if relative.starts_with("crates/core/src/xmp_camera/") => HeaderRule::Exempt,
        // Setups for the tests, made by testdata/gen/make_setups.py.
        "exe" if relative.starts_with("testdata/setups/") => HeaderRule::Exempt,
        _ => HeaderRule::Unknown,
    }
}

fn has_license_line(text: &str) -> bool {
    text.lines().take(5).any(|line| line.contains(LICENSE_LINE))
}

fn collect_files(root: &Path, directory: &Path, found: &mut Vec<String>) -> Result<(), String> {
    let entries =
        fs::read_dir(directory).map_err(|e| format!("cannot read {}: {e}", directory.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read {}: {e}", directory.display()))?;
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .expect("walked from the root")
            .to_string_lossy()
            .replace('\\', "/");
        if NOT_OUR_SOURCES.contains(&relative.as_str()) {
            continue;
        }
        let kind = entry
            .file_type()
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if kind.is_dir() {
            collect_files(root, &path, found)?;
        } else if kind.is_file() {
            found.push(relative);
        }
    }
    Ok(())
}

fn headers() -> Result<(), String> {
    let root = repo_root();
    let mut files = Vec::new();
    collect_files(&root, &root, &mut files)?;
    files.sort();

    let mut problems = Vec::new();
    let mut checked = 0;
    for relative in &files {
        match header_rule(relative) {
            HeaderRule::Exempt => {}
            HeaderRule::Unknown => problems.push(format!(
                "{relative}: unknown kind of file; decide in xtask (header_rule) whether it needs the license line"
            )),
            HeaderRule::Required => {
                checked += 1;
                let text = fs::read_to_string(root.join(relative))
                    .map_err(|e| format!("cannot read {relative}: {e}"))?;
                if !has_license_line(&text) {
                    problems.push(format!(
                        "{relative}: no \"{LICENSE_LINE}\" in the first five lines"
                    ));
                }
            }
        }
    }
    if problems.is_empty() {
        println!("{checked} source files name their license.");
        Ok(())
    } else {
        Err(format!("license headers:\n  {}", problems.join("\n  ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_sorted_into_header_rules() {
        for name in [
            "crates/core/src/lib.rs",
            "scripts/acceptance.sh",
            "Cargo.toml",
            ".github/workflows/ci.yml",
            "README.md",
            ".gitignore",
            "crates/archive-sys/shim/openssl/evp.h",
            "ui/src/main.ts",
            "ui/src/design/tokens.css",
            "ui/index.html",
            "scripts/make-icons.swift",
            "packaging/mac/pads.m",
            "crates/app/Info.plist",
            "crates/core/src/xmp_camera/Follow.uc",
        ] {
            assert_eq!(header_rule(name), HeaderRule::Required, "{name}");
        }
        for name in [
            "catalog/catalog.json",
            "Cargo.lock",
            "LICENSE",
            "crates/app/entitlements.plist",
            "crates/core/src/xmp_camera/Deck16Demo.u",
        ] {
            assert_eq!(header_rule(name), HeaderRule::Exempt, "{name}");
        }
        assert_eq!(header_rule("tool.exe"), HeaderRule::Unknown);
        // A package of a game anywhere else is nobody's yet.
        assert_eq!(header_rule("testdata/Core.u"), HeaderRule::Unknown);
        assert_eq!(header_rule("Makefile"), HeaderRule::Unknown);
    }

    #[test]
    fn the_license_line_must_be_near_the_top() {
        assert!(has_license_line(
            "#!/bin/sh\n# SPDX-License-Identifier: GPL-3.0-only\n"
        ));
        assert!(has_license_line(
            "<!-- SPDX-License-Identifier: GPL-3.0-only -->\n# Title\n"
        ));
        assert!(!has_license_line("// SPDX-License-Identifier: MIT\n"));
        assert!(!has_license_line(
            "\n\n\n\n\n\n// SPDX-License-Identifier: GPL-3.0-only\n"
        ));
    }

    #[test]
    fn bundled_c_code_passes_the_same_allow_list() {
        // The expressions used for libarchive and friends in bundled_components.
        assert!(check_expression(
            "BSD-2-Clause AND BSD-3-Clause AND (CC0-1.0 OR OpenSSL OR Apache-2.0)"
        )
        .is_ok());
        assert!(check_expression("MIT").is_ok());
        // The RSA reference MD5 (not compiled any more) would not pass.
        assert!(check_expression("RSA-MD").is_err());
    }

    #[test]
    fn license_expressions_are_checked_against_the_allow_list() {
        assert!(check_expression("MIT").is_ok());
        assert!(check_expression("MIT OR Apache-2.0").is_ok());
        assert!(check_expression("MIT/Apache-2.0").is_ok());
        assert!(check_expression("(MIT OR Apache-2.0) AND Unicode-3.0").is_ok());
        assert!(check_expression("Apache-2.0 WITH LLVM-exception OR MIT").is_ok());
        // One allowed alternative is enough.
        assert!(check_expression("GPL-2.0-only OR MIT").is_ok());
        // With AND, every part must be allowed.
        assert!(check_expression("MIT AND GPL-2.0-only").is_err());
        assert!(check_expression("GPL-2.0-only").is_err());
        assert!(check_expression("SSPL-1.0 OR BUSL-1.1").is_err());
        assert!(check_expression("MIT OR").is_err());
        assert!(check_expression("(MIT").is_err());
        assert!(check_expression("").is_err());
    }

    #[test]
    fn license_files_are_recognised_by_name() {
        for name in [
            "LICENSE",
            "LICENSE-MIT",
            "license.md",
            "COPYING",
            "NOTICE",
            "UNLICENSE",
        ] {
            assert!(is_license_file(name), "{name}");
        }
        for name in ["README.md", "Cargo.toml", "build.rs"] {
            assert!(!is_license_file(name), "{name}");
        }
    }

    #[test]
    fn texts_are_normalized() {
        assert_eq!(normalize("a  \r\nb\r\n\r\n\r\n"), "a\nb\n");
        assert_eq!(normalize("\n\nx"), "x\n");
    }

    #[test]
    fn versions_are_cut_out_of_headers() {
        assert_eq!(
            version_after("#define ZLIB_VERSION \"1.3.1\"\n", "#define ZLIB_VERSION").as_deref(),
            Some("1.3.1")
        );
        assert_eq!(
            version_after("set(PROJECT_VERSION_MAJOR 1)", "set(PROJECT_VERSION_MAJOR").as_deref(),
            Some("1")
        );
        assert_eq!(version_after("nothing here", "#define X"), None);
    }
}
