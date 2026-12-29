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
# With DECK16_TEST=3 before it, the app says that this is the third build of
# its version to be tried.
#
# The second form puts the pictures from assets/app-art into the installer.
# Those belong to others: such an installer is for private use only, and its
# name says so.

set -euo pipefail
cd "$(dirname "$0")/.."

target="x86_64-pc-windows-gnu"
mkdir -p target/windows

# Relative to crates/app. The files end up beside deck16.exe.
resources='"../../target/windows/helpers/":""'
suffix=""
case "${1:-}" in
    "") ;;
    --with-local-art)
        resources="$resources,\"../../assets/app-art/\":\"art/\""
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

# What the games need of ours beside them, see crates/core/src/wine.rs: the
# library for the recordings and the servers of UT4, the program that lets a
# controller into its menus, the library that lays Unreal II over the screen,
# and the program that locks the key of UT3.
helpers="target/windows/helpers"
rm -rf "$helpers"
mkdir -p "$helpers"
strict=(-Os -s -Wall -Wextra -Werror -Wl,--no-insert-timestamp)
x86_64-w64-mingw32-gcc "${strict[@]}" -shared -DDECK16_ON_WINDOWS -o "$helpers/near.dll" \
    packaging/wine/near.c packaging/wine/near-windows.def
x86_64-w64-mingw32-gcc "${strict[@]}" -mwindows -o "$helpers/hand.exe" packaging/wine/hand.c \
    -lxinput1_4 -lwinmm
i686-w64-mingw32-gcc "${strict[@]}" -static-libgcc -shared -o "$helpers/cover.dll" \
    packaging/wine/cover.c packaging/wine/cover.def -lgdi32
i686-w64-mingw32-gcc "${strict[@]}" -o "$helpers/key.exe" packaging/wine/key.c -lcrypt32 -liphlpapi

# How the installer looks, see packaging/windows/look.c. NSIS is a program of
# 32 bits, and so are its plug-ins. The logo comes from the outlines of the app.
plugins="target/windows/plugins"
mkdir -p "$plugins"
sed -n 's/^ *"\([a-z]*\)" *: *"\(.*\)",\{0,1\}$/#define LOGO_\1 "\2"/p' ui/src/design/logo-paths.json >"$plugins/logo.h"
i686-w64-mingw32-gcc "${strict[@]}" -Wno-unused-parameter -static -shared -I"$plugins" -o "$plugins/look.dll" \
    packaging/windows/look.c packaging/windows/look.def -lgdiplus -lcomctl32 -lgdi32 -ldwmapi -luxtheme

# What the program says of its own code names the folders it was built from,
# and with them whoever built it. It is told other names for them.
fold="${CARGO_HOME:-$HOME/.cargo}"
sep="$(printf '\037')"
# The C parts write their own path into what they say when they fail.
export CFLAGS_x86_64_pc_windows_gnu="${CFLAGS_x86_64_pc_windows_gnu:-} -ffile-prefix-map=$PWD=/deck16 -ffile-prefix-map=$HOME=/home"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$fold=/cargo$sep--remap-path-prefix=$PWD=/deck16$sep--remap-path-prefix=$HOME=/home"
(cd crates/app && ../../ui/node_modules/.bin/tauri build --target "$target" --bundles nsis \
    --config "{\"bundle\":{\"resources\":{$resources}}}" -- --locked)
unset CARGO_ENCODED_RUSTFLAGS
# Nothing that goes into the installer names the home of whoever built it.
if LC_ALL=C grep -r -a -l -F "$HOME/" "target/$target/release/deck16.exe" "$helpers" >&2; then
    echo "these files name the home folder of whoever built them" >&2
    exit 1
fi

version="$(sed -n 's/^  "version": "\(.*\)",$/\1/p' ui/package.json)"
name="target/windows/Deck16-$version-Windows-x64-Setup$suffix.exe"
cp "target/$target/release/bundle/nsis/Deck16_${version}_x64-setup.exe" "$name"
echo "$name"
