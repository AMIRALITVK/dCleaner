import AppKit

// Renders the DMG folder background. Drawn in 660x480 points at 2x so Finder
// has a crisp image on Retina displays.

let outputPath = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "background.png"
let width: CGFloat = 660
let height: CGFloat = 480
let scale: CGFloat = 2

func color(_ red: CGFloat, _ green: CGFloat, _ blue: CGFloat, _ alpha: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: red, green: green, blue: blue, alpha: alpha)
}

func topRect(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> NSRect {
    NSRect(x: x, y: height - y - h, width: w, height: h)
}

guard let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil,
    pixelsWide: Int(width * scale),
    pixelsHigh: Int(height * scale),
    bitsPerSample: 8,
    samplesPerPixel: 4,
    hasAlpha: true,
    isPlanar: false,
    colorSpaceName: .deviceRGB,
    bytesPerRow: 0,
    bitsPerPixel: 0
) else {
    fputs("Could not create bitmap\n", stderr)
    exit(1)
}
rep.size = NSSize(width: width, height: height)

guard let context = NSGraphicsContext(bitmapImageRep: rep) else {
    fputs("Could not create graphics context\n", stderr)
    exit(1)
}
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = context
context.imageInterpolation = .high
// The bitmap context maps `rep.size` points to the 2x pixel buffer already.
let cg = context.cgContext

// Base gradient.
let base = CGGradient(
    colorsSpace: CGColorSpaceCreateDeviceRGB(),
    colors: [
        color(0.118, 0.161, 0.231).cgColor,
        color(0.059, 0.090, 0.165).cgColor,
        color(0.043, 0.063, 0.118).cgColor,
    ] as CFArray,
    locations: [0, 0.55, 1]
)!
cg.drawLinearGradient(
    base,
    start: CGPoint(x: 0, y: height),
    end: CGPoint(x: width, y: 0),
    options: []
)

// Soft brand glows.
let glowCyan = CGGradient(
    colorsSpace: CGColorSpaceCreateDeviceRGB(),
    colors: [
        color(0.220, 0.741, 0.973, 0.28).cgColor,
        color(0.220, 0.741, 0.973, 0).cgColor,
    ] as CFArray,
    locations: [0, 1]
)!
cg.drawRadialGradient(
    glowCyan,
    startCenter: CGPoint(x: 60, y: height - 20),
    startRadius: 0,
    endCenter: CGPoint(x: 60, y: height - 20),
    endRadius: 300,
    options: []
)
let glowIndigo = CGGradient(
    colorsSpace: CGColorSpaceCreateDeviceRGB(),
    colors: [
        color(0.388, 0.400, 0.945, 0.24).cgColor,
        color(0.388, 0.400, 0.945, 0).cgColor,
    ] as CFArray,
    locations: [0, 1]
)!
cg.drawRadialGradient(
    glowIndigo,
    startCenter: CGPoint(x: width - 40, y: 40),
    startRadius: 0,
    endCenter: CGPoint(x: width - 40, y: 40),
    endRadius: 320,
    options: []
)

// Decorative rings echoing the app icon.
func ring(centerX: CGFloat, centerTopY: CGFloat, radius: CGFloat, alpha: CGFloat, color stroke: NSColor) {
    let path = NSBezierPath()
    path.appendArc(
        withCenter: NSPoint(x: centerX, y: height - centerTopY),
        radius: radius,
        startAngle: 0,
        endAngle: 360
    )
    path.lineWidth = 26
    stroke.withAlphaComponent(alpha).setStroke()
    path.stroke()
}
ring(centerX: 610, centerTopY: 30, radius: 120, alpha: 0.10, color: color(0.220, 0.741, 0.973))
ring(centerX: 610, centerTopY: 30, radius: 178, alpha: 0.06, color: color(0.220, 0.741, 0.973))
ring(centerX: 20, centerTopY: 470, radius: 110, alpha: 0.09, color: color(0.388, 0.400, 0.945))

// Text helpers (AppKit draws from the bottom-left).
func drawText(
    _ string: String,
    font: NSFont,
    color textColor: NSColor,
    centerX: CGFloat? = nil,
    x: CGFloat = 0,
    topY: CGFloat,
    kern: CGFloat = 0
) {
    let attrs: [NSAttributedString.Key: Any] = [
        .font: font,
        .foregroundColor: textColor,
        .kern: kern,
    ]
    let text = string as NSString
    let size = text.size(withAttributes: attrs)
    let originX = centerX.map { $0 - size.width / 2 } ?? x
    text.draw(at: NSPoint(x: originX, y: height - topY - size.height), withAttributes: attrs)
}

// Finder's 480pt-tall window includes a ~33pt title bar and a bottom status
// bar, so everything is laid out inside the top 440pt of the background.

// Title.
drawText(
    "dCleaner",
    font: NSFont.systemFont(ofSize: 30, weight: .bold),
    color: color(0.949, 0.957, 0.976),
    centerX: width / 2,
    topY: 16,
    kern: -0.4
)
drawText(
    "Disk usage analyzer for macOS",
    font: NSFont.systemFont(ofSize: 13, weight: .medium),
    color: color(0.647, 0.706, 0.796),
    centerX: width / 2,
    topY: 56
)

// Drag arrow between the app and Applications icons.
let iconRowY: CGFloat = 170
let arrowY = height - iconRowY
let arrow = NSBezierPath()
arrow.move(to: NSPoint(x: 248, y: arrowY))
arrow.line(to: NSPoint(x: 404, y: arrowY))
arrow.lineWidth = 3
arrow.lineCapStyle = .round
color(0.580, 0.639, 0.722, 0.85).setStroke()
arrow.stroke()
let head = NSBezierPath()
head.move(to: NSPoint(x: 392, y: arrowY + 8))
head.line(to: NSPoint(x: 406, y: arrowY))
head.line(to: NSPoint(x: 392, y: arrowY - 8))
head.lineWidth = 3
head.lineCapStyle = .round
head.lineJoinStyle = .round
head.stroke()
drawText(
    "drag to install",
    font: NSFont.systemFont(ofSize: 11, weight: .medium),
    color: color(0.580, 0.639, 0.722, 0.9),
    centerX: width / 2,
    topY: iconRowY + 16
)

// Finder draws icon labels using the system label color (black in Light Mode),
// which is unreadable on the dark background. Paint light chips where Finder
// places the three labels so they stay legible in any appearance.
func labelChip(centerX: CGFloat, topY: CGFloat, width: CGFloat, height: CGFloat = 22) {
    let chip = NSBezierPath(
        roundedRect: topRect(centerX - width / 2, topY, width, height),
        xRadius: 7,
        yRadius: 7
    )
    color(1, 1, 1, 0.9).setFill()
    chip.fill()
}
// Labels sit ~60pt below each icon center.
labelChip(centerX: 170, topY: iconRowY + 56, width: 106)
labelChip(centerX: 490, topY: iconRowY + 56, width: 98)
labelChip(centerX: 160, topY: 370, width: 132)

// Bottom card with the installer helper.
let card = NSBezierPath(roundedRect: topRect(90, 256, 480, 112), xRadius: 16, yRadius: 16)
color(1, 1, 1, 0.055).setFill()
card.fill()
color(1, 1, 1, 0.13).setStroke()
card.lineWidth = 1
card.stroke()

drawText(
    "Blocked by macOS?",
    font: NSFont.systemFont(ofSize: 14.5, weight: .semibold),
    color: color(0.949, 0.957, 0.976),
    x: 236,
    topY: 268
)
drawText(
    "Open Install dCleaner for a guided install and a",
    font: NSFont.systemFont(ofSize: 12, weight: .regular),
    color: color(0.796, 0.835, 0.882),
    x: 236,
    topY: 290
)
drawText(
    "one-click copyable fix command. Right-click it and",
    font: NSFont.systemFont(ofSize: 12, weight: .regular),
    color: color(0.796, 0.835, 0.882),
    x: 236,
    topY: 306
)
drawText(
    "choose Open if macOS blocks the helper too.",
    font: NSFont.systemFont(ofSize: 12, weight: .regular),
    color: color(0.796, 0.835, 0.882),
    x: 236,
    topY: 322
)
drawText(
    "xattr -dr com.apple.quarantine /Applications/dCleaner.app",
    font: NSFont.monospacedSystemFont(ofSize: 9, weight: .medium),
    color: color(0.576, 0.773, 0.992),
    x: 236,
    topY: 344
)

NSGraphicsContext.restoreGraphicsState()

guard let data = rep.representation(using: .png, properties: [:]) else {
    fputs("Could not encode PNG\n", stderr)
    exit(1)
}
do {
    try data.write(to: URL(fileURLWithPath: outputPath))
} catch {
    fputs("Could not write \(outputPath): \(error)\n", stderr)
    exit(1)
}
