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
#   scripts/build-windows.sh --with-local-art
#
# The second form puts the pictures from assets/app-art into the installer.
# Those belong to others: such an installer is for private use only, and its
# name says so.

set -euo pipefail
cd "$(dirname "$0")/.."

target="x86_64-pc-windows-gnu"
mkdir -p target/windows

art=()
suffix=""
case "${1:-}" in
    "") ;;
    --with-local-art)
        # Relative to crates/app. The files end up beside deck16.exe.
        art=(--config '{"bundle":{"resources":{"../../assets/app-art/":"art/"}}}')
        suffix="-PRIVATE"
        ;;
    *) echo "usage: scripts/build-windows.sh [--with-local-art]" >&2; exit 2 ;;
esac

# makensis crashes on macOS without a locale.
export LANG="${LANG:-en_US.UTF-8}" LC_ALL=en_US.UTF-8

# Microsoft's runtime for the games, see crates/app/windows/hooks.nsh. The
# short address leads to the newest one. The installer gets the address behind
# it, which always has the same file, and the checksum of that file. The look
# at the signature finds damaged and wrong files.
runtime="target/windows/vc_redist.x64.exe"
address="$(curl -sSfIL -o /dev/null -w '%{url_effective}' https://aka.ms/vs/17/release/vc_redist.x64.exe)"
case "$address" in
    https://download.visualstudio.microsoft.com/*) ;;
    *) echo "unexpected address of the Visual C++ runtime: $address" >&2; exit 1 ;;
esac
curl -sSfL -o "$runtime" "$address"
report="$(osslsigncode verify "$runtime" 2>&1 || true)"
if ! grep -q "Calculated message digest" <<<"$report" \
    || grep -q "MISMATCH" <<<"$report" \
    || ! grep -q "Subject: .*O=Microsoft Corporation" <<<"$report"; then
    echo "the Visual C++ runtime is not signed by Microsoft" >&2
    exit 1
fi
cat >target/windows/runtime.nsh <<END
!define DECK16_RUNTIME_URL "$address"
!define DECK16_RUNTIME_SHA256 "$(openssl dgst -sha256 -r "$runtime" | cut -d' ' -f1)"
END

(cd crates/app && ../../ui/node_modules/.bin/tauri build --target "$target" --bundles nsis ${art[@]+"${art[@]}"} -- --locked)

version="$(sed -n 's/^  "version": "\(.*\)",$/\1/p' ui/package.json)"
name="target/windows/Deck16-$version-Windows-x64-Setup$suffix.exe"
cp "target/$target/release/bundle/nsis/Deck16_${version}_x64-setup.exe" "$name"
echo "$name"
