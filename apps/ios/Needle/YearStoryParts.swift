import CoreMotion
import SwiftUI
import UIKit

// MARK: - Curves and the page's clock

/// A CSS cubic-bezier easing, solved for x as WebKit does: the drawing's curves, exactly.
struct Curve: Sendable {
    private let ax, bx, cx, ay, by, cy: Double

    init(_ x1: Double, _ y1: Double, _ x2: Double, _ y2: Double) {
        cx = 3 * x1; bx = 3 * (x2 - x1) - cx; ax = 1 - cx - bx
        cy = 3 * y1; by = 3 * (y2 - y1) - cy; ay = 1 - cy - by
    }

    private func x(_ t: Double) -> Double { ((ax * t + bx) * t + cx) * t }
    private func y(_ t: Double) -> Double { ((ay * t + by) * t + cy) * t }
    private func slope(_ t: Double) -> Double { (3 * ax * t + 2 * bx) * t + cx }

    func callAsFunction(_ progress: Double) -> Double {
        let p = min(max(progress, 0), 1)
        if p == 0 || p == 1 { return p }
        var t = p
        for _ in 0..<8 {
            let error = x(t) - p
            if abs(error) < 1e-6 { return y(t) }
            let d = slope(t)
            if abs(d) < 1e-6 { break }
            t -= error / d
        }
        var low = 0.0, high = 1.0
        t = p
        for _ in 0..<30 {
            if x(t) < p { low = t } else { high = t }
            t = (low + high) / 2
        }
        return y(t)
    }

    /// The drawing's `--out`, for what comes in.
    static let out = Curve(0.23, 1, 0.32, 1)
    /// Opening from the card and closing into it.
    static let drawer = Curve(0.32, 0.72, 0, 1)
    static let odometer = Curve(0.16, 1, 0.3, 1)
    /// The drawing's `--spring`: a small overshoot.
    static let pop = Curve(0.34, 1.3, 0.64, 1)
    static let land = Curve(0.34, 1.35, 0.64, 1)
    static let fly = Curve(0.16, 1.2, 0.3, 1)
    static let drop = Curve(0.2, 1.5, 0.3, 1)
    static let ease = Curve(0.25, 0.1, 0.25, 1)
    static let inOut = Curve(0.42, 0, 0.58, 1)
}

/// A page's time: what each move on it shows at `t` seconds. With Reduce motion everything
/// only fades in, together, in 0.2 s.
struct Beat {
    let t: Double
    let reduced: Bool

    /// 0...1 (more with an overshooting curve) for a move of `duration` after `delay`.
    func p(_ delay: Double, _ duration: Double, _ curve: Curve = .out) -> Double {
        reduced ? min(1, max(0, t / 0.2)) : curve((t - delay) / duration)
    }

    /// Plain 0...1 time through a move, no easing.
    func linear(_ delay: Double, _ duration: Double) -> Double {
        min(1, max(0, (t - delay) / duration))
    }
}

extension View {
    /// The drawing's `.r`: fades in while it rises 18 points.
    func rise(_ beat: Beat, _ delay: Double, u: CGFloat, distance: CGFloat = 18) -> some View {
        let p = beat.p(delay, 0.6)
        return opacity(min(1, p)).offset(y: beat.reduced ? 0 : (1 - p) * distance * u)
    }
}

/// The drawing's masked rise: the text comes up out of its own line (no blur, so every app can
/// draw it).
struct MaskedRise: View {
    let text: Text
    let size: CGFloat
    let beat: Beat
    let delay: Double
    var duration = 0.8

    var body: some View {
        let p = beat.p(delay, duration)
        text
            .padding(.vertical, size * 0.12)
            .offset(y: beat.reduced ? 0 : (1 - p) * size * 1.4)
            .clipped()
            .padding(.vertical, -size * 0.12)
            .opacity(beat.reduced ? p : 1)
    }
}

/// Words in lines, centred, each rising after the one before (the caption, the artist's name).
struct RisingWords: View {
    let words: [String]
    let font: Font
    let size: CGFloat
    let tracking: CGFloat
    let beat: Beat
    let start: Double
    let spread: Double

    var body: some View {
        FlowLines(spacing: size * 0.26, lineSpacing: size * 0.08) {
            ForEach(Array(words.enumerated()), id: \.offset) { i, word in
                MaskedRise(text: Text(word).font(font).tracking(tracking), size: size, beat: beat,
                           delay: start + Self.stagger(i, words.count, spread))
            }
        }
    }

    /// The drawing's `ease()`: the gaps between words get shorter.
    static func stagger(_ i: Int, _ n: Int, _ span: Double) -> Double {
        let x = Double(i) / Double(max(1, n - 1))
        return (span * (1 - pow(1 - x, 2))).rounded() / 1000
    }
}

/// Lines of views, each line centred, wrapping at the width given.
struct FlowLines: Layout {
    var spacing: CGFloat
    var lineSpacing: CGFloat

    private func lines(_ width: CGFloat, _ views: Subviews) -> [[(Int, CGSize)]] {
        var lines: [[(Int, CGSize)]] = [[]]
        var x: CGFloat = 0
        for (i, view) in views.enumerated() {
            let size = view.sizeThatFits(.unspecified)
            let w = min(size.width, width)
            if x > 0 && x + spacing + w > width {
                lines.append([])
                x = 0
            }
            x += (x > 0 ? spacing : 0) + w
            lines[lines.count - 1].append((i, CGSize(width: w, height: size.height)))
        }
        return lines
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let all = lines(width, subviews)
        let height = all.reduce(0) { $0 + ($1.map(\.1.height).max() ?? 0) } + CGFloat(max(0, all.count - 1)) * lineSpacing
        let widest = all.map { line in line.reduce(0) { $0 + $1.1.width } + CGFloat(max(0, line.count - 1)) * spacing }.max() ?? 0
        return CGSize(width: proposal.width ?? widest, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        for line in lines(bounds.width, subviews) {
            let w = line.reduce(0) { $0 + $1.1.width } + CGFloat(max(0, line.count - 1)) * spacing
            let h = line.map(\.1.height).max() ?? 0
            var x = bounds.midX - w / 2
            for (i, size) in line {
                subviews[i].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            y += h + lineSpacing
        }
    }
}

// MARK: - Type

/// The story's two fonts at the drawing's sizes times `u`: Bricolage Grotesque for titles and
/// numbers, Inter for text.
enum StoryType {
    static func display(_ size: CGFloat, _ u: CGFloat, weight: Font.Weight = .heavy) -> Font {
        .custom("Bricolage Grotesque", fixedSize: size * u).weight(weight)
    }

    static func text(_ size: CGFloat, _ u: CGFloat, weight: Font.Weight = .medium) -> Font {
        .custom("Inter", fixedSize: size * u).weight(weight)
    }
}

// MARK: - Pictures

/// A cover or a photo the story read before it opened, or the made-up one of its seed.
struct StoryPicture: View {
    let picture: StoryData.Picture
    let images: [String: UIImage]

    var body: some View {
        Color.clear.overlay {
            if let path = picture.path, let image = images[path] {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                Placeholder(seed: picture.seed)
            }
        }
        .clipped()
    }
}

// MARK: - Backgrounds

/// Three soft colour clouds that drift slowly (40 to 52 s), or rest.
struct Aurora: View {
    let colors: [Color]
    /// Seconds since some start; nil rests the clouds where they begin.
    let time: Double?

    var body: some View {
        GeometryReader { geo in
            // The drawing's box is 180% of the view, centred.
            let box = CGSize(width: geo.size.width * 1.8, height: geo.size.height * 1.8)
            let origin = CGPoint(x: -geo.size.width * 0.4, y: -geo.size.height * 0.4)
            ZStack(alignment: .topLeading) {
                cloud(colors[0], size: 0.7, at: CGPoint(x: 0, y: 0.05), period: 40, phase: 0, box: box)
                cloud(colors[1], size: 0.65, at: CGPoint(x: 0.4, y: 0.35), period: 52, phase: 14, box: box)
                cloud(colors[2], size: 0.55, at: CGPoint(x: 0.25, y: -0.1), period: 46, phase: 25, box: box)
            }
            .frame(width: box.width, height: box.height, alignment: .topLeading)
            .offset(x: origin.x, y: origin.y)
        }
        .allowsHitTesting(false)
    }

    private func cloud(_ color: Color, size: CGFloat, at: CGPoint, period: Double, phase: Double, box: CGSize) -> some View {
        let w = box.width * size, h = box.height * size
        let (dx, dy, s) = Self.drift(time.map { $0 + phase } ?? 0, period: period)
        return RadialGradient(colors: [color, color.opacity(0)], center: .center, startRadius: 0, endRadius: min(w, h) / 2)
            .frame(width: w, height: h)
            .clipShape(Ellipse())
            .opacity(0.9)
            .scaleEffect(s)
            .offset(x: box.width * at.x + dx * w, y: box.height * at.y + dy * h)
    }

    /// The drawing's `drift` keyframes, back and forth: (0,0) 1, then (10%,-7%) 1.12, then
    /// (-9%,9%) 0.94, each half eased in and out.
    static func drift(_ t: Double, period: Double) -> (CGFloat, CGFloat, CGFloat) {
        let cycle = (t / period).truncatingRemainder(dividingBy: 2)
        let p = cycle < 1 ? cycle : 2 - cycle
        let keys: [(Double, Double, Double)] = [(0, 0, 1), (0.10, -0.07, 1.12), (-0.09, 0.09, 0.94)]
        let (a, b, k) = p < 0.5 ? (keys[0], keys[1], p * 2) : (keys[1], keys[2], (p - 0.5) * 2)
        let e = Curve.inOut(k)
        return (CGFloat(a.0 + (b.0 - a.0) * e), CGFloat(a.1 + (b.1 - a.1) * e), CGFloat(a.2 + (b.2 - a.2) * e))
    }
}

/// Film grain at 6%: a tile of noise made once.
struct StoryGrain: View {
    @MainActor static let tile: UIImage = {
        let side = 160
        var bytes = [UInt8](repeating: 0, count: side * side)
        var seed: UInt32 = 2026
        for i in bytes.indices {
            seed = seed &* 1664525 &+ 1013904223
            bytes[i] = UInt8(truncatingIfNeeded: seed >> 24)
        }
        let provider = CGDataProvider(data: Data(bytes) as CFData)!
        let image = CGImage(width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 8, bytesPerRow: side,
                            space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGBitmapInfo(rawValue: 0),
                            provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent)!
        return UIImage(cgImage: image, scale: 2, orientation: .up)
    }()

    var body: some View {
        Image(uiImage: Self.tile)
            .resizable(resizingMode: .tile)
            .opacity(0.06)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// Darker at the foot and a little at the top, so text reads over any colours.
struct Vignette: View {
    var body: some View {
        ZStack {
            EllipticalGradient(colors: [Color(red: 10 / 255, green: 8 / 255, blue: 7 / 255).opacity(0.9), .clear],
                               center: UnitPoint(x: 0.5, y: 1.15), startRadiusFraction: 0, endRadiusFraction: 0.6)
                .scaleEffect(x: 1.3, y: 1.4)
            EllipticalGradient(colors: [Color(red: 10 / 255, green: 8 / 255, blue: 7 / 255).opacity(0.6), .clear],
                               center: UnitPoint(x: 0.5, y: -0.05), startRadiusFraction: 0, endRadiusFraction: 0.7)
                .scaleEffect(x: 1, y: 1)
        }
        .allowsHitTesting(false)
    }
}

// MARK: - The Needle mark

/// The app's mark (the record and its arm), drawn, for the share picture.
struct NeedleMark: View {
    var body: some View {
        Canvas { context, size in
            let k = size.width / 512
            func circle(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat) -> Path {
                Path(ellipseIn: CGRect(x: (x - r) * k, y: (y - r) * k, width: 2 * r * k, height: 2 * r * k))
            }
            let disc = circle(236, 288, 150)
            context.fill(disc, with: .radialGradient(
                Gradient(stops: [.init(color: Color(red: 0xf6 / 255, green: 0xd9 / 255, blue: 0xa4 / 255), location: 0),
                                 .init(color: StoryData.amber, location: 0.55),
                                 .init(color: Color(red: 0xad / 255, green: 0x7a / 255, blue: 0x3c / 255), location: 1)]),
                center: CGPoint(x: (86 + 300 * 0.36) * k, y: (138 + 300 * 0.3) * k), startRadius: 0, endRadius: 300 * 0.85 * k))
            let dark = Color(red: 0x1b / 255, green: 0x18 / 255, blue: 0x16 / 255)
            let cream = Color(red: 0xf2 / 255, green: 0xe8 / 255, blue: 0xd6 / 255)
            context.fill(circle(236, 288, 54), with: .color(dark))
            context.fill(circle(236, 288, 12), with: .color(StoryData.amber))
            var arm = Path()
            arm.move(to: CGPoint(x: 420 * k, y: 98 * k))
            arm.addLine(to: CGPoint(x: 318 * k, y: 224 * k))
            context.stroke(arm, with: .color(cream), style: StrokeStyle(lineWidth: 22 * k, lineCap: .round))
            context.fill(circle(420, 98, 30), with: .color(cream))
            context.fill(circle(420, 98, 12), with: .color(dark))
        }
        .accessibilityHidden(true)
    }
}

// MARK: - Ring of text

/// "TOP ARTIST 2026 •" around the artist's photo, from the left over the top, as the drawing's
/// text on a circle.
struct RingText: View {
    let text: String
    let font: Font
    /// The extra space after each letter.
    let kerning: CGFloat
    let radius: CGFloat

    var body: some View {
        Canvas { context, size in
            let center = CGPoint(x: size.width / 2, y: size.height / 2)
            var along: CGFloat = 0
            let length = 2 * .pi * radius
            for character in text {
                let glyph = context.resolve(Text(String(character)).font(font).foregroundStyle(StoryData.paper))
                let width = glyph.measure(in: CGSize(width: 100, height: 100)).width
                guard along + width <= length else { break }
                let angle = .pi + (along + width / 2) / radius
                var c = context
                c.translateBy(x: center.x + radius * cos(angle), y: center.y + radius * sin(angle))
                c.rotate(by: .radians(angle + .pi / 2))
                c.draw(glyph, at: .zero, anchor: .center)
                along += width + kerning
            }
        }
        .accessibilityHidden(true)
    }
}

// MARK: - Bubbles

/// The sound page's genre bubbles: time-based physics in the drawing's units (282 x 602), the
/// same speed at 60 and 120 Hz. Grab one and throw it; the others move away.
@MainActor
final class BubbleSim {
    struct Bubble {
        var name: String
        var share: Double
        var r: CGFloat
        var x: CGFloat
        var y: CGFloat
        var vx: CGFloat = 0
        var vy: CGFloat = 0
        var color: Color
        var s: CGFloat = 1
    }

    static let size = CGSize(width: 282, height: 602)
    static let tints: [UInt32] = [0xe2b46c, 0xf3f1ee, 0x9fc6e8, 0xe49ab3, 0xb9d8b0, 0xf0c89a]

    private(set) var bubbles: [Bubble] = []
    /// The highest a bubble goes: under the page's title (at least 150).
    var top: CGFloat = 150
    private(set) var dragged: Int?
    private var grab = CGPoint.zero
    private var samples: [(CGPoint, Date)] = []
    private var last: Date?

    func reset(_ genres: [StoryData.Genre], settled: Bool) {
        let w = Self.size.width, h = Self.size.height
        let most = max(genres.map(\.share).max() ?? 1, 0.0001)
        bubbles = genres.enumerated().map { i, g in
            let r = 22 + (w * 0.26 - 22) * CGFloat(sqrt(g.share / most))
            return Bubble(name: g.name, share: g.share, r: r, x: w / 2 + (i % 2 == 1 ? 40 : -40),
                          y: settled ? h * 0.58 : h + 60 + CGFloat(i) * 50, vy: settled ? 0 : -6,
                          color: StoryData.hex(Self.tints[i % 6]))
        }
        dragged = nil
        last = nil
        if settled { for _ in 0..<300 { step(1) } }
    }

    /// The bubble under a touch (its radius and 8 more).
    func hit(_ point: CGPoint) -> Int? {
        bubbles.indices.last { hypot(bubbles[$0].x - point.x, bubbles[$0].y - point.y) < bubbles[$0].r + 8 }
    }

    func grab(_ index: Int, at point: CGPoint, time: Date) {
        dragged = index
        grab = CGPoint(x: bubbles[index].x - point.x, y: bubbles[index].y - point.y)
        samples = [(point, time)]
    }

    func move(to point: CGPoint, time: Date) {
        guard let i = dragged else { return }
        bubbles[i].x = point.x + grab.x
        bubbles[i].y = point.y + grab.y
        samples.append((point, time))
        if samples.count > 8 { samples.removeFirst() }
    }

    /// Lets go: the speed is the average over the last 80 ms, 0 if the finger rested over 50 ms,
    /// at most 2.4 points a millisecond.
    func release(at time: Date) {
        guard let i = dragged else { return }
        dragged = nil
        let recent = samples.filter { time.timeIntervalSince($0.1) < 0.08 }
        var vx: CGFloat = 0, vy: CGFloat = 0
        if recent.count > 1, let lastSample = samples.last, time.timeIntervalSince(lastSample.1) < 0.05 {
            let a = recent[0], b = recent[recent.count - 1]
            let dt = max(1, b.1.timeIntervalSince(a.1) * 1000)
            vx = (b.0.x - a.0.x) / dt
            vy = (b.0.y - a.0.y) / dt
        }
        let speed = hypot(vx, vy)
        let k: CGFloat = speed > 2.4 ? 2.4 / speed : 1
        bubbles[i].vx = vx * k * 16.67
        bubbles[i].vy = vy * k * 16.67
    }

    /// Moves on to `date` (nothing moves while `frozen`, but a held bubble follows the finger).
    func advance(to date: Date, frozen: Bool) {
        defer { last = date }
        guard let last else { return }
        let s = CGFloat(min(3, max(0, date.timeIntervalSince(last) / (1 / 60.0))))
        if s > 0, !frozen || dragged != nil { step(s) }
    }

    private func step(_ s: CGFloat) {
        let w = Self.size.width, h = Self.size.height
        let bottom = h - 70
        let rest = max(h * 0.58, (top + bottom) / 2)
        for i in bubbles.indices {
            var b = bubbles[i]
            b.s += ((i == dragged ? 1.08 : 1) - b.s) * min(1, 0.25 * s)
            if i != dragged {
                b.vx += (w / 2 - b.x) * 0.0016 * s
                b.vy += (rest - b.y) * 0.0016 * s
                let f = pow(0.965, s)
                b.vx *= f; b.vy *= f
                b.x += b.vx * s; b.y += b.vy * s
                if b.x < b.r { b.x = b.r; b.vx *= -0.6 }
                if b.x > w - b.r { b.x = w - b.r; b.vx *= -0.6 }
                if b.y < top + b.r { b.y = top + b.r; b.vy *= -0.6 }
                if b.y > bottom - b.r && b.vy > 0 && b.y < h + 20 { b.y = bottom - b.r; b.vy *= -0.6 }
            }
            bubbles[i] = b
        }
        for i in bubbles.indices {
            for j in bubbles.indices where j > i {
                let dx = bubbles[j].x - bubbles[i].x, dy = bubbles[j].y - bubbles[i].y
                let d = max(hypot(dx, dy), 1)
                let overlap = bubbles[i].r + bubbles[j].r + 3 - d
                guard overlap > 0 else { continue }
                let nx = dx / d, ny = dy / d
                let ka: CGFloat = i == dragged ? 0 : j == dragged ? 1 : 0.5
                let kb = 1 - ka
                bubbles[i].x -= nx * overlap * ka; bubbles[i].y -= ny * overlap * ka
                bubbles[j].x += nx * overlap * kb; bubbles[j].y += ny * overlap * kb
            }
        }
    }
}

// MARK: - Confetti

/// 80 pieces from behind the share card's top edge, time-based, gone in 2.6 s.
@MainActor
final class Confetti {
    struct Piece {
        var x, y, vx, vy, r, vr, w, h: CGFloat
        var color: Color
    }

    private(set) var pieces: [Piece] = []
    private(set) var elapsed: Double = 0
    private var last: Date?
    var running: Bool { !pieces.isEmpty && elapsed < 2.6 }

    func burst(width: CGFloat, from y: CGFloat) {
        let colors: [Color] = [StoryData.amber, StoryData.paper, StoryData.hex(0x2a8c88), StoryData.hex(0xc4512f)]
        pieces = (0..<80).map { i in
            let a = -CGFloat.pi / 2 + (CGFloat.random(in: 0..<1) - 0.5) * 1.6
            let speed = 6 + CGFloat.random(in: 0..<7)
            return Piece(x: 40 + CGFloat.random(in: 0..<1) * (width - 80), y: y, vx: cos(a) * speed, vy: sin(a) * speed,
                         r: CGFloat.random(in: 0..<6), vr: (CGFloat.random(in: 0..<1) - 0.5) * 0.4,
                         w: 4 + CGFloat.random(in: 0..<4), h: 6 + CGFloat.random(in: 0..<6), color: colors[i % 4])
        }
        elapsed = 0
        last = nil
    }

    func stop() { pieces = [] }

    func advance(to date: Date, frozen: Bool) {
        defer { last = date }
        guard let last, !frozen, running else { return }
        let s = CGFloat(min(3, max(0, date.timeIntervalSince(last) / (1 / 60.0))))
        elapsed += Double(s) / 60
        for i in pieces.indices {
            pieces[i].vy += 0.22 * s
            pieces[i].vx *= pow(0.985, s)
            pieces[i].x += pieces[i].vx * s
            pieces[i].y += pieces[i].vy * s
            pieces[i].r += pieces[i].vr * s
        }
    }
}

// MARK: - Tilt

/// The share card leans with the phone: a small range, smoothed, from where the phone was when
/// the card landed.
@MainActor
@Observable
final class Tilt {
    /// -1...1 each way.
    private(set) var x: CGFloat = 0
    private(set) var y: CGFloat = 0
    @ObservationIgnored private let motion = CMMotionManager()
    @ObservationIgnored private var reference: (roll: Double, pitch: Double)?

    func start() {
        guard motion.isDeviceMotionAvailable, !motion.isDeviceMotionActive else { return }
        reference = nil
        motion.deviceMotionUpdateInterval = 1 / 60
        motion.startDeviceMotionUpdates(to: .main) { [weak self] data, _ in
            guard let data else { return }
            MainActor.assumeIsolated { self?.follow(data.attitude) }
        }
    }

    func stop() {
        motion.stopDeviceMotionUpdates()
        x = 0
        y = 0
    }

    private func follow(_ attitude: CMAttitude) {
        if reference == nil { reference = (attitude.roll, attitude.pitch) }
        guard let reference else { return }
        let tx = CGFloat(max(-1, min(1, (attitude.roll - reference.roll) / 0.35)))
        let ty = CGFloat(max(-1, min(1, (attitude.pitch - reference.pitch) / 0.35)))
        x += (tx - x) * 0.12
        y += (ty - y) * 0.12
    }
}

// MARK: - Keys

/// The keyboard while the story is open: the arrows change pages, Space pauses, Esc closes. It
/// takes the keys before the app's own commands (play and pause, next song) do.
struct StoryKeys: UIViewRepresentable {
    let back: () -> Void
    let next: () -> Void
    let pause: () -> Void
    let close: () -> Void

    func makeUIView(context: Context) -> Catcher { Catcher() }

    func updateUIView(_ view: Catcher, context: Context) {
        view.actions = [back, next, pause, close]
    }

    final class Catcher: UIView {
        var actions: [() -> Void] = []

        override var canBecomeFirstResponder: Bool { true }

        override var keyCommands: [UIKeyCommand]? {
            let keys: [(String, Selector)] = [(UIKeyCommand.inputLeftArrow, #selector(goBack)), (UIKeyCommand.inputRightArrow, #selector(goNext)),
                                              (" ", #selector(holdKey)), (UIKeyCommand.inputEscape, #selector(closeKey))]
            return keys.map { input, action in
                let command = UIKeyCommand(input: input, modifierFlags: [], action: action)
                command.wantsPriorityOverSystemBehavior = true
                return command
            }
        }

        @objc private func goBack() { actions.first?() }
        @objc private func goNext() { if actions.count > 1 { actions[1]() } }
        @objc private func holdKey() { if actions.count > 2 { actions[2]() } }
        @objc private func closeKey() { if actions.count > 3 { actions[3]() } }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            guard window != nil else { return }
            DispatchQueue.main.async { [weak self] in self?.becomeFirstResponder() }
        }
    }
}

// MARK: - The share picture

/// The picture people share, still: a cover wall, the year, the hours in amber, the top artist,
/// song and sound, a genre shape with 3 or more genres, and the Needle mark. Drawn at any size
/// with the drawing's 230-point-wide layout scaled.
struct SharePicture: View {
    let story: StoryData
    let images: [String: UIImage]

    var body: some View {
        GeometryReader { geo in
            let k = geo.size.width / 230
            let h = geo.size.height
            ZStack(alignment: .topLeading) {
                StoryData.ink
                Aurora(colors: story.palette(6), time: nil).opacity(0.6)
                StoryGrain()
                wall(k).frame(width: geo.size.width, height: h * 0.46)
                VStack(alignment: .leading, spacing: 0) {
                    Text(String(story.year))
                        .font(StoryType.display(58, k)).tracking(-0.05 * 58 * k)
                        .foregroundStyle(StoryData.paper)
                    HStack(alignment: .firstTextBaseline, spacing: 4 * k) {
                        Text(story.hours.formatted()).font(StoryType.display(22, k)).foregroundStyle(StoryData.amber)
                        Text(story.hours == 1 ? "hour of music" : "hours of music")
                            .font(StoryType.text(12, k, weight: .semibold)).foregroundStyle(StoryData.paper.opacity(0.75))
                    }
                    .padding(.top, 10 * k)
                    VStack(alignment: .leading, spacing: 9 * k) {
                        if let artist = story.artist { fact("Top artist", artist.name, k) }
                        if let song = story.songs.first { fact("Top song", song.title, k) }
                        if let genre = story.genres.first { fact("Sound", genre.name, k) }
                    }
                    .padding(.top, 14 * k)
                    .padding(.trailing, 56 * k)
                }
                .padding(.horizontal, 16 * k)
                .offset(y: h * 0.38)
                if story.genres.count >= 3 {
                    GenreShape(shares: story.genres.map(\.share))
                        .frame(width: 52 * k, height: 52 * k)
                        .position(x: geo.size.width - 14 * k - 26 * k, y: h - 52 * k - 26 * k)
                }
                HStack(spacing: 6 * k) {
                    NeedleMark().frame(width: 18 * k, height: 18 * k)
                    Text("Needle").font(StoryType.text(11, k, weight: .bold)).foregroundStyle(StoryData.paper)
                }
                .position(x: 16 * k + 30 * k, y: h - 14 * k - 9 * k)
            }
        }
        .clipped()
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityText)
    }

    private var accessibilityText: String {
        var parts = ["\(story.year)", "\(story.hoursLine) of music"]
        if let artist = story.artist { parts.append("Top artist, \(artist.name)") }
        if let song = story.songs.first { parts.append("Top song, \(song.title)") }
        if let genre = story.genres.first { parts.append("Sound, \(genre.name)") }
        return parts.joined(separator: ". ")
    }

    /// One big cover and four small, fading down.
    private func wall(_ k: CGFloat) -> some View {
        let covers = story.covers.isEmpty ? story.songs.map(\.artwork) : story.covers
        let picks = (0..<5).map { covers.isEmpty ? StoryData.Picture(path: nil, seed: "needle") : covers[$0 % covers.count] }
        let gap = 3 * k
        return GeometryReader { geo in
            // As the drawing's grid: the big one over two rows and two columns, two small ones
            // beside it, and a row of two square ones under it, mostly faded.
            let cell = (geo.size.width - 2 * gap) / 3
            let row = max(1, (geo.size.height - cell - 2 * gap) / 2)
            ZStack(alignment: .topLeading) {
                StoryPicture(picture: picks[0], images: images)
                    .frame(width: cell * 2 + gap, height: row * 2 + gap)
                ForEach(1..<5) { i in
                    let column = i <= 2 ? 2 : i - 3
                    let line = i <= 2 ? i - 1 : 2
                    StoryPicture(picture: picks[i], images: images)
                        .frame(width: cell, height: line == 2 ? cell : row)
                        .offset(x: CGFloat(column) * (cell + gap), y: CGFloat(line) * (row + gap))
                }
            }
        }
        .mask(LinearGradient(stops: [.init(color: .black, location: 0.55), .init(color: .clear, location: 1)], startPoint: .top, endPoint: .bottom))
    }

    private func fact(_ title: String, _ value: String, _ k: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 2 * k) {
            Text(title).font(StoryType.text(9, k, weight: .semibold)).foregroundStyle(StoryData.paper.opacity(0.6))
            Text(value).font(StoryType.display(14, k, weight: .bold)).foregroundStyle(StoryData.paper)
                .lineLimit(1).truncationMode(.tail)
        }
    }
}

/// The genres as a small radar shape: one point a genre, out by its share.
struct GenreShape: View {
    let shares: [Double]

    var body: some View {
        Canvas { context, size in
            let k = size.width / 52
            let most = max(shares.max() ?? 1, 0.0001)
            func point(_ i: Int, _ r: CGFloat) -> CGPoint {
                let a = -CGFloat.pi / 2 + CGFloat(i) * 2 * .pi / CGFloat(shares.count)
                return CGPoint(x: (26 + r * cos(a)) * k, y: (26 + r * sin(a)) * k)
            }
            var ring = Path(), shape = Path()
            for i in shares.indices {
                let outer = point(i, 24)
                let inner = point(i, 6 + 20 * CGFloat(sqrt(shares[i] / most)))
                if i == 0 { ring.move(to: outer); shape.move(to: inner) } else { ring.addLine(to: outer); shape.addLine(to: inner) }
            }
            ring.closeSubpath()
            shape.closeSubpath()
            context.stroke(ring, with: .color(StoryData.paper.opacity(0.25)), lineWidth: k)
            context.fill(shape, with: .color(StoryData.amber.opacity(0.4)))
            context.stroke(shape, with: .color(StoryData.amber), lineWidth: 1.2 * k)
        }
        .accessibilityHidden(true)
    }
}
