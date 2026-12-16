#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Makes a second Deck16 for the Mac that is as if freshly installed: its own
# name and identifier, and a home of its own, so it sees neither the data of
# the real Deck16 nor the games of the machine, and installs nothing beside
# them. For trying the first start.
#
#   scripts/fresh-test-app.sh <disk image> <name> <home> [<folder for the app>]
#   scripts/fresh-test-app.sh target/dmg/Deck16-0.1.0-macOS.dmg "Deck16 Test 2" ~/Deck16-Test-2
#
# The app goes to the desktop unless told otherwise. The home is made if it
# is not there; an app of the same name is replaced, a home is kept: delete
# it to start afresh.

set -euo pipefail
[ $# -ge 3 ] || { sed -n '3,15p' "$0" >&2; exit 2; }
image="$1"; name="$2"; home="$3"; where="${4:-$HOME/Desktop}"
case "$home" in /*) ;; *) echo "the home must be a whole path" >&2; exit 2 ;; esac
[ "$name" != "Deck16" ] || { echo "the name must differ from Deck16" >&2; exit 2; }

work="$(mktemp -d)"
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
trap 'hdiutil detach -quiet "$work/image" 2>/dev/null || true; "$lsregister" -u "$work/image/Deck16.app" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT
mkdir "$work/image"
# Without a window of the Finder, and not on the desktop.
hdiutil attach -quiet -nobrowse -noautoopen -readonly -mountpoint "$work/image" "$image"
app="$where/$name.app"
rm -rf "$app"
ditto "$work/image/Deck16.app" "$app"

plist="$app/Contents/Info.plist"
set_text() { /usr/libexec/PlistBuddy -c "Set :$1 $2" "$plist" 2>/dev/null || /usr/libexec/PlistBuddy -c "Add :$1 string $2" "$plist"; }
# Letters and digits only in the identifier.
tail="$(printf '%s' "$name" | tr -cd '[:alnum:]')"
set_text CFBundleIdentifier "io.github.playdeck16.$tail"
set_text CFBundleName "$name"
set_text CFBundleDisplayName "$name"
/usr/libexec/PlistBuddy -c "Delete :LSEnvironment" "$plist" 2>/dev/null || true
/usr/libexec/PlistBuddy -c "Add :LSEnvironment dict" "$plist"
/usr/libexec/PlistBuddy -c "Add :LSEnvironment:HOME string $home" "$plist"
/usr/libexec/PlistBuddy -c "Add :LSEnvironment:DECK16_ONLY_HOME string 1" "$plist"
mkdir -p "$home"

# The seal covers what was changed.
codesign --force --sign - --options runtime "$app"
codesign --verify --deep --strict "$app"
echo "$app"
echo "its home: $home"
