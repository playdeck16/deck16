#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Turns an encrypted key backup (written by deck16-sign) into one page to
# print: a QR code of the file, and the same content as text for the day no
# scanner works. The page holds nothing but the encrypted file; without the
# passphrase it is useless, and the passphrase is never on it.
#
#   scripts/paper-backup.sh <backup file> <page.html> [<label>]
#
# Before the page is written, the QR code is read back from its picture and
# compared with the file. That proves the picture, not the print: after
# printing, check the paper itself with scripts/paper-restore.sh and a photo.
#
# macOS only (the QR code is drawn by the system's CoreImage). Write the
# page next to the backup on the medium that holds it, not onto the Mac: an
# offline key should not lie around there, not even encrypted. The script
# itself keeps everything in memory and writes no other file. Print on a
# printer you control, not through a cloud print service. The page is
# written in German, the maintainer's language.

set -eu

if [ "$#" -lt 2 ]; then
    echo "usage: $0 <backup file> <page.html> [<label>]" >&2
    exit 2
fi
backup="$1"
page="$2"
label="${3:-$(basename "$backup")}"

if ! grep -q '"deck16-key-backup-v1"' "$backup"; then
    echo "error: $backup is not a Deck16 key backup" >&2
    exit 1
fi
if [ -e "$page" ]; then
    echo "error: $page already exists" >&2
    exit 1
fi

# Prints two lines: the picture of the QR code as base64 PNG, and the file
# without any white space. The backup format has no white space inside its
# values, so that compact text is the same backup; this is checked.
# shellcheck disable=SC2016
qr_script='
ObjC.import("Foundation");
ObjC.import("CoreImage");
ObjC.import("AppKit");
function run(argv) {
  const text = $.NSString.stringWithContentsOfFileEncodingError(argv[0], $.NSUTF8StringEncoding, null);
  if (text.isNil()) { throw new Error("cannot read " + argv[0]); }
  const compact = text.js.replace(/\s+/g, "");
  if (JSON.stringify(JSON.parse(compact)) !== JSON.stringify(JSON.parse(text.js))) {
    throw new Error("the backup changes when its white space is removed");
  }
  const filter = $.CIFilter.filterWithName("CIQRCodeGenerator");
  filter.setValueForKey(text.dataUsingEncoding($.NSUTF8StringEncoding), "inputMessage");
  filter.setValueForKey("M", "inputCorrectionLevel");
  const scaled = filter.outputImage.imageByApplyingTransform($.CGAffineTransformMakeScale(8, 8));
  // A white border around the code: scanners need this quiet zone.
  const margin = 32;
  const size = scaled.extent.size;
  const white = $.CIImage.imageWithColor($.CIColor.whiteColor)
    .imageByCroppingToRect($.CGRectMake(0, 0, size.width + 2 * margin, size.height + 2 * margin));
  const framed = scaled.imageByApplyingTransform($.CGAffineTransformMakeTranslation(margin, margin))
    .imageByCompositingOverImage(white);
  const rep = $.NSBitmapImageRep.alloc.initWithCIImage(framed);
  const png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $.NSDictionary.dictionary);
  // Read the code back from the picture: a code that cannot be read is no backup.
  const options = $.NSDictionary.dictionaryWithObjectForKey("CIDetectorAccuracyHigh", "CIDetectorAccuracy");
  const detector = $.CIDetector.detectorOfTypeContextOptions("CIDetectorTypeQRCode", $(), options);
  const found = detector.featuresInImage($.CIImage.imageWithData(png));
  if (Number(found.count) !== 1) { throw new Error("the QR code cannot be read back"); }
  if (!found.objectAtIndex(0).messageString.isEqualToString(text)) {
    throw new Error("the QR code reads back differently from the file");
  }
  return png.base64EncodedStringWithOptions(0).js + "\n" + compact;
}'
result="$(osascript -l JavaScript -e "$qr_script" "$backup")"
picture="$(printf '%s\n' "$result" | sed -n 1p)"
compact="$(printf '%s\n' "$result" | sed -n 2p)"
[ -n "$picture" ] && [ -n "$compact" ] || { echo "error: no QR code was produced" >&2; exit 1; }

file_sum="$(shasum -a 256 "$backup" | cut -d' ' -f1)"
compact_sum="$(printf '%s' "$compact" | shasum -a 256 | cut -d' ' -f1)"
escape() { sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'; }

# The compact text in numbered lines of 48 characters, in groups of four,
# each line followed by a short check code (start of the line's SHA-256).
typed_lines() {
    local rest="$compact" number=1 line
    while [ -n "$rest" ]; do
        line="${rest:0:48}"
        rest="${rest:48}"
        printf '%02d  %s  [%s]\n' "$number" \
            "$(printf '%s' "$line" | sed -e 's/..../& /g' -e 's/ $//')" \
            "$(printf '%s' "$line" | shasum -a 256 | cut -c1-4)"
        number=$((number + 1))
    done
}

{
    cat <<EOF
<!DOCTYPE html>
<html lang="de">
<head>
<meta charset="utf-8">
<title>Deck16 Papier-Sicherung</title>
<style>
  body { font-family: Helvetica, Arial, sans-serif; font-size: 10.5pt; margin: 14mm; color: #000; }
  h1 { font-size: 15pt; margin: 0 0 2mm 0; }
  h2 { font-size: 11.5pt; margin: 5mm 0 1mm 0; }
  p, li { line-height: 1.3; margin-top: 1mm; margin-bottom: 1mm; }
  img { width: 120mm; height: 120mm; image-rendering: pixelated; display: block; }
  pre { font-family: Menlo, Courier, monospace; font-size: 9pt; line-height: 1.45;
        white-space: pre; border: 0.3mm solid #000; padding: 2mm; margin: 1mm 0; }
  code { font-family: Menlo, Courier, monospace; font-size: 9pt; }
  .small { font-size: 8.5pt; word-break: break-all; }
</style>
</head>
<body>
<h1>Deck16: Papier-Sicherung eines Signaturschlüssels</h1>
<p><strong>$(printf '%s' "$label" | escape)</strong>, erzeugt am $(date '+%d.%m.%Y').
Dieses Blatt enthält den Schlüssel <strong>verschlüsselt</strong>. Ohne die Passphrase ist es wertlos.
Die Passphrase steht nicht auf diesem Blatt und wird nicht zusammen mit ihm aufbewahrt.</p>

<h2>Weg 1, der normale: den QR-Code fotografieren</h2>
<img alt="QR-Code der Sicherungsdatei" src="data:image/png;base64,$picture">
<p>Der QR-Code enthält die Sicherungsdatei, Zeichen für Zeichen. Foto machen, auf den Mac bringen, dann im
Deck16-Repository: <code>scripts/paper-restore.sh --photo FOTO deck16-key.backup</code>. Das Skript
schreibt die Datei und nennt ihre Prüfsumme. Sie muss so lauten:</p>
<p class="small">SHA-256 der Datei: $file_sum</p>

<h2>Weg 2, der Notnagel: abtippen</h2>
<p>Nur wenn sich der Code nicht mehr lesen lässt. Jede Zeile unten in eine eigene Zeile einer Textdatei tippen,
ohne die Zeilennummer vorn und ohne den Prüfcode in eckigen Klammern. Groß- und Kleinschreibung zählen.
Leerzeichen und Zeilenumbrüche zählen nicht, sie werden entfernt. Die Null hat einen Strich, das große O nicht.</p>
<pre>$(typed_lines | escape)</pre>
<p>Dann <code>scripts/paper-restore.sh --typed TEXTDATEI deck16-key.backup</code>. Das Skript zeigt zu jeder
Zeile ihren Prüfcode (vergleichen mit den eckigen Klammern, so findet sich ein Tippfehler) und die Prüfsumme
des Ganzen. Ohne das Skript: alle Leerzeichen und Zeilenumbrüche entfernen und das Ergebnis als Datei speichern.</p>
<p class="small">SHA-256 des Textes ohne Leerzeichen und Zeilenumbrüche: $compact_sum</p>

<h2>Danach</h2>
<p><code>deck16-sign check-backup --in deck16-key.backup</code> fragt nach der Passphrase und sagt, ob die
Datei stimmt. Unterschreiben: <code>deck16-sign sign --offline-key deck16-key.backup ...</code>
(docs/signing.md im Deck16-Repository).</p>
</body>
</html>
EOF
} > "$page"

echo "Wrote $page"
echo "Print it on a printer you control (no cloud print service), then check the"
echo "paper itself: scripts/paper-restore.sh --photo <photo of the page> <new file> $backup"
