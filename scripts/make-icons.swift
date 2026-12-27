// Draws FlowLocal's own app icon and menu-bar glyph.
// Usage: swift scripts/make-icons.swift <output-dir>
import AppKit

let out = URL(fileURLWithPath: CommandLine.arguments[1])

func png(_ size: Int, _ draw: (CGContext, CGFloat) -> Void) -> Data {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8, samplesPerPixel: 4,
        hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    let ctx = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.current = ctx
    draw(ctx.cgContext, CGFloat(size))
    ctx.flushGraphics()
    return rep.representation(using: .png, properties: [:])!
}

/// Five rounded bars, tallest in the middle: a spoken envelope.
func bars(_ c: CGContext, _ s: CGFloat, box: CGRect, color: CGColor) {
    let heights: [CGFloat] = [0.34, 0.68, 1.0, 0.58, 0.28]
    let slot = box.width / CGFloat(heights.count)
    let width = slot * 0.52
    c.setFillColor(color)
    for (i, h) in heights.enumerated() {
        let height = box.height * h
        let rect = CGRect(
            x: box.minX + slot * CGFloat(i) + (slot - width) / 2, y: box.midY - height / 2, width: width, height: height)
        c.addPath(CGPath(roundedRect: rect, cornerWidth: width / 2, cornerHeight: width / 2, transform: nil))
    }
    c.fillPath()
}

let icon = png(1024) { c, s in
    let inset = s * 0.098
    let body = CGRect(x: inset, y: inset, width: s - inset * 2, height: s - inset * 2)
    c.addPath(CGPath(roundedRect: body, cornerWidth: s * 0.185, cornerHeight: s * 0.185, transform: nil))
    c.clip()
    let colors = [CGColor(red: 0.13, green: 0.12, blue: 0.11, alpha: 1), CGColor(red: 0.05, green: 0.05, blue: 0.05, alpha: 1)]
    let gradient = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors as CFArray, locations: [0, 1])!
    c.drawLinearGradient(gradient, start: CGPoint(x: 0, y: s), end: CGPoint(x: 0, y: 0), options: [])
    bars(c, s, box: body.insetBy(dx: s * 0.2, dy: s * 0.235), color: CGColor(red: 0.96, green: 0.94, blue: 0.9, alpha: 1))
}
try icon.write(to: out.appendingPathComponent("icon.png"))

let tray = png(44) { c, s in
    bars(c, s, box: CGRect(x: s * 0.1, y: s * 0.14, width: s * 0.8, height: s * 0.72), color: CGColor(gray: 0, alpha: 1))
}
try tray.write(to: out.appendingPathComponent("tray.png"))
