// SPDX-License-Identifier: GPL-3.0-only
//
// Makes the pictures of the Windows installer from installer.html, for
// screens at 100, 150 and 200 percent. Run it after changing that file:
//
//   swift packaging/windows/render.swift

import AppKit
import WebKit

let folder = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent().standardizedFileURL
let page = folder.appendingPathComponent("installer.html")
let root = folder.deletingLastPathComponent().deletingLastPathComponent()
let into = root.appendingPathComponent("crates/app/windows")

final class Renderer: NSObject, WKNavigationDelegate {
    let view = WKWebView(frame: NSRect(x: 0, y: 0, width: 400, height: 400))
    var left = [("?header", "header", NSSize(width: 150, height: 57)), ("", "side", NSSize(width: 164, height: 314))]
    var name = ""
    var size = NSSize.zero

    func next() {
        guard let (query, name, size) = left.popLast() else { exit(0) }
        (self.name, self.size) = (name, size)
        view.navigationDelegate = self
        view.loadFileURL(URL(string: page.absoluteString + query)!, allowingReadAccessTo: root)
    }

    func webView(_ view: WKWebView, didFinish _: WKNavigation!) {
        // The fonts come a moment after the page.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { self.take() }
    }

    func take() {
        let wish = WKSnapshotConfiguration()
        wish.rect = NSRect(origin: .zero, size: size)
        wish.snapshotWidth = NSNumber(value: Double(size.width) * 2)
        view.takeSnapshot(with: wish) { picture, error in
            guard let picture else { fatalError("\(String(describing: error))") }
            for percent in [100, 150, 200] {
                let file = into.appendingPathComponent("\(self.name)-\(percent).bmp")
                try! self.bitmap(picture, percent: percent).write(to: file)
            }
            self.next()
        }
    }

    func bitmap(_ picture: NSImage, percent: Int) -> Data {
        let wide = Int(size.width) * percent / 100, high = (Int(size.height) * percent + 50) / 100
        let bitmap = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: wide, pixelsHigh: high, bitsPerSample: 8,
            samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        NSGraphicsContext.current!.imageInterpolation = .high
        picture.draw(in: NSRect(x: 0, y: 0, width: wide, height: high))
        return bmp(bitmap, wide, high)
    }

    /// The plain kind every Windows reads: 24 bits, from the bottom up.
    func bmp(_ bitmap: NSBitmapImageRep, _ wide: Int, _ high: Int) -> Data {
        let row = (wide * 3 + 3) / 4 * 4
        var out = Data("BM".utf8)
        func put32(_ n: Int) { withUnsafeBytes(of: UInt32(n).littleEndian) { out.append(contentsOf: $0) } }
        func put16(_ n: Int) { withUnsafeBytes(of: UInt16(n).littleEndian) { out.append(contentsOf: $0) } }
        put32(54 + row * high); put32(0); put32(54)
        put32(40); put32(wide); put32(high); put16(1); put16(24); put32(0); put32(row * high)
        put32(2835 * 96 / 72); put32(2835 * 96 / 72); put32(0); put32(0)
        let from = bitmap.bitmapData!
        for y in stride(from: high - 1, through: 0, by: -1) {
            let line = from + y * bitmap.bytesPerRow
            for x in 0..<wide { out.append(contentsOf: [line[x * 4 + 2], line[x * 4 + 1], line[x * 4]]) }
            out.append(contentsOf: [UInt8](repeating: 0, count: row - wide * 3))
        }
        return out
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let renderer = Renderer()
renderer.next()
app.run()
