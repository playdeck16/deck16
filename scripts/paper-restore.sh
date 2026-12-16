#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Turns a printed key backup (made by scripts/paper-backup.sh) back into a
# file, and says whether it is the same as another copy. It needs no
# passphrase and never sees a key: everything it handles is encrypted.
#
#   scripts/paper-restore.sh --photo <picture of the page> <new file> [<file to compare with>]
#   scripts/paper-restore.sh --typed <typed text file>     <new file> [<file to compare with>]
#
# --photo reads the QR code from a photo or scan (JPEG, HEIC, PNG ...). The
#         result is the backup file byte for byte.
# --typed takes the text typed off the page, one printed line per line,
#         without line numbers and check codes. White space is removed. It
#         prints a check code per line, to compare with the page.
#
# Use it right after printing, to prove that the paper can be read:
#
#   scripts/paper-restore.sh --photo photo.jpg /tmp/check.backup /Volumes/STICK/Deck16-Keys/deck16-key-b.backup
#
# macOS only (the QR code is read by the system's CoreImage and Vision).
# Exit status: 0 when the file was written (and equals the other copy, if
# one was given), 1 otherwise.

set -eu

usage() {
    echo "usage: $0 --photo <picture> <new file> [<file to compare with>]" >&2
    echo "       $0 --typed <text file> <new file> [<file to compare with>]" >&2
    exit 2
}
[ "$#" -ge 3 ] || usage
mode="$1"
input="$2"
output="$3"
other="${4:-}"

[ -f "$input" ] || { echo "error: $input does not exist" >&2; exit 1; }
if [ -e "$output" ]; then
    echo "error: $output already exists; choose another file name" >&2
    exit 1
fi
if [ -n "$other" ] && [ ! -f "$other" ]; then
    echo "error: $other does not exist" >&2
    exit 1
fi

# The text of a backup without any white space. The format has none inside
# its values, so two files with the same compact text are the same backup.
compact_of() { tr -d ' \t\r\n' < "$1"; }
sum_of_compact() { compact_of "$1" | shasum -a 256 | cut -d' ' -f1; }

# Fails unless the text is a backup: JSON with the format name.
# shellcheck disable=SC2016
check_script='
ObjC.import("Foundation");
function run(argv) {
  const text = $.NSString.stringWithContentsOfFileEncodingError(argv[0], $.NSUTF8StringEncoding, null);
  if (text.isNil()) { throw new Error("cannot read the result"); }
  const parsed = JSON.parse(text.js);
  if (parsed.format !== "deck16-key-backup-v1") { throw new Error("not a Deck16 key backup"); }
  for (const part of ["kdf", "cipher", "ciphertext"]) {
    if (!(part in parsed)) { throw new Error("the part \"" + part + "\" is missing"); }
  }
  return "ok";
}'

case "$mode" in
--photo)
    # Writes the content of the one QR code in the picture to the new file.
    # CoreImage first; Vision copes better with photos taken at an angle.
    # shellcheck disable=SC2016
    photo_script='
ObjC.import("Foundation");
ObjC.import("CoreImage");
ObjC.import("Vision");
function withCoreImage(url) {
  const picture = $.CIImage.imageWithContentsOfURL(url);
  if (picture.isNil()) { throw new Error("the picture cannot be opened"); }
  const options = $.NSDictionary.dictionaryWithObjectForKey("CIDetectorAccuracyHigh", "CIDetectorAccuracy");
  const detector = $.CIDetector.detectorOfTypeContextOptions("CIDetectorTypeQRCode", $(), options);
  const found = detector.featuresInImage(picture);
  const texts = [];
  for (let i = 0; i < Number(found.count); i++) { texts.push(found.objectAtIndex(i).messageString.js); }
  return texts;
}
function withVision(url) {
  const request = $.VNDetectBarcodesRequest.alloc.init;
  const handler = $.VNImageRequestHandler.alloc.initWithURLOptions(url, $.NSDictionary.dictionary);
  if (!handler.performRequestsError($.NSArray.arrayWithObject(request), null)) { return []; }
  const results = request.results;
  const texts = [];
  if (results.isNil()) { return texts; }
  for (let i = 0; i < Number(results.count); i++) {
    const value = results.objectAtIndex(i).payloadStringValue;
    if (!value.isNil()) { texts.push(value.js); }
  }
  return texts;
}
function run(argv) {
  const url = $.NSURL.fileURLWithPath(argv[0]);
  let texts = withCoreImage(url).filter(t => t.includes("deck16-key-backup-v1"));
  if (texts.length === 0) { texts = withVision(url).filter(t => t.includes("deck16-key-backup-v1")); }
  const distinct = Array.from(new Set(texts));
  if (distinct.length === 0) {
    throw new Error("no QR code of a Deck16 key backup found in the picture. Take the photo straight from above, in good light, with the whole code sharp and filling most of the picture");
  }
  if (distinct.length > 1) { throw new Error("more than one key backup in the picture; photograph one page at a time"); }
  const text = $.NSString.stringWithString(distinct[0]);
  if (!text.writeToFileAtomicallyEncodingError(argv[1], false, $.NSUTF8StringEncoding, null)) {
    throw new Error("cannot write " + argv[1]);
  }
  return "ok";
}'
    osascript -l JavaScript -e "$photo_script" "$input" "$output" > /dev/null
    ;;
--typed)
    if ! compact_of "$input" | grep -q .; then
        echo "error: $input is empty" >&2
        exit 1
    fi
    echo "Check codes of the lines as typed (compare with the page):"
    number=1
    while IFS= read -r line || [ -n "$line" ]; do
        stripped="$(printf '%s' "$line" | tr -d ' \t\r')"
        [ -n "$stripped" ] || continue
        printf '  %02d  [%s]\n' "$number" "$(printf '%s' "$stripped" | shasum -a 256 | cut -c1-4)"
        number=$((number + 1))
    done < "$input"
    ( set -o noclobber; compact_of "$input" > "$output" )
    ;;
*)
    usage
    ;;
esac

if ! osascript -l JavaScript -e "$check_script" "$output" > /dev/null 2>&1; then
    rm -f -- "$output"
    echo "error: what was read is not a complete Deck16 key backup; nothing was written." >&2
    if [ "$mode" = "--typed" ]; then
        echo "       Compare the check codes above with the page to find the line." >&2
    fi
    exit 1
fi

echo "Wrote $output"
echo "  SHA-256 of the file:                    $(shasum -a 256 "$output" | cut -d' ' -f1)"
echo "  SHA-256 of the text without white space: $(sum_of_compact "$output")"
echo "Compare with the checksum printed on the page."

if [ -n "$other" ]; then
    if cmp -s "$output" "$other"; then
        echo "SAME: $output is identical to $other, byte for byte."
    elif [ "$(sum_of_compact "$output")" = "$(sum_of_compact "$other")" ]; then
        echo "SAME: $output holds the same backup as $other (only the white space differs)."
    else
        echo "DIFFERENT: $output is NOT the same backup as $other." >&2
        exit 1
    fi
fi
echo "Whether it opens, only the passphrase tells: deck16-sign check-backup --in $output"
