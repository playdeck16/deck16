#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Builds the installer for Windows on a Mac or on Linux:
# target/windows/Deck16-<version>-Windows-x64-Setup.exe
#
# Needs the Rust target x86_64-pc-windows-gnu and the programs mingw-w64,
# makensis, nasm, cmake and osslsigncode. The installer is not signed, so
# Windows warns before it runs.
#
#   scripts/build-windows.sh

set -euo pipefail
cd "$(dirname "$0")/.."

target="x86_64-pc-windows-gnu"
mkdir -p target/windows

# makensis crashes on macOS without a locale.
export LANG="${LANG:-en_US.UTF-8}" LC_ALL=en_US.UTF-8

# Microsoft's runtime for the games, see crates/app/windows/hooks.nsh. The
# address always has the newest one, so there is no fixed checksum. It is
# trusted because it comes from Microsoft's server over HTTPS; the look at
# the signature finds damaged and wrong files.
runtime="target/windows/vc_redist.x64.exe"
if [ ! -f "$runtime" ]; then
    curl -sSfL -o "$runtime.part" https://aka.ms/vs/17/release/vc_redist.x64.exe
    report="$(osslsigncode verify "$runtime.part" 2>&1 || true)"
    if ! grep -q "Calculated message digest" <<<"$report" \
        || grep -q "MISMATCH" <<<"$report" \
        || ! grep -q "Subject: .*O=Microsoft Corporation" <<<"$report"; then
        echo "the Visual C++ runtime is not signed by Microsoft" >&2
        exit 1
    fi
    mv "$runtime.part" "$runtime"
fi

(cd crates/app && ../../ui/node_modules/.bin/tauri build --target "$target" --bundles nsis -- --locked)

version="$(sed -n 's/^  "version": "\(.*\)",$/\1/p' ui/package.json)"
name="target/windows/Deck16-$version-Windows-x64-Setup.exe"
cp "target/$target/release/bundle/nsis/Deck16_${version}_x64-setup.exe" "$name"
echo "$name"
