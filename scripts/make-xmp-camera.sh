#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Makes the package that keeps the camera of Unreal II XMP on the player of a
# recording, crates/core/src/xmp_camera/Deck16Demo.u, of the source beside it,
# Follow.uc. The compiler is the one XMP comes with, UCC.exe, run without a
# window in the Wine Deck16 plays the game with. It needs the game installed
# by Deck16 on this Mac, and no game running.
#
#   scripts/make-xmp-camera.sh
#
# What it lays into the folder of the game it takes away again: the source,
# the settings for the compiler, the package and the log of the compiler. A
# test of the core tells when the package is not made of the source.

set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
source="$here/crates/core/src/xmp_camera"
windows="$HOME/Library/Application Support/Deck16/windows"
prefix="$windows/unreal2"
wine="$(ls -d "$windows"/wine-mach9-*/wine 2>/dev/null | sort | tail -1)"
xmp="$prefix/drive_c/GOG Games/Unreal 2 - The Awakening/multiplayer"
[ -n "$wine" ] && [ -x "$wine/bin/wine" ] || { echo "the Wine of Deck16 is not there" >&2; exit 1; }
[ -f "$xmp/System/UCC.exe" ] || { echo "XMP is not installed by Deck16" >&2; exit 1; }
if pgrep -f "bin/wine .*\.exe|wineserver" >/dev/null; then
  echo "a game runs in Wine: not now" >&2; exit 1
fi
package="$xmp/Deck16Demo"; system="$xmp/System"
[ ! -e "$package" ] || { echo "$package is there already" >&2; exit 1; }
# The package Deck16 laid beside the game to show a recording: the compiler
# would take it for made and compile nothing. It waits aside and goes back.
laid=""
clean() {
  rm -rf "${package:?}"
  rm -f "${system:?}/deck16-make.ini" "${system:?}/Mydeck16-make.ini" \
    "${system:?}/Deck16Demo.u" "${system:?}/UCC.log" "${system:?}/ucc.log"
  if [ -n "$laid" ]; then mv "$laid" "${system:?}/Deck16Demo.u"; fi
}
trap clean EXIT
if [ -f "$system/Deck16Demo.u" ]; then
  laid="$(mktemp)"
  mv "$system/Deck16Demo.u" "$laid"
fi
mkdir -p "$package/Classes"
cp "$source/Follow.uc" "$package/Classes/Follow.uc"
# The settings of the game, with the packages to compile cut down to what the
# plug-in is made of. It may be bound to these two and no other, see
# Follow.uc; compiled against no other, it cannot be.
python3 - "$system/U2XMP.ini" "$system/deck16-make.ini" <<'PY'
import sys
lines = open(sys.argv[1], "rb").read().decode("latin-1").split("\r\n")
out, done = [], False
for line in lines:
    if line.startswith("EditPackages="):
        if not done:
            out += ["EditPackages=Core", "EditPackages=Engine", "EditPackages=Deck16Demo"]
            done = True
        continue
    out.append(line)
if not done:
    sys.exit("the settings of XMP name no packages to compile")
open(sys.argv[2], "wb").write("\r\n".join(out).encode("latin-1"))
PY
log="$(mktemp)"
( cd "$system" && env -i PATH=/usr/bin:/bin WINEPREFIX="$prefix" HOME="$prefix/home" \
    CFFIXED_USER_HOME="$prefix/home" WINEDEBUG=-all LANG=en_US.UTF-8 \
    WINEDLLOVERRIDES="winemenubuilder.exe,mscoree,mshtml=" \
    DYLD_FALLBACK_LIBRARY_PATH="$wine/lib:/usr/lib" \
    "$wine/bin/wine" UCC.exe make -ini=deck16-make.ini ) > "$log" 2>&1 || true
grep -a -E "^(Parsing|Compiling|Success|Failure|.*Error)" "$log" || true
grep -a -q "^Compiling Follow" "$log" || { echo "the compiler compiled nothing, see $log" >&2; exit 1; }
grep -a -q "^Success - 0 error(s), 0 warning(s)" "$log" || { echo "the compiler did not succeed, see $log" >&2; exit 1; }
[ -f "$system/Deck16Demo.u" ] || { echo "no package was made" >&2; exit 1; }
cp "$system/Deck16Demo.u" "$source/Deck16Demo.u"
rm -f "$log"
echo "made $(wc -c < "$source/Deck16Demo.u" | tr -d ' ') bytes: crates/core/src/xmp_camera/Deck16Demo.u"
