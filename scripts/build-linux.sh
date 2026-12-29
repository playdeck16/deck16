#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Builds the packages for Linux on x86_64 Linux, or on another Linux with a
# cross compiler set up:
#   target/linux/deck16-<version>-1-x86_64.pkg.tar.zst   Arch, CachyOS, SteamOS
#   target/linux/deck16_<version>_amd64.deb              Debian, Ubuntu, Mint
#
# Needs Rust, a C and C++ compiler, mingw-w64 for what goes beside games for
# Windows, cmake, bsdtar, zstd and the development
# files of WebKitGTK 4.1. The page has to be there already, in ui/dist: on a
# machine with Node.js, `npm run build` in ui makes it.
#
#   scripts/build-linux.sh
#   scripts/build-linux.sh --with-local-art
#
# With DECK16_TEST=3 before it, the app says that this is the third build of
# its version to be tried.
#
# The second form puts the pictures from assets/app-art into the packages.
# Those belong to others: such a package is for private use only, and its
# name says so.

set -euo pipefail
cd "$(dirname "$0")/.."

art=""
suffix=""
case "${1:-}" in
    "") ;;
    --with-local-art) art="assets/app-art"; suffix="-PRIVATE" ;;
    *) echo "usage: scripts/build-linux.sh [--with-local-art]" >&2; exit 2 ;;
esac
[ -f ui/dist/index.html ] || { echo "ui/dist is missing: run npm run build in ui" >&2; exit 1; }
if [ -n "$(find ui/src ui/index.html ui/public -newer ui/dist/index.html -type f 2>/dev/null | head -1)" ]; then
    echo "ui/dist is older than what it is made from: run npm run build in ui" >&2
    exit 1
fi

target="x86_64-unknown-linux-gnu"
version="$(sed -n 's/^  "version": "\(.*\)",$/\1/p' ui/package.json)"
out="target/linux"
root="$out/root"
rm -rf "$out"
mkdir -p "$root"

# What the program says of its own code names the folders it was built from,
# and with them whoever built it. It is told other names for them.
fold="${CARGO_HOME:-$HOME/.cargo}"
built="${CARGO_TARGET_DIR:-$PWD/target}"
extra="${CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS:-}"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="$extra --remap-path-prefix=$fold=/cargo --remap-path-prefix=$built=/target --remap-path-prefix=$PWD=/deck16 --remap-path-prefix=$HOME=/home"
map="-ffile-prefix-map=$built=/target -ffile-prefix-map=$PWD=/deck16 -ffile-prefix-map=$HOME=/home"
export CFLAGS_x86_64_unknown_linux_gnu="${CFLAGS_x86_64_unknown_linux_gnu:-} $map"
export CXXFLAGS_x86_64_unknown_linux_gnu="${CXXFLAGS_x86_64_unknown_linux_gnu:-} $map"
cargo build --release --locked --target "$target" -p deck16-app --features tauri/custom-protocol

install -Dm755 "$built/$target/release/deck16" "$root/usr/bin/deck16"

# What the games for Windows need of ours beside them, see
# crates/core/src/wine.rs: the library for the recordings and the servers of
# UT4, the program that lets a controller into its menus, and the one that
# locks the key of UT3.
helpers="$root/usr/lib/Deck16"
mkdir -p "$helpers"
strict=(-Os -s -Wall -Wextra -Werror -Wl,--no-insert-timestamp)
x86_64-w64-mingw32-gcc "${strict[@]}" -shared -DDECK16_ON_WINDOWS -o "$helpers/near.dll" \
    packaging/wine/near.c packaging/wine/near-windows.def
x86_64-w64-mingw32-gcc "${strict[@]}" -mwindows -o "$helpers/hand.exe" packaging/wine/hand.c \
    -lxinput1_4 -lwinmm
i686-w64-mingw32-gcc "${strict[@]}" -o "$helpers/key.exe" packaging/wine/key.c -lcrypt32 -liphlpapi
# What lets Unreal read the commands it is started with.
"${CC_x86_64_unknown_linux_gnu:-cc}" -Os -s -Wall -Wextra -Werror -fPIC -shared -fvisibility=hidden \
    -o "$helpers/line.so" packaging/linux/line.c -ldl
# What a controller needs in Unreal Tournament and Unreal Tournament 2004.
"${CC_x86_64_unknown_linux_gnu:-cc}" -Os -s -Wall -Wextra -Werror -fPIC -shared -fvisibility=hidden \
    -o "$helpers/pads.so" packaging/linux/pads.c -ldl -lm
# What counts the pictures of those two for a measurement.
"${CC_x86_64_unknown_linux_gnu:-cc}" -Os -s -Wall -Wextra -Werror -fPIC -shared -fvisibility=hidden \
    -o "$helpers/meter.so" packaging/linux/meter.c -ldl
if LC_ALL=C grep -a -q -F "$HOME/" "$root/usr/bin/deck16"; then
    echo "the program names the home folder of whoever built it" >&2
    exit 1
fi
install -Dm644 packaging/linux/io.github.playdeck16.Deck16.desktop -t "$root/usr/share/applications"
# OldUnreal's programs bring no picture of their own for the list of windows.
while IFS='|' read -r window name; do
  printf '%s\n' '[Desktop Entry]' 'Type=Application' "Name=$name" 'Exec=deck16' \
    'Icon=io.github.playdeck16.Deck16' 'NoDisplay=true' "StartupWMClass=$window" \
    > "$root/usr/share/applications/$window.desktop"
done <<'END'
unreal-bin-amd64|Unreal Gold
ut-bin-amd64|Unreal Tournament
UT2004|Unreal Tournament 2004
END
for size in 32x32 128x128 128x128@2x; do
    folder="${size/128x128@2x/256x256}"
    install -Dm644 "crates/app/icons/$size.png" "$root/usr/share/icons/hicolor/$folder/apps/io.github.playdeck16.Deck16.png"
done
install -Dm644 LICENSE "$root/usr/share/licenses/deck16/LICENSE"
install -Dm644 licenses/THIRD-PARTY.txt "$root/usr/share/licenses/deck16/THIRD-PARTY.txt"
if [ -n "$art" ]; then
    # Where the app looks for what came with it.
    mkdir -p "$root/usr/lib/Deck16/art"
    cp -rL "$art/." "$root/usr/lib/Deck16/art/"
    find "$root/usr/lib/Deck16" -name '.*' -type f -delete
fi
find "$root" -type d -exec chmod 755 {} +
find "$root" -type f ! -path "*/usr/bin/*" -exec chmod 644 {} +
size="$(du -sb "$root" | cut -f1)"
date="${SOURCE_DATE_EPOCH:-$(date +%s)}"

# Arch and what is made from it. The last four are for OldUnreal's programs,
# which take them from the system.
cat >"$root/.PKGINFO" <<END
pkgname = deck16
pkgbase = deck16
pkgver = $version-1
pkgdesc = An unofficial launcher for the classic Unreal games
builddate = $date
packager = The Deck16 Authors
size = $size
arch = x86_64
license = GPL-3.0-only
depend = webkit2gtk-4.1
depend = gtk3
depend = glibc
depend = procps-ng
depend = vulkan-icd-loader
depend = gst-plugins-good
depend = sdl2
depend = openal
depend = libglvnd
depend = libx11
optdepend = fuse2: emulators for the console games
END
arch="$out/deck16-$version-1-x86_64$suffix.pkg.tar.zst"
(cd "$root" && bsdtar --uid 0 --gid 0 --uname root --gname root -cf - .PKGINFO usr) | zstd -q -15 -T0 -o "$arch"
rm "$root/.PKGINFO"

# Debian and what is made from it.
control="$out/control"
mkdir -p "$control"
cat >"$control/control" <<END
Package: deck16
Version: $version
Architecture: amd64
Maintainer: The Deck16 Authors <noreply@example.invalid>
Installed-Size: $((size / 1024))
Depends: libwebkit2gtk-4.1-0, libgtk-3-0t64 | libgtk-3-0, procps, libvulkan1, gstreamer1.0-plugins-good, libsdl2-2.0-0, libopenal1, libgl1, libx11-6
Section: games
Priority: optional
Description: An unofficial launcher for the classic Unreal games
END
bsdtar --uid 0 --gid 0 --uname root --gname root -czf "$out/control.tar.gz" -C "$control" ./control
bsdtar --uid 0 --gid 0 --uname root --gname root -cJf "$out/data.tar.xz" -C "$root" ./usr
printf '2.0\n' >"$out/debian-binary"
deb="$out/deck16_${version}_amd64$suffix.deb"
(cd "$out" && ar rc "$(basename "$deb")" debian-binary control.tar.gz data.tar.xz && rm debian-binary control.tar.gz data.tar.xz)
rm -r "$control" "$root"
sha256sum "$arch" "$deb"
