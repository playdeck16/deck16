// SPDX-License-Identifier: GPL-3.0-only

// Cuts and scales the scans of The Vault. Used by scripts/build-vault-art.py,
// which reads one job per line from its standard input, tab separated:
//
//   pdf   <file> <page> <out.png> <height>
//   fit   <file> <out.png> <longest side> [x y w h, as shares of the picture]
//   quad  <file> <out.png> <height> <x y of each corner in pixels, clockwise from the top left>
//   paper <file>    answers with the edges of the booklet on the scanner

import AppKit
import CoreImage
import PDFKit

let sRGB = CGColorSpace(name: CGColorSpace.sRGB)!
let ci = CIContext()

func canvas(_ width: Int, _ height: Int) -> CGContext {
    let context = CGContext(
        data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
        space: sRGB, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.interpolationQuality = .high
    return context
}

func save(_ image: CGImage, _ path: String) {
    let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])!
    try! data.write(to: URL(fileURLWithPath: path))
}

func load(_ path: String) -> CGImage {
    let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil)!
    return CGImageSourceCreateImageAtIndex(source, 0, nil)!
}

func scaled(_ image: CGImage, _ share: Double) -> CGImage {
    let context = canvas(
        max(1, Int((Double(image.width) * share).rounded())), max(1, Int((Double(image.height) * share).rounded())))
    context.draw(image, in: CGRect(x: 0, y: 0, width: context.width, height: context.height))
    return context.makeImage()!
}

/// Kept: a page cannot be drawn once its document is gone.
var documents: [String: PDFDocument] = [:]

func pdf(_ job: [String]) {
    let document = documents[job[1]] ?? PDFDocument(url: URL(fileURLWithPath: job[1]))!
    documents[job[1]] = document
    let page = document.page(at: Int(job[2])!)!
    let box = page.bounds(for: .cropBox)
    let size = page.rotation % 180 == 0 ? box.size : CGSize(width: box.height, height: box.width)
    let scale = Double(job[4])! / size.height
    let context = canvas(Int((size.width * scale).rounded()), Int(job[4])!)
    context.setFillColor(.white)
    context.fill(CGRect(x: 0, y: 0, width: context.width, height: context.height))
    context.scaleBy(x: scale, y: scale)
    page.draw(with: .cropBox, to: context)
    save(context.makeImage()!, job[3])
}

func fit(_ job: [String]) {
    var image = load(job[1])
    if job.count > 7 {
        let part = job[4...7].map { Double($0)! }
        let (width, height) = (Double(image.width), Double(image.height))
        image = image.cropping(to: CGRect(
            x: (part[0] * width).rounded(), y: (part[1] * height).rounded(),
            width: (part[2] * width).rounded(), height: (part[3] * height).rounded()))!
    }
    save(scaled(image, min(1, Double(job[3])! / Double(max(image.width, image.height)))), job[2])
}

func quad(_ job: [String]) {
    let image = load(job[1])
    let at = job[4...11].map { Double($0)! }
    let corner = { (i: Int) in CIVector(x: at[i * 2], y: Double(image.height) - at[i * 2 + 1]) }
    let filter = CIFilter(name: "CIPerspectiveCorrection", parameters: [
        kCIInputImageKey: CIImage(cgImage: image),
        "inputTopLeft": corner(0), "inputTopRight": corner(1),
        "inputBottomRight": corner(2), "inputBottomLeft": corner(3),
    ])!
    let flat = filter.outputImage!
    let made = ci.createCGImage(flat, from: flat.extent, format: .RGBA8, colorSpace: sRGB)!
    save(scaled(made, min(1, Double(job[3])! / Double(made.height))), job[2])
}

/// The booklet is coloured or dark, the lid of the scanner is light grey.
func paper(_ job: [String]) {
    let whole = load(job[1])
    let share = 700.0 / Double(whole.width)
    let image = scaled(whole, share)
    let (width, height) = (image.width, image.height)
    let context = canvas(width, height)
    context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
    let bytes = context.data!.assumingMemoryBound(to: UInt8.self)
    var columns = [Int](repeating: 0, count: width), rows = [Int](repeating: 0, count: height)
    for y in 4..<height - 4 {
        for x in 4..<width - 4 {
            let i = (y * width + x) * 4
            let (r, g, b) = (Int(bytes[i]), Int(bytes[i + 1]), Int(bytes[i + 2]))
            if max(r, g, b) - min(r, g, b) > 40 || r + g + b < 360 {
                columns[x] += 1
                rows[y] += 1
            }
        }
    }
    let x = columns.indices.filter { columns[$0] > height / 5 }
    let y = rows.indices.filter { rows[$0] > width / 12 }
    print([x.first!, y.first!, x.last! + 1, y.last! + 1].map { String(Int(Double($0) / share)) }.joined(separator: "\t"))
}

while let line = readLine() {
    let job = line.components(separatedBy: "\t")
    autoreleasepool {
        switch job[0] {
        case "pdf": pdf(job)
        case "fit": fit(job)
        case "quad": quad(job)
        case "paper": paper(job)
        default: fatalError("what is \(job[0])?")
        }
    }
}
