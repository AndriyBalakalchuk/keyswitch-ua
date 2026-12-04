// Renders an SVG to a square PNG of the given side, with AppKit's own SVG reader.
// Usage: swift packaging/icons/render-svg.swift input.svg output.png side
import AppKit

let arguments = CommandLine.arguments
guard arguments.count == 4, let side = Int(arguments[3]), side > 0 else {
    FileHandle.standardError.write("usage: render-svg.swift input.svg output.png side\n".data(using: .utf8)!)
    exit(2)
}
guard let image = NSImage(contentsOfFile: arguments[1]) else {
    FileHandle.standardError.write("cannot read \(arguments[1])\n".data(using: .utf8)!)
    exit(1)
}
// The SVG is drawn at the target size, not scaled from its nominal one: lines stay sharp at 1024 px.
image.size = NSSize(width: side, height: side)
guard let bitmap = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: side, pixelsHigh: side, bitsPerSample: 8, samplesPerPixel: 4,
    hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
) else { exit(1) }
bitmap.size = NSSize(width: side, height: side)
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
NSGraphicsContext.current?.imageInterpolation = .high
image.draw(in: NSRect(x: 0, y: 0, width: side, height: side))
NSGraphicsContext.restoreGraphicsState()
guard let png = bitmap.representation(using: .png, properties: [:]) else { exit(1) }
try png.write(to: URL(fileURLWithPath: arguments[2]))
