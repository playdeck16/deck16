// SPDX-License-Identifier: GPL-3.0-only
//
// Makes the pictures behind the window of the disk image from
// background.html, each in both sizes. Run it after changing that file:
//
//   swift packaging/dmg/render.swift

import AppKit
import WebKit

let folder = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent().standardizedFileURL
let page = folder.appendingPathComponent("background.html")
let root = folder.deletingLastPathComponent().deletingLastPathComponent()
let size = NSSize(width: 760, height: 500)

final class Renderer: NSObject, WKNavigationDelegate {
    let view = WKWebView(frame: NSRect(origin: .zero, size: size))
    var left = [("?private", "background-private"), ("", "background")]
    var name = ""

    func next() {
        guard let (query, name) = left.popLast() else { exit(0) }
        self.name = name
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
        view.takeSnapshot(with: wish) { picture, error in
            guard let picture else { fatalError("\(String(describing: error))") }
            for (scale, suffix) in [(1, ""), (2, "@2x")] {
                let file = folder.appendingPathComponent("\(self.name)\(suffix).png")
                try! png(picture, scale: scale).write(to: file)
            }
            self.next()
        }
    }
}

func png(_ picture: NSImage, scale: Int) -> Data {
    let bitmap = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: 760 * scale, pixelsHigh: 500 * scale, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    bitmap.size = size
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
    NSGraphicsContext.current!.imageInterpolation = .high
    picture.draw(in: NSRect(origin: .zero, size: size))
    return bitmap.representation(using: .png, properties: [:])!
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let renderer = Renderer()
renderer.next()
app.run()
