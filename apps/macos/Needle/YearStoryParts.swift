import AppKit
import CoreText
import SwiftUI

/// Small pieces the year story's card, pages, and picture share.

/// How far an entrance is at time `t` (seconds): 0 before `delay`, 1 after `delay + duration`,
/// eased by `curve` between.
func storyRamp(_ t: Double, _ delay: Double, _ duration: Double, _ curve: UnitCurve = YearLook.out) -> Double {
    guard duration > 0 else { return t >= delay ? 1 : 0 }
    return curve.value(at: min(max((t - delay) / duration, 0), 1))
}

/// The drawing's stagger for a list of `n`: later items closer together, `span` in all.
func storyStagger(_ i: Int, _ n: Int, _ span: Double) -> Double {
    let x = Double(i) / Double(max(1, n - 1))
    return (span * (1 - pow(1 - x, 2))).rounded() / 1000
}

/// The aurora: three soft colour clouds that drift slowly (40 to 52 s loops). `time` nil: still.
struct Aurora: View {
    let colors: [Color]
    let time: Double?

    private static let blobs: [(size: CGFloat, x: CGFloat, y: CGFloat, period: Double, delay: Double)] = [
        (0.70, 0, 0.05, 40, 0), (0.65, 0.40, 0.35, 52, 14), (0.55, 0.25, -0.10, 46, 25),
    ]
    private static let inOut = UnitCurve.bezier(startControlPoint: UnitPoint(x: 0.42, y: 0), endControlPoint: UnitPoint(x: 0.58, y: 1))

    var body: some View {
        Canvas { context, size in
            // The clouds move in a box 40 % bigger than the view on each side, as in the drawing.
            let box = CGRect(x: -0.4 * size.width, y: -0.4 * size.height, width: 1.8 * size.width, height: 1.8 * size.height)
            for (i, blob) in Self.blobs.enumerated() where i < colors.count {
                let w = box.width * blob.size, h = box.height * blob.size
                var (dx, dy, scale) = (0.0, 0.0, 1.0)
                if let time {
                    // Back and forth (CSS `alternate`), each half eased.
                    var p = ((time + blob.delay) / blob.period).truncatingRemainder(dividingBy: 2)
                    if p > 1 { p = 2 - p }
                    let keys: [(Double, Double, Double)] = [(0, 0, 1), (0.10, -0.07, 1.12), (-0.09, 0.09, 0.94)]
                    let (a, b, k) = p < 0.5 ? (keys[0], keys[1], p / 0.5) : (keys[1], keys[2], (p - 0.5) / 0.5)
                    let e = Self.inOut.value(at: k)
                    dx = a.0 + (b.0 - a.0) * e
                    dy = a.1 + (b.1 - a.1) * e
                    scale = a.2 + (b.2 - a.2) * e
                }
                let center = CGPoint(x: box.minX + box.width * blob.x + w / 2 + dx * w,
                                     y: box.minY + box.height * blob.y + h / 2 + dy * h)
                var layer = context
                layer.translateBy(x: center.x, y: center.y)
                layer.scaleBy(x: w / 2 * scale, y: h / 2 * scale)
                layer.opacity = 0.9
                layer.fill(Path(ellipseIn: CGRect(x: -1, y: -1, width: 2, height: 2)),
                           with: .radialGradient(Gradient(colors: [colors[i], colors[i].opacity(0)]), center: .zero, startRadius: 0, endRadius: 1))
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Text that rises out of its own line (a mask, no blur): at 0 it sits just under its line,
/// hidden; at 1 in place.
struct MaskedRise: ViewModifier {
    let progress: Double
    let size: CGFloat

    func body(content: Content) -> some View {
        content
            .padding(.vertical, size * 0.12)
            .offset(y: (1 - progress) * size * 1.3)
            .clipped()
            .padding(.vertical, -size * 0.12)
    }
}

/// The drawing's `.r`: fades in while it rises 18 px.
struct Rise: ViewModifier {
    let t: Double
    let delay: Double
    let scale: CGFloat
    let still: Bool

    func body(content: Content) -> some View {
        let p = still ? storyRamp(t, 0, 0.2, .linear) : storyRamp(t, delay, 0.6)
        content
            .opacity(p)
            .offset(y: still ? 0 : (1 - p) * 18 * scale)
    }
}

extension View {
    func storyRise(_ t: Double, _ delay: Double = 0, scale: CGFloat, still: Bool) -> some View {
        modifier(Rise(t: t, delay: delay, scale: scale, still: still))
    }
}

/// A line of text as a shape (for the outlined "2026"): its baseline at the bottom of the
/// shape's box, its right edge at the box's right.
struct TextShape: Shape {
    let text: String
    let size: CGFloat

    nonisolated func path(in rect: CGRect) -> Path {
        let font = Self.font(size)
        let attributed = NSAttributedString(string: text, attributes: [.font: font, .kern: -0.05 * size])
        let line = CTLineCreateWithAttributedString(attributed)
        let glyphs = CGMutablePath()
        for run in CTLineGetGlyphRuns(line) as? [CTRun] ?? [] {
            let count = CTRunGetGlyphCount(run)
            var ids = [CGGlyph](repeating: 0, count: count)
            var positions = [CGPoint](repeating: .zero, count: count)
            CTRunGetGlyphs(run, CFRange(location: 0, length: count), &ids)
            CTRunGetPositions(run, CFRange(location: 0, length: count), &positions)
            let attributes = CTRunGetAttributes(run) as NSDictionary
            let runFont = attributes[kCTFontAttributeName as String].map { $0 as! CTFont } ?? font
            for i in 0..<count {
                if let glyph = CTFontCreatePathForGlyph(runFont, ids[i], nil) {
                    glyphs.addPath(glyph, transform: CGAffineTransform(translationX: positions[i].x, y: positions[i].y))
                }
            }
        }
        let width = CTLineGetTypographicBounds(line, nil, nil, nil)
        // Glyphs are drawn upward from the baseline: flip them, baseline at the box's bottom.
        let place = CGAffineTransform(translationX: rect.maxX - width, y: rect.maxY).scaledBy(x: 1, y: -1)
        return Path(glyphs).applying(place)
    }

    nonisolated static func font(_ size: CGFloat) -> CTFont {
        let descriptor = NSFontDescriptor(fontAttributes: [
            .family: "Bricolage Grotesque",
            .traits: [NSFontDescriptor.TraitKey.weight: NSFont.Weight.heavy.rawValue],
        ])
        return NSFont(descriptor: descriptor, size: size) ?? NSFont.systemFont(ofSize: size, weight: .heavy)
    }
}

/// Needle's mark (the record and the arm), as in the drawing's logo.
struct NeedleMark: View {
    var body: some View {
        Canvas { context, size in
            let k = min(size.width, size.height) / 512
            context.scaleBy(x: k, y: k)
            let disc = Path(ellipseIn: CGRect(x: 236 - 150, y: 288 - 150, width: 300, height: 300))
            context.fill(disc, with: .radialGradient(
                Gradient(stops: [.init(color: YearLook.hex(0xf6d9a4), location: 0), .init(color: YearLook.hex(0xe2b46c), location: 0.55),
                                 .init(color: YearLook.hex(0xad7a3c), location: 1)]),
                center: CGPoint(x: 86 + 300 * 0.36, y: 138 + 300 * 0.3), startRadius: 0, endRadius: 300 * 0.85))
            context.fill(Path(ellipseIn: CGRect(x: 236 - 54, y: 288 - 54, width: 108, height: 108)), with: .color(YearLook.hex(0x1b1816)))
            context.fill(Path(ellipseIn: CGRect(x: 236 - 12, y: 288 - 12, width: 24, height: 24)), with: .color(YearLook.amber))
            var arm = Path()
            arm.move(to: CGPoint(x: 420, y: 98))
            arm.addLine(to: CGPoint(x: 318, y: 224))
            context.stroke(arm, with: .color(YearLook.hex(0xf2e8d6)), style: StrokeStyle(lineWidth: 22, lineCap: .round))
            context.fill(Path(ellipseIn: CGRect(x: 390, y: 68, width: 60, height: 60)), with: .color(YearLook.hex(0xf2e8d6)))
            context.fill(Path(ellipseIn: CGRect(x: 408, y: 86, width: 24, height: 24)), with: .color(YearLook.hex(0x1b1816)))
        }
        .accessibilityHidden(true)
    }
}

/// A press that answers at once: 97 % while held.
struct StoryPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed && Store.shared.motion ? 0.97 : 1)
            .animation(.timingCurve(0.23, 1, 0.32, 1, duration: 0.12), value: configuration.isPressed)
    }
}
