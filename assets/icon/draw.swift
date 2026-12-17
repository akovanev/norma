// Draws Orion's icon: the constellation on a night sky.
//
//     swift assets/icon/draw.swift assets/icon/orion.png
//
// The picture is 1024 pixels square with the margins macOS expects around
// the rounded square. `make.sh` beside this file makes the other sizes.

import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let size: CGFloat = 1024
let space = CGColorSpace(name: CGColorSpace.sRGB)!
let ctx = CGContext(
    data: nil, width: Int(size), height: Int(size), bitsPerComponent: 8, bytesPerRow: 0,
    space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!

func color(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(
        colorSpace: space,
        components: [
            CGFloat((hex >> 16) & 0xff) / 255, CGFloat((hex >> 8) & 0xff) / 255,
            CGFloat(hex & 0xff) / 255, alpha,
        ])!
}

// The rounded square, with the margin and the shadow of a macOS icon.
let plate = CGRect(x: 100, y: 100, width: 824, height: 824)
let shape = CGPath(roundedRect: plate, cornerWidth: 186, cornerHeight: 186, transform: nil)

ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -10), blur: 24, color: color(0x000000, 0.35))
ctx.addPath(shape)
ctx.setFillColor(color(0x0b1026))
ctx.fillPath()
ctx.restoreGState()

ctx.saveGState()
ctx.addPath(shape)
ctx.clip()

// The sky: deep blue at the top, towards violet at the bottom.
let sky = CGGradient(
    colorsSpace: space,
    colors: [color(0x1b2a6b), color(0x0f1740), color(0x070a1c)] as CFArray,
    locations: [0, 0.55, 1])!
ctx.drawLinearGradient(
    sky, start: CGPoint(x: 512, y: 924), end: CGPoint(x: 512, y: 100), options: [])

// A faint glow behind the belt, as of the nebula.
let glow = CGGradient(
    colorsSpace: space,
    colors: [color(0x5b7cff, 0.30), color(0x5b7cff, 0)] as CFArray, locations: [0, 1])!
ctx.drawRadialGradient(
    glow, startCenter: CGPoint(x: 512, y: 500), startRadius: 0,
    endCenter: CGPoint(x: 512, y: 500), endRadius: 420, options: [])

// Small stars of the background, always in the same places.
var seed: UInt64 = 0x4f52494f4e
func random() -> CGFloat {
    seed = seed &* 6364136223846793005 &+ 1442695040888963407
    return CGFloat((seed >> 33) % 10000) / 10000
}
for _ in 0..<70 {
    let x = 100 + random() * 824
    let y = 100 + random() * 824
    let r = 1.2 + random() * 2.2
    ctx.setFillColor(color(0xdfe7ff, 0.18 + random() * 0.35))
    ctx.fillEllipse(in: CGRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r))
}

// The stars of Orion, with y going up.
struct Star {
    let at: CGPoint
    let radius: CGFloat
    let tint: UInt32
}
let betelgeuse = Star(at: CGPoint(x: 340, y: 760), radius: 34, tint: 0xff9a5c)
let bellatrix = Star(at: CGPoint(x: 668, y: 728), radius: 25, tint: 0xcfe0ff)
let alnitak = Star(at: CGPoint(x: 432, y: 498), radius: 22, tint: 0xdbe6ff)
let alnilam = Star(at: CGPoint(x: 512, y: 520), radius: 24, tint: 0xe6eeff)
let mintaka = Star(at: CGPoint(x: 592, y: 546), radius: 22, tint: 0xdbe6ff)
let saiph = Star(at: CGPoint(x: 372, y: 262), radius: 25, tint: 0xcfe0ff)
let rigel = Star(at: CGPoint(x: 700, y: 290), radius: 34, tint: 0x9cc4ff)
let stars = [betelgeuse, bellatrix, alnitak, alnilam, mintaka, saiph, rigel]

// The lines between them.
let lines: [(Star, Star)] = [
    (betelgeuse, bellatrix), (betelgeuse, alnitak), (bellatrix, mintaka),
    (alnitak, alnilam), (alnilam, mintaka), (alnitak, saiph), (mintaka, rigel),
    (saiph, rigel),
]
ctx.setLineCap(.round)
ctx.setLineWidth(9)
ctx.setStrokeColor(color(0xaec2ff, 0.55))
for (from, to) in lines {
    ctx.move(to: from.at)
    ctx.addLine(to: to.at)
}
ctx.strokePath()

for star in stars {
    // The light around the star, then the star itself.
    let halo = CGGradient(
        colorsSpace: space,
        colors: [color(star.tint, 0.55), color(star.tint, 0)] as CFArray, locations: [0, 1])!
    ctx.drawRadialGradient(
        halo, startCenter: star.at, startRadius: star.radius * 0.6,
        endCenter: star.at, endRadius: star.radius * 3.2, options: [])
    let r = star.radius
    ctx.setFillColor(color(star.tint))
    ctx.fillEllipse(in: CGRect(x: star.at.x - r, y: star.at.y - r, width: 2 * r, height: 2 * r))
    let core = r * 0.55
    ctx.setFillColor(color(0xffffff, 0.9))
    ctx.fillEllipse(
        in: CGRect(x: star.at.x - core, y: star.at.y - core, width: 2 * core, height: 2 * core))
}
ctx.restoreGState()

// A thin light edge, so the square stands out on a dark Dock.
ctx.addPath(shape)
ctx.setStrokeColor(color(0xffffff, 0.10))
ctx.setLineWidth(3)
ctx.strokePath()

let out = URL(fileURLWithPath: CommandLine.arguments[1])
let dest = CGImageDestinationCreateWithURL(
    out as CFURL, UTType.png.identifier as CFString, 1, nil)!
CGImageDestinationAddImage(dest, ctx.makeImage()!, nil)
guard CGImageDestinationFinalize(dest) else { fatalError("could not write \(out.path)") }
