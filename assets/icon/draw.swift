// Draws Norma's icon: a set square (Latin *norma*) among the stars, with
// a star on each corner, as the constellation Norma is drawn.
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

// The set square (a norma), with y going up: the right angle at the
// bottom left, the legs `leg` long and the band `band` wide.
let corner = CGPoint(x: 252, y: 232)
let leg: CGFloat = 540
let band: CGFloat = 132
let root2 = CGFloat(2).squareRoot()
let inner = corner.x + band
let innerLeg = leg - band * (1 + root2)

let triangle = CGMutablePath()
triangle.move(to: corner)
triangle.addLine(to: CGPoint(x: corner.x + leg, y: corner.y))
triangle.addLine(to: CGPoint(x: corner.x, y: corner.y + leg))
triangle.closeSubpath()
let hole = CGMutablePath()
hole.move(to: CGPoint(x: inner, y: corner.y + band))
hole.addLine(to: CGPoint(x: inner + innerLeg, y: corner.y + band))
hole.addLine(to: CGPoint(x: inner, y: corner.y + band + innerLeg))
hole.closeSubpath()
let square = CGMutablePath()
square.addPath(triangle)
square.addPath(hole)

// Its shadow on the plate.
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: 30, color: color(0x000000, 0.55))
ctx.addPath(square)
ctx.setFillColor(color(0xf0a63a))
ctx.fillPath(using: .evenOdd)
ctx.restoreGState()

// Brass, lit from the top left.
ctx.saveGState()
ctx.addPath(square)
ctx.clip(using: .evenOdd)
let brass = CGGradient(
    colorsSpace: space,
    colors: [color(0xffd884), color(0xf5aa3c), color(0xd9781c)] as CFArray,
    locations: [0, 0.5, 1])!
ctx.drawLinearGradient(
    brass, start: CGPoint(x: corner.x, y: corner.y + leg),
    end: CGPoint(x: corner.x + leg, y: corner.y), options: [])

// The marks of a rule along both legs.
ctx.setLineCap(.butt)
ctx.setStrokeColor(color(0x5a3108, 0.75))
let step: CGFloat = 36
var n = 1
var along = step
while along < leg - band * 1.9 {
    let long: CGFloat = n % 5 == 0 ? 58 : (n % 5 == 2 || n % 5 == 3 ? 30 : 40)
    ctx.setLineWidth(n % 5 == 0 ? 7 : 5)
    ctx.move(to: CGPoint(x: corner.x + band + along, y: corner.y))
    ctx.addLine(to: CGPoint(x: corner.x + band + along, y: corner.y + long))
    ctx.move(to: CGPoint(x: corner.x, y: corner.y + band + along))
    ctx.addLine(to: CGPoint(x: corner.x + long, y: corner.y + band + along))
    ctx.strokePath()
    along += step
    n += 1
}

// A light edge along the hypotenuse and the inside, as of a bevel.
ctx.setLineWidth(8)
ctx.setStrokeColor(color(0xffffff, 0.35))
ctx.move(to: CGPoint(x: corner.x + leg, y: corner.y))
ctx.addLine(to: CGPoint(x: corner.x, y: corner.y + leg))
ctx.strokePath()
ctx.restoreGState()

ctx.addPath(square)
ctx.setStrokeColor(color(0x7a4210, 0.6))
ctx.setLineWidth(3)
ctx.setLineJoin(.round)
ctx.strokePath()

// The stars of the constellation Norma, one on each corner of the square.
struct Star {
    let at: CGPoint
    let radius: CGFloat
    let tint: UInt32
}
let stars = [
    Star(at: corner, radius: 30, tint: 0xdbe6ff),
    Star(at: CGPoint(x: corner.x + leg, y: corner.y), radius: 26, tint: 0x9cc4ff),
    Star(at: CGPoint(x: corner.x, y: corner.y + leg), radius: 34, tint: 0xffe2b0),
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
