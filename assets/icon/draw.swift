// Draws Norma's icon: the constellation Norma (Latin for a set square)
// among the stars, its four stars joined as star charts draw it.
//
//     swift assets/icon/draw.swift assets/icon/norma.png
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

// A faint glow in the middle, as of a nebula.
let glow = CGGradient(
    colorsSpace: space,
    colors: [color(0x5b7cff, 0.28), color(0x5b7cff, 0)] as CFArray, locations: [0, 1])!
ctx.drawRadialGradient(
    glow, startCenter: CGPoint(x: 512, y: 512), startRadius: 0,
    endCenter: CGPoint(x: 512, y: 512), endRadius: 440, options: [])

// Small stars of the background, always in the same places.
var seed: UInt64 = 0x4e4f524d41
func random() -> CGFloat {
    seed = seed &* 6364136223846793005 &+ 1442695040888963407
    return CGFloat((seed >> 33) % 10000) / 10000
}
for _ in 0..<80 {
    let x = 100 + random() * 824
    let y = 100 + random() * 824
    let r = 1.2 + random() * 2.2
    ctx.setFillColor(color(0xdfe7ff, 0.18 + random() * 0.4))
    ctx.fillEllipse(in: CGRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r))
}

// The constellation Norma as it is drawn on star charts: four stars joined
// in a lopsided four-sided figure, with y going up, from the top left round
// to the bottom left, as in a photograph of the sky scaled up to the plate.
let corners = [
    CGPoint(x: 285, y: 774),
    CGPoint(x: 694, y: 792),
    CGPoint(x: 783, y: 231),
    CGPoint(x: 240, y: 392),
]
let figure = CGMutablePath()
figure.addLines(between: corners)
figure.closeSubpath()

// A faint light inside, so the figure still reads at the smallest sizes.
ctx.addPath(figure)
ctx.setFillColor(color(0x9cc4ff, 0.08))
ctx.fillPath()

// The lines, silver with a touch of the sky's blue, lit from the top left,
// glowing a little.
ctx.saveGState()
ctx.setShadow(offset: .zero, blur: 26, color: color(0x9cc4ff, 0.8))
ctx.addPath(figure)
ctx.setLineWidth(22)
ctx.setLineJoin(.round)
ctx.setStrokeColor(color(0xd4def0))
ctx.strokePath()
ctx.restoreGState()

ctx.saveGState()
ctx.addPath(figure)
ctx.setLineWidth(22)
ctx.setLineJoin(.round)
ctx.replacePathWithStrokedPath()
ctx.clip()
let silver = CGGradient(
    colorsSpace: space,
    colors: [color(0xffffff), color(0xd4def0), color(0x8fa3c4)] as CFArray,
    locations: [0, 0.5, 1])!
ctx.drawLinearGradient(
    silver, start: CGPoint(x: 200, y: 830), end: CGPoint(x: 830, y: 200), options: [])
ctx.restoreGState()

// The four stars, one on each corner.
struct Star {
    let at: CGPoint
    let radius: CGFloat
    let tint: UInt32
}
let stars = [
    Star(at: corners[0], radius: 34, tint: 0xeef3ff),
    Star(at: corners[1], radius: 28, tint: 0xdbe6ff),
    Star(at: corners[2], radius: 32, tint: 0x9cc4ff),
    Star(at: corners[3], radius: 26, tint: 0xdbe6ff),
]
for star in stars {
    // The light around the star, then the star itself.
    let halo = CGGradient(
        colorsSpace: space,
        colors: [color(star.tint, 0.7), color(star.tint, 0)] as CFArray, locations: [0, 1])!
    ctx.drawRadialGradient(
        halo, startCenter: star.at, startRadius: star.radius * 0.6,
        endCenter: star.at, endRadius: star.radius * 3.4, options: [])
    let r = star.radius
    ctx.setFillColor(color(star.tint))
    ctx.fillEllipse(in: CGRect(x: star.at.x - r, y: star.at.y - r, width: 2 * r, height: 2 * r))
    let core = r * 0.55
    ctx.setFillColor(color(0xffffff, 0.95))
    ctx.fillEllipse(
        in: CGRect(x: star.at.x - core, y: star.at.y - core, width: 2 * core, height: 2 * core))
}

ctx.restoreGState()

// A thin light edge, so the plate stands out on a dark Dock.
ctx.addPath(shape)
ctx.setStrokeColor(color(0xffffff, 0.10))
ctx.setLineWidth(3)
ctx.strokePath()

let out = URL(fileURLWithPath: CommandLine.arguments[1])
let dest = CGImageDestinationCreateWithURL(
    out as CFURL, UTType.png.identifier as CFString, 1, nil)!
CGImageDestinationAddImage(dest, ctx.makeImage()!, nil)
guard CGImageDestinationFinalize(dest) else { fatalError("could not write \(out.path)") }
