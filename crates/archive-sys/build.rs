// SPDX-License-Identifier: GPL-3.0-only

//! Builds libarchive and libunshield from the pinned sources in `third_party/`
//! as static libraries. Nothing is downloaded at build time and no system copy
//! of either library is used, so every target gets exactly the same code.
//!
//! zlib, liblzma and bzip2 come from `libz-sys`, `liblzma-sys` and `bzip2-sys`
//! (all built from their bundled sources); their headers and libraries are handed to the
//! libarchive CMake build.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let third_party = manifest_dir.join("..").join("..").join("third_party");
    let libarchive_src = third_party.join("libarchive");
    let unshield_src = third_party.join("unshield");

    for (name, dir) in [("libarchive", &libarchive_src), ("unshield", &unshield_src)] {
        if !dir.join("CMakeLists.txt").is_file() {
            panic!(
                "third_party/{name} is missing. Run `git submodule update --init` in the repository root."
            );
        }
    }

    println!("cargo:rerun-if-changed=build.rs");
    // The version files change whenever a submodule is moved to another release.
    println!(
        "cargo:rerun-if-changed={}",
        libarchive_src.join("build").join("version").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        unshield_src.join("CMakeLists.txt").display()
    );

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let is_windows = target_os == "windows";
    let is_msvc = is_windows && target_env == "msvc";

    let zlib = dep_library("Z", &["lib"], &["libz.a", "z.lib", "zlib.lib"]);
    let lzma = dep_library("LZMA", &[""], &["liblzma.a", "lzma.lib"]);
    let bzip2 = dep_library("BZIP2", &["lib"], &["libbz2.a", "bz2.lib"]);

    let libarchive_src = with_our_fixes(&libarchive_src, &manifest_dir.join("fixed"), &out_dir);
    build_libarchive(&libarchive_src, &zlib, &lzma, &bzip2, is_windows, is_msvc);
    build_unshield(&unshield_src, &out_dir, &zlib, is_windows, is_msvc);
}

/// The libarchive sources with the files of `fixed/libarchive` in place of
/// their originals: fixes of ours that are not (yet) in a release. Without
/// such files the pinned sources are built as they are.
fn with_our_fixes(src: &Path, fixed: &Path, out_dir: &Path) -> PathBuf {
    let ours = fixed.join("libarchive");
    println!("cargo:rerun-if-changed={}", fixed.display());
    let mut files = Vec::new();
    list_files(&ours, &ours, &mut files);
    if files.is_empty() {
        return src.to_owned();
    }
    let copy = out_dir.join("libarchive-src");
    let _ = fs::remove_dir_all(&copy);
    copy_tree(src, &copy);
    for relative in files {
        let from = ours.join(&relative);
        println!("cargo:rerun-if-changed={}", from.display());
        let original = src.join(&relative);
        assert!(
            original.is_file(),
            "fixed/libarchive/{} replaces no file of the pinned libarchive",
            relative.display()
        );
        fs::copy(&from, copy.join(&relative)).expect("copying a fixed libarchive file");
    }
    copy
}

fn list_files(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            list_files(root, &path, files);
        } else if let Ok(relative) = path.strip_prefix(root) {
            files.push(relative.to_owned());
        }
    }
}

/// Copies a source tree, without the history of git.
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("making the copy of the libarchive sources");
    for entry in fs::read_dir(from)
        .expect("reading the libarchive sources")
        .flatten()
    {
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let (path, target) = (entry.path(), to.join(&name));
        if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            fs::copy(&path, &target).expect("copying the libarchive sources");
        }
    }
}

struct DepLibrary {
    include: PathBuf,
    library: PathBuf,
}

/// Locates the header directory and the static library that a `*-sys`
/// dependency exported through its `links` metadata (`DEP_<NAME>_*`).
fn dep_library(name: &str, lib_subdirs: &[&str], candidates: &[&str]) -> DepLibrary {
    let include_var = format!("DEP_{name}_INCLUDE");
    let root_var = format!("DEP_{name}_ROOT");
    let include = env::var(&include_var).unwrap_or_else(|_| {
        panic!("{include_var} is not set; the dependency must be built from its bundled source")
    });
    let root = env::var(&root_var).unwrap_or_else(|_| {
        panic!("{root_var} is not set; the dependency must be built from its bundled source")
    });
    // `cargo:include` may hold several paths separated by commas; the first one is the build output.
    let include = PathBuf::from(include.split(',').next().unwrap());
    let root = PathBuf::from(root);

    for sub in lib_subdirs {
        for candidate in candidates {
            let path = if sub.is_empty() {
                root.join(candidate)
            } else {
                root.join(sub).join(candidate)
            };
            if path.is_file() {
                return DepLibrary {
                    include,
                    library: path,
                };
            }
        }
    }
    panic!(
        "could not find the static library for {name} under {} (looked for {candidates:?})",
        root.display()
    );
}

fn build_libarchive(
    src: &Path,
    zlib: &DepLibrary,
    lzma: &DepLibrary,
    bzip2: &DepLibrary,
    is_windows: bool,
    is_msvc: bool,
) {
    let mut cfg = cmake::Config::new(src);

    // The C code is always built optimised. On MSVC a CMake "Debug" build would
    // pull in the debug C runtime, which Rust never links against.
    cfg.profile("Release");

    cfg.define("BUILD_SHARED_LIBS", "OFF")
        .define("CMAKE_POSITION_INDEPENDENT_CODE", "ON")
        .define("ENABLE_WERROR", "OFF")
        // Command line tools, tests and anything we do not ship.
        .define("ENABLE_TAR", "OFF")
        .define("ENABLE_CPIO", "OFF")
        .define("ENABLE_CAT", "OFF")
        .define("ENABLE_UNZIP", "OFF")
        .define("ENABLE_TEST", "OFF")
        .define("ENABLE_COVERAGE", "OFF")
        .define("ENABLE_INSTALL", "ON")
        // Every optional system library is switched off explicitly. Otherwise the
        // result would depend on what happens to be installed on the build machine.
        .define("ENABLE_MBEDTLS", "OFF")
        .define("ENABLE_NETTLE", "OFF")
        .define("ENABLE_OPENSSL", "OFF")
        .define("ENABLE_LIBB2", "OFF")
        .define("ENABLE_LZ4", "OFF")
        .define("ENABLE_LZO", "OFF")
        .define("ENABLE_ZSTD", "OFF")
        .define("ENABLE_LIBXML2", "OFF")
        .define("ENABLE_BSDXML", "OFF")
        .define("ENABLE_EXPAT", "OFF")
        .define("ENABLE_WIN32_XMLLITE", "OFF")
        .define("ENABLE_PCREPOSIX", "OFF")
        .define("ENABLE_PCRE2POSIX", "OFF")
        .define("ENABLE_LIBGCC", "OFF")
        .define("ENABLE_XATTR", "OFF")
        .define("ENABLE_ACL", "OFF")
        .define("ENABLE_ICONV", "OFF")
        .define("POSIX_REGEX_LIB", "NONE")
        // zlib (zip, gzip) and liblzma (7z, xz) from the bundled builds.
        .define("ENABLE_ZLIB", "ON")
        .define("ZLIB_INCLUDE_DIR", &zlib.include)
        .define("ZLIB_LIBRARY", &zlib.library)
        .define("ENABLE_LZMA", "ON")
        .define("LIBLZMA_INCLUDE_DIR", &lzma.include)
        .define("LIBLZMA_LIBRARY", &lzma.library)
        // bzip2 for the Linux patch archives (.tar.bz2).
        .define("ENABLE_BZip2", "ON")
        .define("BZIP2_INCLUDE_DIR", &bzip2.include)
        .define("BZIP2_LIBRARIES", &bzip2.library)
        .define("BZIP2_LIBRARY_RELEASE", &bzip2.library);

    if is_windows {
        // Windows CNG provides the digests; it is part of the operating system.
        cfg.define("ENABLE_CNG", "ON");
    }
    if is_msvc {
        let static_crt = env::var("CARGO_CFG_TARGET_FEATURE")
            .map(|f| f.split(',').any(|feature| feature == "crt-static"))
            .unwrap_or(false);
        cfg.define(
            "CMAKE_MSVC_RUNTIME_LIBRARY",
            if static_crt {
                "MultiThreaded"
            } else {
                "MultiThreadedDLL"
            },
        );
        cfg.define("MSVC_USE_STATIC_CRT", if static_crt { "ON" } else { "OFF" });
    }

    let dst = cfg.build();

    // libarchive installs into `lib`; some distributions redirect that to `lib64`.
    for dir in ["lib", "lib64"] {
        let path = dst.join(dir);
        if path.is_dir() {
            println!("cargo:rustc-link-search=native={}", path.display());
        }
    }
    println!("cargo:rustc-link-lib=static=archive");
    if is_windows {
        println!("cargo:rustc-link-lib=dylib=bcrypt");
        println!("cargo:rustc-link-lib=dylib=advapi32");
        println!("cargo:rustc-link-lib=dylib=user32");
    }
    println!("cargo:include={}", dst.join("include").display());
}

fn build_unshield(src: &Path, out_dir: &Path, zlib: &DepLibrary, is_windows: bool, is_msvc: bool) {
    let lib = src.join("lib");

    // unshield includes its generated configuration as "lib/unshield_config.h".
    let generated = out_dir.join("unshield-generated");
    let generated_lib = generated.join("lib");
    fs::create_dir_all(&generated_lib).unwrap();
    fs::write(
        generated_lib.join("unshield_config.h"),
        unshield_config(&unshield_version(src), is_msvc),
    )
    .unwrap();

    let mut build = cc::Build::new();
    build
        .warnings(false)
        .define("HAVE_CONFIG_H", None)
        // <openssl/evp.h> resolves to our own header, see shim/openssl/evp.h.
        .include(shim_dir())
        .include(&generated)
        .include(&generated_lib)
        .include(src)
        .include(&lib)
        .include(&zlib.include);
    if is_windows {
        // unshield treats the backslash as a path separator only when WIN32
        // is defined (helper.c). Compilers define _WIN32 by themselves but
        // not WIN32; without it a path like C:\Users\name1\... would be cut
        // at its first digit when unshield derives the cabinet file names.
        build.define("WIN32", None);
        // No file it has open goes to a program that is started meanwhile.
        let header = shim_dir().join("closed_to_children.h");
        let source = shim_dir().join("closed_to_children.c");
        println!("cargo:rerun-if-changed={}", header.display());
        println!("cargo:rerun-if-changed={}", source.display());
        build.flag(if is_msvc { "/FI" } else { "-include" });
        build.flag(&header);
    }
    if is_msvc {
        build.define("_CRT_SECURE_NO_WARNINGS", None);
        // dirent.h and unistd.h replacements shipped with unshield for MSVC.
        build.include(src.join("win32_msvc"));
    }
    for file in [
        "component.c",
        "converter.c",
        "directory.c",
        "file.c",
        "file_group.c",
        "helper.c",
        "libunshield.c",
        "log.c",
        // md5/md5c.c is deliberately not compiled: MD5 comes from Rust.
    ] {
        let path = lib.join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        build.file(path);
    }
    build.compile("unshield");
    if is_windows {
        cc::Build::new()
            .file(shim_dir().join("closed_to_children.c"))
            .compile("closed_to_children");
    }
}

/// The directory with `openssl/evp.h`, our stand-in for the one OpenSSL
/// header unshield includes.
fn shim_dir() -> PathBuf {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("shim");
    println!(
        "cargo:rerun-if-changed={}",
        dir.join("openssl/evp.h").display()
    );
    dir
}

/// Reads the unshield version from its CMakeLists.txt (`PROJECT_VERSION_*`).
fn unshield_version(src: &Path) -> String {
    let cmake = fs::read_to_string(src.join("CMakeLists.txt")).unwrap();
    let part = |name: &str| -> String {
        let key = format!("set(PROJECT_VERSION_{name} ");
        let start = cmake
            .find(&key)
            .unwrap_or_else(|| panic!("unshield CMakeLists.txt has no PROJECT_VERSION_{name}"))
            + key.len();
        cmake[start..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect()
    };
    let version = format!("{}.{}.{}", part("MAJOR"), part("MINOR"), part("PATCH"));
    println!("cargo:unshield_version={version}");
    println!("cargo:rustc-env=DECK16_UNSHIELD_VERSION={version}");
    version
}

/// The values CMake would write into `unshield_config.h`. unshield only reads
/// the header checks below.
///
/// `USE_OUR_OWN_MD5` is deliberately left undefined: unshield then uses the
/// OpenSSL interface, which `shim/openssl/evp.h` maps to MD5 written in Rust.
/// (Defining it as 0 would not do: one place in unshield tests it with
/// `#ifndef` and would then never free the digest context.)
fn unshield_config(version: &str, is_msvc: bool) -> String {
    let mut config = format!(
        "/* Generated by deck16-archive-sys/build.rs. */\n\
         #define PACKAGE_VERSION \"{version}\"\n\
         #define PACKAGE_STRING \"unshield {version}\"\n\
         #define VERSION \"{version}\"\n"
    );
    config.push_str(
        "#define HAVE_INTTYPES_H 1\n\
         #define HAVE_STDBOOL_H 1\n\
         #define HAVE_STDINT_H 1\n\
         #define HAVE_STDLIB_H 1\n\
         #define HAVE_STRING_H 1\n\
         #define HAVE_SYS_STAT_H 1\n\
         #define HAVE_SYS_TYPES_H 1\n\
         #define PACKAGE \"unshield\"\n\
         #define PACKAGE_NAME \"unshield\"\n\
         #define SIZE_FORMAT \"zi\"\n\
         #define __USE_MINGW_ANSI_STDIO 1\n",
    );
    if !is_msvc {
        config.push_str("#define HAVE_UNISTD_H 1\n#define HAVE_STRINGS_H 1\n");
    }
    config
}
