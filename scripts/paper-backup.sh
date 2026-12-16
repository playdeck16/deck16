#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Turns an encrypted key backup (written by deck16-sign) into one page to
# print: a QR code of the file, the file as text, and how to get it back.
# The code is read back from its picture and compared with the file before
# the page is written.
# The page holds nothing but the encrypted file; without the passphrase it
# is useless, and the passphrase is never on it.
#
#   scripts/paper-backup.sh <backup file> <page.html> [<label>]
#
# macOS only (the QR code is drawn by the system's CoreImage). Write the
# page next to the backup on the offline medium, not onto the Mac: an
# offline key should not lie around there, not even encrypted. The page is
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

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

cat > "$work/qr.js" <<'EOF'
ObjC.import('Foundation');
ObjC.import('CoreImage');
ObjC.import('AppKit');
function run(argv) {
  const text = $.NSString.stringWithContentsOfFileEncodingError(argv[0], $.NSUTF8StringEncoding, null);
  if (text.isNil()) { throw new Error('cannot read ' + argv[0]); }
  const filter = $.CIFilter.filterWithName('CIQRCodeGenerator');
  filter.setValueForKey(text.dataUsingEncoding($.NSUTF8StringEncoding), 'inputMessage');
  filter.setValueForKey('M', 'inputCorrectionLevel');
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
  if (!png.writeToFileAtomically(argv[1], true)) { throw new Error('cannot write ' + argv[1]); }
  // Read the code back from the picture: a code that cannot be read is no backup.
  const picture = $.CIImage.imageWithContentsOfURL($.NSURL.fileURLWithPath(argv[1]));
  const options = $.NSDictionary.dictionaryWithObjectForKey('CIDetectorAccuracyHigh', 'CIDetectorAccuracy');
  const detector = $.CIDetector.detectorOfTypeContextOptions('CIDetectorTypeQRCode', $(), options);
  const found = detector.featuresInImage(picture);
  if (Number(found.count) !== 1) { throw new Error('the QR code cannot be read back'); }
  if (!found.objectAtIndex(0).messageString.isEqualToString(text)) {
    throw new Error('the QR code reads back differently from the file');
  }
}
EOF
osascript -l JavaScript "$work/qr.js" "$backup" "$work/qr.png"

checksum="$(shasum -a 256 "$backup" | cut -d' ' -f1)"
escape() { sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'; }

{
    cat <<EOF
<!DOCTYPE html>
<html lang="de">
<head>
<meta charset="utf-8">
<title>Deck16 Papier-Sicherung</title>
<style>
  body { font-family: Helvetica, Arial, sans-serif; font-size: 11pt; margin: 18mm; color: #000; }
  h1 { font-size: 16pt; margin: 0 0 2mm 0; }
  p, li { line-height: 1.35; }
  img { width: 100mm; height: 100mm; image-rendering: pixelated; }
  pre { font-family: Menlo, Courier, monospace; font-size: 9.5pt; line-height: 1.5;
        white-space: pre-wrap; word-break: break-all; border: 0.3mm solid #000; padding: 3mm; }
  .small { font-size: 9pt; }
</style>
</head>
<body>
<h1>Deck16: Papier-Sicherung eines Signaturschlüssels</h1>
<p><strong>$(printf '%s' "$label" | escape)</strong>, gedruckt am $(date '+%d.%m.%Y').
Dieses Blatt enthält den Schlüssel <strong>verschlüsselt</strong>. Ohne die Passphrase ist es wertlos.
Die Passphrase steht nicht auf diesem Blatt und gehört auch nicht dazu.</p>
<img alt="QR-Code der Sicherungsdatei" src="data:image/png;base64,$(base64 -i "$work/qr.png" | tr -d '\n')">
<p>Der QR-Code enthält genau den folgenden Text. Der Text ist die ganze Sicherungsdatei.</p>
<pre>$(escape < "$backup")</pre>
<p class="small">SHA-256 der Originaldatei: $checksum</p>
<p><strong>So wird daraus wieder eine Datei:</strong></p>
<ol>
  <li>QR-Code mit einem Handy scannen und den Text kopieren, oder den Text im Kasten abtippen.
      Groß- und Kleinschreibung zählen, Leerzeichen und Zeilenumbrüche nicht.</li>
  <li>Als Textdatei speichern, zum Beispiel <code>deck16-key.backup</code>.</li>
  <li>Prüfen: <code>deck16-sign check-backup --in deck16-key.backup</code>. Das Programm fragt
      nach der Passphrase und sagt, ob die Datei stimmt.</li>
  <li>Unterschreiben: <code>deck16-sign sign --offline-key deck16-key.backup ...</code>
      (siehe docs/signing.md im Deck16-Repository).</li>
</ol>
</body>
</html>
EOF
} > "$page"

echo "Wrote $page"
