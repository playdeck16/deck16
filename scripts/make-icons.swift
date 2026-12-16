// SPDX-License-Identifier: GPL-3.0-only
//
// Draws the Deck16 symbol and word mark. Run on a Mac, only needed when the
// logo changes:
//
//   swift scripts/make-icons.swift ui/node_modules/@fontsource/chakra-petch/files/chakra-petch-latin-700-normal.woff2
//
// Writes the pictures of the app icon to crates/app/icons and the outlines
// to ui/src/design/logo-paths.json, so that the logo needs no font.

import AppKit
import CoreText

let fontURL = URL(fileURLWithPath: CommandLine.arguments[1])
let descriptors = CTFontManagerCreateFontDescriptorsFromURL(fontURL as CFURL) as! [CTFontDescriptor]
let cyan = CGColor(red: 0x46 / 255, green: 0xd3 / 255, blue: 0xea / 255, alpha: 1)
let dark = CGColor(red: 0x0b / 255, green: 0x10 / 255, blue: 0x14 / 255, alpha: 1)

/// The outline of a text with its baseline start at the origin, y pointing down.
func outline(_ text: String, size: CGFloat, spacing: CGFloat = 0) -> (CGPath, CGFloat) {
    let font = CTFontCreateWithFontDescriptor(descriptors[0], size, nil)
    var characters = Array(text.utf16)
    var glyphs = [CGGlyph](repeating: 0, count: characters.count)
    CTFontGetGlyphsForCharacters(font, &characters, &glyphs, characters.count)
    var advances = [CGSize](repeating: .zero, count: glyphs.count)
    CTFontGetAdvancesForGlyphs(font, .horizontal, glyphs, &advances, glyphs.count)
    let path = CGMutablePath()
    var x: CGFloat = 0
    for (glyph, advance) in zip(glyphs, advances) {
        if let shape = CTFontCreatePathForGlyph(font, glyph, nil) {
            path.addPath(shape, transform: CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: x, ty: 0))
        }
        x += advance.width + spacing
    }
    return (path, x)
}

func moved(_ path: CGPath, _ x: CGFloat, _ y: CGFloat) -> CGPath {
    var t = CGAffineTransform(translationX: x, y: y)
    return path.copy(using: &t)!
}

func svg(_ path: CGPath) -> String {
    func n(_ v: CGFloat) -> String {
        let s = String(format: "%.2f", v)
        return s.replacingOccurrences(of: "\\.?0+$", with: "", options: .regularExpression)
    }
    var d = ""
    path.applyWithBlock { element in
        let p = element.pointee.points
        switch element.pointee.type {
        case .moveToPoint: d += "M\(n(p[0].x)) \(n(p[0].y))"
        case .addLineToPoint: d += "L\(n(p[0].x)) \(n(p[0].y))"
        case .addQuadCurveToPoint: d += "Q\(n(p[0].x)) \(n(p[0].y)) \(n(p[1].x)) \(n(p[1].y))"
        case .addCurveToPoint:
            d += "C\(n(p[0].x)) \(n(p[0].y)) \(n(p[1].x)) \(n(p[1].y)) \(n(p[2].x)) \(n(p[2].y))"
        case .closeSubpath: d += "Z"
        @unknown default: break
        }
    }
    return d
}

// The symbol, 40 x 40: the cut form, a bold D, the 16 raised like an exponent.
let (dPath, dWidth) = outline("D", size: 24)
let (nPath, nWidth) = outline("16", size: 8.5)
let form = CGMutablePath()
for (i, p) in [(9, 2), (38, 2), (38, 30), (30, 38), (2, 38), (2, 9)].enumerated() {
    let point = CGPoint(x: p.0, y: p.1)
    if i == 0 { form.move(to: point) } else { form.addLine(to: point) }
}
form.closeSubpath()

// D and 16 belong together: the pair sits in the middle of the form, with
// the same space left and right, and above and below.
let placedD = moved(dPath, 17 - dWidth / 2, 29)
let placedN = moved(nPath, 30.5 - nWidth / 2, 16.5)
let pair = placedD.boundingBoxOfPath.union(placedN.boundingBoxOfPath)
let frame = form.boundingBoxOfPath
let shift = CGPoint(x: frame.midX - pair.midX, y: frame.midY - pair.midY)
let letter = moved(placedD, shift.x, shift.y)
let number = moved(placedN, shift.x, shift.y)

// The word mark, 320 x 96.
let (deck, deckWidth) = outline("DECK", size: 52, spacing: 3)
let (sixteen, _) = outline("16", size: 52, spacing: 3)
let paths: [String: String] = [
    "form": svg(form), "letter": svg(letter), "number": svg(number),
    "deck": svg(moved(deck, 6, 64)), "sixteen": svg(moved(sixteen, 6 + deckWidth, 64)),
]
let json = try! JSONSerialization.data(withJSONObject: paths, options: [.prettyPrinted, .sortedKeys])
try! FileManager.default.createDirectory(atPath: "ui/src/design", withIntermediateDirectories: true)
try! (String(data: json, encoding: .utf8)! + "\n")
    .write(toFile: "ui/src/design/logo-paths.json", atomically: true, encoding: .utf8)

func drawSymbol(_ c: CGContext) {
    c.setFillColor(cyan); c.addPath(form); c.fillPath()
    c.setFillColor(dark); c.setStrokeColor(dark); c.setLineJoin(.round)
    c.setLineWidth(24 * 0.035); c.addPath(letter); c.drawPath(using: .fillStroke)
    c.addPath(number); c.fillPath()
}

/// `plate`: the rounded dark tile macOS expects. Without it the symbol fills the picture.
func picture(_ pixels: Int, plate: Bool, to file: String) {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let c = CGContext(
        data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0,
        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    c.translateBy(x: 0, y: CGFloat(pixels)); c.scaleBy(x: 1, y: -1)
    let unit = CGFloat(pixels) / 1024
    c.scaleBy(x: unit, y: unit)
    if plate {
        let tile = CGRect(x: 100, y: 100, width: 824, height: 824)
        c.addPath(CGPath(roundedRect: tile, cornerWidth: 185, cornerHeight: 185, transform: nil)); c.clip()
        let colors = [CGColor(red: 0.11, green: 0.16, blue: 0.2, alpha: 1), CGColor(red: 0.03, green: 0.045, blue: 0.06, alpha: 1)]
        c.drawLinearGradient(
            CGGradient(colorsSpace: space, colors: colors as CFArray, locations: nil)!,
            start: CGPoint(x: 512, y: 100), end: CGPoint(x: 512, y: 924), options: [])
        c.translateBy(x: 512 - 20 * 14, y: 512 - 20 * 14); c.scaleBy(x: 14, y: 14)
    } else {
        c.scaleBy(x: 25.6, y: 25.6)
    }
    drawSymbol(c)
    let image = NSBitmapImageRep(cgImage: c.makeImage()!)
    try! image.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: file))
}

let icons = "crates/app/icons"
picture(32, plate: false, to: "\(icons)/32x32.png")
picture(128, plate: false, to: "\(icons)/128x128.png")
picture(256, plate: false, to: "\(icons)/128x128@2x.png")

let set = NSTemporaryDirectory() + "deck16-\(getpid()).iconset"
try! FileManager.default.createDirectory(atPath: set, withIntermediateDirectories: true)
for size in [16, 32, 128, 256, 512] {
    picture(size, plate: true, to: "\(set)/icon_\(size)x\(size).png")
    picture(size * 2, plate: true, to: "\(set)/icon_\(size)x\(size)@2x.png")
}
let tool = Process()
tool.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
tool.arguments = ["-c", "icns", set, "-o", "\(icons)/icon.icns"]
try! tool.run(); tool.waitUntilExit()

// Windows: an .ico is a short table in front of ordinary PNG files.
let sizes = [16, 24, 32, 48, 64, 256]
var table = Data([0, 0, 1, 0, UInt8(sizes.count), 0]), body = Data()
for size in sizes {
    let file = "\(set)/ico-\(size).png"
    picture(size, plate: false, to: file)
    let png = try! Data(contentsOf: URL(fileURLWithPath: file))
    let offset = UInt32(6 + 16 * sizes.count + body.count)
    table.append(contentsOf: [UInt8(size % 256), UInt8(size % 256), 0, 0, 1, 0, 32, 0])
    for value in [UInt32(png.count), offset] { withUnsafeBytes(of: value.littleEndian) { table.append(contentsOf: $0) } }
    body.append(png)
}
try! (table + body).write(to: URL(fileURLWithPath: "\(icons)/icon.ico"))
try? FileManager.default.removeItem(atPath: set)
print("icons and outlines written")
