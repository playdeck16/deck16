// SPDX-License-Identifier: GPL-3.0-only
//
// Makes the soft versions of the backdrops, so that the app never has to
// blur while it runs:
//
//   swift scripts/soften-art.swift assets/app-art
//
// Reads bgb/*.jpg and writes bgs/*.jpg next to them.

import CoreImage
import Foundation

let root = URL(fileURLWithPath: CommandLine.arguments[1])
let target = root.appendingPathComponent("bgs")
try! FileManager.default.createDirectory(at: target, withIntermediateDirectories: true)
let context = CIContext()
let files = try! FileManager.default.contentsOfDirectory(
    at: root.appendingPathComponent("bgb"), includingPropertiesForKeys: nil)
for file in files where file.pathExtension == "jpg" {
    let image = CIImage(contentsOf: file)!
    let scale = 640 / image.extent.width
    let small = image.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
    let soft = small.clampedToExtent().applyingGaussianBlur(sigma: 5.1).cropped(to: small.extent)
    try! context.writeJPEGRepresentation(
        of: soft, to: target.appendingPathComponent(file.lastPathComponent),
        colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!,
        options: [kCGImageDestinationLossyCompressionQuality as CIImageRepresentationOption: 0.85])
}
print("\(files.count) soft backdrops written")
