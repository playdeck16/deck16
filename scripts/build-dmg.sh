#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Builds the macOS app for Apple and Intel processors and packs it into a
# disk image: target/dmg/Deck16-<version>-macOS.dmg. The app is signed ad
# hoc, so macOS asks once before it opens it.
#
#   scripts/build-dmg.sh
#   scripts/build-dmg.sh --with-local-art
#
# The second form puts the pictures from assets/app-art into the app. Those
# belong to others and are not free to pass on: such an image is for the
# maintainer's own Mac only, and its name says so.

set -euo pipefail
cd "$(dirname "$0")/.."

art=""
case "${1:-}" in
    "") ;;
    --with-local-art) art="assets/app-art" ;;
    *) echo "usage: scripts/build-dmg.sh [--with-local-art]" >&2; exit 2 ;;
esac

# The oldest macOS the app runs on, also for the C libraries inside.
export MACOSX_DEPLOYMENT_TARGET=13.0
target="universal-apple-darwin"
(cd crates/app && ../../ui/node_modules/.bin/tauri build --target "$target" --bundles app -- --locked)

version="$(sed -n 's/^  "version": "\(.*\)",$/\1/p' ui/package.json)"
built="target/$target/release/bundle/macos/Deck16.app"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/image"
ditto "$built" "$work/image/Deck16.app"
name="Deck16-$version-macOS"
if [ -n "$art" ]; then
    ditto "$art" "$work/image/Deck16.app/Contents/Resources/art"
    find "$work/image/Deck16.app" -name .DS_Store -delete
    name="$name-PRIVATE"
fi
# Seals everything, the pictures included.
codesign --force --sign - --options runtime "$work/image/Deck16.app"
codesign --verify --deep --strict "$work/image/Deck16.app"
ln -s /Applications "$work/image/Applications"

mkdir -p target/dmg
rm -f "target/dmg/$name.dmg"
hdiutil create -quiet -volname "Deck16" -srcfolder "$work/image" -fs HFS+ \
    -format ULMO -imagekey zlib-level=9 "target/dmg/$name.dmg"
hdiutil verify -quiet "target/dmg/$name.dmg"
echo "target/dmg/$name.dmg"
