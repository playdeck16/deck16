#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Builds the macOS app for Apple and Intel processors and packs it into a
# disk image: target/dmg/Deck16-<version>-macOS.dmg. The app is signed ad
# hoc, so macOS asks once before it opens it.
#
#   scripts/build-dmg.sh
#
# The pictures and the index of mods lie in assets/app-art, which is not
# part of the repository. All of it goes into the app, so that it looks the
# same on every Mac and loads none of it later; without the folder the app
# is built without pictures.

set -euo pipefail
cd "$(dirname "$0")/.."

art="assets/app-art"
case "${1:-}" in
    "") ;;
    # Once the only form with all the pictures. Every image has them now.
    --with-local-art) echo "--with-local-art is no longer needed: every image brings all pictures" >&2 ;;
    *) echo "usage: scripts/build-dmg.sh" >&2; exit 2 ;;
esac

# The oldest macOS the app runs on, also for the C libraries inside.
export MACOSX_DEPLOYMENT_TARGET=13.0
target="universal-apple-darwin"
# What the program says of its own code names the folders it was built from,
# and with them whoever built it. It is told other names for them.
fold="${CARGO_HOME:-$HOME/.cargo}"
sep="$(printf '\037')"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$fold=/cargo$sep--remap-path-prefix=$PWD=/deck16$sep--remap-path-prefix=$HOME=/home"
(cd crates/app && ../../ui/node_modules/.bin/tauri build --target "$target" --bundles app -- --locked)
unset CARGO_ENCODED_RUSTFLAGS

version="$(sed -n 's/^  "version": "\(.*\)",$/\1/p' ui/package.json)"
built="target/$target/release/bundle/macos/Deck16.app"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/image"
ditto "$built" "$work/image/Deck16.app"
# The app in the build folder has the same name and identifier as the one in
# the user's Applications, and no pictures. macOS knows every app it has
# seen and opened this one now and then in place of the real one. So it
# goes, and macOS is told to forget it.
rm -rf "$built"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister \
    -u "$PWD/$built" >/dev/null 2>&1 || true
name="Deck16-$version-macOS"
if [ -d "$art" ]; then
    ditto "$art" "$work/image/Deck16.app/Contents/Resources/art"
else
    echo "no $art: building without pictures and without the index of mods" >&2
fi
find "$work/image/Deck16.app" -name .DS_Store -delete
# No file of the app names the home of whoever built it.
if LC_ALL=C grep -r -a -l -F "$HOME/" "$work/image/Deck16.app" >&2; then
    echo "these files of the app name the home folder of this Mac" >&2
    exit 1
fi
# A picture that once came from the web still carries the mark macOS gave it
# then. Nothing in the app shall carry one into a user's Mac.
xattr -cr "$work/image/Deck16.app"
# The helper that lays a game of Windows on the right screen. Without the
# compiler for it (brew install mingw-w64) the app does without.
if command -v x86_64-w64-mingw32-gcc >/dev/null; then
    x86_64-w64-mingw32-gcc -Os -s -Wall -Wextra -Werror -Wl,--no-insert-timestamp \
        -o "$work/image/Deck16.app/Contents/Resources/place.exe" packaging/wine/place.c
    # The one that lets a controller into the menus of UT4.
    x86_64-w64-mingw32-gcc -Os -s -Wall -Wextra -Werror -mwindows -Wl,--no-insert-timestamp \
        -o "$work/image/Deck16.app/Contents/Resources/hand.exe" packaging/wine/hand.c \
        -lxinput1_3 -lwinmm
    # And the library that keeps the walls of UT4 from turning into grain.
    x86_64-w64-mingw32-gcc -Os -s -Wall -Wextra -Werror -Wl,--no-insert-timestamp -shared \
        -o "$work/image/Deck16.app/Contents/Resources/near.dll" \
        packaging/wine/near.c packaging/wine/near.def -lole32
    # The one that locks the key of UT3 the way the game does. It comes with
    # the same compiler, but for 32-bit programs.
    i686-w64-mingw32-gcc -Os -s -Wall -Wextra -Werror -Wl,--no-insert-timestamp \
        -o "$work/image/Deck16.app/Contents/Resources/key.exe" packaging/wine/key.c \
        -lcrypt32 -liphlpapi
else
    echo "no x86_64-w64-mingw32-gcc: building without what is in packaging/wine" >&2
fi
# The library that shows the controllers to games that look only once.
clang -dynamiclib -fobjc-arc -Os -Wall -Wextra -Werror -arch arm64 -arch x86_64 \
    -mmacosx-version-min=13.0 -framework AppKit -framework GameController \
    -Wl,-U,_SDL_JoystickGetAxis -Wl,-U,_SDL_GetJoystickAxis \
    -Wl,-U,_SDL_JoystickGetButton -Wl,-U,_SDL_GetJoystickButton \
    -Wl,-U,_SDL_CreateWindow -Wl,-U,_SDL_SetWindowFullscreen \
    -Wl,-U,_SDL_GetDisplayDPI \
    -install_name @rpath/pads.dylib \
    -o "$work/image/Deck16.app/Contents/Resources/pads.dylib" packaging/mac/pads.m
codesign --force --sign - "$work/image/Deck16.app/Contents/Resources/pads.dylib"
# The one that counts the pictures of a game.
clang -dynamiclib -fobjc-arc -Os -Wall -Wextra -Werror -arch arm64 -arch x86_64 \
    -mmacosx-version-min=13.0 -framework Foundation -Wl,-U,_SDL_GL_SwapWindow \
    -install_name @rpath/meter.dylib \
    -o "$work/image/Deck16.app/Contents/Resources/meter.dylib" packaging/mac/meter.m
codesign --force --sign - "$work/image/Deck16.app/Contents/Resources/meter.dylib"
# The one that lets Flycast take the mouse with a click.
clang -dynamiclib -fobjc-arc -Os -Wall -Wextra -Werror -arch arm64 -arch x86_64 \
    -mmacosx-version-min=13.0 -framework AppKit \
    -install_name @rpath/catch.dylib \
    -o "$work/image/Deck16.app/Contents/Resources/catch.dylib" packaging/mac/catch.m
codesign --force --sign - "$work/image/Deck16.app/Contents/Resources/catch.dylib"
# The one that lets RPCS3 put the pointer back into the middle.
clang -dynamiclib -Os -Wall -Wextra -Werror -arch arm64 -arch x86_64 \
    -mmacosx-version-min=13.0 -framework CoreGraphics \
    -install_name @rpath/centre.dylib \
    -o "$work/image/Deck16.app/Contents/Resources/centre.dylib" packaging/mac/centre.m
codesign --force --sign - "$work/image/Deck16.app/Contents/Resources/centre.dylib"
# The one that keeps the pointer in a game that runs with Wine.
clang -dynamiclib -fobjc-arc -Os -Wall -Wextra -Werror -arch arm64 -arch x86_64 \
    -mmacosx-version-min=13.0 -framework AppKit \
    -install_name @rpath/hold.dylib \
    -o "$work/image/Deck16.app/Contents/Resources/hold.dylib" packaging/mac/hold.m
codesign --force --sign - "$work/image/Deck16.app/Contents/Resources/hold.dylib"
# Seals everything, the pictures included.
codesign --force --sign - --options runtime --entitlements crates/app/entitlements.plist \
    "$work/image/Deck16.app"
codesign --verify --deep --strict "$work/image/Deck16.app"

# The window in the look of Deck16. dmgbuild writes what the Finder would
# write, without the Finder; it is kept beside the other build output.
tools="target/dmg-tools"
if [ ! -x "$tools/bin/dmgbuild" ]; then
    python3 -m venv "$tools"
    "$tools/bin/pip" install --quiet --disable-pip-version-check dmgbuild==2.0.0
fi
picture="packaging/dmg/background${art:+-private}"
tiffutil -cathidpicheck "$picture.png" "$picture@2x.png" \
    -out "$work/background.tiff" 2>/dev/null

mkdir -p target/dmg
rm -f "target/dmg/$name.dmg"
"$tools/bin/dmgbuild" -s packaging/dmg/settings.py -D app="$work/image/Deck16.app" \
    -D background="$work/background.tiff" "Deck16" "target/dmg/$name.dmg" >/dev/null
hdiutil verify -quiet "target/dmg/$name.dmg"
echo "target/dmg/$name.dmg"
